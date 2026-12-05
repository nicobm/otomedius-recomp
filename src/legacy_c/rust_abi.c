/* rust_abi.c - thin C bridge for the Rust modules.
 *
 * This is the only C code a Rust module needs: it exports the few C macros and
 * globals that cannot be called from Rust directly (argument/return access,
 * the emulated 4 GiB address space and the game directory/logger).  Keep it
 * small and mechanical; the game logic belongs in src/.
 *
 * The variadic logger, the guest-memory reservation and the two cpu_t field
 * setters live here until the runtime itself is ported to Rust.
 */
#define _GNU_SOURCE
#include "win32.h"
#include "d3d9.h"
#include "platform.h"
#include "font.h"

#include <stdarg.h>
#include <fenv.h>
#include <sys/mman.h>
#include <sys/time.h>
#include <time.h>
#include <setjmp.h>
#include <signal.h>
#include <execinfo.h>
#include <ucontext.h>
#include <unistd.h>
#include <SDL3/SDL.h>
#include <pthread.h>

/* From entry_helpers.c; no public header yet. */
int x86_thread_exit(void);
/* Definitions moved out of the old x86rt.c runtime.  They stay here in plain
 * C because `MEM` is the shared guest base, `x86_game_dir` is read by the C
 * runtime, and the rest are C TLS/globals that the generated code and this
 * file read directly. */
uint8_t *MEM;
const char *x86_game_dir = ".";
__thread int x86_cpu_idx = -1;
const char *x86_import_name[64];
volatile int x86_cpu_dead[64];
__thread uint32_t x86_shadow[4096];
__thread unsigned x86_shadow_sp;
void x86_tls_set(uint32_t idx, uint32_t v);
uint32_t x86_tls_get(uint32_t idx);

int g_verbose = 1; /* OTOMEDIUS_LOG=0 silences everything */

/* Thread-local CPU pointer owned by the Rust x86_cpu(). */
static __thread cpu_t *oto_t_cpu;
cpu_t *oto_tls_cpu_get(void) { return oto_t_cpu; }
void oto_tls_cpu_set(cpu_t *c) { oto_t_cpu = c; }

int oto_cpu_idx_get(void) { return x86_cpu_idx; }
void oto_cpu_idx_set(int v) { x86_cpu_idx = v; }

uint64_t oto_rdtsc_value(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 3000000000ull + (uint64_t)ts.tv_nsec * 3;
}

void log_printf(const char *fmt, ...)
{
    va_list ap;
    if (!g_verbose)
        return;
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fputc('\n', stderr);
}

uint32_t oto_arg32(int i) { return arg32(i); }
void oto_ret32(uint32_t v) { RET32(v); }
uint8_t *oto_mem(void) { return MEM; }
const char *oto_game_dir(void) { return win_game_dir(); }
void oto_log_line(const char *msg) { log_printf("%s", msg ? msg : ""); }

void *oto_reserve_mem(void)
{
    return mmap(NULL, (size_t)X86_MEM_SIZE, PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
}

void oto_cpu_set_teb(uint32_t v) { x86_cpu()->teb = v; }
void oto_cpu_set_stack(uint32_t v)
{
    x86_cpu()->esp = v;
    x86_cpu()->ebp = v;
}
uint32_t oto_cpu_esp(void) { return x86_cpu()->esp; }
void oto_cpu_set_esp(uint32_t v) { x86_cpu()->esp = v; }
uint32_t oto_cpu_eax(void) { return x86_cpu()->eax; }
void oto_guest_push(uint32_t v) { x86_push32(x86_cpu(), v); }

extern __thread int x86_cpu_idx;
extern const char *x86_import_name[];

void oto_note_import(const char *name)
{
    if (x86_cpu_idx >= 0 && x86_cpu_idx < 64)
        x86_import_name[x86_cpu_idx] = name;
}

void oto_clear_import(void) { oto_note_import(NULL); }

uint32_t oto_cpu_eip(void) { return x86_cpu()->eip; }
void oto_cpu_set_eip(uint32_t v) { x86_cpu()->eip = v; }
uint32_t oto_cpu_teb(void) { return x86_cpu()->teb; }

const char *oto_com_method_name(uint32_t thunk) { return com_method_name(thunk); }

uint32_t oto_emu_alloc(uint32_t size)
{
    extern uint32_t emu_alloc(uint32_t size);
    return emu_alloc(size);
}

void oto_read_pad(pad_state_t *out) { platform_read_pad(out); }
void oto_read_touch(touch_state_t *out) { platform_read_touch(out); }

int oto_audio_open(int rate, int channels) { return platform_audio_open(rate, channels); }
void oto_audio_write(const void *data, int len) { platform_audio_write(data, len); }
void oto_audio_close(void) { platform_audio_close(); }

extern void win_tick(uint32_t *lo);
uint32_t oto_win_tick(void) { uint32_t lo = 0; win_tick(&lo); return lo; }

/* Font backend (font.c) and DirectShow bridge (dshow.c). */
void oto_font_init(void) { font_init(); }
void oto_font_shutdown(void) { font_shutdown(); }
int oto_font_available(void) { return font_available(); }
int oto_font_add_memory(const void *data, unsigned long size) { return font_add_memory(data, size); }
uint32_t oto_font_create(int height, const char *face) { return font_create(height, face); }
void oto_font_select(uint32_t handle) { font_select(handle); }
void oto_font_destroy(uint32_t handle) { font_destroy(handle); }
int oto_font_text_metrics(uint32_t handle, uint32_t tm) { return font_text_metrics(handle, tm); }
int oto_font_abc_widths(uint32_t h, uint32_t f, uint32_t l, uint32_t a) { return font_abc_widths(h, f, l, a); }
int oto_font_glyph_outline(uint32_t h, uint32_t ch, uint32_t fmt, uint32_t gm,
                           uint32_t cb, uint32_t buf, uint32_t *size) {
    return font_glyph_outline(h, ch, fmt, gm, cb, buf, size);
}
int oto_font_glyph_bitmap(uint32_t h, uint32_t ch, uint32_t fmt, uint32_t gm,
                          uint32_t cb, uint32_t buf, uint32_t *size) {
    return font_glyph_bitmap(h, ch, fmt, gm, cb, buf, size);
}
int oto_dshow_create(uint32_t clsid, uint32_t iid, uint32_t ppv) {
    return dshow_create_filter_graph(clsid, iid, ppv);
}

/* CPU register access and patch helpers. */
uint32_t oto_cpu_ebp(void) { return x86_cpu()->ebp; }
uint32_t oto_cpu_ecx(void) { return x86_cpu()->ecx; }
uint32_t oto_cpu_ebx(void) { return x86_cpu()->ebx; }
uint32_t oto_cpu_esi(void) { return x86_cpu()->esi; }
uint32_t oto_cpu_edi(void) { return x86_cpu()->edi; }
void oto_cpu_set_eax(uint32_t v) { x86_cpu()->eax = v; }
void oto_cpu_set_ebp(uint32_t v) { x86_cpu()->ebp = v; }
void oto_cpu_set_ebx(uint32_t v) { x86_cpu()->ebx = v; }
void oto_cpu_set_esi(uint32_t v) { x86_cpu()->esi = v; }
void oto_cpu_set_edi(uint32_t v) { x86_cpu()->edi = v; }
uint32_t oto_cpu_edx(void) { return x86_cpu()->edx; }
uint16_t oto_cpu_cont(void) { return x86_cpu()->cont; }
void oto_cpu_set_cont(uint16_t v) { x86_cpu()->cont = v; }
uint32_t oto_cpu_entry_esp(void) { return x86_cpu()->entry_esp; }
void oto_cpu_set_entry_esp(uint32_t v) { x86_cpu()->entry_esp = v; }
uint8_t oto_cpu_esp_check(void) { return x86_cpu()->esp_check; }
void oto_cpu_set_esp_check(uint8_t v) { x86_cpu()->esp_check = v; }

extern unsigned render_presents(void);
uint32_t oto_render_presents(void) { return render_presents(); }
uint32_t oto_call_stdcall(uint32_t target, const uint32_t *args, int nargs) {
    return x86_call_stdcall(target, args, nargs);
}

/* Build the empty COM object used when .x animation data is missing. */
extern void oto_model_stub(void);
uint32_t oto_render_framebuffer_guest(void) { return (uint32_t)(uintptr_t)render_framebuffer_guest(); }
const uint8_t *oto_render_framebuffer(int *w, int *h) { return render_framebuffer(w, h); }

uint32_t oto_texture_argb(uint32_t obj, uint32_t *w, uint32_t *h) {
    return (uint32_t)(uintptr_t)texture_argb(obj, w, h);
}

uint32_t oto_com_create_named(const char *name, const method_t *methods, int count, uint32_t extra)
{
    return com_create_named(name, methods, count, extra);
}

uint32_t oto_fake_model_iface(void)
{
    static uint32_t obj;
    if (!obj) {
        method_t m[4];
        for (int i = 0; i < 4; i++) { m[i].fn = oto_model_stub; m[i].nargs = 3; }
        obj = com_create(m, 4, 0x50);
        M32(obj + 0x44) = obj + 4;
    }
    return obj;
}

/* Wrappers for static-inline helpers used by the generated Rust crate. */
uint32_t oto_x86_adc(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_adc(c, a, b, size); }
uint32_t oto_x86_add(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_add(c, a, b, size); }
uint32_t oto_x86_and(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_and(c, a, b, size); }
uint32_t oto_x86_bt(cpu_t *c, uint32_t a, uint32_t bit, int size) { return x86_bt(c, a, bit, size); }
uint32_t oto_x86_bts(cpu_t *c, uint32_t a, uint32_t bit, int size) { return x86_bts(c, a, bit, size); }
uint32_t oto_x86_cmp(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_cmp(c, a, b, size); }
uint32_t oto_x86_dec(cpu_t *c, uint32_t a, int size) { return x86_dec(c, a, size); }
uint32_t oto_x86_imul2(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_imul2(c, a, b, size); }
uint32_t oto_x86_inc(cpu_t *c, uint32_t a, int size) { return x86_inc(c, a, size); }
void oto_x86_jump(cpu_t *c, uint32_t target) { x86_jump(c, target); }
uint32_t oto_x86_neg(cpu_t *c, uint32_t a, int size) { return x86_neg(c, a, size); }
uint32_t oto_x86_or(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_or(c, a, b, size); }
uint32_t oto_x86_peek32(cpu_t *c) { return x86_peek32(c); }
void oto_x86_push32(cpu_t *c, uint32_t v) { x86_push32(c, v); }
uint32_t oto_x86_r8(cpu_t *c, int i) { return x86_r8(c, i); }
void oto_x86_r8_set(cpu_t *c, int i, uint32_t v) { x86_r8_set(c, i, v); }
uint32_t oto_x86_rcr(cpu_t *c, uint32_t a, uint32_t cnt, int size) { return x86_rcr(c, a, cnt, size); }
uint32_t oto_x86_ret_from(cpu_t *c, uint32_t at) { return x86_ret_from(c, at); }
uint32_t oto_x86_rol(cpu_t *c, uint32_t a, uint32_t cnt, int size) { return x86_rol(c, a, cnt, size); }
uint32_t oto_x86_ror(cpu_t *c, uint32_t a, uint32_t cnt, int size) { return x86_ror(c, a, cnt, size); }
uint32_t oto_x86_sar(cpu_t *c, uint32_t a, uint32_t cnt, int size) { return x86_sar(c, a, cnt, size); }
uint32_t oto_x86_sbb(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_sbb(c, a, b, size); }
uint32_t oto_x86_shl(cpu_t *c, uint32_t a, uint32_t cnt, int size) { return x86_shl(c, a, cnt, size); }
uint32_t oto_x86_shld(cpu_t *c, uint32_t d, uint32_t s, uint32_t cnt, int size) { return x86_shld(c, d, s, cnt, size); }
uint32_t oto_x86_shr(cpu_t *c, uint32_t a, uint32_t cnt, int size) { return x86_shr(c, a, cnt, size); }
uint32_t oto_x86_shrd(cpu_t *c, uint32_t d, uint32_t s, uint32_t cnt, int size) { return x86_shrd(c, d, s, cnt, size); }
uint32_t oto_x86_signext(uint32_t v, int bits) { return x86_signext(v, bits); }
uint32_t oto_x86_sub(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_sub(c, a, b, size); }
void oto_x86_test(cpu_t *c, uint32_t a, uint32_t b, int size) { x86_test(c, a, b, size); }
uint32_t oto_x86_xor(cpu_t *c, uint32_t a, uint32_t b, int size) { return x86_xor(c, a, b, size); }
void x86_pinsrw_raw(cpu_t *c, int r, int idx, uint64_t v) { x86_pinsrw(c, r, idx, v); }

/* --------------------------------------------------------------- FreeType
 * Plain-C view of FT_Face used by the Rust font module. */
#include <iconv.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_OUTLINE_H

static FT_Library g_ft_lib;

typedef struct {
    long height, ascender, descender, max_advance;
    long adv_x;
    long bearing_x, bearing_y, width, glyph_height;
    int bitmap_left, bitmap_top;
} oto_ft_metrics_t;

typedef struct {
    unsigned width, rows, pitch;
    int pixel_mode;
    const uint8_t *buffer;
} oto_ft_bitmap_t;

typedef int (*oto_move_cb)(const FT_Vector *, void *);
typedef int (*oto_line_cb)(const FT_Vector *, void *);
typedef int (*oto_conic_cb)(const FT_Vector *, const FT_Vector *, void *);
typedef int (*oto_cubic_cb)(const FT_Vector *, const FT_Vector *, const FT_Vector *, void *);

int oto_ft_init(void) { return FT_Init_FreeType(&g_ft_lib) == 0; }
void oto_ft_done(void) { if (g_ft_lib) { FT_Done_FreeType(g_ft_lib); g_ft_lib = NULL; } }

uint64_t oto_ft_face_file(const char *path)
{
    FT_Face face = NULL;
    if (FT_New_Face(g_ft_lib, path, 0, &face) != 0) return 0;
    return (uint64_t)(uintptr_t)face;
}

uint64_t oto_ft_face_mem(const void *data, long size)
{
    FT_Face face = NULL;
    if (FT_New_Memory_Face(g_ft_lib, (const FT_Byte *)data, size, 0, &face) != 0) return 0;
    return (uint64_t)(uintptr_t)face;
}

void oto_ft_done_face(uint64_t h) { if (h) FT_Done_Face((FT_Face)(uintptr_t)h); }
int oto_ft_set_px(uint64_t h, unsigned px) { return FT_Set_Pixel_Sizes((FT_Face)(uintptr_t)h, 0, px) == 0; }
unsigned oto_ft_char_index(uint64_t h, unsigned ch) { return FT_Get_Char_Index((FT_Face)(uintptr_t)h, ch); }
int oto_ft_load(uint64_t h, unsigned gi, int flags) { return FT_Load_Glyph((FT_Face)(uintptr_t)h, gi, flags) == 0; }
int oto_ft_load_char(uint64_t h, unsigned ch, int flags) { return FT_Load_Char((FT_Face)(uintptr_t)h, ch, flags) == 0; }

void oto_ft_metrics(uint64_t h, oto_ft_metrics_t *out)
{
    FT_Face face = (FT_Face)(uintptr_t)h;
    FT_Size_Metrics *m = &face->size->metrics;
    FT_GlyphSlot g = face->glyph;
    out->height = m->height; out->ascender = m->ascender;
    out->descender = m->descender; out->max_advance = m->max_advance;
    out->adv_x = g->advance.x;
    out->bearing_x = g->metrics.horiBearingX;
    out->bearing_y = g->metrics.horiBearingY;
    out->width = g->metrics.width;
    out->glyph_height = g->metrics.height;
    out->bitmap_left = g->bitmap_left;
    out->bitmap_top = g->bitmap_top;
}

void oto_ft_bitmap(uint64_t h, oto_ft_bitmap_t *out)
{
    FT_Bitmap *bm = &((FT_Face)(uintptr_t)h)->glyph->bitmap;
    out->width = bm->width; out->rows = bm->rows;
    out->pitch = (unsigned)bm->pitch;
    out->pixel_mode = bm->pixel_mode;
    out->buffer = bm->buffer;
}

int oto_ft_decompose(uint64_t h, oto_move_cb mv, oto_line_cb ln,
                     oto_conic_cb cn, oto_cubic_cb cb, void *user)
{
    FT_Outline_Funcs funcs;
    memset(&funcs, 0, sizeof funcs);
    funcs.move_to = mv; funcs.line_to = ln;
    funcs.conic_to = cn; funcs.cubic_to = cb;
    return FT_Outline_Decompose(&((FT_Face)(uintptr_t)h)->glyph->outline, &funcs, user) == 0;
}


/* ----------------------------------------------------------- kernel32 bridge
 * Emulated-thread, TLS and codepage helpers from entry_helpers.c / libc. */
void oto_thread_begin(uint32_t start, uint32_t param, uint32_t stack_top, uint32_t teb)
{
    x86_thread_begin(start, param, stack_top, teb);
}
void oto_thread_exit(void) { x86_thread_exit(); }
void oto_tls_set(uint32_t idx, uint32_t v) { x86_tls_set(idx, v); }
uint32_t oto_tls_get(uint32_t idx) { return x86_tls_get(idx); }

/* Convert srclen bytes from `src` into `dst`; return the number of bytes
 * written, or -1 when iconv cannot open or complete the conversion. */
ptrdiff_t oto_iconv(const char *from, const char *to, const char *src,
                    size_t srclen, char *dst, size_t dstlen)
{
    iconv_t cd = iconv_open(to, from);
    char *in = (char *)src, *out = dst;
    size_t inleft = srclen, outleft = dstlen;
    size_t r;
    if (cd == (iconv_t)-1) return -1;
    (void)iconv(cd, &in, &inleft, &out, &outleft);
    iconv_close(cd);
    /* Match the C kernel32 code: a partial conversion still counts. */
    return (ptrdiff_t)(dstlen - outleft);
    (void)r;
}


uint64_t oto_clock_ms(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000ull + (uint64_t)ts.tv_nsec / 1000000ull;
}
uint64_t oto_clock_us(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000ull + (uint64_t)ts.tv_nsec / 1000ull;
}
uint64_t oto_filetime(void)
{
    struct timeval tv;
    gettimeofday(&tv, NULL);
    return ((uint64_t)tv.tv_sec + 11644473600ull) * 10000000ull +
           (uint64_t)tv.tv_usec * 10ull;
}
uint32_t oto_thread_id(void) { return (uint32_t)(uintptr_t)pthread_self(); }


/* Owned copy for C callers that free() the result themselves. */
char *oto_strdup_c(const char *s) { return strdup(s ? s : ""); }


/* ----------------------------------------------------------- platform/SDL bridge
 * Only SDL API calls live here; layout, input mapping and audio policy are Rust. */
typedef struct {
    int type;       /* 0 none, 1 quit, 2 esc, 3 f11, 4 gpad, 5 pendown,
                       6 penmotion, 7 penup, 8 mousemove, 9 mousebtn, 10 mouseup */
    int key;
    float x, y;
    int button;
    uint32_t which;
} oto_event_t;

int oto_sdl_init(void)
{
    if (!SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD)) return -1;
    if (!SDL_InitSubSystem(SDL_INIT_AUDIO)) { /* optional */ }
    return 0;
}
void oto_sdl_quit(void) { SDL_Quit(); }
const char *oto_sdl_error(void) { return SDL_GetError(); }

void *oto_window_create(int w, int h)
{
    return SDL_CreateWindow("Otomedius", w, h,
                            SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY);
}
void oto_window_destroy(void *win) { SDL_DestroyWindow((SDL_Window *)win); }
void oto_window_set_size(void *win, int w, int h) { SDL_SetWindowSize((SDL_Window *)win, w, h); }
void oto_window_fullscreen(void *win, int on) { SDL_SetWindowFullscreen((SDL_Window *)win, on ? true : false); }
void oto_window_center(void *win)
{
    SDL_SetWindowPosition((SDL_Window *)win, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
}
void oto_window_sizes(void *win, int *pw, int *ph, int *lw, int *lh)
{
    SDL_GetWindowSizeInPixels((SDL_Window *)win, pw, ph);
    SDL_GetWindowSize((SDL_Window *)win, lw, lh);
}

void *oto_renderer_create(void *win, const char *driver)
{
    SDL_SetHint(SDL_HINT_RENDER_DRIVER, driver);
    SDL_Renderer *r = SDL_CreateRenderer((SDL_Window *)win, NULL);
    if (!r) {
        SDL_ResetHint(SDL_HINT_RENDER_DRIVER);
        r = SDL_CreateRenderer((SDL_Window *)win, NULL);
    }
    if (r) SDL_SetRenderVSync(r, 1);
    return r;
}
void oto_renderer_destroy(void *r) { SDL_DestroyRenderer((SDL_Renderer *)r); }
const char *oto_renderer_name(void *r) { return SDL_GetRendererName((SDL_Renderer *)r); }

void *oto_bezel_surface(const char *path, int *w, int *h, int *pitch, const uint8_t **px)
{
    SDL_Surface *s = SDL_LoadPNG(path);
    if (!s) return NULL;
    SDL_Surface *argb = SDL_ConvertSurface(s, SDL_PIXELFORMAT_ARGB8888);
    SDL_DestroySurface(s);
    if (!argb) return NULL;
    *w = argb->w; *h = argb->h; *pitch = argb->pitch;
    *px = (const uint8_t *)argb->pixels;
    return argb;
}
void *oto_bezel_texture(void *ren, void *surface)
{
    SDL_Texture *t = SDL_CreateTextureFromSurface((SDL_Renderer *)ren,
                                                  (SDL_Surface *)surface);
    SDL_DestroySurface((SDL_Surface *)surface);
    if (t) {
        SDL_SetTextureBlendMode(t, SDL_BLENDMODE_BLEND);
        SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR);
    }
    return t;
}
void oto_surface_destroy(void *s) { SDL_DestroySurface((SDL_Surface *)s); }

void *oto_stream_texture(void *ren, int w, int h)
{
    SDL_Texture *t = SDL_CreateTexture((SDL_Renderer *)ren, SDL_PIXELFORMAT_ARGB8888,
                                       SDL_TEXTUREACCESS_STREAMING, w, h);
    if (t) SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR);
    return t;
}
void oto_texture_destroy(void *t) { SDL_DestroyTexture((SDL_Texture *)t); }
void oto_texture_update(void *t, const uint8_t *fb, int w, int pitch)
{
    SDL_UpdateTexture((SDL_Texture *)t, NULL, fb, pitch);
}
void oto_present_frame(void *ren, void *tex, void *bezel,
                       float gx, float gy, float gw, float gh,
                       float bx, float by, float bw, float bh,
                       int overlay, uint32_t color)
{
    SDL_FRect g = {gx, gy, gw, gh}, b = {bx, by, bw, bh};
    SDL_SetRenderDrawColor((SDL_Renderer *)ren, (color >> 16) & 0xFF,
                           (color >> 8) & 0xFF, color & 0xFF, 255);
    SDL_RenderClear((SDL_Renderer *)ren);
    if (bezel && !overlay) SDL_RenderTexture((SDL_Renderer *)ren, (SDL_Texture *)bezel, NULL, &b);
    if (tex) SDL_RenderTexture((SDL_Renderer *)ren, (SDL_Texture *)tex, NULL, bezel ? &g : NULL);
    if (bezel && overlay) SDL_RenderTexture((SDL_Renderer *)ren, (SDL_Texture *)bezel, NULL, &b);
    SDL_RenderPresent((SDL_Renderer *)ren);
}
void *oto_render_read(void *ren, int *w, int *h, int *pitch, const uint8_t **px)
{
    SDL_Surface *s = SDL_RenderReadPixels((SDL_Renderer *)ren, NULL);
    if (!s) return NULL;
    SDL_Surface *argb = SDL_ConvertSurface(s, SDL_PIXELFORMAT_ARGB8888);
    SDL_DestroySurface(s);
    if (!argb) return NULL;
    *w = argb->w; *h = argb->h; *pitch = argb->pitch;
    *px = (const uint8_t *)argb->pixels;
    return argb;
}

int oto_poll(oto_event_t *out)
{
    SDL_Event ev;
    while (SDL_PollEvent(&ev)) {
        out->type = 0; out->key = 0; out->x = out->y = 0;
        out->button = 0; out->which = 0;
        switch (ev.type) {
        case SDL_EVENT_QUIT: out->type = 1; break;
        case SDL_EVENT_KEY_DOWN:
            if (ev.key.key == SDLK_ESCAPE) out->type = 2;
            else if (ev.key.key == SDLK_F11) out->type = 3;
            else continue;
            break;
        case SDL_EVENT_GAMEPAD_ADDED: out->type = 4; out->which = ev.gdevice.which; break;
        case SDL_EVENT_PEN_DOWN: out->type = 5; out->x = ev.ptouch.x; out->y = ev.ptouch.y; break;
        case SDL_EVENT_PEN_MOTION: out->type = 6; out->x = ev.ptouch.x; out->y = ev.ptouch.y; break;
        case SDL_EVENT_PEN_UP: out->type = 7; out->x = ev.ptouch.x; out->y = ev.ptouch.y; break;
        case SDL_EVENT_MOUSE_MOTION: out->type = 8; out->x = ev.motion.x; out->y = ev.motion.y; break;
        case SDL_EVENT_MOUSE_BUTTON_DOWN:
            out->type = 9; out->button = ev.button.button; out->x = ev.button.x; out->y = ev.button.y; break;
        case SDL_EVENT_MOUSE_BUTTON_UP:
            out->type = 10; out->button = ev.button.button; out->x = ev.button.x; out->y = ev.button.y; break;
        default: continue;
        }
        return 1;
    }
    return 0;
}
int oto_key_down(const char *name)
{
    SDL_Keycode k;
    if (!strcmp(name, "up")) k = SDLK_UP;
    else if (!strcmp(name, "w")) k = SDLK_W;
    else if (!strcmp(name, "down")) k = SDLK_DOWN;
    else if (!strcmp(name, "s")) k = SDLK_S;
    else if (!strcmp(name, "left")) k = SDLK_LEFT;
    else if (!strcmp(name, "a")) k = SDLK_A;
    else if (!strcmp(name, "right")) k = SDLK_RIGHT;
    else if (!strcmp(name, "d")) k = SDLK_D;
    else if (!strcmp(name, "z")) k = SDLK_Z;
    else if (!strcmp(name, "j")) k = SDLK_J;
    else if (!strcmp(name, "x")) k = SDLK_X;
    else if (!strcmp(name, "k")) k = SDLK_K;
    else if (!strcmp(name, "c")) k = SDLK_C;
    else if (!strcmp(name, "l")) k = SDLK_L;
    else if (!strcmp(name, "v")) k = SDLK_V;
    else if (!strcmp(name, "i")) k = SDLK_I;
    else if (!strcmp(name, "return")) k = SDLK_RETURN;
    else if (!strcmp(name, "kp_enter")) k = SDLK_KP_ENTER;
    else if (!strcmp(name, "5")) k = SDLK_5;
    else if (!strcmp(name, "6")) k = SDLK_6;
    else if (!strcmp(name, "f1")) k = SDLK_F1;
    else if (!strcmp(name, "f2")) k = SDLK_F2;
    else if (!strcmp(name, "f3")) k = SDLK_F3;
    else return 0;
    const bool *state = SDL_GetKeyboardState(NULL);
    return state ? state[SDL_GetScancodeFromKey(k, NULL)] : 0;
}
void *oto_gamepad_open(uint32_t which) { return SDL_OpenGamepad((SDL_JoystickID)which); }
int oto_gamepad_button(void *pad, int button)
{
    return SDL_GetGamepadButton((SDL_Gamepad *)pad, (SDL_GamepadButton)button) ? 1 : 0;
}
int oto_gamepad_axis(void *pad, int axis)
{
    return SDL_GetGamepadAxis((SDL_Gamepad *)pad, (SDL_GamepadAxis)axis);
}

/* Simplified audio-device setup; the queue policy stays in Rust. */
void *oto_audio_open_stream(int rate, int channels)
{
    SDL_AudioSpec spec;
    SDL_zero(spec);
    spec.format = SDL_AUDIO_S16LE;
    spec.channels = channels;
    spec.freq = rate;
    SDL_AudioStream *s = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK,
                                                  &spec, NULL, NULL);
    if (!s) return NULL;
    SDL_ResumeAudioStreamDevice(s);
    return s;
}
void oto_audio_close_stream(void *s) { SDL_DestroyAudioStream((SDL_AudioStream *)s); }
int oto_audio_queued(void *s) { return SDL_GetAudioStreamQueued((SDL_AudioStream *)s); }
void oto_audio_put(void *s, const void *data, int len)
{
    SDL_PutAudioStreamData((SDL_AudioStream *)s, data, len);
}
void oto_sleep_ms(int ms) { SDL_Delay(ms); }
int oto_wait_event(int ms) { return SDL_WaitEventTimeout(NULL, ms) ? 1 : 0; }

/* C-only runtime helpers moved from entry_helpers.c.
 * Signals, setjmp/longjmp and ucontext cannot be expressed in safe Rust. */
static void fault_handler(int sig, siginfo_t *si, void *ctx)
{
    cpu_t *c = x86_cpu();
    (void)ctx;
    char buf[512];
    int n = snprintf(buf, sizeof(buf),
                     "\n*** otomedius-recomp: %s at recompiled address %08x\n"
                     "    eax=%08x ebx=%08x ecx=%08x edx=%08x\n"
                     "    esi=%08x edi=%08x ebp=%08x esp=%08x\n",
                     sig == SIGSEGV ? "SIGSEGV" : sig == SIGFPE ? "SIGFPE" : "signal",
                     c->eip, c->eax, c->ebx, c->ecx, c->edx,
                     c->esi, c->edi, c->ebp, c->esp);
    {
        char b2[128];
        int n2 = snprintf(b2, sizeof(b2), "    faulting address: %p  MEM=%p  "
                          "offset=%08x\n", si ? si->si_addr : NULL, (void *)MEM,
                          si ? (uint32_t)((uintptr_t)si->si_addr - (uintptr_t)MEM) : 0);
        if (n2 > 0)
            write(2, b2, (size_t)n2);
    }
    if (n > 0)
        write(2, buf, (size_t)n);
    {
        extern __thread int x86_cpu_idx;
        extern const char *x86_import_name[];
        char b3[160];
        int n3 = snprintf(b3, sizeof(b3), "    last import: %s\n",
                          (x86_cpu_idx >= 0 && x86_cpu_idx < 64 &&
                           x86_import_name[x86_cpu_idx])
                              ? x86_import_name[x86_cpu_idx] : "-");
        if (n3 > 0)
            write(2, b3, (size_t)n3);
    }
    if (ctx) {
        ucontext_t *uc = (ucontext_t *)ctx;
        char b3[160];
        int n3 = snprintf(b3, sizeof(b3), "    native rip=%llx rsp=%llx\n",
                          (unsigned long long)uc->uc_mcontext.gregs[REG_RIP],
                          (unsigned long long)uc->uc_mcontext.gregs[REG_RSP]);
        if (n3 > 0)
            write(2, b3, (size_t)n3);
    }
    /* Native backtrace (addresses resolved with `nm`/`addr2line`), so a fault
     * inside a recompiled function can be traced to the generated block. */
    {
        void *bt[24];
        int nb = backtrace(bt, 24);
        if (nb > 0)
            backtrace_symbols_fd(bt, nb, 2);
    }
    x86_trace_dump();
    _exit(139);
}

static void dump_handler(int sig)
{
    (void)sig;
    fprintf(stderr, "[dump] %llu dispatches\n",
            (unsigned long long)x86_dispatch_count());
    x86_trace_dump();
    if (sig == SIGTERM)
        _exit(0);
}

void oto_install_fault_handler(void)
{
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = fault_handler;
    sa.sa_flags = SA_SIGINFO;
    sigaction(SIGSEGV, &sa, NULL);
    sigaction(SIGBUS, &sa, NULL);
    sigaction(SIGFPE, &sa, NULL);
    sigaction(SIGILL, &sa, NULL);
    sa.sa_handler = dump_handler;
    sigaction(SIGUSR1, &sa, NULL);
    sa.sa_handler = dump_handler;
    sigaction(SIGTERM, &sa, NULL);
}

extern void x86_dump_threads(void);

static void *watchdog(void *arg)
{
    (void)arg;
    for (;;) {
        sleep(2);
        fprintf(stderr, "[watchdog] %llu dispatches, main targets:",
                (unsigned long long)x86_dispatch_count());
        x86_trace_dump();
        x86_dump_threads();
    }
    return NULL;
}

void oto_start_watchdog(void)
{
    pthread_t t;
    pthread_create(&t, NULL, watchdog, NULL);
}

/* ExitThread has to unwind through the dispatcher.  Calling pthread_exit()
 * from inside a native import leaves glibc's cleanup stuck in this build (the
 * thread stays alive and pthread_tryjoin_np keeps returning EBUSY), which
 * deadlocks any loader that waits for its worker to finish.  Each emulated
 * thread therefore arms a jmp_buf and ExitThread longjmps to it. */
static __thread jmp_buf t_exit_jmp;
static __thread int t_exit_armed;

int x86_thread_exit(void)
{
    if (t_exit_armed)
        longjmp(t_exit_jmp, 1);
    return 0;
}

/* Every game thread gets its own CPU state (thread local), its own TEB and
 * its own stack inside the emulated address space. */
int x86_thread_begin(uint32_t start, uint32_t param, uint32_t stack_top, uint32_t teb)
{
    cpu_t *c = x86_cpu();
    c->teb = teb;
    memset(MEM + teb, 0, 0x2000);
    M32(teb + 0x00) = 0xFFFFFFFFu;
    M32(teb + 0x04) = stack_top;
    M32(teb + 0x08) = stack_top - X86_THREAD_STACK_SIZE;
    M32(teb + 0x18) = teb;
    M32(teb + 0x1C) = 0x7FFDF000u;
    M32(teb + 0x28) = teb;
    M32(teb + 0x2C) = teb + 0x1000;
    c->esp = stack_top - 0x100;
    c->ebp = c->esp;
    /* a thread entry is a normal call: arguments first, return address last,
     * so the callee sees [esp] = ret and [esp+4] = param */
    x86_push32(c, param);
    x86_push32(c, X86_RET_SENTINEL);
    if (g_verbose)
        fprintf(stderr, "x86: thread start %08x param %08x esp %08x\n", start,
                param, c->esp);
    extern volatile int x86_cpu_dead[];
    extern __thread int x86_cpu_idx;
    t_exit_armed = 1;
    if (setjmp(t_exit_jmp) != 0) {
        t_exit_armed = 0;
        if (x86_cpu_idx >= 0 && x86_cpu_idx < 64)
            x86_cpu_dead[x86_cpu_idx] = 1;
        if (g_verbose)
            fprintf(stderr, "x86: thread end   %08x (ExitThread)\n", start);
        return 0;
    }
    x86_dispatch(start);
    x86_run();
    if (x86_cpu_idx >= 0 && x86_cpu_idx < 64)
        x86_cpu_dead[x86_cpu_idx] = 1;
    t_exit_armed = 0;
    if (g_verbose)
        fprintf(stderr, "x86: thread end   %08x eip %08x\n", start, c->eip);
    /* a thread that ends with eip == 0 unwound its stack and died silently;
     * that is how an async loader can leave its state machine "loading"
     * forever, so say so loudly. */
    if (c->eip != X86_RET_SENTINEL) {
        fprintf(stderr,
                "x86: thread %08x ended abnormally (eip=%08x esp=%08x "
                "entry=%08x ret=%08x)\n", start, c->eip, c->esp, c->entry_esp,
                c->esp ? M32(c->esp) : 0);
    }
    return 0;
}

/* ------------------------------------------------------------------- x87
 * The x87 register file is C `long double` (80-bit), so these entry points
 * stay in C.  The Rust module (`src/x86rt.rs`) exports everything else. */
#define FPU_C0 0x0100
#define FPU_C1 0x0200
#define FPU_C2 0x0400
#define FPU_C3 0x4000

long double x86_st_get(cpu_t *c, int i)
{
    return c->st[(c->top + i) & 7];
}

static void fpu_set_cc(cpu_t *c, uint32_t c0, uint32_t c1, uint32_t c2, uint32_t c3)
{
    c->fpu_cc = (uint16_t)((c0 ? FPU_C0 : 0) | (c1 ? FPU_C1 : 0) |
                           (c2 ? FPU_C2 : 0) | (c3 ? FPU_C3 : 0));
}

void x86_fld(cpu_t *c, long double v)
{
    c->top = (c->top - 1) & 7;
    c->st[c->top] = v;
    c->tag[c->top] = 1;
}

void x86_fld_mem(cpu_t *c, uint32_t ea, int bits)
{
    if (bits == 32) x86_fld(c, (long double)MF32(ea));
    else if (bits == 64) x86_fld(c, (long double)MF64(ea));
    else x86_fld(c, *(long double *)(MEM + ea));
}

void x86_fld_const(cpu_t *c, int which)
{
    switch (which) {
    case 0: x86_fld(c, 0.0L); break;
    case 1: x86_fld(c, 1.0L); break;
    case 2: x86_fld(c, 3.14159265358979323846264338327950288L); break;
    case 3: x86_fld(c, 0.301029995663981195213738894724493027L); break;
    case 4: x86_fld(c, 0.693147180559945309417232121458176568L); break;
    default: x86_fld(c, 1.44269504088896340735992468100189214L); break;
    }
}

void x86_fld_st(cpu_t *c, int i) { x86_fld(c, x86_st_get(c, i)); }

void x86_fild(cpu_t *c, uint32_t ea, int bits)
{
    switch (bits) {
    case 16: x86_fld(c, (long double)*(int16_t *)(MEM + ea)); break;
    case 32: x86_fld(c, (long double)*(int32_t *)(MEM + ea)); break;
    case 64: x86_fld(c, (long double)*(int64_t *)(MEM + ea)); break;
    default: x86_fld(c, (long double)*(int32_t *)(MEM + ea)); break;
    }
}

static long double fpu_pop(cpu_t *c)
{
    long double v = c->st[c->top];
    c->st[c->top] = 0.0L;
    c->tag[c->top] = 0;
    c->top = (c->top + 1) & 7;
    return v;
}

static long double fpu_round(long double v)
{
    long double r = nearbyintl(v);
    return r;
}

void x86_fst_mem(cpu_t *c, uint32_t ea, int bits, int pop)
{
    long double v = c->st[c->top];
    if (bits == 32) MF32(ea) = (float)v;
    else if (bits == 64) MF64(ea) = (double)v;
    else *(long double *)(MEM + ea) = v;
    if (pop) fpu_pop(c);
}

void x86_fist_mem(cpu_t *c, uint32_t ea, int bits, int pop)
{
    long double v = fpu_round(c->st[c->top]);
    long long iv = (long long)v;
    if (bits == 16) *(int16_t *)(MEM + ea) = (int16_t)iv;
    else if (bits == 32) *(int32_t *)(MEM + ea) = (int32_t)iv;
    else *(int64_t *)(MEM + ea) = iv;
    if (pop) fpu_pop(c);
}

void x86_fst_st(cpu_t *c, int i, int pop)
{
    /* FST/FSTP ST(i) copies the top *before* the pop, so a popping form leaves
     * the copy at ST(i-1) in the new numbering.  Computing the destination
     * after fpu_pop() wrote one slot too deep and kept the value that
     * `fstp st(i)` is meant to discard (the game uses it 99 times). */
    int slot = (c->top + i) & 7;
    long double v = c->st[c->top];
    c->st[slot] = v;
    c->tag[slot] = 1;
    if (pop)
        fpu_pop(c);
}

void x86_fxch(cpu_t *c, int i)
{
    int j = (c->top + i) & 7;
    long double v = c->st[c->top];
    c->st[c->top] = c->st[j];
    c->st[j] = v;
}

void x86_fchs(cpu_t *c) { c->st[c->top] = -c->st[c->top]; }
void x86_fabs(cpu_t *c) { c->st[c->top] = fabsl(c->st[c->top]); }
void x86_fsqrt(cpu_t *c) { c->st[c->top] = sqrtl(c->st[c->top]); }

void x86_fpu_arith(cpu_t *c, int op, int a, int b, int rev, int pop)
{
    long double x = x86_st_get(c, a);
    long double y = x86_st_get(c, b);
    long double r;
    if (rev) { long double t = x; x = y; y = t; }
    switch (op) {
    case 0: r = x + y; break;
    case 1: r = x - y; break;
    case 2: r = x * y; break;
    default: r = (y == 0.0L) ? HUGE_VALL : x / y; break;
    }
    if (pop) {
        /* Pop forms leave the result in the *destination* st(a) and then
         * discard st(0).  Writing to st(b) (= st0) and popping lost the
         * result of every `fmulp st(i)` / `faddp st(i)`. */
        c->st[(c->top + a) & 7] = r;
        c->tag[(c->top + a) & 7] = 1;
        fpu_pop(c);
    } else {
        c->st[(c->top + a) & 7] = r;
        c->tag[(c->top + a) & 7] = 1;
    }
}

void x86_fpu_arith_mem(cpu_t *c, int op, uint32_t ea, int bits, int rev, int pop)
{
    long double x = c->st[c->top];
    long double y;
    if (bits == 32) y = (long double)MF32(ea);
    else if (bits == 64) y = (long double)MF64(ea);
    else if (bits == 16) y = (long double)*(int16_t *)(MEM + ea);
    else if (bits == 80) y = *(long double *)(MEM + ea);
    else y = (long double)*(int32_t *)(MEM + ea);
    long double r;
    if (rev) { long double t = x; x = y; y = t; }
    switch (op) {
    case 0: r = x + y; break;
    case 1: r = x - y; break;
    case 2: r = x * y; break;
    default: r = (y == 0.0L) ? HUGE_VALL : x / y; break;
    }
    if (pop) fpu_pop(c);
    c->st[c->top] = r;
    c->tag[c->top] = 1;
}

void x86_fpu_cmp(cpu_t *c, int i, int pop2)
{
    long double a = c->st[c->top], b = x86_st_get(c, i);
    int u = (a != a) || (b != b);
    if (u) fpu_set_cc(c, 1, 0, 1, 1);
    else if (a > b) fpu_set_cc(c, 0, 0, 0, 0);
    else if (a < b) fpu_set_cc(c, 1, 0, 0, 0);
    else fpu_set_cc(c, 0, 0, 0, 1);
    if (pop2 >= 1) fpu_pop(c);
    if (pop2 >= 2) fpu_pop(c);
}

void x86_fpu_cmp_mem(cpu_t *c, uint32_t ea, int bits, int pop)
{
    long double a = c->st[c->top];
    long double b = bits == 32 ? (long double)MF32(ea) : (long double)MF64(ea);
    if (a > b) fpu_set_cc(c, 0, 0, 0, 0);
    else if (a < b) fpu_set_cc(c, 1, 0, 0, 0);
    else fpu_set_cc(c, 0, 0, 0, 1);
    if (pop) fpu_pop(c);
}

uint16_t x86_fpu_sw(cpu_t *c)
{
    return (uint16_t)(c->fpu_cc | ((c->top & 7) << 11) | (c->fpu_sw & 0x7F));
}

void x86_fldcw(cpu_t *c, uint16_t cw)
{
    c->fpu_cw = cw;
    switch ((cw >> 10) & 3) {
    case 0: fesetround(FE_TONEAREST); break;
    case 1: fesetround(FE_DOWNWARD); break;
    case 2: fesetround(FE_UPWARD); break;
    default: fesetround(FE_TOWARDZERO); break;
    }
}

void x86_fstenv(cpu_t *c, uint32_t ea)
{
    M32(ea) = c->fpu_cw;
    M32(ea + 4) = x86_fpu_sw(c);
    M32(ea + 8) = c->fpu_cc;
    M32(ea + 12) = 0;
    M32(ea + 16) = 0;
}

void x86_fldenv(cpu_t *c, uint32_t ea)
{
    x86_fldcw(c, (uint16_t)M32(ea));
    c->fpu_cc = (uint16_t)(M32(ea + 8) & 0x4700);
    c->fpu_sw = (uint16_t)(M32(ea + 4) & 0x7F);
}

void x86_fsave(cpu_t *c, uint32_t ea)
{
    x86_fstenv(c, ea);
    for (int i = 0; i < 8; i++) {
        long double *p = (long double *)(MEM + ea + 28 + i * 10);
        *p = c->st[(c->top + i) & 7];
    }
}

void x86_frstor(cpu_t *c, uint32_t ea)
{
    x86_fldenv(c, ea);
    for (int i = 0; i < 8; i++) {
        long double *p = (long double *)(MEM + ea + 28 + i * 10);
        c->st[(c->top + i) & 7] = *p;
        c->tag[(c->top + i) & 7] = 1;
    }
}

void x86_fsin(cpu_t *c) { c->st[c->top] = sinl(c->st[c->top]); fpu_set_cc(c, 0, 0, 1, 0); }
void x86_fcos(cpu_t *c) { c->st[c->top] = cosl(c->st[c->top]); fpu_set_cc(c, 0, 0, 1, 0); }

void x86_fptan(cpu_t *c)
{
    long double t = tanl(c->st[c->top]);
    x86_fld(c, t);
    x86_fld(c, 1.0L);
    fpu_set_cc(c, 0, 0, 1, 0);
}

void x86_fpatan(cpu_t *c)
{
    long double y = c->st[c->top];
    long double x = x86_st_get(c, 1);
    fpu_pop(c);
    c->st[c->top] = atan2l(y, x);
    fpu_set_cc(c, 0, 0, 1, 0);
}

void x86_fyl2x(cpu_t *c)
{
    long double y = c->st[c->top];
    long double x = x86_st_get(c, 1);
    fpu_pop(c);
    c->st[c->top] = y * log2l(x);
}

void x86_f2xm1(cpu_t *c) { c->st[c->top] = powl(2.0L, c->st[c->top]) - 1.0L; }
void x86_frndint(cpu_t *c) { c->st[c->top] = nearbyintl(c->st[c->top]); }

void x86_fscale(cpu_t *c)
{
    long double s = x86_st_get(c, 1);
    c->st[c->top] = ldexpl(c->st[c->top], (int)s);
}

void x86_fprem(cpu_t *c)
{
    long double a = c->st[c->top], b = x86_st_get(c, 1);
    long double q = truncl(a / b);
    long double r = a - q * b;
    c->st[c->top] = r;
    fpu_set_cc(c, 0, 0, 0, (fabsl(r) < fabsl(b) / 2) ? 1 : 0);
}

void x86_fxam(cpu_t *c)
{
    long double v = c->st[c->top];
    uint32_t c3 = 0, c2 = 0, c0 = 0;
    if (v == 0.0L) c3 = 1;
    else if (v != v) { c3 = 1; c2 = 1; c0 = 1; }
    else if (v < 0.0L) c0 = 1;
    fpu_set_cc(c, c0, 0, c2, c3);
}

void x86_fxtract(cpu_t *c)
{
    long double v = c->st[c->top];
    int e = 0;
    long double m = frexpl(v, &e);
    c->st[c->top] = (long double)e;
    x86_fld(c, m);
}
