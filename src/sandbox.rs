//! Flatpak sandbox data setup, moved out of the launcher into the game binary.
//!
//! The app data shipped in /app is read-only, so the first run copies it to the
//! writable per-app directory, fixes the dump's ini-name mismatch and adds the
//! bezel from later dumps.  No Python launcher is involved.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

const APP_ID: &str = "io.github.nicobm.OtomediusRecomp";
const GAME_SRC: &str = "/app/share/otomedius";
const GAME_SRC_ALT: &str = "/app/share/otomedius-recomp/game";

fn writable_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(home).join("otomedius"));
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".var")
            .join("app")
            .join(APP_ID)
            .join("data")
            .join("otomedius"),
    )
}

fn copy_file(src: &std::path::Path, dst: &std::path::Path) {
    if src.is_file() && !dst.is_file() {
        let _ = std::fs::copy(src, dst);
    }
}

/// Prepare the writable game directory and return its path, or None when not
/// running inside the packaged Flatpak.
pub(crate) fn prepared_dir() -> Option<PathBuf> {
    let source = if std::path::Path::new(GAME_SRC).is_dir() {
        std::path::Path::new(GAME_SRC)
    } else if std::path::Path::new(GAME_SRC_ALT).is_dir() {
        std::path::Path::new(GAME_SRC_ALT)
    } else {
        return None;
    };
    let target = writable_dir()?;
    if !target.is_dir() {
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let status = Command::new("cp").arg("-a").arg(source).arg(&target).status();
        if !status.map(|s| s.success()).unwrap_or(false) {
            return None;
        }
    }
    // The dump ships `otomedius.ini`; the game opens `oto.ini`.
    copy_file(&target.join("otomedius.ini"), &target.join("oto.ini"));
    // Older installs already have the data dir: add the bezel if present.
    copy_file(&source.join("bezel.png"), &target.join("bezel.png"));
    Some(target)
}
