//! Native prompts used before the window opens and while a worker is waiting.
//! Tests and headless sessions never grant consent.
#[cfg(all(windows, not(test)))]
fn message_box(message: &str, flags: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    // SAFETY: both strings are NUL-terminated and outlive this synchronous call.
    unsafe {
        MessageBoxW(
            crate::Core::platform::recycle_owner().unwrap_or(std::ptr::null_mut()),
            text.as_ptr(),
            windows_sys::w!("SpaceClarity"),
            flags,
        )
    }
}

#[cfg(all(windows, not(test)))]
fn affirmative(message: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNOCANCEL,
    };
    // Only an explicit Yes grants permission. No is the default.
    message_box(
        message,
        MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND,
    ) == IDYES
}

#[cfg(any(not(windows), test))]
fn affirmative(_: &str) -> bool {
    false
}

/// The cleanup engine supplies the validated path and size for this item alone.
pub(crate) fn confirm_oversized(message: &str) -> bool {
    affirmative(message)
}

#[cfg(windows)]
pub(crate) fn confirm_admin(path: &std::path::Path) -> bool {
    let Some(name) = path.to_str() else {
        return false;
    };
    let question = crate::Core::localise::t(
        "Run this installer as an administrator? Only continue if you trust this file.",
    );
    affirmative(&format!("{question}\n\n{name}"))
}

/// A failed prompt preserves the original token-query error.
#[cfg(all(windows, not(test)))]
pub(crate) fn retry_startup(error: &std::io::Error) -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDRETRY, MB_ICONWARNING, MB_RETRYCANCEL};
    let choice = message_box(&error.to_string(), MB_RETRYCANCEL | MB_ICONWARNING);
    (choice != 0).then_some(choice == IDRETRY)
}

#[cfg(all(windows, test))]
pub(crate) fn retry_startup(_: &std::io::Error) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_prompts_cannot_authorise_an_action() {
        assert!(!confirm_oversized("Test item"));
        #[cfg(windows)]
        {
            assert!(!confirm_admin(std::path::Path::new(r"D:\Test\app.exe")));
            assert_eq!(retry_startup(&std::io::Error::other("test")), None);
        }
    }
}
