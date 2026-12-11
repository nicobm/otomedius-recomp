//! Exported ABI wrappers for D3D9 texture/buffer/surface/shader COM methods.

macro_rules! fwd {
    ($name:ident => $target:path) => {
        pub(crate) unsafe extern "C" fn $name() { $target() }
    };
}

fwd!(obj_ok => crate::d3d9_objects::obj_ok);
fwd!(obj_add_ref => crate::d3d9_objects::obj_add_ref);
fwd!(tex_level_count => crate::d3d9_objects::tex_level_count);
fwd!(tex_level_desc => crate::d3d9_objects::tex_level_desc);
fwd!(tex_surface_level => crate::d3d9_objects::tex_surface_level);
fwd!(tex_lock_rect => crate::d3d9_objects::tex_lock_rect);
fwd!(tex_unlock_rect => crate::d3d9_objects::tex_unlock_rect);
fwd!(buf_lock => crate::d3d9_objects::buf_lock);
fwd!(buf_desc => crate::d3d9_objects::buf_desc);
fwd!(surf_desc => crate::d3d9_objects::surf_desc);
fwd!(surf_lock => crate::d3d9_objects::surf_lock);
fwd!(surf_get_dc => crate::d3d9_objects::surf_get_dc);
fwd!(shader_function => crate::d3d9_objects::shader_function);

pub(crate) unsafe extern "C" fn obj_one() { crate::d3d9_objects::obj_one(); }
