use crate::bitmap::Bitmap;
use crate::clipboard::{drop_bytes, global_bytes};
use crate::win::*;

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::zeroed;
use std::path::PathBuf;
use std::ptr::{null_mut, write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const GHOST_CLASS: &str = "ShotDrop.DragGhost";

struct GhostState {
    hwnd: Hwnd,
    bitmap: Option<Arc<Bitmap>>,
    grab_x: i32,
    grab_y: i32,
    last_x: i32,
    last_y: i32,
}

thread_local! {
    static GHOST: RefCell<Option<GhostState>> = const { RefCell::new(None) };
}

unsafe extern "system" fn ghost_proc(
    hwnd: Hwnd,
    msg: u32,
    wp: Wparam,
    lp: Lparam,
) -> Lresult {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            GHOST.with(|slot| {
                if let Some(state) = slot.borrow().as_ref() {
                    if state.hwnd == hwnd {
                        paint_buffered(hwnd, |dc, r| {
                            fill(dc, r, rgb(24, 24, 24));
                            if let Some(bmp) = &state.bitmap {
                                bmp.draw(dc, r, 0);
                            }
                        });
                    }
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub unsafe fn register() -> bool {
    register_class(GHOST_CLASS, ghost_proc)
}

unsafe fn update_ghost_pos() {
    let mut pt = Point::default();
    if GetCursorPos(&mut pt) == 0 {
        return;
    }
    GHOST.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            let x = pt.x - state.grab_x;
            let y = pt.y - state.grab_y;
            if x != state.last_x || y != state.last_y {
                state.last_x = x;
                state.last_y = y;
                SetWindowPos(
                    state.hwnd,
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
        }
    });
}

const DRAGDROP_S_DROP: Hr = 0x00040100;
const DRAGDROP_S_CANCEL: Hr = 0x00040101;
const DRAGDROP_S_USEDEFAULTCURSORS: Hr = 0x00040102;

const DV_E_FORMATETC: Hr = 0x80040064u32 as i32;
const OLE_E_ADVISENOTSUPPORTED: Hr = 0x80040003u32 as i32;
const DATA_S_SAMEFORMATETC: Hr = 0x00040130;

const TYMED_HGLOBAL: u32 = 1;
const DVASPECT_CONTENT: u32 = 1;
const DATADIR_GET: u32 = 1;
const DROPEFFECT_COPY: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}

const fn iid(a: u32) -> Guid {
    Guid {
        a,
        b: 0,
        c: 0,
        d: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
    }
}

const IID_UNKNOWN: Guid = iid(0);
const IID_DATA: Guid = iid(0x10e);
const IID_SOURCE: Guid = iid(0x121);
const IID_ENUM: Guid = iid(0x103);

#[repr(C)]
#[derive(Clone, Copy)]
struct Format {
    cf: u16,
    target: *mut c_void,
    aspect: u32,
    index: i32,
    tymed: u32,
}

impl Format {
    fn files() -> Self {
        Self {
            cf: CF_HDROP as u16,
            target: null_mut(),
            aspect: DVASPECT_CONTENT,
            index: -1,
            tymed: TYMED_HGLOBAL,
        }
    }
}

#[repr(C)]
struct Medium {
    tymed: u32,
    global: Handle,
    release: *mut c_void,
}

type Ptr = *mut c_void;
type Query = unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> Hr;
type Ref = unsafe extern "system" fn(Ptr) -> u32;

#[repr(C)]
struct DataVtbl {
    query: Query,
    add_ref: Ref,
    release: Ref,

    get_data: unsafe extern "system" fn(
        Ptr, *const Format, *mut Medium,
    ) -> Hr,

    get_data_here: unsafe extern "system" fn(
        Ptr, *const Format, *mut Medium,
    ) -> Hr,

    query_get_data: unsafe extern "system" fn(
        Ptr, *const Format,
    ) -> Hr,

    canonical: unsafe extern "system" fn(
        Ptr, *const Format, *mut Format,
    ) -> Hr,

    set_data: unsafe extern "system" fn(
        Ptr, *const Format, *const Medium, Bool,
    ) -> Hr,

    enum_formats: unsafe extern "system" fn(
        Ptr, u32, *mut Ptr,
    ) -> Hr,

    advise: unsafe extern "system" fn(
        Ptr, *const Format, u32, Ptr, *mut u32,
    ) -> Hr,

    unadvise: unsafe extern "system" fn(Ptr, u32) -> Hr,
    enum_advise: unsafe extern "system" fn(Ptr, *mut Ptr) -> Hr,
}

#[repr(C)]
struct SourceVtbl {
    query: Query,
    add_ref: Ref,
    release: Ref,
    continue_drag: unsafe extern "system" fn(Ptr, Bool, u32) -> Hr,
    feedback: unsafe extern "system" fn(Ptr, u32) -> Hr,
}

#[repr(C)]
struct EnumVtbl {
    query: Query,
    add_ref: Ref,
    release: Ref,

    next: unsafe extern "system" fn(
        Ptr, u32, *mut Format, *mut u32,
    ) -> Hr,

    skip: unsafe extern "system" fn(Ptr, u32) -> Hr,
    reset: unsafe extern "system" fn(Ptr) -> Hr,
    clone_enum: unsafe extern "system" fn(Ptr, *mut Ptr) -> Hr,
}

#[repr(C)]
struct Data {
    vtbl: &'static DataVtbl,
    refs: AtomicU32,
    bytes: Vec<u8>,
}

#[repr(C)]
struct Source {
    vtbl: &'static SourceVtbl,
    refs: AtomicU32,
}

#[repr(C)]
struct Enumerator {
    vtbl: &'static EnumVtbl,
    refs: AtomicU32,
    pos: u32,
}

macro_rules! unknown {
    ($ty:ty, $iid:expr, $query:ident, $add:ident, $release:ident) => {
        unsafe extern "system" fn $query(
            this: Ptr,
            id: *const Guid,
            out: *mut Ptr,
        ) -> Hr {
            if id.is_null() || out.is_null() {
                return E_POINTER;
            }

            *out = null_mut();

            if *id == IID_UNKNOWN || *id == $iid {
                *out = this;
                $add(this);
                S_OK
            } else {
                E_NOINTERFACE
            }
        }

        unsafe extern "system" fn $add(this: Ptr) -> u32 {
            let obj = &*this.cast::<$ty>();
            obj.refs.fetch_add(1, Ordering::Relaxed) + 1
        }

        unsafe extern "system" fn $release(this: Ptr) -> u32 {
            let obj = &*this.cast::<$ty>();
            let left = obj.refs.fetch_sub(1, Ordering::AcqRel) - 1;

            if left == 0 {
                drop(Box::from_raw(this.cast::<$ty>()));
            }

            left
        }
    };
}

unknown!(Data, IID_DATA, data_query, data_add, data_release);
unknown!(Source, IID_SOURCE, source_query, source_add, source_release);
unknown!(Enumerator, IID_ENUM, enum_query, enum_add, enum_release);

unsafe extern "system" fn query_get_data(
    _: Ptr,
    format: *const Format,
) -> Hr {
    if format.is_null() {
        return E_POINTER;
    }

    let f = &*format;

    if f.cf == CF_HDROP as u16
        && f.aspect == DVASPECT_CONTENT
        && f.index == -1
        && f.tymed & TYMED_HGLOBAL != 0
    {
        S_OK
    } else {
        DV_E_FORMATETC
    }
}

unsafe extern "system" fn get_data(
    this: Ptr,
    format: *const Format,
    out: *mut Medium,
) -> Hr {
    if out.is_null() {
        return E_POINTER;
    }

    let hr = query_get_data(this, format);

    if hr != S_OK {
        return hr;
    }

    let data = &*this.cast::<Data>();
    let global = global_bytes(&data.bytes);

    if global == 0 {
        return E_OUTOFMEMORY;
    }

    write(
        out,
        Medium {
            tymed: TYMED_HGLOBAL,
            global,
            release: null_mut(),
        },
    );

    S_OK
}

unsafe extern "system" fn get_data_here(
    _: Ptr,
    _: *const Format,
    _: *mut Medium,
) -> Hr {
    E_NOTIMPL
}

unsafe extern "system" fn canonical(
    _: Ptr,
    input: *const Format,
    out: *mut Format,
) -> Hr {
    if input.is_null() || out.is_null() {
        return E_POINTER;
    }

    *out = *input;
    (*out).target = null_mut();

    DATA_S_SAMEFORMATETC
}

unsafe extern "system" fn set_data(
    _: Ptr,
    _: *const Format,
    _: *const Medium,
    _: Bool,
) -> Hr {
    E_NOTIMPL
}

fn new_enum(pos: u32) -> Ptr {
    Box::into_raw(Box::new(Enumerator {
        vtbl: &ENUM_VTBL,
        refs: AtomicU32::new(1),
        pos,
    }))
    .cast()
}

unsafe extern "system" fn enum_formats(
    _: Ptr,
    direction: u32,
    out: *mut Ptr,
) -> Hr {
    if out.is_null() {
        return E_POINTER;
    }

    *out = null_mut();

    if direction != DATADIR_GET {
        return E_NOTIMPL;
    }

    *out = new_enum(0);
    S_OK
}

unsafe extern "system" fn advise(
    _: Ptr,
    _: *const Format,
    _: u32,
    _: Ptr,
    _: *mut u32,
) -> Hr {
    OLE_E_ADVISENOTSUPPORTED
}

unsafe extern "system" fn unadvise(_: Ptr, _: u32) -> Hr {
    OLE_E_ADVISENOTSUPPORTED
}

unsafe extern "system" fn enum_advise(_: Ptr, out: *mut Ptr) -> Hr {
    if !out.is_null() {
        *out = null_mut();
    }

    OLE_E_ADVISENOTSUPPORTED
}

unsafe extern "system" fn enum_next(
    this: Ptr,
    count: u32,
    out: *mut Format,
    fetched: *mut u32,
) -> Hr {
    if out.is_null() || (count != 1 && fetched.is_null()) {
        return E_POINTER;
    }

    let obj = &mut *this.cast::<Enumerator>();

    let n = if count > 0 && obj.pos == 0 {
        *out = Format::files();
        obj.pos = 1;
        1
    } else {
        0
    };

    if !fetched.is_null() {
        *fetched = n;
    }

    if n == count {
        S_OK
    } else {
        S_FALSE
    }
}

unsafe extern "system" fn enum_skip(
    this: Ptr,
    count: u32,
) -> Hr {
    let obj = &mut *this.cast::<Enumerator>();
    let available = 1 - obj.pos;

    obj.pos += count.min(available);

    if count <= available {
        S_OK
    } else {
        S_FALSE
    }
}

unsafe extern "system" fn enum_reset(this: Ptr) -> Hr {
    (*this.cast::<Enumerator>()).pos = 0;
    S_OK
}

unsafe extern "system" fn enum_clone(
    this: Ptr,
    out: *mut Ptr,
) -> Hr {
    if out.is_null() {
        return E_POINTER;
    }

    *out = new_enum((*this.cast::<Enumerator>()).pos);
    S_OK
}

unsafe extern "system" fn continue_drag(
    _: Ptr,
    escape: Bool,
    keys: u32,
) -> Hr {
    if escape != 0 {
        DRAGDROP_S_CANCEL
    } else if keys & 1 == 0 {
        DRAGDROP_S_DROP
    } else {
        S_OK
    }
}

unsafe extern "system" fn feedback(_: Ptr, _: u32) -> Hr {
    DRAGDROP_S_USEDEFAULTCURSORS
}

static DATA_VTBL: DataVtbl = DataVtbl {
    query: data_query,
    add_ref: data_add,
    release: data_release,
    get_data,
    get_data_here,
    query_get_data,
    canonical,
    set_data,
    enum_formats,
    advise,
    unadvise,
    enum_advise,
};

static SOURCE_VTBL: SourceVtbl = SourceVtbl {
    query: source_query,
    add_ref: source_add,
    release: source_release,
    continue_drag,
    feedback,
};

static ENUM_VTBL: EnumVtbl = EnumVtbl {
    query: enum_query,
    add_ref: enum_add,
    release: enum_release,
    next: enum_next,
    skip: enum_skip,
    reset: enum_reset,
    clone_enum: enum_clone,
};

pub fn start(
    paths: &[PathBuf],
    bitmap: Option<Arc<Bitmap>>,
    card_w: i32,
    card_h: i32,
    grab_offset: Point,
) -> (bool, Option<Point>) {
    if paths.is_empty() {
        return (false, None);
    }

    let data: Ptr = Box::into_raw(Box::new(Data {
        vtbl: &DATA_VTBL,
        refs: AtomicU32::new(1),
        bytes: drop_bytes(paths),
    }))
    .cast();

    let source: Ptr = Box::into_raw(Box::new(Source {
        vtbl: &SOURCE_VTBL,
        refs: AtomicU32::new(1),
    }))
    .cast();

    unsafe {
        // Compute click-through rounded ghost thumbnail dimensions & cursor anchor
        let gw = ((card_w as f64) * 0.85).round().max(64.0) as i32;
        let gh = ((card_h as f64) * 0.85).round().max(64.0) as i32;
        let gx_off = ((grab_offset.x as f64) * 0.85)
            .round()
            .clamp(12.0, (gw - 12).max(12) as f64) as i32;
        let gy_off = ((grab_offset.y as f64) * 0.85)
            .round()
            .clamp(12.0, (gh - 12).max(12) as f64) as i32;

        let mut pt = Point::default();
        GetCursorPos(&mut pt);
        let start_x = pt.x - gx_off;
        let start_y = pt.y - gy_off;

        // Run ghost window on its OWN dedicated VSync thread so blocking OLE COM RPCs
        // (IDropTarget::DragEnter/DragLeave when crossing window borders) NEVER stall cursor tracking!
        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let ready_t = ready.clone();

        let ghost_thread = thread::Builder::new()
            .name("ShotDrop.DragGhost".into())
            .spawn(move || -> Option<Point> {
                let ghost_hwnd = create_window(
                    GHOST_CLASS,
                    "",
                    WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_LAYERED
                        | WS_EX_TRANSPARENT,
                    WS_POPUP,
                    Rect::new(start_x, start_y, gw, gh),
                );
                if ghost_hwnd == 0 {
                    ready_t.store(true, Ordering::Release);
                    return None;
                }

                rounded(ghost_hwnd);
                SetLayeredWindowAttributes(ghost_hwnd, 0, 215, LWA_ALPHA);
                GHOST.with(|slot| {
                    *slot.borrow_mut() = Some(GhostState {
                        hwnd: ghost_hwnd,
                        bitmap,
                        grab_x: gx_off,
                        grab_y: gy_off,
                        last_x: start_x,
                        last_y: start_y,
                    });
                });
                ShowWindow(ghost_hwnd, SW_SHOWNOACTIVATE);
                repaint(ghost_hwnd);
                UpdateWindow(ghost_hwnd);
                ready_t.store(true, Ordering::Release);

                let mut msg: Msg = zeroed();
                while !stop_t.load(Ordering::Acquire) {
                    while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    update_ghost_pos();
                    if DwmFlush() < 0 {
                        thread::sleep(Duration::from_millis(4));
                    }
                }

                let final_pos = GHOST.with(|slot| {
                    slot.borrow_mut().take().map(|state| {
                        DestroyWindow(state.hwnd);
                        Point {
                            x: state.last_x,
                            y: state.last_y,
                        }
                    })
                });
                while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                final_pos
            })
            .ok();

        if ghost_thread.is_some() {
            for _ in 0..40 {
                if ready.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
        }

        let mut effect = 0;

        let hr = DoDragDrop(
            data,
            source,
            DROPEFFECT_COPY,
            &mut effect,
        );

        stop.store(true, Ordering::Release);
        let release_pos = ghost_thread.and_then(|h| h.join().ok().flatten());

        data_release(data);
        source_release(source);

        (hr == DRAGDROP_S_DROP && effect != 0, release_pos)
    }
}