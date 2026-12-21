//! Makes Burrow a single exe.
//!
//! GNU builds of the WebView2 crate import five functions from Microsoft's small WebView2Loader.dll,
//! and Windows refuses to start an exe whose import DLL is missing. This module defines those five
//! functions itself, so the linker never adds the import. On first use it unpacks the embedded
//! loader into Burrow's own folder (%LOCALAPPDATA%\Burrow) and forwards each call to it.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::sys;

static LOADER_DLL: &[u8] = include_bytes!("../vendor/WebView2Loader.dll");
const E_FAIL: i32 = 0x8000_4005_u32 as i32;

fn module() -> HMODULE {
    static MODULE: OnceLock<usize> = OnceLock::new();
    *MODULE.get_or_init(|| {
        let dir = sys::app_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("WebView2Loader.dll");
        // Byte-for-byte check against the copy built into Burrow (not just the size), so a swapped or
        // damaged DLL is always replaced before Windows loads it.
        let same = std::fs::read(&path).is_ok_and(|bytes| bytes == LOADER_DLL);
        if !same {
            let _ = std::fs::remove_file(&path);
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, LOADER_DLL).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
        let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
        unsafe { LoadLibraryW(wide.as_ptr()) as usize }
    }) as HMODULE
}

/// Looks up `name` (NUL-terminated) in the unpacked loader.
fn proc(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    let m = module();
    if m.is_null() {
        return None;
    }
    unsafe { GetProcAddress(m, name.as_ptr()) }
}

macro_rules! forward {
    ($name:ident ( $($arg:ident : $ty:ty),* )) => {
        #[no_mangle]
        pub unsafe extern "system" fn $name($($arg: $ty),*) -> i32 {
            type F = unsafe extern "system" fn($($ty),*) -> i32;
            match proc(concat!(stringify!($name), "\0").as_bytes()) {
                Some(f) => std::mem::transmute::<_, F>(f)($($arg),*),
                None => E_FAIL,
            }
        }
    };
}

forward!(CreateCoreWebView2EnvironmentWithOptions(folder: *const u16, data: *const u16, options: *mut c_void, handler: *mut c_void));
forward!(CreateCoreWebView2Environment(handler: *mut c_void));
forward!(GetAvailableCoreWebView2BrowserVersionString(folder: *const u16, version: *mut *mut u16));
forward!(GetAvailableCoreWebView2BrowserVersionStringWithOptions(folder: *const u16, options: *mut c_void, version: *mut *mut u16));
forward!(CompareBrowserVersions(v1: *const u16, v2: *const u16, result: *mut i32));
