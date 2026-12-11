//! WMV3 intro movie: Rust translation of the original `movie` module.
//!
//! ffmpeg decodes the dump's WMV3 into raw BGRA frames on stdout and to 48 kHz
//! PCM on a second pipe. Reader threads fill a three-slot ring; the game copies
//! the latest frame through `movie_frame`. Missing codecs simply mean no frames.

#![forbid(unsafe_code)]

use crate::abi;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

const SLOTS: usize = 3;
const AUDIO_RATE: i32 = 48000;
const AUDIO_CHANNELS: i32 = 2;

struct State {
    w: usize,
    h: usize,
    fps: i32,
    path: PathBuf,
    slots: Vec<Vec<u8>>,
    latest: i32,
    serial: u32,
    shown: u32,
    eof: bool,
    run: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            w: 0, h: 0, fps: 30, path: PathBuf::new(),
            slots: Vec::new(), latest: -1, serial: 0, shown: 0,
            eof: false, run: false,
        }
    }
}

struct Handles {
    video: Option<(Child, JoinHandle<()>)>,
    audio: Option<(Child, JoinHandle<()>)>,
}

struct Movie {
    state: Arc<Mutex<State>>,
    handles: Mutex<Handles>,
}

static MOVIE: std::sync::OnceLock<Movie> = std::sync::OnceLock::new();

fn movie() -> &'static Movie {
    MOVIE.get_or_init(|| Movie {
        state: Arc::new(Mutex::new(State::default())),
        handles: Mutex::new(Handles { video: None, audio: None }),
    })
}

fn spawn_decoder(args: &[&str]) -> Option<(Child, std::process::ChildStdout)> {
    let mut child = Command::new("ffmpeg")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    Some((child, stdout))
}

fn video_reader(state: Arc<Mutex<State>>, mut stdout: std::process::ChildStdout) {
    let mut slot = 0usize;
    let mut got = 0usize;
    loop {
        let size = {
            let s = state.lock().unwrap_or_else(|e| e.into_inner());
            if !s.run {
                break;
            }
            s.w * s.h * 4
        };
        if size == 0 {
            break;
        }
        if got >= size {
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            s.latest = slot as i32;
            s.serial = s.serial.wrapping_add(1);
            slot = (slot + 1) % SLOTS;
            got = 0;
        }
        let mut chunk = [0u8; 65536];
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let mut off = 0usize;
                while off < n {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if !s.run {
                        return;
                    }
                    let remaining = size - got.min(size);
                    let take = (n - off).min(remaining);
                    s.slots[slot][got..got + take].copy_from_slice(&chunk[off..off + take]);
                    got += take;
                    off += take;
                    if got >= size {
                        s.latest = slot as i32;
                        s.serial = s.serial.wrapping_add(1);
                        slot = (slot + 1) % SLOTS;
                        got = 0;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    s.eof = true;
}

fn audio_reader(mut stdout: std::process::ChildStdout) {
    let mut buffer = [0u8; 8192];
    loop {
        match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => abi::audio_write(&buffer[..n]),
            Err(_) => break,
        }
    }
}

fn stop_handles(handles: &mut Handles) {
    if let Some((mut child, thread)) = handles.video.take() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = thread.join();
    }
    if let Some((mut child, thread)) = handles.audio.take() {
        let _ = child.kill();
        let _ = child.wait();
        let _ = thread.join();
    }
}

pub(crate) fn movie_open(path: &str, width: i32, height: i32, fps: i32) -> i32 {
    movie_close();
    if path.is_empty() || width <= 0 || height <= 0 {
        return -1;
    }
    let w = width as usize;
    let h = height as usize;
    let size = w * h * 4;
    let path_string = path.to_owned();
    {
        let mut s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
        s.w = w;
        s.h = h;
        s.fps = if fps > 0 { fps } else { 30 };
        s.path = PathBuf::from(&path_string);
        s.slots = vec![vec![0u8; size]; SLOTS];
        s.latest = -1;
        s.serial = 0;
        s.shown = 0;
        s.eof = false;
        s.run = true;
    }

    let video_args = [
        "-v", "error", "-nostdin", "-re", "-i", path,
        "-f", "rawvideo", "-pix_fmt", "bgra", "-",
    ];
    let Some((child, stdout)) = spawn_decoder(&video_args) else {
        movie_close();
        return -1;
    };
    let shared = movie().state.clone();
    let thread = std::thread::spawn(move || video_reader(shared, stdout));
    movie().handles.lock().unwrap_or_else(|e| e.into_inner()).video = Some((child, thread));

    if abi::audio_open(AUDIO_RATE, AUDIO_CHANNELS) == 0 {
        let audio_args = [
            "-v", "error", "-nostdin", "-i", path,
            "-vn", "-f", "s16le", "-ar", "48000", "-ac", "2", "-",
        ];
        if let Some((child, stdout)) = spawn_decoder(&audio_args) {
            let thread = std::thread::spawn(move || audio_reader(stdout));
            movie().handles.lock().unwrap_or_else(|e| e.into_inner()).audio = Some((child, thread));
        }
    }
    abi::log(&format!(
        "movie: decoding {path} ({width}x{height}, {} fps) with ffmpeg",
        movie().state.lock().unwrap_or_else(|e| e.into_inner()).fps
    ));
    0
}

pub(crate) fn movie_close() {
    {
        let mut s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
        s.run = false;
    }
    let mut handles = movie().handles.lock().unwrap_or_else(|e| e.into_inner());
    stop_handles(&mut handles);
    abi::audio_close();
    let mut s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
    s.latest = -1;
    s.eof = false;
    s.serial = 0;
    s.shown = 0;
    s.w = 0;
    s.h = 0;
    s.slots.clear();
}

pub(crate) fn movie_active() -> i32 {
    let s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
    i32::from(s.run || s.latest >= 0)
}

pub(crate) fn movie_finished() -> i32 {
    let s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
    i32::from(s.eof && s.serial == s.shown)
}

/// True when the decoder is not running or exited without delivering a frame.
/// Used to skip the intro instead of showing seconds of black when no codec is
/// available; unlike an `ffmpeg -decoders` probe this observes the real pipe.
pub(crate) fn movie_failed() -> i32 {
    let s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
    i32::from(!s.run || (s.eof && s.serial == 0))
}

pub(crate) fn movie_wmv3_available() -> i32 {
    static CACHED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    use std::sync::atomic::Ordering;
    let cached = CACHED.load(Ordering::Relaxed);
    if cached >= 0 {
        return cached;
    }
    let found = Command::new("ffmpeg")
        .arg("-hide_banner")
        .arg("-decoders")
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout).contains("wmv3")
                || String::from_utf8_lossy(&out.stderr).contains("wmv3")
        })
        .unwrap_or(false);
    let value = i32::from(found);
    CACHED.store(value, Ordering::Relaxed);
    value
}

pub(crate) fn movie_position() -> f64 {
    let s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
    if s.fps > 0 { s.shown as f64 / s.fps as f64 } else { 0.0 }
}

pub(crate) fn movie_frame(dst: u32, dst_w: i32, dst_h: i32) -> i32 {
    if dst == 0 || dst_w <= 0 || dst_h <= 0 {
        return 0;
    }
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let (source, w, h, serial) = {
        let mut s = movie().state.lock().unwrap_or_else(|e| e.into_inner());
        if s.w == 0 || s.h == 0 || s.latest < 0 || s.serial == s.shown {
            return 0;
        }
        s.shown = s.serial;
        (
            s.slots[s.latest as usize].clone(),
            s.w,
            s.h,
            s.serial,
        )
    };
    let _ = serial;
    let mut out = vec![0u32; dw * dh];
    if dw == w * 2 && dh == h * 2 {
        for y in 0..h {
            for x in 0..w {
                let pixel = u32::from_le_bytes([
                    source[(y * w + x) * 4], source[(y * w + x) * 4 + 1],
                    source[(y * w + x) * 4 + 2], source[(y * w + x) * 4 + 3],
                ]) | 0xff00_0000;
                out[(y * 2) * dw + x * 2] = pixel;
                out[(y * 2) * dw + x * 2 + 1] = pixel;
                out[(y * 2 + 1) * dw + x * 2] = pixel;
                out[(y * 2 + 1) * dw + x * 2 + 1] = pixel;
            }
        }
    } else {
        for y in 0..dh {
            let sy = y * h / dh;
            for x in 0..dw {
                let sx = x * w / dw;
                let at = (sy * w + sx) * 4;
                out[y * dw + x] = u32::from_le_bytes([
                    source[at], source[at + 1], source[at + 2], source[at + 3],
                ]) | 0xff00_0000;
            }
        }
    }
    let mut bytes = Vec::with_capacity(out.len() * 4);
    for pixel in out {
        bytes.extend_from_slice(&pixel.to_le_bytes());
    }
    abi::mem_write(dst, &bytes);
    1
}
