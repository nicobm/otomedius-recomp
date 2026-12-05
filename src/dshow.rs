//! Just enough DirectShow for the opening movie: Rust translation of
//! the original `dshow` module. Every interface is a real COM object with the
//! original vtable layout.

#![forbid(unsafe_code)]

use crate::abi::{self, Method};
use crate::{movie, win32_misc};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

const MAX_FILTERS: usize = 8;

static GRAPH: AtomicU32 = AtomicU32::new(0);
static CONTROL: AtomicU32 = AtomicU32::new(0);
static EVENT: AtomicU32 = AtomicU32::new(0);
static EVENTEX: AtomicU32 = AtomicU32::new(0);
static VIDEO: AtomicU32 = AtomicU32::new(0);
static AUDIO: AtomicU32 = AtomicU32::new(0);
static FILTER: AtomicU32 = AtomicU32::new(0);
static PIN: AtomicU32 = AtomicU32::new(0);
static POSITION: AtomicU32 = AtomicU32::new(0);
static SINK: AtomicU32 = AtomicU32::new(0);
static STATE: AtomicI32 = AtomicI32::new(0);
static PATHS: OnceLock<Mutex<(String, String)>> = OnceLock::new();
static FILTERS: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();
static UPLOADED: AtomicU32 = AtomicU32::new(0);

fn paths() -> &'static Mutex<(String, String)> {
    PATHS.get_or_init(|| Mutex::new((String::new(), String::new())))
}
fn filters() -> &'static Mutex<Vec<u32>> {
    FILTERS.get_or_init(|| Mutex::new(Vec::with_capacity(MAX_FILTERS)))
}

fn guid_eq(addr: u32, want: &[u8; 16]) -> bool {
    addr != 0 && abi::mem_slice(addr, 16) == want
}

const IID_IUNKNOWN: [u8; 16] = [0,0,0,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46];
const IID_IDISPATCH: [u8; 16] = [0,4,2,0,0,0,0,0,0xc0,0,0,0,0,0,0,0x46];
const IID_IGRAPH: [u8; 16] = [0xa9,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_CONTROL: [u8; 16] = [0xb1,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_EVENT: [u8; 16] = [0xb6,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_EVENTEX: [u8; 16] = [0xc0,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_VIDEO: [u8; 16] = [0xb4,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_AUDIO: [u8; 16] = [0xb3,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_BASEFILTER: [u8; 16] = [0x95,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_MEDIAFILTER: [u8; 16] = [0x99,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_PIN: [u8; 16] = [0x91,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_POSITION: [u8; 16] = [0xb2,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const IID_SINK: [u8; 16] = [0xa2,0x68,0xa8,0x56,0xd4,0x0a,0xce,0x11,0xb0,0x3a,0,0x20,0xaf,0x0b,0xa7,0x70];
const CLSID_FILTERGRAPH: [u8; 16] = [0xb3,0xeb,0x36,0xe4,0x4f,0x52,0xce,0x11,0x9f,0x53,0,0x20,0xaf,0x0b,0xa7,0x70];

fn get_or_create(slot: &AtomicU32, name: &str, methods: &[Method]) -> u32 {
    let obj = slot.load(Ordering::Relaxed);
    if obj != 0 { return obj; }
    let created = abi::com_create_named(name, methods, 8);
    slot.store(created, Ordering::Relaxed);
    created
}

pub(crate) fn graph() -> u32 { get_or_create(&GRAPH, "IGraphBuilder", &graph_vtbl()) }
pub(crate) fn control() -> u32 { get_or_create(&CONTROL, "IMediaControl", &control_vtbl()) }
pub(crate) fn event() -> u32 { get_or_create(&EVENT, "IMediaEvent", &event_vtbl()) }
pub(crate) fn eventex() -> u32 { get_or_create(&EVENTEX, "IMediaEventEx", &eventex_vtbl()) }
pub(crate) fn video() -> u32 { get_or_create(&VIDEO, "IVideoWindow", &video_vtbl()) }
pub(crate) fn audio() -> u32 { get_or_create(&AUDIO, "IBasicAudio", &audio_vtbl()) }
pub(crate) fn filter() -> u32 { get_or_create(&FILTER, "IBaseFilter", &filter_vtbl()) }
pub(crate) fn pin() -> u32 { get_or_create(&PIN, "IPin", &pin_vtbl()) }
pub(crate) fn position() -> u32 { get_or_create(&POSITION, "IMediaPosition", &position_vtbl()) }
pub(crate) fn sink() -> u32 { get_or_create(&SINK, "IMediaEventSink", &sink_vtbl()) }

fn object_for(iid: u32) -> u32 {
    if iid == 0 { return 0; }
    if guid_eq(iid, &IID_IUNKNOWN) || guid_eq(iid, &IID_IGRAPH) { return graph(); }
    if guid_eq(iid, &IID_CONTROL) || guid_eq(iid, &IID_IDISPATCH) { return control(); }
    if guid_eq(iid, &IID_EVENT) { return event(); }
    if guid_eq(iid, &IID_EVENTEX) { return eventex(); }
    if guid_eq(iid, &IID_VIDEO) { return video(); }
    if guid_eq(iid, &IID_AUDIO) { return audio(); }
    if guid_eq(iid, &IID_BASEFILTER) || guid_eq(iid, &IID_MEDIAFILTER) { return filter(); }
    if guid_eq(iid, &IID_PIN) { return pin(); }
    if guid_eq(iid, &IID_POSITION) { return position(); }
    if guid_eq(iid, &IID_SINK) { return sink(); }
    abi::log(&format!("dshow: QueryInterface for {{{:08x}-{:04x}-{:04x}}} not implemented",
                      abi::mem_u32(iid), abi::mem_u16(iid.wrapping_add(4)),
                      abi::mem_u16(iid.wrapping_add(6))));
    0
}

pub(crate) fn query_interface() {
    let iid = abi::arg32(1);
    let ppv = abi::arg32(2);
    let obj = object_for(iid);
    if ppv != 0 { abi::mem_set_u32(ppv, obj); }
    abi::ret32(if obj != 0 { 0 } else { 0x8000_4002 });
}

pub(crate) fn add_ref() { abi::ret32(2); }
pub(crate) fn release() { abi::ret32(1); }

pub(crate) fn ret_ok() { abi::ret32(0); }
pub(crate) fn ret_ok_out1() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 0); }
    abi::ret32(0);
}
pub(crate) fn ret_fail() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 0); }
    abi::ret32(0x8000_4005);
}

fn call_filters(index: u32) {
    let list = filters().lock().unwrap_or_else(|e| e.into_inner());
    for &f in list.iter() {
        if f == 0 { continue; }
        let vt = abi::mem_u32(f);
        let fn_ptr = abi::mem_u32(vt.wrapping_add(index * 4));
        if fn_ptr == 0 { continue; }
        let result = abi::call_stdcall(fn_ptr, &[f]);
        abi::log(&format!("dshow: filter {f:08x} method {index} -> {fn_ptr:08x} gives {result:08x}"));
    }
}

fn ensure_video_texture(filter: u32) {
    let video = filter.wrapping_sub(0xc);
    if abi::mem_u32(video.wrapping_add(0x160)) != 0 { return; }
    let device = abi::mem_u32(0x5e1f20);
    if device == 0 { return; }
    let fn_ptr = abi::mem_u32(abi::mem_u32(device).wrapping_add(23 * 4));
    let args = [device, 1280, 1024, 1, 0, 0x16, 0,
                video.wrapping_add(0x160), 0];
    let result = abi::call_stdcall(fn_ptr, &args);
    abi::log(&format!("dshow: CreateTexture({fn_ptr:08x}) -> {result:08x} texture {:08x}",
                      abi::mem_u32(video.wrapping_add(0x160))));
}

pub(crate) fn get_state() {
    let p = abi::arg32(2);
    if p != 0 { abi::mem_set_u32(p, STATE.load(Ordering::Relaxed) as u32); }
    abi::ret32(0);
}

pub(crate) fn run() {
    STATE.store(2, Ordering::Relaxed);
    {
        let list = filters().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&first) = list.first() { ensure_video_texture(first); }
    }
    let host = paths().lock().unwrap_or_else(|e| e.into_inner()).1.clone();
    if !host.is_empty() && movie::movie_active() == 0 {
        let owner = abi::mem_u32(0x5de258);
        if owner == 0 || abi::mem_u32(owner) != 0x55e904 {
            abi::log("dshow: not the movie manager, skipping the decoder");
        } else {
            let (mut mw, mut mh) = (640, 512);
            if let Some(size) = std::env::var_os("OTOMEDIUS_MOVIE_SIZE") {
                let text = size.to_string_lossy();
                let mut parts = text.split('x');
                if let (Some(w), Some(h)) = (parts.next(), parts.next()) {
                    if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) { mw = w; mh = h; }
                }
            }
            if movie::movie_open(&host, mw, mh, 30) != 0 {
                abi::log("dshow: movie decoder failed to start");
            }
        }
    }
    {
        let list = filters().lock().unwrap_or_else(|e| e.into_inner());
        for &f in list.iter() {
            if f == 0 { continue; }
            let args = [f, 0];
            let vt = abi::mem_u32(f);
            let fn_ptr = abi::mem_u32(vt.wrapping_add(8 * 4));
            abi::call_stdcall(fn_ptr, &args);
        }
    }
    call_filters(5);
    call_filters(6);
    abi::ret32(0);
}

pub(crate) fn pause() { STATE.store(1, Ordering::Relaxed); call_filters(5); abi::ret32(0); }
pub(crate) fn stop() { STATE.store(0, Ordering::Relaxed); movie::movie_close(); call_filters(4); abi::ret32(0); }

pub(crate) fn get_event_handle() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 0x5151); }
    abi::ret32(0);
}
pub(crate) fn get_event() {
    let code = abi::arg32(1);
    let p1 = abi::arg32(2);
    let p2 = abi::arg32(3);
    STATE.store(0, Ordering::Relaxed);
    if code != 0 { abi::mem_set_u32(code, 1); }
    if p1 != 0 { abi::mem_set_u32(p1, 0); }
    if p2 != 0 { abi::mem_set_u32(p2, 0); }
    abi::ret32(0);
}
pub(crate) fn wait_for_completion() {
    let p = abi::arg32(2);
    STATE.store(0, Ordering::Relaxed);
    if p != 0 { abi::mem_set_u32(p, 1); }
    abi::ret32(0);
}

fn build_video_mediatype() -> u32 {
    const MEDIATYPE_VIDEO: [u8; 16] = [0x76,0x69,0x64,0x73,0,0,0x10,0,0x80,0,0,0xaa,0,0,0x38,0x71];
    const FORMAT_VIDEOINFO: [u8; 16] = [0x80,0x9f,0x58,0x05,0x56,0xc3,0xce,0x11,0xbf,0x01,0,0xaa,0,0x55,0x59,0x5a];
    const RGB24: [u8; 16] = [0x7d,0xeb,0x36,0xe4,0x4f,0x52,0xce,0x11,0x9f,0x53,0,0x20,0xaf,0x0b,0xa7,0x70];
    let mt = abi::emu_alloc(80);
    let vih = abi::emu_alloc(128);
    abi::mem_write(mt, &MEDIATYPE_VIDEO);
    abi::mem_write(mt.wrapping_add(16), &RGB24);
    abi::mem_set_u32(mt.wrapping_add(32), 1);
    abi::mem_set_u32(mt.wrapping_add(36), 0);
    abi::mem_set_u32(mt.wrapping_add(40), 1280 * 1024 * 3);
    abi::mem_write(mt.wrapping_add(44), &FORMAT_VIDEOINFO);
    abi::mem_set_u32(mt.wrapping_add(60), 0);
    abi::mem_set_u32(mt.wrapping_add(64), 88);
    abi::mem_set_u32(mt.wrapping_add(68), vih);
    for (i, value) in [0, 0, 1280, 1024, 0, 0, 1280, 1024,
                       1280 * 1024 * 3 * 30, 0].into_iter().enumerate() {
        abi::mem_set_u32(vih.wrapping_add((i * 4) as u32), value);
    }
    abi::mem_set_f64(vih.wrapping_add(40), 333667.0);
    for (i, value) in [40, 1280, 1024].into_iter().enumerate() {
        abi::mem_set_u32(vih.wrapping_add(48 + (i * 4) as u32), value);
    }
    abi::mem_set_u16(vih.wrapping_add(60), 1);
    abi::mem_set_u16(vih.wrapping_add(62), 24);
    abi::mem_set_u32(vih.wrapping_add(64), 0);
    abi::mem_set_u32(vih.wrapping_add(68), 1280 * 1024 * 3);
    mt
}

pub(crate) fn render() {
    let src_pin = abi::arg32(1);
    let list = filters().lock().unwrap_or_else(|e| e.into_inner());
    let Some(&f) = list.first() else { abi::ret32(0x8000_4005); return; };
    let out = abi::emu_alloc(16);
    abi::mem_set_u32(out, 0);
    let args = [f, out];
    let vt = abi::mem_u32(f);
    let result = abi::call_stdcall(abi::mem_u32(vt.wrapping_add(10 * 4)), &args);
    let pins = abi::mem_u32(out);
    if (result as i32) < 0 || pins == 0 { abi::ret32(0x8000_4005); return; }
    abi::mem_set_u32(out, 0);
    let args = [pins, 1, out, 0];
    let result = abi::call_stdcall(abi::mem_u32(abi::mem_u32(pins).wrapping_add(3 * 4)), &args);
    let in_pin = abi::mem_u32(out);
    if (result as i32) < 0 || in_pin == 0 { abi::ret32(0x8000_4005); return; }
    drop(list);
    for sub in [1u32, 0] {
        let mt = build_video_mediatype();
        let args = [in_pin, src_pin, mt];
        let vt = abi::mem_u32(in_pin);
        let result = abi::call_stdcall(abi::mem_u32(vt.wrapping_add(4 * 4)), &args);
        abi::log(&format!("dshow: Render: subtype {sub} -> ReceiveConnection {result:08x}"));
        if (result as i32) >= 0 { abi::ret32(0); return; }
    }
    abi::ret32(0x8000_4005);
}

pub(crate) fn add_filter() {
    let f = abi::arg32(1);
    let name = abi::arg32(2);
    let graph = abi::arg32(0);
    let mut list = filters().lock().unwrap_or_else(|e| e.into_inner());
    if STATE.load(Ordering::Relaxed) == 0 { list.clear(); }
    if list.len() < MAX_FILTERS { list.push(f); }
    abi::log(&format!("dshow: AddFilter({f:08x})"));
    drop(list);
    let args = [f, graph, name];
    let vt = abi::mem_u32(f);
    let result = abi::call_stdcall(abi::mem_u32(vt.wrapping_add(13 * 4)), &args);
    abi::log(&format!("dshow: JoinFilterGraph -> {result:08x}"));
    abi::ret32(0);
}

pub(crate) fn add_source_filter() {
    let pp = abi::arg32(3);
    let mut paths = paths().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = std::env::var_os("OTOMEDIUS_MOVIE_FILE") {
        let text = file.to_string_lossy().into_owned();
        paths.0 = text.clone();
        paths.1 = text;
    } else {
        let src = abi::arg32(1);
        let mut chars = String::new();
        let mut i = 0u32;
        while src != 0 {
            let c = abi::mem_u16(src.wrapping_add(i * 2));
            if c == 0 { break; }
            chars.push(char::from_u32(c as u32).unwrap_or('?'));
            i += 1;
        }
        paths.0 = chars.clone();
        paths.1 = abi::win_host_path(&chars).unwrap_or_default();
    }
    abi::log(&format!("dshow: source file \"{}\" -> \"{}\"", paths.0, paths.1));
    let fail = std::env::var_os("OTOMEDIUS_NOMOVIE")
        .map(|v| !v.is_empty() && v != "0").unwrap_or(false);
    let obj = if fail { 0 } else { filter() };
    if pp != 0 { abi::mem_set_u32(pp, obj); }
    if fail {
        abi::log("dshow: AddSourceFilter -> VFW_E_NOT_FOUND (diagnostic)");
        abi::ret32(0x8004_0216);
        return;
    }
    abi::log(&format!("dshow: AddSourceFilter -> filter {obj:08x}"));
    abi::ret32(0);
}

fn pin_id_string() -> u32 {
    static ID: AtomicU32 = AtomicU32::new(0);
    let id = ID.load(Ordering::Relaxed);
    if id != 0 { return id; }
    let created = abi::emu_alloc(32);
    for (i, c) in "Output".chars().enumerate() {
        abi::mem_set_u16(created.wrapping_add((i * 2) as u32), c as u16);
    }
    abi::mem_set_u16(created.wrapping_add(12), 0);
    ID.store(created, Ordering::Relaxed);
    created
}

pub(crate) fn pin_query_id() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, pin_id_string()); }
    abi::ret32(0);
}
pub(crate) fn pin_query_direction() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 1); }
    abi::ret32(0);
}
pub(crate) fn pin_query_info() {
    let info = abi::arg32(1);
    if info != 0 {
        abi::mem_set_u32(info, filter());
        abi::mem_set_u32(info.wrapping_add(4), 1);
        abi::mem_set_u16(info.wrapping_add(8), b'O' as u16);
        abi::mem_set_u16(info.wrapping_add(10), 0);
    }
    abi::ret32(0);
}
pub(crate) fn pin_connected_to() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 0); }
    abi::ret32(1);
}
pub(crate) fn filter_find_pin() {
    let pp = abi::arg32(2);
    if pp != 0 { abi::mem_set_u32(pp, pin()); }
    abi::ret32(0);
}
pub(crate) fn filter_query_info() {
    let info = abi::arg32(1);
    if info != 0 {
        abi::mem_set_u32(info, graph());
        abi::mem_set_u16(info.wrapping_add(4), b'O' as u16);
        abi::mem_set_u16(info.wrapping_add(6), 0);
    }
    abi::ret32(0);
}
pub(crate) fn filter_enum_pins() {
    let pp = abi::arg32(1);
    if pp != 0 { abi::mem_set_u32(pp, 0); }
    abi::ret32(0x8000_4001);
}
pub(crate) fn media_duration() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_f64(p, 1.0); }
    abi::ret32(0);
}
pub(crate) fn media_position() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_f64(p, 1.0); }
    abi::ret32(0);
}
pub(crate) fn media_can_seek() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u32(p, 0); }
    abi::ret32(0);
}
pub(crate) fn sink_notify() {
    let code = abi::arg32(1);
    let p1 = abi::arg32(2);
    let p2 = abi::arg32(3);
    abi::log(&format!("dshow: filter event {code} (p1={p1:08x} p2={p2:08x})"));
    abi::ret32(0);
}

pub(crate) fn movie_tick() {
    if movie::movie_active() == 0 { return; }
    let wrap = abi::mem_u32(0x5dcf88);
    if wrap == 0 { return; }
    let f = abi::mem_u32(wrap.wrapping_add(0x10));
    if f == 0 { return; }
    let tex = abi::mem_u32(f.wrapping_add(0x160));
    if tex == 0 { return; }
    let Some((ptr, w, h)) = abi::texture_argb(tex) else { return; };
    if w == 0 || h == 0 { return; }
    let got = movie::movie_frame(ptr, w as i32, h as i32);
    if got != 0 {
        let count = UPLOADED.fetch_add(1, Ordering::Relaxed) + 1;
        if std::env::var_os("OTOMEDIUS_MOVIE_DBG").is_some() && (count == 1 || count % 120 == 0) {
            abi::log(&format!("movie: frame {count} uploaded to tex {tex:08x} ({w}x{h})"));
        }
    }
}

pub(crate) fn create_filter_graph(rclsid: u32, riid: u32, ppv: u32) -> i32 {
    if rclsid == 0 || !guid_eq(rclsid, &CLSID_FILTERGRAPH) { return 0; }
    let obj = object_for(riid);
    if ppv != 0 { abi::mem_set_u32(ppv, obj); }
    abi::log(&format!("dshow: filter graph created ({obj:08x})"));
    if obj != 0 { 1 } else { 2 }
}

use crate::dshow_wrappers as w;

fn m(f: unsafe extern "C" fn(), n: i32) -> Method { Method { func: Some(f), nargs: n } }
fn ok(n: i32) -> Method { m(w::ds_ok, n) }
fn okout(n: i32) -> Method { m(w::ds_ok_out1, n) }
fn fail(n: i32) -> Method { m(w::ds_fail, n) }

fn graph_vtbl() -> [Method; 18] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1),
     m(w::fg_add_filter,3), ok(2), fail(2), fail(3), ok(4), ok(2), ok(2), ok(1),
     ok(3), m(w::gb_render,2), ok(3), m(w::gb_add_source,4), ok(2), ok(1), ok(1)]
}
fn control_vtbl() -> [Method; 16] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1),
     ok(2), ok(4), ok(6), ok(9), m(w::mc_run,1), m(w::mc_pause,1), m(w::mc_stop,1),
     m(w::mc_get_state,3), ok(2), fail(3), fail(2), fail(2), ok(1)]
}
fn event_vtbl() -> [Method; 13] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1),
     ok(2), ok(4), ok(6), ok(9), m(w::me_get_handle,2), m(w::me_get_event,5),
     m(w::me_wait,3), ok(2), ok(2), ok(4)]
}
fn eventex_vtbl() -> [Method; 16] {
    let mut v = [ok(1); 16];
    v[..13].copy_from_slice(&event_vtbl());
    v[13] = ok(4); v[14] = ok(2); v[15] = okout(2);
    v
}
fn video_vtbl() -> [Method; 46] {
    let mut v = [ok(2); 46];
    v[0] = m(w::ds_query_interface,3); v[1] = m(w::ds_add_ref,1); v[2] = m(w::ds_release,1);
    for i in (8..46).step_by(2) { v[i] = okout(2); }
    v
}
fn audio_vtbl() -> [Method; 11] {
    let mut v = [ok(2); 11];
    v[0] = m(w::ds_query_interface,3); v[1] = m(w::ds_add_ref,1); v[2] = m(w::ds_release,1);
    for i in (8..11).step_by(2) { v[i] = okout(2); }
    v
}
fn sink_vtbl() -> [Method; 4] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1), m(w::sk_notify,4)]
}
fn position_vtbl() -> [Method; 18] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1),
     ok(2), ok(4), ok(6), ok(9), m(w::mp_duration,2), ok(2), m(w::mp_position,2),
     m(w::mp_duration,2), ok(2), m(w::mp_can_seek,2), ok(2), ok(2),
     m(w::mp_can_seek,2), m(w::mp_can_seek,2), m(w::mp_can_seek,2)]
}
fn filter_vtbl() -> [Method; 15] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1), ok(2),
     ok(1), ok(1), ok(1), m(w::mc_get_state,3), ok(2), okout(2),
     m(w::filter_enum_pins,2), m(w::filter_find_pin,3), m(w::filter_query_info,2), ok(3), ok(2)]
}
fn pin_vtbl() -> [Method; 20] {
    [m(w::ds_query_interface,3), m(w::ds_add_ref,1), m(w::ds_release,1), ok(3), ok(3),
     ok(1), m(w::pin_connected_to,2), ok(2), m(w::pin_query_info,2),
     m(w::pin_query_direction,2), m(w::pin_query_id,2), ok(2), fail(2), ok(3),
     ok(1), ok(1), ok(1), ok(5), ok(1), ok(1)]
}
