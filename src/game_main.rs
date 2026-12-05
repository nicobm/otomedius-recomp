//! Program entry point.
//!
//! Signal handlers, the setjmp-based thread exit, TLS and tick helpers are
//! reached through `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use crate::{config, sandbox};
use std::ffi::c_char;

const RET_SENTINEL: u32 = 0xffff_fff1;

/// Program body; the exported ABI wrapper lives in `exports.rs`.
pub(crate) fn run(argc: i32, argv: *const *const c_char) -> i32 {
    // Silent by default: the game must not spend time writing to the terminal.
    // OTOMEDIUS_LOG=1..3 enables diagnostics; the verification gate sets
    // OTOMEDIUS_BOOTDBG and needs its progress lines.
    let level = match std::env::var("OTOMEDIUS_LOG") {
        Ok(value) => value.parse::<i32>().unwrap_or(1),
        Err(_) if std::env::var_os("OTOMEDIUS_BOOTDBG").is_some() => 1,
        Err(_) => 0,
    };
    abi::set_verbose(level);
    if level == 0 { abi::silence_output(); }
    let args = if argc > 0 { abi::read_c_argv(argv) } else { Vec::new() };

    let mut buffer = [0 as c_char; 4096];
    let game_dir = if args.len() > 1 {
        args[1].clone()
    } else if let Some(prepared) = sandbox::prepared_dir() {
        let text = prepared.to_string_lossy();
        abi::write_cstr(buffer.as_mut_ptr(), buffer.len(), &text);
        text.into_owned()
    } else if abi::find_game_dir(buffer.as_mut_ptr(), buffer.len()) == 0 {
        abi::read_cstr(buffer.as_ptr())
    } else {
        abi::log("otomedius-recomp: otomedius.exe not found (set OTOMEDIUS_DIR)");
        return 1;
    };

    let exe = format!("{game_dir}/otomedius.exe");
    abi::install_fault_handler();
    abi::set_game_dir(&game_dir);
    if abi::mem_init() != 0 {
        return 1;
    }
    if abi::load_image(&exe) != 0 {
        return 1;
    }
    config::game_config_load();
    config::game_state_init();
    if abi::platform_init() != 0 {
        return 1;
    }

    let stack = abi::stack_top().wrapping_sub(0x1000);
    abi::cpu_set_esp(stack);
    abi::cpu_set_ebp(stack);
    abi::guest_push(RET_SENTINEL);
    abi::log(&format!("main: entering {:08x}", abi::entry_address()));
    if std::env::var_os("OTOMEDIUS_WATCHDOG").is_some() {
        abi::start_watchdog();
    }
    abi::dispatch(abi::entry_address());
    abi::log(&format!(
        "main: after dispatch eip={:08x} esp={:08x}",
        abi::cpu_eip(), abi::cpu_esp()
    ));
    abi::run();

    let eip = abi::cpu_eip();
    if eip == 0 || eip == RET_SENTINEL {
        abi::log(&format!(
            "otomedius-recomp: the game exited {}",
            if eip == RET_SENTINEL { "(it returned from WinMain)" } else { "prematurely (stack unwound to 0)" }
        ));
        abi::trace_dump();
    } else {
        abi::log(&format!("otomedius-recomp: the game stopped at {eip:08x}"));
    }

    abi::dsound_shutdown();
    abi::platform_shutdown();
    0
}
