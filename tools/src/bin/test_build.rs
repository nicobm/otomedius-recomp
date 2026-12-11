//! Native test build of the recompiled Otomedius game (`out/dev/otomedius-recomp`).

use std::env;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use otomedius_tools::find_game::prepare_game_zip;
use otomedius_tools::memguard::Guard;
use zip::ZipArchive;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tools crate must live under repo root")
        .to_path_buf()
}

fn die(msg: &str) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1);
}

fn have(cmd: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|dir| dir.join(cmd).is_file())
    })
}

fn query(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn cargo_command() -> Option<(PathBuf, bool)> {
    if have("cargo") {
        return Some((PathBuf::from("cargo"), false));
    }
    let sdk = Path::new("/usr/lib/sdk/rust-stable/bin/cargo");
    sdk.is_file().then(|| (sdk.to_path_buf(), true))
}

fn check_toolchain() {
    let cc_ver = if have("cc") {
        query("cc", &["--version"])
            .and_then(|s| s.lines().next().map(str::to_string))
            .unwrap_or_else(|| "ok".into())
    } else {
        "MISSING".into()
    };
    let sdl_ver = if have("pkg-config") {
        query("pkg-config", &["--modversion", "sdl3"]).unwrap_or_else(|| "MISSING".into())
    } else {
        "MISSING".into()
    };
    let ft_ver = if have("pkg-config") {
        query("pkg-config", &["--modversion", "freetype2"]).unwrap_or_else(|| "MISSING".into())
    } else {
        "MISSING".into()
    };
    let cargo_ver = cargo_command()
        .and_then(|(c, _)| query(c.to_str().unwrap(), &["--version"]))
        .unwrap_or_else(|| "MISSING".into());

    println!("Host test toolchain:");
    println!("  {:<10} {cc_ver}", "linker");
    println!("  {:<10} {sdl_ver}", "SDL3");
    println!("  {:<10} {ft_ver}", "FreeType");
    println!("  {:<10} {cargo_ver}", "cargo");

    if cc_ver == "MISSING"
        || sdl_ver == "MISSING"
        || ft_ver == "MISSING"
        || cargo_ver == "MISSING"
    {
        die("missing required toolchain dependency (cc, pkg-config, sdl3, freetype2, or cargo)");
    }
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest.join(rel);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&out_path);
        } else {
            if let Some(parent) = out_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let mut out_file = File::create(&out_path).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut out_file).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn locate_game(root: &Path, input: Option<&str>, expected_sha: &str) -> PathBuf {
    if let Some(inp) = input {
        let p = Path::new(inp);
        if p.is_dir() && p.join("otomedius.exe").is_file() {
            return fs::canonicalize(p).unwrap();
        }
        if p.is_file() && p.file_name().is_some_and(|n| n == "otomedius.exe") {
            return fs::canonicalize(p.parent().unwrap()).unwrap();
        }
    }

    let out = root.join("out");
    let stage_env = env::var("OTOMEDIUS_STAGE").ok();
    let stage_root = match stage_env.as_deref() {
        Some("0") => out.clone(),
        Some(custom) => PathBuf::from(custom),
        None => {
            let shm = PathBuf::from("/dev/shm/otomedius-recomp");
            let _ = fs::create_dir_all(&shm);
            if shm.is_dir() { shm } else { out.clone() }
        }
    };
    let _ = fs::create_dir_all(&stage_root);

    let game_dir = stage_root.join("game");
    let game_zip = stage_root.join("game.zip");
    if input.is_none()
        && !game_dir.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())
        && game_dir.join("otomedius.exe").is_file()
        && game_dir.join("Data").is_dir()
    {
        return game_dir;
    }

    prepare_game_zip(input.map(Path::new), expected_sha, &game_zip)
        .unwrap_or_else(|e| die(&e));

    if game_dir.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(&game_dir);
    } else {
        let _ = fs::remove_dir_all(&game_dir);
    }
    fs::create_dir_all(&game_dir).unwrap();
    println!("Extracting {} -> {} ...", game_zip.display(), game_dir.display());
    extract_zip(&game_zip, &game_dir).unwrap_or_else(|e| die(&e));
    game_dir
}

fn link_game_dir(root: &Path, target: &Path) {
    let out = root.join("out");
    let _ = fs::create_dir_all(&out);
    let link = out.join("game");
    let target = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    if fs::canonicalize(&link).ok().as_ref() == Some(&target) {
        return;
    }
    if link.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink() || m.is_file()) {
        let _ = fs::remove_file(&link);
    } else if link.is_dir() {
        let _ = fs::remove_dir_all(&link);
    }
    symlink(&target, &link).unwrap_or_else(|e| die(&format!("symlink: {e}")));
}

fn run_ok(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| die(&format!("failed to run command: {e}")));
    if !status.success() {
        die(&format!("command exited with {}", status.code().unwrap_or(1)));
    }
}

fn main() -> ExitCode {
    let root = repo_root();
    let mut dump_parts: Vec<String> = Vec::new();
    let mut gen_arg: Option<PathBuf> = None;
    let mut obj_arg: Option<PathBuf> = None;
    let mut bin_arg: Option<PathBuf> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--gen" => gen_arg = Some(PathBuf::from(args.next().expect("--gen requires path"))),
            "--obj" => obj_arg = Some(PathBuf::from(args.next().expect("--obj requires path"))),
            "--bin" => bin_arg = Some(PathBuf::from(args.next().expect("--bin requires path"))),
            "-h" | "--help" => {
                println!("Usage: test-build [DUMP_PATH] [--gen DIR] [--obj DIR] [--bin PATH]");
                return ExitCode::SUCCESS;
            }
            other => dump_parts.push(other.to_string()),
        }
    }

    let agent_build = env::var("OTOMEDIUS_AGENT_BUILD")
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false);
    let _guard = if agent_build {
        Guard::start("test_build")
    } else {
        None
    };

    check_toolchain();

    let sha_file = root.join("tools/exe.sha256");
    let expected_sha = fs::read_to_string(&sha_file)
        .unwrap_or_else(|e| die(&format!("{}: {e}", sha_file.display())))
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();

    let input_str = if !dump_parts.is_empty() {
        Some(dump_parts.join(" "))
    } else {
        env::var("OTOMEDIUS_DIR").ok().filter(|s| !s.is_empty())
    };
    let game = locate_game(&root, input_str.as_deref(), &expected_sha);
    if !game.join("otomedius.exe").is_file() || !game.join("Data").is_dir() {
        die(&format!("no otomedius.exe + Data/ in {}", game.display()));
    }
    link_game_dir(&root, &game);

    let dev = root.join("out/dev");
    let gen = gen_arg.unwrap_or_else(|| dev.join("gen"));
    let obj = obj_arg.unwrap_or_else(|| dev.join("obj"));
    let binary = bin_arg.unwrap_or_else(|| dev.join("otomedius-recomp"));

    let _ = fs::remove_dir_all(&obj);
    fs::create_dir_all(&obj).unwrap();
    let _ = fs::remove_dir_all(&gen);
    fs::create_dir_all(&gen).unwrap();

    let (cargo, _) = cargo_command().unwrap_or_else(|| die("cargo not found"));
    let recomp_bin = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("recomp")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| root.join("target/debug/recomp"));

    if !recomp_bin.is_file() {
        run_ok(
            Command::new(&cargo)
                .args(["build", "-p", "otomedius-tools", "--bin", "recomp"])
                .current_dir(&root),
        );
    }

    println!("Generating Rust game code -> {} ...", gen.display());
    run_ok(
        Command::new(&recomp_bin)
            .current_dir(&root)
            .arg("--exe")
            .arg(game.join("otomedius.exe"))
            .arg("--out")
            .arg(&gen)
            .arg("--expect-sha256")
            .arg(&expected_sha),
    );

    let gen_target = obj.join("rust-gen-target");
    run_ok(
        Command::new(&cargo)
            .args(["build", "--release", "--manifest-path"])
            .arg(gen.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", &gen_target)
            .env("CARGO_BUILD_JOBS", "1")
            .current_dir(&root),
    );
    let gen_lib = gen_target.join("release/libotomedius_gen.a");

    let rust_target = obj.join("rust-target");
    println!("Building Rust runtime (Cargo.toml) ...");
    run_ok(
        Command::new(&cargo)
            .args(["build", "--release", "-p", "otomedius-rust"])
            .env("CARGO_TARGET_DIR", &rust_target)
            .current_dir(&root),
    );
    let rust_lib = rust_target.join("release/libotomedius_rust.a");

    let libs_raw = query("pkg-config", &["--libs", "sdl3", "freetype2"])
        .unwrap_or_else(|| die("pkg-config --libs sdl3 freetype2 failed"));
    let libs: Vec<&str> = libs_raw.split_whitespace().collect();

    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    println!("Linking {} ...", binary.display());
    let mut link_cmd = Command::new("cc");
    link_cmd
        .args(["-O2", "-o"])
        .arg(&binary)
        .arg("-Wl,--start-group")
        .arg(&gen_lib)
        .arg(&rust_lib)
        .arg("-Wl,--end-group")
        .args(["-lm", "-lpthread", "-ldl"])
        .args(&libs);
    run_ok(&mut link_cmd);

    println!("\nRun it directly:");
    println!("  \"{}\" \"{}\"", binary.display(), game.display());
    println!("Verify it:");
    println!(
        "  OTOMEDIUS_BIN=\"{}\" OTOMEDIUS_DIR=\"{}\" cargo run -p otomedius-tools --bin verify-binary",
        binary.display(),
        game.display()
    );
    ExitCode::SUCCESS
}
