#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub vk: u32,
}
#[derive(Clone, Debug)]
pub struct AppConfig {
    pub capture_hotkey: HotkeyBinding,
    pub pin_clipboard_hotkey: HotkeyBinding,
    pub auto_start_on_boot: bool,
    pub auto_copy_on_capture: bool,
    pub show_magnifier: bool,
    pub window_auto_snap: bool,
    pub theme_mode: i32,
    pub seed_accent: i32,
    pub glass_mode: i32,
    pub default_save_format: i32,
    pub default_stroke_size: i32,
    pub default_mosaic_size: i32,
    pub default_color_hex: u32,
}
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            capture_hotkey: HotkeyBinding {
                modifiers: 1,
                vk: 65,
            },
            pin_clipboard_hotkey: HotkeyBinding {
                modifiers: 5,
                vk: 65,
            },
            auto_start_on_boot: false,
            auto_copy_on_capture: true,
            show_magnifier: true,
            window_auto_snap: true,
            theme_mode: 0,
            seed_accent: 0,
            glass_mode: 0,
            default_save_format: 0,
            default_stroke_size: 4,
            default_mosaic_size: 14,
            default_color_hex: 0xFF3B30,
        }
    }
}
pub fn format_hotkey(h: HotkeyBinding) -> String {
    let mut v = Vec::new();
    if h.modifiers & 2 != 0 {
        v.push("Ctrl")
    };
    if h.modifiers & 1 != 0 {
        v.push("Alt")
    };
    if h.modifiers & 4 != 0 {
        v.push("Shift")
    };
    if h.modifiers & 8 != 0 {
        v.push("Win")
    };
    let key = match h.vk {
        48..=57 | 65..=90 => (h.vk as u8 as char).to_string(),
        112..=135 => format!("F{}", h.vk - 111),
        13 => "Enter".into(),
        32 => "Space".into(),
        44 => "Print Screen".into(),
        27 => "Esc".into(),
        k => format!("VK {k:02X}"),
    };
    v.push(&key);
    v.join(" + ")
}
pub fn config_path() -> std::path::PathBuf {
    std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join("MochiShot/config.ini")
}

use std::{fs, io, path::Path};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        System::{ProcessStatus::EmptyWorkingSet, Registry::*, Threading::GetCurrentProcess},
    },
};
pub fn save_config(c: &AppConfig) -> io::Result<()> {
    save_at(&config_path(), c)
}
pub fn load_config() -> AppConfig {
    let mut c = load_at(&config_path());
    c.auto_start_on_boot = sync_autostart(c.auto_start_on_boot).unwrap_or(false);
    c
}
pub fn save_at(path: &Path, c: &AppConfig) -> io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?
    }
    fs::write(path,format!("[MochiShot]\r\nCaptureMod={}\r\nCaptureVk={}\r\nQuickFullMod={}\r\nQuickFullVk={}\r\nAutoStart={}\r\nAutoCopy={}\r\nShowMagnifier={}\r\nWindowAutoSnap={}\r\nThemeMode={}\r\nSeedAccent={}\r\nGlassMode={}\r\nSaveFormat={}\r\nStrokeSize={}\r\nMosaicSize={}\r\nColorHex={}\r\n",c.capture_hotkey.modifiers as i64,c.capture_hotkey.vk as i64,c.pin_clipboard_hotkey.modifiers as i64,c.pin_clipboard_hotkey.vk as i64,c.auto_start_on_boot as i64,c.auto_copy_on_capture as i64,c.show_magnifier as i64,c.window_auto_snap as i64,c.theme_mode as i64,c.seed_accent as i64,c.glass_mode as i64,c.default_save_format as i64,c.default_stroke_size as i64,c.default_mosaic_size as i64,c.default_color_hex as i64))
}
pub fn load_at(path: &Path) -> AppConfig {
    let mut c = AppConfig::default();
    let mut active = false;
    for l in fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
    {
        if l.starts_with('[') {
            active = l.eq_ignore_ascii_case("[MochiShot]");
            continue;
        }
        if !active {
            continue;
        }
        if let Some((key, s)) = l.split_once('=') {
            let key = key.trim();
            if key.eq_ignore_ascii_case("AutoStart") || key.eq_ignore_ascii_case("auto_start") {
                c.auto_start_on_boot = s.trim().eq_ignore_ascii_case("true")
                    || s.trim().parse::<u32>().is_ok_and(|v| v != 0);
                continue;
            }
            if let Ok(n) = s.trim().parse::<u32>() {
                match key {
                    "CaptureMod" => c.capture_hotkey.modifiers = n,
                    "CaptureVk" => c.capture_hotkey.vk = n,
                    "QuickFullMod" => c.pin_clipboard_hotkey.modifiers = n,
                    "QuickFullVk" => c.pin_clipboard_hotkey.vk = n,
                    "AutoCopy" => c.auto_copy_on_capture = n != 0,
                    "ShowMagnifier" => c.show_magnifier = n != 0,
                    "WindowAutoSnap" => c.window_auto_snap = n != 0,
                    "ThemeMode" => c.theme_mode = n.clamp(0, 2) as i32,
                    "SeedAccent" => c.seed_accent = n.clamp(0, 4) as i32,
                    "GlassMode" => c.glass_mode = n.clamp(0, 2) as i32,
                    "SaveFormat" => c.default_save_format = n.clamp(0, 1) as i32,
                    "StrokeSize" => c.default_stroke_size = n.clamp(1, 32) as i32,
                    "MosaicSize" => c.default_mosaic_size = n.clamp(4, 48) as i32,
                    "ColorHex" => c.default_color_hex = n,
                    _ => (),
                }
            }
        }
    }
    c
}

const RUN: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: windows::core::PCWSTR = w!("MochiShot");

fn normalized_path(path: &str) -> String {
    let Some(rest) = path.strip_prefix(r"\\?\") else {
        return path.into();
    };
    if rest
        .get(..4)
        .is_some_and(|p| p.eq_ignore_ascii_case("UNC\\"))
    {
        format!(r"\\{}", &rest[4..])
    } else {
        rest.into()
    }
}
fn startup_command(exe: &str) -> String {
    format!("\"{}\" --silent", normalized_path(exe))
}
fn matches_startup(command: &str, exe: &str) -> bool {
    let Some((path, args)) = command
        .trim()
        .strip_prefix('"')
        .and_then(|s| s.split_once('"'))
    else {
        return false;
    };
    args.starts_with(char::is_whitespace)
        && args.trim().eq_ignore_ascii_case("--silent")
        && normalized_path(path).to_lowercase() == normalized_path(exe).to_lowercase()
}
fn exe_path() -> io::Result<String> {
    std::env::current_exe()?
        .into_os_string()
        .into_string()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}
fn read_startup() -> io::Result<Option<String>> {
    let mut data = vec![0u16; 32768];
    let mut size = (data.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    result.ok()?;
    Ok(Some(
        String::from_utf16_lossy(&data[..size as usize / 2])
            .trim_end_matches('\0')
            .into(),
    ))
}
fn reconcile_autostart(
    command: Option<&str>,
    exe: &str,
    configured: bool,
    repair: impl FnOnce() -> io::Result<()>,
) -> io::Result<bool> {
    // Deleting the Run value opts out even if the INI still says enabled.
    let Some(command) = command.filter(|s| !s.trim().is_empty()) else {
        return Ok(false);
    };
    if matches_startup(command, exe) {
        return Ok(true);
    }
    if configured {
        repair()?;
        return Ok(true);
    }
    Ok(false)
}

fn sync_autostart(configured: bool) -> io::Result<bool> {
    reconcile_autostart(
        read_startup()?.as_deref(),
        &exe_path()?,
        configured && !cfg!(test), // Never register the test executable.
        || set_autostart(true),
    )
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    let expected = if enabled {
        Some(startup_command(&exe_path()?))
    } else {
        None
    };
    if let Some(command) = &expected {
        let cmd: Vec<_> = command.encode_utf16().chain([0]).collect();
        unsafe {
            let mut key = HKEY::default();
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN,
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
            .ok()?;
            let result = RegSetValueExW(
                key,
                VALUE,
                0,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    cmd.as_ptr().cast(),
                    cmd.len() * 2,
                )),
            );
            let _ = RegCloseKey(key);
            result.ok()?;
        }
    } else {
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE) };
        if result != ERROR_FILE_NOT_FOUND {
            result.ok()?
        }
    }
    if read_startup()? != expected {
        return Err(io::Error::other("启动项校验失败"));
    }
    Ok(())
}
#[test]
fn startup_sync() -> io::Result<()> {
    let exe = r"C:\new\MochiShot.exe";
    let old = startup_command(r"C:\old\MochiShot.exe");
    let no_write = || panic!("unexpected Run write");
    assert!(!reconcile_autostart(None, exe, true, no_write)?);
    assert!(!reconcile_autostart(Some(""), exe, true, no_write)?);
    assert!(!reconcile_autostart(Some(&old), exe, false, no_write)?);
    assert!(reconcile_autostart(
        Some(&startup_command(exe)),
        exe,
        false,
        no_write
    )?);
    assert!(reconcile_autostart(Some(&old), exe, true, || Ok(()))?);
    assert!(reconcile_autostart(Some(&old), exe, true, || {
        Err(io::ErrorKind::PermissionDenied.into())
    })
    .is_err());
    Ok(())
}

#[test]
fn startup_paths() {
    let path = r"\\?\C:\My Apps\工具\MochiShot.exe";
    assert_eq!(
        startup_command(path),
        r#""C:\My Apps\工具\MochiShot.exe" --silent"#
    );
    assert!(matches_startup(
        r#""c:\MY apps\工具\mochishot.EXE"   --SILENT"#,
        path
    ));
    assert!(matches_startup(
        r#""\\?\unc\Host\Share\A.exe" --silent"#,
        r"\\host\share\a.exe"
    ));
    assert_eq!(
        startup_command(r"\\?\UNC\Host\My Share\a.exe"),
        r#""\\Host\My Share\a.exe" --silent"#
    );
    assert!(!matches_startup(
        &startup_command(path),
        r"C:\moved\MochiShot.exe"
    ));
    assert!(!matches_startup(
        &format!("{} --capture", startup_command(path)),
        path
    ));
    assert!(!matches_startup(r#""C:\My Apps\工具\MochiShot.exe""#, path));
    assert!(!matches_startup(
        "C:\\My Apps\\工具\\MochiShot.exe --silent",
        path
    ));
}
pub fn is_windows_dark_theme_active() -> bool {
    unsafe {
        let mut value = 1u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut 4),
        )
        .is_ok()
            && value == 0
    }
}
pub fn trim_process_memory() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}
