//! Whether a service starts with Windows or only when a program needs it.
use super::wide;
use std::{io, ptr::null};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, OpenSCManagerW, OpenServiceW,
    SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG,
    SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DEMAND_START,
    SERVICE_NO_CHANGE,
};

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and belongs to this value alone.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

fn opened(handle: SC_HANDLE) -> io::Result<Handle> {
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(Handle(handle))
    }
}

/// When a service starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    WithWindows,
    /// With Windows, but after the others.
    Delayed,
    /// Only when a program needs it.
    Manual,
}

/// Change when a service starts. It isn't stopped or started now. Only an
/// administrator can do that.
pub(crate) fn turn(name: &str, start: Start) -> io::Result<()> {
    // SAFETY: every text ends with a zero, and the handles are closed after use.
    unsafe {
        let manager = opened(OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT))?;
        let service = opened(OpenServiceW(
            manager.0,
            wide(name).as_ptr(),
            SERVICE_CHANGE_CONFIG,
        ))?;
        let kind = match start {
            Start::WithWindows | Start::Delayed => SERVICE_AUTO_START,
            Start::Manual => SERVICE_DEMAND_START,
        };
        if ChangeServiceConfigW(
            service.0,
            SERVICE_NO_CHANGE,
            kind,
            SERVICE_NO_CHANGE,
            null(),
            null(),
            std::ptr::null_mut(),
            null(),
            null(),
            null(),
            null(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let delay = SERVICE_DELAYED_AUTO_START_INFO {
            fDelayedAutostart: 1,
        };
        let which = SERVICE_CONFIG_DELAYED_AUTO_START_INFO;
        if start == Start::Delayed
            && ChangeServiceConfig2W(service.0, which, (&raw const delay).cast()) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
