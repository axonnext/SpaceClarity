// SPDX-License-Identifier: GPL-3.0-only
//! Ask the desktop's Explorer to open the verified program. Setup may be
//! running as a different administrator. Never start the program from Setup.

use std::{
    ffi::{OsStr, c_void},
    io::{Error, Result},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    path::Path,
    ptr::null_mut,
};

type Ptr = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetShellWindow() -> Ptr;
    fn GetWindowThreadProcessId(window: Ptr, id: *mut u32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
    fn GetTokenInformation(
        token: RawHandle,
        class: u32,
        data: Ptr,
        size: u32,
        used: *mut u32,
    ) -> i32;
}

fn shell_pid() -> Result<u32> {
    let mut pid = 0;
    // SAFETY: The output pointer is valid for the call.
    unsafe {
        let window = GetShellWindow();
        if window.is_null() || GetWindowThreadProcessId(window, &mut pid) == 0 || pid == 0 {
            return Err(Error::other("No interactive desktop"));
        }
    }
    Ok(pid)
}

fn standard_shell(pid: u32) -> Result<OwnedHandle> {
    // SAFETY: Take ownership once for each successful handle acquisition.
    // TOKEN_ELEVATION contains a single DWORD.
    unsafe {
        let process = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if process.is_null() {
            return Err(Error::last_os_error());
        }
        let process = OwnedHandle::from_raw_handle(process);
        let mut token = null_mut();
        if OpenProcessToken(process.as_raw_handle(), 8, &mut token) == 0 {
            // TOKEN_QUERY
            return Err(Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut elevated = 1u32;
        let mut used = 0;
        if GetTokenInformation(
            token.as_raw_handle(),
            20,
            (&raw mut elevated).cast(),
            4,
            &mut used,
        ) == 0
        {
            return Err(Error::last_os_error());
        }
        if used != 4 || elevated != 0 {
            return Err(Error::other("A standard desktop is required"));
        }
        Ok(process)
    }
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const fn guid(n: u128) -> Guid {
    Guid(
        (n >> 96) as u32,
        (n >> 80) as u16,
        (n >> 64) as u16,
        (n as u64).to_be_bytes(),
    )
}
const SHELL_WINDOWS: Guid = guid(0x9ba05972_f6a8_11cf_a442_00a0c90a8f39);
const IID_WINDOWS: Guid = guid(0x85cb6900_4d95_11cf_960c_0080c7f4ee85);
const IID_SERVICES: Guid = guid(0x6d5140c1_7436_11ce_8034_00aa006009fa);
const TOP_LEVEL_BROWSER: Guid = guid(0x4c96be40_915c_11cf_99d3_00aa004ae837);
const IID_BROWSER: Guid = guid(0x000214e2_0000_0000_c000_000000000046);
const IID_DISPATCH: Guid = guid(0x00020400_0000_0000_c000_000000000046);
const IID_FOLDER_VIEW: Guid = guid(0xe7a1af80_4d96_11cf_960c_0080c7f4ee85);
const IID_SHELL_DISPATCH_2: Guid = guid(0xa4c6892c_3ba9_11d2_9dea_00c04fb16162);

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Ptr, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Ptr,
        flags: u32,
        iid: *const Guid,
        out: *mut Ptr,
    ) -> i32;
    fn CoAllowSetForegroundWindow(object: Ptr, reserved: Ptr) -> i32;
}
#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SysAllocStringLen(data: *const u16, length: u32) -> *mut u16;
    fn SysFreeString(text: *mut u16);
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Constructed once per successful CoInitializeEx, on this thread.
        unsafe { CoUninitialize() }
    }
}

struct BStr(*mut u16);
impl BStr {
    fn new(value: &OsStr) -> Result<Self> {
        let wide: Vec<_> = value.encode_wide().collect();
        if wide.contains(&0) || wide.len() > u32::MAX as usize {
            return Err(Error::other("Invalid desktop path"));
        }
        // SAFETY: Automation copies exactly the specified number of UTF-16 units.
        let text = unsafe { SysAllocStringLen(wide.as_ptr(), wide.len() as u32) };
        if text.is_null() {
            Err(Error::other("BSTR allocation failed"))
        } else {
            Ok(Self(text))
        }
    }
}
impl Drop for BStr {
    fn drop(&mut self) {
        // SAFETY: This object owns the only allocation, the input VARIANTs borrow it.
        unsafe { SysFreeString(self.0) }
    }
}

// x64 VARIANT. Only VT_EMPTY, VT_I4 and borrowed VT_BSTR inputs are used.
#[repr(C)]
struct Variant(u16, [u16; 3], usize, usize);
const _: () = {
    assert!(size_of::<Guid>() == 16);
    assert!(size_of::<Variant>() == 24);
    assert!(std::mem::offset_of!(Variant, 2) == 8);
};

fn status(hr: i32) -> Result<()> {
    if hr < 0 {
        Err(Error::other(format!("Shell HRESULT {hr:#010x}")))
    } else {
        Ok(())
    }
}

// COM interface references returned by Windows own one Release each.
struct Interface(Ptr);
impl Interface {
    unsafe fn receive(call: impl FnOnce(*mut Ptr) -> i32) -> Result<Self> {
        let mut object = null_mut();
        status(call(&mut object))?;
        if object.is_null() {
            Err(Error::other("Desktop unavailable"))
        } else {
            Ok(Self(object))
        }
    }

    unsafe fn slot<T: Copy>(&self, index: usize) -> T {
        // SAFETY: Each call site must use the exact method signature and
        // zero-based slot of the requested Windows SDK interface.
        unsafe { *(*self.0.cast::<*const T>()).add(index) }
    }

    fn query(&self, iid: &Guid) -> Result<Self> {
        // SAFETY: Every interface starts with IUnknown::QueryInterface.
        unsafe {
            let query: unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> i32 = self.slot(0);
            Self::receive(|out| query(self.0, iid, out))
        }
    }
}
impl Drop for Interface {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release on the reference acquired in receive.
        unsafe {
            let release: unsafe extern "system" fn(Ptr) -> u32 = self.slot(2);
            release(self.0);
        }
    }
}

/// Called only after verifying the program folder and packaged files.
pub fn open(root: &Path) -> Result<()> {
    if !root.is_absolute() {
        return Err(Error::other("Expected an absolute program folder"));
    }
    let pid = shell_pid()?;
    let _shell_process = standard_shell(pid)?;
    let file = BStr::new(root.join("spaceclarity.exe").as_os_str())?;
    let folder = BStr::new(root.as_os_str())?;
    let verb = BStr::new(OsStr::new("open"))?;
    // SAFETY: Each interface comes from its own IID or the specified SDK
    // method. All references are released before leaving the STA. The BSTRs
    // outlive the ShellExecute call, including its by-value input VARIANTs.
    unsafe {
        status(CoInitializeEx(null_mut(), 2 | 4))?; // STA, disable OLE 1 DDE
        let _apartment = Apartment;
        let windows = Interface::receive(|out| {
            CoCreateInstance(&SHELL_WINDOWS, null_mut(), 4, &IID_WINDOWS, out)
        })?;
        // IShellWindows::FindWindowSW(CSIDL_DESKTOP, SWC_DESKTOP, SWFO_NEEDDISPATCH)
        let find: unsafe extern "system" fn(
            Ptr,
            *const Variant,
            *const Variant,
            i32,
            *mut i32,
            i32,
            *mut Ptr,
        ) -> i32 = windows.slot(15);
        let desktop = Variant(3, [0; 3], 0, 0);
        let empty = Variant(0, [0; 3], 0, 0);
        let mut hwnd = 0;
        let dispatch =
            Interface::receive(|out| find(windows.0, &desktop, &empty, 8, &mut hwnd, 1, out))?;
        let services = dispatch.query(&IID_SERVICES)?;
        // IServiceProvider::QueryService, IShellBrowser::QueryActiveShellView.
        let service: unsafe extern "system" fn(Ptr, *const Guid, *const Guid, *mut Ptr) -> i32 =
            services.slot(3);
        let browser =
            Interface::receive(|out| service(services.0, &TOP_LEVEL_BROWSER, &IID_BROWSER, out))?;
        let active: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32 = browser.slot(15);
        let view = Interface::receive(|out| active(browser.0, out))?;
        // IShellView::GetItemObject(SVGIO_BACKGROUND), IShellFolderViewDual::get_Application.
        let item: unsafe extern "system" fn(Ptr, u32, *const Guid, *mut Ptr) -> i32 = view.slot(15);
        let background = Interface::receive(|out| item(view.0, 0, &IID_DISPATCH, out))?;
        let dual = background.query(&IID_FOLDER_VIEW)?;
        let application: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32 = dual.slot(7);
        let app = Interface::receive(|out| application(dual.0, out))?;
        let shell = app.query(&IID_SHELL_DISPATCH_2)?;
        if shell_pid()? != pid {
            return Err(Error::other("The desktop changed during setup"));
        }
        let _ = CoAllowSetForegroundWindow(shell.0, null_mut());
        // IShellDispatch2::ShellExecute with no arguments and SW_SHOWNORMAL.
        let execute: unsafe extern "system" fn(
            Ptr,
            *mut u16,
            Variant,
            Variant,
            Variant,
            Variant,
        ) -> i32 = shell.slot(31);
        status(execute(
            shell.0,
            file.0,
            empty,
            Variant(8, [0; 3], folder.0 as usize, 0),
            Variant(8, [0; 3], verb.0 as usize, 0),
            Variant(3, [0; 3], 1, 0),
        ))
    }
}
