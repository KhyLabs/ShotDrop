use crate::bitmap::Bitmap;
use crate::win::*;

use std::sync::Arc;

const CLASS: &str = "ShotDrop.Pin";

struct Pin {
    bitmap: Arc<Bitmap>,
    base_w: i32,
    base_h: i32,
    zoom: f64,
    drag: Option<(Point, Rect)>,
}

pub unsafe fn register() -> bool {
    register_class(CLASS, window_proc)
}

pub fn open(bitmap: Arc<Bitmap>) {
    unsafe {
        let area = work_area();

        let scale = (area.width() as f64 * 0.65 / bitmap.width as f64)
            .min(area.height() as f64 * 0.75 / bitmap.height as f64)
            .min(1.0);

        let w = ((bitmap.width as f64 * scale).round() as i32).max(1);
        let h = ((bitmap.height as f64 * scale).round() as i32).max(1);

        let rect = Rect::new(
            area.left + (area.width() - w) / 2,
            area.top + (area.height() - h) / 2,
            w,
            h,
        );

        let hwnd = create_window(
            CLASS,
            "ShotDrop",
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            WS_POPUP,
            rect,
        );

        if hwnd == 0 {
            return;
        }

        let state = Box::new(Pin {
            bitmap,
            base_w: w,
            base_h: h,
            zoom: 1.0,
            drag: None,
        });

        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            Box::into_raw(state) as isize,
        );

        rounded(hwnd);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wp: Wparam,
    lp: Lparam,
) -> Lresult {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pin;

    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }

    match msg {
        WM_ERASEBKGND => return 1,

        WM_PAINT => {
            let bitmap = (*ptr).bitmap.clone();

            paint_buffered(hwnd, |dc, r| {
                fill(dc, r, rgb(30, 30, 30));
                bitmap.draw(dc, r, 0);
            });

            return 0;
        }

        WM_LBUTTONDOWN => {
            let mut cursor = Point::default();
            let mut rect = Rect::default();

            GetCursorPos(&mut cursor);
            GetWindowRect(hwnd, &mut rect);

            (*ptr).drag = Some((cursor, rect));

            SetCapture(hwnd);
            return 0;
        }

        WM_MOUSEMOVE if wp & MK_LBUTTON != 0 => {
            if let Some((start, rect)) = (*ptr).drag {
                let mut cursor = Point::default();
                GetCursorPos(&mut cursor);

                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    rect.left + cursor.x - start.x,
                    rect.top + cursor.y - start.y,
                    rect.width(),
                    rect.height(),
                    SWP_NOACTIVATE,
                );
            }

            return 0;
        }

        WM_LBUTTONUP => {
            (*ptr).drag = None;
            ReleaseCapture();
            return 0;
        }

        WM_CAPTURECHANGED => {
            (*ptr).drag = None;
            return 0;
        }

        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as f64 / 120.0;

            let zoom = ((*ptr).zoom * 1.12f64.powf(delta))
                .clamp(0.25, 4.0);

            (*ptr).zoom = zoom;

            let w = (((*ptr).base_w as f64 * zoom).round() as i32).max(1);
            let h = (((*ptr).base_h as f64 * zoom).round() as i32).max(1);

            let mut old = Rect::default();
            GetWindowRect(hwnd, &mut old);

            let p = point(lp);

            let fx = (p.x - old.left) as f64 / old.width().max(1) as f64;
            let fy = (p.y - old.top) as f64 / old.height().max(1) as f64;

            let x = p.x - (fx * w as f64).round() as i32;
            let y = p.y - (fy * h as f64).round() as i32;

            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE,
            );

            repaint(hwnd);
            return 0;
        }

        WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_CLOSE => {
            DestroyWindow(hwnd);
            return 0;
        }

        WM_KEYDOWN if wp == VK_ESCAPE => {
            DestroyWindow(hwnd);
            return 0;
        }

        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));

            return DefWindowProcW(hwnd, msg, wp, lp);
        }

        _ => {}
    }

    DefWindowProcW(hwnd, msg, wp, lp)
}