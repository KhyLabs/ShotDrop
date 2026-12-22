#![windows_subsystem = "windows"]

mod bitmap;
mod card;
mod clipboard;
mod config;
mod drag;
mod guard;
mod ocr;
mod pin;
mod tray;
mod watcher;
mod welcome;
mod win;

use card::{Action, Card};
use watcher::Watcher;
use win::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::zeroed;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const CLASS: &str = "ShotDrop.Card";
const MUTEX: &str = r"Local\ShotDrop_SingleInstance";

const MENU_COPY: u32 = 201;
const MENU_OCR: u32 = 202;
const MENU_PIN: u32 = 203;
const MENU_FOLDER: u32 = 204;
const MENU_CLOSE: u32 = 205;
const MENU_EXIT: u32 = 206;

const TRAY_SHOW_LATEST: u32 = 301;
const TRAY_OPEN_FOLDER: u32 = 302;
const TRAY_CHANGE_FOLDER: u32 = 303;
const TRAY_AUTOSTART: u32 = 304;
const TRAY_AUTO_CLEANUP: u32 = 305;
const TRAY_EXIT: u32 = 306;
const TRAY_WATCH_CLIPBOARD: u32 = 307;
const TRAY_AUTO_HIDE: u32 = 308;

const OUTSIDE_POLL_TIMER: usize = 99;
const CLIPBOARD_DEBOUNCE_TIMER: usize = 98;
const AUTO_HIDE_TIMER: usize = 97;
const MA_NOACTIVATE: Lresult = 3;
const WM_DISPLAYCHANGE: u32 = 0x007E;

static PRIMARY_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static MOUSE_HOOK: AtomicIsize = AtomicIsize::new(0);
static PREV_MOUSE_DOWN: AtomicBool = AtomicBool::new(false);
static ANIM_ACTIVE: AtomicBool = AtomicBool::new(false);
static ANIM_PENDING: AtomicBool = AtomicBool::new(false);
static PACER_RUNNING: AtomicBool = AtomicBool::new(false);

struct App {
    cards: Vec<Card>,
    expanded: bool,
    cfg: config::Config,
    clip_cache_dir: PathBuf,
    last_folder_batch: Option<Instant>,
    last_clip_popup: Option<(Instant, u64, PathBuf)>,
    auto_hide_elapsed_ms: u32,
    tray: Option<tray::Tray>,
    watcher_stop: Arc<AtomicBool>,
    auto_cleanup_flag: Arc<AtomicBool>,
    batch_tx: Sender<Vec<PathBuf>>,
    batches: Receiver<Vec<PathBuf>>,
    ocr_tx: Sender<ocr::OcrResult>,
    ocr_results: Receiver<ocr::OcrResult>,
    bitmap_cache: HashMap<PathBuf, Rc<bitmap::Bitmap>>,
    preload_tx: Sender<(PathBuf, bitmap::Bitmap)>,
    preload_rx: Receiver<(PathBuf, bitmap::Bitmap)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const {
        RefCell::new(None)
    };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|slot| {
        let mut app = slot.try_borrow_mut().ok()?;
        app.as_mut().map(f)
    })
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wp: Wparam, lp: Lparam) -> Lresult {
    if code >= 0 && (wp == WM_LBUTTONDOWN as usize || wp == WM_RBUTTONDOWN as usize) {
        let info = *(lp as *const MsllHookStruct);
        let hwnd = PRIMARY_HWND.load(Ordering::Relaxed);
        if hwnd != 0 {
            let packed = ((info.pt.y as u32) << 16) | ((info.pt.x as u32) & 0xFFFF);
            PostMessageW(hwnd, WM_OUTSIDE_CLICK, 0, packed as Lparam);
        }
    }
    CallNextHookEx(MOUSE_HOOK.load(Ordering::Relaxed), code, wp, lp)
}

unsafe fn sync_outside_hook(any_visible: bool) {
    let current = MOUSE_HOOK.load(Ordering::Relaxed);
    let primary = PRIMARY_HWND.load(Ordering::Relaxed);
    if any_visible {
        if current == 0 {
            let hmod = GetModuleHandleW(null());
            let hook = SetWindowsHookExW(WH_MOUSE_LL, mouse_hook_proc, hmod, 0);
            if hook != 0 {
                MOUSE_HOOK.store(hook, Ordering::Relaxed);
            }
        }
        if primary != 0 {
            let down = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_RBUTTON) as u16 & 0x8000) != 0;
            PREV_MOUSE_DOWN.store(down, Ordering::Relaxed);
            SetTimer(primary, OUTSIDE_POLL_TIMER, 50, 0);
        }
    } else {
        if current != 0 {
            UnhookWindowsHookEx(current);
            MOUSE_HOOK.store(0, Ordering::Relaxed);
        }
        if primary != 0 {
            KillTimer(primary, OUTSIDE_POLL_TIMER);
        }
        PREV_MOUSE_DOWN.store(false, Ordering::Relaxed);
    }
}

fn pacer_loop() {
    loop {
        while ANIM_ACTIVE.load(Ordering::SeqCst) {
            let flushed = unsafe { DwmFlush() } >= 0;
            if !flushed {
                thread::sleep(Duration::from_millis(8));
            }
            if !ANIM_ACTIVE.load(Ordering::SeqCst) {
                break;
            }
            let hwnd = PRIMARY_HWND.load(Ordering::Relaxed);
            if hwnd != 0
                && ANIM_PENDING
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                if unsafe { PostMessageW(hwnd, WM_ANIM_TICK, 0, 0) } == 0 {
                    ANIM_PENDING.store(false, Ordering::Release);
                }
            }
        }
        PACER_RUNNING.store(false, Ordering::SeqCst);
        if !ANIM_ACTIVE.load(Ordering::SeqCst) {
            break;
        }
        if PACER_RUNNING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            break;
        }
    }
}

pub(crate) fn request_anim_pacer() {
    ANIM_ACTIVE.store(true, Ordering::SeqCst);
    if PACER_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let spawned = thread::Builder::new()
            .name("ShotDrop.VSync".into())
            .stack_size(64 * 1024)
            .spawn(pacer_loop)
            .is_ok();
        if !spawned {
            PACER_RUNNING.store(false, Ordering::SeqCst);
            ANIM_ACTIVE.store(false, Ordering::SeqCst);
        }
    }
}

impl App {
    fn any_visible(&self) -> bool {
        self.cards.iter().any(|c| c.visible)
    }

    fn any_busy(&self) -> bool {
        self.cards.iter().any(|c| c.dragging || c.menu_open)
    }

    fn card_index(&self, hwnd: Hwnd) -> Option<usize> {
        self.cards.iter().position(|c| c.hwnd == hwnd)
    }

    unsafe fn ensure_cards(&mut self, count: usize) {
        while self.cards.len() < count {
            let hwnd = create_window(
                CLASS,
                "ShotDrop",
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                WS_POPUP | WS_CLIPCHILDREN,
                Rect::new(0, 0, 220, 220),
            );
            if hwnd == 0 {
                break;
            }
            rounded(hwnd);
            self.cards.push(Card::new(hwnd, self.ocr_tx.clone()));
        }
    }

    unsafe fn show_collapsed(&mut self, files: Vec<PathBuf>) {
        // Hide any extra expanded cards first
        for card in self.cards.iter_mut().skip(1) {
            card.hide();
        }
        self.expanded = false;

        let first_cached = files
            .first()
            .and_then(|p| self.bitmap_cache.get(p).cloned());
        if !self.cards[0].load_files_with_bitmap(files, first_cached) {
            return;
        }
        if let (Some(p), Some(bmp)) = (
            self.cards[0].files.first().cloned(),
            self.cards[0].current_bitmap(),
        ) {
            self.bitmap_cache.insert(p, bmp);
        }

        // Pre-create card HWNDs & decode remaining stack images in background so clicking expand is instant
        let count = self.cards[0].files.len().min(6);
        if count > 1 {
            self.ensure_cards(count);
            let to_preload: Vec<PathBuf> = self.cards[0]
                .files
                .iter()
                .skip(1)
                .take(5)
                .filter(|p| !self.bitmap_cache.contains_key(*p))
                .cloned()
                .collect();
            if !to_preload.is_empty() {
                let tx = self.preload_tx.clone();
                let primary = PRIMARY_HWND.load(Ordering::Relaxed);
                thread::spawn(move || {
                    for path in to_preload {
                        if let Some(bmp) = bitmap::Bitmap::load(&path) {
                            if tx.send((path, bmp)).is_err() {
                                break;
                            }
                            if primary != 0 {
                                unsafe {
                                    PostMessageW(primary, WM_PRELOAD_DONE, 0, 0);
                                }
                            }
                        }
                    }
                });
            }
        }

        let card = &mut self.cards[0];
        let area = work_area();
        let (w, h) = card.compute_size(380, 340);
        let dpi = GetDpiForSystem().max(96);
        let scale = dpi as f64 / 96.0;
        let margin = (18.0 * scale).round() as i32;
        let slide_offset = (84.0 * scale).round() as i32;
        let tx = area.right - w - margin;
        let ty = area.bottom - h - margin;
        let from_x = tx + slide_offset;
        // Install outside-click hook BEFORE starting animation clock so frame 0 never stalls
        sync_outside_hook(true);
        card.show_animated(tx, ty, from_x, ty);
        self.reset_auto_hide_timer();
    }

    unsafe fn expand_stack(&mut self) {
        if self.expanded || self.cards[0].files.len() < 2 {
            return;
        }
        while let Ok((p, bmp)) = self.preload_rx.try_recv() {
            self.bitmap_cache.insert(p, Rc::new(bmp));
        }
        let all_files = self.cards[0].files.clone();
        let area = work_area();
        let dpi = GetDpiForSystem().max(96);
        let scale = dpi as f64 / 96.0;
        let px = |n: i32| (n as f64 * scale).round() as i32;
        let margin = px(16);
        let gap = px(10);

        // Cap card height so up to ~5 stacked cards fit gracefully inside the work area
        let count = all_files.len().min(6);
        let avail_h = (area.height() - margin * 2 - gap * (count as i32 - 1)).max(px(160));
        let per_max_h_logical = ((avail_h / count as i32) as f64 / scale)
            .round()
            .clamp(120.0, 240.0) as i32;
        let per_max_w_logical = 320;

        self.ensure_cards(count);
        let actual = count.min(self.cards.len());
        self.expanded = true;

        let anchor_x = self.cards[0].target_x;
        let anchor_y = self.cards[0].target_y;

        let mut cursor_bottom = area.bottom - margin;
        for i in 0..actual {
            let file = all_files[i].clone();
            let cached = self.bitmap_cache.get(&file).cloned();
            let card = &mut self.cards[i];
            if !card.load_files_with_bitmap(vec![file.clone()], cached) {
                continue;
            }
            if let Some(bmp) = card.current_bitmap() {
                self.bitmap_cache.insert(file, bmp);
            }
            let (w, h) = card.compute_size(per_max_w_logical, per_max_h_logical);
            let tx = area.right - w - margin;
            let ty = (cursor_bottom - h).max(area.top + margin);
            cursor_bottom = ty - gap;

            if i == 0 {
                card.show_animated(tx, ty, anchor_x, anchor_y);
            } else {
                // Glide smoothly upward from the bottom stack anchor
                card.show_animated(tx, ty, tx, anchor_y);
            }
        }
        sync_outside_hook(self.any_visible());
    }

    unsafe fn collapse_stack(&mut self) {
        if !self.expanded {
            return;
        }
        let remaining: Vec<PathBuf> = self
            .cards
            .iter()
            .filter(|c| c.visible)
            .flat_map(|c| c.files.iter().cloned())
            .filter(|p| p.is_file())
            .collect();

        if remaining.is_empty() {
            self.hide_all();
            return;
        }

        let area = work_area();
        let dpi = GetDpiForSystem().max(96);
        let margin = (16.0 * dpi as f64 / 96.0).round() as i32;

        // First compute target collapsed rect for bottom card
        let prev_x = self.cards[0].target_x;
        let prev_y = self.cards[0].target_y;
        let cached = remaining
            .first()
            .and_then(|p| self.bitmap_cache.get(p).cloned());
        self.cards[0].load_files_with_bitmap(remaining, cached);
        let (w, h) = self.cards[0].compute_size(380, 340);
        let tx = area.right - w - margin;
        let ty = area.bottom - h - margin;

        // Smoothly fold upper cards down into the collapsed card position
        for card in self.cards.iter_mut().skip(1) {
            if card.visible {
                card.hide_to(tx, ty);
            }
        }

        self.expanded = false;
        self.cards[0].show_animated(tx, ty, prev_x, prev_y);
        sync_outside_hook(true);
    }

    unsafe fn toggle_stack(&mut self) {
        if self.expanded {
            self.collapse_stack();
        } else if self.cards[0].files.len() > 1 {
            self.expand_stack();
        }
    }

    unsafe fn reflow_expanded(&mut self) {
        if !self.expanded {
            sync_outside_hook(self.any_visible());
            return;
        }
        let visible_indices: Vec<usize> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| c.visible)
            .map(|(i, _)| i)
            .collect();

        if visible_indices.is_empty() {
            self.expanded = false;
            sync_outside_hook(false);
            return;
        }

        let area = work_area();
        let dpi = GetDpiForSystem().max(96);
        let scale = dpi as f64 / 96.0;
        let px = |n: i32| (n as f64 * scale).round() as i32;
        let margin = px(16);
        let gap = px(10);

        let mut cursor_bottom = area.bottom - margin;
        for idx in visible_indices {
            let card = &mut self.cards[idx];
            let tx = area.right - card.card_w - margin;
            let ty = (cursor_bottom - card.card_h).max(area.top + margin);
            cursor_bottom = ty - gap;
            card.move_smooth(tx, ty);
        }
    }

    unsafe fn hide_all(&mut self) {
        self.expanded = false;
        self.stop_auto_hide_timer();
        // Unhook mouse listener & clear cache BEFORE starting slide-out clock so frame 0 never stutters
        sync_outside_hook(false);
        self.bitmap_cache.clear();
        for card in &mut self.cards {
            card.hide();
        }
    }

    unsafe fn reset_auto_hide_timer(&mut self) {
        self.auto_hide_elapsed_ms = 0;
        let primary = PRIMARY_HWND.load(Ordering::Relaxed);
        if primary == 0 {
            return;
        }
        if self.cfg.auto_hide_secs > 0 && self.any_visible() {
            SetTimer(primary, AUTO_HIDE_TIMER, 250, 0);
        } else {
            KillTimer(primary, AUTO_HIDE_TIMER);
        }
    }

    unsafe fn stop_auto_hide_timer(&mut self) {
        self.auto_hide_elapsed_ms = 0;
        let primary = PRIMARY_HWND.load(Ordering::Relaxed);
        if primary != 0 {
            KillTimer(primary, AUTO_HIDE_TIMER);
        }
    }

    unsafe fn tick_auto_hide(&mut self) {
        if self.cfg.auto_hide_secs == 0 || !self.any_visible() {
            self.stop_auto_hide_timer();
            return;
        }
        let ocr_busy = self.cards.iter().any(|c| c.visible && c.is_ocr_busy());
        if self.any_busy() || self.expanded || ocr_busy {
            self.auto_hide_elapsed_ms = 0;
            return;
        }
        let mut pt = Point::default();
        if GetCursorPos(&mut pt) != 0 {
            let hovered = self
                .cards
                .iter()
                .any(|c| c.visible && c.screen_rect().contains(pt));
            if hovered {
                self.auto_hide_elapsed_ms = 0;
                return;
            }
        }
        self.auto_hide_elapsed_ms = self.auto_hide_elapsed_ms.saturating_add(250);
        if self.auto_hide_elapsed_ms >= self.cfg.auto_hide_secs.saturating_mul(1000) {
            self.hide_all();
        }
    }

    unsafe fn handle_outside_click(&mut self, pt: Point) {
        if !self.any_visible() || self.any_busy() {
            return;
        }
        let inside_any = self
            .cards
            .iter()
            .any(|c| c.visible && c.screen_rect().contains(pt));
        if !inside_any {
            self.hide_all();
        }
    }

    unsafe fn switch_folder(&mut self, new_folder: PathBuf) {
        if std::fs::create_dir_all(&new_folder).is_err() {
            return;
        }
        self.watcher_stop.store(true, Ordering::Relaxed);
        let new_stop = Arc::new(AtomicBool::new(false));
        self.watcher_stop = new_stop.clone();

        self.cfg.folder = new_folder.clone();
        config::save(&self.cfg);
        self.bitmap_cache.clear();

        let primary = PRIMARY_HWND.load(Ordering::Relaxed);
        Watcher::new(new_folder.clone()).start(
            primary,
            self.batch_tx.clone(),
            new_stop,
            self.auto_cleanup_flag.clone(),
        );

        let display = new_folder.display().to_string();
        if let Some(tray) = &self.tray {
            tray.update_tip(&display);
            tray.notify("已切换监控目录", &display);
        }
    }

    unsafe fn show_latest_preview(&mut self) {
        let latest = watcher::latest_in_folders(&[&self.cfg.folder, &self.clip_cache_dir]);
        if latest.is_empty() {
            if let Some(tray) = &self.tray {
                tray.notify(
                    "暂无最近截图",
                    &format!("先截一张图试试，当前目录：{}", self.cfg.folder.display()),
                );
            }
            return;
        }
        self.show_collapsed(latest);
    }
}

unsafe fn show_tray_menu(hwnd: Hwnd) {
    let (folder_label, watch_clip_on, auto_hide_on, cleanup_on) = with_app(|app| {
        let s = app.cfg.folder.display().to_string();
        let short = if s.chars().count() > 36 {
            let tail: String = s.chars().rev().take(33).collect::<String>().chars().rev().collect();
            format!("…{}", tail)
        } else {
            s
        };
        (
            short,
            app.cfg.watch_clipboard,
            app.cfg.auto_hide_secs > 0,
            app.cfg.auto_cleanup_30d,
        )
    })
    .unwrap_or_else(|| (String::new(), true, true, false));

    let autostart_on = config::is_autostart_enabled();

    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }

    AppendMenuW(
        menu,
        MF_GRAYED,
        0,
        wide(&format!("监控目录: {}", folder_label)).as_ptr(),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, 0, TRAY_SHOW_LATEST as usize, wide("显示最近截图").as_ptr());
    AppendMenuW(menu, 0, TRAY_OPEN_FOLDER as usize, wide("打开监控目录").as_ptr());
    AppendMenuW(menu, 0, TRAY_CHANGE_FOLDER as usize, wide("更换监控目录…").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(
        menu,
        if watch_clip_on { MF_CHECKED } else { 0 },
        TRAY_WATCH_CLIPBOARD as usize,
        wide("监听剪贴板新截图").as_ptr(),
    );
    AppendMenuW(
        menu,
        if auto_hide_on { MF_CHECKED } else { 0 },
        TRAY_AUTO_HIDE as usize,
        wide("浮窗 6 秒自动收起（悬停暂停）").as_ptr(),
    );
    AppendMenuW(
        menu,
        if autostart_on { MF_CHECKED } else { 0 },
        TRAY_AUTOSTART as usize,
        wide("开机自启动").as_ptr(),
    );
    AppendMenuW(
        menu,
        if cleanup_on { MF_CHECKED } else { 0 },
        TRAY_AUTO_CLEANUP as usize,
        wide("自动清理 30 天前旧图").as_ptr(),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, 0, TRAY_EXIT as usize, wide("退出 ShotDrop").as_ptr());

    let mut p = Point::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(hwnd);

    let selected = TrackPopupMenu(
        menu,
        0x0100 | 0x0002 | 0x0020,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    );

    DestroyMenu(menu);
    PostMessageW(hwnd, 0, 0, 0);

    match selected {
        TRAY_SHOW_LATEST => {
            with_app(|app| app.show_latest_preview());
        }
        TRAY_OPEN_FOLDER => {
            if let Some(folder) = with_app(|app| app.cfg.folder.clone()) {
                let _ = Command::new("explorer.exe").arg(folder).spawn();
            }
        }
        TRAY_CHANGE_FOLDER => {
            if let Some(new_folder) = config::pick_folder(hwnd, "选择 ShotDrop 要监控的截图文件夹") {
                with_app(|app| app.switch_folder(new_folder));
            }
        }
        TRAY_WATCH_CLIPBOARD => {
            with_app(|app| {
                app.cfg.watch_clipboard = !app.cfg.watch_clipboard;
                config::save(&app.cfg);
                if let Some(tray) = &app.tray {
                    tray.notify(
                        "剪贴板监听已更新",
                        if app.cfg.watch_clipboard {
                            "已开启：微信/QQ/系统截图复制到剪贴板也会弹出浮窗"
                        } else {
                            "已关闭：仅监控指定文件夹中的新图片"
                        },
                    );
                }
            });
        }
        TRAY_AUTO_HIDE => {
            with_app(|app| {
                app.cfg.auto_hide_secs = if app.cfg.auto_hide_secs > 0 { 0 } else { 6 };
                config::save(&app.cfg);
                if app.cfg.auto_hide_secs > 0 {
                    app.reset_auto_hide_timer();
                } else {
                    app.stop_auto_hide_timer();
                }
                if let Some(tray) = &app.tray {
                    tray.notify(
                        "自动收起设置已更新",
                        if app.cfg.auto_hide_secs > 0 {
                            "已开启：浮窗 6 秒后自动滑走（鼠标悬停自动暂停）"
                        } else {
                            "已关闭：浮窗保持显示，点击外部区域收起"
                        },
                    );
                }
            });
        }
        TRAY_AUTOSTART => {
            let next = !autostart_on;
            let ok = config::set_autostart(next);
            if ok {
                with_app(|app| {
                    if let Some(tray) = &app.tray {
                        tray.notify(
                            "开机自启动",
                            if next { "已开启开机自启动" } else { "已关闭开机自启动" },
                        );
                    }
                });
            }
        }
        TRAY_AUTO_CLEANUP => {
            with_app(|app| {
                app.cfg.auto_cleanup_30d = !app.cfg.auto_cleanup_30d;
                app.auto_cleanup_flag
                    .store(app.cfg.auto_cleanup_30d, Ordering::Relaxed);
                config::save(&app.cfg);
                if let Some(tray) = &app.tray {
                    tray.notify(
                        "自动清理设置已更新",
                        if app.cfg.auto_cleanup_30d {
                            "已开启：每 6 小时清理超过 30 天的旧图"
                        } else {
                            "已关闭：不会自动删除目录中的旧图"
                        },
                    );
                }
            });
        }
        TRAY_EXIT => {
            sync_outside_hook(false);
            let primary = PRIMARY_HWND.load(Ordering::Relaxed);
            if primary != 0 {
                DestroyWindow(primary);
            }
        }
        _ => {}
    }
}

unsafe fn show_context_menu(hwnd: Hwnd) {
    let ocr_busy = with_app(|app| {
        if let Some(idx) = app.card_index(hwnd) {
            app.cards[idx].menu_open = true;
            return app.cards[idx].is_ocr_busy();
        }
        false
    })
    .unwrap_or(false);

    let menu = CreatePopupMenu();
    if menu == 0 {
        with_app(|app| {
            if let Some(idx) = app.card_index(hwnd) {
                app.cards[idx].menu_open = false;
            }
        });
        return;
    }

    AppendMenuW(menu, 0, MENU_COPY as usize, wide("复制图片").as_ptr());
    AppendMenuW(
        menu,
        if ocr_busy { 0x0001 } else { 0 },
        MENU_OCR as usize,
        wide(if ocr_busy { "OCR 识别中…" } else { "OCR 提取文字" }).as_ptr(),
    );
    AppendMenuW(menu, 0, MENU_PIN as usize, wide("顶置贴图").as_ptr());
    AppendMenuW(menu, 0x0800, 0, null());
    AppendMenuW(menu, 0, MENU_FOLDER as usize, wide("打开截图目录").as_ptr());
    AppendMenuW(menu, 0, MENU_CLOSE as usize, wide("关闭预览").as_ptr());
    AppendMenuW(menu, 0, MENU_EXIT as usize, wide("退出 ShotDrop").as_ptr());

    let mut p = Point::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(hwnd);

    let selected = TrackPopupMenu(
        menu,
        0x0100 | 0x0002 | 0x0020,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    );

    DestroyMenu(menu);
    PostMessageW(hwnd, 0, 0, 0);

    with_app(|app| {
        if let Some(idx) = app.card_index(hwnd) {
            app.cards[idx].menu_open = false;
        }
    });

    match selected {
        MENU_COPY => {
            let action = with_app(|app| {
                app.card_index(hwnd)
                    .map(|i| app.cards[i].trigger_copy())
                    .unwrap_or(Action::Nothing)
            })
            .unwrap_or(Action::Nothing);
            let hid = card::execute(hwnd, action, |f| {
                with_app(|app| app.card_index(hwnd).map(|i| f(&mut app.cards[i]))).flatten()
            });
            if hid {
                with_app(|app| app.reflow_expanded());
            }
        }
        MENU_OCR => {
            with_app(|app| {
                if let Some(i) = app.card_index(hwnd) {
                    app.cards[i].trigger_ocr();
                }
            });
        }
        MENU_PIN => {
            let action = with_app(|app| {
                app.card_index(hwnd)
                    .map(|i| app.cards[i].trigger_pin())
                    .unwrap_or(Action::Nothing)
            })
            .unwrap_or(Action::Nothing);
            let hid = card::execute(hwnd, action, |f| {
                with_app(|app| app.card_index(hwnd).map(|i| f(&mut app.cards[i]))).flatten()
            });
            if hid {
                with_app(|app| app.reflow_expanded());
            }
        }
        MENU_FOLDER => {
            if let Some(folder) = with_app(|app| app.cfg.folder.clone()) {
                let _ = Command::new("explorer.exe").arg(folder).spawn();
            }
        }
        MENU_CLOSE => {
            with_app(|app| {
                if let Some(i) = app.card_index(hwnd) {
                    app.cards[i].hide();
                    app.reflow_expanded();
                }
            });
        }
        MENU_EXIT => {
            sync_outside_hook(false);
            let primary = PRIMARY_HWND.load(Ordering::Relaxed);
            if primary != 0 {
                DestroyWindow(primary);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wp: Wparam,
    lp: Lparam,
) -> Lresult {
    let tb_msg = TASKBAR_CREATED.load(Ordering::Relaxed);
    if tb_msg != 0 && msg == tb_msg && hwnd == PRIMARY_HWND.load(Ordering::Relaxed) {
        with_app(|app| {
            let folder_display = app.cfg.folder.display().to_string();
            if let Some(tray) = &mut app.tray {
                tray.add(false, &folder_display);
            }
        });
        return 0;
    }

    match msg {
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP => {
                    with_app(|app| app.show_latest_preview());
                }
                WM_RBUTTONUP => {
                    show_tray_menu(hwnd);
                }
                _ => {}
            }
            return 0;
        }

        WM_MOUSEACTIVATE => return MA_NOACTIVATE,

        WM_ERASEBKGND => return 1,

        WM_PAINT => {
            with_app(|app| {
                if let Some(i) = app.card_index(hwnd) {
                    app.cards[i].paint();
                }
            });
            return 0;
        }

        WM_SETCURSOR => {
            with_app(|app| {
                if let Some(i) = app.card_index(hwnd) {
                    app.cards[i].cursor();
                }
            });
            return 1;
        }

        WM_CLIPBOARDUPDATE => {
            if hwnd == PRIMARY_HWND.load(Ordering::Relaxed) {
                let enabled = with_app(|app| app.cfg.watch_clipboard).unwrap_or(false);
                if enabled
                    && !clipboard::is_own_sequence()
                    && !guard::is_gaming_or_fullscreen()
                    && clipboard::has_new_bitmap_only()
                {
                    SetTimer(hwnd, CLIPBOARD_DEBOUNCE_TIMER, 300, 0);
                }
            }
            return 0;
        }

        WM_TIMER => {
            let is_primary = hwnd == PRIMARY_HWND.load(Ordering::Relaxed);
            if wp == CLIPBOARD_DEBOUNCE_TIMER && is_primary {
                KillTimer(hwnd, CLIPBOARD_DEBOUNCE_TIMER);
                let should_capture = with_app(|app| {
                    if !app.cfg.watch_clipboard {
                        return None;
                    }
                    if app
                        .last_folder_batch
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(1800))
                    {
                        return None;
                    }
                    Some(app.clip_cache_dir.clone())
                })
                .flatten();
                if let Some(cache_dir) = should_capture {
                    if !clipboard::is_own_sequence() && !guard::is_gaming_or_fullscreen() {
                        if let Some(path) = clipboard::save_clipboard_image_png(&cache_dir) {
                            with_app(|app| {
                                app.show_collapsed(vec![path.clone()]);
                                if let Some(bmp) = app.cards[0].current_bitmap() {
                                    app.last_clip_popup =
                                        Some((Instant::now(), bmp.content_hash(), path));
                                }
                            });
                        }
                    }
                }
                return 0;
            }
            if wp == AUTO_HIDE_TIMER && is_primary {
                with_app(|app| app.tick_auto_hide());
                return 0;
            }
            if wp == OUTSIDE_POLL_TIMER && is_primary {
                let down = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_RBUTTON) as u16 & 0x8000) != 0;
                let was_down = PREV_MOUSE_DOWN.swap(down, Ordering::Relaxed);
                if down && !was_down {
                    let mut pt = Point::default();
                    if GetCursorPos(&mut pt) != 0 {
                        with_app(|app| app.handle_outside_click(pt));
                    }
                }
                return 0;
            }
            with_app(|app| {
                if let Some(i) = app.card_index(hwnd) {
                    if app.cards[i].timer(wp) {
                        app.reflow_expanded();
                    }
                }
            });
            return 0;
        }

        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_CAPTURECHANGED => {
            let action = with_app(|app| {
                app.card_index(hwnd)
                    .map(|i| app.cards[i].mouse(msg, wp, lp))
                    .unwrap_or(Action::Nothing)
            })
            .unwrap_or(Action::Nothing);

            match action {
                Action::ContextMenu => show_context_menu(hwnd),
                Action::Click => {
                    with_app(|app| app.toggle_stack());
                }
                other => {
                    let hid = card::execute(hwnd, other, |f| {
                        with_app(|app| app.card_index(hwnd).map(|i| f(&mut app.cards[i]))).flatten()
                    });
                    if hid {
                        with_app(|app| app.reflow_expanded());
                    }
                }
            }
            return 0;
        }

        WM_ANIM_TICK => {
            let still_animating = with_app(|app| {
                for card in &mut app.cards {
                    card.step_anim();
                }
                app.cards.iter().any(|c| c.is_animating())
            })
            .unwrap_or(false);
            ANIM_PENDING.store(false, Ordering::Release);
            if !still_animating {
                ANIM_ACTIVE.store(false, Ordering::SeqCst);
            }
            return 0;
        }

        WM_BATCH => {
            KillTimer(hwnd, CLIPBOARD_DEBOUNCE_TIMER);
            let mut latest_batch: Vec<PathBuf> = Vec::new();
            with_app(|app| {
                app.last_folder_batch = Some(Instant::now());
                while let Ok(batch) = app.batches.try_recv() {
                    if !batch.is_empty() {
                        latest_batch = batch;
                    }
                }
            });
            if latest_batch.is_empty() {
                return 0;
            }
            if guard::is_gaming_or_fullscreen() {
                // Suppress popup during fullscreen/gaming, but still copy newest image to clipboard silently.
                if let Some(first) = latest_batch.first() {
                    if let Some(bmp) = bitmap::Bitmap::load(first) {
                        clipboard::copy_image(hwnd, first, &bmp);
                    }
                }
                return 0;
            }
            // Deduplicate Win+Shift+S auto-save against the clipboard popup shown ~1.6s earlier.
            if latest_batch.len() == 1 {
                let saved_path = latest_batch[0].clone();
                let maybe_dup = with_app(|app| {
                    app.last_clip_popup
                        .as_ref()
                        .filter(|(t, _, _)| t.elapsed() < Duration::from_secs(6))
                        .map(|(_, h, p)| (*h, p.clone()))
                })
                .flatten();
                if let Some((clip_hash, clip_path)) = maybe_dup {
                    if let Some(bmp) = bitmap::Bitmap::load(&saved_path) {
                        let bmp_rc = Rc::new(bmp);
                        if bmp_rc.content_hash() == clip_hash {
                            with_app(|app| {
                                app.last_clip_popup = None;
                                app.bitmap_cache.insert(saved_path.clone(), bmp_rc.clone());
                                if !app.expanded
                                    && app.cards[0].visible
                                    && app.cards[0].files.len() == 1
                                    && app.cards[0].files[0] == clip_path
                                {
                                    app.cards[0].files = vec![saved_path.clone()];
                                }
                            });
                            return 0;
                        }
                        with_app(|app| {
                            app.bitmap_cache.insert(saved_path.clone(), bmp_rc);
                        });
                    }
                }
            }
            // Copy newest folder screenshot to clipboard BEFORE starting slide-in animation
            // so DIB encoding / clipboard lock never stalls animation frames.
            if let Some(first) = latest_batch.first() {
                let bmp_rc = with_app(|app| app.bitmap_cache.get(first).cloned())
                    .flatten()
                    .or_else(|| bitmap::Bitmap::load(first).map(Rc::new));
                if let Some(bmp) = bmp_rc {
                    clipboard::copy_image(hwnd, first, &bmp);
                    with_app(|app| {
                        app.bitmap_cache.insert(first.clone(), bmp);
                    });
                }
            }
            with_app(|app| {
                app.last_clip_popup = None;
                app.show_collapsed(latest_batch);
            });
            return 0;
        }

        WM_PRELOAD_DONE => {
            with_app(|app| {
                while let Ok((p, bmp)) = app.preload_rx.try_recv() {
                    app.bitmap_cache.insert(p, Rc::new(bmp));
                }
            });
            return 0;
        }

        WM_OCR_DONE => {
            with_app(|app| {
                if let Some(i) = app.card_index(hwnd) {
                    while let Ok(result) = app.ocr_results.try_recv() {
                        app.cards[i].ocr_done(result);
                    }
                }
            });
            return 0;
        }

        WM_OUTSIDE_CLICK => {
            let pt = point(lp);
            with_app(|app| app.handle_outside_click(pt));
            return 0;
        }

        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_app(|app| app.reflow_expanded());
            return 0;
        }

        WM_DESTROY => {
            if hwnd == PRIMARY_HWND.load(Ordering::Relaxed) {
                RemoveClipboardFormatListener(hwnd);
                KillTimer(hwnd, CLIPBOARD_DEBOUNCE_TIMER);
                KillTimer(hwnd, AUTO_HIDE_TIMER);
                sync_outside_hook(false);
                ANIM_ACTIVE.store(false, Ordering::SeqCst);
                ANIM_PENDING.store(false, Ordering::SeqCst);
                with_app(|app| {
                    app.watcher_stop.store(true, Ordering::Relaxed);
                    if let Some(tray) = &mut app.tray {
                        tray.remove();
                    }
                });
                PostQuitMessage(0);
            }
            return 0;
        }

        _ => {}
    }

    DefWindowProcW(hwnd, msg, wp, lp)
}

fn parse_args() -> (Option<PathBuf>, bool) {
    let mut folder: Option<PathBuf> = None;
    let mut preview = false;
    for arg in std::env::args_os().skip(1) {
        if arg == "--preview" {
            preview = true;
        } else if folder.is_none() {
            let path = PathBuf::from(arg);
            let abs = if path.is_absolute() {
                path
            } else {
                std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from(r"C:\"))
                    .join(path)
            };
            folder = Some(abs);
        }
    }
    (folder, preview)
}

unsafe fn run() -> Result<(), &'static str> {
    SetProcessDpiAwarenessContext(-4);

    let mutex = CreateMutexW(null(), 0, wide(MUTEX).as_ptr());
    if mutex == 0 {
        return Err("无法创建单实例互斥锁。");
    }
    if GetLastError() == 183 {
        CloseHandle(mutex);
        return Ok(());
    }

    if OleInitialize(null()) < 0 {
        CloseHandle(mutex);
        return Err("OLE 初始化失败。");
    }

    let result = run_app();

    sync_outside_hook(false);
    APP.with(|slot| {
        slot.borrow_mut().take();
    });

    OleUninitialize();
    CloseHandle(mutex);
    result
}

unsafe fn run_app() -> Result<(), &'static str> {
    let (cli_folder, preview) = parse_args();
    let mut cfg = config::load(cli_folder);

    if !cfg.folder.is_dir() && std::fs::create_dir_all(&cfg.folder).is_err() {
        let fallback = config::default_screenshot_folder();
        if fallback.is_dir() || std::fs::create_dir_all(&fallback).is_ok() {
            cfg.folder = fallback;
            config::save(&cfg);
        } else {
            return Err("无法创建或访问截图目录。");
        }
    }

    let watcher = Watcher::new(cfg.folder.clone());
    let latest = watcher.latest();

    TASKBAR_CREATED.store(
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        Ordering::Relaxed,
    );

    if !register_class(CLASS, window_proc)
        || !pin::register()
        || !drag::register()
        || !welcome::register()
    {
        return Err("窗口类注册失败。");
    }

    let hwnd = create_window(
        CLASS,
        "ShotDrop",
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        WS_POPUP | WS_CLIPCHILDREN,
        Rect::new(0, 0, 220, 220),
    );

    if hwnd == 0 {
        return Err("无法创建截图窗口。");
    }

    rounded(hwnd);
    PRIMARY_HWND.store(hwnd, Ordering::Relaxed);
    AddClipboardFormatListener(hwnd);

    let (batch_tx, batches) = mpsc::channel();
    let (ocr_tx, ocr_results) = mpsc::channel();
    let (preload_tx, preload_rx) = mpsc::channel();

    let watcher_stop = Arc::new(AtomicBool::new(false));
    let auto_cleanup_flag = Arc::new(AtomicBool::new(cfg.auto_cleanup_30d));
    let clip_cache_dir = config::clipboard_cache_dir();
    let is_first_run = cfg.first_run;

    let folder_display = cfg.folder.display().to_string();
    let tray_icon = tray::Tray::new(hwnd, false, &folder_display);

    APP.with(|slot| {
        *slot.borrow_mut() = Some(App {
            cards: vec![Card::new(hwnd, ocr_tx.clone())],
            expanded: false,
            cfg,
            clip_cache_dir,
            last_folder_batch: None,
            last_clip_popup: None,
            auto_hide_elapsed_ms: 0,
            tray: Some(tray_icon),
            watcher_stop: watcher_stop.clone(),
            auto_cleanup_flag: auto_cleanup_flag.clone(),
            batch_tx: batch_tx.clone(),
            batches,
            ocr_tx,
            ocr_results,
            bitmap_cache: HashMap::new(),
            preload_tx,
            preload_rx,
        });
    });

    watcher.start(hwnd, batch_tx, watcher_stop, auto_cleanup_flag);

    if preview && !latest.is_empty() {
        with_app(|app| app.show_collapsed(latest));
    } else if is_first_run {
        welcome::show();
    }

    let mut msg: Msg = zeroed();
    loop {
        let result = GetMessageW(&mut msg, 0, 0, 0);
        if result == 0 {
            break;
        }
        if result < 0 {
            DestroyWindow(hwnd);
            return Err("Windows 消息循环异常。");
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    Ok(())
}

fn main() {
    unsafe {
        if let Err(message) = run() {
            MessageBoxW(0, wide(message).as_ptr(), wide("ShotDrop").as_ptr(), 0x10);
        }
    }
}
