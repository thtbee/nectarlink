// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFStringCreateWithCString(alloc: *const c_void, c_str: *const c_char, encoding: u32) -> *const c_void;
    fn CFURLCreateWithString(
        allocator: *const c_void,
        url_string: *const c_void,
        base_url: *const c_void,
    ) -> *const c_void;
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        buffer: *const u8,
        buf_len: isize,
        is_directory: u8,
    ) -> *const c_void;
    fn CFDictionaryCreateMutable(
        allocator: *const c_void,
        capacity: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *mut c_void;
    fn CFDictionarySetValue(the_dict: *mut c_void, key: *const c_void, value: *const c_void);
    fn CFRelease(cf: *const c_void);
}

#[link(name = "NetFS", kind = "framework")]
unsafe extern "C" {
    fn NetFSMountURLSync(
        url: *const c_void,
        mountpath: *const c_void,
        user: *const c_void,
        passwd: *const c_void,
        open_options: *mut c_void,
        mount_options: *mut c_void,
        mountpoints: *mut *const c_void,
    ) -> i32;
}

fn cf_str(s: &str) -> Option<*const c_void> {
    let c = CString::new(s).ok()?;
    // SAFETY: `c` is a valid NUL-terminated UTF-8 string.
    let cf = unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8) };
    (!cf.is_null()).then_some(cf)
}

pub(super) fn netfs_mount_webdav(port: u16, mount_path: &Path, user: &str, pass: &str) -> Result<(), i32> {
    let url_str = cf_str(&format!("http://127.0.0.1:{port}/")).ok_or(-1)?;
    // SAFETY: `url_str` is a valid CFString.
    let url = unsafe { CFURLCreateWithString(std::ptr::null(), url_str, std::ptr::null()) };
    // SAFETY: `url_str` is no longer needed after creating `url`.
    unsafe { CFRelease(url_str) };
    if url.is_null() {
        return Err(-1);
    }

    let path_bytes = mount_path.as_os_str().as_encoded_bytes();
    // SAFETY: `path_bytes` is a valid POSIX path slice of length `path_bytes.len()`.
    let mount_url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            path_bytes.as_ptr(),
            path_bytes.len() as isize,
            1,
        )
    };
    if mount_url.is_null() {
        // SAFETY: `url` was created above.
        unsafe { CFRelease(url) };
        return Err(-1);
    }

    let Some(cf_user) = cf_str(user) else {
        // SAFETY: both CFURLs were created above.
        unsafe {
            CFRelease(mount_url);
            CFRelease(url);
        }
        return Err(-1);
    };
    let Some(cf_pass) = cf_str(pass) else {
        // SAFETY: all three CF objects were created above.
        unsafe {
            CFRelease(cf_user);
            CFRelease(mount_url);
            CFRelease(url);
        }
        return Err(-1);
    };

    // SAFETY: standard CFType dictionary callbacks.
    let open_opts = unsafe {
        CFDictionaryCreateMutable(
            std::ptr::null(),
            0,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        )
    };
    if !open_opts.is_null()
        && let Some(k) = cf_str("NoUserPreferences")
    {
        // SAFETY: `open_opts`, `k`, and `kCFBooleanTrue` are valid CF objects.
        unsafe {
            CFDictionarySetValue(open_opts, k, kCFBooleanTrue);
            CFRelease(k);
        }
    }

    // SAFETY: standard CFType dictionary callbacks.
    let mount_opts = unsafe {
        CFDictionaryCreateMutable(
            std::ptr::null(),
            0,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        )
    };
    if !mount_opts.is_null()
        && let Some(k) = cf_str("MountAtMountDir")
    {
        // SAFETY: `mount_opts`, `k`, and `kCFBooleanTrue` are valid CF objects.
        unsafe {
            CFDictionarySetValue(mount_opts, k, kCFBooleanTrue);
            CFRelease(k);
        }
    }

    let mut mountpoints: *const c_void = std::ptr::null();
    // SAFETY: all CF arguments are valid non-null (or nullable options) for `NetFSMountURLSync`.
    let rc = unsafe {
        NetFSMountURLSync(url, mount_url, cf_user, cf_pass, open_opts, mount_opts, &raw mut mountpoints)
    };

    // SAFETY: release all owned CF objects created in this function.
    unsafe {
        if !mountpoints.is_null() {
            CFRelease(mountpoints);
        }
        if !mount_opts.is_null() {
            CFRelease(mount_opts);
        }
        if !open_opts.is_null() {
            CFRelease(open_opts);
        }
        CFRelease(cf_pass);
        CFRelease(cf_user);
        CFRelease(mount_url);
        CFRelease(url);
    }

    if rc == 0 { Ok(()) } else { Err(rc) }
}

pub(super) fn generate_mount_credentials() -> (String, String) {
    let bytes: [u8; 32] = rand::random();
    let user = data_encoding::HEXLOWER.encode(&bytes[..16]);
    let pass = data_encoding::HEXLOWER.encode(&bytes[16..]);
    (user, pass)
}

pub(super) fn format_basic_auth(user: &str, pass: &str) -> String {
    let creds = format!("{user}:{pass}");
    format!("Basic {}", data_encoding::BASE64.encode(creds.as_bytes()))
}

fn is_mounted(mount_path: &Path) -> bool {
    let Ok(output) = Command::new("/sbin/mount").output() else {
        return false;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let target = format!(" on {} ", mount_path.to_string_lossy());
    text.lines().any(|line| line.contains(&target))
}

pub(super) fn clear_stale_mount(mount_path: &Path) {
    if is_mounted(mount_path) {
        unmount_path(mount_path);
    }
}

pub(super) fn unmount_path(mount_path: &Path) {
    let path_str = mount_path.to_string_lossy();
    let ok = Command::new("/sbin/umount")
        .arg(path_str.as_ref())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        let _ = Command::new("/sbin/umount")
            .args(["-f", path_str.as_ref()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
