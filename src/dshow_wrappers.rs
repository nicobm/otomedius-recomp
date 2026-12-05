//! Exported ABI wrappers for the DirectShow COM methods.

macro_rules! fwd {
    ($name:ident => $target:path) => {
        pub(crate) unsafe extern "C" fn $name() { $target() }
    };
}

fwd!(ds_ok => crate::dshow::ret_ok);
fwd!(ds_ok_out1 => crate::dshow::ret_ok_out1);
fwd!(ds_fail => crate::dshow::ret_fail);
fwd!(ds_query_interface => crate::dshow::query_interface);
fwd!(ds_add_ref => crate::dshow::add_ref);
fwd!(ds_release => crate::dshow::release);
fwd!(fg_add_filter => crate::dshow::add_filter);
fwd!(gb_render => crate::dshow::render);
fwd!(gb_add_source => crate::dshow::add_source_filter);
fwd!(mc_run => crate::dshow::run);
fwd!(mc_pause => crate::dshow::pause);
fwd!(mc_stop => crate::dshow::stop);
fwd!(mc_get_state => crate::dshow::get_state);
fwd!(me_get_handle => crate::dshow::get_event_handle);
fwd!(me_get_event => crate::dshow::get_event);
fwd!(me_wait => crate::dshow::wait_for_completion);
fwd!(sk_notify => crate::dshow::sink_notify);
fwd!(mp_duration => crate::dshow::media_duration);
fwd!(mp_position => crate::dshow::media_position);
fwd!(mp_can_seek => crate::dshow::media_can_seek);
fwd!(filter_enum_pins => crate::dshow::filter_enum_pins);
fwd!(filter_find_pin => crate::dshow::filter_find_pin);
fwd!(filter_query_info => crate::dshow::filter_query_info);
fwd!(pin_connected_to => crate::dshow::pin_connected_to);
fwd!(pin_query_info => crate::dshow::pin_query_info);
fwd!(pin_query_direction => crate::dshow::pin_query_direction);
fwd!(pin_query_id => crate::dshow::pin_query_id);
