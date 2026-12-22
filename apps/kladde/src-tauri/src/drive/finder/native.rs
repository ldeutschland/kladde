use std::path::PathBuf;

#[cfg(target_os = "macos")]
mod mac {
    use super::super::server;
    use std::{
        ffi::{CString, c_char, c_void},
        path::PathBuf,
        ptr,
    };

    use tokio::sync::oneshot;
    use uuid::Uuid;

    const MAX_PATH_BYTES: usize = 1024;

    const MAX_REQUEST_BYTES: usize = 64 * 1024;

    type Done = extern "C" fn(*mut c_void, bool);

    type Ask = extern "C" fn(*const u8, usize, *mut c_void);

    unsafe extern "C" {
        fn kladde_finder_group_folder(buffer: *mut u8, capacity: usize) -> usize;

        fn kladde_finder_installed() -> bool;

        fn kladde_finder_open_link(ask: Ask);

        fn kladde_finder_close_link();

        fn kladde_finder_answer(waiting: *mut c_void, bytes: *const u8, count: usize);

        fn kladde_finder_set_domain(enabled: bool, context: *mut c_void, done: Done);

        fn kladde_finder_allowed(context: *mut c_void, done: Done);

        fn kladde_finder_evict(item: *const c_char, context: *mut c_void, done: Done);

        fn kladde_finder_open_settings();

        fn kladde_finder_signal();

        fn kladde_finder_retry();

        fn kladde_finder_reconnect();

        fn kladde_finder_disconnect(reason: *const c_char);

        fn kladde_finder_reveal();
    }

    pub fn group_folder() -> Option<PathBuf> {
        if !unsafe { kladde_finder_installed() } {
            return None;
        }

        let mut buffer = [0_u8; MAX_PATH_BYTES];
        let written = unsafe { kladde_finder_group_folder(buffer.as_mut_ptr(), buffer.len()) };
        let text = std::str::from_utf8(buffer.get(..written)?).ok()?;

        (!text.is_empty()).then(|| PathBuf::from(text))
    }

    struct Waiting(*mut c_void);

    unsafe impl Send for Waiting {}

    impl Waiting {
        fn finish(mut self, reply: &[u8]) {
            let waiting = std::mem::replace(&mut self.0, ptr::null_mut());

            unsafe { kladde_finder_answer(waiting, reply.as_ptr(), reply.len()) };
        }
    }

    impl Drop for Waiting {
        fn drop(&mut self) {
            unsafe { kladde_finder_answer(self.0, ptr::null(), 0) };
        }
    }

    extern "C" fn asked(bytes: *const u8, count: usize, waiting: *mut c_void) {
        let waiting = Waiting(waiting);

        if bytes.is_null() || count > MAX_REQUEST_BYTES {
            return;
        }

        let request = unsafe { std::slice::from_raw_parts(bytes, count) }.to_vec();

        tauri::async_runtime::spawn(async move {
            let reply = server::answer(&request).await;

            waiting.finish(&reply);
        });
    }

    pub fn open_link() {
        unsafe { kladde_finder_open_link(asked) };
    }

    pub fn close_link() {
        unsafe { kladde_finder_close_link() };
    }

    extern "C" fn settled(context: *mut c_void, done: bool) {
        let waiting = unsafe { Box::from_raw(context.cast::<oneshot::Sender<bool>>()) };
        let _ = waiting.send(done);
    }

    async fn answered(ask: impl FnOnce(*mut c_void)) -> bool {
        let (send, receive) = oneshot::channel();

        ask(Box::into_raw(Box::new(send)).cast::<c_void>());

        receive.await.unwrap_or(false)
    }

    pub async fn set_domain(enabled: bool) -> bool {
        answered(|context| unsafe { kladde_finder_set_domain(enabled, context, settled) }).await
    }

    pub async fn allowed() -> bool {
        answered(|context| unsafe { kladde_finder_allowed(context, settled) }).await
    }

    pub async fn evict(item: Uuid) -> bool {
        let Ok(name) = CString::new(item.to_string()) else {
            return false;
        };

        answered(|context| unsafe { kladde_finder_evict(name.as_ptr(), context, settled) }).await
    }

    pub fn open_settings() {
        unsafe { kladde_finder_open_settings() };
    }

    pub fn signal() {
        unsafe { kladde_finder_signal() };
    }

    pub fn retry() {
        unsafe { kladde_finder_retry() };
    }

    pub fn reconnect() {
        unsafe { kladde_finder_reconnect() };
    }

    pub fn disconnect(reason: &str) {
        let Ok(reason) = CString::new(reason) else {
            return;
        };

        unsafe { kladde_finder_disconnect(reason.as_ptr()) };
    }

    pub fn reveal() {
        unsafe { kladde_finder_reveal() };
    }
}

#[cfg(target_os = "macos")]
pub use mac::{
    allowed, close_link, disconnect, evict, open_link, open_settings, reconnect, retry, reveal,
    set_domain, signal,
};

#[cfg(target_os = "macos")]
pub fn group_folder() -> Option<PathBuf> {
    mac::group_folder()
}

#[cfg(not(target_os = "macos"))]
pub fn group_folder() -> Option<PathBuf> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn open_link() {}

#[cfg(not(target_os = "macos"))]
pub fn close_link() {}

#[cfg(not(target_os = "macos"))]
pub async fn set_domain(_: bool) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub async fn allowed() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub async fn evict(_: uuid::Uuid) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn open_settings() {}

#[cfg(not(target_os = "macos"))]
pub fn signal() {}

#[cfg(not(target_os = "macos"))]
pub fn retry() {}

#[cfg(not(target_os = "macos"))]
pub fn reconnect() {}

#[cfg(not(target_os = "macos"))]
pub fn disconnect(_: &str) {}

#[cfg(not(target_os = "macos"))]
pub fn reveal() {}
