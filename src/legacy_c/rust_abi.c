/* rust_abi.c - the last C shim of the Otomedius port.
 *
 * Everything portable has moved to Rust.  What is left here genuinely cannot
 * be expressed in safe Rust without faking guarantees:
 *
 *   - signal handlers: sigaction + siginfo_t + ucontext_t + backtrace(3);
 *   - one pthread watchdog that must run outside the Rust scheduler;
 *   - the emulated-thread trampoline, which needs setjmp/longjmp so
 *     ExitThread can unwind through the dispatcher;
 *   - the per-thread CPU index read directly from the signal handler;
 *   - SDL_PollEvent: SDL_Event is a 128-byte union whose member offsets are
 *     not part of SDL's stable API, so this one wrapper stays in C;
 *   - the x87 entry points: the register file is C `long double` (80-bit).
 *
 * The guest base (`MEM`), the logger switch, the per-thread import name and
 * the liveness array are Rust statics exported with the same symbol names, so
 * the code below simply `extern`s them.
 */
#define _GNU_SOURCE
#include "win32.h"

#include <math.h>
#include <fenv.h>
#include <setjmp.h>
#include <signal.h>
#include <execinfo.h>
#include <ucontext.h>
#include <unistd.h>
#include <pthread.h>
#include <SDL3/SDL.h>

extern int x86_thread_begin(uint32_t start, uint32_t param, uint32_t stack_top,
                            uint32_t teb);
extern int x86_thread_exit(void);
extern void x86_dump_threads(void);
extern volatile int x86_cpu_dead[64];
extern const char *x86_import_name[64];
extern int g_verbose;

/* Per-thread CPU index: the fault handler reads it from signal context, so it
 * stays a plain C TLS variable instead of a Rust thread_local. */
__thread int x86_cpu_idx = -1;
int oto_cpu_idx_get(void) { return x86_cpu_idx; }
void oto_cpu_idx_set(int v) { x86_cpu_idx = v; }

/* ------------------------------------------------------------- SDL events
 * SDL_Event layout is the only struct here that is not safe to mirror: the
 * union member offsets have changed between SDL releases.  One mailbox-style
 * shim keeps every reader in Rust. */
typedef struct {
    int type;       /* 0 none, 1 quit, 2 esc, 3 f11, 4 gpad, 5 pendown,
                       6 penmotion, 7 penup, 8 mousemove, 9 mousebtn, 10 mouseup */
    int key;
    float x, y;
    int button;
    uint32_t which;
} oto_event_t;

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

/* ------------------------------------------------------- signals/backtrace
 * SIGSEGV/SIGBUS/SIGFPE/SIGILL print the emulated registers plus a native
 * backtrace, then exit 139.  This needs siginfo_t, ucontext_t and execinfo,
 * none of which have a stable safe-Rust equivalent. */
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

/* --------------------------------------------------------------- watchdog
 * Diagnostic thread that prints the dispatch count and every thread's state
 * every two seconds.  It calls the Rust trace helper, which takes Rust locks,
 * so it must not run inside a Rust TLS destructor: a plain pthread is the
 * simplest correct home. */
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

/* ------------------------------------------------------- thread trampoline
 * ExitThread has to unwind through the dispatcher.  Calling pthread_exit()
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
