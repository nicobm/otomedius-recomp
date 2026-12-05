//! Exported ABI wrappers for the DirectSound COM methods.

    use crate::abi;
use crate::dsound;
    macro_rules! fwd {
        ($name:ident => $target:path) => {
            pub(crate) unsafe extern "C" fn $name() { $target() }
        };
    }
    fwd!(ds_query_interface => dsound::ds_query_interface);
    fwd!(ds_add_ref => dsound::add_ref);
    fwd!(ds_release => dsound::release);
    fwd!(ds_create_sound_buffer => dsound::create_sound_buffer);
    fwd!(ds_duplicate => dsound::duplicate_sound_buffer);
    fwd!(ds_get_speaker => dsound::get_speaker_config);
    fwd!(ds_verify => dsound::verify_certification);
    fwd!(b_get_current_position => dsound::get_current_position);
    fwd!(b_get_format => dsound::get_format);
    fwd!(b_get_volume => dsound::get_volume);
    fwd!(b_get_pan => dsound::get_pan);
    fwd!(b_get_frequency => dsound::get_frequency);
    fwd!(b_get_status => dsound::get_status);
    fwd!(b_lock => dsound::lock);
    fwd!(b_play => dsound::play);
    fwd!(b_set_current_position => dsound::set_current_position);
    fwd!(b_set_format => dsound::set_format);
    fwd!(b_set_volume => dsound::set_volume);
    fwd!(b_set_pan => dsound::set_pan);
    fwd!(b_set_frequency => dsound::set_frequency);
    fwd!(b_stop => dsound::stop);
    pub(crate) unsafe extern "C" fn ds_stub() { abi::ret32(0) }
    pub(crate) unsafe extern "C" fn ds_e_fail() { abi::ret32(0x8000_4005) }