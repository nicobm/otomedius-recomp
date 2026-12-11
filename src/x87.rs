//! x87 floating-point support for the recompiled guest.
//!
//! The guest register file lives in [`Cpu::st`]: eight 16-byte slots holding an
//! 80-bit extended value in their low ten bytes (little endian, explicit
//! integer bit in the 64-bit significand).  Every operation here loads its
//! operands from those slots into the hardware x87 stack, performs the
//! operation there, and stores the 80-bit result back.  The hardware stack is
//! always left at the same depth it was found at, so native Rust/libc code
//! around the emulator never sees a stray value.
//!
//! Transcendentals call the libc 80-bit routines through the small
//! naked trampolines at the bottom of this file.  On x86-64 System V a
//! 80-bit *argument* lives in 16 bytes of stack space and the *result*
//! is returned in `st(0)`; a naked trampoline is the only way to express that
//! from Rust, which has no `f80` type.  The trampolines are architecture
//! specific on purpose: this crate only builds for the x86-64 Linux target of
//! the original game.
//!
//! # Safety
//!
//! Every public entry point is an `extern "C"` function reached from generated
//! guest code.  It trusts the caller for the same things the original implementation
//! did: `c` points at the current thread's live `Cpu`, guest addresses are
//! inside the resident 4 GiB mapping, and `i`/`bits` came from a decoder.
//! Inline assembly is used only for x87 stack operations and for alignment-safe
//! calls into libm; no Rust reference is held across a guest callback.

use crate::x86rt::{Cpu, F80};
use core::arch::{asm, naked_asm};
use core::ptr;

const FPU_C0: u16 = 0x0100;
const FPU_C1: u16 = 0x0200;
const FPU_C2: u16 = 0x0400;
const FPU_C3: u16 = 0x4000;

const POS_INF: F80 = F80([
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80,
    0xff, 0x7f, 0, 0, 0, 0, 0, 0,
]);
const ZERO: F80 = F80([0; 16]);
const ONE: F80 = F80([
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80,
    0xff, 0x3f, 0, 0, 0, 0, 0, 0,
]);
const TWO: F80 = F80([
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80,
    0x00, 0x40, 0, 0, 0, 0, 0, 0,
]);
// `fldpi`, `fldlg2`, `fldln2`, `fldl2e` constants as the original literals.
const PI: F80 = F80([
    0x35, 0xc2, 0x68, 0x21, 0xa2, 0xda, 0x0f, 0xc9,
    0x00, 0x40, 0, 0, 0, 0, 0, 0,
]);
const LG2: F80 = F80([
    0x99, 0xf7, 0xcf, 0xfb, 0x84, 0x9a, 0x20, 0x9a,
    0xfd, 0x3f, 0, 0, 0, 0, 0, 0,
]);
const LN2: F80 = F80([
    0xac, 0x79, 0xcf, 0xd1, 0xf7, 0x17, 0x72, 0xb1,
    0xfe, 0x3f, 0, 0, 0, 0, 0, 0,
]);
const L2E: F80 = F80([
    0xbc, 0xf0, 0x17, 0x5c, 0x29, 0x3b, 0xaa, 0xb8,
    0xff, 0x3f, 0, 0, 0, 0, 0, 0,
]);

#[inline]
unsafe fn mem_ptr(ea: u32) -> *mut u8 {
    // SAFETY: the caller guarantees `ea` is inside the resident guest mapping.
    unsafe { crate::abi::MEM.add(ea as usize) }
}

#[inline]
unsafe fn slot(c: *mut Cpu, i: i32) -> *mut F80 {
    let top = unsafe { (*c).top } as i32;
    let index = ((top + i) & 7) as usize;
    unsafe { core::ptr::addr_of_mut!((*c).st[index]) }
}

#[inline]
unsafe fn get(c: *mut Cpu, i: i32) -> F80 {
    unsafe { *slot(c, i) }
}

#[inline]
unsafe fn put(c: *mut Cpu, index: usize, value: &F80) {
    unsafe {
        ptr::copy_nonoverlapping(
            value as *const F80 as *const u8,
            core::ptr::addr_of_mut!((*c).st[index]) as *mut u8,
            16,
        );
        (*c).tag[index] = 1;
    }
}

#[inline]
unsafe fn set_cc(c: *mut Cpu, c0: bool, c1: bool, c2: bool, c3: bool) {
    let mut bits = 0u16;
    if c0 {
        bits |= FPU_C0;
    }
    if c1 {
        bits |= FPU_C1;
    }
    if c2 {
        bits |= FPU_C2;
    }
    if c3 {
        bits |= FPU_C3;
    }
    unsafe { (*c).fpu_cc = bits };
}

#[inline]
fn parts(v: &F80) -> (u64, u16) {
    let mant = u64::from_le_bytes(v.0[0..8].try_into().unwrap());
    let se = u16::from_le_bytes(v.0[8..10].try_into().unwrap());
    (mant, se)
}

#[inline]
fn from_parts(mant: u64, se: u16) -> F80 {
    let mut bytes = [0u8; 16];
    bytes[0..8].copy_from_slice(&mant.to_le_bytes());
    bytes[8..10].copy_from_slice(&se.to_le_bytes());
    F80(bytes)
}

#[inline]
fn from_i64(value: i64) -> F80 {
    // |value| is small (an exponent), so splitting it bit by bit is exact.
    if value == 0 {
        return ZERO;
    }
    let negative = value < 0;
    let mut magnitude = if negative {
        (value as i128).unsigned_abs() as u128
    } else {
        value as u128
    };
    let mut shift = 0u32;
    while magnitude >= (1u128 << 63) {
        magnitude >>= 1;
        shift += 1;
    }
    let bits = 64 - (magnitude as u64).leading_zeros();
    let mant = magnitude << (64 - bits);
    let exponent = 0x3fff + (bits as i32 - 1) + shift as i32;
    let mut se = exponent as u16;
    if negative {
        se |= 0x8000;
    }
    from_parts(mant as u64, se)
}

#[inline]
fn is_zero(v: &F80) -> bool {
    let (mant, se) = parts(v);
    (se & 0x7fff) == 0 && mant == 0
}

#[inline]
fn is_nan(v: &F80) -> bool {
    let (mant, se) = parts(v);
    (se & 0x7fff) == 0x7fff && mant != 0x8000_0000_0000_0000
}

#[inline]
fn is_negative(v: &F80) -> bool {
    parts(v).1 & 0x8000 != 0
}

/// Exact ordering of two non-NaN extended values; -1, 0 or 1.
fn cmp80(a: &F80, b: &F80) -> i32 {
    let (ma, sa) = parts(a);
    let (mb, sb) = parts(b);
    let za = (sa & 0x7fff) == 0 && ma == 0;
    let zb = (sb & 0x7fff) == 0 && mb == 0;
    if za && zb {
        return 0;
    }
    let na = sa & 0x8000 != 0;
    let nb = sb & 0x8000 != 0;
    if na != nb {
        return if na { -1 } else { 1 };
    }
    let ka = ((sa & 0x7fff) as u128) << 64 | ma as u128;
    let kb = ((sb & 0x7fff) as u128) << 64 | mb as u128;
    let order = if ka < kb {
        -1
    } else if ka > kb {
        1
    } else {
        0
    };
    if na {
        -order
    } else {
        order
    }
}

/* ----------------------------------------------------------- hardware ops */

enum Arith {
    Add,
    Sub,
    Mul,
    Div,
}

/// `out = x <op> y`, using the current hardware rounding mode.
unsafe fn raw_op(x: &F80, y: &F80, op: Arith, out: *mut F80) {
    unsafe {
        ptr::write_bytes(out as *mut u8, 0, 16);
        match op {
            Arith::Add => asm!(
                "fld tbyte ptr [{x}]",
                "fld tbyte ptr [{y}]",
                "faddp st(1), st(0)",
                "fstp tbyte ptr [{out}]",
                x = in(reg) x, y = in(reg) y, out = in(reg) out,
                options(nostack, preserves_flags),
            ),
            Arith::Sub => asm!(
                "fld tbyte ptr [{x}]",
                "fld tbyte ptr [{y}]",
                "fsubp st(1), st(0)",
                "fstp tbyte ptr [{out}]",
                x = in(reg) x, y = in(reg) y, out = in(reg) out,
                options(nostack, preserves_flags),
            ),
            Arith::Mul => asm!(
                "fld tbyte ptr [{x}]",
                "fld tbyte ptr [{y}]",
                "fmulp st(1), st(0)",
                "fstp tbyte ptr [{out}]",
                x = in(reg) x, y = in(reg) y, out = in(reg) out,
                options(nostack, preserves_flags),
            ),
            Arith::Div => asm!(
                "fld tbyte ptr [{x}]",
                "fld tbyte ptr [{y}]",
                "fdivp st(1), st(0)",
                "fstp tbyte ptr [{out}]",
                x = in(reg) x, y = in(reg) y, out = in(reg) out,
                options(nostack, preserves_flags),
            ),
        }
    }
}

unsafe fn div_checked(x: &F80, y: &F80) -> F80 {
    let mut out = ZERO;
    unsafe { raw_op(x, y, Arith::Div, &mut out) };
    out
}

unsafe fn add(x: &F80, y: &F80) -> F80 {
    let mut out = ZERO;
    unsafe { raw_op(x, y, Arith::Add, &mut out) };
    out
}

unsafe fn sub(x: &F80, y: &F80) -> F80 {
    let mut out = ZERO;
    unsafe { raw_op(x, y, Arith::Sub, &mut out) };
    out
}

unsafe fn mul(x: &F80, y: &F80) -> F80 {
    let mut out = ZERO;
    unsafe { raw_op(x, y, Arith::Mul, &mut out) };
    out
}

unsafe fn fabs(x: &F80) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fld tbyte ptr [{x}]",
            "fabs",
            "fstp tbyte ptr [{out}]",
            x = in(reg) x, out = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

unsafe fn fchs(x: &F80) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fld tbyte ptr [{x}]",
            "fchs",
            "fstp tbyte ptr [{out}]",
            x = in(reg) x, out = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

/// Apply the rounding-control bits of the guest control word to the hardware
/// x87 unit while keeping extended precision (which is what `fesetround` did
/// for the original implementation).
unsafe fn apply_rounding(cw: u16) {
    let mut hw: u16 = 0;
    let mut mxcsr: u32 = 0;
    unsafe {
        asm!("fnstcw word ptr [{p}]", p = in(reg) &mut hw, options(nostack, preserves_flags));
        hw = (hw & !0x0c00) | (cw & 0x0c00);
        asm!("fldcw word ptr [{p}]", p = in(reg) &hw, options(nostack, preserves_flags));

        // `fesetround` also updated MXCSR, which the generated SSE path uses;
        // x87 bits 10-11 map to MXCSR bits 13-14 with the same encoding.
        asm!("stmxcsr dword ptr [{p}]", p = in(reg) &mut mxcsr, options(nostack, preserves_flags));
        mxcsr = (mxcsr & !0x6000) | (((cw as u32) & 0x0c00) << 3);
        asm!("ldmxcsr dword ptr [{p}]", p = in(reg) &mxcsr, options(nostack, preserves_flags));
    }
}

/* ---------------------------------------------------------- libm bridges */

unsafe extern "C" {
    fn sinl();
    fn cosl();
    fn tanl();
    fn atan2l();
    fn log2l();
    fn powl();
    fn ldexpl();
    fn nearbyintl();
    fn frexpl();
    fn sqrtl();
}

/// `out = f(x)`; `x` is passed in 16 bytes of stack space, the result comes
/// back in `st(0)`.
#[unsafe(naked)]
unsafe extern "C" fn call_ld1(_f: *const (), _x: *const F80, _out: *mut F80) {
    naked_asm!(
        "push rbx",
        "mov rbx, rdx",
        "sub rsp, 16",
        "mov rax, qword ptr [rsi]",
        "mov qword ptr [rsp], rax",
        "mov rax, qword ptr [rsi + 8]",
        "mov qword ptr [rsp + 8], rax",
        "call rdi",
        "fstp tbyte ptr [rbx]",
        "add rsp, 16",
        "pop rbx",
        "ret",
    );
}

/// `out = f(y, x)` (first 80-bit value in `y`, second in `x`).
#[unsafe(naked)]
unsafe extern "C" fn call_ld2(_f: *const (), _y: *const F80, _x: *const F80, _out: *mut F80) {
    naked_asm!(
        "push rbx",
        "mov rbx, rcx",
        "sub rsp, 32",
        "mov rax, qword ptr [rsi]",
        "mov qword ptr [rsp], rax",
        "mov rax, qword ptr [rsi + 8]",
        "mov qword ptr [rsp + 8], rax",
        "mov rax, qword ptr [rdx]",
        "mov qword ptr [rsp + 16], rax",
        "mov rax, qword ptr [rdx + 8]",
        "mov qword ptr [rsp + 24], rax",
        "call rdi",
        "fstp tbyte ptr [rbx]",
        "add rsp, 32",
        "pop rbx",
        "ret",
    );
}

/// `out = f(x, n)` where `n` is the first integer argument (`edi`).
#[unsafe(naked)]
unsafe extern "C" fn call_ld_int(_n: i32, _f: *const (), _x: *const F80, _out: *mut F80) {
    naked_asm!(
        "push rbx",
        "mov rbx, rcx",
        "sub rsp, 16",
        "mov rax, qword ptr [rdx]",
        "mov qword ptr [rsp], rax",
        "mov rax, qword ptr [rdx + 8]",
        "mov qword ptr [rsp + 8], rax",
        "call rsi",
        "fstp tbyte ptr [rbx]",
        "add rsp, 16",
        "pop rbx",
        "ret",
    );
}

/// `out = f(x, exp_out)` where `exp_out` is the first integer argument.
#[unsafe(naked)]
unsafe extern "C" fn call_ld_ptr(
    _exp_out: *mut i32,
    _f: *const (),
    _x: *const F80,
    _out: *mut F80,
) {
    naked_asm!(
        "push rbx",
        "mov rbx, rcx",
        "sub rsp, 16",
        "mov rax, qword ptr [rdx]",
        "mov qword ptr [rsp], rax",
        "mov rax, qword ptr [rdx + 8]",
        "mov qword ptr [rsp + 8], rax",
        "call rsi",
        "fstp tbyte ptr [rbx]",
        "add rsp, 16",
        "pop rbx",
        "ret",
    );
}

unsafe fn libm1(f: *const (), x: &F80) -> F80 {
    let mut out = ZERO;
    unsafe { call_ld1(f, x, &mut out) };
    out
}

unsafe fn libm2(f: *const (), y: &F80, x: &F80) -> F80 {
    let mut out = ZERO;
    unsafe { call_ld2(f, y, x, &mut out) };
    out
}

unsafe fn libm_int(f: *const (), x: &F80, n: i32) -> F80 {
    let mut out = ZERO;
    unsafe { call_ld_int(n, f, x, &mut out) };
    out
}

unsafe fn round80(x: &F80) -> F80 {
    unsafe { libm1(nearbyintl as *const (), x) }
}

/* ----------------------------------------------------------- memory loads */

unsafe fn load_f32(ea: u32) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fld dword ptr [{p}]",
            "fstp tbyte ptr [{o}]",
            p = in(reg) mem_ptr(ea), o = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

unsafe fn load_f64(ea: u32) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fld qword ptr [{p}]",
            "fstp tbyte ptr [{o}]",
            p = in(reg) mem_ptr(ea), o = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

unsafe fn load_i16(ea: u32) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fild word ptr [{p}]",
            "fstp tbyte ptr [{o}]",
            p = in(reg) mem_ptr(ea), o = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

unsafe fn load_i32(ea: u32) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fild dword ptr [{p}]",
            "fstp tbyte ptr [{o}]",
            p = in(reg) mem_ptr(ea), o = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

unsafe fn load_i64(ea: u32) -> F80 {
    let mut out = ZERO;
    unsafe {
        asm!(
            "fild qword ptr [{p}]",
            "fstp tbyte ptr [{o}]",
            p = in(reg) mem_ptr(ea), o = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

unsafe fn load_mem80(ea: u32) -> F80 {
    let mut out = ZERO;
    unsafe { ptr::copy_nonoverlapping(mem_ptr(ea), out.0.as_mut_ptr(), 10) };
    out
}

/* ------------------------------------------------------------- entry points */

#[unsafe(no_mangle)]
pub extern "C" fn x86_st_get(c: *mut Cpu, i: i32) -> f64 {
    // SAFETY: `c` is the calling emulated thread's live CPU.
    let value = unsafe { get(c, i) };
    let mut out = 0f64;
    unsafe {
        asm!(
            "fld tbyte ptr [{v}]",
            "fstp qword ptr [{o}]",
            v = in(reg) &value, o = in(reg) &mut out,
            options(nostack, preserves_flags),
        );
    }
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fld(c: *mut Cpu, v: f64) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let mut value = ZERO;
        asm!(
            "fld qword ptr [{v}]",
            "fstp tbyte ptr [{o}]",
            v = in(reg) &v, o = in(reg) &mut value,
            options(nostack, preserves_flags),
        );
        let top = ((*c).top as i32 - 1) & 7;
        (*c).top = top as i8;
        put(c, top as usize, &value);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fld_mem(c: *mut Cpu, ea: u32, bits: i32) {
    // SAFETY: see `x86_st_get`; `ea` is a decoded guest address.
    unsafe {
        let value = match bits {
            32 => load_f32(ea),
            64 => load_f64(ea),
            _ => load_mem80(ea),
        };
        let top = ((*c).top as i32 - 1) & 7;
        (*c).top = top as i8;
        put(c, top as usize, &value);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fld_const(c: *mut Cpu, which: i32) {
    let value = match which {
        0 => ZERO,
        1 => ONE,
        2 => PI,
        3 => LG2,
        4 => LN2,
        6 => {
            let mut l2t = ZERO;
            // SAFETY: `l2t` is a valid aligned stack buffer for 10-byte F80 store.
            unsafe {
                asm!(
                    "fldl2t",
                    "fstp tbyte ptr [{o}]",
                    o = in(reg) &mut l2t,
                    options(nostack, preserves_flags),
                );
            }
            l2t
        }
        _ => L2E,
    };
    // SAFETY: see `x86_st_get`.
    unsafe {
        let top = ((*c).top as i32 - 1) & 7;
        (*c).top = top as i8;
        put(c, top as usize, &value);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fld_st(c: *mut Cpu, i: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = get(c, i);
        let top = ((*c).top as i32 - 1) & 7;
        (*c).top = top as i8;
        put(c, top as usize, &value);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fild(c: *mut Cpu, ea: u32, bits: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = match bits {
            16 => load_i16(ea),
            32 => load_i32(ea),
            64 => load_i64(ea),
            _ => load_i32(ea),
        };
        let top = ((*c).top as i32 - 1) & 7;
        (*c).top = top as i8;
        put(c, top as usize, &value);
    }
}

/// Pop the emulated top of stack and return its value.
unsafe fn fpu_pop(c: *mut Cpu) -> F80 {
    unsafe {
        let top = (*c).top as i32;
        let value = get(c, 0);
        let index = (top & 7) as usize;
        (*c).st[index] = ZERO;
        (*c).tag[index] = 0;
        (*c).top = ((top + 1) & 7) as i8;
        value
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fst_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = get(c, 0);
        match bits {
            32 => asm!(
                "fld tbyte ptr [{v}]",
                "fstp dword ptr [{p}]",
                v = in(reg) &value, p = in(reg) mem_ptr(ea),
                options(nostack, preserves_flags),
            ),
            64 => asm!(
                "fld tbyte ptr [{v}]",
                "fstp qword ptr [{p}]",
                v = in(reg) &value, p = in(reg) mem_ptr(ea),
                options(nostack, preserves_flags),
            ),
            _ => ptr::copy_nonoverlapping(value.0.as_ptr(), mem_ptr(ea), 10),
        }
        if pop != 0 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fist_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = round80(&get(c, 0));
        let p = mem_ptr(ea);
        // Do the conversion at the destination width: narrowing an i64 in
        // Rust truncates, while x87 stores the integer indefinite value when
        // the result does not fit the 16/32-bit destination.
        match bits {
            16 => asm!(
                "fld tbyte ptr [{v}]",
                "fistp word ptr [{p}]",
                v = in(reg) &value, p = in(reg) p,
                options(nostack, preserves_flags),
            ),
            32 => asm!(
                "fld tbyte ptr [{v}]",
                "fistp dword ptr [{p}]",
                v = in(reg) &value, p = in(reg) p,
                options(nostack, preserves_flags),
            ),
            _ => asm!(
                "fld tbyte ptr [{v}]",
                "fistp qword ptr [{p}]",
                v = in(reg) &value, p = in(reg) p,
                options(nostack, preserves_flags),
            ),
        }
        if pop != 0 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fistt_mem(c: *mut Cpu, ea: u32, bits: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = get(c, 0);
        let p = mem_ptr(ea);
        let mut hw: u16 = 0;
        asm!("fnstcw word ptr [{p}]", p = in(reg) &mut hw, options(nostack, preserves_flags));
        let trunc_cw = hw | 0x0c00;
        asm!("fldcw word ptr [{p}]", p = in(reg) &trunc_cw, options(nostack, preserves_flags));
        match bits {
            16 => asm!(
                "fld tbyte ptr [{v}]",
                "fistp word ptr [{p}]",
                v = in(reg) &value, p = in(reg) p,
                options(nostack, preserves_flags),
            ),
            32 => asm!(
                "fld tbyte ptr [{v}]",
                "fistp dword ptr [{p}]",
                v = in(reg) &value, p = in(reg) p,
                options(nostack, preserves_flags),
            ),
            _ => asm!(
                "fld tbyte ptr [{v}]",
                "fistp qword ptr [{p}]",
                v = in(reg) &value, p = in(reg) p,
                options(nostack, preserves_flags),
            ),
        }
        asm!("fldcw word ptr [{p}]", p = in(reg) &hw, options(nostack, preserves_flags));
        fpu_pop(c);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fst_st(c: *mut Cpu, i: i32, pop: i32) {
    // SAFETY: see `x86_st_get`.  FST/FSTP ST(i) copies the top *before* the
    // pop, so a popping form leaves the copy at ST(i-1) in the new numbering.
    unsafe {
        let top = (*c).top as i32;
        let destination = ((top + i) & 7) as usize;
        let value = get(c, 0);
        (*c).st[destination] = value;
        (*c).tag[destination] = 1;
        if pop != 0 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fxch(c: *mut Cpu, i: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let top = (*c).top as i32;
        let other = ((top + i) & 7) as usize;
        let first = (top & 7) as usize;
        let value = (*c).st[first];
        (*c).st[first] = (*c).st[other];
        (*c).st[other] = value;
        let tag = (*c).tag[first];
        (*c).tag[first] = (*c).tag[other];
        (*c).tag[other] = tag;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fchs(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = fchs(&get(c, 0));
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fabs(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = fabs(&get(c, 0));
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fsqrt(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = libm1(sqrtl as *const (), &get(c, 0));
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_arith(c: *mut Cpu, op: i32, a: i32, b: i32, rev: i32, pop: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let first = get(c, a);
        let second = get(c, b);
        let (x, y) = if rev != 0 {
            (second, first)
        } else {
            (first, second)
        };
        let result = match op {
            0 => add(&x, &y),
            1 => sub(&x, &y),
            2 => mul(&x, &y),
            // A zero denominator always produced +inf in the original shim.
            _ => div_checked(&x, &y),
        };
        // Pop forms leave the result in the destination st(a) and then discard
        // st(0); writing to st(b) and popping lost the result of fmulp/faddp.
        let top = (*c).top as i32;
        put(c, ((top + a) & 7) as usize, &result);
        if pop != 0 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_arith_mem(
    c: *mut Cpu,
    op: i32,
    ea: u32,
    bits: i32,
    rev: i32,
    pop: i32,
) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let first = get(c, 0);
        let second = match bits {
            32 => load_f32(ea),
            64 => load_f64(ea),
            16 => load_i16(ea),
            80 => load_mem80(ea),
            _ => load_i32(ea),
        };
        let (x, y) = if rev != 0 {
            (second, first)
        } else {
            (first, second)
        };
        let result = match op {
            0 => add(&x, &y),
            1 => sub(&x, &y),
            2 => mul(&x, &y),
            _ => div_checked(&x, &y),
        };
        if pop != 0 {
            fpu_pop(c);
        }
        let top = (*c).top as usize & 7;
        (*c).st[top] = result;
        (*c).tag[top] = 1;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_iarith_mem(
    c: *mut Cpu,
    op: i32,
    ea: u32,
    bits: i32,
    rev: i32,
) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let first = get(c, 0);
        let second = match bits {
            16 => load_i16(ea),
            _ => load_i32(ea),
        };
        let (x, y) = if rev != 0 {
            (second, first)
        } else {
            (first, second)
        };
        let result = match op {
            0 => add(&x, &y),
            1 => sub(&x, &y),
            2 => mul(&x, &y),
            _ => div_checked(&x, &y),
        };
        let top = (*c).top as usize & 7;
        (*c).st[top] = result;
        (*c).tag[top] = 1;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_cmp(c: *mut Cpu, i: i32, pop2: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let a = get(c, 0);
        // A negative index is the FTST sentinel: compare ST(0) with +0.0
        // without pushing a temporary or changing the stack depth.
        let b = if i < 0 { ZERO } else { get(c, i) };
        if is_nan(&a) || is_nan(&b) {
            set_cc(c, true, false, true, true);
        } else {
            match cmp80(&a, &b) {
                1 => set_cc(c, false, false, false, false),
                -1 => set_cc(c, true, false, false, false),
                _ => set_cc(c, false, false, false, true),
            }
        }
        if pop2 >= 1 {
            fpu_pop(c);
        }
        if pop2 >= 2 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_cmp_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let a = get(c, 0);
        // Only FICOM/FICOMP have a 16-bit memory form, and it is an integer.
        // bits == 32 stays ambiguous (m32fp or m32int) and keeps the old
        // float interpretation until the decoder distinguishes them.
        let b = match bits {
            16 => load_i16(ea),
            32 => load_f32(ea),
            _ => load_f64(ea),
        };
        if is_nan(&a) || is_nan(&b) {
            set_cc(c, true, false, true, true);
        } else {
            match cmp80(&a, &b) {
                1 => set_cc(c, false, false, false, false),
                -1 => set_cc(c, true, false, false, false),
                _ => set_cc(c, false, false, false, true),
            }
        }
        if pop != 0 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_icmp_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let a = get(c, 0);
        let b = match bits {
            16 => load_i16(ea),
            _ => load_i32(ea),
        };
        if is_nan(&a) || is_nan(&b) {
            set_cc(c, true, false, true, true);
        } else {
            match cmp80(&a, &b) {
                1 => set_cc(c, false, false, false, false),
                -1 => set_cc(c, true, false, false, false),
                _ => set_cc(c, false, false, false, true),
            }
        }
        if pop != 0 {
            fpu_pop(c);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpu_sw(c: *mut Cpu) -> u32 {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let top = (*c).top as u16 & 7;
        ((*c).fpu_cc | (top << 11) | ((*c).fpu_sw & 0x7f)) as u32
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fldcw(c: *mut Cpu, cw: u32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        (*c).fpu_cw = cw as u16;
        apply_rounding(cw as u16);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fstenv(c: *mut Cpu, ea: u32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let sw = x86_fpu_sw(c);
        let mut tw = 0u16;
        for r in 0..8usize {
            let code = if (*c).tag[r] == 0 {
                3u16
            } else {
                let (mant, se) = parts(&(*c).st[r]);
                let exp = se & 0x7fff;
                if exp == 0 && mant == 0 {
                    1
                } else if exp == 0x7fff || exp == 0 || (mant & 0x8000_0000_0000_0000) == 0 {
                    2
                } else {
                    0
                }
            };
            tw |= code << (r * 2);
        }
        ptr::write_unaligned(mem_ptr(ea) as *mut u32, (*c).fpu_cw as u32);
        ptr::write_unaligned(mem_ptr(ea + 4) as *mut u32, sw);
        ptr::write_unaligned(mem_ptr(ea + 8) as *mut u32, tw as u32);
        ptr::write_unaligned(mem_ptr(ea + 12) as *mut u32, 0);
        ptr::write_unaligned(mem_ptr(ea + 16) as *mut u32, 0);
        ptr::write_unaligned(mem_ptr(ea + 20) as *mut u32, 0);
        ptr::write_unaligned(mem_ptr(ea + 24) as *mut u32, 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fldenv(c: *mut Cpu, ea: u32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let cw = ptr::read_unaligned(mem_ptr(ea) as *const u32);
        x86_fldcw(c, cw);
        let sw = ptr::read_unaligned(mem_ptr(ea + 4) as *const u32) as u16;
        let tw = ptr::read_unaligned(mem_ptr(ea + 8) as *const u32) as u16;
        (*c).fpu_cc = sw & 0x4700;
        (*c).fpu_sw = sw & 0x7f;
        // FLDENV loads the whole status word, including TOP in bits 11-13;
        // FRSTOR then indexes its register image relative to that TOP.
        (*c).top = ((sw >> 11) & 7) as i8;
        for r in 0..8usize {
            (*c).tag[r] = u8::from(((tw >> (r * 2)) & 3) != 3);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fsave(c: *mut Cpu, ea: u32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        x86_fstenv(c, ea);
        for i in 0..8 {
            let value = get(c, i);
            // The 32-bit x87 environment puts the register file at +28 and
            // stores each value in ten bytes, so the stride is ten.
            ptr::copy_nonoverlapping(
                value.0.as_ptr(),
                mem_ptr(ea + 28 + i as u32 * 10),
                10,
            );
        }
        // FSAVE re-initializes the FPU (FINIT) after saving state.
        (*c).top = 0;
        (*c).tag = [0; 8];
        (*c).st = [ZERO; 8];
        (*c).fpu_cw = 0x037f;
        (*c).fpu_sw = 0;
        (*c).fpu_cc = 0;
        apply_rounding(0x037f);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_frstor(c: *mut Cpu, ea: u32) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        x86_fldenv(c, ea);
        let top = (*c).top as i32;
        for i in 0..8 {
            let value = load_mem80(ea + 28 + i as u32 * 10);
            let index = ((top + i) & 7) as usize;
            (*c).st[index] = value;
            (*c).tag[index] = 1;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fsin(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = libm1(sinl as *const (), &get(c, 0));
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
        set_cc(c, false, false, false, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fcos(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = libm1(cosl as *const (), &get(c, 0));
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
        set_cc(c, false, false, false, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fptan(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = libm1(tanl as *const (), &get(c, 0));
        // FPTAN replaces ST(0) with tan(ST(0)), then pushes 1.0 onto the stack.
        let top0 = (*c).top as usize & 7;
        put(c, top0, &value);
        let top1 = ((*c).top as i32 - 1) & 7;
        (*c).top = top1 as i8;
        put(c, top1 as usize, &ONE);
        set_cc(c, false, false, false, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fpatan(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        // FPATAN computes atan2(ST(1), ST(0)) and pops the stack.
        let y = get(c, 1);
        let x = get(c, 0);
        let value = libm2(atan2l as *const (), &y, &x);
        fpu_pop(c);
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
        (*c).tag[top] = 1;
        set_cc(c, false, false, false, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fyl2x(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        // FYL2X computes ST(1) * log2(ST(0)) and pops the stack.
        let y = get(c, 1);
        let x = get(c, 0);
        let log = libm1(log2l as *const (), &x);
        let value = mul(&y, &log);
        fpu_pop(c);
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
        (*c).tag[top] = 1;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_f2xm1(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let power = libm2(powl as *const (), &TWO, &get(c, 0));
        let value = sub(&power, &ONE);
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_frndint(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = round80(&get(c, 0));
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fscale(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let exponent = (*c).st[((*c).top as i32 + 1 & 7) as usize];
        let mut scale = 0f64;
        asm!(
            "fld tbyte ptr [{v}]",
            "fstp qword ptr [{o}]",
            v = in(reg) &exponent, o = in(reg) &mut scale,
            options(nostack, preserves_flags),
        );
        let value = libm_int(ldexpl as *const (), &get(c, 0), scale as i32);
        let top = (*c).top as usize & 7;
        (*c).st[top] = value;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fprem(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let a = get(c, 0);
        let b = get(c, 1);
        let mut out = ZERO;
        let mut sw: u16;
        // FPREM is exact and derives C0/C1/C2/C3 from the truncated
        // quotient; the host instruction also retries partial reductions via
        // C2, which the old one-shot approximation never set.  Load b first
        // so the dividend a is in ST(0) and the divisor b in ST(1).
        asm!(
            "fld tbyte ptr [{b}]",
            "fld tbyte ptr [{a}]",
            "fprem",
            "fnstsw ax",
            "fstp tbyte ptr [{out}]",
            "fstp st(0)",
            lateout("ax") sw,
            b = in(reg) &b, a = in(reg) &a, out = in(reg) &mut out,
            options(nostack),
        );
        let top = (*c).top as usize & 7;
        (*c).st[top] = out;
        set_cc(
            c,
            sw & FPU_C0 != 0,
            sw & FPU_C1 != 0,
            sw & FPU_C2 != 0,
            sw & FPU_C3 != 0,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fprem1(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let a = get(c, 0);
        let b = get(c, 1);
        let mut out = ZERO;
        let mut sw: u16;
        asm!(
            "fld tbyte ptr [{b}]",
            "fld tbyte ptr [{a}]",
            "fprem1",
            "fnstsw ax",
            "fstp tbyte ptr [{out}]",
            "fstp st(0)",
            lateout("ax") sw,
            b = in(reg) &b, a = in(reg) &a, out = in(reg) &mut out,
            options(nostack),
        );
        let top = (*c).top as usize & 7;
        (*c).st[top] = out;
        set_cc(
            c,
            sw & FPU_C0 != 0,
            sw & FPU_C1 != 0,
            sw & FPU_C2 != 0,
            sw & FPU_C3 != 0,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fxam(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let top_idx = (*c).top as usize & 7;
        let value = get(c, 0);
        let (mant, se) = parts(&value);
        let exp = se & 0x7fff;
        let sign = se & 0x8000 != 0;
        if (*c).tag[top_idx] == 0 {
            set_cc(c, true, sign, false, true); // empty: C3=1, C2=0, C0=1
            return;
        }
        let integer_bit = mant & 0x8000_0000_0000_0000 != 0;
        // FXAM puts the sign in C1 (not C0) and encodes the class in
        // C3,C2,C0: NaN 001, infinity 011, zero 100, denormal 110.
        let (c0, c2, c3) = if exp == 0x7fff {
            if !integer_bit {
                (false, false, false) // unsupported (pseudo-NaN/infinity)
            } else if mant == 0x8000_0000_0000_0000 {
                (true, true, false) // infinity
            } else {
                (true, false, false) // NaN
            }
        } else if exp == 0 {
            if mant == 0 {
                (false, false, true) // zero
            } else {
                (false, true, true) // denormal
            }
        } else if integer_bit {
            (false, true, false) // normal
        } else {
            (false, false, false) // unsupported (unnormal)
        };
        set_cc(c, c0, sign, c2, c3);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_fxtract(c: *mut Cpu) {
    // SAFETY: see `x86_st_get`.
    unsafe {
        let value = get(c, 0);
        if is_nan(&value) {
            let top = ((*c).top as i32 - 1) & 7;
            (*c).top = top as i8;
            put(c, top as usize, &value);
            return;
        }
        let (mant, se) = parts(&value);
        let infinite = (se & 0x7fff) == 0x7fff && mant == 0x8000_0000_0000_0000;
        if is_zero(&value) || infinite {
            // With the divide-by-zero exception masked, FXTRACT(0) yields a
            // -inf exponent and a signed zero; FXTRACT(inf) preserves the inf
            // in both halves.  frexpl() does not produce those exponents.
            let exponent = if infinite {
                POS_INF
            } else {
                from_parts(0x8000_0000_0000_0000, 0xffff)
            };
            let sign = if is_negative(&value) { 0x8000u16 } else { 0 };
            let significand = if infinite { value } else { from_parts(0, sign) };
            let top = (*c).top as usize & 7;
            (*c).st[top] = exponent;
            let top = ((*c).top as i32 - 1) & 7;
            (*c).top = top as i8;
            put(c, top as usize, &significand);
            return;
        }
        let mut exponent: i32 = 0;
        let mut mantissa = ZERO;
        call_ld_ptr(&mut exponent, frexpl as *const (), &value, &mut mantissa);
        // frexpl() gives 0.5 <= |m| < 1 with value = m * 2^e, but FXTRACT
        // requires 1 <= |significand| < 2 with exponent field 3FFFH, so the
        // significand must be doubled and the true exponent decremented.
        let significand = add(&mantissa, &mantissa);
        let top = (*c).top as usize & 7;
        (*c).st[top] = from_i64(exponent as i64 - 1);
        let top = ((*c).top as i32 - 1) & 7;
        (*c).top = top as i8;
        put(c, top as usize, &significand);
    }
}
