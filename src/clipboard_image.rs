//! Clipboard screenshot import. Only explicit composer actions read the clipboard.
//! Expensive PNG encoding runs off the UI thread. Temporary PNGs are automatically
//! deleted when their TempPath owners are dropped; paths are never persisted.
use std::{
    io::Write,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};
use tempfile::TempPath;

const MAX_PIXELS: u64 = 10_000_000;
const MAX_PNG_BYTES: u64 = 8 * 1024 * 1024;

struct CaptureRequest {
    generation: u64,
    context: String,
    explicit: bool,
}

pub enum CaptureResult {
    Image { generation: u64, context: String, file: TempPath },
    Empty { generation: u64, explicit: bool },
    Failed { generation: u64, message: &'static str },
}

pub struct ClipboardCapture {
    requests: SyncSender<CaptureRequest>,
    results: Receiver<CaptureResult>,
}

fn valid_rgba(width: usize, height: usize, length: usize) -> bool {
    let pixels = width.checked_mul(height);
    pixels.is_some_and(|count|
        width > 0 && height > 0 &&
        (count as u64) <= MAX_PIXELS &&
        count.checked_mul(4) == Some(length))
}

fn png_file(width: u32, height: u32, bytes: Vec<u8>) -> Result<TempPath, &'static str> {
    if !valid_rgba(width as usize, height as usize, bytes.len()) {
        return Err("Изображение слишком велико или имеет неверный формат RGBA");
    }
    let pixels = image::RgbaImage::from_raw(width, height, bytes)
        .ok_or("Не удалось декодировать изображение из буфера")?;
    // tempfile chooses a cryptographically random filename and creates it
    // without a race. A user-owned OS temp directory is used, not the repo.
    let mut file = tempfile::Builder::new()
        .prefix("mattermost-lite-clipboard-")
        .suffix(".png")
        .tempfile()
        .map_err(|_| "Не удалось создать временный файл изображения")?;
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(file.as_file_mut(), image::ImageFormat::Png)
        .map_err(|_| "Не удалось преобразовать скриншот в PNG")?;
    file.as_file_mut().flush()
        .map_err(|_| "Не удалось записать скриншот")?;
    if file.as_file().metadata().map_err(|_| "Не удалось проверить размер PNG")?
        .len() > MAX_PNG_BYTES {
        return Err("Скриншот превышает лимит 8 МиБ");
    }
    Ok(file.into_temp_path())
}

#[cfg(windows)]
fn capture_png() -> Result<Option<TempPath>, &'static str> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|_| "Буфер обмена сейчас недоступен")?;
    // Prefer the editor's normal text paste when both formats are present.
    // Reading text does not alter the clipboard.
    if clipboard.get_text().is_ok_and(|text| !text.is_empty()) {
        return Ok(None);
    }
    let image = match clipboard.get_image() {
        Ok(image) => image,
        Err(_) => return Ok(None),
    };
    let width = u32::try_from(image.width)
        .map_err(|_| "Ширина скриншота слишком велика")?;
    let height = u32::try_from(image.height)
        .map_err(|_| "Высота скриншота слишком велика")?;
    if !valid_rgba(image.width, image.height, image.bytes.len()) {
        return Err("Скриншот больше 10 млн пикселей или повреждён");
    }
    png_file(width, height, image.bytes.into_owned()).map(Some)
}

#[cfg(not(windows))]
fn capture_png() -> Result<Option<TempPath>, &'static str> {
    // This client targets Windows. Keep the crate testable on other OSes
    // without touching an unavailable system clipboard.
    Ok(None)
}

impl ClipboardCapture {
    pub fn start() -> Self {
        let (requests, work) = mpsc::sync_channel::<CaptureRequest>(2);
        let (reply, results) = mpsc::sync_channel::<CaptureResult>(2);
        thread::spawn(move || {
            while let Ok(request) = work.recv() {
                let event = match capture_png() {
                    Ok(Some(file)) => CaptureResult::Image {
                        generation: request.generation,
                        context: request.context,
                        file,
                    },
                    Ok(None) => CaptureResult::Empty {
                        generation: request.generation,
                        explicit: request.explicit,
                    },
                    Err(message) => CaptureResult::Failed {
                        generation: request.generation,
                        message,
                    },
                };
                if reply.send(event).is_err() { break; }
            }
        });
        Self { requests, results }
    }

    pub fn request(&self, generation: u64, context: String, explicit: bool) -> bool {
        self.requests.try_send(CaptureRequest { generation, context, explicit }).is_ok()
    }

    pub fn next(&self) -> Option<CaptureResult> {
        self.results.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_oversized_and_corrupted_rgba_buffers() {
        assert!(!valid_rgba(0, 1, 0));
        assert!(!valid_rgba(5, 5, 99));
        assert!(valid_rgba(3840, 2160, 3840 * 2160 * 4));
        assert!(!valid_rgba(5000, 4000, 5000 * 4000 * 4));
        assert!(!valid_rgba(usize::MAX, 2, 0));
        assert!(png_file(2, 2, vec![0u8; 15]).is_err());
    }

    #[test]
    fn temporary_png_is_bounded_decodable_and_removed_on_drop() {
        let file = png_file(16, 8, vec![122u8; 16 * 8 * 4]).unwrap();
        let path = file.to_path_buf();
        assert_eq!(path.extension().and_then(|s| s.to_str()), Some("png"));
        let decoded = image::open(&path).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (16, 8));
        assert!(std::fs::metadata(&path).unwrap().len() <= MAX_PNG_BYTES);
        drop(file);
        assert!(!path.exists());
    }

    #[test]
    fn clipboard_requests_do_not_contain_message_or_credential_fields() {
        let request = CaptureRequest {
            generation: 42, context: "c:channel".into(), explicit: false,
        };
        assert_eq!(request.generation, 42);
        assert!(!request.explicit);
        assert_eq!(request.context, "c:channel");
    }
}
