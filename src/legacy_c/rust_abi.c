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
#include <sys/mman.h>
#include <sys/time.h>
#include <time.h>
#include <pthread.h>

/* From entry_helpers.c; no public header yet. */
int x86_thread_exit(void);
void x86_tls_set(uint32_t idx, uint32_t v);
uint32_t x86_tls_get(uint32_t idx);

int g_verbose = 1; /* OTOMEDIUS_LOG=0 silences everything */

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
