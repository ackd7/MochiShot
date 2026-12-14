use crate::config::AppConfig;
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{CloseHandle, HWND, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        },
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::{
            Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
            WindowsAndMessaging::{
                GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
                IsIconic, IsWindowVisible,
            },
        },
    },
};

fn process_image(pid: u32) -> Option<String> {
    let mut image = vec![0u16; 32768];
    let mut length = image.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(image.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    Some(String::from_utf16_lossy(&image[..length as usize]))
}

fn fullscreen_candidate(class: &str, own: bool, visible: bool, minimized: bool) -> bool {
    visible
        && !minimized
        && !own
        && !class.is_empty()
        && ![
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ]
        .iter()
        .any(|shell| class.eq_ignore_ascii_case(shell))
}

fn covers_monitor(frame: RECT, monitor: RECT) -> bool {
    monitor.right > monitor.left
        && monitor.bottom > monitor.top
        && frame.left <= monitor.left
        && frame.top <= monitor.top
        && frame.right >= monitor.right
        && frame.bottom >= monitor.bottom
}

unsafe fn borderless(hwnd: HWND, pid: u32) -> bool {
    let mut class = [0u16; 256];
    let len = GetClassNameW(hwnd, &mut class);
    if !fullscreen_candidate(
        &String::from_utf16_lossy(&class[..len as usize]),
        pid == std::process::id(),
        IsWindowVisible(hwnd).as_bool(),
        IsIconic(hwnd).as_bool(),
    ) {
        return false;
    }
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(
        MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    )
    .as_bool()
    {
        return false;
    }
    // Prefer visible bounds so invisible resize borders do not count as coverage.
    let mut frame = RECT::default();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        (&raw mut frame).cast(),
        std::mem::size_of::<RECT>() as u32,
    )
    .is_err()
        && GetWindowRect(hwnd, &mut frame).is_err()
    {
        return false;
    }
    covers_monitor(frame, monitor.rcMonitor)
}

pub fn blocked(config: &AppConfig) -> bool {
    if !config.ignore_fullscreen_game && config.blacklist.is_empty() {
        return false;
    }
    unsafe {
        // Only exclusive D3D is conclusive. QUNS_BUSY, other states and Shell
        // failures all require the same full-monitor check for borderless apps.
        if config.ignore_fullscreen_game
            && SHQueryUserNotificationState().ok() == Some(QUNS_RUNNING_D3D_FULL_SCREEN)
        {
            return true;
        }
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if hwnd.is_invalid() || GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 {
            return false;
        }
        (config.ignore_fullscreen_game && borderless(hwnd, pid))
            || (!config.blacklist.is_empty()
                && process_image(pid).is_some_and(|path| config.blacklists(&path)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_shell_and_inactive_windows() {
        for class in [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ] {
            assert!(!fullscreen_candidate(class, false, true, false));
        }
        assert!(!fullscreen_candidate("Game", true, true, false));
        assert!(!fullscreen_candidate("Game", false, true, true));
        assert!(!fullscreen_candidate("Game", false, false, false));
        assert!(fullscreen_candidate("Game", false, true, false));
    }

    #[test]
    fn borderless_requires_monitor_not_work_area() {
        let monitor = RECT {
            left: -1920,
            top: 120,
            right: 0,
            bottom: 1200,
        };
        assert!(covers_monitor(monitor, monitor));
        assert!(covers_monitor(
            RECT {
                left: -1928,
                right: 8,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_monitor(
            RECT {
                bottom: 1160,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_monitor(
            RECT {
                left: -1400,
                right: -120,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_monitor(
            RECT {
                top: 121,
                ..monitor
            },
            monitor
        ));
    }

    #[test]
    fn queries_current_process_image() {
        let path = process_image(std::process::id()).unwrap();
        assert_eq!(
            std::path::Path::new(&path).file_name(),
            std::env::current_exe().unwrap().file_name()
        );
    }
}
