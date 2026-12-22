use crate::bitmap::Bitmap;
use crate::win::*;
use crate::{clipboard, drag, ocr, pin};

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Instant;

const FLASH_HIDE: usize = 2;
const RETRY: usize = 3;

const ANIM_IN_MS: f64 = 240.0;
const ANIM_OUT_MS: f64 = 190.0;

fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

const BG: u32 = rgb(24, 24, 24);
const PILL_BG: u32 = rgb(26, 26, 26);
const WHITE: u32 = rgb(244, 244, 244);
const ACCENT: u32 = rgb(135, 205, 255);

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnimKind {
    None,
    MoveIn,
    SlideOut,
}

pub struct Card {
    pub hwnd: Hwnd,
    pub files: Vec<PathBuf>,
    bitmap: Option<Arc<Bitmap>>,
    scale: f64,
    pressed: bool,
    drag_start: Option<Point>,
    pub visible: bool,
    flash_text: String,
    hide_after_flash: bool,
    generation: u64,
    ocr_busy: bool,
    ocr_tx: Sender<ocr::OcrResult>,
    retry_count: u8,
    pub dragging: bool,
    pub menu_open: bool,
    anim: AnimKind,
    anim_start: Instant,
    from_x: i32,
    from_y: i32,
    cur_x: i32,
    cur_y: i32,
    from_alpha: u8,
    to_alpha: u8,
    alpha: u8,
    pub target_x: i32,
    pub target_y: i32,
    pub card_w: i32,
    pub card_h: i32,
    slide_px: i32,
}

pub enum Action {
    Nothing,
    Click,
    Drag(Vec<PathBuf>, u64, Option<Arc<Bitmap>>, i32, i32, Point),
    ContextMenu,
    Pin(Arc<Bitmap>),
    Copy(PathBuf, Arc<Bitmap>),
}

impl Card {
    pub fn new(hwnd: Hwnd, ocr_tx: Sender<ocr::OcrResult>) -> Self {
        Self {
            hwnd,
            files: Vec::new(),
            bitmap: None,
            scale: 1.0,
            pressed: false,
            drag_start: None,
            visible: false,
            flash_text: String::new(),
            hide_after_flash: false,
            generation: 0,
            ocr_busy: false,
            ocr_tx,
            retry_count: 0,
            dragging: false,
            menu_open: false,
            anim: AnimKind::None,
            anim_start: Instant::now(),
            from_x: 0,
            from_y: 0,
            cur_x: 0,
            cur_y: 0,
            from_alpha: 0,
            to_alpha: 255,
            alpha: 255,
            target_x: 0,
            target_y: 0,
            card_w: 220,
            card_h: 220,
            slide_px: 260,
        }
    }

    pub fn is_ocr_busy(&self) -> bool {
        self.ocr_busy
    }

    pub fn is_animating(&self) -> bool {
        self.anim != AnimKind::None
    }

    pub fn screen_rect(&self) -> Rect {
        Rect::new(self.target_x, self.target_y, self.card_w, self.card_h)
    }

    pub fn compute_size(&mut self, max_w_logical: i32, max_h_logical: i32) -> (i32, i32) {
        let dpi = unsafe { GetDpiForSystem().max(96) };
        self.scale = dpi as f64 / 96.0;
        let px = |n: i32| (n as f64 * self.scale).round() as i32;

        let max_w = px(max_w_logical);
        let max_h = px(max_h_logical);
        let min_w = px(180);
        let min_h = px(120);

        let (width, height) = if let Some(bmp) = &self.bitmap {
            let bw = bmp.width.max(1) as f64;
            let bh = bmp.height.max(1) as f64;
            let s = (max_w as f64 / bw).min(max_h as f64 / bh);
            let w = ((bw * s).round() as i32).clamp(min_w, max_w);
            let h = ((bh * s).round() as i32).clamp(min_h, max_h);
            (w, h)
        } else {
            (px(200), px(200))
        };

        self.card_w = width;
        self.card_h = height;
        (width, height)
    }

    pub fn current_bitmap(&self) -> Option<Arc<Bitmap>> {
        self.bitmap.clone()
    }

    pub unsafe fn load_files_with_bitmap(
        &mut self,
        mut files: Vec<PathBuf>,
        cached: Option<Arc<Bitmap>>,
    ) -> bool {
        files.retain(|p| p.is_file());
        if files.is_empty() {
            return false;
        }
        self.files = files;
        self.generation = self.generation.wrapping_add(1);
        self.ocr_busy = false;
        self.retry_count = 0;
        self.flash_text.clear();
        self.hide_after_flash = false;
        KillTimer(self.hwnd, FLASH_HIDE);
        KillTimer(self.hwnd, RETRY);

        self.bitmap = cached.or_else(|| {
            self.files
                .first()
                .and_then(|path| Bitmap::load(path))
                .map(Arc::new)
        });

        if self.bitmap.is_none() {
            SetTimer(self.hwnd, RETRY, 350, 0);
        }
        true
    }

    pub unsafe fn show_animated(
        &mut self,
        target_x: i32,
        target_y: i32,
        from_x: i32,
        from_y: i32,
    ) {
        let was_visible = self.visible;
        let start_alpha = if was_visible { self.alpha } else { 0 };

        self.visible = true;
        self.pressed = false;
        self.drag_start = None;
        self.target_x = target_x;
        self.target_y = target_y;
        self.from_x = from_x;
        self.from_y = from_y;
        self.cur_x = from_x;
        self.cur_y = from_y;
        self.slide_px = (84.0 * self.scale).round() as i32;
        self.from_alpha = start_alpha;
        self.to_alpha = 255;
        self.alpha = start_alpha;

        SetLayeredWindowAttributes(self.hwnd, 0, start_alpha, LWA_ALPHA);
        SetWindowPos(
            self.hwnd,
            HWND_TOPMOST,
            self.from_x,
            self.from_y,
            self.card_w,
            self.card_h,
            SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOSENDCHANGING,
        );
        ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        repaint(self.hwnd);
        UpdateWindow(self.hwnd);

        // Start animation clock strictly AFTER initial paint so frame 0 never jumps
        self.anim = AnimKind::MoveIn;
        self.anim_start = Instant::now();
        crate::request_anim_pacer();
    }

    pub unsafe fn move_smooth(&mut self, target_x: i32, target_y: i32) {
        if !self.visible {
            return;
        }
        self.from_x = self.cur_x;
        self.from_y = self.cur_y;
        self.target_x = target_x;
        self.target_y = target_y;
        self.from_alpha = self.alpha;
        self.to_alpha = 255;
        self.anim = AnimKind::MoveIn;
        self.anim_start = Instant::now();
        crate::request_anim_pacer();
    }

    pub unsafe fn hide_to(&mut self, to_x: i32, to_y: i32) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.drag_start = None;
        self.pressed = false;
        self.menu_open = false;

        KillTimer(self.hwnd, FLASH_HIDE);
        KillTimer(self.hwnd, RETRY);

        self.anim = AnimKind::SlideOut;
        self.anim_start = Instant::now();
        self.from_x = self.cur_x;
        self.from_y = self.cur_y;
        self.target_x = to_x;
        self.target_y = to_y;
        self.from_alpha = self.alpha;
        self.to_alpha = 0;
        crate::request_anim_pacer();
    }

    pub unsafe fn hide(&mut self) {
        let tx = self.target_x + self.slide_px;
        let ty = self.target_y;
        self.hide_to(tx, ty);
    }

    unsafe fn apply_alpha(&mut self, alpha: u8) {
        if self.alpha != alpha {
            self.alpha = alpha;
            SetLayeredWindowAttributes(self.hwnd, 0, alpha, LWA_ALPHA);
        }
    }

    pub unsafe fn step_anim(&mut self) {
        let elapsed = self.anim_start.elapsed().as_secs_f64() * 1000.0;
        match self.anim {
            AnimKind::MoveIn => {
                let t = (elapsed / ANIM_IN_MS).clamp(0.0, 1.0);
                let ease = ease_out_cubic(t);
                let x = self.from_x + ((self.target_x - self.from_x) as f64 * ease).round() as i32;
                let y = self.from_y + ((self.target_y - self.from_y) as f64 * ease).round() as i32;
                let alpha = if self.from_alpha == self.to_alpha {
                    self.to_alpha
                } else {
                    let at = (t / 0.7).clamp(0.0, 1.0);
                    let ae = ease_out_cubic(at);
                    (self.from_alpha as f64
                        + (self.to_alpha as f64 - self.from_alpha as f64) * ae)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                let moved = x != self.cur_x || y != self.cur_y;
                self.cur_x = x;
                self.cur_y = y;
                self.apply_alpha(alpha);
                if moved {
                    SetWindowPos(
                        self.hwnd,
                        0,
                        x,
                        y,
                        0,
                        0,
                        SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_NOREDRAW
                            | SWP_NOCOPYBITS
                            | SWP_NOSENDCHANGING,
                    );
                }
                if t >= 1.0 {
                    self.cur_x = self.target_x;
                    self.cur_y = self.target_y;
                    self.apply_alpha(self.to_alpha);
                    self.anim = AnimKind::None;
                }
            }
            AnimKind::SlideOut => {
                let t = (elapsed / ANIM_OUT_MS).clamp(0.0, 1.0);
                let ease = ease_out_cubic(t);
                let x = self.from_x + ((self.target_x - self.from_x) as f64 * ease).round() as i32;
                let y = self.from_y + ((self.target_y - self.from_y) as f64 * ease).round() as i32;
                let alpha = (self.to_alpha as f64
                    + (self.from_alpha as f64 - self.to_alpha as f64) * (1.0 - ease))
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let moved = x != self.cur_x || y != self.cur_y;
                self.cur_x = x;
                self.cur_y = y;
                self.apply_alpha(alpha);
                if moved {
                    SetWindowPos(
                        self.hwnd,
                        0,
                        x,
                        y,
                        0,
                        0,
                        SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_NOREDRAW
                            | SWP_NOCOPYBITS
                            | SWP_NOSENDCHANGING,
                    );
                }
                if t >= 1.0 {
                    self.cur_x = self.target_x;
                    self.cur_y = self.target_y;
                    self.apply_alpha(self.to_alpha);
                    self.anim = AnimKind::None;
                    ShowWindow(self.hwnd, SW_HIDE);
                    SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA);
                    self.alpha = 255;
                }
            }
            AnimKind::None => {}
        }
    }

    pub unsafe fn trigger_copy(&self) -> Action {
        if let (Some(path), Some(bitmap)) = (self.files.first(), self.bitmap.clone()) {
            Action::Copy(path.clone(), bitmap)
        } else {
            Action::Nothing
        }
    }

    pub unsafe fn trigger_pin(&self) -> Action {
        if let Some(bitmap) = self.bitmap.clone() {
            Action::Pin(bitmap)
        } else {
            Action::Nothing
        }
    }

    pub unsafe fn trigger_ocr(&mut self) {
        if self.ocr_busy {
            return;
        }
        if let Some(path) = self.files.first().cloned() {
            self.ocr_busy = true;
            self.flash_text = "识别中…".into();
            self.hide_after_flash = false;
            KillTimer(self.hwnd, FLASH_HIDE);
            repaint(self.hwnd);
            ocr::start(self.hwnd, path, self.generation, self.ocr_tx.clone());
        }
    }

    pub unsafe fn flash(&mut self, message: impl Into<String>, auto_hide: bool) {
        self.flash_text = message.into();
        self.hide_after_flash = auto_hide;
        KillTimer(self.hwnd, FLASH_HIDE);
        SetTimer(self.hwnd, FLASH_HIDE, if auto_hide { 950 } else { 1500 }, 0);
        repaint(self.hwnd);
    }

    pub unsafe fn ocr_done(&mut self, result: ocr::OcrResult) {
        if result.generation != self.generation {
            return;
        }
        self.ocr_busy = false;
        match result.text {
            Some(text) if !text.trim().is_empty() => {
                let count = text.chars().filter(|c| !c.is_whitespace()).count();
                if clipboard::copy_text(self.hwnd, &text) {
                    self.flash(format!("已提取 {count} 字"), true);
                } else {
                    self.flash("复制失败", false);
                }
            }
            _ => self.flash("未识别到文字", false),
        }
    }

    pub unsafe fn drag_done(
        &mut self,
        generation: u64,
        dropped: bool,
        release_pos: Option<Point>,
    ) -> bool {
        self.dragging = false;
        if !self.visible || generation != self.generation {
            return false;
        }
        if dropped {
            let mut pt = Point::default();
            if GetCursorPos(&mut pt) == 0 || !self.screen_rect().contains(pt) {
                self.hide();
                return true;
            }
        }
        // Drag cancelled or dropped back on card: glide smoothly back to original corner slot
        if let Some(pos) = release_pos {
            self.cur_x = pos.x;
            self.cur_y = pos.y;
            self.alpha = 215;
            SetLayeredWindowAttributes(self.hwnd, 0, 215, LWA_ALPHA);
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                pos.x,
                pos.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOSENDCHANGING,
            );
            self.move_smooth(self.target_x, self.target_y);
        } else {
            self.apply_alpha(255);
        }
        false
    }

    pub unsafe fn timer(&mut self, timer: usize) -> bool {
        match timer {
            FLASH_HIDE => {
                KillTimer(self.hwnd, FLASH_HIDE);
                self.flash_text.clear();
                if self.hide_after_flash {
                    self.hide_after_flash = false;
                    self.hide();
                    true
                } else {
                    repaint(self.hwnd);
                    false
                }
            }
            RETRY => {
                self.retry_count += 1;
                self.bitmap = self
                    .files
                    .first()
                    .and_then(|path| Bitmap::load(path))
                    .map(Arc::new);
                if self.bitmap.is_some() || self.retry_count >= 12 {
                    KillTimer(self.hwnd, RETRY);
                }
                repaint(self.hwnd);
                false
            }
            _ => false,
        }
    }

    pub unsafe fn mouse(&mut self, msg: u32, wp: Wparam, lp: Lparam) -> Action {
        let p = point(lp);

        match msg {
            WM_MOUSEMOVE => {
                if self.dragging {
                    return Action::Nothing;
                }
                if wp & MK_LBUTTON != 0 {
                    if let Some(start) = self.drag_start {
                        let dx = p.x - start.x;
                        let dy = p.y - start.y;
                        if dx * dx + dy * dy > 25 {
                            self.drag_start = None;
                            self.pressed = false;
                            self.dragging = true;
                            self.apply_alpha(70);
                            return Action::Drag(
                                self.files.clone(),
                                self.generation,
                                self.bitmap.clone(),
                                self.card_w,
                                self.card_h,
                                start,
                            );
                        }
                    }
                }
            }

            WM_LBUTTONDOWN => {
                self.pressed = true;
                self.drag_start = Some(p);
            }

            WM_LBUTTONUP => {
                let was_pressed = self.pressed;
                self.pressed = false;
                self.drag_start = None;
                if was_pressed {
                    return Action::Click;
                }
            }

            WM_RBUTTONUP => {
                self.drag_start = None;
                self.pressed = false;
                return Action::ContextMenu;
            }

            WM_CAPTURECHANGED => {
                self.drag_start = None;
                self.pressed = false;
            }

            _ => {}
        }

        Action::Nothing
    }

    pub unsafe fn cursor(&self) {
        let id = if self.files.len() > 1 {
            32649 // IDC_HAND (clickable to expand, draggable to send all)
        } else {
            32646 // IDC_SIZEALL (drag hint)
        };
        SetCursor(LoadCursorW(0, id as *const u16));
    }

    pub unsafe fn paint(&self) {
        paint_buffered(self.hwnd, |dc, r| {
            let px = |n: i32| (n as f64 * self.scale).round() as i32;

            fill(dc, r, BG);

            if let Some(bitmap) = &self.bitmap {
                bitmap.draw(dc, r, 0);
            } else {
                let message = if self.retry_count >= 12 {
                    "无法读取图片"
                } else {
                    "正在加载…"
                };
                text(dc, r, message, px(13), WHITE);
            }

            // Stacked count badge when multiple images are collapsed into one card
            if self.files.len() > 1 {
                let w = px(54);
                let h = px(24);
                let badge = Rect::new(r.right - w - px(8), px(8), w, h);
                round_rect(dc, badge, PILL_BG, px(12));
                text(
                    dc,
                    badge,
                    &format!("{} 张", self.files.len()),
                    px(12),
                    WHITE,
                );
            }

            // Floating status toast when Copy or OCR runs
            if !self.flash_text.is_empty() {
                let w = px(136).min(r.width() - px(16));
                let h = px(30);
                let toast = Rect::new((r.width() - w) / 2, r.bottom - h - px(10), w, h);
                round_rect(dc, toast, PILL_BG, px(15));
                text(dc, toast, &self.flash_text, px(12), ACCENT);
            }
        });
    }
}

pub unsafe fn execute(
    hwnd: Hwnd,
    action: Action,
    mut with_card: impl FnMut(&mut dyn FnMut(&mut Card) -> bool) -> Option<bool>,
) -> bool {
    match action {
        Action::Nothing | Action::ContextMenu | Action::Click => false,

        Action::Drag(paths, generation, bitmap, card_w, card_h, grab_offset) => {
            ReleaseCapture();
            // Make dimmed resting card click-through during OLE drag so passing over it
            // never interrupts drop targets underneath or triggers hit-test stalls.
            let orig_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig_ex | (WS_EX_TRANSPARENT as isize));
            let (dropped, release_pos) =
                drag::start(&paths, bitmap, card_w, card_h, grab_offset);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig_ex);
            with_card(&mut |card| card.drag_done(generation, dropped, release_pos)).unwrap_or(false)
        }

        Action::Pin(bitmap) => {
            pin::open(bitmap);
            with_card(&mut |card| {
                card.hide();
                true
            })
            .unwrap_or(false)
        }

        Action::Copy(path, bitmap) => {
            let ok = clipboard::copy_image(hwnd, &path, &bitmap);
            with_card(&mut |card| {
                card.flash(if ok { "已复制" } else { "复制失败" }, ok);
                false
            });
            false
        }
    }
}
