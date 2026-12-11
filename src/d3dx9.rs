//! D3DX9 helpers: Rust translation of the original `d3dx9` module.
//!
//! Math helpers, DDS/TGA image information, texture creation by name, the
//! ID3DXEffect stub and the HLE `.x` hierarchy all keep the semantics (and the
//! bug fixes) of the original module.  Raw guest memory and exported ABI entry points stay in
//! `abi.rs` / `d3dx9_wrappers.rs`; this module is entirely safe Rust.

#![forbid(unsafe_code)]

use crate::abi::{self, Method};
use crate::xmodel;
use std::ffi::CString;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

const E_FAIL: u32 = 0x8000_4005;
const EFFECT_HANDLE: u32 = 0xE000_0001;
const EFF_MAX_PARAMS: usize = 24;
const EFF_NAME_MAX: usize = 48;
const TEX_NAME_MAX: usize = 64;
const TEX_NAME_SLOTS: usize = 256;
const HARVEST_MAX: usize = 128;
const HLE_MAX_CONTAINERS: usize = 512;
const HLE_MAX_FRAMES: usize = 128;

#[allow(dead_code)] // keeps the full format enum, including unused L8/A8
#[derive(Clone, Copy)]
enum Fmt {
    Argb = 0,
    Dxt1,
    Dxt3,
    Dxt5,
    L8,
    A8,
    A4r4g4b4,
    A1r5g5b5,
    R5g6b5,
    R8g8b8,
    X8r8g8b8,
    X1r5g5b5,
}

impl Fmt {
    fn as_i32(self) -> i32 { self as i32 }
}

struct Image {
    w: u32,
    h: u32,
    fmt: Fmt,
    pixels: u32,
}

fn arg(i: i32) -> u32 { abi::arg32(i) }
fn ret(v: u32) { abi::ret32(v) }
fn mf(addr: u32) -> f32 { f32::from_bits(abi::mem_u32(addr)) }
fn sf(addr: u32, value: f32) { abi::mem_set_f32(addr, value) }
fn farg(i: i32) -> f32 { mf(abi::cpu_esp() + 4 + 4 * i as u32) }
/// Switch-style variable: unset or `0` means disabled, as in the original
/// `getenv(x) && *x && *x != '0'` checks.
fn env(name: &str) -> bool {
    std::env::var_os(name)
        .map(|v| { let s = v.to_string_lossy(); !s.is_empty() && !s.starts_with('0') })
        .unwrap_or(false)
}
fn env_str(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

fn read_f32(addr: u32, n: usize) -> Vec<f32> {
    abi::mem_slice(addr, n * 4)
        .chunks_exact(4)
        .map(|c| f32::from_bits(u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
        .collect()
}

fn guest_str(addr: u32) -> String {
    if addr == 0 { String::new() } else { abi::guest_cstr(addr).to_owned() }
}

/* ------------------------------------------------------------------ matrices */

fn mat_identity(d: u32) {
    abi::mem_zero(d, 64);
    sf(d, 1.0);
    sf(d + 20, 1.0);
    sf(d + 40, 1.0);
    sf(d + 60, 1.0);
}

pub(crate) fn k_matrix_identity() {
    let d = arg(0);
    if d != 0 { mat_identity(d); }
    ret(d);
}

pub(crate) fn k_matrix_multiply() {
    let (d, a, b) = (arg(0), arg(1), arg(2));
    let ma = read_f32(a, 16);
    let mb = read_f32(b, 16);
    let mut out = [0.0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0f32;
            for k in 0..4 { s += ma[i * 4 + k] * mb[k * 4 + j]; }
            out[i * 4 + j] = s;
        }
    }
    for (i, v) in out.iter().enumerate() { sf(d + i as u32 * 4, *v); }
    ret(d);
}

pub(crate) fn k_matrix_translation() {
    let d = arg(0);
    mat_identity(d);
    sf(d + 48, farg(1));
    sf(d + 52, farg(2));
    sf(d + 56, farg(3));
    ret(d);
}

pub(crate) fn k_matrix_scaling() {
    let d = arg(0);
    mat_identity(d);
    sf(d, farg(1));
    sf(d + 20, farg(2));
    sf(d + 40, farg(3));
    ret(d);
}

fn rot_axis(d: u32, mut x: f32, mut y: f32, mut z: f32, angle: f32) {
    let c = angle.cos();
    let s = angle.sin();
    let t = 1.0 - c;
    let len = (x * x + y * y + z * z).sqrt();
    if len > 0.0 { x /= len; y /= len; z /= len; }
    let m = [
        t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.0,
        t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.0,
        t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    for (i, v) in m.iter().enumerate() { sf(d + i as u32 * 4, *v); }
}

pub(crate) fn k_matrix_rotation_x() { let d = arg(0); rot_axis(d, 1.0, 0.0, 0.0, farg(1)); ret(d); }
pub(crate) fn k_matrix_rotation_y() { let d = arg(0); rot_axis(d, 0.0, 1.0, 0.0, farg(1)); ret(d); }
pub(crate) fn k_matrix_rotation_z() { let d = arg(0); rot_axis(d, 0.0, 0.0, 1.0, farg(1)); ret(d); }

pub(crate) fn k_matrix_rotation_axis() {
    let (d, v) = (arg(0), arg(1));
    rot_axis(d, mf(v), mf(v + 4), mf(v + 8), farg(2));
    ret(d);
}

fn quat_matrix(d: u32, x: f32, y: f32, z: f32, w: f32) {
    let xx = x * x; let yy = y * y; let zz = z * z;
    let xy = x * y; let xz = x * z; let yz = y * z;
    let wx = w * x; let wy = w * y; let wz = w * z;
    let m = [
        1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0,
        2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0,
        2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    for (i, v) in m.iter().enumerate() { sf(d + i as u32 * 4, *v); }
}

pub(crate) fn k_matrix_rotation_yaw_pitch_roll() {
    let d = arg(0);
    let (yaw, pitch, roll) = (farg(1), farg(2), farg(3));
    let sy = (yaw * 0.5).sin(); let cy = (yaw * 0.5).cos();
    let sp = (pitch * 0.5).sin(); let cp = (pitch * 0.5).cos();
    let sr = (roll * 0.5).sin(); let cr = (roll * 0.5).cos();
    let qx = cy * sp * cr + sy * cp * sr;
    let qy = sy * cp * cr - cy * sp * sr;
    let qz = cy * cp * sr - sy * sp * cr;
    let qw = cy * cp * cr + sy * sp * sr;
    quat_matrix(d, qx, qy, qz, qw);
    ret(d);
}

pub(crate) fn k_matrix_rotation_quaternion() {
    let (d, q) = (arg(0), arg(1));
    let v = read_f32(q, 4);
    quat_matrix(d, v[0], v[1], v[2], v[3]);
    ret(d);
}

pub(crate) fn k_matrix_look_at_lh() {
    let (d, eye, at, up) = (arg(0), arg(1), arg(2), arg(3));
    let e = read_f32(eye, 3);
    let a = read_f32(at, 3);
    let u = read_f32(up, 3);
    let mut zx = a[0] - e[0]; let mut zy = a[1] - e[1]; let mut zz = a[2] - e[2];
    let mut l = (zx * zx + zy * zy + zz * zz).sqrt();
    if l > 0.0 { zx /= l; zy /= l; zz /= l; }
    let mut xx = u[1] * zz - u[2] * zy;
    let mut xy = u[2] * zx - u[0] * zz;
    let mut xz = u[0] * zy - u[1] * zx;
    l = (xx * xx + xy * xy + xz * xz).sqrt();
    if l > 0.0 { xx /= l; xy /= l; xz /= l; }
    let yx = zy * xz - zz * xy;
    let yy = zz * xx - zx * xz;
    let yz = zx * xy - zy * xx;
    let m = [
        xx, yx, zx, 0.0,
        xy, yy, zy, 0.0,
        xz, yz, zz, 0.0,
        -(xx * e[0] + xy * e[1] + xz * e[2]),
        -(yx * e[0] + yy * e[1] + yz * e[2]),
        -(zx * e[0] + zy * e[1] + zz * e[2]),
        1.0,
    ];
    for (i, v) in m.iter().enumerate() { sf(d + i as u32 * 4, *v); }
    ret(d);
}

pub(crate) fn k_matrix_perspective_fov_lh() {
    let d = arg(0);
    let (fovy, aspect, zn, zf) = (farg(1), farg(2), farg(3), farg(4));
    let h = 1.0 / (fovy * 0.5).tan();
    let w = h / aspect;
    if env("OTOMEDIUS_3DDBG") || env("OTOMEDIUS_VPDBG") {
        static N: AtomicU32 = AtomicU32::new(0);
        if N.fetch_add(1, Ordering::Relaxed) < 20 {
            eprintln!(concat!("d3dx9: PerspectiveFovLH dst={:08x} fovy={:.4} ",
                              "aspect={:.4} zn={:.4} zf={:.4}"), d, fovy, aspect, zn, zf);
        }
    }
    abi::mem_zero(d, 64);
    sf(d, w);
    sf(d + 20, h);
    sf(d + 40, zf / (zf - zn));
    sf(d + 44, 1.0);
    sf(d + 56, -zn * zf / (zf - zn));
    ret(d);
}

pub(crate) fn k_matrix_transpose() {
    let (d, s) = (arg(0), arg(1));
    let m = read_f32(s, 16);
    let mut out = [0.0f32; 16];
    for i in 0..4 {
        for j in 0..4 { out[i * 4 + j] = m[j * 4 + i]; }
    }
    for (i, v) in out.iter().enumerate() { sf(d + i as u32 * 4, *v); }
    ret(d);
}

pub(crate) fn k_matrix_inverse() {
    let (d, det_p, s) = (arg(0), arg(1), arg(2));
    if d == 0 || s == 0 { ret(0); return; }
    let f = read_f32(s, 16);
    let m = [f[0] as f64, f[1] as f64, f[2] as f64, f[3] as f64,
             f[4] as f64, f[5] as f64, f[6] as f64, f[7] as f64,
             f[8] as f64, f[9] as f64, f[10] as f64, f[11] as f64,
             f[12] as f64, f[13] as f64, f[14] as f64, f[15] as f64];
    let mut inv = [0.0f64; 16];
    inv[0] = m[5]*m[10]*m[15] - m[5]*m[11]*m[14] - m[9]*m[6]*m[15]
           + m[9]*m[7]*m[14] + m[13]*m[6]*m[11] - m[13]*m[7]*m[10];
    inv[4] = -m[4]*m[10]*m[15] + m[4]*m[11]*m[14] + m[8]*m[6]*m[15]
            - m[8]*m[7]*m[14] - m[12]*m[6]*m[11] + m[12]*m[7]*m[10];
    inv[8] = m[4]*m[9]*m[15] - m[4]*m[11]*m[13] - m[8]*m[5]*m[15]
           + m[8]*m[7]*m[13] + m[12]*m[5]*m[11] - m[12]*m[7]*m[9];
    inv[12] = -m[4]*m[9]*m[14] + m[4]*m[10]*m[13] + m[8]*m[5]*m[14]
             - m[8]*m[6]*m[13] - m[12]*m[5]*m[10] + m[12]*m[6]*m[9];
    inv[1] = -m[1]*m[10]*m[15] + m[1]*m[11]*m[14] + m[9]*m[2]*m[15]
            - m[9]*m[3]*m[14] - m[13]*m[2]*m[11] + m[13]*m[3]*m[10];
    inv[5] = m[0]*m[10]*m[15] - m[0]*m[11]*m[14] - m[8]*m[2]*m[15]
           + m[8]*m[3]*m[14] + m[12]*m[2]*m[11] - m[12]*m[3]*m[10];
    inv[9] = -m[0]*m[9]*m[15] + m[0]*m[11]*m[13] + m[8]*m[1]*m[15]
            - m[8]*m[3]*m[13] - m[12]*m[1]*m[11] + m[12]*m[3]*m[9];
    inv[13] = m[0]*m[9]*m[14] - m[0]*m[10]*m[13] - m[8]*m[1]*m[14]
            + m[8]*m[2]*m[13] + m[12]*m[1]*m[10] - m[12]*m[2]*m[9];
    inv[2] = m[1]*m[6]*m[15] - m[1]*m[7]*m[14] - m[5]*m[2]*m[15]
           + m[5]*m[3]*m[14] + m[13]*m[2]*m[7] - m[13]*m[3]*m[6];
    inv[6] = -m[0]*m[6]*m[15] + m[0]*m[7]*m[14] + m[4]*m[2]*m[15]
            - m[4]*m[3]*m[14] - m[12]*m[2]*m[7] + m[12]*m[3]*m[6];
    inv[10] = m[0]*m[5]*m[15] - m[0]*m[7]*m[13] - m[4]*m[1]*m[15]
            + m[4]*m[3]*m[13] + m[12]*m[1]*m[7] - m[12]*m[3]*m[5];
    inv[14] = -m[0]*m[5]*m[14] + m[0]*m[6]*m[13] + m[4]*m[1]*m[14]
             - m[4]*m[2]*m[13] - m[12]*m[1]*m[6] + m[12]*m[2]*m[5];
    inv[3] = -m[1]*m[6]*m[11] + m[1]*m[7]*m[10] + m[5]*m[2]*m[11]
            - m[5]*m[3]*m[10] - m[9]*m[2]*m[7] + m[9]*m[3]*m[6];
    inv[7] = m[0]*m[6]*m[11] - m[0]*m[7]*m[10] - m[4]*m[2]*m[11]
           + m[4]*m[3]*m[10] + m[8]*m[2]*m[7] - m[8]*m[3]*m[6];
    inv[11] = -m[0]*m[5]*m[11] + m[0]*m[7]*m[9] + m[4]*m[1]*m[11]
             - m[4]*m[3]*m[9] - m[8]*m[1]*m[7] + m[8]*m[3]*m[5];
    inv[15] = m[0]*m[5]*m[10] - m[0]*m[6]*m[9] - m[4]*m[1]*m[10]
            + m[4]*m[2]*m[9] + m[8]*m[1]*m[6] - m[8]*m[2]*m[5];
    let det = m[0]*inv[0] + m[1]*inv[4] + m[2]*inv[8] + m[3]*inv[12];
    if det.abs() < 1e-12 {
        if det_p != 0 { sf(det_p, 0.0); }
        ret(0);
        return;
    }
    if det_p != 0 { sf(det_p, det as f32); }
    for (i, v) in inv.iter().enumerate() {
        sf(d + i as u32 * 4, (v / det) as f32);
    }
    ret(d);
}

/* ------------------------------------------------------------------- vectors */

pub(crate) fn k_vec3_normalize() {
    let (o, v) = (arg(0), arg(1));
    let f = read_f32(v, 3);
    let l = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
    if l > 0.0 {
        sf(o, f[0] / l); sf(o + 4, f[1] / l); sf(o + 8, f[2] / l);
    } else {
        sf(o, f[0]); sf(o + 4, f[1]); sf(o + 8, f[2]);
    }
    ret(o);
}

pub(crate) fn k_vec2_normalize() {
    let (o, v) = (arg(0), arg(1));
    let x = mf(v); let y = mf(v + 4);
    let l = (x * x + y * y).sqrt();
    if l > 0.0 { sf(o, x / l); sf(o + 4, y / l); }
    else { sf(o, x); sf(o + 4, y); }
    ret(o);
}

fn transform_vec3(o: u32, v: u32, m: u32, vector4: bool, coord: bool) {
    let f = read_f32(v, 3);
    let a = read_f32(m, 16);
    let x = f[0]; let y = f[1]; let z = f[2];
    let px = x*a[0] + y*a[4] + z*a[8] + if vector4 { a[12] } else { 0.0 };
    let py = x*a[1] + y*a[5] + z*a[9] + if vector4 { a[13] } else { 0.0 };
    let pz = x*a[2] + y*a[6] + z*a[10] + if vector4 { a[14] } else { 0.0 };
    let pw = x*a[3] + y*a[7] + z*a[11] + a[15];
    if vector4 {
        if coord {
            // D3DXVec3TransformCoord returns a D3DXVECTOR3 and divides by w.
            let div = if pw == 0.0 { 1.0 } else { pw };
            sf(o, px / div); sf(o + 4, py / div); sf(o + 8, pz / div);
        } else {
            // D3DXVec3Transform returns a D3DXVECTOR4: xyz are NOT divided and
            // the homogeneous w must be written to the fourth component.
            sf(o, px); sf(o + 4, py); sf(o + 8, pz); sf(o + 12, pw);
        }
    } else {
        // D3DXVec3TransformNormal writes only three components.
        sf(o, px); sf(o + 4, py); sf(o + 8, pz);
    }
}

pub(crate) fn k_vec3_transform() {
    let (o, v, m) = (arg(0), arg(1), arg(2));
    transform_vec3(o, v, m, true, false);
    ret(o);
}

pub(crate) fn k_vec3_transform_coord() {
    let (o, v, m) = (arg(0), arg(1), arg(2));
    transform_vec3(o, v, m, true, true);
    ret(o);
}

pub(crate) fn k_vec3_transform_normal() {
    let (o, v, m) = (arg(0), arg(1), arg(2));
    transform_vec3(o, v, m, false, false);
    ret(o);
}

/* D3DXVec3TransformArray/NormalArray take six arguments; the old five-argument
 * stub left one word on the caller's stack and drifted ESP until a return
 * address was overwritten.  The import table below declares six for both. */
pub(crate) fn k_vec3_transform_array() {
    let o = arg(0);
    let mut ostride = arg(1);
    let v = arg(2);
    let mut vstride = arg(3);
    let m = arg(4);
    let n = arg(5);
    if ostride == 0 { ostride = 16; }
    if vstride == 0 { vstride = 12; }
    let a = read_f32(m, 16);
    for i in 0..n {
        let s = v.wrapping_add(i.wrapping_mul(vstride));
        let d = o.wrapping_add(i.wrapping_mul(ostride));
        let f = read_f32(s, 3);
        let (x, y, z) = (f[0], f[1], f[2]);
        sf(d, x*a[0] + y*a[4] + z*a[8] + a[12]);
        sf(d + 4, x*a[1] + y*a[5] + z*a[9] + a[13]);
        sf(d + 8, x*a[2] + y*a[6] + z*a[10] + a[14]);
        sf(d + 12, x*a[3] + y*a[7] + z*a[11] + a[15]);
    }
    ret(o);
}

pub(crate) fn k_vec3_transform_normal_array() {
    let o = arg(0);
    let mut ostride = arg(1);
    let v = arg(2);
    let mut vstride = arg(3);
    let m = arg(4);
    let n = arg(5);
    if ostride == 0 { ostride = 12; }
    if vstride == 0 { vstride = 12; }
    let a = read_f32(m, 16);
    for i in 0..n {
        let s = v.wrapping_add(i.wrapping_mul(vstride));
        let d = o.wrapping_add(i.wrapping_mul(ostride));
        let f = read_f32(s, 3);
        let (x, y, z) = (f[0], f[1], f[2]);
        sf(d, x*a[0] + y*a[4] + z*a[8]);
        sf(d + 4, x*a[1] + y*a[5] + z*a[9]);
        sf(d + 8, x*a[2] + y*a[6] + z*a[10]);
    }
    ret(o);
}

pub(crate) fn k_vec2_hermite() {
    let (o, p0, t0, p1, t1) = (arg(0), arg(1), arg(2), arg(3), arg(4));
    let t = farg(5);
    let t2 = t * t; let t3 = t2 * t;
    let h1 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h2 = -2.0 * t3 + 3.0 * t2;
    let h3 = t3 - 2.0 * t2 + t;
    let h4 = t3 - t2;
    sf(o, h1*mf(p0) + h2*mf(p1) + h3*mf(t0) + h4*mf(t1));
    sf(o + 4, h1*mf(p0+4) + h2*mf(p1+4) + h3*mf(t0+4) + h4*mf(t1+4));
    ret(o);
}

pub(crate) fn k_plane_transform() {
    let (o, p, m) = (arg(0), arg(1), arg(2));
    let f = read_f32(p, 4);
    let a = read_f32(m, 16);
    // D3DXPlaneTransform computes out = p * M (where M is the inverse transpose).
    for j in 0..4 {
        sf(o + j as u32 * 4, f[0]*a[j] + f[1]*a[4 + j] + f[2]*a[8 + j] + f[3]*a[12 + j]);
    }
    ret(o);
}

pub(crate) fn k_quaternion_rotation_matrix() {
    let (q, m) = (arg(0), arg(1));
    let a = read_f32(m, 16);
    let trace = a[0] + a[5] + a[10];
    let (x, y, z, w);
    if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        w = 0.25 * s;
        x = (a[6] - a[9]) / s;
        y = (a[8] - a[2]) / s;
        z = (a[1] - a[4]) / s;
    } else if a[0] > a[5] && a[0] > a[10] {
        let s = (1.0 + a[0] - a[5] - a[10]).max(1e-12).sqrt() * 2.0;
        w = (a[6] - a[9]) / s;
        x = 0.25 * s;
        y = (a[1] + a[4]) / s;
        z = (a[8] + a[2]) / s;
    } else if a[5] > a[10] {
        let s = (1.0 + a[5] - a[0] - a[10]).max(1e-12).sqrt() * 2.0;
        w = (a[8] - a[2]) / s;
        x = (a[1] + a[4]) / s;
        y = 0.25 * s;
        z = (a[6] + a[9]) / s;
    } else {
        let s = (1.0 + a[10] - a[0] - a[5]).max(1e-12).sqrt() * 2.0;
        w = (a[1] - a[4]) / s;
        x = (a[8] + a[2]) / s;
        y = (a[6] + a[9]) / s;
        z = 0.25 * s;
    }
    sf(q, x); sf(q + 4, y); sf(q + 8, z); sf(q + 12, w);
    ret(q);
}

pub(crate) fn k_quaternion_rotation_yaw_pitch_roll() {
    let q = arg(0);
    let (yaw, pitch, roll) = (farg(1), farg(2), farg(3));
    let sy = (yaw * 0.5).sin(); let cy = (yaw * 0.5).cos();
    let sp = (pitch * 0.5).sin(); let cp = (pitch * 0.5).cos();
    let sr = (roll * 0.5).sin(); let cr = (roll * 0.5).cos();
    sf(q, cy * sp * cr + sy * cp * sr);
    sf(q + 4, sy * cp * cr - cy * sp * sr);
    sf(q + 8, cy * cp * sr - sy * sp * cr);
    sf(q + 12, cy * cp * cr + sy * sp * sr);
    ret(q);
}

pub(crate) fn k_quaternion_slerp() {
    let (o, q1, q2) = (arg(0), arg(1), arg(2));
    let t = farg(3);
    let a = read_f32(q1, 4);
    let mut b = read_f32(q2, 4);
    let mut dot = 0.0f32;
    for i in 0..4 { dot += a[i] * b[i]; }
    if dot < 0.0 {
        for v in b.iter_mut() { *v = -*v; }
        dot = -dot;
    }
    let (w1, w2);
    if dot > 0.9995 { w1 = 1.0 - t; w2 = t; }
    else {
        let theta = dot.acos();
        let st = theta.sin();
        w1 = ((1.0 - t) * theta).sin() / st;
        w2 = (t * theta).sin() / st;
    }
    for i in 0..4 { sf(o + i as u32 * 4, w1 * a[i] + w2 * b[i]); }
    ret(o);
}

/* ------------------------------------------------------------- images / DDS */

fn rd32(d: &[u8], off: usize) -> u32 {
    let b = d.get(off..off + 4).unwrap_or(&[0, 0, 0, 0]);
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn decode_dds(d: &[u8]) -> Option<Image> {
    if d.len() < 128 || &d[0..4] != b"DDS " { return None; }
    let h = rd32(d, 12);
    let w = rd32(d, 16);
    let pf_flags = rd32(d, 80);
    let fourcc = &d[84..88];
    let fmt = if pf_flags & 4 != 0 {
        if fourcc == b"DXT1" { Fmt::Dxt1 }
        else if fourcc == b"DXT3" { Fmt::Dxt3 }
        else if fourcc == b"DXT5" { Fmt::Dxt5 }
        else { return None; }
    } else {
        /* Decide from the header masks: SysFont is 16bpp A4R4G4B4, the Konami
         * logo 16bpp R5G6B5 and the Title background 24bpp RGB. */
        let bits = rd32(d, 88);
        let rm = rd32(d, 92);
        let gm = rd32(d, 96);
        let bm = rd32(d, 100);
        let am = rd32(d, 104);
        let has_alpha = pf_flags & 1 != 0 && am != 0;
        if bits == 16 && rm == 0xF00 && gm == 0xF0 && bm == 0xF && am == 0xF000 { Fmt::A4r4g4b4 }
        else if bits == 16 && rm == 0xF800 && gm == 0x7E0 && bm == 0x1F { Fmt::R5g6b5 }
        else if bits == 16 && rm == 0x7C00 && gm == 0x3E0 && bm == 0x1F {
            if has_alpha { Fmt::A1r5g5b5 } else { Fmt::X1r5g5b5 }
        }
        else if bits == 24 && rm == 0xFF0000 && gm == 0xFF00 && bm == 0xFF { Fmt::R8g8b8 }
        else if bits == 32 && rm == 0xFF0000 && gm == 0xFF00 && bm == 0xFF {
            if has_alpha { Fmt::Argb } else { Fmt::X8r8g8b8 }
        }
        else { Fmt::Argb }
    };
    Some(Image { w, h, fmt, pixels: 128 })
}

pub(crate) fn k_get_image_info() {
    let (src, size, info) = (arg(0), arg(1), arg(2));
    if src == 0 || info == 0 {
        ret(0x887E_B6EA);
        return;
    }
    let d = abi::mem_slice(src, size as usize);
    let (w, h);
    if size >= 128 && &d[0..4] == b"DDS " {
        h = rd32(d, 12);
        w = rd32(d, 16);
    } else if size >= 18 && d[2] == 2 {
        w = d[12] as u32 | (d[13] as u32) << 8;
        h = d[14] as u32 | (d[15] as u32) << 8;
    } else {
        w = 0; h = 0;
    }
    abi::mem_set_u32(info, w);
    abi::mem_set_u32(info + 4, h);
    abi::mem_set_u32(info + 8, 32);
    ret(0);
}

/* ------------------------------------------------------- texture name table */

struct TexName { tex: u32, name: CString }

fn tex_names() -> &'static Mutex<Vec<TexName>> {
    static T: OnceLock<Mutex<Vec<TexName>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Vec::with_capacity(TEX_NAME_SLOTS)))
}

fn tex_name_add(tex: u32, name: &str) {
    if tex == 0 || name.is_empty() { return; }
    let Ok(entry) = CString::new(name) else { return; };
    let mut list = tex_names().lock().unwrap_or_else(|e| e.into_inner());
    if list.len() >= TEX_NAME_SLOTS { return; }
    if env("OTOMEDIUS_TEXDBG") { eprintln!("d3dx9: texture {tex:08x} <- {name}"); }
    list.push(TexName { tex, name: entry });
}

fn tex_name_record(tex: u32, src: u32) {
    if tex == 0 || src < 4 || abi::mem_u8(src - 1) != 0 { return; }
    let j = src as i64 - 2;
    let mut i = j;
    while i > 0 && (src as i64 - i) < TEX_NAME_MAX as i64 &&
          abi::mem_u8(i as u32) >= 32 && abi::mem_u8(i as u32) < 127 {
        i -= 1;
    }
    i += 1;
    let len = j - i;
    if len < 4 || len >= TEX_NAME_MAX as i64 { return; }
    let bytes: Vec<u8> = (0..=len).map(|k| abi::mem_u8((i + k) as u32)).collect();
    if let Ok(name) = std::str::from_utf8(&bytes) { tex_name_add(tex, name); }
}

pub(crate) fn texture_name_lookup_ptr(tex: u32) -> *const std::ffi::c_char {
    let list = tex_names().lock().unwrap_or_else(|e| e.into_inner());
    for entry in list.iter() {
        if entry.tex == tex { return entry.name.as_ptr(); }
    }
    core::ptr::null()
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() { return None; }
    hay.windows(needle.len()).position(|w| w == needle)
}

struct Harvest { name: String, dds: u32, tex: u32 }

fn harvest() -> &'static Mutex<Vec<Harvest>> {
    static H: OnceLock<Mutex<Vec<Harvest>>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(Vec::with_capacity(HARVEST_MAX)))
}

fn pak_harvest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::SeqCst) { return; }
    const WINDOW: u64 = 0x400_0000;
    let mut base = 0u64;
    while base < 0xF000_0000u64 {
        let mut p = base;
        let end = base + WINDOW;
        while p + 4 < end {
            let h = harvest().lock().unwrap_or_else(|e| e.into_inner());
            if h.len() >= HARVEST_MAX { break; }
            drop(h);
            let hay = abi::mem_slice(p as u32, (end - p) as usize);
            let Some(off) = find_bytes(hay, b"DDS ") else { break; };
            let va = (p + off as u64) as u32;
            p = va as u64 + 4;
            if va <= 8 || abi::mem_u8(va - 1) != 0 { continue; }
            let va_i = va as i64;
            let mut end_i = va_i - 1;
            while end_i > va_i - 8 && abi::mem_u8(end_i as u32) == 0 { end_i -= 1; }
            let e = end_i - 3;
            if e <= 2 || abi::mem_u8(e as u32) != b'.' ||
               abi::mem_u8(end_i as u32) != b's' ||
               abi::mem_u8((end_i - 1) as u32) != b'd' ||
               abi::mem_u8((end_i - 2) as u32) != b'd' { continue; }
            let mut b = e - 1;
            while b > 0 && (va as i64 - b) < 64 &&
                  abi::mem_u8(b as u32) >= 32 && abi::mem_u8(b as u32) < 127 {
                b -= 1;
            }
            b += 1;
            let len = end_i - b + 1;
            if len < 5 || len >= TEX_NAME_MAX as i64 { continue; }
            let bytes: Vec<u8> = (0..len).map(|k| abi::mem_u8((b + k) as u32)).collect();
            if let Ok(name) = std::str::from_utf8(&bytes) {
                let mut h = harvest().lock().unwrap_or_else(|e| e.into_inner());
                if h.len() < HARVEST_MAX {
                    h.push(Harvest { name: name.to_owned(), dds: va, tex: 0 });
                }
            }
        }
        base += WINDOW;
    }
    if env("OTOMEDIUS_TEXDBG") {
        eprintln!("d3dx9: pak_harvest: {} DDS chunk(s)", harvest().lock()
            .unwrap_or_else(|e| e.into_inner()).len());
    }
}

fn name_matches(rec: &str, want: &str) -> bool {
    rec == want || (rec.len() >= want.len() && rec.ends_with(want))
}

fn harvest_decode(i: usize) -> u32 {
    let (dds, name) = {
        let list = harvest().lock().unwrap_or_else(|e| e.into_inner());
        if i >= list.len() { return 0; }
        if list[i].tex != 0 { return list[i].tex; }
        (list[i].dds, list[i].name.clone())
    };
    let size = 0xF000_0000u32.wrapping_sub(dds);
    let d = abi::mem_slice(dds, size as usize);
    let Some(img) = decode_dds(d) else { return 0; };
    if img.w == 0 || img.h == 0 || img.w > 4096 || img.h > 4096 { return 0; }
    let tex = abi::texture_create(img.w, img.h, 1, 0, 0x15, 0);
    abi::texture_upload(tex,
        abi::guest_ptr(dds.wrapping_add(img.pixels)) as *const u8,
        size.wrapping_sub(128), img.fmt.as_i32());
    tex_name_add(tex, &name);
    if env("OTOMEDIUS_HARVESTDUMP") {
        if let Some((ptr, w, h)) = abi::texture_argb(tex) {
            if w != 0 && h != 0 {
                let path = format!("/tmp/opencode/htex_{name}.ppm");
                if let Ok(mut f) = std::fs::File::create(path) {
                    let _ = write!(f, "P6\n{w} {h}\n255\n");
                    for k in 0..w.wrapping_mul(h) {
                        let c = abi::mem_u32(ptr.wrapping_add(k.wrapping_mul(4)));
                        let _ = f.write_all(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]);
                    }
                }
            }
        }
    }
    let mut list = harvest().lock().unwrap_or_else(|e| e.into_inner());
    if i < list.len() { list[i].tex = tex; }
    tex
}

pub(crate) fn texture_by_name(name: &str) -> u32 {
    if name.is_empty() { return 0; }
    {
        let list = tex_names().lock().unwrap_or_else(|e| e.into_inner());
        for entry in list.iter() {
            if entry.name.to_bytes() == name.as_bytes() { return entry.tex; }
        }
    }
    pak_harvest();
    let hit = {
        let list = harvest().lock().unwrap_or_else(|e| e.into_inner());
        list.iter().position(|entry| name_matches(&entry.name, name))
    };
    if let Some(i) = hit { return harvest_decode(i); }
    let list = tex_names().lock().unwrap_or_else(|e| e.into_inner());
    for entry in list.iter() {
        if name_matches(entry.name.to_str().unwrap_or(""), name) { return entry.tex; }
    }
    0
}

/* ---------------------------------------------------------- texture imports */

pub(crate) fn k_create_texture_from_memory_ex() {
    let (src, size, pp) = (arg(1), arg(2), arg(14));
    let mut tex = 0;
    if src != 0 && size != 0 {
        let d = abi::mem_slice(src, size as usize);
        if let Some(img) = decode_dds(d) {
            if env("OTOMEDIUS_TEXFMT") {
                eprintln!(concat!("d3dx9: texture {}x{} fmt={} size={} mips={} pf_flags={:08x} ",
                                  "fourcc={:.4} bits={} masks={:08x}/{:08x}/{:08x}/{:08x}"),
                          img.w, img.h, img.fmt.as_i32(), size, rd32(d, 28), rd32(d, 80),
                          String::from_utf8_lossy(&d[84..88]), rd32(d, 88), rd32(d, 92),
                          rd32(d, 96), rd32(d, 100), rd32(d, 104));
            }
            tex = abi::texture_create(img.w, img.h, 1, 0, 0x15, 0);
            abi::texture_upload(tex,
                abi::guest_ptr(src.wrapping_add(img.pixels)) as *const u8,
                size.wrapping_sub(128), img.fmt.as_i32());
            tex_name_record(tex, src);
        } else if env("OTOMEDIUS_TEXFMT") {
            eprintln!("d3dx9: UNSUPPORTED texture magic={:.4} size={} pf={:08x} fourcc={:.4}",
                      String::from_utf8_lossy(&d[0..4]), size, rd32(d, 80),
                      String::from_utf8_lossy(&d[84..88]));
        }
    }
    if pp != 0 { abi::mem_set_u32(pp, tex); }
    ret(0);
}

pub(crate) fn k_create_texture_from_file_ex_a() {
    let (src, pp) = (arg(1), arg(13));
    let mut tex = 0;
    if pp != 0 { abi::mem_set_u32(pp, 0); }
    if src != 0 && pp != 0 {
        let path = guest_str(src);
        if let Some(host) = abi::win_host_path(&path) {
            if let Ok(buf) = std::fs::read(host) {
                if let Some(img) = decode_dds(&buf) {
                    tex = abi::texture_create(img.w, img.h, 1, 0, 0x15, 0);
                    abi::texture_upload(tex,
                        buf.as_ptr().wrapping_add(img.pixels as usize),
                        (buf.len() as u32).wrapping_sub(128), img.fmt.as_i32());
                }
            }
        }
        if tex == 0 {
            abi::log(&format!("d3dx9: D3DXCreateTextureFromFileExA({path}) failed"));
        }
    }
    if pp != 0 { abi::mem_set_u32(pp, tex); }
    ret(if tex != 0 { 0 } else { E_FAIL });
}

pub(crate) fn k_create_texture() {
    let (w, h, levels, fmt, pp) = (arg(1), arg(2), arg(3), arg(5), arg(7));
    let tex = abi::texture_create(w, h, levels, 0, fmt, 0);
    if pp != 0 { abi::mem_set_u32(pp, tex); }
    ret(0);
}

/* ------------------------------------------------------------- ID3DXEffect */

struct EffParam { handle: u32, name: CString, mat: [f32; 16], has_mat: bool }

fn eff_params() -> &'static Mutex<Vec<EffParam>> {
    static P: OnceLock<Mutex<Vec<EffParam>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(Vec::with_capacity(EFF_MAX_PARAMS)))
}

fn eff_param_handle(name_ptr: u32) -> u32 {
    let name = guest_str(name_ptr);
    let mut list = eff_params().lock().unwrap_or_else(|e| e.into_inner());
    for p in list.iter() {
        if p.name.to_bytes() == name.as_bytes() { return p.handle; }
    }
    if list.len() >= EFF_MAX_PARAMS { return EFFECT_HANDLE; }
    let truncated = &name.as_bytes()[..name.len().min(EFF_NAME_MAX - 1)];
    let Ok(cname) = CString::new(truncated) else { return EFFECT_HANDLE; };
    let handle = EFFECT_HANDLE + list.len() as u32;
    list.push(EffParam { handle, name: cname, mat: [0.0; 16], has_mat: false });
    handle
}

fn eff_param_set_matrix(h: u32, m: &[f32; 16], guest_m: u32) {
    let name = {
        let mut list = eff_params().lock().unwrap_or_else(|e| e.into_inner());
        let mut name = None;
        for p in list.iter_mut() {
            if p.handle == h {
                p.mat = *m;
                p.has_mat = true;
                name = Some(p.name.to_str().unwrap_or("").to_owned());
                break;
            }
        }
        name
    };
    if let Some(name) = name {
        if name == "LightDir" || name == "LightCol" {
            abi::render_set_effect_light(&name, abi::guest_ptr(guest_m) as *const f32);
        }
    }
}

pub(crate) fn k_eff_queryinterface() { ret(0); }
pub(crate) fn k_eff_addref() {
    let o = arg(0);
    let next = abi::mem_u32(o.wrapping_add(4)).wrapping_add(1);
    abi::mem_set_u32(o.wrapping_add(4), next);
    ret(next);
}
pub(crate) fn k_eff_release() { ret(0); }
pub(crate) fn k_eff_ok() { ret(0); }
pub(crate) fn k_eff_generic() { ret(0); }
pub(crate) fn k_eff_zero_desc() {
    let p = arg(1);
    if p != 0 { abi::mem_zero(p, 64); }
    ret(0);
}
pub(crate) fn k_eff_desc2() {
    let p = arg(2);
    if p != 0 { abi::mem_zero(p, 64); }
    ret(0);
}
pub(crate) fn k_eff_get_handle() {
    if env("OTOMEDIUS_3DDBG") {
        static N: AtomicU32 = AtomicU32::new(0);
        let name = arg(1);
        if N.fetch_add(1, Ordering::Relaxed) < 48 {
            eprintln!("3ddbg: effect GetParameter handle={EFFECT_HANDLE:08x} name={}",
                      if name == 0 { "(null)".to_owned() } else { guest_str(name) });
        }
    }
    ret(EFFECT_HANDLE);
}
pub(crate) fn k_eff_get_param_by_name() {
    let name = arg(2);
    let h = eff_param_handle(name);
    if env("OTOMEDIUS_3DDBG") {
        static N: AtomicU32 = AtomicU32::new(0);
        if N.fetch_add(1, Ordering::Relaxed) < 48 {
            eprintln!("3ddbg: effect GetParameterByName handle={h:08x} name={}",
                      if name == 0 { "(null)".to_owned() } else { guest_str(name) });
        }
    }
    ret(h);
}
pub(crate) fn k_eff_current_technique() { ret(EFFECT_HANDLE); }
pub(crate) fn k_eff_set_technique() { ret(0); }
pub(crate) fn k_eff_get_pool() {
    let pp = arg(1);
    if pp != 0 { abi::mem_set_u32(pp, 0); }
    ret(0);
}
pub(crate) fn k_eff_get_device() {
    let pp = arg(1);
    if pp != 0 { abi::mem_set_u32(pp, 0); }
    ret(0);
}
pub(crate) fn k_eff_validate() { ret(0); }
pub(crate) fn k_eff_is_used() { ret(1); }
pub(crate) fn k_eff_begin() {
    let passes = arg(1);
    if passes != 0 { abi::mem_set_u32(passes, 1); }
    ret(0);
}
pub(crate) fn k_eff_set_texture() {
    abi::render_set_texture(0, arg(2));
    ret(0);
}
pub(crate) fn k_eff_get_texture() {
    let pp = arg(2);
    if pp != 0 { abi::mem_set_u32(pp, 0); }
    ret(0);
}
pub(crate) fn k_eff_set_matrix() {
    let (h, m) = (arg(1), arg(2));
    if m != 0 {
        let f = read_f32(m, 16);
        let mut mat = [0.0f32; 16];
        mat.copy_from_slice(&f);
        abi::render_set_effect_matrix(abi::guest_ptr(m) as *const std::ffi::c_void);
        eff_param_set_matrix(h, &mat, m);
        if env("OTOMEDIUS_3DDBG") {
            static N: AtomicU32 = AtomicU32::new(0);
            if N.fetch_add(1, Ordering::Relaxed) < 24 {
                eprintln!(concat!("3ddbg: effect SetMatrix #{} h={:08x} ret={:08x} ",
                                  "[{:.3} {:.3} {:.3} {:.3} | {:.3} {:.3} {:.3} {:.3} | ",
                                  "{:.3} {:.3} {:.3} {:.3} | {:.3} {:.3} {:.3} {:.3}]"),
                          N.load(Ordering::Relaxed), h, abi::cpu_esp(),
                          mat[0],mat[1],mat[2],mat[3],mat[4],mat[5],mat[6],mat[7],
                          mat[8],mat[9],mat[10],mat[11],mat[12],mat[13],mat[14],mat[15]);
            }
        }
    }
    ret(0);
}
pub(crate) fn k_eff_get_matrix() {
    let m = arg(2);
    if m != 0 { abi::mem_zero(m, 64); }
    ret(0);
}
pub(crate) fn k_eff_get_value() {
    let (p, n) = (arg(2), arg(3));
    if p != 0 && n != 0 { abi::mem_zero(p, n as usize); }
    ret(0);
}

/* Declaration order of the D3DX9 effect interface: GetDesc..SetArrayRange is
 * the ID3DXBaseEffect block. */
pub(crate) static EFFECT_METHODS: [Method; 79] = [
    Method { func: Some(crate::d3dx9_wrappers::t_eff_queryinterface), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_addref), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_release), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_zero_desc), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_desc2), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_desc2), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_desc2), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_desc2), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_param_by_name), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_param_by_name), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_value), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_set_matrix), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_matrix), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_set_matrix), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_matrix), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_set_texture), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_texture), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 4 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_pool), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_set_technique), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_current_technique), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_validate), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_is_used), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_begin), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_device), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_get_handle), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 2 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_ok), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_eff_generic), nargs: 5 },
];

fn effect_object() -> u32 {
    static CACHED: AtomicU32 = AtomicU32::new(0);
    let current = CACHED.load(Ordering::Relaxed);
    if current != 0 { return current; }
    let obj = abi::com_create_named("ID3DXEffect", &EFFECT_METHODS, 16);
    CACHED.store(obj, Ordering::Relaxed);
    obj
}

pub(crate) fn k_create_effect() {
    let (pp, errs) = (arg(7), arg(8));
    let obj = effect_object();
    if pp != 0 { abi::mem_set_u32(pp, obj); }
    if errs != 0 { abi::mem_set_u32(errs, 0); }
    if env("OTOMEDIUS_EFFECTDBG") {
        static N: AtomicU32 = AtomicU32::new(0);
        let (src, len) = (arg(1), arg(2));
        let n = N.fetch_add(1, Ordering::Relaxed);
        if n < 8 {
            let mut buf = Vec::new();
            if src != 0 {
                for i in 0..len.min(80) {
                    let b = abi::mem_u8(src.wrapping_add(i));
                    buf.push(if (32..127).contains(&b) { b } else { b' ' });
                }
            }
            eprintln!("d3dx9: CreateEffect #{} len={len} src={src:08x} \"{}\"",
                      n + 1, String::from_utf8_lossy(&buf));
        }
    }
    if let Some(dir) = env_str("OTOMEDIUS_EFFECTDUMP") {
        if !dir.is_empty() {
            static N: AtomicU32 = AtomicU32::new(0);
            let (src, len) = (arg(1), arg(2));
            let n = N.fetch_add(1, Ordering::Relaxed);
            if src != 0 && len != 0 && n < 64 {
                let path = format!("{dir}/effect_{n:02}.hlsl");
                if std::fs::write(&path, abi::mem_slice(src, len as usize)).is_ok() {
                    eprintln!("d3dx9: effect source #{n} -> {path} ({len} bytes)");
                }
            }
        }
    }
    ret(0);
}

pub(crate) fn k_create_effect_pool() {
    let pp = arg(0);
    if pp != 0 { abi::mem_set_u32(pp, 0); }
    ret(0);
}

/* ------------------------------------------------------- HLE mesh hierarchy */

pub(crate) fn k_hle_mesh_qi() { ret(0); }
pub(crate) fn k_hle_mesh_addref() {
    let o = arg(0);
    let next = abi::mem_u32(o.wrapping_add(4)).wrapping_add(1);
    abi::mem_set_u32(o.wrapping_add(4), next);
    ret(next);
}
pub(crate) fn k_hle_mesh_release() { ret(0); }
pub(crate) fn k_hle_mesh_draw_subset() { ret(0); }
pub(crate) fn k_hle_mesh_destroy() { ret(0); }
pub(crate) fn k_hle_mesh_init() { ret(0); }
pub(crate) fn k_hle_mesh_attach() { ret(0); }

pub(crate) static HLE_MESH_METHODS: [Method; 4] = [
    Method { func: Some(crate::d3dx9_wrappers::t_hle_mesh_qi), nargs: 3 },
    Method { func: Some(crate::d3dx9_wrappers::t_hle_mesh_addref), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_hle_mesh_release), nargs: 1 },
    Method { func: Some(crate::d3dx9_wrappers::t_hle_mesh_draw_subset), nargs: 2 },
];

fn hle_mesh_object() -> u32 {
    static OBJ: AtomicU32 = AtomicU32::new(0);
    let current = OBJ.load(Ordering::Relaxed);
    if current != 0 { return current; }
    let obj = abi::com_create_named("COM", &HLE_MESH_METHODS, 0);
    OBJ.store(obj, Ordering::Relaxed);
    obj
}

struct Cont { addr: u32, mesh: i32, world: [f32; 16] }

fn conts() -> &'static Mutex<Vec<Cont>> {
    static CONTAINERS: OnceLock<Mutex<Vec<Cont>>> = OnceLock::new();
    CONTAINERS.get_or_init(|| Mutex::new(Vec::with_capacity(HLE_MAX_CONTAINERS)))
}

fn mat_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut r = [0.0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            r[i * 4 + j] = a[i*4]*b[j] + a[i*4+1]*b[4+j] + a[i*4+2]*b[8+j] + a[i*4+3]*b[12+j];
        }
    }
    r
}

fn cont_map(container: u32, mesh: i32, world: Option<[f32; 16]>) {
    let zero = [0.0f32; 16];
    let mut list = conts().lock().unwrap_or_else(|e| e.into_inner());
    for c in list.iter_mut() {
        if c.addr == container {
            c.mesh = mesh;
            c.world = world.unwrap_or(zero);
            return;
        }
    }
    if list.len() < HLE_MAX_CONTAINERS {
        list.push(Cont { addr: container, mesh, world: world.unwrap_or(zero) });
    }
}

fn cont_lookup(container: u32) -> i32 {
    conts().lock().unwrap_or_else(|e| e.into_inner())
        .iter().find(|c| c.addr == container).map(|c| c.mesh).unwrap_or(-1)
}

fn cont_world(container: u32) -> Option<[f32; 16]> {
    conts().lock().unwrap_or_else(|e| e.into_inner())
        .iter().find(|c| c.addr == container).map(|c| c.world)
}

fn mat_invert_rigid(m: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for r in 0..3 {
        for c in 0..3 { out[r * 4 + c] = m[c * 4 + r]; }
    }
    for c in 0..3 {
        out[12 + c] = -(m[12] * out[c] + m[13] * out[4 + c] + m[14] * out[8 + c]);
    }
    out[15] = 1.0;
    out
}

fn pak_scan_full() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::SeqCst) { return; }
    eprintln!("pakscan: start");
    let mut hits = 0u32;
    let mut p = 0u64;
    while p + 4 < 0xF000_0000u64 {
        let len = (0x400_0000u64).min(0xF000_0000u64 - p) as usize;
        let hay = abi::mem_slice(p as u32, len);
        let Some(off) = find_bytes(hay, b"TXGP") else {
            p += 0x400_0000;
            continue;
        };
        let va = (p + off as u64) as u32;
        let mut name = String::new();
        for i in 0..(256usize - 4) {
            if abi::mem_u8(va.wrapping_add(i as u32)) == b'.' &&
               abi::mem_u8(va.wrapping_add(i as u32 + 1)) == b'd' &&
               abi::mem_u8(va.wrapping_add(i as u32 + 2)) == b'd' &&
               abi::mem_u8(va.wrapping_add(i as u32 + 3)) == b's' {
                let mut j = i as i64;
                while j > 0 {
                    let b = abi::mem_u8(va.wrapping_add((j - 1) as u32));
                    if !(32..127).contains(&b) { break; }
                    j -= 1;
                }
                let n = (i + 4 - j as usize).min(95);
                let bytes: Vec<u8> = (0..n).map(|k| abi::mem_u8(va.wrapping_add((j as usize + k) as u32))).collect();
                name = String::from_utf8_lossy(&bytes).into_owned();
                break;
            }
        }
        if !name.is_empty() { eprintln!("pakscan: TXGP {va:08x} {name}"); }
        hits += 1;
        p = va as u64 + 4;
    }
    eprintln!("pakscan: {hits} TXGP chunk(s)");
}

pub(crate) fn k_hle_mesh_draw() {
    let w = arg(0);
    let this = abi::cpu_ecx();
    let mesh = cont_lookup(this);
    let fw = cont_world(this);
    if let Some(ps) = env_str("OTOMEDIUS_PAKSCAN") {
        if !ps.is_empty() && abi::render_presents() >= ps.parse::<u32>().unwrap_or(0) {
            pak_scan_full();
        }
    }
    if env("OTOMEDIUS_3DDBG") {
        static DBG: OnceLock<Mutex<(u32, u32)>> = OnceLock::new();
        let state = DBG.get_or_init(|| Mutex::new((0, u32::MAX)));
        let p = abi::render_presents();
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        if p != state.1 && state.0 < 800 {
            state.0 += 1;
            state.1 = p;
            let g = if w != 0 { read_f32(w, 16) } else { vec![0.0f32; 16] };
            eprintln!(concat!("3ddbg: present={} mesh={} ret={:08x} ",
                              "game0=({:.2} {:.2} {:.2}) game2=({:.2} {:.2} {:.2}) ",
                              "game3=({:.2} {:.2} {:.2}) fw3=({:.2} {:.2} {:.2})"),
                      p, mesh, abi::cpu_esp(), g[0], g[1], g[2], g[8], g[9], g[10],
                      g[12], g[13], g[14],
                      fw.map(|f| f[12]).unwrap_or(0.0), fw.map(|f| f[13]).unwrap_or(0.0),
                      fw.map(|f| f[14]).unwrap_or(0.0));
        }
    }
    // The engine passes the camera-to-world matrix in `w`; the effect view
    // matrix stays zero, so draw uses inverse(camera) * frameW.  As in the original
    // module the composed matrix is a host-side array: the render ABI converts
    // host pointers back to guest addresses.
    let host: Option<[f32; 16]> = if let (Some(frame), true) = (fw, w != 0) {
        let gv = read_f32(w, 16);
        let mut g_arr = [0.0f32; 16];
        g_arr.copy_from_slice(&gv);
        Some(mat_mul(&frame, &mat_invert_rigid(&g_arr)))
    } else {
        fw
    };
    if let Some(h) = host {
        if mesh >= 0 { crate::render::draw_model_mat(&h, mesh); }
        else { crate::render::draw_ship_mat(&h); }
    } else if w != 0 {
        if mesh >= 0 { crate::render::draw_model(w, mesh); }
        else { crate::render::draw_ship(w); }
    }
    ret(0);
}

fn hle_container() -> u32 {
    static VT: AtomicU32 = AtomicU32::new(0);
    let vt = {
        let current = VT.load(Ordering::Relaxed);
        if current != 0 { current }
        else {
            let v = abi::emu_alloc(16);
            abi::mem_set_u32(v, abi::native_register(Some(crate::d3dx9_wrappers::t_hle_mesh_destroy), 1));
            abi::mem_set_u32(v + 4, abi::native_register(Some(crate::d3dx9_wrappers::t_hle_mesh_draw), 3));
            abi::mem_set_u32(v + 8, abi::native_register(Some(crate::d3dx9_wrappers::t_hle_mesh_init), 7));
            abi::mem_set_u32(v + 12, abi::native_register(Some(crate::d3dx9_wrappers::t_hle_mesh_attach), 1));
            VT.store(v, Ordering::Relaxed);
            v
        }
    };
    // The game frees the container through its own local heap (FreeLocal expects
    // MallocLocal's 0x18-byte header), so allocate via MallocLocal at 0x4142B0.
    let args = [0x5E1F28u32, 0x68u32];
    let mut c = abi::call_stdcall(0x4142_B0u32, &args);
    if c == 0 { c = abi::emu_alloc(0x68); }
    abi::mem_zero(c, 0x68);
    abi::mem_set_u32(c, vt);
    abi::mem_set_u32(c.wrapping_add(8), hle_mesh_object());
    abi::mem_set_u32(c.wrapping_add(0x20), 0);
    abi::mem_set_u32(c.wrapping_add(0x40), 1);
    c
}

fn hle_name(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let n = bytes.len() as u32 + 1;
    let p = abi::emu_alloc(n);
    let mut data = bytes.to_vec();
    data.push(0);
    abi::mem_write(p, &data);
    p
}

fn hle_create_frame(allocator: u32, name: &str) -> u32 {
    let vt = if allocator != 0 { abi::mem_u32(allocator) } else { 0 };
    let create = if vt != 0 { abi::mem_u32(vt) } else { 0 };
    if create == 0 { return 0; }
    let out = abi::emu_alloc(4);
    abi::mem_set_u32(out, 0);
    abi::call_stdcall(create, &[allocator, hle_name(name), out]);
    let f = abi::mem_u32(out);
    if f == 0 { return 0; }
    abi::mem_zero(f.wrapping_add(4), 64);
    sf(f + 4, 1.0); sf(f + 24, 1.0); sf(f + 44, 1.0); sf(f + 64, 1.0);
    sf(f + 0x50, 1.0); sf(f + 0x54, 1.0); sf(f + 0x58, 1.0); sf(f + 0x5c, 1.0);
    abi::mem_set_u32(f.wrapping_add(0x60), 0);
    f
}

fn frame_matrix(i: i32) -> [f32; 16] {
    let p = xmodel::frame_matrix(i);
    if p.is_null() {
        let mut m = [0.0f32; 16];
        m[0] = 1.0; m[5] = 1.0; m[10] = 1.0; m[15] = 1.0;
        return m;
    }
    let b = abi::host_slice(p as *const u8, 64);
    let mut m = [0.0f32; 16];
    for (i, v) in m.iter_mut().enumerate() {
        *v = f32::from_bits(u32::from_le_bytes([b[i*4], b[i*4+1], b[i*4+2], b[i*4+3]]));
    }
    m
}

fn frame_world(i: i32, depth: u32) -> [f32; 16] {
    let local = frame_matrix(i);
    let parent = xmodel::frame_parent(i);
    if parent < 0 || parent == i || depth > HLE_MAX_FRAMES as u32 { return local; }
    mat_mul(&frame_world(parent, depth + 1), &local)
}

fn hle_build_from_x(allocator: u32, src: u32, size: u32, pp_frame: u32, is_player: i32) -> bool {
    if src == 0 || size < 16 { return false; }
    let data = abi::mem_slice(src, size as usize);
    if xmodel::parse(data, size, is_player) != 0 { return false; }
    let n = xmodel::frame_count();
    if n <= 0 || n > HLE_MAX_FRAMES as i32 { return false; }
    let mut frames = vec![0u32; n as usize];
    for (i, f) in frames.iter_mut().enumerate() {
        let name = abi::read_cstr(xmodel::frame_name(i as i32));
        *f = hle_create_frame(allocator, &name);
        if *f == 0 {
            eprintln!("d3dx9: HLE frame {}/{} failed", i, n);
            return false;
        }
        let m = frame_matrix(i as i32);
        let bytes: Vec<u8> = m.iter().flat_map(|v| v.to_le_bytes()).collect();
        abi::mem_write(f.wrapping_add(4), &bytes);
    }
    for i in 1..n as usize {
        let p = xmodel::frame_parent(i as i32);
        if p < 0 || p as usize >= n as usize { continue; }
        let f = frames[i];
        let parent = frames[p as usize];
        let first = abi::mem_u32(parent.wrapping_add(0x4c));
        if first == 0 {
            abi::mem_set_u32(parent.wrapping_add(0x4c), f);
        } else {
            let mut s = first;
            while abi::mem_u32(s.wrapping_add(0x48)) != 0 { s = abi::mem_u32(s.wrapping_add(0x48)); }
            abi::mem_set_u32(s.wrapping_add(0x48), f);
        }
    }
    for i in 0..n as usize {
        let mesh = xmodel::frame_mesh(i as i32);
        if mesh < 0 { continue; }
        let c = hle_container();
        abi::mem_set_u32(frames[i].wrapping_add(0x44), c.wrapping_add(4));
        cont_map(c, xmodel::mesh_global(mesh), Some(frame_world(i as i32, 0)));
    }
    abi::mem_set_u32(pp_frame, frames[0]);
    if env("OTOMEDIUS_XMODEL_DBG") { eprintln!("d3dx9: HLE parsed {n} frames"); }
    true
}

fn pak_scan(src: u32, size: u32) {
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(path) = env_str("OTOMEDIUS_PAKDBG") else { return; };
    if path.is_empty() || DONE.swap(true, Ordering::SeqCst) || src == 0 { return; }
    let lo = if src > 0x200_0000 { src - 0x200_0000 } else { 0 };
    let hi = (src as u64 + size as u64 + 0x200_0000).min(0xF000_0000) as u32;
    eprintln!("pakdbg: scanning {lo:08x}..{hi:08x} (x at {src:08x}, {size} bytes)");
    if let Some(dump) = env_str("OTOMEDIUS_PAKDUMP") {
        if !dump.is_empty() {
            let dpath = format!("{dump}.bin");
            if std::fs::write(&dpath, abi::mem_slice(lo, (hi - lo) as usize)).is_ok() {
                eprintln!("pakdbg: image {lo:08x}..{hi:08x} -> {dpath}");
            }
        }
    }
    let xpath = format!("{path}.x");
    if std::fs::write(&xpath, abi::mem_slice(src, size as usize)).is_ok() {
        eprintln!("pakdbg: .x image -> {xpath}");
    }
    let tags: [&[u8]; 5] = [b"TXGP", b"MESH", b"xof ", b"DDS ", b"TXG "];
    for tag in tags {
        let mut p = lo as u64;
        let mut hits = 0;
        while p + 4 < hi as u64 && hits < 12 {
            let len = (hi as u64 - p) as usize;
            let hay = abi::mem_slice(p as u32, len);
            let Some(off) = find_bytes(hay, tag) else { break; };
            let va = (p + off as u64) as u32;
            eprintln!("pakdbg: {} at {va:08x}", String::from_utf8_lossy(tag));
            hits += 1;
            p = va as u64 + 4;
        }
        if hits != 0 { eprintln!("pakdbg: {}: {} hit(s)", String::from_utf8_lossy(tag), hits); }
    }
}

pub(crate) fn k_load_mesh_hierarchy() {
    let (allocator, src, size) = (arg(4), arg(0), arg(1));
    /* ppFrame is arg6, ppAnim is arg7: swapping them made the game call a
     * wrong vtable slot and crash. */
    let (pp_frame, pp_anim) = (arg(6), arg(7));
    if pp_anim != 0 { abi::mem_set_u32(pp_anim, 0); }
    if pp_frame != 0 { abi::mem_set_u32(pp_frame, 0); }
    if env("OTOMEDIUS_NO_SHIP") { ret(0); return; }
    let mut is_player = 0;
    if src != 0 && size != 0 {
        let n = size.min(0x20_0000);
        let p = abi::mem_slice(src, n as usize);
        if find_bytes(p, b"p02_").is_some() { is_player = 1; }
    }
    pak_scan(src, size);
    if allocator == 0 || pp_frame == 0 { ret(E_FAIL); return; }
    if hle_build_from_x(allocator, src, size, pp_frame, is_player) { ret(0); return; }
    if is_player == 0 {
        /* A model we cannot parse must not return count 0: the CModel builder
         * always writes a 0x70-byte root node and count 0 poisons the heap.
         * Opt-in until the attract transition hang is fixed. */
        let empty = env_str("OTOMEDIUS_EMPTY_ROOT").unwrap_or_default();
        if !empty.is_empty() && !empty.starts_with('0') {
            let r = hle_create_frame(allocator, "hle_empty");
            if r != 0 { abi::mem_set_u32(pp_frame, r); }
        }
        ret(0);
        return;
    }
    let root = hle_create_frame(allocator, "p02_root");
    if root == 0 {
        eprintln!("d3dx9: HLE frame creation failed");
        ret(E_FAIL);
        return;
    }
    let mut first = 0u32;
    let mut prev = 0u32;
    let mut made = 0;
    for i in 0..4 {
        let name = format!("p02_node{i:02}");
        let f = hle_create_frame(allocator, &name);
        if f == 0 { break; }
        if first == 0 {
            first = f;
            abi::mem_set_u32(root.wrapping_add(0x4c), f);
        } else {
            abi::mem_set_u32(prev.wrapping_add(0x48), f);
        }
        prev = f;
        made += 1;
        if i == 2 { abi::mem_set_u32(f.wrapping_add(0x44), hle_container().wrapping_add(4)); }
    }
    abi::mem_set_u32(pp_frame, root);
    if abi::verbose() != 0 {
        eprintln!("d3dx9: HLE hierarchy root={root:08x} frames={} allocator_count={} (mesh on node 3 and 68)",
                  made + 1, abi::mem_u32(allocator.wrapping_add(4)));
    }
    ret(0);
}

fn hle_destroy_frame(allocator: u32, frame: u32) {
    if frame == 0 { return; }
    hle_destroy_frame(allocator, abi::mem_u32(frame.wrapping_add(0x4c)));
    hle_destroy_frame(allocator, abi::mem_u32(frame.wrapping_add(0x48)));
    let vt = if allocator != 0 { abi::mem_u32(allocator) } else { 0 };
    let destroy = if vt != 0 { abi::mem_u32(vt.wrapping_add(8)) } else { 0 };
    if destroy != 0 { abi::call_stdcall(destroy, &[allocator, frame]); }
}

pub(crate) fn k_frame_destroy() {
    hle_destroy_frame(arg(1), arg(0));
    ret(0);
}
pub(crate) fn k_frame_find() { ret(0); }
