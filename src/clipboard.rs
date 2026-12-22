use crate::bitmap::Bitmap;
use crate::win::*;

use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::copy_nonoverlapping;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static LAST_OWN_SEQ: AtomicU32 = AtomicU32::new(0);
static LAST_CLIP_HASH: AtomicU64 = AtomicU64::new(0);

pub fn is_own_sequence() -> bool {
    let seq = unsafe { GetClipboardSequenceNumber() };
    seq != 0 && seq == LAST_OWN_SEQ.load(Ordering::SeqCst)
}

pub fn has_new_bitmap_only() -> bool {
    unsafe {
        IsClipboardFormatAvailable(CF_HDROP) == 0 && IsClipboardFormatAvailable(CF_DIB) != 0
    }
}

pub fn drop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    // DROPFILES:
    // DWORD pFiles; POINT pt; BOOL fNC; BOOL fWide;
    let mut data = Vec::new();

    data.extend_from_slice(&20u32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&1i32.to_le_bytes());

    for path in paths {
        for unit in path.as_os_str().encode_wide().chain(Some(0)) {
            data.extend_from_slice(&unit.to_le_bytes());
        }
    }

    data.extend_from_slice(&0u16.to_le_bytes());

    data
}

pub unsafe fn global_bytes(data: &[u8]) -> Handle {
    let mem = GlobalAlloc(0x0042, data.len());

    if mem == 0 {
        return 0;
    }

    let ptr = GlobalLock(mem);

    if ptr.is_null() {
        GlobalFree(mem);
        return 0;
    }

    copy_nonoverlapping(data.as_ptr(), ptr.cast::<u8>(), data.len());

    GlobalUnlock(mem);
    mem
}

unsafe fn publish(hwnd: Hwnd, formats: &[(u32, &[u8])]) -> bool {
    let mut handles = Vec::new();

    for &(format, bytes) in formats {
        let handle = global_bytes(bytes);

        if handle == 0 {
            for (_, h) in handles {
                GlobalFree(h);
            }

            return false;
        }

        handles.push((format, handle));
    }

    let mut opened = false;

    for _ in 0..8 {
        if OpenClipboard(hwnd) != 0 {
            opened = true;
            break;
        }

        thread::sleep(Duration::from_millis(10));
    }

    if !opened {
        for (_, h) in handles {
            GlobalFree(h);
        }

        return false;
    }

    let cleared = EmptyClipboard() != 0;
    let mut success = cleared;

    for (format, handle) in handles {
        if !cleared || SetClipboardData(format, handle) == 0 {
            GlobalFree(handle);
            success = false;
        }
    }

    CloseClipboard();
    if success {
        LAST_OWN_SEQ.store(GetClipboardSequenceNumber(), Ordering::SeqCst);
    }
    success
}

pub fn copy_image(
    hwnd: Hwnd,
    path: &PathBuf,
    bitmap: &Bitmap,
) -> bool {
    let files = drop_bytes(std::slice::from_ref(path));
    let dib = bitmap.dib_bytes();

    unsafe {
        publish(
            hwnd,
            &[
                (CF_HDROP, files.as_slice()),
                (CF_DIB, dib.as_slice()),
            ],
        )
    }
}

pub fn copy_text(hwnd: Hwnd, text: &str) -> bool {
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect();

    unsafe {
        publish(hwnd, &[(CF_UNICODETEXT, bytes.as_slice())])
    }
}

fn read_dib_bytes() -> Option<Vec<u8>> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) != 0 || IsClipboardFormatAvailable(CF_DIB) == 0 {
            return None;
        }

        let mut opened = false;
        for _ in 0..6 {
            if OpenClipboard(0) != 0 {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        if !opened {
            return None;
        }

        let handle = GetClipboardData(CF_DIB);
        let result = if handle != 0 {
            let size = GlobalSize(handle);
            let ptr = GlobalLock(handle);
            let out = if !ptr.is_null() && size >= 40 {
                let mut buf = vec![0u8; size];
                copy_nonoverlapping(ptr.cast::<u8>(), buf.as_mut_ptr(), size);
                Some(buf)
            } else {
                None
            };
            if !ptr.is_null() {
                GlobalUnlock(handle);
            }
            out
        } else {
            None
        };

        CloseClipboard();
        result
    }
}

fn dib_to_bmp_file(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    if header_size < 40 || (header_size as usize) > dib.len() {
        return None;
    }
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?);

    let color_table_entries = if clr_used > 0 {
        clr_used
    } else if bit_count <= 8 {
        1u32 << bit_count
    } else {
        0
    };
    let bitfields_extra = if header_size == 40 && compression == 3 {
        12u32
    } else {
        0
    };

    let pixel_offset = 14u32
        .checked_add(header_size)?
        .checked_add(bitfields_extra)?
        .checked_add(color_table_entries.checked_mul(4)?)?;
    let total_size = 14u32.checked_add(dib.len() as u32)?;

    let mut bmp = Vec::with_capacity(total_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&total_size.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

fn quick_fingerprint(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ (bytes.len() as u64);
    let step = (bytes.len() / 2048).max(1);
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += step;
    }
    h
}

fn prune_cache(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("png")) {
                let m = e.metadata().ok()?.modified().ok()?;
                Some((p, m))
            } else {
                None
            }
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by(|a, b| b.1.cmp(&a.1));
    for (p, _) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(p);
    }
}

pub fn save_clipboard_image_png(cache_dir: &Path) -> Option<PathBuf> {
    let dib = read_dib_bytes()?;
    let fp = quick_fingerprint(&dib);
    if fp == LAST_CLIP_HASH.swap(fp, Ordering::SeqCst) {
        return None;
    }

    let bmp = dib_to_bmp_file(&dib)?;
    let img = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).ok()?;
    if img.width() < 16 || img.height() < 16 {
        return None;
    }

    let _ = fs::create_dir_all(cache_dir);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = cache_dir.join(format!("clip_{ms}.png"));
    img.save_with_format(&path, image::ImageFormat::Png).ok()?;
    prune_cache(cache_dir, 30);
    Some(path)
}
