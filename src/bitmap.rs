use crate::win::*;
use std::path::Path;
use std::ptr::null_mut;

pub struct Bitmap {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl Bitmap {
    pub fn content_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325
            ^ ((self.width as u64) << 32)
            ^ (self.height as u64);
        let len = self.pixels.len();
        let step = ((len / 1024).max(1) + 3) & !3;
        let mut i = 0;
        while i + 2 < len {
            let v = (self.pixels[i] as u64)
                | ((self.pixels[i + 1] as u64) << 8)
                | ((self.pixels[i + 2] as u64) << 16);
            h ^= v;
            h = h.wrapping_mul(0x100000001b3);
            i += step;
        }
        h
    }

    pub fn load(path: &Path) -> Option<Self> {
        Self::load_image_crate(path).or_else(|| Self::load_winrt(path))
    }

    fn load_image_crate(path: &Path) -> Option<Self> {
        use image::ImageDecoder;
        let reader = image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?;
        let mut decoder = reader.into_decoder().ok()?;
        let orientation = decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut dyn_img = image::DynamicImage::from_decoder(decoder).ok()?;
        dyn_img.apply_orientation(orientation);
        let image = dyn_img.into_rgba8();

        let width = i32::try_from(image.width()).ok()?;
        let height = i32::try_from(image.height()).ok()?;

        if width == 0 || height == 0 {
            return None;
        }

        let mut pixels = image.into_raw();

        // Convert RGBA to opaque BGRA for GDI.
        for p in pixels.chunks_exact_mut(4) {
            let a = p[3] as u32;

            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            }

            p.swap(0, 2);
            p[3] = 255;
        }

        Some(Self {
            width,
            height,
            pixels,
        })
    }

    fn load_winrt(path: &Path) -> Option<Self> {
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            let initialized = unsafe { RoInitialize(1) >= 0 };
            let res = if initialized {
                let r = Self::decode_winrt(&path).ok();
                unsafe { RoUninitialize() };
                r
            } else {
                None
            };
            res
        })
        .join()
        .ok()
        .flatten()
    }

    fn decode_winrt(path: &Path) -> windows::core::Result<Self> {
        use windows::core::HSTRING;
        use windows::Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
            ColorManagementMode, ExifOrientationMode,
        };
        use windows::Storage::{FileAccessMode, StorageFile};

        let hpath = HSTRING::from(path.to_string_lossy().as_ref());
        let file = StorageFile::GetFileFromPathAsync(&hpath)?.get()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;

        let width = decoder.OrientedPixelWidth()? as i32;
        let height = decoder.OrientedPixelHeight()? as i32;
        if width <= 0 || height <= 0 {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(-2147467259i32),
                "Empty bitmap",
            ));
        }

        let transform = BitmapTransform::new()?;
        let provider = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;
        let raw = provider.DetachPixelData()?;
        let mut pixels = raw.as_slice().to_vec();

        if pixels.len() < (width as usize) * (height as usize) * 4 {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(-2147467259i32),
                "Truncated pixel buffer",
            ));
        }

        // Composite BGRA onto opaque white for GDI.
        for p in pixels.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
                }
            }
            p[3] = 255;
        }

        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn fit(&self, bounds: Rect) -> Rect {
        let scale = (bounds.width() as f64 / self.width as f64)
            .min(bounds.height() as f64 / self.height as f64);

        let w = ((self.width as f64 * scale).round() as i32).max(1);
        let h = ((self.height as f64 * scale).round() as i32).max(1);

        Rect::new(
            bounds.left + (bounds.width() - w) / 2,
            bounds.top + (bounds.height() - h) / 2,
            w,
            h,
        )
    }

    pub unsafe fn draw(&self, dc: Hdc, bounds: Rect, radius: i32) {
        let r = self.fit(bounds);
        let header = BitmapHeader::new(self.width, -self.height);

        let region = if radius > 0 {
            CreateRoundRectRgn(
                r.left,
                r.top,
                r.right + 1,
                r.bottom + 1,
                radius,
                radius,
            )
        } else {
            0
        };

        if region != 0 {
            SelectClipRgn(dc, region);
        }

        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());

        StretchDIBits(
            dc,
            r.left,
            r.top,
            r.width(),
            r.height(),
            0,
            0,
            self.width,
            self.height,
            self.pixels.as_ptr().cast(),
            &header,
            0,
            SRCCOPY,
        );

        if region != 0 {
            SelectClipRgn(dc, 0);
            DeleteObject(region);
        }
    }

    pub fn dib_bytes(&self) -> Vec<u8> {
        let header = BitmapHeader::new(self.width, self.height);

        let mut data = Vec::with_capacity(40 + self.pixels.len());

        unsafe {
            data.extend_from_slice(std::slice::from_raw_parts(
                &header as *const _ as *const u8,
                40,
            ));
        }

        // Classic CF_DIB uses bottom-up scanlines.
        let stride = self.width as usize * 4;

        for row in self.pixels.chunks_exact(stride).rev() {
            data.extend_from_slice(row);
        }

        data
    }
}