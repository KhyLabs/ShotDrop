use crate::win::*;

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

const TRAY_ID: u32 = 1;

pub struct Tray {
    hwnd: Hwnd,
    icon: Handle,
    added: bool,
}

impl Tray {
    pub unsafe fn new(hwnd: Hwnd, show_welcome_balloon: bool, folder_display: &str) -> Self {
        let icon = create_tray_icon();
        let mut tray = Self {
            hwnd,
            icon,
            added: false,
        };
        tray.add(show_welcome_balloon, folder_display);
        tray
    }

    pub unsafe fn add(&mut self, show_balloon: bool, folder_display: &str) {
        let mut nid: NotifyIcon = zeroed();
        nid.size = size_of::<NotifyIcon>() as u32;
        nid.hwnd = self.hwnd;
        nid.id = TRAY_ID;
        nid.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.callback = WM_TRAY;
        nid.icon = self.icon;

        let tip = format!("ShotDrop — 监控: {}", folder_display);
        copy_wide(&mut nid.tip, &tip);

        if show_balloon {
            nid.flags |= NIF_INFO;
            copy_wide(&mut nid.info_title, "ShotDrop 已启动");
            copy_wide(
                &mut nid.info,
                "截图保存后将在右下角浮窗显示，可直接拖拽、OCR 识字或贴图。右键托盘图标可更换监控目录。",
            );
            nid.info_flags = NIIF_INFO;
        }

        if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
            self.added = true;
        } else {
            nid.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                self.added = true;
            } else {
                nid.icon = LoadIconW(0, 32512usize as *const u16);
                if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                    self.added = true;
                }
            }
        }
    }

    pub unsafe fn update_tip(&self, folder_display: &str) {
        if !self.added {
            return;
        }
        let mut nid: NotifyIcon = zeroed();
        nid.size = size_of::<NotifyIcon>() as u32;
        nid.hwnd = self.hwnd;
        nid.id = TRAY_ID;
        nid.flags = NIF_TIP;
        let tip = format!("ShotDrop — 监控: {}", folder_display);
        copy_wide(&mut nid.tip, &tip);
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }

    pub unsafe fn notify(&self, title: &str, body: &str) {
        if !self.added {
            return;
        }
        let mut nid: NotifyIcon = zeroed();
        nid.size = size_of::<NotifyIcon>() as u32;
        nid.hwnd = self.hwnd;
        nid.id = TRAY_ID;
        nid.flags = NIF_INFO;
        copy_wide(&mut nid.info_title, title);
        copy_wide(&mut nid.info, body);
        nid.info_flags = NIIF_INFO;
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }

    pub unsafe fn remove(&mut self) {
        if self.added {
            let mut nid: NotifyIcon = zeroed();
            nid.size = size_of::<NotifyIcon>() as u32;
            nid.hwnd = self.hwnd;
            nid.id = TRAY_ID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
            self.added = false;
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            self.remove();
            if self.icon != 0 {
                DestroyIcon(self.icon);
                self.icon = 0;
            }
        }
    }
}

fn copy_wide(dst: &mut [u16], src: &str) {
    let mut i = 0;
    for unit in src.encode_utf16() {
        if i + 1 >= dst.len() {
            break;
        }
        dst[i] = unit;
        i += 1;
    }
    if !dst.is_empty() {
        dst[i] = 0;
    }
}

/// Draws a crisp 32x32 ARGB rounded card icon in memory (zero external icon assets).
unsafe fn create_tray_icon() -> Handle {
    const S: i32 = 32;
    let mut header = BitmapHeader::new(S, -S);
    header.bit_count = 32;

    let mut bits_ptr: *mut c_void = null_mut();
    let color_bmp = CreateDIBSection(0, &header, 0, &mut bits_ptr, 0, 0);
    if color_bmp == 0 || bits_ptr.is_null() {
        return LoadIconW(0, 32512usize as *const u16);
    }

    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (S * S) as usize);

    let put = |pixels: &mut [u32], x: i32, y: i32, r: u8, g: u8, b: u8, a: u8| {
        if x >= 0 && x < S && y >= 0 && y < S {
            let px = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
            pixels[(y * S + x) as usize] = px;
        }
    };

    for y in 0..S {
        for x in 0..S {
            // Rounded square container [2..30) with radius 7
            let dx = if x < 9 { 9 - x } else if x > 22 { x - 22 } else { 0 };
            let dy = if y < 9 { 9 - y } else if y > 22 { y - 22 } else { 0 };
            let dist2 = dx * dx + dy * dy;
            if x < 2 || x > 29 || y < 2 || y > 29 || dist2 > 54 {
                put(pixels, x, y, 0, 0, 0, 0);
                continue;
            }
            // Soft outer border
            if x == 2 || x == 29 || y == 2 || y == 29 || dist2 >= 42 {
                put(pixels, x, y, 88, 178, 255, 255);
                continue;
            }
            // Dark slate background with subtle gradient
            let t = (y - 2) as f32 / 27.0;
            let bg_r = (26.0 + t * 12.0) as u8;
            let bg_g = (30.0 + t * 14.0) as u8;
            let bg_b = (42.0 + t * 20.0) as u8;
            put(pixels, x, y, bg_r, bg_g, bg_b, 255);
        }
    }

    // Back stacked card outline (subtle)
    for y in 7..20 {
        for x in 11..25 {
            if y == 7 || y == 8 || x == 23 || x == 24 {
                put(pixels, x, y, 120, 175, 235, 220);
            }
        }
    }

    // Front floating screenshot card [7..22] x [11..24]
    for y in 11..25 {
        for x in 7..22 {
            let border = x == 7 || x == 21 || y == 11 || y == 24;
            if border {
                put(pixels, x, y, 245, 248, 255, 255);
            } else {
                // Inner sky-blue picture accent
                let mountain = (x - 7) + (y - 11) > 15 && y > 17;
                if mountain {
                    put(pixels, x, y, 74, 158, 255, 255);
                } else {
                    put(pixels, x, y, 224, 240, 255, 255);
                }
            }
        }
    }
    // Tiny sun dot inside card
    for y in 14..17 {
        for x in 10..13 {
            put(pixels, x, y, 255, 196, 70, 255);
        }
    }

    let mask_bits = [0u8; (S * S / 8) as usize];
    let mask_bmp = CreateBitmap(S, S, 1, 1, mask_bits.as_ptr() as *const c_void);
    let ii = IconInfo {
        icon: 1,
        x_hotspot: 0,
        y_hotspot: 0,
        mask: mask_bmp,
        color: color_bmp,
    };
    let hicon = CreateIconIndirect(&ii);
    DeleteObject(color_bmp);
    if mask_bmp != 0 {
        DeleteObject(mask_bmp);
    }
    if hicon == 0 {
        LoadIconW(0, 32512usize as *const u16)
    } else {
        hicon
    }
}
