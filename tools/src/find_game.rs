//! Locate and validate an Otomedius game dump (.zip, .rar/.7z, or folder).

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub fn sha256_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn default_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for key in ["XDG_DOWNLOAD_DIR", "XDG_DOCUMENTS_DIR"] {
        if let Ok(v) = env::var(key) {
            if !v.is_empty() {
                dirs.push(PathBuf::from(v));
            }
        }
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for sub in ["Downloads", "Descargas", "Documents", "Documentos"] {
            let p = home.join(sub);
            if p.is_dir() && !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    dirs
}

fn find_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("otomedius.exe");
    if direct.is_file() {
        return Some(dir.to_path_buf());
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let sub = entry.path();
            if sub.is_dir() && sub.join("otomedius.exe").is_file() {
                return Some(sub);
            }
        }
    }
    None
}

fn zip_folder(src_dir: &Path, out_zip: &Path) -> Result<(), String> {
    let file = File::create(out_zip).map_err(|e| format!("{}: {e}", out_zip.display()))?;
    let mut writer = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();

    fn walk(
        base: &Path,
        cur: &Path,
        writer: &mut ZipWriter<File>,
        opts: SimpleFileOptions,
    ) -> Result<(), String> {
        for entry in fs::read_dir(cur).map_err(|e| e.to_string())?.flatten() {
            let p = entry.path();
            let rel = p.strip_prefix(base).map_err(|e| e.to_string())?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                writer
                    .add_directory(format!("{rel_str}/"), opts)
                    .map_err(|e| e.to_string())?;
                walk(base, &p, writer, opts)?;
            } else {
                writer
                    .start_file(&rel_str, opts)
                    .map_err(|e| e.to_string())?;
                let mut f = File::open(&p).map_err(|e| e.to_string())?;
                io::copy(&mut f, writer).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    walk(src_dir, src_dir, &mut writer, opts)?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(())
}

fn normalize_zip(src_zip: &Path, out_zip: &Path, expected_sha: &str) -> Result<(), String> {
    let file = File::open(src_zip).map_err(|e| format!("{}: {e}", src_zip.display()))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("{}: {e}", src_zip.display()))?;

    let mut exe_prefix: Option<String> = None;
    let mut found_exe = false;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        if name.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("otomedius.exe")) {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            let actual = sha256_bytes(&buf);
            if actual != expected_sha {
                return Err(format!(
                    "otomedius.exe in {} has sha256 {actual}, expected {expected_sha}",
                    src_zip.display()
                ));
            }
            exe_prefix = name.rsplit_once('/').map(|(p, _)| format!("{p}/"));
            found_exe = true;
            break;
        }
    }
    if !found_exe {
        return Err(format!("no otomedius.exe found in {}", src_zip.display()));
    }

    if exe_prefix.is_none() {
        fs::copy(src_zip, out_zip).map_err(|e| e.to_string())?;
        return Ok(());
    }

    let prefix = exe_prefix.unwrap();
    let out_file = File::create(out_zip).map_err(|e| e.to_string())?;
    let mut writer = ZipWriter::new(out_file);
    let opts = SimpleFileOptions::default();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        let Some(rel) = name.strip_prefix(&prefix) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        if entry.is_dir() {
            writer
                .add_directory(rel, opts)
                .map_err(|e| e.to_string())?;
        } else {
            writer.start_file(rel, opts).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut writer).map_err(|e| e.to_string())?;
        }
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn prepare_game_zip(
    input: Option<&Path>,
    expected_sha: &str,
    out_zip: &Path,
) -> Result<(), String> {
    if let Some(p) = input {
        if p.is_dir() {
            let root = find_exe_in_dir(p)
                .ok_or_else(|| format!("no otomedius.exe in {}", p.display()))?;
            let actual = sha256_file(&root.join("otomedius.exe")).map_err(|e| e.to_string())?;
            if actual != expected_sha {
                return Err(format!("otomedius.exe sha256 {actual} != {expected_sha}"));
            }
            return zip_folder(&root, out_zip);
        }
        if p.is_file() {
            let lower = p.to_string_lossy().to_ascii_lowercase();
            if lower.ends_with(".zip") {
                return normalize_zip(p, out_zip, expected_sha);
            }
            // Try bsdtar / 7z for .rar/.7z
            let tmp = out_zip.with_extension("unpack");
            let _ = fs::remove_dir_all(&tmp);
            fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
            let ok = Command::new("bsdtar")
                .args(["-xf"])
                .arg(p)
                .arg("-C")
                .arg(&tmp)
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                return Err(format!("could not extract {}", p.display()));
            }
            let root = find_exe_in_dir(&tmp)
                .ok_or_else(|| format!("no otomedius.exe in {}", p.display()))?;
            let actual = sha256_file(&root.join("otomedius.exe")).map_err(|e| e.to_string())?;
            if actual != expected_sha {
                let _ = fs::remove_dir_all(&tmp);
                return Err(format!("otomedius.exe sha256 {actual} != {expected_sha}"));
            }
            let res = zip_folder(&root, out_zip);
            let _ = fs::remove_dir_all(&tmp);
            return res;
        }
        return Err(format!("dump not found: {}", p.display()));
    }

    for dir in default_search_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            if name.contains("otomedius") && name.ends_with(".zip") && p.is_file() {
                if normalize_zip(&p, out_zip, expected_sha).is_ok() {
                    println!("found game dump: {}", p.display());
                    return Ok(());
                }
            }
        }
    }

    Err("no Otomedius dump found; pass the path to otomedius.zip or extracted folder".into())
}
