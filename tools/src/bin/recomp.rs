//! Otomedius static recompiler driver.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use sha2::{Digest, Sha256};

use otomedius_tools::pe::PE;
use otomedius_tools::rust_emit;
use otomedius_tools::x86_ir::Func;
use otomedius_tools::xdis::Program;

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn main() -> ExitCode {
    let mut exe: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut chunk: usize = 120;
    let mut expect_sha256: Option<String> = None;
    let mut extra_seeds: Vec<String> = Vec::new();
    let mut seeds_file = PathBuf::from("tools/seeds.txt");

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--exe" => exe = Some(PathBuf::from(args.next().expect("--exe requires path"))),
            "--out" => out_dir = Some(PathBuf::from(args.next().expect("--out requires path"))),
            "--chunk" => chunk = args.next().expect("--chunk requires number").parse().unwrap(),
            "--expect-sha256" => expect_sha256 = Some(args.next().expect("--expect-sha256 requires hex")),
            "--seed" => extra_seeds.push(args.next().expect("--seed requires hex")),
            "--seeds-file" => seeds_file = PathBuf::from(args.next().expect("--seeds-file requires path")),
            "--lang" => {
                let _ = args.next();
            }
            "-h" | "--help" => {
                println!("Usage: recomp --exe PATH --out DIR [--chunk N] [--expect-sha256 HEX] [--seed HEX] [--seeds-file PATH]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    let (Some(exe), Some(out_dir)) = (exe, out_dir) else {
        eprintln!("error: --exe and --out are required");
        return ExitCode::from(2);
    };

    let t0 = Instant::now();
    let raw = match fs::read(&exe) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error reading {}: {e}", exe.display());
            return ExitCode::from(1);
        }
    };
    let sha = sha256_hex(&raw);
    if let Some(ref exp) = expect_sha256 {
        if sha != exp.to_ascii_lowercase() {
            eprintln!("error: {} has sha256 {sha}, expected {exp}", exe.display());
            return ExitCode::from(1);
        }
    }

    let image = match PE::from_bytes(raw) {
        Ok(pe) => pe,
        Err(e) => {
            eprintln!("error parsing PE {}: {e}", exe.display());
            return ExitCode::from(1);
        }
    };
    println!(
        "[recomp] {}: {} bytes, entry {:08x}, sha256 {}",
        exe.file_name().unwrap_or_default().to_string_lossy(),
        image.data.len(),
        image.image_base + image.entry,
        &sha[..16]
    );

    if let Ok(text) = fs::read_to_string(&seeds_file) {
        for line in text.lines() {
            let clean = line.split('#').next().unwrap_or("").trim();
            if !clean.is_empty() {
                extra_seeds.push(clean.to_string());
            }
        }
    }

    let t_disc = Instant::now();
    let manual: HashSet<u32> = extra_seeds
        .iter()
        .filter_map(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .collect();
    let mut excluded = HashSet::new();
    let mut prog = Program::new(image.clone(), excluded.clone());
    for _ in 0..6 {
        prog = Program::new(image.clone(), excluded.clone());
        prog.seed_all();
        for &s in &manual {
            prog.seeds.insert(s, "manual seed".into());
        }
        prog.discover();
        let bad: HashSet<u32> = prog
            .overlapping_weak()
            .difference(&manual)
            .copied()
            .collect();
        if bad.is_empty() {
            break;
        }
        excluded.extend(bad);
    }

    println!(
        "[recomp] discovery: {} functions, {} instructions, {:.1}s",
        prog.funcs.len(),
        prog.insns.len(),
        t_disc.elapsed().as_secs_f64()
    );

    let mut entries: Vec<u32> = prog.funcs.keys().copied().collect();
    entries.sort_unstable();
    let mut funcs: Vec<Func> = entries
        .into_iter()
        .map(|e| Func::new(e, &prog))
        .filter(|f| !f.addrs.is_empty())
        .collect();

    let (nfiles, ntable) = rust_emit::write_all(&prog, &mut funcs, Path::new(&out_dir), chunk)
        .expect("write_all failed");
    let (covered, total) = prog.coverage();
    println!(
        "[recomp] {} functions, {nfiles} Rust files, {ntable} table entries, covered {:.1}%",
        funcs.len(),
        100.0 * covered as f64 / total.max(1) as f64
    );
    println!("[recomp] done in {:.1}s", t0.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}
