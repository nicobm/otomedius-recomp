//! Headless, silent end-to-end verification test of the recompiled game.

use std::env;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tools crate must live under repo root")
        .to_path_buf()
}

fn fail(msg: &str) -> ! {
    eprintln!("verify-binary: FAIL: {msg}");
    std::process::exit(1);
}

fn is_executable(p: &Path) -> bool {
    fs::metadata(p)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

fn main() -> ExitCode {
    let root = repo_root();
    let app = env::var("OTOMEDIUS_FLATPAK_APP")
        .unwrap_or_else(|_| "io.github.nicobm.OtomediusRecomp".into());
    let target = env::var("OTOMEDIUS_VERIFY_TARGET")
        .unwrap_or_else(|_| "local".into())
        .trim()
        .to_ascii_lowercase();
    let tmp = PathBuf::from(env::var("OTOMEDIUS_VERIFY_TMP").unwrap_or_else(|_| "/tmp/opencode".into()));
    let log_path = env::var("OTOMEDIUS_VERIFY_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| tmp.join("otomedius-verify.log"));
    let frames = env::var("OTOMEDIUS_VERIFY_FRAMES").unwrap_or_else(|_| "4700".into());
    let limit: u64 = env::var("OTOMEDIUS_VERIFY_TIMEOUT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(900);
    let state_stop = env::var("OTOMEDIUS_QUIT_STATE").is_ok_and(|v| !v.is_empty());

    let mut cmd: Command;
    let label: String;

    if target == "local" {
        let binary = env::var("OTOMEDIUS_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|_| root.join("out/dev/otomedius-recomp"));
        let directory = env::var("OTOMEDIUS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| root.join("out/game"));
        if !is_executable(&binary) {
            fail(&format!(
                "no executable at {} (run: cargo run -p otomedius-tools --bin test-build)",
                binary.display()
            ));
        }
        if !directory.join("otomedius.exe").is_file() {
            fail(&format!(
                "no otomedius.exe in {} (set OTOMEDIUS_DIR or pass a dump to test-build)",
                directory.display()
            ));
        }
        label = binary.display().to_string();
        cmd = Command::new(&binary);
        cmd.arg(".")
            .current_dir(&directory)
            .env("SDL_VIDEODRIVER", "offscreen")
            .env("SDL_AUDIODRIVER", "dummy")
            .env("OTOMEDIUS_BOOTDBG", "1");
        if !state_stop {
            cmd.env("OTOMEDIUS_QUIT_AT", &frames);
        }
    } else if target == "flatpak" {
        let installed = Command::new("flatpak")
            .args(["info", &app])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !installed {
            fail(&format!("no installed Flatpak {app}"));
        }
        label = format!("flatpak run {app}");
        cmd = Command::new("flatpak");
        cmd.arg("run").arg("--die-with-parent");
        for (k, v) in env::vars() {
            if k.starts_with("OTOMEDIUS_")
                && !matches!(
                    k.as_str(),
                    "OTOMEDIUS_BIN"
                        | "OTOMEDIUS_DIR"
                        | "OTOMEDIUS_FLATPAK_APP"
                        | "OTOMEDIUS_VERIFY_FRAMES"
                        | "OTOMEDIUS_VERIFY_LOG"
                        | "OTOMEDIUS_VERIFY_TARGET"
                        | "OTOMEDIUS_VERIFY_TMP"
                        | "OTOMEDIUS_VERIFY_TIMEOUT"
                )
            {
                cmd.arg(format!("--env={k}={v}"));
            }
        }
        cmd.arg("--env=SDL_VIDEODRIVER=offscreen")
            .arg("--env=SDL_AUDIODRIVER=dummy")
            .arg("--env=OTOMEDIUS_BOOTDBG=1");
        if !state_stop {
            cmd.arg(format!("--env=OTOMEDIUS_QUIT_AT={frames}"));
        }
        cmd.arg(&app);
    } else {
        fail(&format!(
            "OTOMEDIUS_VERIFY_TARGET must be 'local' or 'flatpak', not {target:?}"
        ));
    }

    let _ = fs::create_dir_all(&tmp);
    let mode_msg = if state_stop {
        format!(
            "until game state {}",
            env::var("OTOMEDIUS_QUIT_STATE").unwrap_or_default()
        )
    } else {
        format!("for {frames} presents")
    };
    println!(
        "verify-binary: running {label} {mode_msg} (log: {})",
        log_path.display()
    );

    let log_file = File::create(&log_path)
        .unwrap_or_else(|e| fail(&format!("cannot write log {}: {e}", log_path.display())));
    let log_err = log_file.try_clone().unwrap();
    let mut child = cmd
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err))
        .spawn()
        .unwrap_or_else(|e| fail(&format!("could not start {label}: {e}")));

    let deadline = Instant::now() + Duration::from_secs(limit);
    let rc = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status.code().unwrap_or(1);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break 124;
        }
        thread::sleep(Duration::from_millis(250));
    };

    if rc != 0 {
        fail(&format!(
            "process exited with {rc} (124 = timed out); see {}",
            log_path.display()
        ));
    }

    let text = fs::read_to_string(&log_path).unwrap_or_default();
    if text.contains("no recompiled code") {
        for line in text.lines().filter(|l| l.contains("no recompiled code")).take(3) {
            eprintln!("{line}");
        }
        fail(&format!(
            "a call left the recompiled code; see {}",
            log_path.display()
        ));
    }
    if !text.contains("DEMO state=5") {
        fail("CDemoPlayMan never reached state 5");
    }
    if !text
        .lines()
        .any(|l| l.contains("CGameMan ctor returned") && l.contains("mask220=00000000"))
    {
        fail("CGameMan constructor poisoned mask220");
    }
    if text.contains("imports: too many native thunks") {
        fail("native thunk table exhausted");
    }

    println!("verify-binary: PASS (state 5 reached, clean exit)");
    ExitCode::SUCCESS
}
