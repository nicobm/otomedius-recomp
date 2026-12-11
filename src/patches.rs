//! Deliberate deviations from the original binary: Rust translation of
//! the original `patches` module.
//!
//! `x86_patch_call` is consulted before entering a function. Returning 1 means
//! the call was emulated and the dispatcher should continue at the fake return
//! address. Debug traces keep the verification gate's expected lines.

#![forbid(unsafe_code)]

use crate::{abi, card, movie};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

static LAST_FREE_P: AtomicU32 = AtomicU32::new(0);
static LAST_FREE_CALLER: AtomicU32 = AtomicU32::new(0);

fn enabled(name: &str) -> bool {
    std::env::var_os(name).map(|v| !v.is_empty() && v != "0").unwrap_or(false)
}

fn once(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::Relaxed)
}

fn f32_at(addr: u32) -> f32 { f32::from_bits(abi::mem_u32(addr)) }

fn fake_ret(eax: u32) -> i32 {
    let esp = abi::cpu_esp();
    abi::cpu_set_eax(eax);
    abi::cpu_set_eip(abi::mem_u32(esp));
    abi::cpu_set_esp(esp.wrapping_add(4));
    1
}

fn skip_chksum() -> bool { !enabled("OTOMEDIUS_CHKSUM") }

fn bootdbg(addr: u32) {
    if !enabled("OTOMEDIUS_BOOTDBG") {
        return;
    }
    let present = abi::render_presents();
    match addr {
        0x4547e0 => {
            static CALLS: AtomicU32 = AtomicU32::new(0);
            static LAST_STATE: AtomicI32 = AtomicI32::new(-1);
            static LAST_SUB: AtomicI32 = AtomicI32::new(-1);
            let mgr = abi::mem_u32(0x5de24c);
            if mgr != 0 {
                let state = abi::mem_u8(mgr.wrapping_add(0xc)) as i32;
                let sub = abi::mem_u8(mgr.wrapping_add(0xd)) as i32;
                if state != LAST_STATE.load(Ordering::Relaxed) || sub != LAST_SUB.load(Ordering::Relaxed) {
                    LAST_STATE.store(state, Ordering::Relaxed);
                    LAST_SUB.store(sub, Ordering::Relaxed);
                    abi::log(&format!(
                        "bootdbg: [present {present}] update #{} state={state} sub={sub} io={} slot258={:08x} mask220={:08x} mask224={:08x}",
                        CALLS.load(Ordering::Relaxed), abi::mem_u8(0x5e2136),
                        abi::mem_u32(0x5de258), abi::mem_u32(0x5de220), abi::mem_u32(0x5de224)
                    ));
                }
                CALLS.fetch_add(1, Ordering::Relaxed);
            }
        }
        0x419170 | 0x419330 | 0x4193a0 | 0x418040 | 0x419d00 | 0x418190 => {
            abi::log(&format!(
                "bootdbg: [present {present}] LOADER {addr:05x} esi={:x} ebx={:x} arg0={:x} h={:x} curid={:x} state={} head={} tail={}",
                abi::cpu_esi(), abi::cpu_ebx(), abi::mem_u32(abi::cpu_esp().wrapping_add(4)),
                abi::mem_u32(0x5bc914), abi::mem_u32(0x5bc918), abi::mem_u32(0x5bc91c),
                abi::mem_u32(0x5dcf90), abi::mem_u32(0x5dcf94)
            ));
        }
        0x415ce0 => abi::log(&format!(
            "bootdbg: [present {present}] 415ce0 model build count(ebx)={} model={:08x}",
            abi::cpu_ebx(), abi::cpu_esi()
        )),
        0x4142b0 => {
            static NMALLOC: AtomicU32 = AtomicU32::new(0);
            if enabled("OTOMEDIUS_MALLOCDBG") && NMALLOC.fetch_add(1, Ordering::Relaxed) < 400 {
                let desc = abi::mem_u32(abi::cpu_esp().wrapping_add(4));
                abi::log(&format!(
                    "bootdbg: MallocLocal({}) desc={desc:08x} first={:08x} name={:08x}",
                    abi::mem_u32(abi::cpu_esp().wrapping_add(8)),
                    if desc != 0 { abi::mem_u32(desc.wrapping_add(4)) } else { 0 },
                    if desc != 0 { abi::mem_u32(desc) } else { 0 }
                ));
            }
        }
        0x414460 => {
            let p = abi::cpu_eax();
            if p >= 0x18 && abi::mem_u32(p.wrapping_sub(0x18)) & 3 != 0 {
                abi::log(&format!(
                    "bootdbg: [present {present}] BAD FreeLocal({p:08x}) hdr={:08x} caller={:08x}",
                    abi::mem_u32(p.wrapping_sub(0x18)), abi::mem_u32(abi::cpu_esp())
                ));
            }
        }
        0x429210 => abi::log(&format!(
            "bootdbg: manager ctor this={:08x} slot258={:08x}",
            abi::cpu_esi(), abi::mem_u32(0x5de258)
        )),
        0x429340 => {
            static LAST: AtomicI32 = AtomicI32::new(-1);
            static PRESENT_LAST: AtomicU32 = AtomicU32::new(0);
            let this = abi::cpu_ecx();
            let state = if this != 0 { abi::mem_u8(this.wrapping_add(0xa)) as i32 } else { -1 };
            let last_present = PRESENT_LAST.load(Ordering::Relaxed);
            if state != LAST.load(Ordering::Relaxed) || present.wrapping_sub(last_present) >= 120 {
                LAST.store(state, Ordering::Relaxed);
                PRESENT_LAST.store(present, Ordering::Relaxed);
                abi::log(&format!(
                    "bootdbg: [present {present}] DEMO state={state} slot25c={:08x} slot260={:08x} io={} mask220={:08x} slot258={:08x}",
                    abi::mem_u32(0x5de25c), abi::mem_u32(0x5de260), abi::mem_u8(0x5e2136),
                    abi::mem_u32(0x5de220), abi::mem_u32(0x5de258)
                ));
            }
        }
        0x42e1f0 => {
            static N: AtomicU32 = AtomicU32::new(0);
            abi::log(&format!(
                "bootdbg: [present {present}] CGameMan ctor #{} this={:08x} slot260={:08x} mask220={:08x}",
                N.fetch_add(1, Ordering::Relaxed) + 1,
                abi::mem_u32(abi::cpu_esp().wrapping_add(4)),
                abi::mem_u32(0x5de260), abi::mem_u32(0x5de220)
            ));
        }
        0x429443 => abi::log(&format!(
            "bootdbg: [present {present}] CGameMan ctor returned, eax={:08x} slot260={:08x} mask220={:08x}",
            abi::cpu_eax(), abi::mem_u32(0x5de260), abi::mem_u32(0x5de220)
        )),
        _ => {}
    }
}

pub(crate) fn x86_patch_call(addr: u32) -> i32 {
    bootdbg(addr);

    // CPlayer02::Init waits for the .x animation interface. Without .x parsing
    // the field is NULL; install the empty COM object so the scene advances.
    if addr == 0x004e_cbf3 {
        let this = abi::cpu_esi();
        let a = if this != 0 { abi::mem_u32(this.wrapping_add(0x94)) } else { 0 };
        let b = if a != 0 { abi::mem_u32(a.wrapping_add(8)) } else { 0 };
        if b != 0 && abi::mem_u32(b.wrapping_add(0x150)) == 0 {
            abi::mem_set_u32(b.wrapping_add(0x150), abi::fake_model_iface());
            static FIRED: AtomicBool = AtomicBool::new(false);
            if once(&FIRED) {
                abi::log("config: no .x animation for this scene, using an empty motion object");
            }
        }
    }

    match addr {
        0x439bb0 | 0x40e150 => return 0,
        0x415790 => {
            let this = abi::cpu_esi();
            if this != 0 && abi::mem_u32(this.wrapping_add(8)) == 0 {
                abi::cpu_set_eax(0);
                return fake_ret(0);
            }
            return 0;
        }
        0x414460 => {
            let p = abi::cpu_eax();
            LAST_FREE_P.store(p, Ordering::Relaxed);
            LAST_FREE_CALLER.store(abi::mem_u32(abi::cpu_esp()), Ordering::Relaxed);
            if LAST_FREE_CALLER.load(Ordering::Relaxed) == 0x4157ed && abi::cpu_esi() != 0 {
                abi::mem_set_u32(abi::cpu_esi().wrapping_add(8), 0);
            }
            if p >= 0x18 && abi::mem_u32(p.wrapping_sub(0x18)) & 3 != 0 {
                return fake_ret(0);
            }
            return 0;
        }
        0x4210f3 => {
            if card::card_skip_pin() != 0 && abi::mem_u8(abi::cpu_ebx().wrapping_add(0x7a)) != 3 {
                abi::mem_set_u8(abi::cpu_ebx().wrapping_add(0x29d), 3);
                let esp = abi::cpu_esp();
                abi::cpu_set_edi(abi::mem_u32(esp));
                abi::cpu_set_esi(abi::mem_u32(esp.wrapping_add(4)));
                let ebp = abi::cpu_ebp();
                abi::cpu_set_esp(ebp);
                let new_ebp = abi::mem_u32(ebp);
                abi::cpu_set_eip(abi::mem_u32(ebp.wrapping_add(4)));
                abi::cpu_set_esp(ebp.wrapping_add(8));
                abi::cpu_set_ebp(new_ebp);
                let _ = esp;
                return 1;
            }
            return 0;
        }
        0x40ed00 => {
            if skip_chksum() { return fake_ret(1); }
            return 0;
        }
        0x418040 => {
            let id = abi::mem_u32(abi::cpu_esp().wrapping_add(4));
            if id >= 16 {
                static FIRED: AtomicBool = AtomicBool::new(false);
                if once(&FIRED) {
                    abi::log(&format!("config: loader job id {id} out of range, skipping"));
                }
                return fake_ret(0);
            }
            return 0;
        }
        0x4186f0 => {
            if abi::mem_u32(abi::cpu_esp().wrapping_add(4)) == 9 {
                let hdr = abi::mem_u32(abi::cpu_esp().wrapping_add(8));
                let snd = hdr != 0 && abi::mem_slice(hdr, 4) == b"SDBK";
                let pkg = abi::mem_u32(0x5de0bc);
                if !snd && pkg != 0 && abi::mem_u32(pkg.wrapping_add(4)) != 0 {
                    let value = abi::mem_u32(pkg.wrapping_add(4));
                    abi::mem_set_u32(pkg.wrapping_add(8), value);
                }
            }
            return 0;
        }
        0x418190 => {
            let id = abi::mem_u32(abi::cpu_esp().wrapping_add(4));
            if id == 9 { return fake_ret(0); }
            let pkg = if id < 16 { abi::mem_u32(0x5de098 + id * 4) } else { 0 };
            let beg = if pkg != 0 { abi::mem_u32(pkg.wrapping_add(4)) } else { 0 };
            let end = if pkg != 0 { abi::mem_u32(pkg.wrapping_add(8)) } else { 0 };
            let mut q = beg;
            let mut bad = false;
            while q != 0 && q.wrapping_add(4) <= end && !bad {
                let grp = abi::mem_u32(q);
                let n = if grp != 0 { abi::mem_u32(grp) } else { 0 };
                if grp == 0 || n > 4096 { bad = true; break; }
                for i in 0..n {
                    let obj = abi::mem_u32(grp.wrapping_add(4).wrapping_add(i.wrapping_mul(0x44)));
                    if obj == 0 || abi::mem_u32(obj) == 0 { bad = true; break; }
                }
                q = q.wrapping_add(4);
            }
            if bad {
                static FIRED: AtomicBool = AtomicBool::new(false);
                if once(&FIRED) {
                    abi::log(&format!("config: package {id} has a dead record, skipping the commit step"));
                }
                return fake_ret(0);
            }
            return 0;
        }
        0x4547e0 => {
            if !enabled("OTOMEDIUS_KONAMI") { return 0; }
            return fake_ret(1);
        }
        0x4050b0 => {
            for slot in [0x5e1f88u32, 0x5e1f8c] {
                let holder = abi::mem_u32(slot);
                if holder == 0 { continue; }
                let com = abi::mem_u32(holder);
                if com != 0 {
                    let vt = abi::mem_u32(com);
                    if vt == 0 {
                        static FIRED: AtomicBool = AtomicBool::new(false);
                        if once(&FIRED) {
                            abi::log(&format!("config: sound object {com:08x} has no vtable, skipping release"));
                        }
                    } else {
                        let rel = abi::mem_u32(vt.wrapping_add(8));
                        if rel != 0 { abi::call_stdcall(rel, &[com]); }
                    }
                    abi::mem_set_u32(holder, 0);
                }
                abi::cpu_set_eax(holder);
                abi::call_stdcall(0x414460, &[]);
                abi::mem_set_u32(slot, 0);
            }
            return fake_ret(0);
        }
        0x402840 => {
            static FIRED: AtomicBool = AtomicBool::new(false);
            if once(&FIRED) { abi::log("config: skipping the bookkeep save"); }
            return fake_ret(0);
        }
        0x403db0 => {
            let fmt = abi::mem_u32(abi::cpu_esp().wrapping_add(8));
            if fmt == 0x559580 || fmt == 0x5594c4 {
                static FIRED: AtomicBool = AtomicBool::new(false);
                if once(&FIRED) {
                    abi::log("config: ignoring the shader compile failure (D3DXCreateEffect is a stub)");
                }
                return fake_ret(0);
            }
            return 0;
        }
        0x41c620 => {
            // Clamp non-finite rectangle coordinates from the movie quad.
            if abi::cpu_eax() != 0 {
                let s = abi::cpu_eax().wrapping_add(0x10);
                let mut fixed = false;
                for i in 0..4 {
                    let value = f32_at(s.wrapping_add(i * 4));
                    if !value.is_finite() {
                        abi::mem_set_u32(s.wrapping_add(i * 4), 0);
                        fixed = true;
                    }
                }
                if fixed {
                    static FIRED: AtomicBool = AtomicBool::new(false);
                    if once(&FIRED) {
                        abi::log("config: movie quad had a non-finite coordinate, clamped to 0");
                    }
                }
            }
            return 0;
        }
        0x43f370 => {
            let this = abi::cpu_ecx();
            if this != 0 && abi::mem_u8(this.wrapping_add(0xa)) == 3 {
                // Skip only when the movie was disabled or the decoder never
                // produced a frame. Probing `ffmpeg -decoders` here was not
                // reliable in the Flatpak and jumped the counter before the
                // filter graph had a chance to start the decoder.
                if enabled("OTOMEDIUS_NOMOVIE") || movie::movie_failed() != 0 {
                    static FIRED: AtomicBool = AtomicBool::new(false);
                    if once(&FIRED) {
                        abi::log("movie: intro disabled or decoder produced no frames, skipping");
                    }
                    abi::mem_set_u16(this.wrapping_add(8), 0xdf1);
                    return 0;
                }
                // Measure against a fixed start: Instant::now().elapsed() would
                // always be ~0 and the movie timer would never be advanced.
                static START: OnceLock<Instant> = OnceLock::new();
                static LAST: std::sync::Mutex<(u32, u64)> = std::sync::Mutex::new((0, 0));
                let now = START.get_or_init(Instant::now).elapsed().as_millis() as u64;
                let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
                if last.0 != this {
                    // A new COpeningMan: reset the baseline instead of using a
                    // timestamp from a previous movie or the boot probe.
                    *last = (this, now);
                } else {
                    let prev = last.1;
                    if now > prev {
                        let ticks = ((now - prev) * 60 + 500) / 1000;
                        if ticks > 1 {
                            let timer = abi::mem_u16(this.wrapping_add(8)) as u64;
                            let advanced = timer + ticks.min(4) - 1;
                            abi::mem_set_u16(this.wrapping_add(8), advanced.min(0xdf1) as u16);
                        }
                    }
                    last.1 = now;
                }
            }
            return 0;
        }
        0x419e30 => {
            if !enabled("OTOMEDIUS_FORCE_JOB") { return 0; }
            let value = u32::from(abi::mem_u32(0x5bc914) != 0);
            return fake_ret(value);
        }
        0x414920 => {
            let pkg = abi::mem_u32(0x5de098);
            let beg = if pkg != 0 { abi::mem_u32(pkg.wrapping_add(0x24)) } else { 0 };
            let end = if pkg != 0 { abi::mem_u32(pkg.wrapping_add(0x28)) } else { 0 };
            let obj = if pkg != 0 && beg != 0 && end >= beg.wrapping_add(0x38) {
                abi::mem_u32(beg.wrapping_add(0x20))
            } else { 0 };
            if obj == 0 || abi::mem_u32(obj) == 0 {
                static FIRED: AtomicBool = AtomicBool::new(false);
                if once(&FIRED) {
                    abi::log(&format!(
                        "config: package registry {}, skipping the finalise step",
                        if pkg != 0 { "has no live record" } else { "empty" }
                    ));
                }
                return fake_ret(1);
            }
            return 0;
        }
        0x419530 => {
            if enabled("OTOMEDIUS_LOADER_GUARD")
                && abi::mem_u32(0x5dcf90) == abi::mem_u32(0x5dcf94)
            {
                static FIRED: AtomicBool = AtomicBool::new(false);
                if once(&FIRED) { abi::log("config: loader queue empty, load complete"); }
                return fake_ret(1);
            }
            static STALLED: AtomicU32 = AtomicU32::new(0);
            static CALLS: AtomicU32 = AtomicU32::new(0);
            static LAST: AtomicU32 = AtomicU32::new(0);
            let state = abi::mem_u32(0x5bc91c);
            let calls = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
            let stalled = if state == LAST.load(Ordering::Relaxed) {
                STALLED.fetch_add(1, Ordering::Relaxed) + 1
            } else {
                STALLED.store(0, Ordering::Relaxed);
                LAST.store(state, Ordering::Relaxed);
                0
            };
            if calls <= 3 || calls % 500 == 0 {
                abi::log(&format!("config: loader poll #{calls} state={state} stalled={stalled}"));
            }
            if enabled("OTOMEDIUS_LOADER_GUARD")
                && (calls > 70 || (stalled > 50 && state != 0 && state != 2))
            {
                static FIRED: AtomicBool = AtomicBool::new(false);
                if once(&FIRED) {
                    abi::log(&format!("config: loader stalled in state {state} after {calls} polls, forcing completion"));
                }
                return fake_ret(1);
            }
            return 0;
        }
        _ => 0,
    }
}

pub(crate) fn model_stub() {}
