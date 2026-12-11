//! Exported ABI surface of the Rust x86 runtime.
//!
//! This file is the only unsafe part of the port: it casts the `cpu_t*`
//! handed in by generated code to `&mut x86rt::Cpu`, resolves the recompiled
//! entry table, and exposes the few TLS/global arrays the dispatcher reads.
//! All instruction and dispatcher logic lives in `x86rt.rs`.

#![allow(clippy::missing_safety_doc)]

use crate::x86rt::{self, Cpu};
use std::ffi::{c_char, CStr};

#[repr(C)]
struct X86Entry {
    addr: u32,
    cont: u16,
    fn_: Option<unsafe extern "C" fn()>,
}

unsafe extern "C" {
    static x86_entries: X86Entry;
    static x86_entry_count: u32;
    #[link_name = "x86_import_name"]
    static X86_IMPORT_NAME: [*const c_char; 64];
    #[link_name = "x86_cpu_dead"]
    static X86_CPU_DEAD: [i32; 64];
    fn oto_tls_cpu_get() -> *mut Cpu;
    fn oto_tls_cpu_set(c: *mut Cpu);
    fn oto_rdtsc_value() -> u64;
}

#[inline]
unsafe fn cpu_mut<'a>(c: *mut Cpu) -> &'a mut Cpu {
    unsafe { &mut *c }
}

/* ------------------------------------------------------- runtime state */
pub(crate) fn tls_cpu_get() -> *mut Cpu {
    // SAFETY: the TLS slot holds either NULL or a pointer from `cpu()`.
    unsafe { oto_tls_cpu_get() }
}

pub(crate) fn tls_cpu_set(c: *mut Cpu) {
    // SAFETY: see `tls_cpu_get`.
    unsafe { oto_tls_cpu_set(c) }
}

pub(crate) fn rdtsc_value() -> u64 {
    // SAFETY: plain clock read.
    unsafe { oto_rdtsc_value() }
}

pub(crate) fn read_cpu(c: *mut Cpu) -> Cpu {
    // SAFETY: `c` is a live cpu_t owned by the calling emulated thread.
    unsafe { *c }
}

pub(crate) fn cpu_snapshot() -> Cpu {
    // SAFETY: a live emulated CPU always exists while dispatching.
    unsafe { *x86rt::cpu() }
}

pub(crate) fn import_name(i: usize) -> Option<String> {
    if i >= 64 {
        return None;
    }
    // SAFETY: the array is fixed at 64 entries; strings live for the process.
    let p = unsafe { X86_IMPORT_NAME[i] };
    if p.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
    }
}

pub(crate) fn cpu_dead(i: usize) -> bool {
    if i >= 64 {
        return false;
    }
    // SAFETY: the array is fixed at 64 entries.
    unsafe { X86_CPU_DEAD[i] != 0 }
}

pub(crate) fn ret_snapshot() -> ([[u32; 2]; 64], u32) {
    // SAFETY: updated only by `ret_log_push` on the calling thread.
    unsafe { (x86_ret_log, x86_ret_pos) }
}

pub(crate) fn ret_log_push(at: u32, ret: u32) {
    // SAFETY: plain diagnostic ring buffer, written from one emulated thread.
    unsafe {
        x86_ret_log[(x86_ret_pos & 63) as usize] = [at, ret];
        x86_ret_pos = x86_ret_pos.wrapping_add(1);
    }
}

pub(crate) fn verbose_level() -> i32 {
    x86rt::verbose_level()
}

/// Ring buffer of the last returns, for crash reports.
#[unsafe(no_mangle)]
pub static mut x86_ret_log: [[u32; 2]; 64] = [[0; 2]; 64];
#[unsafe(no_mangle)]
pub static mut x86_ret_pos: u32 = 0;

fn entry_base() -> *const X86Entry {
    // `x86_entries` is the first element of the generated table.
    core::ptr::addr_of!(x86_entries)
}

pub(crate) fn find_entry(addr: u32) -> Option<(u32, u16)> {
    // SAFETY: `x86_entry_count` bounds the table built by the emitter.
    let count = unsafe { x86_entry_count };
    let base = entry_base();
    let (mut lo, mut hi) = (0u32, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        // SAFETY: mid < count, so the element is inside the table.
        let a = unsafe { (*base.add(mid as usize)).addr };
        if a < addr {
            lo = mid + 1;
        } else if a > addr {
            hi = mid;
        } else {
            let cont = unsafe { (*base.add(mid as usize)).cont };
            return Some((mid, cont));
        }
    }
    None
}

pub(crate) fn call_entry(index: u32) {
    // SAFETY: the emitter guarantees every entry has a function pointer.
    unsafe {
        if let Some(f) = (*entry_base().add(index as usize)).fn_ {
            f()
        }
    }
}

/* ------------------------------------------------------------ CPU state */
#[unsafe(no_mangle)]
pub extern "C" fn x86_cpu() -> *mut Cpu {
    x86rt::cpu()
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_register_cpu(c: *mut Cpu) {
    x86rt::register_cpu(c)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_dump_threads() {
    x86rt::dump_threads()
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_dispatch_count() -> u64 {
    x86rt::dispatch_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_verbose_level() -> i32 {
    x86rt::verbose_level()
}

/* ------------------------------------------------------------- dispatcher */
#[unsafe(no_mangle)]
pub extern "C" fn x86_dispatch(addr: u32) {
    x86rt::dispatch(addr)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_run() {
    x86rt::run()
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_call_stdcall(target: u32, args: *const u32, nargs: i32) -> u32 {
    let slice = if args.is_null() || nargs <= 0 {
        &[][..]
    } else {
        // SAFETY: the caller passes `nargs` readable DWORDs.
        unsafe { std::slice::from_raw_parts(args, nargs as usize) }
    };
    x86rt::call_stdcall(target, slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_trace_dump() {
    x86rt::trace_dump()
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_bad_target(addr: u32) {
    x86rt::bad_target(addr)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_bad_cont(fn_addr: u32) {
    x86rt::bad_cont(fn_addr)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_unimpl(c: *mut Cpu, addr: u32, what: *const c_char) {
    let text = if what.is_null() {
        String::new()
    } else {
        // SAFETY: generated code passes a NUL-terminated string literal.
        unsafe { CStr::from_ptr(what) }.to_string_lossy().into_owned()
    };
    x86rt::unimpl(unsafe { cpu_mut(c) }, addr, &text)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_watchchg_poll(at: u32) {
    x86rt::watchchg_poll(at)
}

/* ------------------------------------------------------------------ stack */
#[unsafe(no_mangle)]
pub extern "C" fn x86_pop32(c: *mut Cpu, dst: *mut u32) {
    let value = x86rt::pop32(unsafe { cpu_mut(c) });
    // SAFETY: generated code passes a writable destination slot.
    unsafe { *dst = value }
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_pushad(c: *mut Cpu) {
    x86rt::pushad(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_popad(c: *mut Cpu) {
    x86rt::popad(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_pushfd(c: *mut Cpu) {
    x86rt::pushfd(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_popfd(c: *mut Cpu) {
    x86rt::popfd(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_leave(c: *mut Cpu) {
    x86rt::leave(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_enter_frame(c: *mut Cpu, size: u32, level: u32) {
    x86rt::enter_frame(unsafe { cpu_mut(c) }, size, level)
}

/* ---------------------------------------------------------------- mul/div */
#[unsafe(no_mangle)]
pub extern "C" fn x86_mul(c: *mut Cpu, src: u32, size: i32) {
    x86rt::mul(unsafe { cpu_mut(c) }, src, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_imul1(c: *mut Cpu, src: u32, size: i32) {
    x86rt::imul1(unsafe { cpu_mut(c) }, src, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_div(c: *mut Cpu, src: u32, size: i32) {
    x86rt::div(unsafe { cpu_mut(c) }, src, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_idiv(c: *mut Cpu, src: u32, size: i32) {
    x86rt::idiv(unsafe { cpu_mut(c) }, src, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_string(c: *mut Cpu, kind: i32, size: i32, rep: i32) {
    x86rt::string(unsafe { cpu_mut(c) }, kind, size, rep)
}

/* ----------------------------------------------------- flags/cpuid/rdtsc */
#[unsafe(no_mangle)]
pub extern "C" fn x86_sahf(c: *mut Cpu) {
    x86rt::sahf(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_lahf(c: *mut Cpu) {
    x86rt::lahf(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_cpuid(c: *mut Cpu) {
    x86rt::cpuid(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_rdtsc(c: *mut Cpu) {
    x86rt::rdtsc(unsafe { cpu_mut(c) })
}

/* --------------------------------------------------------- fs:/gs: access */
#[unsafe(no_mangle)]
pub extern "C" fn x86_fs_read32(c: *mut Cpu, ea: u32) -> u32 {
    x86rt::fs_read32(unsafe { cpu_mut(c) }, ea)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_fs_read16(c: *mut Cpu, ea: u32) -> u32 {
    x86rt::fs_read16(unsafe { cpu_mut(c) }, ea)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_fs_read8(c: *mut Cpu, ea: u32) -> u32 {
    x86rt::fs_read8(unsafe { cpu_mut(c) }, ea)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_fs_write32(c: *mut Cpu, ea: u32, v: u32) {
    x86rt::fs_write32(unsafe { cpu_mut(c) }, ea, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_fs_write16(c: *mut Cpu, ea: u32, v: u32) {
    x86rt::fs_write16(unsafe { cpu_mut(c) }, ea, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_fs_write8(c: *mut Cpu, ea: u32, v: u32) {
    x86rt::fs_write8(unsafe { cpu_mut(c) }, ea, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_gs_read32(c: *mut Cpu, ea: u32) -> u32 {
    x86rt::gs_read32(unsafe { cpu_mut(c) }, ea)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_gs_read16(c: *mut Cpu, ea: u32) -> u32 {
    x86rt::gs_read16(unsafe { cpu_mut(c) }, ea)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_gs_read8(c: *mut Cpu, ea: u32) -> u32 {
    x86rt::gs_read8(unsafe { cpu_mut(c) }, ea)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_gs_write32(c: *mut Cpu, ea: u32, v: u32) {
    x86rt::gs_write32(unsafe { cpu_mut(c) }, ea, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_gs_write16(c: *mut Cpu, ea: u32, v: u32) {
    x86rt::gs_write16(unsafe { cpu_mut(c) }, ea, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_gs_write8(c: *mut Cpu, ea: u32, v: u32) {
    x86rt::gs_write8(unsafe { cpu_mut(c) }, ea, v)
}

/* ------------------------------------------------------------------- SSE */
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_get(c: *mut Cpu, r: i32, size: i32) -> u64 {
    x86rt::xmm_get(unsafe { cpu_mut(c) }, r, size)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_set(c: *mut Cpu, r: i32, size: i32, v: u64) {
    x86rt::xmm_set(unsafe { cpu_mut(c) }, r, size, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_zero(c: *mut Cpu, r: i32) {
    x86rt::xmm_zero(unsafe { cpu_mut(c) }, r)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_copy(c: *mut Cpu, d: i32, s: i32, size: i32) {
    x86rt::xmm_copy(unsafe { cpu_mut(c) }, d, s, size)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_copy(c: *mut Cpu, d: i32, s: i32, size: i32) {
    x86rt::xmm_copy(unsafe { cpu_mut(c) }, d, s, size)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_load(c: *mut Cpu, ea: u32, size: i32) -> u64 {
    x86rt::sse_load(unsafe { cpu_mut(c) }, ea, size)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_store_xmm(c: *mut Cpu, r: i32, ea: u32, size: i32) {
    x86rt::sse_store_xmm(unsafe { cpu_mut(c) }, r, ea, size)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_load_xmm(c: *mut Cpu, r: i32, ea: u32, size: i32) {
    x86rt::sse_load_xmm(unsafe { cpu_mut(c) }, r, ea, size)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_get64(c: *mut Cpu, r: i32, half: i32) -> u64 {
    x86rt::xmm_get64(unsafe { cpu_mut(c) }, r, half)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_set64(c: *mut Cpu, r: i32, half: i32, v: u64) {
    x86rt::xmm_set64(unsafe { cpu_mut(c) }, r, half, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_lo32(c: *mut Cpu, r: i32) -> u32 {
    x86rt::xmm_lo32(unsafe { cpu_mut(c) }, r)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_xmm_set_lo32(c: *mut Cpu, r: i32, v: u32) {
    x86rt::xmm_set_lo32(unsafe { cpu_mut(c) }, r, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_setop(c: *mut Cpu, r: i32, size: i32, a: u64, b: u64, op: i32) {
    x86rt::sse_setop(unsafe { cpu_mut(c) }, r, size, a, b, op)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_pd_op(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, op: i32) {
    x86rt::sse_pd_op(unsafe { cpu_mut(c) }, r, v_lo, v_hi, op)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_intop(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, op: i32) {
    x86rt::sse_intop(unsafe { cpu_mut(c) }, r, v_lo, v_hi, op)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_comis(c: *mut Cpu, a: u64, b: u64) {
    x86rt::sse_comis(unsafe { cpu_mut(c) }, a, b)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_comiss(c: *mut Cpu, a: u64, b: u64) {
    x86rt::sse_comiss(unsafe { cpu_mut(c) }, a, b)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_unpck(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, high: i32, qwords: i32) {
    x86rt::sse_unpck(unsafe { cpu_mut(c) }, r, v_lo, v_hi, high, qwords)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_shufpd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, imm: i32) {
    x86rt::shufpd(unsafe { cpu_mut(c) }, r, v_lo, v_hi, imm)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pshufd(c: *mut Cpu, r: i32, imm: i32, src_lo: u64, src_hi: u64) {
    x86rt::pshufd(unsafe { cpu_mut(c) }, r, imm, src_lo, src_hi)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psrlq(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psrlq(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psllq(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psllq(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psrld(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psrld(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pslld(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::pslld(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psraw(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psraw(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psrad(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psrad(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psrlw(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psrlw(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_psllw(c: *mut Cpu, r: i32, cnt: i32) {
    x86rt::psllw(unsafe { cpu_mut(c) }, r, cnt)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sse_padd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, dwords: i32, sub: i32) {
    x86rt::sse_padd(unsafe { cpu_mut(c) }, r, v_lo, v_hi, dwords, sub)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pmovmskb(c: *mut Cpu, r: i32) -> u32 {
    x86rt::pmovmskb(unsafe { cpu_mut(c) }, r)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pextrw(c: *mut Cpu, r: i32, idx: i32) -> u32 {
    x86rt::pextrw(unsafe { cpu_mut(c) }, r, idx)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pinsrw(c: *mut Cpu, r: i32, idx: i32, v: u64) {
    x86rt::pinsrw(unsafe { cpu_mut(c) }, r, idx, v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pmaxsw(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    x86rt::pmaxsw(unsafe { cpu_mut(c) }, r, v_lo, v_hi)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pminsw(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    x86rt::pminsw(unsafe { cpu_mut(c) }, r, v_lo, v_hi)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pmulhw(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    x86rt::pmulhw(unsafe { cpu_mut(c) }, r, v_lo, v_hi)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_pmaddwd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    x86rt::pmaddwd(unsafe { cpu_mut(c) }, r, v_lo, v_hi)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_i2d(v: u32) -> u64 {
    x86rt::i2d(v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_i2f(v: u32) -> u32 {
    x86rt::i2f(v)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_d2i(bits: u64) -> u32 {
    x86rt::d2i(bits)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_sqrt(bits: u64) -> u64 {
    x86rt::sqrt(bits)
}

/* ---------------------------------------------- generated-code ALU bridges
 * The generated crate calls `oto_x86_*` for the ALU helpers; they dispatch to
 * `x86rt`'s Rust bodies. */
macro_rules! alu {
    ($name:ident, $target:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 {
            x86rt::$target(unsafe { cpu_mut(c) }, a, b, size)
        }
    };
}

alu!(oto_x86_add, add);
alu!(oto_x86_adc, adc);
alu!(oto_x86_sub, sub);
alu!(oto_x86_sbb, sbb);
alu!(oto_x86_and, and);
alu!(oto_x86_or, or);
alu!(oto_x86_xor, xor);
alu!(oto_x86_cmp, cmp);
alu!(oto_x86_imul2, imul2);

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_test(c: *mut Cpu, a: u32, b: u32, size: i32) {
    x86rt::test(unsafe { cpu_mut(c) }, a, b, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_inc(c: *mut Cpu, a: u32, size: i32) -> u32 {
    x86rt::inc(unsafe { cpu_mut(c) }, a, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_dec(c: *mut Cpu, a: u32, size: i32) -> u32 {
    x86rt::dec(unsafe { cpu_mut(c) }, a, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_neg(c: *mut Cpu, a: u32, size: i32) -> u32 {
    x86rt::neg(unsafe { cpu_mut(c) }, a, size)
}

macro_rules! shift {
    ($name:ident, $target:ident) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
            x86rt::$target(unsafe { cpu_mut(c) }, a, cnt, size)
        }
    };
}

shift!(oto_x86_shl, shl);
shift!(oto_x86_shr, shr);
shift!(oto_x86_sar, sar);
shift!(oto_x86_rol, rol);
shift!(oto_x86_ror, ror);
shift!(oto_x86_rcl, rcl);
shift!(oto_x86_rcr, rcr);

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_shld(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32 {
    x86rt::shld(unsafe { cpu_mut(c) }, d, s, cnt, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_shrd(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32 {
    x86rt::shrd(unsafe { cpu_mut(c) }, d, s, cnt, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_bt(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 {
    x86rt::bt(unsafe { cpu_mut(c) }, a, bit, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_bts(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 {
    x86rt::bts(unsafe { cpu_mut(c) }, a, bit, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_signext(v: u32, bits: i32) -> u32 {
    x86rt::signext(v, bits)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_jump(c: *mut Cpu, target: u32) {
    x86rt::jump(unsafe { cpu_mut(c) }, target)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_push32(c: *mut Cpu, v: u32) {
    x86rt::push32(unsafe { cpu_mut(c) }, v)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_peek32(c: *mut Cpu) -> u32 {
    x86rt::peek32(unsafe { cpu_mut(c) })
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_r8(c: *mut Cpu, i: i32) -> u32 {
    x86rt::r8(unsafe { cpu_mut(c) }, i)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_r8_set(c: *mut Cpu, i: i32, v: u32) {
    x86rt::r8_set(unsafe { cpu_mut(c) }, i, v)
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_x86_ret_from(c: *mut Cpu, at: u32) -> u32 {
    x86rt::ret_from(unsafe { cpu_mut(c) }, at)
}

/// The emitter calls this instead of the header inline so it can pass the
/// byte/word operands it loaded as u32.
#[unsafe(no_mangle)]
pub extern "C" fn x86_pinsrw_raw(c: *mut Cpu, r: i32, idx: i32, v: u64) {
    x86rt::pinsrw(unsafe { cpu_mut(c) }, r, idx, v)
}
