//! DirectSound 8 replacement: Rust translation of the original `dsound` module.
//!
//! COM objects and their sample buffers live in guest memory; the mixing thread
//! converts playing voices into a 48 kHz stereo S16 stream for the platform
//! audio backend. Safe Rust owns the registry and thread lifecycle.

#![forbid(unsafe_code)]

use crate::abi::{self, DsBuffer, Method};
use crate::movie;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;

const MIX_RATE: i32 = 48000;
const MIX_FRAMES: usize = 480;
const MAX_DSB: usize = 4096;

static BUFS: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();
static MIX_STOP: AtomicBool = AtomicBool::new(true);
static MIX_STARTED: AtomicBool = AtomicBool::new(false);
static MIX_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn buffers() -> &'static Mutex<Vec<u32>> {
    BUFS.get_or_init(|| Mutex::new(Vec::with_capacity(256)))
}

fn debug() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    // Same opt-in form as the other diagnostic flags: unset/empty/`0` is off.
    *ON.get_or_init(|| {
        std::env::var_os("OTOMEDIUS_DSDBG")
            .map(|v| { let s = v.to_string_lossy(); !s.is_empty() && !s.starts_with('0') })
            .unwrap_or(false)
    })
}

fn registry_add(obj: u32) {
    let mut list = buffers().lock().unwrap_or_else(|e| e.into_inner());
    if list.len() < MAX_DSB {
        list.push(obj);
    }
}

fn gain(volume: i32) -> f64 {
    if volume <= -10000 { 0.0 }
    else if volume >= 0 { 1.0 }
    else { 10f64.powf(volume as f64 / 2000.0) }
}

fn dsbuffer_create(bytes: u32) -> u32 {
    let obj = abi::com_create_named("IDirectSoundBuffer8", &buffer_methods(),
                                    std::mem::size_of::<DsBuffer>() as u32);
    let mut b = abi::dsbuffer(obj);
    b.cap = if bytes != 0 { bytes } else { 0x1000 };
    b.data = abi::emu_alloc(b.cap.wrapping_add(64));
    b.volume = 0;
    b.freq = 44100;
    b.channels = 2;
    b.rate = 44100;
    b.bits = 16;
    abi::set_dsbuffer(obj, &b);
    registry_add(obj);
    obj
}

fn dsbuffer_clone(src: u32) -> u32 {
    let obj = abi::emu_alloc(8 + std::mem::size_of::<DsBuffer>() as u32);
    let source = abi::dsbuffer(src);
    abi::mem_set_u32(obj, abi::mem_u32(src)); // shared vtable
    abi::mem_set_u32(obj.wrapping_add(4), 1);
    let mut copy = source;
    copy.refcount = 1;
    // A duplicate is a fresh, stopped voice.  Share the sample memory and
    // format with the source, but do not inherit its playback state: the C
    // version allocated a zeroed object and copied only the format fields.
    copy.playing = 0;
    copy.position = 0;
    copy.phase = 0.0;
    copy.play_flags = 0;
    abi::set_dsbuffer(obj, &copy);
    registry_add(obj);
    obj
}

fn guid_eq(addr: u32, guid: &[u8; 16]) -> bool {
    addr != 0 && abi::mem_slice(addr, 16) == guid
}

const GUID_IUNKNOWN: [u8; 16] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
];
const GUID_DSBUFFER: [u8; 16] = [
    0x85, 0xfa, 0x9a, 0x27, 0x81, 0x49, 0xce, 0x11,
    0xa5, 0x21, 0, 0x20, 0xaf, 0x0b, 0xe5, 0x60,
];
const GUID_DSBUFFER8: [u8; 16] = [
    0x49, 0xa4, 0x25, 0x68, 0x24, 0x75, 0x82, 0x4d,
    0x92, 0, 0x50, 0xdc, 0x6c, 0x4b, 0x66, 0xe7,
];

pub(crate) fn ds_query_interface() {
    let this = abi::arg32(0);
    let riid = abi::arg32(1);
    let ppv = abi::arg32(2);
    if ppv != 0 { abi::mem_set_u32(ppv, 0); }
    if guid_eq(riid, &GUID_IUNKNOWN) || guid_eq(riid, &GUID_DSBUFFER) || guid_eq(riid, &GUID_DSBUFFER8) {
        if ppv != 0 { abi::mem_set_u32(ppv, this); }
        let refs = abi::mem_u32(this.wrapping_add(4)).wrapping_add(1);
        abi::mem_set_u32(this.wrapping_add(4), refs);
        abi::ret32(0);
        return;
    }
    abi::ret32(0x8000_4002); // E_NOINTERFACE
}

pub(crate) fn add_ref() {
    let this = abi::arg32(0);
    let refs = abi::mem_u32(this.wrapping_add(4)).wrapping_add(1);
    abi::mem_set_u32(this.wrapping_add(4), refs);
    abi::ret32(refs);
}

pub(crate) fn release() { abi::ret32(1); }

pub(crate) fn create_sound_buffer() {
    let desc = abi::arg32(1);
    let ppbuf = abi::arg32(2);
    let (mut size, flags, wfx) = if desc != 0 {
        (abi::mem_u32(desc.wrapping_add(8)), abi::mem_u32(desc.wrapping_add(4)),
         abi::mem_u32(desc.wrapping_add(0x10)))
    } else { (0, 0, 0) };
    if size == 0 { size = 1 << 20; }
    let obj = dsbuffer_create(size);
    if obj != 0 && desc != 0 {
        let mut b = abi::dsbuffer(obj);
        b.is_primary = flags & 1;
        if wfx != 0 {
            b.format_tag = abi::mem_u16(wfx) as u32;
            b.channels = abi::mem_u16(wfx.wrapping_add(2)) as u32;
            b.rate = abi::mem_u32(wfx.wrapping_add(4));
            b.bits = abi::mem_u16(wfx.wrapping_add(14)) as u32;
            b.freq = b.rate;
        }
        abi::set_dsbuffer(obj, &b);
        if debug() {
            abi::log(&format!(
                "dsound: CreateSoundBuffer({size} bytes flags={flags:x} fmt={} ch={} rate={} bits={})",
                b.format_tag, b.channels, b.rate, b.bits
            ));
        }
    }
    if ppbuf != 0 { abi::mem_set_u32(ppbuf, obj); }
    abi::ret32(0);
}

pub(crate) fn duplicate_sound_buffer() {
    let src = abi::arg32(1);
    let ppbuf = abi::arg32(2);
    let obj = if src != 0 { dsbuffer_clone(src) } else { dsbuffer_create(0) };
    if ppbuf != 0 { abi::mem_set_u32(ppbuf, obj); }
    abi::ret32(0);
}

pub(crate) fn get_speaker_config() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 2); }
    abi::ret32(0);
}

pub(crate) fn verify_certification() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 1); }
    abi::ret32(0);
}

pub(crate) fn direct_sound_create8() {
    let ppds = abi::arg32(1);
    let obj = abi::com_create_named("IDirectSound8", &device_methods(), 8);
    if ppds != 0 { abi::mem_set_u32(ppds, obj); }
    abi::log(&format!("dsound: DirectSoundCreate8 -> {obj:08x}"));
    abi::ret32(0);
}

pub(crate) fn get_current_position() {
    let b = abi::dsbuffer(abi::arg32(0));
    let play = abi::arg32(1);
    let write = abi::arg32(2);
    let cap = if b.cap != 0 { b.cap } else { 1 };
    if play != 0 { abi::mem_set_u32(play, b.position % cap); }
    if write != 0 { abi::mem_set_u32(write, 0); }
    abi::ret32(0);
}

pub(crate) fn get_format() {
    let b = abi::dsbuffer(abi::arg32(0));
    let p = abi::arg32(1);
    if p != 0 {
        abi::mem_set_u16(p, b.format_tag as u16);
        abi::mem_set_u16(p.wrapping_add(2), b.channels as u16);
        abi::mem_set_u32(p.wrapping_add(4), b.rate);
        abi::mem_set_u32(p.wrapping_add(8), b.rate.wrapping_mul(b.channels).wrapping_mul(b.bits / 8));
        abi::mem_set_u16(p.wrapping_add(12), (b.channels * (b.bits / 8)) as u16);
        abi::mem_set_u16(p.wrapping_add(14), b.bits as u16);
        abi::mem_set_u16(p.wrapping_add(16), 0);
    }
    abi::ret32(0);
}

pub(crate) fn get_volume() {
    let b = abi::dsbuffer(abi::arg32(0));
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, b.volume as u32); }
    abi::ret32(0);
}

pub(crate) fn get_pan() {
    let b = abi::dsbuffer(abi::arg32(0));
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, b.pan as u32); }
    abi::ret32(0);
}

pub(crate) fn get_frequency() {
    let b = abi::dsbuffer(abi::arg32(0));
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, b.freq); }
    abi::ret32(0);
}

pub(crate) fn get_status() {
    let b = abi::dsbuffer(abi::arg32(0));
    let p = abi::arg32(1);
    if p != 0 {
        let value = u32::from(b.playing != 0)
            | if b.playing != 0 && b.play_flags & 1 != 0 { 4 } else { 0 };
        abi::mem_set_u32(p, value);
    }
    abi::ret32(0);
}

#[allow(unused_mut)]
pub(crate) fn lock() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    let mut offset = abi::arg32(1);
    let mut bytes = abi::arg32(2);
    let p1 = abi::arg32(3);
    let n1 = abi::arg32(4);
    let p2 = abi::arg32(5);
    let n2 = abi::arg32(6);
    let flags = abi::arg32(7);
    let cap = if b.cap != 0 { b.cap } else { 1 };
    if flags & 1 != 0 { offset = b.position; }
    if flags & 2 != 0 { offset = 0; bytes = cap; }
    bytes = bytes.min(cap);
    let offset = offset % cap;
    let first = if offset.wrapping_add(bytes) > cap { cap - offset } else { bytes };
    if p1 != 0 { abi::mem_set_u32(p1, b.data.wrapping_add(offset)); }
    if n1 != 0 { abi::mem_set_u32(n1, first); }
    if p2 != 0 {
        abi::mem_set_u32(p2, if first < bytes { b.data } else { 0 });
        if n2 != 0 { abi::mem_set_u32(n2, if first < bytes { bytes - first } else { 0 }); }
    } else if n2 != 0 {
        abi::mem_set_u32(n2, 0);
    }
    if debug() {
        abi::log(&format!("dsound: Lock(obj={obj:08x} off={offset} bytes={bytes} cap={} flags={flags:x})", b.cap));
    }
    abi::ret32(0);
}

pub(crate) fn play() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    b.play_flags = abi::arg32(3);
    b.playing = 1;
    abi::set_dsbuffer(obj, &b);
    mix_start();
    if debug() {
        abi::log(&format!(
            "dsound: Play(obj={obj:08x} flags={}) cap={} rate={} ch={} bits={}",
            b.play_flags, b.cap, b.freq, b.channels, b.bits
        ));
    }
    abi::ret32(0);
}

pub(crate) fn stop() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    b.playing = 0;
    b.position = 0;
    b.phase = 0.0;
    abi::set_dsbuffer(obj, &b);
    abi::ret32(0);
}

pub(crate) fn set_current_position() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    b.position = abi::arg32(1);
    b.phase = 0.0;
    if b.position > b.cap { b.position = 0; }
    abi::set_dsbuffer(obj, &b);
    abi::ret32(0);
}

pub(crate) fn set_format() {
    let obj = abi::arg32(0);
    let p = abi::arg32(1);
    if p != 0 {
        let mut b = abi::dsbuffer(obj);
        b.format_tag = abi::mem_u16(p) as u32;
        b.channels = abi::mem_u16(p.wrapping_add(2)) as u32;
        b.rate = abi::mem_u32(p.wrapping_add(4));
        b.bits = abi::mem_u16(p.wrapping_add(14)) as u32;
        b.freq = b.rate;
        abi::set_dsbuffer(obj, &b);
    }
    abi::ret32(0);
}

pub(crate) fn set_volume() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    b.volume = abi::arg32(1) as i32;
    abi::set_dsbuffer(obj, &b);
    abi::ret32(0);
}

pub(crate) fn set_pan() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    b.pan = abi::arg32(1) as i32;
    abi::set_dsbuffer(obj, &b);
    abi::ret32(0);
}

pub(crate) fn set_frequency() {
    let obj = abi::arg32(0);
    let mut b = abi::dsbuffer(obj);
    b.freq = if abi::arg32(1) != 0 { abi::arg32(1) } else { b.rate };
    abi::set_dsbuffer(obj, &b);
    abi::ret32(0);
}

fn mix_buffer(addr: u32, acc: &mut [f32], frames: usize) {
    let mut b = abi::dsbuffer(addr);
    if b.playing == 0 || b.cap == 0 || b.is_primary != 0 { return; }
    let ch = if b.channels == 0 { 2 } else { b.channels.clamp(1, 2) };
    let bits = if b.bits == 0 { 16 } else { b.bits };
    if bits != 8 && bits != 16 { return; }
    let rate = if b.freq != 0 { b.freq } else if b.rate != 0 { b.rate } else { 44100 };
    let bps = bits / 8;
    let bpf = ch * bps;
    let total = b.cap / bpf;
    if total == 0 { return; }
    let step = rate as f64 / MIX_RATE as f64;
    let mut pos = b.position as f64 / bpf as f64 + b.phase;
    let gain = gain(b.volume);
    let (mut gl, mut gr) = (gain, gain);
    if b.pan < 0 { gr *= (10000.0 + b.pan as f64) / 10000.0; }
    else if b.pan > 0 { gl *= (10000.0 - b.pan as f64) / 10000.0; }

    for frame in 0..frames {
        if pos >= total as f64 {
            if b.play_flags & 1 != 0 {
                pos -= total as f64 * (pos / total as f64).floor();
            } else {
                b.playing = 0; b.position = 0; b.phase = 0.0;
                abi::set_dsbuffer(addr, &b);
                return;
            }
        }
        let off = b.data.wrapping_add((pos as u32).wrapping_mul(bpf));
        let (left, right) = if bits == 16 {
            let s0 = (abi::mem_u8(off) as u16 | ((abi::mem_u8(off.wrapping_add(1)) as u16) << 8)) as i16;
            let l = s0 as f64 / 32768.0;
            let r = if ch == 2 {
                let s1 = (abi::mem_u8(off.wrapping_add(2)) as u16
                          | ((abi::mem_u8(off.wrapping_add(3)) as u16) << 8)) as i16;
                s1 as f64 / 32768.0
            } else { l };
            (l, r)
        } else {
            let l = (abi::mem_u8(off) as i32 - 128) as f64 / 128.0;
            let r = if ch == 2 { (abi::mem_u8(off.wrapping_add(1)) as i32 - 128) as f64 / 128.0 } else { l };
            (l, r)
        };
        acc[frame * 2] += (left * gl) as f32;
        acc[frame * 2 + 1] += (right * gr) as f32;
        pos += step;
    }
    b.position = (pos.floor() as u32).wrapping_mul(bpf);
    b.phase = pos - pos.floor();
    if b.position >= b.cap {
        if b.play_flags & 1 != 0 { b.position %= b.cap; }
        else { b.playing = 0; b.position = 0; b.phase = 0.0; }
    }
    abi::set_dsbuffer(addr, &b);
}

fn mix_block(out: &mut [i16], frames: usize) {
    let mut acc = [0f32; MIX_FRAMES * 2];
    let list = buffers().lock().unwrap_or_else(|e| e.into_inner());
    for &addr in list.iter() {
        mix_buffer(addr, &mut acc, frames);
    }
    drop(list);
    for i in 0..frames * 2 {
        let value = (acc[i] * 32767.0).clamp(-32768.0, 32767.0);
        out[i] = value as i16;
    }
}

fn mix_thread() {
    let mut have_audio = abi::audio_open(MIX_RATE, 2) == 0;
    if have_audio { abi::log(&format!("dsound: mixer -> PulseAudio {MIX_RATE} Hz stereo")); }
    else { abi::log("dsound: no audio device; mixing silently"); }
    let dump = std::env::var_os("OTOMEDIUS_AUDIO_DUMP")
        .and_then(|p| std::fs::File::create(p).ok());
    if dump.is_some() { abi::log("dsound: dumping mixed audio"); }
    let mut dump = dump;
    let mut was_movie = false;
    while !MIX_STOP.load(Ordering::Relaxed) {
        if movie::movie_active() != 0 {
            was_movie = true;
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        if was_movie {
            was_movie = false;
            if abi::audio_open(MIX_RATE, 2) == 0 {
                have_audio = true;
            }
        }
        let mut block = [0i16; MIX_FRAMES * 2];
        mix_block(&mut block, MIX_FRAMES);
        use std::io::Write;
        if let Some(file) = dump.as_mut() {
            let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
            let _ = file.write_all(&bytes);
        }
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        abi::audio_write(&bytes);
        std::thread::sleep(std::time::Duration::from_micros(
            if have_audio { 2000 } else { 10000 }
        ));
    }
}

pub(crate) fn mix_start() {
    if MIX_STARTED.swap(true, Ordering::Relaxed) { return; }
    MIX_STOP.store(false, Ordering::Relaxed);
    let handle = std::thread::spawn(mix_thread);
    if MIX_THREAD.lock().unwrap_or_else(|e| e.into_inner()).replace(handle).is_some() {
        MIX_STARTED.store(false, Ordering::Relaxed);
        MIX_STOP.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn shutdown() {
    if !MIX_STARTED.swap(false, Ordering::Relaxed) { return; }
    MIX_STOP.store(true, Ordering::Relaxed);
    if let Some(handle) = MIX_THREAD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = handle.join();
    }
}

// IDirectSound8 has 12 methods: the IDirectSound `Initialize` at index 10 and
// IDirectSound8's `VerifyCertification` at index 11.  Dropping one shifted
// VerifyCertification to 10 and left vtable slot 11 unmapped.
fn device_methods() -> [Method; 12] {
    [
        Method { func: Some(crate::dsound_wrappers::ds_query_interface), nargs: 3 },
        Method { func: Some(crate::dsound_wrappers::ds_add_ref), nargs: 1 },
        Method { func: Some(crate::dsound_wrappers::ds_release), nargs: 1 },
        Method { func: Some(crate::dsound_wrappers::ds_create_sound_buffer), nargs: 4 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 2 }, // GetCaps
        Method { func: Some(crate::dsound_wrappers::ds_duplicate), nargs: 3 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 3 }, // SetCooperativeLevel
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 1 }, // Compact(this)
        Method { func: Some(crate::dsound_wrappers::ds_get_speaker), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 2 }, // SetSpeakerConfig
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 2 }, // Initialize
        Method { func: Some(crate::dsound_wrappers::ds_verify), nargs: 2 }, // VerifyCertification
    ]
}

fn buffer_methods() -> [Method; 24] {
    [
        Method { func: Some(crate::dsound_wrappers::ds_query_interface), nargs: 3 },
        Method { func: Some(crate::dsound_wrappers::ds_add_ref), nargs: 1 },
        Method { func: Some(crate::dsound_wrappers::ds_release), nargs: 1 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_get_current_position), nargs: 3 },
        Method { func: Some(crate::dsound_wrappers::b_get_format), nargs: 4 },
        Method { func: Some(crate::dsound_wrappers::b_get_volume), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_get_pan), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_get_frequency), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_get_status), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 3 },
        Method { func: Some(crate::dsound_wrappers::b_lock), nargs: 8 },
        Method { func: Some(crate::dsound_wrappers::b_play), nargs: 4 },
        Method { func: Some(crate::dsound_wrappers::b_set_current_position), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_set_format), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_set_volume), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_set_pan), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_set_frequency), nargs: 2 },
        Method { func: Some(crate::dsound_wrappers::b_stop), nargs: 1 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 5 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 1 },
        Method { func: Some(crate::dsound_wrappers::ds_e_fail), nargs: 4 },
        Method { func: Some(crate::dsound_wrappers::ds_stub), nargs: 4 },
        Method { func: Some(crate::dsound_wrappers::ds_e_fail), nargs: 5 },
    ]
}
