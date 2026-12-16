// The Game Bar widget travels inside this exe (build.rs packs it). Installing it:
//   1. unpack it to %LOCALAPPDATA%\Programs\Crosshair\Widget.new
//   2. (PowerShell) close the running widget, swap the folder in, let Windows apps read it, add the C++
//      runtime package if this PC lacks it, and register the folder with Windows (Add-AppxPackage -Register).
// Registering an unsigned folder needs Developer Mode; Windows doesn't allow it otherwise.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

use windows_sys::Win32::System::Registry::*;

use crate::util::{from_wide, wide};

pub const PACKAGE_NAME: &str = "Crosshair.Widget";
/// The widget version packed in this exe ("" when built without it).
pub const PACKED_VERSION: &str = env!("WIDGET_VERSION");
static PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/widget.pack"));

pub fn packed() -> bool {
    !PACK.is_empty()
}

/// %LOCALAPPDATA%\Programs\Crosshair: where the widget is installed from.
fn programs_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("Crosshair")
}

/// The installed widget's version, if Windows has it registered for this user.
pub fn installed_version() -> Option<String> {
    let path = wide(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages");
    let prefix = format!("{PACKAGE_NAME}_").to_ascii_lowercase();
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut found = None;
        let mut i = 0;
        loop {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let rc = RegEnumKeyExW(key, i, buf.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if rc != 0 {
                break;
            }
            let name = from_wide(&buf[..len as usize]);
            if name.to_ascii_lowercase().starts_with(&prefix) {
                // Name_Version_Arch__PublisherId
                found = name.split('_').nth(1).map(str::to_string);
                break;
            }
            i += 1;
        }
        RegCloseKey(key);
        found
    }
}

/// Whether the installed widget is older than the one in this exe.
pub fn outdated(installed: &str) -> bool {
    let v = |s: &str| s.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    packed() && v(installed) < v(PACKED_VERSION)
}

/// Developer Mode (Settings > System > For developers), which registering the widget needs.
pub fn developer_mode() -> bool {
    let (k, v) = (wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock"), wide("AllowDevelopmentWithoutDevLicense"));
    let mut val = 0u32;
    let mut size = 4u32;
    let rc = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), v.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut val as *mut u32 as *mut _, &mut size) };
    rc == 0 && val == 1
}

/// Turns Developer Mode on, as Settings > System > For developers does: one admin prompt (reg.exe, elevated).
/// Only after the user has agreed in the app.
pub fn enable_developer_mode() -> Result<(), String> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let verb = wide("runas");
    let file = wide("reg.exe");
    let params = wide(r#"add "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock" /v AllowDevelopmentWithoutDevLicense /t REG_DWORD /d 1 /f"#);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = 0; // SW_HIDE
        if ShellExecuteExW(&mut info) == 0 {
            return Err(if GetLastError() == 1223 { "The admin prompt was declined, so Developer Mode is still off.".into() } else { "Couldn't ask Windows to turn on Developer Mode.".into() });
        }
        if !info.hProcess.is_null() {
            WaitForSingleObject(info.hProcess, INFINITE);
            CloseHandle(info.hProcess);
        }
    }
    if developer_mode() { Ok(()) } else { Err("Developer Mode is still off.".into()) }
}

fn unpack(to: &PathBuf) -> Result<(), String> {
    let raw = miniz_oxide::inflate::decompress_to_vec(PACK).map_err(|_| "The widget inside this app is damaged.".to_string())?;
    let bad = || "The widget inside this app is damaged.".to_string();
    let u32_at = |at: &mut usize| -> Result<usize, String> {
        let b = raw.get(*at..*at + 4).ok_or_else(bad)?;
        *at += 4;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let mut at = 0usize;
    let count = u32_at(&mut at)?;
    let mut files = Vec::with_capacity(count);
    for _ in 0..count {
        let n = u32_at(&mut at)?;
        let name = String::from_utf8_lossy(raw.get(at..at + n).ok_or_else(bad)?).to_string();
        at += n;
        let size = u32_at(&mut at)?;
        raw.get(at..at + size).ok_or_else(bad)?;
        files.push((name, at, size));
        at += size;
    }
    if to.exists() {
        std::fs::remove_dir_all(to).map_err(|e| format!("Couldn't clear {}: {e}", to.display()))?;
    }
    for (name, start, size) in files {
        let (dest, rel) = match name.strip_prefix("#deps\\") {
            Some(f) => (to.parent().unwrap().to_path_buf(), f.to_string()),
            None => (to.clone(), name),
        };
        let p = dest.join(rel.replace('\\', "/"));
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, &raw[start..start + size]).map_err(|e| format!("Couldn't write {}: {e}", p.display()))?;
    }
    Ok(())
}

fn powershell(script: &str) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .env("CROSSHAIR_PROGRAMS", programs_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Couldn't run PowerShell: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("At line") && !l.starts_with('+')).unwrap_or("unknown error");
    Err(line.to_string())
}

/// Unpacks and registers the widget. Slow (a few seconds): run it off the UI thread.
pub fn install() -> Result<(), String> {
    if !packed() {
        return Err("This copy of Crosshair R was built without the widget (build it with build.ps1).".into());
    }
    if !developer_mode() {
        return Err("Developer Mode is off.".into());
    }
    let staging = programs_dir().join("Widget.new");
    unpack(&staging)?;
    powershell(&format!(
        r#"$ErrorActionPreference = 'Stop'
$root = $env:CROSSHAIR_PROGRAMS; $dir = "$root\Widget"
Get-Process CrosshairWidget -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
if (Test-Path $dir) {{ Remove-Item $dir -Recurse -Force }}
Move-Item "$root\Widget.new" $dir
& icacls.exe $dir /grant "*S-1-15-2-1:(OI)(CI)RX" /T /Q | Out-Null
$dep = "$root\Microsoft.VCLibs.x64.14.00.appx"
if ((Test-Path $dep) -and -not (Get-AppxPackage Microsoft.VCLibs.140.00 | Where-Object Architecture -eq 'X64')) {{
    try {{ Add-AppxPackage -Path $dep }} catch {{ }}
}}
try {{ Add-AppxPackage -Register "$dir\AppxManifest.xml" -ForceApplicationShutdown }}
catch {{
    if ($_.Exception.Message -notmatch '0x80073CFB') {{ throw }}
    Get-AppxPackage {PACKAGE_NAME} | Remove-AppxPackage
    Add-AppxPackage -Register "$dir\AppxManifest.xml" -ForceApplicationShutdown
}}"#
    ))
}

/// Unregisters the widget and deletes its files.
pub fn uninstall() -> Result<(), String> {
    powershell(&format!(
        r#"$ErrorActionPreference = 'Stop'
Get-Process CrosshairWidget -ErrorAction SilentlyContinue | Stop-Process -Force
Get-AppxPackage {PACKAGE_NAME} | Remove-AppxPackage
$root = $env:CROSSHAIR_PROGRAMS
if (Test-Path $root) {{ Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue }}"#
    ))
}

pub fn open_developer_settings() {
    let _ = std::process::Command::new("explorer.exe").arg("ms-settings:developers").spawn();
}
