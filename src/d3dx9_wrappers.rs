//! Exported ABI thunks and import table for the Rust D3DX9 helpers.
//!
//! Every game call arrives through `d3dx9_imports`; the 35 entries keep the
//! exact name and `nargs` of the original table because the dispatcher pops that many
//! stack words after each thunk.

use crate::abi::{self, ImportDef};
use crate::d3dx9;
use std::ffi::c_char;

macro_rules! thunk {
    ($name:ident => $f:path) => { pub(crate) extern "C" fn $name() { $f() } };
}

thunk!(t_dx_quaternionrotationmatrix => d3dx9::k_quaternion_rotation_matrix);
thunk!(t_dx_loadmeshhierarchyfromxinmemory => d3dx9::k_load_mesh_hierarchy);
thunk!(t_dx_framedestroy => d3dx9::k_frame_destroy);
thunk!(t_dx_createeffect => d3dx9::k_create_effect);
thunk!(t_dx_createeffectpool => d3dx9::k_create_effect_pool);
thunk!(t_dx_matrixrotationz => d3dx9::k_matrix_rotation_z);
thunk!(t_dx_matrixscaling => d3dx9::k_matrix_scaling);
thunk!(t_dx_getimageinfo => d3dx9::k_get_image_info);
thunk!(t_dx_createtexturefrommemex => d3dx9::k_create_texture_from_memory_ex);
thunk!(t_dx_matrixrotationx => d3dx9::k_matrix_rotation_x);
thunk!(t_dx_matrixrotationy => d3dx9::k_matrix_rotation_y);
thunk!(t_dx_matrixrotationaxis => d3dx9::k_matrix_rotation_axis);
thunk!(t_dx_matrixtranspose => d3dx9::k_matrix_transpose);
thunk!(t_dx_planetransform => d3dx9::k_plane_transform);
thunk!(t_dx_vec2hermite => d3dx9::k_vec2_hermite);
thunk!(t_dx_vec3transformnormalarray => d3dx9::k_vec3_transform_normal_array);
thunk!(t_dx_vec3transformarray => d3dx9::k_vec3_transform_array);
thunk!(t_dx_vec3transform => d3dx9::k_vec3_transform);
thunk!(t_dx_vec2normalize => d3dx9::k_vec2_normalize);
thunk!(t_dx_createtexture => d3dx9::k_create_texture);
thunk!(t_dx_quaternionrotationyawpitchroll => d3dx9::k_quaternion_rotation_yaw_pitch_roll);
thunk!(t_dx_framefind => d3dx9::k_frame_find);
thunk!(t_dx_matrixrotationyawpitchroll => d3dx9::k_matrix_rotation_yaw_pitch_roll);
thunk!(t_dx_matrixlookatlh => d3dx9::k_matrix_look_at_lh);
thunk!(t_dx_matrixperspectivefovlh => d3dx9::k_matrix_perspective_fov_lh);
thunk!(t_dx_vec3transformcoord => d3dx9::k_vec3_transform_coord);
thunk!(t_dx_createtexturefromfileexa => d3dx9::k_create_texture_from_file_ex_a);
thunk!(t_dx_quaternionslerp => d3dx9::k_quaternion_slerp);
thunk!(t_dx_matrixrotationquaternion => d3dx9::k_matrix_rotation_quaternion);
thunk!(t_dx_vec3transformnormal => d3dx9::k_vec3_transform_normal);
thunk!(t_dx_vec3normalize => d3dx9::k_vec3_normalize);
thunk!(t_dx_matrixtranslation => d3dx9::k_matrix_translation);
thunk!(t_dx_matrixmultiply => d3dx9::k_matrix_multiply);
thunk!(t_dx_matrixinverse => d3dx9::k_matrix_inverse);
thunk!(t_dx_matrixidentity => d3dx9::k_matrix_identity);

/* ID3DXEffect vtable methods (declaration order, 79 entries). */
thunk!(t_eff_queryinterface => d3dx9::k_eff_queryinterface);
thunk!(t_eff_addref => d3dx9::k_eff_addref);
thunk!(t_eff_release => d3dx9::k_eff_release);
thunk!(t_eff_ok => d3dx9::k_eff_ok);
thunk!(t_eff_generic => d3dx9::k_eff_generic);
thunk!(t_eff_zero_desc => d3dx9::k_eff_zero_desc);
thunk!(t_eff_desc2 => d3dx9::k_eff_desc2);
thunk!(t_eff_get_handle => d3dx9::k_eff_get_handle);
thunk!(t_eff_get_param_by_name => d3dx9::k_eff_get_param_by_name);
thunk!(t_eff_set_texture => d3dx9::k_eff_set_texture);
thunk!(t_eff_get_texture => d3dx9::k_eff_get_texture);
thunk!(t_eff_set_matrix => d3dx9::k_eff_set_matrix);
thunk!(t_eff_get_matrix => d3dx9::k_eff_get_matrix);
thunk!(t_eff_get_value => d3dx9::k_eff_get_value);
thunk!(t_eff_get_pool => d3dx9::k_eff_get_pool);
thunk!(t_eff_set_technique => d3dx9::k_eff_set_technique);
thunk!(t_eff_current_technique => d3dx9::k_eff_current_technique);
thunk!(t_eff_validate => d3dx9::k_eff_validate);
thunk!(t_eff_is_used => d3dx9::k_eff_is_used);
thunk!(t_eff_begin => d3dx9::k_eff_begin);
thunk!(t_eff_get_device => d3dx9::k_eff_get_device);

/* HLE mesh container methods (thiscall: `this` arrives in ECX). */
thunk!(t_hle_mesh_qi => d3dx9::k_hle_mesh_qi);
thunk!(t_hle_mesh_addref => d3dx9::k_hle_mesh_addref);
thunk!(t_hle_mesh_release => d3dx9::k_hle_mesh_release);
thunk!(t_hle_mesh_draw_subset => d3dx9::k_hle_mesh_draw_subset);
thunk!(t_hle_mesh_destroy => d3dx9::k_hle_mesh_destroy);
thunk!(t_hle_mesh_draw => d3dx9::k_hle_mesh_draw);
thunk!(t_hle_mesh_init => d3dx9::k_hle_mesh_init);
thunk!(t_hle_mesh_attach => d3dx9::k_hle_mesh_attach);

/* Symbols the generated game code and render.rs link against. */
#[unsafe(no_mangle)]
pub extern "C" fn texture_name_lookup(tex: u32) -> *const c_char {
    d3dx9::texture_name_lookup_ptr(tex)
}

#[unsafe(no_mangle)]
pub extern "C" fn texture_by_name(name: *const c_char) -> u32 {
    if name.is_null() { return 0; }
    d3dx9::texture_by_name(&abi::read_cstr(name))
}

macro_rules! imp {
    ($name:literal, $func:ident, $nargs:literal) => {
        ImportDef {
            dll: b"d3dx9_32.dll\0".as_ptr() as *const c_char,
            name: concat!($name, "\0").as_ptr() as *const c_char,
            func: Some($func),
            nargs: $nargs,
        }
    };
}

#[unsafe(no_mangle)]
pub static d3dx9_imports: [ImportDef; 36] = [
    imp!("D3DXQuaternionRotationMatrix", t_dx_quaternionrotationmatrix, 2),
    imp!("D3DXLoadMeshHierarchyFromXInMemory", t_dx_loadmeshhierarchyfromxinmemory, 8),
    imp!("D3DXFrameDestroy", t_dx_framedestroy, 2),
    imp!("D3DXCreateEffect", t_dx_createeffect, 9),
    imp!("D3DXCreateEffectPool", t_dx_createeffectpool, 1),
    imp!("D3DXMatrixRotationZ", t_dx_matrixrotationz, 2),
    imp!("D3DXMatrixScaling", t_dx_matrixscaling, 4),
    imp!("D3DXGetImageInfoFromFileInMemory", t_dx_getimageinfo, 3),
    imp!("D3DXCreateTextureFromFileInMemoryEx", t_dx_createtexturefrommemex, 15),
    imp!("D3DXMatrixRotationX", t_dx_matrixrotationx, 2),
    imp!("D3DXMatrixRotationY", t_dx_matrixrotationy, 2),
    imp!("D3DXMatrixRotationAxis", t_dx_matrixrotationaxis, 3),
    imp!("D3DXMatrixTranspose", t_dx_matrixtranspose, 2),
    imp!("D3DXPlaneTransform", t_dx_planetransform, 3),
    imp!("D3DXVec2Hermite", t_dx_vec2hermite, 6),
    imp!("D3DXVec3TransformNormalArray", t_dx_vec3transformnormalarray, 6),
    imp!("D3DXVec3TransformArray", t_dx_vec3transformarray, 6),
    imp!("D3DXVec3Transform", t_dx_vec3transform, 3),
    imp!("D3DXVec2Normalize", t_dx_vec2normalize, 2),
    imp!("D3DXCreateTexture", t_dx_createtexture, 8),
    imp!("D3DXQuaternionRotationYawPitchRoll", t_dx_quaternionrotationyawpitchroll, 4),
    imp!("D3DXFrameFind", t_dx_framefind, 2),
    imp!("D3DXMatrixRotationYawPitchRoll", t_dx_matrixrotationyawpitchroll, 4),
    imp!("D3DXMatrixLookAtLH", t_dx_matrixlookatlh, 4),
    imp!("D3DXMatrixPerspectiveFovLH", t_dx_matrixperspectivefovlh, 5),
    imp!("D3DXVec3TransformCoord", t_dx_vec3transformcoord, 3),
    imp!("D3DXCreateTextureFromFileExA", t_dx_createtexturefromfileexa, 14),
    imp!("D3DXQuaternionSlerp", t_dx_quaternionslerp, 4),
    imp!("D3DXMatrixRotationQuaternion", t_dx_matrixrotationquaternion, 2),
    imp!("D3DXVec3TransformNormal", t_dx_vec3transformnormal, 3),
    imp!("D3DXVec3Normalize", t_dx_vec3normalize, 2),
    imp!("D3DXMatrixTranslation", t_dx_matrixtranslation, 4),
    imp!("D3DXMatrixMultiply", t_dx_matrixmultiply, 3),
    imp!("D3DXMatrixInverse", t_dx_matrixinverse, 3),
    imp!("D3DXMatrixIdentity", t_dx_matrixidentity, 1),
    ImportDef { dll: std::ptr::null(), name: std::ptr::null(), func: None, nargs: 0 },
];
