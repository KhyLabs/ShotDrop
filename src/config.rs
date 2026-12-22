use crate::win::*;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ShotDrop";
const SHELL_FOLDERS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
const SCREENSHOTS_GUID: &str = "{B7BEDE81-DF94-4682-A7D8-57A52620B86F}";

#[derive(Clone, Debug)]
pub struct Config {
    pub folder: PathBuf,
    pub watch_clipboard: bool,
    pub auto_hide_secs: u32,
    pub auto_cleanup_30d: bool,
    pub first_run: bool,
}

pub fn exe_path() -> Option<PathBuf> {
    let mut buf = [0u16; 32768];
    let len = unsafe { GetModuleFileNameW(0, buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 || (len as usize) >= buf.len() {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

fn config_path() -> PathBuf {
    if let Some(exe) = exe_path() {
        if let Some(dir) = exe.parent() {
            let portable = dir.join("shotdrop.ini");
            if portable.exists() {
                return portable;
            }
            // Prefer portable config next to exe if directory is writable
            let probe = dir.join(".shotdrop_write_test");
            if fs::write(&probe, b"").is_ok() {
                let _ = fs::remove_file(&probe);
                return portable;
            }
        }
    }
    if let Ok(appdata) = env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("ShotDrop");
        let _ = fs::create_dir_all(&dir);
        return dir.join("config.ini");
    }
    PathBuf::from("shotdrop.ini")
}

fn read_shell_folder(value_name: &str) -> Option<PathBuf> {
    unsafe {
        let mut hkey: Handle = 0;
        let subkey = wide(SHELL_FOLDERS_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let val_name = wide(value_name);
        let mut typ: u32 = 0;
        let mut bytes: u32 = 0;
        let ok = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut typ,
            null_mut(),
            &mut bytes,
        ) == 0
            && bytes >= 2;
        if !ok {
            RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize / 2) + 1];
        let ok2 = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut typ,
            buf.as_mut_ptr() as *mut u8,
            &mut bytes,
        ) == 0;
        RegCloseKey(hkey);
        if !ok2 {
            return None;
        }
        let mut expanded = [0u16; 32768];
        let n = ExpandEnvironmentStringsW(buf.as_ptr(), expanded.as_mut_ptr(), expanded.len() as u32);
        let s = if n > 0 && (n as usize) <= expanded.len() {
            String::from_utf16_lossy(&expanded[..(n as usize).saturating_sub(1)])
        } else {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len])
        };
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    }
}

pub fn default_screenshot_folder() -> PathBuf {
    let mut candidates = Vec::new();
    // 1. Official Windows Screenshots Known Folder (works even if user moved Pictures to D:\ etc.)
    if let Some(p) = read_shell_folder(SCREENSHOTS_GUID) {
        candidates.push(p);
    }
    // 2. Official Windows "My Pictures" folder + Screenshots subfolder / folder itself
    if let Some(pic) = read_shell_folder("My Pictures") {
        candidates.push(pic.join("Screenshots"));
        candidates.push(pic);
    }
    // 3. Standard profile / OneDrive fallbacks
    if let Ok(profile) = env::var("USERPROFILE") {
        let p = PathBuf::from(&profile);
        candidates.push(p.join("Pictures").join("Screenshots"));
        candidates.push(p.join("Pictures"));
    }
    if let Ok(onedrive) = env::var("OneDrive") {
        let p = PathBuf::from(&onedrive);
        candidates.push(p.join("Pictures").join("Screenshots"));
        candidates.push(p.join("图片").join("屏幕截图"));
    }
    for c in &candidates {
        if c.is_dir() {
            return c.clone();
        }
    }
    if let Some(first) = candidates.into_iter().next() {
        if fs::create_dir_all(&first).is_ok() {
            return first;
        }
    }
    if let Some(dir) = exe_path().and_then(|p| p.parent().map(|d| d.join("Screenshots"))) {
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    env::temp_dir().join("ShotDrop")
}

pub fn clipboard_cache_dir() -> PathBuf {
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("ShotDrop").join("ClipboardCache");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    let dir = env::temp_dir().join("ShotDrop").join("ClipboardCache");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load(cli_folder: Option<PathBuf>) -> Config {
    let path = config_path();
    let mut folder: Option<PathBuf> = None;
    let mut watch_clipboard = true;
    let mut auto_hide_secs: u32 = 6;
    let mut auto_cleanup_30d = false;
    let mut first_run = !path.exists();

    if let Ok(text) = fs::read_to_string(&path) {
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "folder" if !val.is_empty() => folder = Some(PathBuf::from(val)),
                    "watch_clipboard" => {
                        watch_clipboard = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                    }
                    "auto_hide_secs" => {
                        if let Ok(n) = val.parse::<u32>() {
                            auto_hide_secs = n.min(60);
                        }
                    }
                    "auto_cleanup_30d" => {
                        auto_cleanup_30d = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
                    }
                    _ => {}
                }
            }
        }
    }

    let resolved_folder = cli_folder.unwrap_or_else(|| {
        folder.unwrap_or_else(default_screenshot_folder)
    });

    let cfg = Config {
        folder: resolved_folder,
        watch_clipboard,
        auto_hide_secs,
        auto_cleanup_30d,
        first_run,
    };

    if first_run {
        save(&cfg);
        first_run = true;
    }

    Config { first_run, ..cfg }
}

pub fn save(cfg: &Config) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let content = format!(
        "# ShotDrop 配置文件\r\nfolder={}\r\nwatch_clipboard={}\r\nauto_hide_secs={}\r\nauto_cleanup_30d={}\r\n",
        cfg.folder.display(),
        if cfg.watch_clipboard { "true" } else { "false" },
        cfg.auto_hide_secs,
        if cfg.auto_cleanup_30d { "true" } else { "false" }
    );
    let _ = fs::write(path, content);
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey: Handle = 0;
        let subkey = wide(RUN_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let val_name = wide(RUN_VALUE);
        let mut typ: u32 = 0;
        let mut size: u32 = 0;
        let exists = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut typ,
            null_mut(),
            &mut size,
        ) == 0
            && size > 2;
        RegCloseKey(hkey);
        exists
    }
}

pub fn set_autostart(enable: bool) -> bool {
    let Some(exe) = exe_path() else {
        return false;
    };
    unsafe {
        let mut hkey: Handle = 0;
        let subkey = wide(RUN_KEY);
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            0,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        );
        if status != 0 {
            return false;
        }
        let val_name = wide(RUN_VALUE);
        let ok = if enable {
            let cmd = format!("\"{}\"", exe.display());
            let data = wide(&cmd);
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            ) == 0
        } else {
            let r = RegDeleteValueW(hkey, val_name.as_ptr());
            r == 0 || r == 2 // ERROR_FILE_NOT_FOUND
        };
        RegCloseKey(hkey);
        ok
    }
}

pub fn pick_folder(owner: Hwnd, title: &str) -> Option<PathBuf> {
    unsafe {
        let title_w = wide(title);
        let mut display = [0u16; 260];
        let mut bi = BrowseInfoW {
            hwnd_owner: owner,
            pidl_root: null(),
            display_name: display.as_mut_ptr(),
            title: title_w.as_ptr(),
            flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            lpfn: null(),
            lparam: 0,
            image: 0,
        };
        let pidl = SHBrowseForFolderW(&mut bi);
        if pidl.is_null() {
            return None;
        }
        let mut path_buf = [0u16; 32768];
        let ok = SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) != 0;
        CoTaskMemFree(pidl);
        if !ok {
            return None;
        }
        let len = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        if len == 0 {
            return None;
        }
        let p = PathBuf::from(String::from_utf16_lossy(&path_buf[..len]));
        if Path::new(&p).is_dir() {
            Some(p)
        } else {
            None
        }
    }
}
