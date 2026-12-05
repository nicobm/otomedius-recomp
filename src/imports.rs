//! PE import binding and native thunks: Rust translation of
//! the original `imports` module.
//!
//! The thunk table is fixed-size and lives behind a mutex because the audio
//! and loader threads dispatch through it while other threads register COM
//! methods.  All raw CPU access goes through `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

const THUNK_BASE: u32 = 0x7f00_0000;
const THUNK_STEP: u32 = 16;
const MAX_NTHUNKS: usize = 0x10000;

struct NThunk {
    func: Option<unsafe extern "C" fn()>,
    nargs: i32,
    name: CString,
}

fn thunks() -> &'static Mutex<Vec<NThunk>> {
    static T: OnceLock<Mutex<Vec<NThunk>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Vec::with_capacity(1024)))
}

pub(crate) fn native_register(func: Option<unsafe extern "C" fn()>, nargs: i32, name: &str) -> u32 {
    let mut table = thunks().lock().unwrap_or_else(|e| e.into_inner());
    if table.len() >= MAX_NTHUNKS {
        abi::log("imports: too many native thunks");
        return 0;
    }
    let index = table.len() as u32;
    table.push(NThunk {
        func,
        nargs,
        name: CString::new(name).unwrap_or_default(),
    });
    THUNK_BASE + index * THUNK_STEP
}

pub(crate) fn is_native_thunk(addr: u32) -> i32 {
    let count = thunks().lock().unwrap_or_else(|e| e.into_inner()).len() as u32;
    i32::from(addr >= THUNK_BASE && addr < THUNK_BASE.wrapping_add(count * THUNK_STEP))
}

fn call_index(index: usize) {
    let (func, nargs, name) = {
        let table = thunks().lock().unwrap_or_else(|e| e.into_inner());
        let Some(thunk) = table.get(index) else {
            abi::bad_target(THUNK_BASE + index as u32 * THUNK_STEP);
            return;
        };
        (thunk.func, thunk.nargs, thunk.name.clone())
    };
    abi::note_import(&name);
    abi::call_thunk(func);
    abi::clear_import();
    abi::cpu_set_esp(abi::cpu_esp().wrapping_add(4u32.wrapping_mul(nargs as u32).wrapping_add(4)));
}

pub(crate) fn native_entry(thunk: u32) -> u32 {
    let index = ((thunk.wrapping_sub(THUNK_BASE)) / THUNK_STEP) as usize;
    let ret = abi::mem_u32(abi::cpu_esp());
    let name = thunks()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(index)
        .map(|t| t.name.clone())
        .unwrap_or_default();
    if name.to_bytes().is_empty() {
        if let Some(method) = abi::com_method_name(thunk) {
            abi::log(&format!("  call {method:<32}"));
        }
    }
    abi::log(&format!(
        "call {:<40} esp={:08x} ret={:08x} (via dispatcher)",
        name.to_str().unwrap_or(""),
        abi::cpu_esp(),
        ret
    ));
    call_index(index);
    ret
}

pub(crate) fn native_tail(slot: u32) {
    let target = abi::mem_u32(slot);
    if is_native_thunk(target) != 0 {
        let index = ((target.wrapping_sub(THUNK_BASE)) / THUNK_STEP) as usize;
        let ret = abi::mem_u32(abi::cpu_esp());
        call_index(index);
        if ret == 0 {
            abi::log("x86: import tail returned to 0");
            abi::trace_dump();
        }
        abi::cpu_set_eip(ret);
        return;
    }
    if target == 0 {
        abi::log("x86: import tail slot holds 0");
        abi::trace_dump();
    }
    abi::cpu_set_eip(target);
}

pub(crate) fn native_invoke(thunk: u32) {
    let index = ((thunk.wrapping_sub(THUNK_BASE)) / THUNK_STEP) as usize;
    call_index(index);
}

pub(crate) fn native_call(slot: u32) {
    let target = abi::mem_u32(slot);
    if is_native_thunk(target) != 0 {
        let index = ((target.wrapping_sub(THUNK_BASE)) / THUNK_STEP) as usize;
        call_index(index);
        return;
    }
    abi::dispatch(target);
    abi::run_cpu();
    abi::cpu_set_esp(abi::cpu_esp().wrapping_add(4));
}

pub(crate) fn win_last_error() -> u32 {
    abi::mem_u32(abi::cpu_teb().wrapping_add(0x34))
}

pub(crate) fn win_set_last_error(err: u32) {
    abi::mem_set_u32(abi::cpu_teb().wrapping_add(0x34), err);
}

pub(crate) fn missing_import() {
    // Called through a registered thunk when a DLL/function is not implemented.
    // An unresolved import must fail like a Win32 call that could not find the
    // procedure: return 0 and set ERROR_PROC_NOT_FOUND, not whatever EAX the
    // caller happened to have.
    abi::ret32(0);
    win_set_last_error(127);
}

pub(crate) fn bind_imports(base: u32) -> i32 {
    let lfanew = abi::mem_u32(base.wrapping_add(0x3c));
    let opt = base.wrapping_add(lfanew).wrapping_add(24);
    let import_rva = abi::mem_u32(opt.wrapping_add(96 + 8));
    if import_rva == 0 {
        return 0;
    }
    let mut desc = base.wrapping_add(import_rva);
    let mut bound = 0u32;
    let mut missing = 0u32;
    loop {
        let ilt = abi::mem_u32(desc);
        let name_rva = abi::mem_u32(desc.wrapping_add(12));
        let iat = abi::mem_u32(desc.wrapping_add(16));
        if ilt == 0 && name_rva == 0 && iat == 0 {
            break;
        }
        desc = desc.wrapping_add(20);
        let dll = abi::guest_cstr(base.wrapping_add(name_rva));
        let names = base.wrapping_add(if ilt != 0 { ilt } else { iat });
        let mut k = 0u32;
        loop {
            let value = abi::mem_u32(names.wrapping_add(k.wrapping_mul(4)));
            if value == 0 {
                break;
            }
            let fname = if value & 0x8000_0000 != 0 {
                format!("ordinal:{}", value & 0xffff)
            } else {
                abi::guest_cstr(base.wrapping_add(value).wrapping_add(2)).to_owned()
            };
            let found = abi::find_c_import(dll, &fname).or_else(|| {
                crate::exports::user32_imports.iter().find_map(|e| {
                    let e_dll = abi::host_cstr(e.dll);
                    let e_name = abi::host_cstr(e.name);
                    if e_dll.eq_ignore_ascii_case(dll) && e_name == fname {
                        Some(abi::FoundImport {
                            func: e.func,
                            nargs: e.nargs,
                            name: e_name,
                        })
                    } else {
                        None
                    }
                })
            });
            let (func, nargs, name) = match found {
                Some(f) => (f.func, f.nargs, f.name),
                None => {
                    missing += 1;
                    (
                        Some(crate::exports::oto_missing_import as unsafe extern "C" fn()),
                        0,
                        &*Box::leak(format!("{dll}!{fname}").into_boxed_str()),
                    )
                }
            };
            let thunk = native_register(func, nargs, name);
            abi::mem_set_u32(base.wrapping_add(iat).wrapping_add(k.wrapping_mul(4)), thunk);
            k += 1;
            bound += 1;
        }
    }
    abi::log(&format!("imports: {bound} bound, {missing} missing"));
    if missing != 0 {
        abi::log(&format!("imports: {missing} of {bound} imported functions are not implemented yet"));
    }
    0
}
