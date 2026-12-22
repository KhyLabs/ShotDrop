#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::mem::zeroed;

pub type Handle = isize;
pub type Hwnd = isize;
pub type Hdc = isize;
pub type Wparam = usize;
pub type Lparam = isize;
pub type Lresult = isize;
pub type Bool = i32;
pub type Hr = i32;

pub type WndProc =
    unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.left
            && p.x < self.right
            && p.y >= self.top
            && p.y < self.bottom
    }
}

#[repr(C)]
pub struct Msg {
    pub hwnd: Hwnd,
    pub message: u32,
    pub wparam: Wparam,
    pub lparam: Lparam,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}

#[repr(C)]
pub struct WndClass {
    pub style: u32,
    pub proc: Option<WndProc>,
    pub cls_extra: i32,
    pub wnd_extra: i32,
    pub instance: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub background: Handle,
    pub menu_name: *const u16,
    pub class_name: *const u16,
}

#[repr(C)]
pub struct PaintStruct {
    pub dc: Hdc,
    pub erase: Bool,
    pub paint: Rect,
    pub restore: Bool,
    pub inc_update: Bool,
    pub reserved: [u8; 32],
}

#[repr(C)]
pub struct MouseTrack {
    pub size: u32,
    pub flags: u32,
    pub hwnd: Hwnd,
    pub hover_time: u32,
}

#[repr(C)]
pub struct BitmapHeader {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_ppm: i32,
    pub y_ppm: i32,
    pub clr_used: u32,
    pub clr_important: u32,
}

impl BitmapHeader {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            size: 40,
            width: w,
            height: h,
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_ppm: 0,
            y_ppm: 0,
            clr_used: 0,
            clr_important: 0,
        }
    }
}

#[repr(C)]
pub struct MonitorInfo {
    pub size: u32,
    pub rc_monitor: Rect,
    pub rc_work: Rect,
    pub flags: u32,
}

#[repr(C)]
pub struct IconInfo {
    pub icon: Bool,
    pub x_hotspot: u32,
    pub y_hotspot: u32,
    pub mask: Handle,
    pub color: Handle,
}

#[repr(C)]
pub struct NotifyIcon {
    pub size: u32,
    pub hwnd: Hwnd,
    pub id: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: Handle,
    pub tip: [u16; 128],
    pub state: u32,
    pub state_mask: u32,
    pub info: [u16; 256],
    pub version: u32,
    pub info_title: [u16; 64],
    pub info_flags: u32,
    pub guid: [u8; 16],
    pub balloon_icon: Handle,
}

pub const WS_POPUP: u32 = 0x80000000;
pub const WS_CLIPCHILDREN: u32 = 0x02000000;
pub const WS_EX_TOPMOST: u32 = 0x00000008;
pub const WS_EX_TRANSPARENT: u32 = 0x00000020;
pub const WS_EX_TOOLWINDOW: u32 = 0x00000080;
pub const WS_EX_LAYERED: u32 = 0x00080000;
pub const WS_EX_NOACTIVATE: u32 = 0x08000000;
pub const LWA_ALPHA: u32 = 0x00000002;

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const WM_NCDESTROY: u32 = 0x0082;
pub const WM_NCLBUTTONDOWN: u32 = 0x00A1;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_CAPTURECHANGED: u32 = 0x0215;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_DPICHANGED: u32 = 0x02E0;
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;

pub const WM_TRAY: u32 = 0x8001;
pub const WM_BATCH: u32 = 0x8002;
pub const WM_OCR_DONE: u32 = 0x8003;
pub const WM_OUTSIDE_CLICK: u32 = 0x8004;
pub const WM_ANIM_TICK: u32 = 0x8005;
pub const WM_PRELOAD_DONE: u32 = 0x8006;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WH_MOUSE_LL: i32 = 14;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MsllHookStruct {
    pub pt: Point,
    pub mouse_data: u32,
    pub flags: u32,
    pub time: u32,
    pub extra: usize,
}

pub const CF_DIB: u32 = 8;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOW: i32 = 5;
pub const SW_SHOWNOACTIVATE: i32 = 4;

pub const HWND_TOPMOST: Hwnd = -1;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const SWP_SHOWWINDOW: u32 = 0x0040;
pub const SWP_NOSIZE: u32 = 0x0001;
pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOREDRAW: u32 = 0x0008;
pub const SWP_NOCOPYBITS: u32 = 0x0100;
pub const SWP_NOSENDCHANGING: u32 = 0x0400;

pub const MONITOR_DEFAULTTONEAREST: u32 = 2;

pub const QUNS_BUSY: u32 = 2;
pub const QUNS_RUNNING_D3D_FULL_SCREEN: u32 = 3;
pub const QUNS_PRESENTATION_MODE: u32 = 4;

pub const GWL_EXSTYLE: i32 = -20;
pub const GWLP_USERDATA: i32 = -21;
pub const PM_REMOVE: u32 = 0x0001;
pub const MK_LBUTTON: usize = 1;
pub const TME_LEAVE: u32 = 2;
pub const VK_LBUTTON: i32 = 0x01;
pub const VK_RBUTTON: i32 = 0x02;
pub const VK_ESCAPE: usize = 27;

pub const SRCCOPY: u32 = 0x00CC0020;
pub const HALFTONE: i32 = 4;

pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;

pub const NIF_MESSAGE: u32 = 0x00000001;
pub const NIF_ICON: u32 = 0x00000002;
pub const NIF_TIP: u32 = 0x00000004;
pub const NIF_INFO: u32 = 0x00000010;
pub const NIIF_INFO: u32 = 0x00000001;

pub const MF_GRAYED: u32 = 0x0001;
pub const MF_CHECKED: u32 = 0x0008;
pub const MF_SEPARATOR: u32 = 0x0800;

pub const HKEY_CURRENT_USER: Handle = 0x80000001u32 as i32 as isize;
pub const KEY_READ: u32 = 0x20019;
pub const KEY_WRITE: u32 = 0x20006;
pub const REG_SZ: u32 = 1;

pub const BIF_RETURNONLYFSDIRS: u32 = 0x00000001;
pub const BIF_NEWDIALOGSTYLE: u32 = 0x00000040;

#[repr(C)]
pub struct BrowseInfoW {
    pub hwnd_owner: Hwnd,
    pub pidl_root: *const c_void,
    pub display_name: *mut u16,
    pub title: *const u16,
    pub flags: u32,
    pub lpfn: *const c_void,
    pub lparam: Lparam,
    pub image: i32,
}

pub const S_OK: Hr = 0;
pub const S_FALSE: Hr = 1;
pub const E_NOINTERFACE: Hr = 0x80004002u32 as i32;
pub const E_NOTIMPL: Hr = 0x80004001u32 as i32;
pub const E_POINTER: Hr = 0x80004003u32 as i32;
pub const E_OUTOFMEMORY: Hr = 0x8007000Eu32 as i32;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

pub fn point(lp: isize) -> Point {
    Point {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}

pub unsafe fn work_area() -> Rect {
    let mut r = Rect::default();

    if SystemParametersInfoW(
        48,
        0,
        &mut r as *mut _ as *mut c_void,
        0,
    ) == 0
    {
        r = Rect::new(0, 0, GetSystemMetrics(0), GetSystemMetrics(1));
    }

    r
}

pub unsafe fn rounded(hwnd: Hwnd) {
    let disable_transitions = 1u32;
    let corner = 2u32;
    let border = rgb(58, 58, 58);

    // Disable DWM's default show/hide transition so it never fights our custom slide animation
    DwmSetWindowAttribute(
        hwnd,
        3,
        &disable_transitions as *const _ as *const c_void,
        4,
    );

    DwmSetWindowAttribute(
        hwnd,
        33,
        &corner as *const _ as *const c_void,
        4,
    );

    DwmSetWindowAttribute(
        hwnd,
        34,
        &border as *const _ as *const c_void,
        4,
    );
}

pub unsafe fn register_class(name: &str, proc: WndProc) -> bool {
    let name = wide(name);

    let wc = WndClass {
        style: 0x0008,
        proc: Some(proc),
        cls_extra: 0,
        wnd_extra: 0,
        instance: GetModuleHandleW(std::ptr::null()),
        icon: 0,
        cursor: LoadCursorW(0, 32512usize as *const u16),
        background: 0,
        menu_name: std::ptr::null(),
        class_name: name.as_ptr(),
    };

    RegisterClassW(&wc) != 0
}

pub unsafe fn create_window(
    class: &str,
    title: &str,
    ex: u32,
    style: u32,
    r: Rect,
) -> Hwnd {
    CreateWindowExW(
        ex,
        wide(class).as_ptr(),
        wide(title).as_ptr(),
        style,
        r.left,
        r.top,
        r.width(),
        r.height(),
        0,
        0,
        GetModuleHandleW(std::ptr::null()),
        std::ptr::null(),
    )
}

pub unsafe fn repaint(hwnd: Hwnd) {
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

pub unsafe fn client_rect(hwnd: Hwnd) -> Rect {
    let mut r = Rect::default();
    GetClientRect(hwnd, &mut r);
    r
}

pub unsafe fn paint_buffered(
    hwnd: Hwnd,
    draw: impl FnOnce(Hdc, Rect),
) {
    let mut ps: PaintStruct = zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let r = client_rect(hwnd);

    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, r.width(), r.height());

    if mem != 0 && bmp != 0 {
        let old = SelectObject(mem, bmp);

        draw(mem, r);

        BitBlt(
            dc,
            0,
            0,
            r.width(),
            r.height(),
            mem,
            0,
            0,
            SRCCOPY,
        );

        SelectObject(mem, old);
    } else {
        draw(dc, r);
    }

    if bmp != 0 {
        DeleteObject(bmp);
    }
    if mem != 0 {
        DeleteDC(mem);
    }

    EndPaint(hwnd, &ps);
}

pub unsafe fn fill(dc: Hdc, r: Rect, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}

pub unsafe fn round_rect(
    dc: Hdc,
    r: Rect,
    color: u32,
    radius: i32,
) {
    let brush = CreateSolidBrush(color);
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, GetStockObject(8));

    RoundRect(
        dc,
        r.left,
        r.top,
        r.right,
        r.bottom,
        radius,
        radius,
    );

    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(brush);
}

pub unsafe fn text(
    dc: Hdc,
    mut r: Rect,
    s: &str,
    size: i32,
    color: u32,
) {
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        500,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    );

    let old = SelectObject(dc, font);

    SetBkMode(dc, 1);
    SetTextColor(dc, color);

    let s = wide(s);

    DrawTextW(
        dc,
        s.as_ptr(),
        -1,
        &mut r,
        0x0001 | 0x0004 | 0x0020 | 0x0800 | 0x8000,
    );

    SelectObject(dc, old);
    DeleteObject(font);
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
    pub fn GetModuleFileNameW(module: Handle, filename: *mut u16, size: u32) -> u32;
    pub fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
    pub fn GetLastError() -> u32;
    pub fn CloseHandle(handle: Handle) -> Bool;
    pub fn OpenProcess(
        access: u32,
        inherit: Bool,
        pid: u32,
    ) -> Handle;
    pub fn QueryFullProcessImageNameW(
        handle: Handle,
        flags: u32,
        exe_name: *mut u16,
        size: *mut u32,
    ) -> Bool;

    pub fn CreateMutexW(
        attributes: *const c_void,
        owner: Bool,
        name: *const u16,
    ) -> Handle;

    pub fn GlobalAlloc(flags: u32, size: usize) -> Handle;
    pub fn GlobalLock(handle: Handle) -> *mut c_void;
    pub fn GlobalUnlock(handle: Handle) -> Bool;
    pub fn GlobalFree(handle: Handle) -> Handle;
    pub fn GlobalSize(handle: Handle) -> usize;
}

#[link(name = "user32")]
extern "system" {
    pub fn SetProcessDpiAwarenessContext(context: isize) -> Bool;
    pub fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    pub fn GetDpiForSystem() -> u32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn GetForegroundWindow() -> Hwnd;
    pub fn GetClassNameW(hwnd: Hwnd, class_name: *mut u16, max_count: i32) -> i32;
    pub fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    pub fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> Handle;
    pub fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> Bool;

    pub fn RegisterClassW(class: *const WndClass) -> u16;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;

    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Hwnd;

    pub fn DefWindowProcW(
        hwnd: Hwnd,
        msg: u32,
        wp: Wparam,
        lp: Lparam,
    ) -> Lresult;

    pub fn GetMessageW(
        msg: *mut Msg,
        hwnd: Hwnd,
        min: u32,
        max: u32,
    ) -> i32;

    pub fn TranslateMessage(msg: *const Msg) -> Bool;
    pub fn DispatchMessageW(msg: *const Msg) -> Lresult;
    pub fn PostQuitMessage(code: i32);

    pub fn PostMessageW(
        hwnd: Hwnd,
        msg: u32,
        wp: Wparam,
        lp: Lparam,
    ) -> Bool;

    pub fn SendMessageW(
        hwnd: Hwnd,
        msg: u32,
        wp: Wparam,
        lp: Lparam,
    ) -> Lresult;

    pub fn ShowWindow(hwnd: Hwnd, cmd: i32) -> Bool;
    pub fn SetLayeredWindowAttributes(hwnd: Hwnd, key: u32, alpha: u8, flags: u32) -> Bool;
    pub fn DestroyWindow(hwnd: Hwnd) -> Bool;
    pub fn SetWindowsHookExW(
        id_hook: i32,
        lpfn: unsafe extern "system" fn(i32, Wparam, Lparam) -> Lresult,
        hmod: Handle,
        thread_id: u32,
    ) -> Handle;
    pub fn UnhookWindowsHookEx(hhk: Handle) -> Bool;
    pub fn CallNextHookEx(hhk: Handle, code: i32, wp: Wparam, lp: Lparam) -> Lresult;

    pub fn SetWindowPos(
        hwnd: Hwnd,
        after: Hwnd,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        flags: u32,
    ) -> Bool;

    pub fn GetClientRect(hwnd: Hwnd, r: *mut Rect) -> Bool;
    pub fn GetWindowRect(hwnd: Hwnd, r: *mut Rect) -> Bool;

    pub fn SetWindowLongPtrW(
        hwnd: Hwnd,
        index: i32,
        value: isize,
    ) -> isize;

    pub fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;

    pub fn PeekMessageW(
        msg: *mut Msg,
        hwnd: Hwnd,
        min: u32,
        max: u32,
        remove: u32,
    ) -> Bool;

    pub fn SystemParametersInfoW(
        action: u32,
        param: u32,
        out: *mut c_void,
        flags: u32,
    ) -> Bool;

    pub fn InvalidateRect(
        hwnd: Hwnd,
        rect: *const Rect,
        erase: Bool,
    ) -> Bool;
    pub fn UpdateWindow(hwnd: Hwnd) -> Bool;

    pub fn BeginPaint(hwnd: Hwnd, ps: *mut PaintStruct) -> Hdc;
    pub fn EndPaint(hwnd: Hwnd, ps: *const PaintStruct) -> Bool;

    pub fn FillRect(dc: Hdc, rect: *const Rect, brush: Handle) -> i32;

    pub fn DrawTextW(
        dc: Hdc,
        text: *const u16,
        len: i32,
        rect: *mut Rect,
        flags: u32,
    ) -> i32;

    pub fn SetTimer(
        hwnd: Hwnd,
        id: usize,
        timeout: u32,
        callback: usize,
    ) -> usize;

    pub fn KillTimer(hwnd: Hwnd, id: usize) -> Bool;
    pub fn TrackMouseEvent(track: *mut MouseTrack) -> Bool;
    pub fn SetCapture(hwnd: Hwnd) -> Hwnd;
    pub fn ReleaseCapture() -> Bool;
    pub fn GetCursorPos(pt: *mut Point) -> Bool;
    pub fn GetAsyncKeyState(vkey: i32) -> i16;
    pub fn ScreenToClient(hwnd: Hwnd, pt: *mut Point) -> Bool;

    pub fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    pub fn LoadIconW(instance: Handle, name: *const u16) -> Handle;
    pub fn SetCursor(cursor: Handle) -> Handle;

    pub fn OpenClipboard(hwnd: Hwnd) -> Bool;
    pub fn EmptyClipboard() -> Bool;
    pub fn CloseClipboard() -> Bool;
    pub fn SetClipboardData(format: u32, data: Handle) -> Handle;
    pub fn GetClipboardData(format: u32) -> Handle;
    pub fn IsClipboardFormatAvailable(format: u32) -> Bool;
    pub fn GetClipboardSequenceNumber() -> u32;
    pub fn AddClipboardFormatListener(hwnd: Hwnd) -> Bool;
    pub fn RemoveClipboardFormatListener(hwnd: Hwnd) -> Bool;

    pub fn CreateIconIndirect(info: *const IconInfo) -> Handle;
    pub fn DestroyIcon(icon: Handle) -> Bool;

    pub fn CreatePopupMenu() -> Handle;
    pub fn DestroyMenu(menu: Handle) -> Bool;

    pub fn AppendMenuW(
        menu: Handle,
        flags: u32,
        id: usize,
        label: *const u16,
    ) -> Bool;

    pub fn TrackPopupMenu(
        menu: Handle,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: Hwnd,
        rect: *const Rect,
    ) -> u32;

    pub fn SetForegroundWindow(hwnd: Hwnd) -> Bool;

    pub fn MessageBoxW(
        hwnd: Hwnd,
        text: *const u16,
        title: *const u16,
        flags: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateSolidBrush(color: u32) -> Handle;
    pub fn DeleteObject(obj: Handle) -> Bool;
    pub fn SelectObject(dc: Hdc, obj: Handle) -> Handle;
    pub fn GetStockObject(index: i32) -> Handle;

    pub fn CreateCompatibleDC(dc: Hdc) -> Hdc;
    pub fn DeleteDC(dc: Hdc) -> Bool;

    pub fn CreateCompatibleBitmap(
        dc: Hdc,
        w: i32,
        h: i32,
    ) -> Handle;

    pub fn CreateBitmap(
        w: i32,
        h: i32,
        planes: u32,
        bpp: u32,
        bits: *const c_void,
    ) -> Handle;

    pub fn CreateDIBSection(
        dc: Hdc,
        info: *const BitmapHeader,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;

    pub fn BitBlt(
        dst: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Hdc,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> Bool;

    pub fn StretchDIBits(
        dc: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        bits: *const c_void,
        info: *const BitmapHeader,
        usage: u32,
        rop: u32,
    ) -> i32;

    pub fn SetStretchBltMode(dc: Hdc, mode: i32) -> i32;

    pub fn SetBrushOrgEx(
        dc: Hdc,
        x: i32,
        y: i32,
        old: *mut Point,
    ) -> Bool;

    pub fn RoundRect(
        dc: Hdc,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        ew: i32,
        eh: i32,
    ) -> Bool;

    pub fn CreateRoundRectRgn(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        ew: i32,
        eh: i32,
    ) -> Handle;

    pub fn SelectClipRgn(dc: Hdc, region: Handle) -> i32;

    pub fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;

    pub fn SetBkMode(dc: Hdc, mode: i32) -> i32;
    pub fn SetTextColor(dc: Hdc, color: u32) -> u32;
}

#[link(name = "dwmapi", kind = "raw-dylib")]
extern "system" {
    pub fn DwmSetWindowAttribute(
        hwnd: Hwnd,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> Hr;
    pub fn DwmFlush() -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(
        message: u32,
        data: *const NotifyIcon,
    ) -> Bool;
    pub fn SHQueryUserNotificationState(state: *mut u32) -> Hr;
    pub fn SHBrowseForFolderW(bi: *mut BrowseInfoW) -> *mut c_void;
    pub fn SHGetPathFromIDListW(pidl: *const c_void, path: *mut u16) -> Bool;
}

#[link(name = "ole32")]
extern "system" {
    pub fn OleInitialize(reserved: *const c_void) -> Hr;
    pub fn OleUninitialize();
    pub fn CoTaskMemFree(pv: *mut c_void);

    pub fn DoDragDrop(
        data: *mut c_void,
        source: *mut c_void,
        effects: u32,
        effect: *mut u32,
    ) -> Hr;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(
        hkey: Handle,
        subkey: *const u16,
        options: u32,
        sam: u32,
        result: *mut Handle,
    ) -> i32;
    pub fn RegCreateKeyExW(
        hkey: Handle,
        subkey: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        sam: u32,
        security: *const c_void,
        result: *mut Handle,
        disposition: *mut u32,
    ) -> i32;
    pub fn RegQueryValueExW(
        hkey: Handle,
        name: *const u16,
        reserved: *mut u32,
        typ: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> i32;
    pub fn RegSetValueExW(
        hkey: Handle,
        name: *const u16,
        reserved: u32,
        typ: u32,
        data: *const u8,
        size: u32,
    ) -> i32;
    pub fn RegDeleteValueW(hkey: Handle, name: *const u16) -> i32;
    pub fn RegCloseKey(hkey: Handle) -> i32;
}

#[link(name = "combase", kind = "raw-dylib")]
extern "system" {
    pub fn RoInitialize(kind: u32) -> Hr;
    pub fn RoUninitialize();
}