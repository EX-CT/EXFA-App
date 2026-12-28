//! GPUI does not tell Windows that a field lost the focus in the middle of a composition. The input method then goes on
//! with the unfinished letters in the next field ("ni" left in one, "拟裂谷" typed into the other).
use gpui_kit::Window;

#[cfg(windows)]
pub fn cancel_composition(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;

    #[link(name = "imm32")]
    unsafe extern "system" {
        fn ImmGetContext(window: *mut c_void) -> *mut c_void;
        fn ImmReleaseContext(window: *mut c_void, context: *mut c_void) -> i32;
        fn ImmNotifyIME(context: *mut c_void, action: u32, index: u32, value: u32) -> i32;
    }
    const NI_COMPOSITIONSTR: u32 = 0x15;
    const CPS_CANCEL: u32 = 4;

    let Ok(RawWindowHandle::Win32(handle)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return };
    let window = handle.hwnd.get() as *mut c_void;
    // SAFETY: the window is alive while it is borrowed, and the context is released before this returns.
    unsafe {
        let context = ImmGetContext(window);
        if !context.is_null() {
            ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
            ImmReleaseContext(window, context);
        }
    }
}

#[cfg(not(windows))]
pub fn cancel_composition(_: &Window) {}
