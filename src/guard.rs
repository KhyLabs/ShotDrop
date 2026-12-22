use crate::win::*;

const GAME_EXES: &[&str] = &[
    "cs2.exe",
    "valorant-win64-shipping.exe",
    "r5apex.exe",
    "r5apex_dx12.exe",
    "deltaforceclient-win64-shipping.exe",
    "tslgame.exe",
    "overwatch.exe",
    "yuanshen.exe",
    "genshinimpact.exe",
    "gta5.exe",
    "gta5_enhanced.exe",
    "rdr2.exe",
    "aimlab_tb.exe",
    "fpsaimtrainer-win64-shipping.exe",
];

fn is_desktop_class(class_name: &str) -> bool {
    class_name.eq_ignore_ascii_case("Progman")
        || class_name.eq_ignore_ascii_case("WorkerW")
        || class_name.eq_ignore_ascii_case("Shell_TrayWnd")
        || class_name.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
}

fn is_game_process(exe_name: &str) -> bool {
    GAME_EXES
        .iter()
        .any(|game| exe_name.eq_ignore_ascii_case(game))
}

pub fn is_gaming_or_fullscreen() -> bool {
    unsafe {
        let mut notification_state: u32 = 0;
        if SHQueryUserNotificationState(&mut notification_state) >= 0 {
            if matches!(
                notification_state,
                QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
            ) {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg == 0 {
            return false;
        }

        let mut class_buf = [0u16; 256];
        let class_len = GetClassNameW(fg, class_buf.as_mut_ptr(), class_buf.len() as i32);
        let class_name = if class_len > 0 {
            String::from_utf16_lossy(&class_buf[..class_len as usize])
        } else {
            String::new()
        };
        if is_desktop_class(&class_name) {
            return false;
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        let mut is_explorer = false;

        if pid != 0 {
            // PROCESS_QUERY_LIMITED_INFORMATION
            let process = OpenProcess(0x1000, 0, pid);
            if process != 0 {
                let mut name_buf = [0u16; 512];
                let mut size = name_buf.len() as u32;
                let ok = QueryFullProcessImageNameW(
                    process,
                    0,
                    name_buf.as_mut_ptr(),
                    &mut size,
                );
                let _ = CloseHandle(process);

                if ok != 0 {
                    let used = (size as usize).min(name_buf.len());
                    let path = String::from_utf16_lossy(&name_buf[..used]);
                    let path = path.trim_matches('\0');
                    let file = path
                        .rsplit(|c| c == '\\' || c == '/')
                        .next()
                        .unwrap_or(path);

                    if is_game_process(file) {
                        return true;
                    }
                    if file.eq_ignore_ascii_case("explorer.exe") {
                        is_explorer = true;
                    }
                }
            }
        }

        if is_explorer {
            return false;
        }

        let mut window_rect = Rect::default();
        if GetWindowRect(fg, &mut window_rect) == 0 {
            return false;
        }

        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if monitor == 0 {
            return false;
        }

        let mut info = MonitorInfo {
            size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: Rect::default(),
            rc_work: Rect::default(),
            flags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }

        let m = info.rc_monitor;
        window_rect.left <= m.left
            && window_rect.top <= m.top
            && window_rect.right >= m.right
            && window_rect.bottom >= m.bottom
    }
}
