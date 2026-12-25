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
    pub ignore_fullscreen_game: bool,
    pub blacklist: Vec<String>,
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
            ignore_fullscreen_game: true,
            blacklist: Vec::new(),
        }
    }
}
pub fn normalize_blacklist_name(input: &str) -> Option<String> {
    let mut name = input
        .trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()?
        .trim()
        .to_lowercase();
    if name.is_empty()
        || matches!(name.as_str(), "." | ".." | ".exe")
        || name.contains(['"', '\r', '\n'])
    {
        return None;
    }
    if !name.ends_with(".exe") {
        name.push_str(".exe");
    }
    Some(name)
}

fn normalize_blacklist<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    names
        .into_iter()
        .filter_map(normalize_blacklist_name)
        .filter(|name| seen.insert(name.clone()))
        .collect()
}

fn parse_blacklist(value: &str) -> Vec<String> {
    // A quoted path may itself contain commas or semicolons.
    let mut quoted = false;
    normalize_blacklist(value.split(|ch| {
        if ch == '"' {
            quoted = !quoted;
        }
        !quoted && matches!(ch, ',' | ';')
    }))
}

impl AppConfig {
    pub fn blacklists(&self, process: &str) -> bool {
        normalize_blacklist_name(process).is_some_and(|name| self.blacklist.contains(&name))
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
    let exe = std::env::current_exe().ok();
    let appdata = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    config_path_for(exe.as_deref(), appdata.as_deref())
}

fn config_path_for(
    exe: Option<&std::path::Path>,
    appdata: Option<&std::path::Path>,
) -> std::path::PathBuf {
    if let Some(directory) = exe.and_then(std::path::Path::parent) {
        let portable_config = directory.join("config.ini");
        if portable_config.is_file()
            || directory.join("MochiShot.portable").is_file()
            || directory.join("portable").is_file()
        {
            return portable_config;
        }
    }

    appdata
        .unwrap_or_else(|| std::path::Path::new(""))
        .join("MochiShot")
        .join("config.ini")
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
    let blacklist = normalize_blacklist(c.blacklist.iter().map(String::as_str))
        .into_iter()
        .map(|name| {
            if name.contains([',', ';']) {
                format!("\"{name}\"")
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    fs::write(
        path,
        format!(
            concat!(
            "[MochiShot]\r\nCaptureMod={}\r\nCaptureVk={}\r\nQuickFullMod={}\r\nQuickFullVk={}\r\n",
            "AutoStart={}\r\nAutoCopy={}\r\nShowMagnifier={}\r\nWindowAutoSnap={}\r\n",
            "IgnoreFullscreenGame={}\r\nBlacklist={}\r\n",
            "ThemeMode={}\r\nSeedAccent={}\r\nGlassMode={}\r\nSaveFormat={}\r\n",
            "StrokeSize={}\r\nMosaicSize={}\r\nColorHex={}\r\n"
        ),
            c.capture_hotkey.modifiers,
            c.capture_hotkey.vk,
            c.pin_clipboard_hotkey.modifiers,
            c.pin_clipboard_hotkey.vk,
            c.auto_start_on_boot as u8,
            c.auto_copy_on_capture as u8,
            c.show_magnifier as u8,
            c.window_auto_snap as u8,
            c.ignore_fullscreen_game as u8,
            blacklist,
            c.theme_mode,
            c.seed_accent,
            c.glass_mode,
            c.default_save_format,
            c.default_stroke_size,
            c.default_mosaic_size,
            c.default_color_hex
        ),
    )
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
            if key.eq_ignore_ascii_case("Blacklist") {
                c.blacklist = parse_blacklist(s);
                continue;
            }
            if key.eq_ignore_ascii_case("IgnoreFullscreenGame")
                || key.eq_ignore_ascii_case("ignore_fullscreen_game")
            {
                if let Ok(value) = s.trim().parse::<u32>() {
                    c.ignore_fullscreen_game = value != 0;
                } else if s.trim().eq_ignore_ascii_case("false") {
                    c.ignore_fullscreen_game = false;
                } else if s.trim().eq_ignore_ascii_case("true") {
                    c.ignore_fullscreen_game = true;
                }
                continue;
            }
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
fn capture_filters_roundtrip() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("mochi-filters-{}.ini", std::process::id()));
    fs::write(&path, "[MochiShot]\nAutoCopy=0\n")?;
    let mut config = load_at(&path);
    assert!(config.ignore_fullscreen_game && config.blacklist.is_empty());
    config.blacklist = vec![r"C:\Games\CS2.EXE".into(), "cs2".into(), "A,B;C.exe".into()];
    for enabled in [false, true] {
        config.ignore_fullscreen_game = enabled;
        save_at(&path, &config)?;
        let restored = load_at(&path);
        assert_eq!(restored.ignore_fullscreen_game, enabled);
        assert_eq!(restored.blacklist, ["cs2.exe", "a,b;c.exe"]);
        assert!(!restored.auto_copy_on_capture);
    }
    fs::remove_file(path)
}

#[test]
fn process_names_and_matching() {
    let config = AppConfig {
        blacklist: parse_blacklist(
            r#""C:\My Games\Cs2.EXE"; cs2, , D:/工具/玩家, My.Game,玩家.exe"#,
        ),
        ..Default::default()
    };
    assert_eq!(config.blacklist, ["cs2.exe", "玩家.exe", "my.game.exe"]);
    assert!(config.blacklists(r"D:\bin\CS2.eXe"));
    assert!(config.blacklists("MY.GAME"));
    assert!(!config.blacklists("cs20.exe"));
    assert!(!config.blacklists(""));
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

#[test]
fn portable_config_path_is_selected_before_appdata() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!(
        "mochishot-portable-config-path-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let app_dir = root.join("app");
    let roaming = root.join("roaming");
    fs::create_dir_all(&app_dir)?;
    fs::create_dir_all(&roaming)?;

    let exe = app_dir.join("MochiShot.exe");
    let local_config = app_dir.join("config.ini");
    let roaming_config = roaming.join("MochiShot").join("config.ini");
    assert_eq!(
        config_path_for(Some(&exe), Some(&roaming)),
        roaming_config
    );

    fs::write(app_dir.join("MochiShot.portable"), "")?;
    assert_eq!(
        config_path_for(Some(&exe), Some(&roaming)),
        local_config
    );

    fs::remove_file(app_dir.join("MochiShot.portable"))?;
    fs::write(&local_config, "[MochiShot]\r\n")?;
    assert_eq!(
        config_path_for(Some(&exe), Some(&roaming)),
        local_config
    );

    fs::remove_file(&local_config)?;
    fs::write(app_dir.join("portable"), "")?;
    assert_eq!(
        config_path_for(Some(&exe), Some(&roaming)),
        local_config
    );

    fs::remove_dir_all(root)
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
