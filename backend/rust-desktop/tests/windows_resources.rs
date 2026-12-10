#![cfg(windows)]

use std::{env, os::windows::ffi::OsStrExt, ptr, slice};

use serde_json::Value;
use windows_sys::Win32::{
    Foundation::FreeLibrary,
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::LibraryLoader::{
        FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LoadLibraryExW, LoadResource, LockResource,
        SizeofResource,
    },
};

#[test]
fn windows_executable_contains_the_original_release_identity() {
    let metadata: Value = serde_json::from_str(include_str!("../../../desktop.json")).unwrap();
    let name = metadata["name"].as_str().unwrap();
    let title = metadata["windows"]["displayName"].as_str().unwrap();
    let version = metadata["version"].as_str().unwrap();
    let identifier = metadata["identifier"].as_str().unwrap();
    let original_filename = format!("{name}.exe");
    let path = env::var_os("ZHISUAN_TEST_WINDOWS_EXECUTABLE")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_zhisuan-desktop").into());
    let path: Vec<_> = path.encode_wide().chain([0]).collect();
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut()) };
    assert!(size > 0);
    let mut info = vec![0_u32; (size as usize).div_ceil(4)];
    assert_ne!(
        unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) },
        0
    );
    for (field, expected) in [
        ("FileDescription", title),
        ("ProductName", title),
        ("FileVersion", version),
        ("ProductVersion", version),
        ("InternalName", original_filename.as_str()),
        ("OriginalFilename", original_filename.as_str()),
        ("MyGoIdentifier", identifier),
    ] {
        let key: Vec<_> = format!("\\StringFileInfo\\040904b0\\{field}")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut value = ptr::null_mut();
        let mut length = 0;
        assert_ne!(
            unsafe { VerQueryValueW(info.as_ptr().cast(), key.as_ptr(), &mut value, &mut length) },
            0,
            "{field}"
        );
        assert!(!value.is_null() && length > 0);
        let value = unsafe { slice::from_raw_parts(value.cast::<u16>(), length as usize - 1) };
        assert_eq!(String::from_utf16(value).unwrap(), expected, "{field}");
    }

    // Load resources without running the window or initializing WebView2.
    let manifest = unsafe {
        let module = LoadLibraryExW(path.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE);
        assert!(!module.is_null());
        let resource = FindResourceW(
            module,
            ptr::without_provenance(1),
            ptr::without_provenance(24),
        );
        assert!(!resource.is_null());
        let size = SizeofResource(module, resource);
        let data = LockResource(LoadResource(module, resource)).cast::<u8>();
        assert!(!data.is_null() && size > 0);
        let manifest =
            String::from_utf8(slice::from_raw_parts(data, size as usize).to_vec()).unwrap();
        FreeLibrary(module);
        manifest
    };
    assert!(manifest.contains(&format!("name=\"{identifier}\"")));
    assert!(manifest.contains("Microsoft.Windows.Common-Controls"));
    assert!(manifest.contains("8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a"));
    assert!(manifest.contains(">PerMonitorV2</dpiAwareness>"));
    assert!(manifest.contains(">UTF-8</activeCodePage>"));
}
