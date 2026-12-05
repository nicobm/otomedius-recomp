//! Exported ABI thunks and import table for the Rust kernel32 port.

use crate::abi::ImportDef;
use crate::kernel32::*;

macro_rules! thunk {
    ($name:ident => $f:path) => { pub(crate) extern "C" fn $name() { $f() } };
}

thunk!(t_getlocaleinfoa => k_get_locale_info_a);
thunk!(t_getstringtypew => k_get_string_type_w);
thunk!(t_getstringtypea => k_get_string_type_a);
thunk!(t_lcmapstringw => k_lc_map_string_w);
thunk!(t_lcmapstringa => k_lc_map_string_a);
thunk!(t_getsystemtimeasfiletime => k_get_system_time_as_file_time);
thunk!(t_getcurrentprocessid => k_get_current_process_id);
thunk!(t_getenvironmentstringsw => k_get_environment_strings_w);
thunk!(t_freeenvironmentstringsw => k_free_environment_strings_w);
thunk!(t_getenvironmentstrings => k_get_environment_strings);
thunk!(t_freeenvironmentstringsa => k_free_environment_strings);
thunk!(t_raiseexception => k_raise_exception);
thunk!(t_getmodulefilenamea => k_get_module_file_name_a);
thunk!(t_exitprocess => k_exit_process);
thunk!(t_heaprealloc => k_heap_re_alloc);
thunk!(t_heapcreate => k_heap_create);
thunk!(t_queryperformancecounter => k_query_performance_counter);
thunk!(t_heapdestroy => k_heap_destroy);
thunk!(t_getdrivetypea => k_get_drive_type_a);
thunk!(t_getconsolemode => k_get_console_mode);
thunk!(t_getconsolecp => k_get_console_cp);
thunk!(t_setstdhandle => k_set_std_handle);
thunk!(t_getstdhandle => k_get_std_handle);
thunk!(t_sethandlecount => k_set_handle_count);
thunk!(t_setfilepointer => k_set_file_pointer);
thunk!(t_setlasterror => k_set_last_error);
thunk!(t_tlsfree => k_tls_free);
thunk!(t_tlssetvalue => k_tls_set_value);
thunk!(t_tlsalloc => k_tls_alloc);
thunk!(t_tlsgetvalue => k_tls_get_value);
thunk!(t_isvalidcodepage => k_is_valid_code_page);
thunk!(t_getoemcp => k_get_oemcp);
thunk!(t_getacp => k_get_acp);
thunk!(t_getcpinfo => k_get_cp_info);
thunk!(t_gettimezoneinformation => k_get_time_zone_information);
thunk!(t_widechartomultibyte => k_wide_char_to_multi_byte);
thunk!(t_rtlunwind => k_rtl_unwind);
thunk!(t_getstartupinfoa => k_get_startup_info_a);
thunk!(t_getprocessheap => k_get_process_heap);
thunk!(t_getcommandlinea => k_get_command_line_a);
thunk!(t_exitthread => k_exit_thread);
thunk!(t_isdebuggerpresent => k_is_debugger_present);
thunk!(t_heapsize => k_heap_size);
thunk!(t_unhandledexceptionfilter => k_unhandled_exception_filter);
thunk!(t_terminateprocess => k_terminate_process);
thunk!(t_heapalloc => k_heap_alloc);
thunk!(t_heapfree => k_heap_free);
thunk!(t_getfullpathnamea => k_get_full_path_name_a);
thunk!(t_setendoffile => k_set_end_of_file);
thunk!(t_comparestringa => k_compare_string_a);
thunk!(t_comparestringw => k_compare_string_w);
thunk!(t_flushfilebuffers => k_flush_file_buffers);
thunk!(t_writeconsolea => k_write_file);
thunk!(t_getconsoleoutputcp => k_get_console_output_cp);
thunk!(t_writeconsolew => k_write_file);
thunk!(t_getcurrentdirectorya => k_get_current_directory_a);
thunk!(t_getfiletype => k_get_file_type);
thunk!(t_createthread => k_create_thread);
thunk!(t_getversionexa => k_get_version_ex_a);
thunk!(t_gettickcount => k_get_tick_count);
thunk!(t_getcurrentthread => k_get_current_thread);
thunk!(t_getthreadpriority => k_get_thread_priority);
thunk!(t_interlockedexchange => k_interlocked_exchange);
thunk!(t_getmodulehandlea => k_get_module_handle_a);
thunk!(t_getprocaddress => k_get_proc_address);
thunk!(t_loadlibrarya => k_load_library_a);
thunk!(t_freelibrary => k_free_library);
thunk!(t_virtualalloc => k_virtual_alloc);
thunk!(t_createsemaphorea => k_create_semaphore_a);
thunk!(t_getcurrentprocess => k_get_current_process);
thunk!(t_duplicatehandle => k_duplicate_handle);
thunk!(t_virtualfree => k_virtual_free);
thunk!(t_getsysteminfo => k_get_system_info);
thunk!(t_releasesemaphore => k_release_semaphore);
thunk!(t_interlockeddecrement => k_interlocked_decrement);
thunk!(t_interlockedincrement => k_interlocked_increment);
thunk!(t_waitformultipleobjects => k_wait_for_multiple_objects);
thunk!(t_muldiv => k_mul_div);
thunk!(t_resetevent => k_reset_event);
thunk!(t_setevent => k_set_event);
thunk!(t_getcurrentthreadid => k_get_current_thread_id);
thunk!(t_createeventa => k_create_event_a);
thunk!(t_entercriticalsection => k_enter_critical_section);
thunk!(t_unmapviewoffile => k_unmap_view_of_file);
thunk!(t_deletecriticalsection => k_delete_critical_section);
thunk!(t_initializecriticalsection => k_initialize_critical_section);
thunk!(t_resumethread => k_resume_thread);
thunk!(t_setthreadpriority => k_set_thread_priority);
thunk!(t_leavecriticalsection => k_leave_critical_section);
thunk!(t_multibytetowidechar => k_multi_byte_to_wide_char);
thunk!(t_createdirectorya => k_create_directory_a);
thunk!(t_getoverlappedresult => k_get_overlapped_result);
thunk!(t_waitforsingleobject => k_wait_for_single_object);
thunk!(t_mapviewoffile => k_map_view_of_file);
thunk!(t_createfilemappinga => k_create_file_mapping_a);
thunk!(t_readfile => k_read_file);
thunk!(t_writefile => k_write_file);
thunk!(t_setenvironmentvariablea => k_set_environment_variable_a);
thunk!(t_getfilesize => k_get_file_size);
thunk!(t_createfilea => k_create_file_a);
thunk!(t_getlasterror => k_get_last_error);
thunk!(t_sleep => k_sleep);
thunk!(t_setunhandledexceptionfilter => k_set_unhandled_exception_filter);
thunk!(t_closehandle => k_close_handle);
thunk!(t_outputdebugstringa => k_output_debug_string_a);
thunk!(t_setthreadpriorityboost => k_set_thread_priority_impl);
thunk!(t_getenvironmentstringsa => k_get_environment_strings_a);

#[unsafe(no_mangle)]
pub static k32_imports: [ImportDef; 108] = [
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetLocaleInfoA".as_ptr(), func: Some(t_getlocaleinfoa), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetStringTypeW".as_ptr(), func: Some(t_getstringtypew), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetStringTypeA".as_ptr(), func: Some(t_getstringtypea), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"LCMapStringW".as_ptr(), func: Some(t_lcmapstringw), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"LCMapStringA".as_ptr(), func: Some(t_lcmapstringa), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetSystemTimeAsFileTime".as_ptr(), func: Some(t_getsystemtimeasfiletime), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCurrentProcessId".as_ptr(), func: Some(t_getcurrentprocessid), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetEnvironmentStringsW".as_ptr(), func: Some(t_getenvironmentstringsw), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"FreeEnvironmentStringsW".as_ptr(), func: Some(t_freeenvironmentstringsw), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetEnvironmentStrings".as_ptr(), func: Some(t_getenvironmentstrings), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"FreeEnvironmentStringsA".as_ptr(), func: Some(t_freeenvironmentstringsa), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"RaiseException".as_ptr(), func: Some(t_raiseexception), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetModuleFileNameA".as_ptr(), func: Some(t_getmodulefilenamea), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"ExitProcess".as_ptr(), func: Some(t_exitprocess), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"HeapReAlloc".as_ptr(), func: Some(t_heaprealloc), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"HeapCreate".as_ptr(), func: Some(t_heapcreate), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"QueryPerformanceCounter".as_ptr(), func: Some(t_queryperformancecounter), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"HeapDestroy".as_ptr(), func: Some(t_heapdestroy), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetDriveTypeA".as_ptr(), func: Some(t_getdrivetypea), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetConsoleMode".as_ptr(), func: Some(t_getconsolemode), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetConsoleCP".as_ptr(), func: Some(t_getconsolecp), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetStdHandle".as_ptr(), func: Some(t_setstdhandle), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetStdHandle".as_ptr(), func: Some(t_getstdhandle), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetHandleCount".as_ptr(), func: Some(t_sethandlecount), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetFilePointer".as_ptr(), func: Some(t_setfilepointer), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetLastError".as_ptr(), func: Some(t_setlasterror), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"TlsFree".as_ptr(), func: Some(t_tlsfree), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"TlsSetValue".as_ptr(), func: Some(t_tlssetvalue), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"TlsAlloc".as_ptr(), func: Some(t_tlsalloc), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"TlsGetValue".as_ptr(), func: Some(t_tlsgetvalue), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"IsValidCodePage".as_ptr(), func: Some(t_isvalidcodepage), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetOEMCP".as_ptr(), func: Some(t_getoemcp), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetACP".as_ptr(), func: Some(t_getacp), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCPInfo".as_ptr(), func: Some(t_getcpinfo), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetTimeZoneInformation".as_ptr(), func: Some(t_gettimezoneinformation), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"WideCharToMultiByte".as_ptr(), func: Some(t_widechartomultibyte), nargs: 8 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"RtlUnwind".as_ptr(), func: Some(t_rtlunwind), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetStartupInfoA".as_ptr(), func: Some(t_getstartupinfoa), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetProcessHeap".as_ptr(), func: Some(t_getprocessheap), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCommandLineA".as_ptr(), func: Some(t_getcommandlinea), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"ExitThread".as_ptr(), func: Some(t_exitthread), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"IsDebuggerPresent".as_ptr(), func: Some(t_isdebuggerpresent), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"HeapSize".as_ptr(), func: Some(t_heapsize), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"UnhandledExceptionFilter".as_ptr(), func: Some(t_unhandledexceptionfilter), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"TerminateProcess".as_ptr(), func: Some(t_terminateprocess), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"HeapAlloc".as_ptr(), func: Some(t_heapalloc), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"HeapFree".as_ptr(), func: Some(t_heapfree), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetFullPathNameA".as_ptr(), func: Some(t_getfullpathnamea), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetEndOfFile".as_ptr(), func: Some(t_setendoffile), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CompareStringA".as_ptr(), func: Some(t_comparestringa), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CompareStringW".as_ptr(), func: Some(t_comparestringw), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"FlushFileBuffers".as_ptr(), func: Some(t_flushfilebuffers), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"WriteConsoleA".as_ptr(), func: Some(t_writeconsolea), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetConsoleOutputCP".as_ptr(), func: Some(t_getconsoleoutputcp), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"WriteConsoleW".as_ptr(), func: Some(t_writeconsolew), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCurrentDirectoryA".as_ptr(), func: Some(t_getcurrentdirectorya), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetFileType".as_ptr(), func: Some(t_getfiletype), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CreateThread".as_ptr(), func: Some(t_createthread), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetVersionExA".as_ptr(), func: Some(t_getversionexa), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetTickCount".as_ptr(), func: Some(t_gettickcount), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCurrentThread".as_ptr(), func: Some(t_getcurrentthread), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetThreadPriority".as_ptr(), func: Some(t_getthreadpriority), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"InterlockedExchange".as_ptr(), func: Some(t_interlockedexchange), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetModuleHandleA".as_ptr(), func: Some(t_getmodulehandlea), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetProcAddress".as_ptr(), func: Some(t_getprocaddress), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"LoadLibraryA".as_ptr(), func: Some(t_loadlibrarya), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"FreeLibrary".as_ptr(), func: Some(t_freelibrary), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"VirtualAlloc".as_ptr(), func: Some(t_virtualalloc), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CreateSemaphoreA".as_ptr(), func: Some(t_createsemaphorea), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCurrentProcess".as_ptr(), func: Some(t_getcurrentprocess), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"DuplicateHandle".as_ptr(), func: Some(t_duplicatehandle), nargs: 7 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"VirtualFree".as_ptr(), func: Some(t_virtualfree), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetSystemInfo".as_ptr(), func: Some(t_getsysteminfo), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"ReleaseSemaphore".as_ptr(), func: Some(t_releasesemaphore), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"InterlockedDecrement".as_ptr(), func: Some(t_interlockeddecrement), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"InterlockedIncrement".as_ptr(), func: Some(t_interlockedincrement), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"WaitForMultipleObjects".as_ptr(), func: Some(t_waitformultipleobjects), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"MulDiv".as_ptr(), func: Some(t_muldiv), nargs: 3 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"ResetEvent".as_ptr(), func: Some(t_resetevent), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetEvent".as_ptr(), func: Some(t_setevent), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetCurrentThreadId".as_ptr(), func: Some(t_getcurrentthreadid), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CreateEventA".as_ptr(), func: Some(t_createeventa), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"EnterCriticalSection".as_ptr(), func: Some(t_entercriticalsection), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"UnmapViewOfFile".as_ptr(), func: Some(t_unmapviewoffile), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"DeleteCriticalSection".as_ptr(), func: Some(t_deletecriticalsection), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"InitializeCriticalSection".as_ptr(), func: Some(t_initializecriticalsection), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"ResumeThread".as_ptr(), func: Some(t_resumethread), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetThreadPriority".as_ptr(), func: Some(t_setthreadpriority), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"LeaveCriticalSection".as_ptr(), func: Some(t_leavecriticalsection), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"MultiByteToWideChar".as_ptr(), func: Some(t_multibytetowidechar), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CreateDirectoryA".as_ptr(), func: Some(t_createdirectorya), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetOverlappedResult".as_ptr(), func: Some(t_getoverlappedresult), nargs: 4 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"WaitForSingleObject".as_ptr(), func: Some(t_waitforsingleobject), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"MapViewOfFile".as_ptr(), func: Some(t_mapviewoffile), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CreateFileMappingA".as_ptr(), func: Some(t_createfilemappinga), nargs: 6 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"ReadFile".as_ptr(), func: Some(t_readfile), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"WriteFile".as_ptr(), func: Some(t_writefile), nargs: 5 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetEnvironmentVariableA".as_ptr(), func: Some(t_setenvironmentvariablea), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetFileSize".as_ptr(), func: Some(t_getfilesize), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CreateFileA".as_ptr(), func: Some(t_createfilea), nargs: 7 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetLastError".as_ptr(), func: Some(t_getlasterror), nargs: 0 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"Sleep".as_ptr(), func: Some(t_sleep), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetUnhandledExceptionFilter".as_ptr(), func: Some(t_setunhandledexceptionfilter), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"CloseHandle".as_ptr(), func: Some(t_closehandle), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"OutputDebugStringA".as_ptr(), func: Some(t_outputdebugstringa), nargs: 1 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"SetThreadPriorityBoost".as_ptr(), func: Some(t_setthreadpriorityboost), nargs: 2 },
    ImportDef { dll: c"kernel32.dll".as_ptr(), name: c"GetEnvironmentStringsA".as_ptr(), func: Some(t_getenvironmentstringsa), nargs: 0 },
    ImportDef { dll: std::ptr::null(), name: std::ptr::null(), func: None, nargs: 0 },
];
