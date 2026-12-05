//! SDL3 window, input and presentation: Rust translation of
//! the original `platform_sdl` module.  SDL API calls live behind `crate::abi`;
//! window layout, event mapping and audio queue policy are Rust.

#![forbid(unsafe_code)]

use crate::abi::{self, OtoEvent, PadState, TouchState};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Default)]
struct Rect { x: f32, y: f32, w: f32, h: f32 }

struct State {
    ready: bool,
    win: usize,
    ren: usize,
    tex: usize,
    w: i32,
    h: i32,
    win_w: i32,
    win_h: i32,
    clear: u32,
    pad: usize,
    touch_x: f32,
    touch_y: f32,
    touch_pressed: i32,
    touch_pressure: i32,
    pen_seen: bool,
    fb_w: i32,
    fb_h: i32,
    bezel: usize,
    bezel_w: i32,
    bezel_h: i32,
    bezel_dst: Rect,
    game_dst: Rect,
    hole: Rect,
    overlay: bool,
    fullscreen: bool,
    presents: u32,
    ev_scale_x: f32,
    ev_scale_y: f32,
    audio: usize,
    audio_rate: i32,
    audio_channels: i32,
    dropped: u32,
    bezel_dump_done: bool,
    audio_dump: Option<File>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            ready: false, win: 0, ren: 0, tex: 0,
            w: 1024, h: 768, win_w: 1366, win_h: 768, clear: 0xFF00_0000,
            pad: 0, touch_x: 0.0, touch_y: 0.0, touch_pressed: 0,
            touch_pressure: 0, pen_seen: false, fb_w: 0, fb_h: 0,
            bezel: 0, bezel_w: 0, bezel_h: 0,
            bezel_dst: Rect::default(), game_dst: Rect::default(),
            hole: Rect::default(), overlay: false, fullscreen: false,
            presents: 0, ev_scale_x: 1.0, ev_scale_y: 1.0,
            audio: 0, audio_rate: 0, audio_channels: 0, dropped: 0,
            bezel_dump_done: false, audio_dump: None,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn state() -> &'static Mutex<State> { STATE.get_or_init(|| Mutex::new(State::default())) }

fn ptr(handle: usize) -> *mut std::ffi::c_void { handle as *mut std::ffi::c_void }
fn log(msg: &str) { abi::log(msg) }
fn env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

/// Switch-style variable: an explicit `0` disables it, like an unset value.
fn flag(name: &str) -> bool {
    env(name).map(|v| !v.is_empty() && v.as_str() != "0").unwrap_or(false)
}

/// Path-style variable: `0` means "do not write a dump".
fn path_env(name: &str) -> Option<String> {
    env(name).filter(|v| !v.is_empty() && v.as_str() != "0")
}

fn running_in_vm() -> bool {
    DMI_PATHS.iter().any(|path| {
        std::fs::read_to_string(path).map(|s| {
            let lower = s.to_ascii_lowercase();
            ["qemu", "kvm", "virtualbox", "vmware", "innotek", "bhyve", "xen", "parallels"]
                .iter().any(|k| lower.contains(k))
        }).unwrap_or(false)
    }) || std::fs::read_to_string("/proc/cpuinfo")
        .map(|s| s.contains("hypervisor")).unwrap_or(false)
}

const DMI_PATHS: [&str; 3] = [
    "/sys/class/dmi/id/sys_vendor",
    "/sys/class/dmi/id/product_name",
    "/sys/class/dmi/id/board_vendor",
];

fn bezel_choose() -> Option<String> {
    match env("OTOMEDIUS_BEZEL") {
        Some(value) if value == "0" || value == "off" => {
            log("platform: bezel disabled by OTOMEDIUS_BEZEL");
            None
        }
        Some(value) if !value.is_empty() => {
            if Path::new(&value).is_file() { Some(value) }
            else { log(&format!("platform: OTOMEDIUS_BEZEL={value} is not readable")); None }
        }
        _ => {
            let in_game = format!("{}/bezel.png", abi::game_dir());
            if Path::new(&in_game).is_file() { Some(in_game) }
            else if Path::new("bezel.png").is_file() { Some("bezel.png".to_owned()) }
            else { None }
        }
    }
}

/// Find the transparent screen hole in the cabinet artwork.
fn bezel_open(path: &str, surface: *mut std::ffi::c_void,
              w: i32, h: i32, pitch: i32, pixels: *const u8) -> (Rect, bool) {
    let (bytes_w, bytes_h) = ((w as usize) * 4, h.max(0) as usize);
    let stride = pitch.max(0) as usize;
    let empty = (0usize, 0usize);
    let image = if pixels.is_null() { &[][..] } else { abi::host_slice(pixels, stride * bytes_h) };
    let alpha = |x: usize, y: usize| -> u8 {
        let at = y * stride + x * 4 + 3;
        *image.get(at).unwrap_or(&0)
    };
    let cols: Vec<usize> = (0..w.max(0) as usize)
        .map(|x| (0..bytes_h).filter(|y| alpha(x, *y) == 0).count()).collect();
    let mut bx0 = 0usize;
    let mut bx1 = 0usize;
    let mut best = 0usize;
    let mut run = 0usize;
    let mut start = 0usize;
    for (x, &count) in cols.iter().enumerate() {
        if count * 64 >= bytes_h * 63 {
            if run == 0 { start = x; }
            run += 1;
            if run > best { best = run; bx0 = start; bx1 = x; }
        } else { run = 0; }
    }
    let mut hole = Rect::default();
    let mut overlay = false;
    if best > 0 {
        let span = bx1 - bx0 + 1;
        let mut y0 = 0usize;
        let mut y1 = 0usize;
        let mut rbest = 0usize;
        let mut rrun = 0usize;
        let mut rstart = 0usize;
        for y in 0..bytes_h {
            let n = (bx0..=bx1).filter(|x| alpha(*x, y) == 0).count();
            if n * 64 >= span * 63 {
                if rrun == 0 { rstart = y; }
                rrun += 1;
                if rrun > rbest { rbest = rrun; y0 = rstart; y1 = y; }
            } else { rrun = 0; }
        }
        if y1 >= y0 {
            hole = Rect {
                x: bx0 as f32, y: y0 as f32,
                w: (bx1 - bx0 + 1) as f32, h: (y1 - y0 + 1) as f32,
            };
            let center = alpha(bx0 + (hole.w as usize) / 2, y0 + (hole.h as usize) / 2);
            overlay = center < 8;
        }
    }
    if hole.w <= 0.0 || hole.h <= 0.0 {
        hole = Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
        overlay = false;
        log(&format!("platform: bezel {path} {w}x{h}: no transparent screen hole"));
    }
    log(&format!(
        "platform: bezel {path} {w}x{h} hole {},{}-{},{} ({}x{}) {}",
        hole.x as i32, hole.y as i32, (hole.x + hole.w) as i32 - 1,
        (hole.y + hole.h) as i32 - 1, hole.w as i32, hole.h as i32,
        if overlay { "overlay" } else { "underlay" }
    ));
    let _ = surface;
    let _ = bytes_w;
    let _ = empty;
    (hole, overlay)
}

fn layout(state: &mut State, win_w: i32, win_h: i32, fw: i32, fh: i32) {
    if state.bezel == 0 {
        state.bezel_dst = Rect { x: 0.0, y: 0.0, w: win_w as f32, h: win_h as f32 };
        state.game_dst = state.bezel_dst;
        return;
    }
    let scale = (win_w as f32 / state.bezel_w as f32)
        .min(win_h as f32 / state.bezel_h as f32);
    state.bezel_dst = Rect {
        x: (win_w as f32 - state.bezel_w as f32 * scale) * 0.5,
        y: (win_h as f32 - state.bezel_h as f32 * scale) * 0.5,
        w: state.bezel_w as f32 * scale,
        h: state.bezel_h as f32 * scale,
    };
    let hole = Rect {
        x: state.bezel_dst.x + state.hole.x * scale,
        y: state.bezel_dst.y + state.hole.y * scale,
        w: state.hole.w * scale,
        h: state.hole.h * scale,
    };
    if fw <= 0 || fh <= 0 { state.game_dst = hole; return; }
    let gs = (hole.w / fw as f32).min(hole.h / fh as f32);
    state.game_dst = Rect {
        x: hole.x + (hole.w - fw as f32 * gs) * 0.5,
        y: hole.y + (hole.h - fh as f32 * gs) * 0.5,
        w: fw as f32 * gs,
        h: fh as f32 * gs,
    };
}

fn touch_map(state: &State, wx: f32, wy: f32) -> (f32, f32) {
    let wx = wx * state.ev_scale_x;
    let wy = wy * state.ev_scale_y;
    let (x, y) = if state.game_dst.w > 0.0 && state.game_dst.h > 0.0 {
        ((wx - state.game_dst.x) / state.game_dst.w,
         (wy - state.game_dst.y) / state.game_dst.h)
    } else {
        (wx / state.w.max(1) as f32, wy / state.h.max(1) as f32)
    };
    (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
}

fn dump_on_exit() {
    if let Some(path) = path_env("OTOMEDIUS_DUMP_FB") {
        abi::render_dump_fb(&format!("{path}.quit"));
    }
}

fn quit_game() {
    dump_on_exit();
    // Close immediately.  Waiting for movie threads or the game message loop
    // here deadlocks: the platform lock is held while the decoder wants it.
    std::process::exit(0);
}

fn pump_events(st: &mut State) {
    while let Some(ev) = abi::poll() {
        handle_event(st, ev);
    }
}

fn bezel_dump(state: &mut State) {
    if state.bezel_dump_done { return; }
    let Some(path) = path_env("OTOMEDIUS_BEZEL_DUMP") else { return };
    if path.is_empty() { return; }
    if let Some(at) = env("OTOMEDIUS_BEZEL_DUMP_AT") {
        if state.presents < at.parse::<u32>().unwrap_or(0) { return; }
    }
    let Some((surface, w, h, pitch, pixels)) = abi::render_read(ptr(state.ren)) else {
        log("platform: bezel dump failed");
        state.bezel_dump_done = true;
        return;
    };
    let stride = pitch.max(0) as usize;
    let image = if pixels.is_null() { &[][..] }
        else { abi::host_slice(pixels, stride * h.max(0) as usize) };
    if let Ok(mut file) = File::create(&path) {
        let _ = writeln!(file, "P6\n{} {}\n255", w, h);
        for y in 0..h.max(0) as usize {
            for x in 0..w.max(0) as usize {
                let p = y * stride + x * 4;
                if p + 2 < image.len() {
                    let _ = file.write_all(&[image[p + 2], image[p + 1], image[p]]);
                }
            }
        }
        log(&format!("platform: bezel dump {}x{} -> {path}", w, h));
    }
    abi::surface_destroy(surface);
    state.bezel_dump_done = true;
}

pub(crate) fn init() -> i32 {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.ready { return 0; }
    let (mut win_w, mut win_h) = (1366, 768);
    if let Some(ws) = env("OTOMEDIUS_WINDOW_SIZE") {
        let parts: Vec<_> = ws.split('x').collect();
        if parts.len() == 2 {
            if let (Ok(w), Ok(h)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) {
                if w >= 320 && h >= 180 { win_w = w; win_h = h; }
            }
        }
    }
    st.win_w = win_w;
    st.win_h = win_h;
    if !abi::sdl_init() {
        eprintln!("platform: SDL_Init failed: {}", abi::sdl_error());
        return -1;
    }
    let bezel_path = bezel_choose();
    let mut bezel_info = bezel_path.as_deref().and_then(abi::bezel_surface);
    st.win = abi::window_create(win_w, win_h) as usize;
    if st.win == 0 {
        eprintln!("platform: SDL_CreateWindow failed: {}", abi::sdl_error());
        abi::sdl_quit();
        return -1;
    }
    let driver = env("OTOMEDIUS_RENDERER").filter(|s| !s.is_empty())
        .unwrap_or_else(|| if running_in_vm() { "opengl" } else { "vulkan" }.to_owned());
    st.ren = abi::renderer_create(ptr(st.win), &driver) as usize;
    if st.ren == 0 {
        eprintln!("platform: SDL_CreateRenderer failed: {}", abi::sdl_error());
        abi::window_destroy(ptr(st.win));
        st.win = 0;
        abi::sdl_quit();
        return -1;
    }
    if let Some((surface, w, h, pitch, pixels)) = bezel_info.take() {
        let (hole, overlay) = bezel_open(bezel_path.as_deref().unwrap_or(""), surface, w, h, pitch, pixels);
        st.hole = hole;
        st.overlay = overlay;
        st.bezel_w = w;
        st.bezel_h = h;
        st.bezel = abi::bezel_texture(ptr(st.ren), surface) as usize;
    }
    st.fullscreen = !flag("OTOMEDIUS_WINDOWED") || flag("OTOMEDIUS_FULLSCREEN");
    if st.fullscreen { abi::window_fullscreen(ptr(st.win), true); }
    let name = abi::renderer_name(ptr(st.ren));
    log(&format!("platform: {name} renderer (requested {driver}) window {win_w}x{win_h}"));
    st.ready = true;
    0
}

pub(crate) fn shutdown() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready { return; }
    shutdown_audio(&mut st);
    if st.tex != 0 { abi::texture_destroy(ptr(st.tex)); st.tex = 0; }
    if st.bezel != 0 { abi::texture_destroy(ptr(st.bezel)); st.bezel = 0; }
    if st.ren != 0 { abi::renderer_destroy(ptr(st.ren)); st.ren = 0; }
    if st.win != 0 { abi::window_destroy(ptr(st.win)); st.win = 0; }
    abi::sdl_quit();
    st.ready = false;
}

pub(crate) fn set_size(w: i32, h: i32) {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if w > 0 && h > 0 {
        st.w = w;
        st.h = h;
        if st.win != 0 && st.bezel == 0 { abi::window_set_size(ptr(st.win), w, h); }
    }
}

pub(crate) fn clear(flags: u32, color: u32) {
    if flags & 1 != 0 { state().lock().unwrap_or_else(|e| e.into_inner()).clear = 0xFF00_0000 | (color & 0x00FF_FFFF); }
}

fn handle_event(st: &mut State, ev: OtoEvent) {
    match ev.kind {
        1 | 2 => { log("platform: quit"); quit_game(); }
        3 => {
            st.fullscreen = !st.fullscreen;
            abi::window_fullscreen(ptr(st.win), st.fullscreen);
            if !st.fullscreen {
                abi::window_set_size(ptr(st.win), st.win_w, st.win_h);
                abi::window_center(ptr(st.win));
            }
            log(&format!("platform: fullscreen {}", if st.fullscreen { "on" } else { "off" }));
        }
        4 => if st.pad == 0 { st.pad = abi::gamepad_open(ev.which) as usize; },
        5 | 6 | 7 => {
            st.pen_seen = true;
            let (x, y) = touch_map(st, ev.x, ev.y);
            st.touch_x = x;
            st.touch_y = y;
            st.touch_pressed = if ev.kind == 5 { 1 } else if ev.kind == 7 { 0 } else { st.touch_pressed };
            st.touch_pressure = if ev.kind == 5 { 255 } else if ev.kind == 7 { 0 } else { st.touch_pressure };
        }
        8 => if !st.pen_seen {
            let (x, y) = touch_map(st, ev.x, ev.y);
            st.touch_x = x; st.touch_y = y;
        },
        9 => if !st.pen_seen && ev.button == 1 {
            let (x, y) = touch_map(st, ev.x, ev.y);
            st.touch_x = x; st.touch_y = y;
            st.touch_pressed = 1; st.touch_pressure = 255;
        },
        10 => if !st.pen_seen && ev.button == 1 {
            st.touch_pressed = 0; st.touch_pressure = 0;
        },
        _ => {}
    }
}

pub(crate) fn present() {
    let Some((fb, fw, fh)) = abi::framebuffer_ptr() else {
        // The C backend pumps every time, even when there is no frame yet:
        // Esc/close must work on loading screens too.
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.ready { pump_events(&mut st); }
        return;
    };
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready { return; }
    st.fb_w = fw as i32;
    st.fb_h = fh as i32;
    let (pw, ph, lw, lh) = abi::window_sizes(ptr(st.win));
    if lw > 0 && lh > 0 {
        st.ev_scale_x = pw as f32 / lw as f32;
        st.ev_scale_y = ph as f32 / lh as f32;
    }
    let (fb_w, fb_h) = (st.fb_w, st.fb_h);
    layout(&mut st, pw, ph, fb_w, fb_h);
    pump_events(&mut st);
    if fw > 0 && fh > 0 {
        if st.tex == 0 || st.fb_w != fw as i32 || st.fb_h != fh as i32 {
            if st.tex != 0 { abi::texture_destroy(ptr(st.tex)); }
            st.tex = abi::stream_texture(ptr(st.ren), fw as i32, fh as i32) as usize;
        }
        if st.tex != 0 { let slice = abi::host_slice(fb as *const u8, (fw * fh * 4) as usize);
        abi::texture_update(ptr(st.tex), slice, (fw * 4) as i32); }
    }
    // Read the composed back buffer before present_frame(), which submits
    // SDL_RenderPresent() and may discard it; the original C module did this
    // in the same order.
    bezel_dump(&mut st);
    abi::present_frame(ptr(st.ren), ptr(st.tex), ptr(st.bezel),
                       (st.game_dst.x, st.game_dst.y, st.game_dst.w, st.game_dst.h),
                       (st.bezel_dst.x, st.bezel_dst.y, st.bezel_dst.w, st.bezel_dst.h),
                       st.overlay, st.clear);
    st.presents += 1;
}

pub(crate) fn wait() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready { return; }
    // Pump here too: Esc/window close must work even on frames that do not
    // present (loading screens, stalls).
    pump_events(&mut st);
    drop(st);
    abi::wait_event(1);
}

pub(crate) fn audio_open(rate: i32, channels: i32) -> i32 {
    if rate <= 0 || channels <= 0 { return -1; }
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.audio != 0 && st.audio_rate == rate && st.audio_channels == channels { return 0; }
    shutdown_audio(&mut st);
    st.audio = abi::platform_audio_stream(rate, channels) as usize;
    if st.audio == 0 {
        log(&format!("platform: audio device failed: {}", abi::sdl_error()));
        return -1;
    }
    st.audio_rate = rate;
    st.audio_channels = channels;
    log(&format!("platform: audio {rate} Hz {channels} ch"));
    0
}

fn shutdown_audio(st: &mut State) {
    if let Some(file) = st.audio_dump.take() { drop(file); }
    if st.audio != 0 { abi::platform_audio_stream_close(ptr(st.audio)); st.audio = 0; }
    st.audio_rate = 0;
    st.audio_channels = 0;
}

pub(crate) fn audio_close() { shutdown_audio(&mut state().lock().unwrap_or_else(|e| e.into_inner())); }

pub(crate) fn audio_write(data: &[u8]) {
    if data.is_empty() { return; }
    let mut spins = 0;
    loop {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.audio == 0 { return; }
        let limit = st.audio_rate * st.audio_channels * 2 / 5;
        if abi::audio_queued(ptr(st.audio)) <= limit {
            abi::audio_put(ptr(st.audio), data);
            if let Some(path) = path_env("OTOMEDIUS_AUDIO_STREAM_DUMP") {
                if st.audio_dump.is_none() {
                    st.audio_dump = OpenOptions::new().create(true).append(true).open(&path).ok();
                }
                if let Some(file) = st.audio_dump.as_mut() { let _ = file.write_all(data); }
            }
            return;
        }
        drop(st);
        spins += 1;
        if spins > 100 {
            let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
            st.dropped += 1;
            if st.dropped == 1 || st.dropped % 50 == 0 {
                eprintln!("audio: dropped {} chunk(s), queue full", st.dropped);
            }
            return;
        }
        abi::sleep_ms(5);
    }
}

pub(crate) fn read_pad(out: &mut PadState) {
    *out = PadState::default();
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready { return; }
    let down = |names: &[&str]| names.iter().any(|n| abi::key_down(n));
    if down(&["up", "w"]) { out.up = 1; }
    if down(&["down", "s"]) { out.down = 1; }
    if down(&["left", "a"]) { out.left = 1; }
    if down(&["right", "d"]) { out.right = 1; }
    if down(&["z", "j"]) { out.b1 = 1; }
    if down(&["x", "k"]) { out.b2 = 1; }
    if down(&["c", "l"]) { out.b3 = 1; }
    if down(&["v", "i"]) { out.b4 = 1; }
    if down(&["return", "kp_enter"]) { out.start = 1; }
    if down(&["5", "6"]) { out.coin = 1; }
    if abi::key_down("f1") { out.test = 1; }
    if abi::key_down("f2") { out.service = 1; }
    if abi::key_down("f3") { out.coinmech = 1; }
    if st.pad != 0 {
        let pad = ptr(st.pad);
        if abi::gamepad_button(pad, 12) || abi::gamepad_axis(pad, 1) < -8000 { out.up = 1; }
        if abi::gamepad_button(pad, 13) || abi::gamepad_axis(pad, 1) > 8000 { out.down = 1; }
        if abi::gamepad_button(pad, 14) || abi::gamepad_axis(pad, 0) < -8000 { out.left = 1; }
        if abi::gamepad_button(pad, 15) || abi::gamepad_axis(pad, 0) > 8000 { out.right = 1; }
        if abi::gamepad_button(pad, 0) { out.b1 = 1; }
        if abi::gamepad_button(pad, 1) { out.b2 = 1; }
        if abi::gamepad_button(pad, 2) { out.b3 = 1; }
        if abi::gamepad_button(pad, 3) { out.b4 = 1; }
        if abi::gamepad_button(pad, 6) { out.start = 1; }
        if abi::gamepad_button(pad, 4) { out.coin = 1; }
    }
}

pub(crate) fn read_touch(out: &mut TouchState) {
    *out = TouchState::default();
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready { return; }
    out.x = st.touch_x.clamp(0.0, 1.0);
    out.y = st.touch_y.clamp(0.0, 1.0);
    out.pressed = st.touch_pressed;
    out.pressure = st.touch_pressure;
}
