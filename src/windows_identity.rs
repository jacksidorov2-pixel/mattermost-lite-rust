//! Per-user Start Menu shortcut with native Windows AppUserModelID for toast attribution.
pub const APP_ID: &str = "MattermostLite.NativeChat";

#[cfg(windows)]
pub fn register() -> anyhow::Result<()> {
    use anyhow::Context;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let app_id: Vec<u16> = APP_ID.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(app_id.as_ptr()))?; }
    let appdata = std::env::var_os("APPDATA").context("Windows APPDATA is missing")?;
    let shortcut = std::path::PathBuf::from(appdata)
        .join("Microsoft").join("Windows").join("Start Menu").join("Programs")
        .join("Mattermost Lite.lnk");
    create_shortcut(&shortcut)
}

#[cfg(windows)]
fn startup_shortcut() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context;
    let appdata = std::env::var_os("APPDATA").context("Windows APPDATA is missing")?;
    Ok(std::path::PathBuf::from(appdata)
        .join("Microsoft").join("Windows").join("Start Menu").join("Programs")
        .join("Startup").join("Mattermost Lite.lnk"))
}

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    startup_shortcut().is_ok_and(|path| path.is_file())
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> anyhow::Result<()> {
    let path = startup_shortcut()?;
    if enabled { create_shortcut(&path) } else {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(windows)]
fn create_shortcut(shortcut: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::{env, os::windows::ffi::OsStrExt};
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    std::fs::create_dir_all(shortcut.parent().context("Invalid shortcut path")?)?;
    let exe = env::current_exe()?;
    let as_wide = |path: &std::path::Path| {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<_>>()
    };
    // Native COM only. No PowerShell invocation, script or elevation required.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        struct ComGuard;
        impl Drop for ComGuard {
            fn drop(&mut self) { unsafe { CoUninitialize(); } }
        }
        let _com = ComGuard;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let path = as_wide(&exe);
        link.SetPath(PCWSTR(path.as_ptr()))?;
        if let Some(parent) = exe.parent() {
            let dir = as_wide(parent);
            link.SetWorkingDirectory(PCWSTR(dir.as_ptr()))?;
        }
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(APP_ID))?;
        store.Commit()?;
        let persistent: IPersistFile = link.cast()?;
        let filename = as_wide(shortcut);
        persistent.Save(PCWSTR(filename.as_ptr()), true)?;
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn register() -> anyhow::Result<()> { Ok(()) }

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool { false }
#[cfg(not(windows))]
pub fn set_autostart(_: bool) -> anyhow::Result<()> {
    anyhow::bail!("Автозапуск доступен только на Windows")
}
