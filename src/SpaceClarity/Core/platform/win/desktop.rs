//! Ask the interactive desktop's existing Explorer to run a shell association.
//! Never start another explorer.exe with our elevated token or pass a path
//! through an Explorer command line.
use super::{Handle, process_elevated};
use std::io;
use windows::{
    Win32::{
        System::{
            Com::{
                CLSCTX_ENABLE_CLOAKING, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
                CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
            },
            Variant::VARIANT,
        },
        UI::Shell::{
            IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
            SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
        },
    },
    core::{BSTR, Interface},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // Balanced for both S_OK and S_FALSE, after dropping the COM interfaces.
        unsafe { CoUninitialize() };
    }
}

/// Run a step that Windows may need COM for, whether this thread already uses
/// it or not.
pub(super) fn with_com<T>(step: impl FnOnce() -> T) -> T {
    // A thread that uses COM in another way can take the step as it is.
    let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let _apartment = started.then_some(Apartment);
    step()
}

fn dispatch(target: &[u16], args: &[u16]) -> windows::core::Result<()> {
    // The shell item is a separate BSTR. Even a root such as C:\ has no
    // trailing-backslash quoting ambiguity. The slice excludes its terminator.
    let item = BSTR::from_wide(target);
    let empty = VARIANT::default();
    let given = if args.is_empty() {
        VARIANT::default()
    } else {
        VARIANT::from(BSTR::from_wide(args))
    };
    let verb = VARIANT::from("open");
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apt = Apartment;
        let windows: IShellWindows = CoCreateInstance(
            &ShellWindows,
            None,
            CLSCTX_LOCAL_SERVER | CLSCTX_ENABLE_CLOAKING,
        )?;
        let mut hwnd = 0;
        let desktop =
            windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let provider: IServiceProvider = desktop.cast()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let folder: IShellFolderViewDual = background.cast()?;
        let shell: IShellDispatch2 = folder.Application()?.cast()?;
        // The desktop may have been restarted while resolving the COM proxy.
        // Verify the server's window and token before handing off the target.
        let window = hwnd as isize as HWND;
        let mut pid = 0;
        if window.is_null()
            || window != GetShellWindow()
            || GetWindowThreadProcessId(window, &mut pid) == 0
            || pid == 0
        {
            return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        let process = Handle(process);
        if !matches!(process_elevated(process.0), Ok(false)) {
            return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
        }
        shell.ShellExecute(&item, &given, &empty, &verb, &empty)
    }
}

pub(super) fn open(target: &[u16], args: &[u16]) -> io::Result<()> {
    dispatch(target, args).map_err(|e| io::Error::other(format!(
        "Could not open through the standard Windows desktop. Start Explorer or reopen SpaceClarity without administrator privileges. {e}"
    )))
}
