use std::path::Path;

#[cfg(any(target_os = "ios", target_os = "macos"))]
use std::ffi::{CString, c_char};

#[cfg(any(target_os = "ios", target_os = "macos"))]
unsafe extern "C" {
    fn kladde_exclude_from_backup(path: *const c_char) -> bool;

    fn kladde_available_space(path: *const c_char) -> i64;

    fn kladde_mime_type(extension: *const c_char, buffer: *mut u8, capacity: usize) -> usize;
}

const MAX_MEDIA_TYPE: usize = 128;

#[cfg(any(target_os = "ios", target_os = "macos"))]
fn c_path(path: &Path) -> Option<CString> {
    CString::new(path.to_str()?).ok()
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
pub fn exclude_from_backup(path: &Path) {
    if let Some(text) = c_path(path) {
        unsafe { kladde_exclude_from_backup(text.as_ptr()) };
    }
}

#[cfg(not(any(target_os = "ios", target_os = "macos")))]
pub fn exclude_from_backup(_: &Path) {}

#[cfg(any(target_os = "ios", target_os = "macos"))]
pub fn available_space(path: &Path) -> Option<u64> {
    let text = c_path(path)?;

    u64::try_from(unsafe { kladde_available_space(text.as_ptr()) }).ok()
}

#[cfg(not(any(target_os = "ios", target_os = "macos")))]
pub fn available_space(_: &Path) -> Option<u64> {
    None
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
pub fn media_type(extension: &str) -> Option<String> {
    let text = CString::new(extension).ok()?;
    let mut buffer = [0_u8; MAX_MEDIA_TYPE];
    let written = unsafe { kladde_mime_type(text.as_ptr(), buffer.as_mut_ptr(), buffer.len()) };

    if written == 0 {
        return None;
    }

    String::from_utf8(buffer.get(..written)?.to_vec()).ok()
}

#[cfg(not(any(target_os = "ios", target_os = "macos")))]
pub fn media_type(_: &str) -> Option<String> {
    None
}
