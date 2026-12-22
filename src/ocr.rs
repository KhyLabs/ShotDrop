use crate::win::{
    Hwnd, PostMessageW, RoInitialize, RoUninitialize, WM_OCR_DONE,
};

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;

use windows::core::{Error, HSTRING, HRESULT, Result};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};

pub struct OcrResult {
    pub generation: u64,
    pub text: Option<String>,
}

macro_rules! wait_async {
    ($operation:expr) => {{
        $operation?.get()?
    }};
}

fn engine() -> Result<OcrEngine> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }

    for tag in ["zh-Hans-CN", "en-US"] {
        if let Ok(language) = Language::CreateLanguage(&HSTRING::from(tag)) {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language) {
                return Ok(engine);
            }
        }
    }

    Err(Error::new(
        HRESULT(-2147467259i32),
        "No supported Windows OCR language is installed",
    ))
}

fn recognize(path: PathBuf) -> Result<String> {
    let engine = engine()?;

    let path = HSTRING::from(path.to_string_lossy().as_ref());

    let file = wait_async!(StorageFile::GetFileFromPathAsync(&path));

    let stream = wait_async!(file.OpenAsync(FileAccessMode::Read));

    let decoder = wait_async!(BitmapDecoder::CreateAsync(&stream));

    let bitmap = wait_async!(
        decoder.GetSoftwareBitmapConvertedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
        )
    );

    let result = wait_async!(engine.RecognizeAsync(&bitmap));

    let mut lines = Vec::new();

    for line in result.Lines()? {
        let text = line.Text()?.to_string();

        if !text.trim().is_empty() {
            lines.push(text);
        }
    }

    Ok(lines.join("\r\n"))
}

pub fn start(
    hwnd: Hwnd,
    path: PathBuf,
    generation: u64,
    tx: Sender<OcrResult>,
) {
    thread::spawn(move || {
        let initialized = unsafe { RoInitialize(1) >= 0 };

        let text = if initialized {
            let result = recognize(path).ok();

            unsafe {
                RoUninitialize();
            }

            result
        } else {
            None
        };

        if tx.send(OcrResult { generation, text }).is_ok() {
            unsafe {
                PostMessageW(hwnd, WM_OCR_DONE, 0, 0);
            }
        }
    });
}