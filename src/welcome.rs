use crate::win::*;

const CLASS: &str = "ShotDrop.Welcome";
const CLOSE_TIMER: usize = 1;

pub unsafe fn register() -> bool {
    register_class(CLASS, window_proc)
}

pub unsafe fn show() {
    let area = work_area();
    let dpi = GetDpiForSystem().max(96);
    let scale = dpi as f64 / 96.0;
    let px = |n: i32| (n as f64 * scale).round() as i32;

    let w = px(310);
    let h = px(108);
    let margin = px(16);
    let x = area.right - w - margin;
    let y = area.bottom - h - margin;

    let hwnd = create_window(
        CLASS,
        "ShotDrop",
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        Rect::new(x, y, w, h),
    );
    if hwnd == 0 {
        return;
    }

    rounded(hwnd);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    SetTimer(hwnd, CLOSE_TIMER, 7000, 0);
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wp: Wparam,
    lp: Lparam,
) -> Lresult {
    match msg {
        WM_MOUSEACTIVATE => return 3, // MA_NOACTIVATE
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let dpi = GetDpiForWindow(hwnd).max(96);
            let scale = dpi as f64 / 96.0;
            let px = |n: i32| (n as f64 * scale).round() as i32;

            paint_buffered(hwnd, |dc, r| {
                fill(dc, r, rgb(24, 26, 32));

                // Left accent stripe
                let bar = Rect::new(px(12), px(16), px(4), r.height() - px(32));
                round_rect(dc, bar, rgb(92, 184, 255), px(4));

                let title_rect = Rect::new(px(26), px(14), r.width() - px(38), px(26));
                text(dc, title_rect, "ShotDrop 已就绪", px(16), rgb(245, 248, 255));

                let line1 = Rect::new(px(26), px(44), r.width() - px(38), px(22));
                text(
                    dc,
                    line1,
                    "现在试试 Win + Shift + S 截张图",
                    px(13),
                    rgb(210, 218, 230),
                );

                let line2 = Rect::new(px(26), px(68), r.width() - px(38), px(22));
                text(
                    dc,
                    line2,
                    "托盘图标在右下角 ^ 隐藏栏，右键可设置",
                    px(12),
                    rgb(135, 205, 255),
                );
            });
            return 0;
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            DestroyWindow(hwnd);
            return 0;
        }
        WM_TIMER if wp == CLOSE_TIMER => {
            KillTimer(hwnd, CLOSE_TIMER);
            DestroyWindow(hwnd);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
