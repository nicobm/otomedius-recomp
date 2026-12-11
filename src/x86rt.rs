//! Recompiled-x86 runtime: CPU state, dispatcher, instruction helpers and
//! diagnostics.
//!
//! The 80-bit x87 register file and its assembly/libm helpers live in
//! `src/x87.rs`; the exported ABI entry points live in `x86rt_wrappers.rs`,
//! which is also the only file in this pair allowed to touch raw pointers.
//!
//! All guest memory access goes through `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use crate::x86rt_wrappers as ffi;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

pub(crate) const X86_RET_SENTINEL: u32 = 0xffff_fff1;
pub(crate) const X86_MAX_CPUS: usize = 64;

/// 80-bit extended values occupy the low ten bytes of a 16-byte slot, and the
/// x87 assembly in `x87.rs` expects the same 16-byte stride and alignment.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct F80(pub [u8; 16]);

/// Runtime CPU state shared with the generated crate (sizeof=384, align=16).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Cpu {
    pub eax: u32, pub ecx: u32, pub edx: u32, pub ebx: u32,
    pub esp: u32, pub ebp: u32, pub esi: u32, pub edi: u32,
    pub eip: u32,
    pub cf: u8, pub pf: u8, pub af: u8, pub zf: u8, pub sf: u8, pub of: u8,
    pub df: u8,
    pub cont: u16, pub seg: [u16; 6],
    pub xmm: [[u64; 2]; 8], pub mxcsr: u32,
    pub st: [F80; 8], pub tag: [u8; 8], pub top: i8,
    pub fpu_cw: u16, pub fpu_sw: u16, pub fpu_cc: u16,
    pub entry_esp: u32, pub esp_check: u8, pub teb: u32, pub gs_base: u32,
    pub host: *mut core::ffi::c_void,
}

impl Cpu {
    fn new() -> Cpu {
        Cpu {
            eax: 0, ecx: 0, edx: 0, ebx: 0,
            esp: 0, ebp: 0, esi: 0, edi: 0,
            eip: 0,
            cf: 0, pf: 0, af: 0, zf: 0, sf: 0, of: 0, df: 0,
            cont: 0, seg: [0, 0x23, 0x2b, 0x2b, 0, 0],
            xmm: [[0; 2]; 8], mxcsr: 0x1f80,
            st: [F80([0; 16]); 8], tag: [0; 8], top: 0,
            fpu_cw: 0x027f, fpu_sw: 0, fpu_cc: 0,
            entry_esp: 0, esp_check: 0, teb: 0, gs_base: 0,
            host: core::ptr::null_mut(),
        }
    }
}

/* ------------------------------------------------------- thread registry */
static CPUS: [AtomicPtr<Cpu>; X86_MAX_CPUS] =
    [const { AtomicPtr::new(core::ptr::null_mut()) }; X86_MAX_CPUS];
static NCPU: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn cpu() -> *mut Cpu {
    let ptr = ffi::tls_cpu_get();
    if !ptr.is_null() {
        return ptr;
    }
    let boxed = Box::new(Cpu::new());
    let ptr = Box::into_raw(boxed);
    ffi::tls_cpu_set(ptr);
    register_cpu(ptr);
    ptr
}

pub(crate) fn register_cpu(c: *mut Cpu) {
    let i = NCPU.fetch_add(1, Ordering::Relaxed);
    abi::cpu_idx_set(i as i32);
    if i < X86_MAX_CPUS {
        CPUS[i].store(c, Ordering::Release);
    }
}

pub(crate) fn dump_threads() {
    let mut n = NCPU.load(Ordering::Acquire);
    if n > X86_MAX_CPUS {
        n = X86_MAX_CPUS;
    }
    for i in 0..n {
        let ptr = CPUS[i].load(Ordering::Acquire);
        if ptr.is_null() {
            continue;
        }
        let c = ffi::read_cpu(ptr);
        eprintln!(
            "[thread {}] eip={:08x} esp={:08x} eax={:08x} ebx={:08x} ecx={:08x} edx={:08x} esi={:08x} edi={:08x} ebp={:08x}",
            i, c.eip, c.esp, c.eax, c.ebx, c.ecx, c.edx, c.esi, c.edi, c.ebp
        );
        eprintln!(
            "[thread {}]   in native: {}{}",
            i,
            ffi::import_name(i).unwrap_or_else(|| "-".to_owned()),
            if ffi::cpu_dead(i) { "  (thread already finished)" } else { "" }
        );
    }
}

/* ------------------------------------------------------- OTOMEDIUS_WATCHCHG */
static WATCHCHG_INIT: AtomicBool = AtomicBool::new(false);
static WATCHCHG_LAST: AtomicU32 = AtomicU32::new(0);
static WATCHCHG_PRESENT: OnceLock<bool> = OnceLock::new();

fn watchchg_present() -> bool {
    *WATCHCHG_PRESENT.get_or_init(|| std::env::var_os("OTOMEDIUS_WATCHCHG").is_some())
}

pub(crate) fn watchchg_poll(at: u32) {
    let Ok(text) = std::env::var("OTOMEDIUS_WATCHCHG") else {
        return;
    };
    if text.is_empty() {
        return;
    }
    let addr = if text.as_bytes()[0] == b'a' {
        let mgr = abi::mem_u32(0x5de228);
        if mgr == 0 {
            return;
        }
        mgr.wrapping_add(8)
    } else {
        parse_hex(&text).map(|(v, _)| v).unwrap_or(0)
    };
    if !WATCHCHG_INIT.load(Ordering::Relaxed) {
        let last = abi::mem_u32(addr);
        WATCHCHG_LAST.store(last, Ordering::Relaxed);
        WATCHCHG_INIT.store(true, Ordering::Relaxed);
        eprintln!("[chg] watching {:08x} = {:08x}", addr, last);
        return;
    }
    let v = abi::mem_u32(addr);
    let last = WATCHCHG_LAST.load(Ordering::Relaxed);
    if v != last {
        eprintln!("[chg] {:08x}: {:08x} -> {:08x} (dispatched {:08x})", addr, last, v, at);
        WATCHCHG_LAST.store(v, Ordering::Relaxed);
    }
}

/* ------------------------------------------------------------ dispatch ring */
static TRACE: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
static TRACE_POS: AtomicUsize = AtomicUsize::new(0);
static DISPATCH_COUNT: AtomicU64 = AtomicU64::new(0);

/// Updated by the inline `x86_ret_from` in generated code.
// (Defined in `x86rt_wrappers.rs`, where `no_mangle` is allowed.)

pub(crate) fn dispatch_count() -> u64 {
    DISPATCH_COUNT.load(Ordering::Relaxed)
}

pub(crate) fn verbose_level() -> i32 {
    abi::verbose()
}

/* ------------------------------------------------------------- tripwires */
static TRIPWIRES: OnceLock<Vec<u32>> = OnceLock::new();

fn tripwires() -> &'static Vec<u32> {
    TRIPWIRES.get_or_init(|| {
        let mut out = Vec::new();
        if let Ok(text) = std::env::var("OTOMEDIUS_TRIPWIRE") {
            let mut rest = text.as_str();
            while !rest.is_empty() && out.len() < 8 {
                let Some((value, next)) = parse_hex(rest) else { break };
                out.push(value);
                rest = next;
                if rest.starts_with(',') {
                    rest = &rest[1..];
                }
            }
        }
        out
    })
}

/* ----------------------------------------------------------- watch points */
struct Watch {
    addr: u32,
    limit: u64,
    seen: AtomicU64,
}

static WATCH: OnceLock<Vec<Watch>> = OnceLock::new();
static WATCH_ON: AtomicU8State = AtomicU8State::new();

/// Tiny state cell so the hot dispatch path avoids a lock when no watch is set.
struct AtomicU8State(AtomicUsize);
impl AtomicU8State {
    const fn new() -> Self {
        AtomicU8State(AtomicUsize::new(0))
    }
    fn load(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
    fn store(&self, value: usize) {
        self.0.store(value, Ordering::Relaxed);
    }
}

fn parse_watch() -> Vec<Watch> {
    let mut out = Vec::new();
    let Ok(text) = std::env::var("OTOMEDIUS_WATCH") else {
        return out;
    };
    let mut rest = text.as_str();
    while !rest.is_empty() && out.len() < 8 {
        let Some((addr, next)) = parse_hex(rest) else { break };
        rest = next;
        let mut limit = 20u64;
        if let Some(after) = rest.strip_prefix(':') {
            let (value, next) = parse_dec(after);
            limit = value;
            rest = next;
        }
        if rest.starts_with(',') {
            rest = &rest[1..];
        }
        out.push(Watch {
            addr,
            limit,
            seen: AtomicU64::new(0),
        });
    }
    out
}

static PEEKS: OnceLock<Vec<u32>> = OnceLock::new();

fn peeks() -> &'static Vec<u32> {
    PEEKS.get_or_init(|| {
        let mut out = Vec::new();
        let Ok(text) = std::env::var("OTOMEDIUS_WATCHMEM") else {
            return out;
        };
        let mut rest = text.as_str();
        while !rest.is_empty() && out.len() < 8 {
            let Some((addr, next)) = parse_hex(rest) else { break };
            out.push(addr);
            rest = next;
            if rest.starts_with(',') {
                rest = &rest[1..];
            }
        }
        out
    })
}

fn peek_dump() {
    let cpu = ffi::cpu_snapshot();
    if std::env::var_os("OTOMEDIUS_PEEKREGS").is_some() {
        eprintln!(
            "[watch]   esi[{:08x}]={:08x} +4={:08x} +8={:08x} +c={:08x} +10={:08x} | ecx[{:08x}]={:08x} +4={:08x}",
            cpu.esi,
            abi::mem_u32(cpu.esi),
            abi::mem_u32(cpu.esi.wrapping_add(4)),
            abi::mem_u32(cpu.esi.wrapping_add(8)),
            abi::mem_u32(cpu.esi.wrapping_add(0xc)),
            abi::mem_u32(cpu.esi.wrapping_add(0x10)),
            cpu.ecx,
            abi::mem_u32(cpu.ecx),
            abi::mem_u32(cpu.ecx.wrapping_add(4))
        );
    }
    let list = peeks();
    if list.is_empty() {
        return;
    }
    let mut line = String::from("[watch]   mem:");
    for &addr in list {
        line.push_str(&format!(" {:08x}={:08x}", addr, abi::mem_u32(addr)));
    }
    eprintln!("{line}");
}

fn watch_hit(addr: u32) {
    if WATCH_ON.load() == 1 {
        return;
    }
    let entries = WATCH.get_or_init(parse_watch);
    if entries.is_empty() {
        WATCH_ON.store(1);
        return;
    }
    WATCH_ON.store(2);
    let cpu = ffi::cpu_snapshot();
    for w in entries {
        if w.addr != addr {
            continue;
        }
        let seen = w.seen.load(Ordering::Relaxed);
        if seen < w.limit {
            eprintln!(
                "[watch] {:08x} #{} esp={:08x} ret={:08x} eax={:08x} ebx={:08x} ecx={:08x} edx={:08x} esi={:08x} edi={:08x} ebp={:08x}",
                addr,
                seen + 1,
                cpu.esp,
                if cpu.esp != 0 { abi::mem_u32(cpu.esp) } else { 0 },
                cpu.eax, cpu.ebx, cpu.ecx, cpu.edx, cpu.esi, cpu.edi, cpu.ebp
            );
            peek_dump();
        }
        w.seen.store(seen + 1, Ordering::Relaxed);
        if seen < w.limit && std::env::var_os("OTOMEDIUS_PEEKARGS").is_some() {
            let mut line = String::from("[watch]   stack:");
            for k in 1..=6u32 {
                line.push_str(&format!(
                    " [esp+{}]={:08x}",
                    k * 4,
                    abi::mem_u32(cpu.esp.wrapping_add(4 * k))
                ));
            }
            eprintln!("{line}");
        }
    }
}

/* ------------------------------------------------------------- dispatcher */
pub(crate) fn dispatch(addr: u32) {
    for &tw in tripwires() {
        let v = abi::mem_u32(tw);
        if v != 0 && !(0x400000..0x5f0000).contains(&v) {
            let prev = TRACE[((TRACE_POS.load(Ordering::Relaxed).wrapping_sub(1)) & 63) as usize]
                .load(Ordering::Relaxed);
            eprintln!(
                "tripwire: {:08x} = {:08x} after dispatch {:08x} (prev {:08x})",
                tw, v, addr, prev
            );
            trace_dump();
            std::process::abort();
        }
    }
    crate::config::game_config_after_reset(addr);
    if crate::patches::x86_patch_call(addr) != 0 {
        return;
    }
    if watchchg_present() {
        watchchg_poll(addr);
    }
    watch_hit(addr);
    if abi::verbose() > 2 {
        let esp = abi::cpu_esp();
        eprintln!(
            "  dispatch {:08x} (esp={:08x} top={:08x})",
            addr,
            esp,
            abi::mem_u32(esp)
        );
    }
    if crate::imports::is_native_thunk(addr) != 0 {
        abi::cpu_set_eip(crate::imports::native_entry(addr));
        return;
    }
    let pos = TRACE_POS.fetch_add(1, Ordering::Relaxed);
    TRACE[(pos & 63) as usize].store(addr, Ordering::Relaxed);
    DISPATCH_COUNT.fetch_add(1, Ordering::Relaxed);
    match ffi::find_entry(addr) {
        None => bad_target(addr),
        Some((index, cont)) => {
            abi::cpu_set_cont(cont);
            abi::cpu_set_entry_esp(abi::cpu_esp());
            abi::cpu_set_esp_check(u8::from(
                cont == 0 && abi::mem_u8(addr) != 0xc3 && abi::mem_u8(addr) != 0xc2,
            ));
            ffi::call_entry(index);
        }
    }
}

pub(crate) fn call_stdcall(target: u32, args: &[u32]) -> u32 {
    let saved_esp = abi::cpu_esp();
    let saved_eip = abi::cpu_eip();
    let saved_entry = abi::cpu_entry_esp();
    let saved_cont = abi::cpu_cont();
    for &arg in args.iter().rev() {
        abi::guest_push(arg);
    }
    abi::guest_push(X86_RET_SENTINEL);
    abi::cpu_set_eip(target);
    abi::cpu_set_cont(0);
    run();
    let ret = abi::cpu_eax();
    abi::cpu_set_esp(saved_esp);
    abi::cpu_set_eip(saved_eip);
    abi::cpu_set_cont(saved_cont);
    abi::cpu_set_entry_esp(saved_entry);
    ret
}

pub(crate) fn run() {
    loop {
        let eip = abi::cpu_eip();
        if eip == 0 || eip == X86_RET_SENTINEL {
            break;
        }
        abi::cpu_set_eip(0);
        dispatch(eip);
    }
}

pub(crate) fn trace_dump() {
    eprintln!("last dispatch targets:");
    let pos = TRACE_POS.load(Ordering::Relaxed);
    for i in 0..64usize {
        let a = TRACE[((pos + i) & 63) as usize].load(Ordering::Relaxed);
        if a != 0 {
            eprint!("  {:08x}", a);
        }
        if i & 7 == 7 {
            eprintln!();
        }
    }
    eprintln!("last returns (instruction -> target):");
    let (log, ret_pos) = ffi::ret_snapshot();
    for i in 0..64usize {
        let k = ((ret_pos as usize) + i) & 63;
        if log[k][0] == 0 && log[k][1] == 0 {
            continue;
        }
        eprintln!(
            "  {:08x} -> {:08x}{}",
            log[k][0],
            log[k][1],
            if log[k][1] == 0 { "   <-- returned to 0" } else { "" }
        );
    }
    let c = ffi::cpu_snapshot();
    eprintln!(
        "regs eax={:08x} ebx={:08x} ecx={:08x} edx={:08x} esi={:08x} edi={:08x} ebp={:08x} esp={:08x}",
        c.eax, c.ebx, c.ecx, c.edx, c.esi, c.edi, c.ebp, c.esp
    );
}

static MISSING_SEEN: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();

pub(crate) fn bad_target(addr: u32) {
    if std::env::var_os("OTOMEDIUS_COMDBG").is_some() {
        let dev = abi::mem_u32(0x5e1f20);
        let vt = if dev != 0 { abi::mem_u32(dev) } else { 0 };
        eprintln!(
            "[badtarget] addr={:08x} eax={:08x} ecx={:08x} dev={:08x} vt={:08x} m30={:08x} m48={:08x} m5c={:08x}",
            addr,
            abi::cpu_eax(),
            abi::cpu_ecx(),
            dev,
            vt,
            if vt != 0 { abi::mem_u32(vt.wrapping_add(0x30)) } else { 0 },
            if vt != 0 { abi::mem_u32(vt.wrapping_add(0x48)) } else { 0 },
            if vt != 0 { abi::mem_u32(vt.wrapping_add(0x5c)) } else { 0 }
        );
    }

    /* Diagnostic: OTOMEDIUS_BADTARGET=skip turns an unknown target into a
     * no-op that "returns" to the caller, so one run can reveal *every*
     * missing function instead of dying at the first one. */
    if std::env::var_os("OTOMEDIUS_BADTARGET").is_some() {
        let seen = MISSING_SEEN.get_or_init(|| Mutex::new(Vec::new()));
        let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.contains(&addr) && seen.len() < 256 {
            seen.push(addr);
            let esp = abi::cpu_esp();
            eprintln!(
                "[missing] {:08x} (caller {:08x})",
                addr,
                if esp != 0 { abi::mem_u32(esp) } else { 0 }
            );
        }
        drop(seen);
        abi::cpu_set_eax(0);
        let esp = abi::cpu_esp();
        abi::cpu_set_eip(abi::mem_u32(esp));
        abi::cpu_set_esp(esp.wrapping_add(4));
        return;
    }

    trace_dump();
    eprintln!(
        "IAT: timeGetTime[54d264]={:08x} DestroyWindow[54d250]={:08x} Sleep[54d1c4]={:08x}",
        abi::mem_u32(0x54d264),
        abi::mem_u32(0x54d250),
        abi::mem_u32(0x54d1c4)
    );
    eprint!("local heaps @5e1f26:");
    let mut a = 0x5e1f26u32;
    while a < 0x5e1f3a {
        eprint!(" {:08x}", abi::mem_u32(a));
        a = a.wrapping_add(4);
    }
    let esp = abi::cpu_esp();
    eprint!("\nstack top16:");
    let mut a = esp.wrapping_sub(16);
    while a < esp.wrapping_add(48) {
        eprint!(" {:08x}", abi::mem_u32(a));
        a = a.wrapping_add(4);
    }
    eprintln!();
    eprintln!(
        "x86: no recompiled code at {:08x} (eip={:08x} esp={:08x} ebp={:08x} eax={:08x})",
        addr,
        abi::cpu_eip(),
        esp,
        abi::cpu_ebp(),
        abi::cpu_eax()
    );
    std::process::abort();
}

pub(crate) fn bad_cont(fn_addr: u32) {
    eprintln!("x86: bad continuation in function {:08x}", fn_addr);
    std::process::abort();
}

pub(crate) fn unimpl(c: &mut Cpu, addr: u32, what: &str) {
    eprintln!(
        "x86: unimplemented instruction at {:08x}: {} (eip={:08x})",
        addr, what, c.eip
    );
    std::process::abort();
}

/* ------------------------------------------------------------------ stack */
pub(crate) fn pop32(c: &mut Cpu) -> u32 {
    let v = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    v
}

pub(crate) fn pushad(c: &mut Cpu) {
    let sp = c.esp;
    push32(c, c.eax);
    push32(c, c.ecx);
    push32(c, c.edx);
    push32(c, c.ebx);
    push32(c, sp);
    push32(c, c.ebp);
    push32(c, c.esi);
    push32(c, c.edi);
}

pub(crate) fn popad(c: &mut Cpu) {
    c.edi = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    c.esi = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    c.ebp = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    c.esp = c.esp.wrapping_add(4);
    c.ebx = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    c.edx = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    c.ecx = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    c.eax = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
}

fn pack_flags(c: &Cpu) -> u32 {
    let mut f = 0x0000_0002u32;
    if c.cf != 0 { f |= 0x0000_0001; }
    if c.pf != 0 { f |= 0x0000_0004; }
    if c.af != 0 { f |= 0x0000_0010; }
    if c.zf != 0 { f |= 0x0000_0040; }
    if c.sf != 0 { f |= 0x0000_0080; }
    if c.of != 0 { f |= 0x0000_0800; }
    if c.df != 0 { f |= 0x0000_0400; }
    f |= 0x0000_0200; /* IF */
    f
}

fn unpack_flags(c: &mut Cpu, f: u32) {
    c.cf = u8::from(f & 0x0000_0001 != 0);
    c.pf = u8::from(f & 0x0000_0004 != 0);
    c.af = u8::from(f & 0x0000_0010 != 0);
    c.zf = u8::from(f & 0x0000_0040 != 0);
    c.sf = u8::from(f & 0x0000_0080 != 0);
    c.of = u8::from(f & 0x0000_0800 != 0);
    c.df = u8::from(f & 0x0000_0400 != 0);
}

pub(crate) fn pushfd(c: &mut Cpu) {
    push32(c, pack_flags(c));
}

pub(crate) fn popfd(c: &mut Cpu) {
    unpack_flags(c, abi::mem_u32(c.esp));
    c.esp = c.esp.wrapping_add(4);
}

pub(crate) fn leave(c: &mut Cpu) {
    c.esp = c.ebp;
    c.ebp = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
}

pub(crate) fn enter_frame(c: &mut Cpu, size: u32, level: u32) {
    push32(c, c.ebp);
    let frame = c.esp;
    if level != 0 {
        let mut i = 1u32;
        while i < level {
            c.ebp = c.ebp.wrapping_sub(4);
            push32(c, abi::mem_u32(c.ebp));
            i += 1;
        }
        push32(c, frame);
    }
    c.ebp = frame;
    c.esp = c.esp.wrapping_sub(size);
}

/* --------------------------------------------------------------- flags */
fn parity(c: &mut Cpu, value: u32) {
    let mut v = value & 0xff;
    v ^= v >> 4;
    v ^= v >> 2;
    v ^= v >> 1;
    c.pf = u8::from((!v) & 1 != 0);
}

fn mask(v: u32, size: i32) -> u32 {
    if size == 4 { v } else { v & ((1u32 << (size * 8)) - 1) }
}

fn sign_bit(v: u32, size: i32) -> u32 {
    (v >> (size * 8 - 1)) & 1
}

fn szp(c: &mut Cpu, v: u32, size: i32) {
    let m = mask(v, size);
    c.zf = u8::from(m == 0);
    c.sf = sign_bit(m, size) as u8;
    parity(c, m);
}

fn sub_flags(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let ua = mask(a, size);
    let ub = mask(b, size);
    let r = mask(ua.wrapping_sub(ub), size);
    let bits = size * 8;
    c.cf = u8::from(ua < ub);
    c.of = u8::from((((ua ^ ub) & (ua ^ r)) >> (bits - 1)) & 1 != 0);
    c.af = u8::from((((ua ^ ub ^ r) >> 4) & 1) != 0);
    szp(c, r, size);
    r
}

/* ----------------------------------------------- ALU helpers called by the
 * generated Rust crate (`oto_x86_*`), including the shift-count masking. */

pub(crate) fn add(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let ua = mask(a, size) as u64;
    let ub = mask(b, size) as u64;
    let bits = (size * 8) as u32;
    let r = mask((ua.wrapping_add(ub)) as u32, size);
    c.cf = (((ua + ub) >> bits) & 1) as u8;
    c.of = (((((ua as u32) ^ r) & ((ub as u32) ^ r)) >> (bits - 1)) & 1) as u8;
    c.af = ((((ua as u32) ^ (ub as u32) ^ r) >> 4) & 1) as u8;
    szp(c, r, size);
    r
}

pub(crate) fn adc(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let ua = mask(a, size) as u64;
    let ub = mask(b, size) as u64;
    let k = c.cf as u64;
    let bits = (size * 8) as u32;
    let r = mask((ua.wrapping_add(ub).wrapping_add(k)) as u32, size);
    c.cf = (((ua + ub + k) >> bits) & 1) as u8;
    c.of = (((((ua as u32) ^ r) & ((ub as u32) ^ r)) >> (bits - 1)) & 1) as u8;
    c.af = ((((ua as u32) ^ (ub as u32) ^ r) >> 4) & 1) as u8;
    szp(c, r, size);
    r
}

pub(crate) fn sub(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    sub_flags(c, a, b, size)
}

pub(crate) fn sbb(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let ua = mask(a, size);
    let ub = mask(b, size);
    let k = c.cf as u32;
    let r = mask(ua.wrapping_sub(ub).wrapping_sub(k), size);
    let bits = (size * 8) as u32;
    c.cf = u8::from((ua as u64) < (ub as u64) + k as u64);
    c.of = ((((ua ^ ub) & (ua ^ r)) >> (bits - 1)) & 1) as u8;
    c.af = (((ua ^ ub ^ r) >> 4) & 1) as u8;
    szp(c, r, size);
    r
}

pub(crate) fn and(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let r = mask(a & b, size);
    c.cf = 0;
    c.of = 0;
    szp(c, r, size);
    r
}

pub(crate) fn or(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let r = mask(a | b, size);
    c.cf = 0;
    c.of = 0;
    szp(c, r, size);
    r
}

pub(crate) fn xor(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let r = mask(a ^ b, size);
    c.cf = 0;
    c.of = 0;
    szp(c, r, size);
    r
}

pub(crate) fn cmp(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    sub_flags(c, a, b, size);
    mask(a, size)
}

pub(crate) fn test(c: &mut Cpu, a: u32, b: u32, size: i32) {
    and(c, a, b, size);
}

pub(crate) fn inc(c: &mut Cpu, a: u32, size: i32) -> u32 {
    let cf = c.cf;
    let r = add(c, a, 1, size);
    c.cf = cf;
    r
}

pub(crate) fn dec(c: &mut Cpu, a: u32, size: i32) -> u32 {
    let cf = c.cf;
    let r = sub(c, a, 1, size);
    c.cf = cf;
    r
}

pub(crate) fn neg(c: &mut Cpu, a: u32, size: i32) -> u32 {
    sub(c, 0, a, size)
}

pub(crate) fn signext(v: u32, bits: i32) -> u32 {
    match bits {
        8 => (v as u8 as i8 as i32) as u32,
        16 => (v as u16 as i16 as i32) as u32,
        _ => v,
    }
}

/* --------------------------------------------------------------- shifts */
fn size_mask(size: i32) -> u32 {
    if size == 4 { 0xFFFF_FFFF } else { (1u32 << (size * 8)) - 1 }
}

pub(crate) fn shl(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let cnt = cnt & 31;
    if cnt == 0 { return a & m; }
    let a = a & m;
    let r = ((a as u64) << cnt) as u32 & m;
    c.cf = ((a >> ((bits.wrapping_sub(cnt)) & 31)) & 1) as u8;
    c.of = (((r >> (bits - 1)) & 1) ^ c.cf as u32) as u8;
    szp(c, r, size);
    r
}

pub(crate) fn shr(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let cnt = cnt & 31;
    if cnt == 0 { return a & m; }
    let a = a & m;
    let r = if cnt >= bits { 0 } else { a >> cnt };
    c.cf = if cnt > bits { 0 } else { ((a >> (cnt - 1)) & 1) as u8 };
    c.of = ((a >> (bits - 1)) & 1) as u8;
    szp(c, r, size);
    r
}

pub(crate) fn sar(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let s = signext(a & m, size * 8) as i32;
    let cnt = cnt & 31;
    if cnt == 0 { return a & m; }
    let cnt = if cnt >= bits { bits } else { cnt };
    let r = mask((s >> cnt) as u32, size);
    c.cf = ((mask(a, size) >> (cnt - 1)) & 1) as u8;
    c.of = 0;
    szp(c, r, size);
    r
}

pub(crate) fn rol(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let mut a = a & m;
    let raw = cnt & 31;
    if raw == 0 { return a; }
    let cnt = raw % bits;
    if cnt != 0 {
        a = ((a << cnt) | (a >> (bits - cnt))) & m;
    }
    c.cf = (a & 1) as u8;
    c.of = (((a >> (bits - 1)) & 1) ^ c.cf as u32) as u8;
    a
}

pub(crate) fn ror(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let mut a = a & m;
    let raw = cnt & 31;
    if raw == 0 { return a; }
    let cnt = raw % bits;
    if cnt != 0 {
        a = ((a >> cnt) | (a << (bits - cnt))) & m;
    }
    c.cf = ((a >> (bits - 1)) & 1) as u8;
    c.of = (((a >> (bits - 1)) & 1) ^ ((a >> (bits - 2)) & 1)) as u8;
    a
}

pub(crate) fn rcl(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let mut r = a & m;
    let mut k = (c.cf & 1) as u32;
    let mut cnt = cnt & 31;
    if cnt == 0 { return r; }
    cnt %= bits + 1;
    while cnt > 0 {
        let hi = (r >> (bits - 1)) & 1;
        r = ((r << 1) | k) & m;
        k = hi;
        cnt -= 1;
    }
    c.cf = k as u8;
    c.of = (((r >> (bits - 1)) & 1) ^ c.cf as u32) as u8;
    r
}

pub(crate) fn rcr(c: &mut Cpu, a: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let mut r = a & m;
    let mut k = (c.cf & 1) as u32;
    let mut cnt = cnt & 31;
    if cnt == 0 { return r; }
    cnt %= bits + 1;
    while cnt > 0 {
        let lo = r & 1;
        r = (r >> 1) | (k << (bits - 1));
        k = lo;
        cnt -= 1;
    }
    c.cf = k as u8;
    c.of = (((r >> (bits - 1)) & 1) ^ ((r >> (bits - 2)) & 1)) as u8;
    r
}

pub(crate) fn shld(c: &mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let d = d & m;
    let s = s & m;
    let cnt = cnt & 31;
    if cnt == 0 || cnt > bits { return d; }
    let msb_before = (d >> (bits - 1)) & 1;
    let v = ((d as u64) << bits) | s as u64;
    let r = ((v >> (bits - cnt)) as u32) & m;
    c.cf = ((d >> (bits - cnt)) & 1) as u8;
    szp(c, r, size);
    if cnt == 1 {
        let msb_after = (r >> (bits - 1)) & 1;
        c.of = (msb_before ^ msb_after) as u8;
    }
    r
}

pub(crate) fn shrd(c: &mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    let d = d & m;
    let s = s & m;
    let cnt = cnt & 31;
    if cnt == 0 || cnt > bits { return d; }
    let msb_before = (d >> (bits - 1)) & 1;
    let v = ((s as u64) << bits) | d as u64;
    let r = ((v >> cnt) as u32) & m;
    c.cf = ((d >> (cnt - 1)) & 1) as u8;
    szp(c, r, size);
    if cnt == 1 {
        let msb_after = (r >> (bits - 1)) & 1;
        c.of = (msb_before ^ msb_after) as u8;
    }
    r
}

pub(crate) fn bt(c: &mut Cpu, a: u32, bit: u32, size: i32) -> u32 {
    let bits = (size * 8) as u32;
    let m = size_mask(size);
    c.cf = (((a & m) >> (bit & (bits - 1))) & 1) as u8;
    a
}

pub(crate) fn bts(c: &mut Cpu, a: u32, bit: u32, size: i32) -> u32 {
    let r = bt(c, a, bit, size);
    r | (1u32 << (bit & (size as u32 * 8 - 1)))
}

pub(crate) fn imul2(c: &mut Cpu, a: u32, b: u32, size: i32) -> u32 {
    let bits = size * 8;
    let full = (signext(a, bits) as i32 as i64) * (signext(b, bits) as i32 as i64);
    let r = mask(full as u32, size);
    let trunc_sext = signext(r, bits) as i32 as i64;
    c.of = u8::from(full != trunc_sext);
    c.cf = c.of;
    r
}

/* --------------------------------------------------------------- stack */
pub(crate) fn jump(c: &mut Cpu, target: u32) {
    if target == 0 {
        bad_target(0);
    }
    c.eip = target;
}

pub(crate) fn push32(c: &mut Cpu, v: u32) {
    c.esp = c.esp.wrapping_sub(4);
    abi::mem_set_u32(c.esp, v);
}

pub(crate) fn peek32(c: &mut Cpu) -> u32 {
    abi::mem_u32(c.esp)
}

pub(crate) fn r8(c: &Cpu, i: i32) -> u32 {
    match i {
        0 => c.eax & 0xFF,
        1 => c.ecx & 0xFF,
        2 => c.edx & 0xFF,
        3 => c.ebx & 0xFF,
        4 => (c.eax >> 8) & 0xFF,
        5 => (c.ecx >> 8) & 0xFF,
        6 => (c.edx >> 8) & 0xFF,
        _ => (c.ebx >> 8) & 0xFF,
    }
}

pub(crate) fn r8_set(c: &mut Cpu, i: i32, v: u32) {
    match i {
        0 => c.eax = (c.eax & !0xFF) | (v & 0xFF),
        1 => c.ecx = (c.ecx & !0xFF) | (v & 0xFF),
        2 => c.edx = (c.edx & !0xFF) | (v & 0xFF),
        3 => c.ebx = (c.ebx & !0xFF) | (v & 0xFF),
        4 => c.eax = (c.eax & !0xFF00) | ((v & 0xFF) << 8),
        5 => c.ecx = (c.ecx & !0xFF00) | ((v & 0xFF) << 8),
        6 => c.edx = (c.edx & !0xFF00) | ((v & 0xFF) << 8),
        _ => c.ebx = (c.ebx & !0xFF00) | ((v & 0xFF) << 8),
    }
}

pub(crate) fn ret_from(c: &mut Cpu, at: u32) -> u32 {
    let a = abi::mem_u32(c.esp);
    c.esp = c.esp.wrapping_add(4);
    let mut want = c.entry_esp.wrapping_add(4);
    if abi::mem_u8(at) == 0xC2 {
        want = want.wrapping_add(abi::mem_u16(at.wrapping_add(1)) as u32);
    }
    if c.esp_check != 0 && c.esp != want && ffi::verbose_level() > 1 {
        eprintln!(
            "x86: IMBALANCE ret at {:08x}: esp={:08x}, entered with {:08x} (expected {:08x})",
            at, c.esp, c.entry_esp, want
        );
    }
    ffi::ret_log_push(at, a);
    a
}

/* -------------------------------------------------------------- mul/div */
pub(crate) fn mul(c: &mut Cpu, src: u32, size: i32) {
    match size {
        1 => {
            let r = (c.eax as u8 as u16).wrapping_mul(src as u8 as u16);
            c.eax = (c.eax & 0xffff_0000) | r as u32;
            c.cf = u8::from((r & 0xff00) != 0);
            c.of = c.cf;
        }
        2 => {
            let r = (c.eax as u16 as u32).wrapping_mul(src as u16 as u32);
            c.eax = (c.eax & 0xffff_0000) | (r & 0xffff);
            c.edx = (c.edx & 0xffff_0000) | (r >> 16);
            c.cf = u8::from((r & 0xffff_0000) != 0);
            c.of = c.cf;
        }
        _ => {
            let r = (c.eax as u64).wrapping_mul(src as u64);
            c.eax = r as u32;
            c.edx = (r >> 32) as u32;
            c.cf = u8::from(c.edx != 0);
            c.of = c.cf;
        }
    }
}

pub(crate) fn imul1(c: &mut Cpu, src: u32, size: i32) {
    match size {
        1 => {
            let r = ((c.eax as i8 as i32) * (src as i8 as i32)) as i16;
            c.eax = (c.eax & 0xffff_0000) | (r as u16) as u32;
            c.cf = u8::from(r != r as i8 as i16);
            c.of = c.cf;
        }
        2 => {
            let r = (c.eax as i16 as i32).wrapping_mul(src as i16 as i32);
            c.eax = (c.eax & 0xffff_0000) | ((r as u32) & 0xffff);
            c.edx = (c.edx & 0xffff_0000) | (((r as u32) >> 16) & 0xffff);
            c.cf = u8::from(r != r as i16 as i32);
            c.of = c.cf;
        }
        _ => {
            let r = (c.eax as i32 as i64).wrapping_mul(src as i32 as i64);
            c.eax = r as u32;
            c.edx = (r >> 32) as u32;
            c.cf = u8::from(r != r as i32 as i64);
            c.of = c.cf;
        }
    }
}

pub(crate) fn div(c: &mut Cpu, src: u32, size: i32) {
    let src = mask(src, size);
    if src == 0 {
        eprintln!("x86: division by zero at eip={:08x}", c.eip);
        std::process::abort();
    }
    match size {
        1 => {
            let ax = c.eax as u16;
            let q = ax / (src as u8) as u16;
            let r = ax % (src as u8) as u16;
            c.eax = (c.eax & 0xffff_0000) | (q as u32 & 0xff) | ((r as u32) << 8);
        }
        2 => {
            let v = ((c.edx & 0xffff) << 16) | (c.eax & 0xffff);
            let d = src as u16 as u32;
            c.eax = (c.eax & 0xffff_0000) | ((v / d) & 0xffff);
            c.edx = (c.edx & 0xffff_0000) | ((v % d) & 0xffff);
        }
        _ => {
            let v = ((c.edx as u64) << 32) | c.eax as u64;
            c.eax = (v / src as u64) as u32;
            c.edx = (v % src as u64) as u32;
        }
    }
}

pub(crate) fn idiv(c: &mut Cpu, src: u32, size: i32) {
    let src = mask(src, size);
    if src == 0 {
        eprintln!("x86: division by zero at eip={:08x}", c.eip);
        std::process::abort();
    }
    match size {
        1 => {
            let ax = c.eax as i16;
            let d = src as i8 as i32;
            let q = (ax as i32) / d;
            let r = (ax as i32) % d;
            c.eax = (c.eax & 0xffff_0000) | (q as u8) as u32 | (((r as u8) as u32) << 8);
        }
        2 => {
            let v = (((c.edx & 0xffff) << 16) | (c.eax & 0xffff)) as i32 as i64;
            let d = src as i16 as i64;
            c.eax = (c.eax & 0xffff_0000) | (((v / d) as u16) as u32);
            c.edx = (c.edx & 0xffff_0000) | (((v % d) as u16) as u32);
        }
        _ => {
            let v = (((c.edx as u64) << 32) | c.eax as u64) as i64;
            let d = src as i32 as i64;
            c.eax = (v as i128 / d as i128) as u32;
            c.edx = (v as i128 % d as i128) as u32;
        }
    }
}

/* --------------------------------------------------------------- strings */
pub(crate) fn string(c: &mut Cpu, kind: i32, size: i32, rep: i32) {
    if rep != 0 && c.ecx == 0 {
        return;
    }
    let step = if c.df != 0 { -size } else { size };
    let count = if rep != 0 { c.ecx } else { 1 };
    for _ in 0..count {
        match kind {
            0 => {
                match size {
                    1 => abi::mem_set_u8(c.edi, abi::mem_u8(c.esi)),
                    2 => abi::mem_set_u16(c.edi, abi::mem_u16(c.esi)),
                    _ => abi::mem_set_u32(c.edi, abi::mem_u32(c.esi)),
                }
                c.esi = add_signed(c.esi, step);
                c.edi = add_signed(c.edi, step);
            }
            1 => {
                match size {
                    1 => abi::mem_set_u8(c.edi, c.eax as u8),
                    2 => abi::mem_set_u16(c.edi, c.eax as u16),
                    _ => abi::mem_set_u32(c.edi, c.eax),
                }
                c.edi = add_signed(c.edi, step);
            }
            2 => {
                match size {
                    1 => c.eax = (c.eax & 0xffff_ff00) | abi::mem_u8(c.esi) as u32,
                    2 => c.eax = (c.eax & 0xffff_0000) | abi::mem_u16(c.esi) as u32,
                    _ => c.eax = abi::mem_u32(c.esi),
                }
                c.esi = add_signed(c.esi, step);
            }
            3 => {
                let (a, b) = match size {
                    1 => (abi::mem_u8(c.esi) as u32, abi::mem_u8(c.edi) as u32),
                    2 => (abi::mem_u16(c.esi) as u32, abi::mem_u16(c.edi) as u32),
                    _ => (abi::mem_u32(c.esi), abi::mem_u32(c.edi)),
                };
                sub_flags(c, a, b, size);
                c.esi = add_signed(c.esi, step);
                c.edi = add_signed(c.edi, step);
            }
            _ => {
                let b = match size {
                    1 => abi::mem_u8(c.edi) as u32,
                    2 => abi::mem_u16(c.edi) as u32,
                    _ => abi::mem_u32(c.edi),
                };
                let a = match size {
                    1 => c.eax & 0xff,
                    2 => c.eax & 0xffff,
                    _ => c.eax,
                };
                sub_flags(c, a, b, size);
                c.edi = add_signed(c.edi, step);
            }
        }
        if rep != 0 {
            c.ecx = c.ecx.wrapping_sub(1);
            if rep == 1 && (kind == 3 || kind == 4) && c.zf == 0 {
                break;
            }
            if rep == 2 && (kind == 3 || kind == 4) && c.zf != 0 {
                break;
            }
        }
    }
}

fn add_signed(base: u32, delta: i32) -> u32 {
    if delta < 0 {
        base.wrapping_sub(delta.unsigned_abs())
    } else {
        base.wrapping_add(delta as u32)
    }
}

/* ----------------------------------------------------- flags/cpuid/rdtsc */
pub(crate) fn sahf(c: &mut Cpu) {
    let ah = (c.eax >> 8) & 0xff;
    c.cf = u8::from(ah & 0x01 != 0);
    c.pf = u8::from(ah & 0x04 != 0);
    c.af = u8::from(ah & 0x10 != 0);
    c.zf = u8::from(ah & 0x40 != 0);
    c.sf = u8::from(ah & 0x80 != 0);
}

pub(crate) fn lahf(c: &mut Cpu) {
    let mut ah = 0x02u32;
    if c.cf != 0 { ah |= 0x01; }
    if c.pf != 0 { ah |= 0x04; }
    if c.af != 0 { ah |= 0x10; }
    if c.zf != 0 { ah |= 0x40; }
    if c.sf != 0 { ah |= 0x80; }
    c.eax = (c.eax & 0xffff_00ff) | (ah << 8);
}

pub(crate) fn cpuid(c: &mut Cpu) {
    let leaf = c.eax;
    let mut a = 0u32;
    let mut b = 0u32;
    let mut cc = 0u32;
    let mut d = 0u32;
    match leaf {
        0 => {
            a = 1;
            b = 0x756e_6547; /* Genu */
            d = 0x4965_6e69; /* ineI */
            cc = 0x6c65_746e; /* ntel */
        }
        1 => {
            a = 0x0001_06a5;
            b = 0x0001_0800 | (1u32 << 16);
            cc = 0x0040_0103;
            d = 0x078b_fbff;
        }
        0x8000_0000 => a = 0x8000_0008,
        0x8000_0001 => {
            a = 0;
            d = 0x2010_0800;
        }
        0x8000_0008 => a = 0x0000_3020,
        _ => {}
    }
    c.eax = a;
    c.ebx = b;
    c.ecx = cc;
    c.edx = d;
}

pub(crate) fn rdtsc(c: &mut Cpu) {
    let t = ffi::rdtsc_value();
    c.eax = t as u32;
    c.edx = (t >> 32) as u32;
}

/* --------------------------------------------------------- fs:/gs: access */
pub(crate) fn fs_read32(c: &mut Cpu, ea: u32) -> u32 { abi::mem_u32(c.teb.wrapping_add(ea)) }
pub(crate) fn fs_read16(c: &mut Cpu, ea: u32) -> u32 { abi::mem_u16(c.teb.wrapping_add(ea)) as u32 }
pub(crate) fn fs_read8(c: &mut Cpu, ea: u32) -> u32 { abi::mem_u8(c.teb.wrapping_add(ea)) as u32 }
pub(crate) fn fs_write32(c: &mut Cpu, ea: u32, v: u32) { abi::mem_set_u32(c.teb.wrapping_add(ea), v) }
pub(crate) fn fs_write16(c: &mut Cpu, ea: u32, v: u32) { abi::mem_set_u16(c.teb.wrapping_add(ea), v as u16) }
pub(crate) fn fs_write8(c: &mut Cpu, ea: u32, v: u32) { abi::mem_set_u8(c.teb.wrapping_add(ea), v as u8) }
pub(crate) fn gs_read32(c: &mut Cpu, ea: u32) -> u32 { abi::mem_u32(c.gs_base.wrapping_add(ea)) }
pub(crate) fn gs_read16(c: &mut Cpu, ea: u32) -> u32 { abi::mem_u16(c.gs_base.wrapping_add(ea)) as u32 }
pub(crate) fn gs_read8(c: &mut Cpu, ea: u32) -> u32 { abi::mem_u8(c.gs_base.wrapping_add(ea)) as u32 }
pub(crate) fn gs_write32(c: &mut Cpu, ea: u32, v: u32) { abi::mem_set_u32(c.gs_base.wrapping_add(ea), v) }
pub(crate) fn gs_write16(c: &mut Cpu, ea: u32, v: u32) { abi::mem_set_u16(c.gs_base.wrapping_add(ea), v as u16) }
pub(crate) fn gs_write8(c: &mut Cpu, ea: u32, v: u32) { abi::mem_set_u8(c.gs_base.wrapping_add(ea), v as u8) }

/* ------------------------------------------------------------------- SSE */
pub(crate) fn xmm_get(c: &Cpu, r: i32, size: i32) -> u64 {
    if size == 1 {
        c.xmm[r as usize][0] & 0xffff_ffff
    } else {
        c.xmm[r as usize][0]
    }
}

pub(crate) fn xmm_set(c: &mut Cpu, r: i32, size: i32, v: u64) {
    if size == 1 {
        let idx = r as usize;
        c.xmm[idx][0] = (c.xmm[idx][0] & !0xffff_ffffu64) | (v & 0xffff_ffff);
    } else {
        c.xmm[r as usize][0] = v;
    }
}

pub(crate) fn xmm_zero(c: &mut Cpu, r: i32) {
    c.xmm[r as usize][0] = 0;
    c.xmm[r as usize][1] = 0;
}

pub(crate) fn xmm_copy(c: &mut Cpu, d: i32, s: i32, size: i32) {
    let d = d as usize;
    let s = s as usize;
    if size == 1 {
        c.xmm[d][0] = (c.xmm[d][0] & !0xffff_ffffu64) | (c.xmm[s][0] & 0xffff_ffff);
    } else if size == 2 {
        c.xmm[d][0] = c.xmm[s][0];
    } else {
        c.xmm[d][0] = c.xmm[s][0];
        c.xmm[d][1] = c.xmm[s][1];
    }
}

pub(crate) fn sse_load(_c: &mut Cpu, ea: u32, size: i32) -> u64 {
    if size == 1 {
        abi::mem_u32(ea) as u64
    } else {
        abi::mem_u64(ea)
    }
}

pub(crate) fn sse_store_xmm(c: &mut Cpu, r: i32, ea: u32, size: i32) {
    if size == 1 {
        abi::mem_set_u32(ea, c.xmm[r as usize][0] as u32);
    } else if size == 2 {
        abi::mem_set_u64(ea, c.xmm[r as usize][0]);
    } else {
        abi::mem_set_u64(ea, c.xmm[r as usize][0]);
        abi::mem_set_u64(ea.wrapping_add(8), c.xmm[r as usize][1]);
    }
}

pub(crate) fn sse_load_xmm(c: &mut Cpu, r: i32, ea: u32, size: i32) {
    let idx = r as usize;
    if size == 1 {
        c.xmm[idx][0] = abi::mem_u32(ea) as u64;
        c.xmm[idx][1] = 0;
    } else if size == 2 {
        c.xmm[idx][0] = abi::mem_u64(ea);
        c.xmm[idx][1] = 0;
    } else {
        c.xmm[idx][0] = abi::mem_u64(ea);
        c.xmm[idx][1] = abi::mem_u64(ea.wrapping_add(8));
    }
}

pub(crate) fn xmm_get64(c: &Cpu, r: i32, half: i32) -> u64 {
    c.xmm[r as usize][(half & 1) as usize]
}

pub(crate) fn xmm_set64(c: &mut Cpu, r: i32, half: i32, v: u64) {
    c.xmm[r as usize][(half & 1) as usize] = v;
}

pub(crate) fn xmm_lo32(c: &Cpu, r: i32) -> u32 {
    c.xmm[r as usize][0] as u32
}

pub(crate) fn xmm_set_lo32(c: &mut Cpu, r: i32, v: u32) {
    let idx = r as usize;
    c.xmm[idx][0] = (c.xmm[idx][0] & !0xffff_ffffu64) | v as u64;
}

pub(crate) fn sse_setop(c: &mut Cpu, r: i32, size: i32, a: u64, b: u64, op: i32) {
    let idx = r as usize;
    if size == 1 {
        if op >= 4 {
            let ua = a as u32;
            let ub = b as u32;
            let ur = match op {
                4 => ua & ub,
                5 => (!ua) & ub,
                6 => ua | ub,
                _ => ua ^ ub,
            };
            c.xmm[idx][0] = (c.xmm[idx][0] & !0xffff_ffffu64) | ur as u64;
            return;
        }
        let x = f32::from_bits(a as u32);
        let y = f32::from_bits(b as u32);
        let z = match op {
            0 => x + y,
            1 => x - y,
            2 => x * y,
            _ => x / y,
        };
        c.xmm[idx][0] = (c.xmm[idx][0] & !0xffff_ffffu64) | z.to_bits() as u64;
        return;
    }
    match op {
        0 | 1 | 2 | 3 => {
            let x = f64::from_bits(a);
            let y = f64::from_bits(b);
            let z = match op {
                0 => x + y,
                1 => x - y,
                2 => x * y,
                _ => x / y,
            };
            c.xmm[idx][0] = z.to_bits();
        }
        4 => c.xmm[idx][0] = a & b,
        5 => c.xmm[idx][0] = (!a) & b,
        6 => c.xmm[idx][0] = a | b,
        7 => c.xmm[idx][0] = a ^ b,
        _ => c.xmm[idx][0] = 0,
    }
}

pub(crate) fn sse_pd_op(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64, op: i32) {
    let idx = r as usize;
    let src = [v_lo, v_hi];
    for half in 0..2 {
        let a = c.xmm[idx][half];
        let b = src[half];
        c.xmm[idx][half] = match op {
            0..=3 => {
                let x = f64::from_bits(a);
                let y = f64::from_bits(b);
                let z = match op {
                    0 => x + y,
                    1 => x - y,
                    2 => x * y,
                    _ => x / y,
                };
                z.to_bits()
            }
            4 => a & b,
            5 => (!a) & b,
            6 => a | b,
            7 => a ^ b,
            _ => 0,
        };
    }
}

pub(crate) fn sse_intop(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64, op: i32) {
    let idx = r as usize;
    match op {
        0 => {
            c.xmm[idx][0] ^= v_lo;
            c.xmm[idx][1] ^= v_hi;
        }
        1 => {
            c.xmm[idx][0] |= v_lo;
            c.xmm[idx][1] |= v_hi;
        }
        2 => {
            c.xmm[idx][0] &= v_lo;
            c.xmm[idx][1] &= v_hi;
        }
        3 => {
            c.xmm[idx][0] = (!c.xmm[idx][0]) & v_lo;
            c.xmm[idx][1] = (!c.xmm[idx][1]) & v_hi;
        }
        4 => {
            let src = [v_lo, v_hi];
            for i in 0..4usize {
                let half = i / 2;
                let shift = ((i & 1) * 32) as u32;
                let a = (c.xmm[idx][half] >> shift) as u32;
                let b = (src[half] >> shift) as u32;
                let eq = if a == b { 0xffff_ffffu64 } else { 0 };
                c.xmm[idx][half] = (c.xmm[idx][half] & !(0xffff_ffffu64 << shift)) | (eq << shift);
            }
        }
        5 => {
            let src = [v_lo, v_hi];
            for i in 0..16usize {
                let half = i / 8;
                let shift = ((i & 7) * 8) as u32;
                let a = (c.xmm[idx][half] >> shift) as u8;
                let b = (src[half] >> shift) as u8;
                let eq = if a == b { 0xffu64 } else { 0 };
                c.xmm[idx][half] = (c.xmm[idx][half] & !(0xffu64 << shift)) | (eq << shift);
            }
        }
        _ => {
            let src = [v_lo, v_hi];
            for i in 0..8usize {
                let half = i / 4;
                let shift = ((i & 3) * 16) as u32;
                let a = (c.xmm[idx][half] >> shift) as u16;
                let b = (src[half] >> shift) as u16;
                let eq = if a == b { 0xffffu64 } else { 0 };
                c.xmm[idx][half] = (c.xmm[idx][half] & !(0xffffu64 << shift)) | (eq << shift);
            }
        }
    }
}

pub(crate) fn sse_comis(c: &mut Cpu, a: u64, b: u64) {
    let x = f64::from_bits(a);
    let y = f64::from_bits(b);
    let unordered = x.is_nan() || y.is_nan();
    c.zf = u8::from(unordered || x == y);
    c.pf = u8::from(unordered);
    c.cf = u8::from(unordered || x < y);
    c.of = 0;
    c.sf = 0;
    c.af = 0;
}

pub(crate) fn sse_comiss(c: &mut Cpu, a: u64, b: u64) {
    let x = f32::from_bits(a as u32);
    let y = f32::from_bits(b as u32);
    let unordered = x.is_nan() || y.is_nan();
    c.zf = u8::from(unordered || x == y);
    c.pf = u8::from(unordered);
    c.cf = u8::from(unordered || x < y);
    c.of = 0;
    c.sf = 0;
    c.af = 0;
}

pub(crate) fn sse_unpck(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64, high: i32, qwords: i32) {
    let idx = r as usize;
    if qwords != 0 {
        let h = usize::from(high != 0);
        let d = c.xmm[idx][h];
        let s = if high != 0 { v_hi } else { v_lo };
        c.xmm[idx][0] = d;
        c.xmm[idx][1] = s;
    } else {
        let d0 = c.xmm[idx][0] as u32 as u64;
        let d1 = (c.xmm[idx][0] >> 32) as u32 as u64;
        let d2 = c.xmm[idx][1] as u32 as u64;
        let d3 = (c.xmm[idx][1] >> 32) as u32 as u64;
        let s0 = v_lo as u32 as u64;
        let s1 = (v_lo >> 32) as u32 as u64;
        let s2 = v_hi as u32 as u64;
        let s3 = (v_hi >> 32) as u32 as u64;
        if high != 0 {
            c.xmm[idx][0] = d2 | (s2 << 32);
            c.xmm[idx][1] = d3 | (s3 << 32);
        } else {
            c.xmm[idx][0] = d0 | (s0 << 32);
            c.xmm[idx][1] = d1 | (s1 << 32);
        }
    }
}

pub(crate) fn shufpd(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64, imm: i32) {
    let idx = r as usize;
    // SHUFPD takes the low result qword from DEST and the high one from SRC.
    let lo = if imm & 1 != 0 { c.xmm[idx][1] } else { c.xmm[idx][0] };
    let hi = if imm & 2 != 0 { v_hi } else { v_lo };
    c.xmm[idx][0] = lo;
    c.xmm[idx][1] = hi;
}

pub(crate) fn pshufd(c: &mut Cpu, r: i32, imm: i32, src_lo: u64, src_hi: u64) {
    let full = [src_lo, src_hi];
    let mut out = [0u64, 0u64];
    for i in 0..4usize {
        let idx = ((imm as u32 >> (i * 2)) & 3) as usize;
        let v = (full[idx >> 1] >> ((idx & 1) * 32)) as u32;
        out[i >> 1] |= (v as u64) << ((i & 1) * 32);
    }
    c.xmm[r as usize][0] = out[0];
    c.xmm[r as usize][1] = out[1];
}

pub(crate) fn psrlq(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    if cnt < 0 || cnt > 63 {
        c.xmm[idx][0] = 0;
        c.xmm[idx][1] = 0;
        return;
    }
    let sh = cnt as u32;
    if sh == 0 {
        return;
    }
    // PSRLQ shifts each 64-bit element independently: no cross-lane borrow.
    c.xmm[idx][0] >>= sh;
    c.xmm[idx][1] >>= sh;
}

pub(crate) fn psllq(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    if cnt < 0 || cnt > 63 {
        c.xmm[idx][0] = 0;
        c.xmm[idx][1] = 0;
        return;
    }
    let sh = cnt as u32;
    if sh == 0 {
        return;
    }
    // PSLLQ shifts each 64-bit element independently: no cross-lane borrow.
    c.xmm[idx][0] <<= sh;
    c.xmm[idx][1] <<= sh;
}

pub(crate) fn psrld(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    if cnt < 0 || cnt > 31 {
        c.xmm[idx][0] = 0;
        c.xmm[idx][1] = 0;
        return;
    }
    let sh = cnt as u32;
    if sh == 0 {
        return;
    }
    for i in 0..2usize {
        let lo = c.xmm[idx][i] as u32;
        let hi = (c.xmm[idx][i] >> 32) as u32;
        c.xmm[idx][i] = (lo >> sh) as u64 | (((hi >> sh) as u64) << 32);
    }
}

pub(crate) fn pslld(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    if cnt < 0 || cnt > 31 {
        c.xmm[idx][0] = 0;
        c.xmm[idx][1] = 0;
        return;
    }
    let sh = cnt as u32;
    if sh == 0 {
        return;
    }
    for i in 0..2usize {
        let lo = c.xmm[idx][i] as u32;
        let hi = (c.xmm[idx][i] >> 32) as u32;
        c.xmm[idx][i] = ((lo << sh) as u64) | (((hi << sh) as u64) << 32);
    }
}

/// PADDD/PSUBD/PADDQ/PSUBQ: operate on every element, not just the low dword.
pub(crate) fn sse_padd(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64, dwords: i32, sub: i32) {
    let idx = r as usize;
    let src = [v_lo, v_hi];
    let count = if dwords != 0 { 4usize } else { 2usize };
    for i in 0..count {
        // Each qword is a separate array lane; qword elements never need a
        // 64-bit shift inside a lane (that would overflow the shift amount).
        let half = if dwords != 0 { i / 2 } else { i };
        let shift = if dwords != 0 { ((i & 1) * 32) as u32 } else { 0u32 };
        let mask = if dwords != 0 { 0xffff_ffffu64 } else { u64::MAX };
        let a = (c.xmm[idx][half] >> shift) & mask;
        let b = (src[half] >> shift) & mask;
        let value = if sub != 0 { a.wrapping_sub(b) } else { a.wrapping_add(b) } & mask;
        c.xmm[idx][half] = (c.xmm[idx][half] & !(mask << shift)) | (value << shift);
    }
}

pub(crate) fn psrlw(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    if cnt < 0 || cnt > 15 {
        c.xmm[idx][0] = 0;
        c.xmm[idx][1] = 0;
        return;
    }
    let sh = cnt as u32;
    if sh == 0 {
        return;
    }
    for i in 0..8usize {
        let half = i / 4;
        let shift = ((i & 3) * 16) as u32;
        let v = (c.xmm[idx][half] >> shift) as u16;
        let res = v >> sh;
        c.xmm[idx][half] = (c.xmm[idx][half] & !(0xffffu64 << shift)) | ((res as u64) << shift);
    }
}

pub(crate) fn psllw(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    if cnt < 0 || cnt > 15 {
        c.xmm[idx][0] = 0;
        c.xmm[idx][1] = 0;
        return;
    }
    let sh = cnt as u32;
    if sh == 0 {
        return;
    }
    for i in 0..8usize {
        let half = i / 4;
        let shift = ((i & 3) * 16) as u32;
        let v = (c.xmm[idx][half] >> shift) as u16;
        let res = v << sh;
        c.xmm[idx][half] = (c.xmm[idx][half] & !(0xffffu64 << shift)) | ((res as u64) << shift);
    }
}

pub(crate) fn psraw(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    let sh = (cnt as u32).min(15);
    for i in 0..8usize {
        let half = i / 4;
        let shift = ((i & 3) * 16) as u32;
        let v = (c.xmm[idx][half] >> shift) as u16 as i16;
        let res = (v >> sh) as u16;
        c.xmm[idx][half] = (c.xmm[idx][half] & !(0xffffu64 << shift)) | ((res as u64) << shift);
    }
}

pub(crate) fn psrad(c: &mut Cpu, r: i32, cnt: i32) {
    let idx = r as usize;
    let sh = (cnt as u32).min(31);
    for i in 0..2usize {
        let v = (c.xmm[idx][i] >> 32) as u32 as i32;
        let lo = c.xmm[idx][i] as u32 as i32;
        c.xmm[idx][i] = ((lo >> sh) as u32 as u64) | (((v >> sh) as u32 as u64) << 32);
    }
}

pub(crate) fn pmovmskb(c: &Cpu, r: i32) -> u32 {
    let idx = r as usize;
    let mut m = 0u32;
    for i in 0..16usize {
        let b = (c.xmm[idx][i / 8] >> ((i & 7) * 8)) as u8;
        if b & 0x80 != 0 {
            m |= 1 << i;
        }
    }
    m
}

pub(crate) fn pextrw(c: &Cpu, r: i32, idx: i32) -> u32 {
    let i = (idx & 7) as usize;
    ((c.xmm[r as usize][i / 4] >> (((i & 3) * 16) as u32)) & 0xffff) as u32
}

pub(crate) fn pinsrw(c: &mut Cpu, r: i32, idx: i32, v: u64) {
    let i = (idx & 7) as usize;
    let shift = ((i & 3) * 16) as u32;
    let half = i / 4;
    let ri = r as usize;
    c.xmm[ri][half] = (c.xmm[ri][half] & !(0xffffu64 << shift)) | ((v & 0xffff) << shift);
}

pub(crate) fn pmaxsw(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    let ri = r as usize;
    let src = [v_lo, v_hi];
    for i in 0..8usize {
        let half = i / 4;
        let sh = ((i & 3) * 16) as u32;
        let a = (c.xmm[ri][half] >> sh) as u16 as i16;
        let b = (src[half] >> sh) as u16 as i16;
        let m = if a > b { a } else { b };
        c.xmm[ri][half] = (c.xmm[ri][half] & !(0xffffu64 << sh)) | ((m as u16 as u64) << sh);
    }
}

pub(crate) fn pminsw(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    let ri = r as usize;
    let src = [v_lo, v_hi];
    for i in 0..8usize {
        let half = i / 4;
        let sh = ((i & 3) * 16) as u32;
        let a = (c.xmm[ri][half] >> sh) as u16 as i16;
        let b = (src[half] >> sh) as u16 as i16;
        let m = if a < b { a } else { b };
        c.xmm[ri][half] = (c.xmm[ri][half] & !(0xffffu64 << sh)) | ((m as u16 as u64) << sh);
    }
}

pub(crate) fn pmulhw(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    let ri = r as usize;
    let src = [v_lo, v_hi];
    for i in 0..8usize {
        let half = i / 4;
        let sh = ((i & 3) * 16) as u32;
        let a = (c.xmm[ri][half] >> sh) as u16 as i16 as i32;
        let b = (src[half] >> sh) as u16 as i16 as i32;
        let m = ((a * b) >> 16) as i16;
        c.xmm[ri][half] = (c.xmm[ri][half] & !(0xffffu64 << sh)) | ((m as u16 as u64) << sh);
    }
}

pub(crate) fn pmaddwd(c: &mut Cpu, r: i32, v_lo: u64, v_hi: u64) {
    let ri = r as usize;
    let src = [v_lo, v_hi];
    let dst = c.xmm[ri];
    let mut out = [0u64; 2];
    for half in 0..2usize {
        let mut q = 0u64;
        for dw in 0..2usize {
            let mut res = 0i32;
            for j in 0..2usize {
                let sh = (dw * 32 + j * 16) as u32;
                let a = (dst[half] >> sh) as u16 as i16 as i32;
                let b = (src[half] >> sh) as u16 as i16 as i32;
                res = res.wrapping_add(a.wrapping_mul(b));
            }
            q |= (res as u32 as u64) << (dw * 32);
        }
        out[half] = q;
    }
    c.xmm[ri] = out;
}

pub(crate) fn i2d(v: u32) -> u64 {
    (v as i32 as f64).to_bits()
}

pub(crate) fn i2f(v: u32) -> u32 {
    (v as i32 as f32).to_bits()
}

pub(crate) fn d2i(bits: u64) -> u32 {
    let d = f64::from_bits(bits);
    if d.is_nan() || d >= 2147483648.0 || d < -2147483648.0 {
        return 0x8000_0000;
    }
    d as i32 as u32
}

pub(crate) fn sqrt(bits: u64) -> u64 {
    f64::from_bits(bits).sqrt().to_bits()
}

/* --------------------------------------------------------------- helpers */
fn parse_hex(text: &str) -> Option<(u32, &str)> {
    let mut rest = text.trim_start();
    if let Some(stripped) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        rest = stripped;
    }
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] as char).is_ascii_hexdigit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let value = u32::from_str_radix(&rest[..i], 16).ok()?;
    Some((value, &rest[i..]))
}

fn parse_dec(text: &str) -> (u64, &str) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return (0, text);
    }
    let value = text[..i].parse::<u64>().unwrap_or(0);
    (value, &text[i..])
}
