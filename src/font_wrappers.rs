//! `extern "C"` callbacks for FreeType's outline decomposer.
//!
//! FreeType calls these while walking a glyph outline; the opaque user pointer
//! is a `crate::font::Contour` that accumulates the GDI-style outline buffer.

use crate::abi::{self, FtConic, FtCubic, FtLine, FtMove, FtVector};
use crate::font::Contour;
use std::ffi::c_void;

unsafe extern "C" fn move_to(v: *const FtVector, user: *mut c_void) -> i32 {
    if v.is_null() || user.is_null() { return 0; }
    unsafe {
        let p = &*v;
        let contour = &mut *(user as *mut Contour<'_>);
        contour.move_to(p.x, p.y);
    }
    0
}

unsafe extern "C" fn line_to(v: *const FtVector, user: *mut c_void) -> i32 {
    if v.is_null() || user.is_null() { return 0; }
    unsafe {
        let p = &*v;
        let contour = &mut *(user as *mut Contour<'_>);
        contour.line_to(p.x, p.y);
    }
    0
}

unsafe extern "C" fn conic_to(ctrl: *const FtVector, to: *const FtVector,
                              user: *mut c_void) -> i32 {
    if ctrl.is_null() || to.is_null() || user.is_null() { return 0; }
    unsafe {
        let c = &*ctrl;
        let t = &*to;
        let contour = &mut *(user as *mut Contour<'_>);
        contour.conic_to(c.x, c.y, t.x, t.y);
    }
    0
}

unsafe extern "C" fn cubic_to(c1: *const FtVector, c2: *const FtVector,
                              to: *const FtVector, user: *mut c_void) -> i32 {
    if c1.is_null() || c2.is_null() || to.is_null() || user.is_null() { return 0; }
    unsafe {
        let a = &*c1;
        let b = &*c2;
        let t = &*to;
        let contour = &mut *(user as *mut Contour<'_>);
        contour.cubic_to(a.x, a.y, b.x, b.y, t.x, t.y);
    }
    0
}

pub(crate) fn decompose(face: u64, contour: &mut Contour<'_>) -> bool {
    let user = contour as *mut Contour<'_> as *mut c_void;
    let move_cb: FtMove = Some(move_to);
    let line_cb: FtLine = Some(line_to);
    let conic_cb: FtConic = Some(conic_to);
    let cubic_cb: FtCubic = Some(cubic_to);
    unsafe { abi::ft_decompose(face, move_cb, line_cb, conic_cb, cubic_cb, user) }
}
