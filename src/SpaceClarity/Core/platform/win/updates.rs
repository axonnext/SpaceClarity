//! Read-only Windows Update Agent status. No update search or installation.
use std::io;
use windows::Win32::System::{
    Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UpdateAgent::{ISystemInformation, IUpdateInstaller, SystemInformation, UpdateInstaller},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // Balance both S_OK and S_FALSE after the interfaces have been released.
        unsafe { CoUninitialize() };
    }
}

fn query() -> windows::core::Result<bool> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let installer: IUpdateInstaller =
            CoCreateInstance(&UpdateInstaller, None, CLSCTX_INPROC_SERVER)?;
        if installer.IsBusy()?.as_bool() {
            return Ok(true);
        }
        let system: ISystemInformation =
            CoCreateInstance(&SystemInformation, None, CLSCTX_INPROC_SERVER)?;
        Ok(system.RebootRequired()?.as_bool())
    }
}

/// True if the update installer is busy or a restart is pending. This API
/// cannot establish download inactivity. Both update cache rules also require
/// a full day since creation and modification, checked again at removal.
/// An unknown state must never be treated as idle.
pub fn update_state() -> io::Result<bool> {
    query().map_err(|error| io::Error::other(format!("Could not check Windows Update. {error}")))
}
