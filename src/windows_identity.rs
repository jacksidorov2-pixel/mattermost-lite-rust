//! Per-user Start Menu shortcut with native Windows AppUserModelID for toast attribution.
pub const APP_ID: &str = "MattermostLite.NativeChat";

#[cfg(windows)]
pub fn register() -> anyhow::Result<()> {
    use anyhow::Context;
    use std::{env, os::windows::ffi::OsStrExt, path::PathBuf};
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    let appdata = env::var_os("APPDATA").context("Windows APPDATA is missing")?;
    let shortcut = PathBuf::from(appdata)
        .join("Microsoft").join("Windows").join("Start Menu").join("Programs")
        .join("Mattermost Lite.lnk");
    std::fs::create_dir_all(shortcut.parent().context("Invalid shortcut path")?)?;
    let exe = env::current_exe()?;
    let as_wide = |path: &std::path::Path| {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<_>>()
    };
    // Native COM only. No PowerShell invocation, script or elevation required.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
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
        let filename = as_wide(&shortcut);
        persistent.Save(PCWSTR(filename.as_ptr()), true)?;
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn register() -> anyhow::Result<()> { Ok(()) }
