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
char *oto_win_host_path(const char *path) { return win_host_path(path); }
void oto_free(void *p) { free(p); }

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
