//! Bounded, offline thumbnails for files staged in the composer.
//! This never uploads local file content, keeps file paths in RAM only,
//! and performs expensive image decoding outside the egui render thread.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

const MAX_INPUT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PIXELS: u64 = 12_000_000;
const THUMB_WIDTH: u32 = 160;
const THUMB_HEIGHT: u32 = 112;
const QUEUE_LIMIT: usize = 8;

pub struct PreviewPixels {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

pub struct LocalPreviewer {
    tx: SyncSender<PathBuf>,
    rx: Receiver<(PathBuf, Option<PreviewPixels>)>,
}

pub fn may_preview(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase()).as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif")
    )
}

fn decode(path: &Path) -> Option<PreviewPixels> {
    if !may_preview(path) { return None; }
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_INPUT_BYTES {
        return None;
    }
    // Sniff actual file content; don't trust extensions alone.
    let header = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    if !matches!(header.format(), Some(
        image::ImageFormat::Png | image::ImageFormat::Jpeg |
        image::ImageFormat::WebP | image::ImageFormat::Gif
    )) { return None; }
    let (width, height) = header.into_dimensions().ok()?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    // All potentially expensive work happens on the dedicated preview thread.
    // For GIFs this is only a static first-frame thumbnail.
    let decoded = image::ImageReader::open(path).ok()?
        .with_guessed_format().ok()?.decode().ok()?;
    let thumbnail = decoded.thumbnail(THUMB_WIDTH, THUMB_HEIGHT).to_rgba8();
    Some(PreviewPixels {
        size: [thumbnail.width() as usize, thumbnail.height() as usize],
        rgba: thumbnail.into_raw(),
    })
}

/// Decode a server image or original-file fallback off the UI thread.
/// The input may be larger than Mattermost's thumbnail (for instance 5000px
/// phone photos); the resulting texture is always at most 320 by 240 pixels.
pub fn decode_remote_thumbnail(bytes: &[u8]) -> Option<PreviewPixels> {
    if bytes.is_empty() || bytes.len() > 6 * 1024 * 1024 { return None; }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(
        image::ImageFormat::Png | image::ImageFormat::Jpeg |
        image::ImageFormat::WebP | image::ImageFormat::Gif
    )) { return None; }
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 ||
        width > 12_000 || height > 12_000 ||
        u64::from(width) * u64::from(height) > 24_000_000 { return None; }
    let thumbnail = image::load_from_memory(bytes).ok()?
        .thumbnail(320, 240).to_rgba8();
    Some(PreviewPixels {
        size: [thumbnail.width() as usize, thumbnail.height() as usize],
        rgba: thumbnail.into_raw(),
    })
}

/// Decode an authenticated server image for modal viewing off the UI thread.
pub fn decode_large_image(bytes: &[u8]) -> Option<PreviewPixels> {
    if bytes.is_empty() || bytes.len() > 12 * 1024 * 1024 { return None; }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(
        image::ImageFormat::Png | image::ImageFormat::Jpeg |
        image::ImageFormat::WebP | image::ImageFormat::Gif
    )) { return None; }
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 ||
        u64::from(width) * u64::from(height) > 24_000_000 { return None; }
    // Animation deliberately uses the first frame for predictable RAM.
    let decoded = image::load_from_memory(bytes).ok()?;
    let scaled = decoded.thumbnail(1200, 900).to_rgba8();
    Some(PreviewPixels {
        size: [scaled.width() as usize, scaled.height() as usize],
        rgba: scaled.into_raw(),
    })
}

impl LocalPreviewer {
    pub fn start() -> Self {
        let (tx, jobs) = mpsc::sync_channel::<PathBuf>(QUEUE_LIMIT);
        let (results, rx) = mpsc::sync_channel(QUEUE_LIMIT);
        thread::spawn(move || {
            while let Ok(path) = jobs.recv() {
                let thumbnail = decode(&path);
                if results.send((path, thumbnail)).is_err() { break; }
            }
        });
        Self { tx, rx }
    }

    pub fn request(&self, path: PathBuf) -> bool {
        self.tx.try_send(path).is_ok()
    }

    pub fn next(&self) -> Option<(PathBuf, Option<PreviewPixels>)> {
        self.rx.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_extensions_are_restricted_and_case_insensitive() {
        assert!(may_preview(Path::new("screenshot.PNG")));
        assert!(may_preview(Path::new("photo.JPEG")));
        assert!(may_preview(Path::new("animation.gif")));
        assert!(!may_preview(Path::new("spreadsheet.xlsx")));
        assert!(!may_preview(Path::new("no_extension")));
    }

    #[test]
    fn previews_are_small_and_bad_files_fail_safely() {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "mattermost-lite-preview-{}-{suffix}.png", std::process::id()));
        let wrong = path.with_extension("jpg");
        image::DynamicImage::new_rgba8(500, 300).save(&path).unwrap();
        let thumb = decode(&path).expect("PNG thumbnail");
        assert!(thumb.size[0] <= THUMB_WIDTH as usize);
        assert!(thumb.size[1] <= THUMB_HEIGHT as usize);
        assert_eq!(thumb.rgba.len(), thumb.size[0] * thumb.size[1] * 4);
        fs::write(&wrong, b"not an image").unwrap();
        assert!(decode(&wrong).is_none());
        fs::remove_file(&path).unwrap();
        fs::remove_file(&wrong).unwrap();
    }

    #[test]
    fn large_viewer_decoder_is_bounded() {
        let img = image::DynamicImage::new_rgba8(1600, 1000);
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let decoded = super::decode_large_image(buf.get_ref()).unwrap();
        assert!(decoded.size[0] <= 1200 && decoded.size[1] <= 900);
        assert_eq!(decoded.rgba.len(), decoded.size[0] * decoded.size[1] * 4);
        assert!(super::decode_large_image(b"not an image").is_none());
        assert!(super::decode_large_image(&vec![0u8; 12 * 1024 * 1024 + 1]).is_none());
    }

    #[test]
    fn remote_thumbnail_accepts_large_dimensions_with_bounded_texture() {
        let source = image::DynamicImage::new_rgba8(5000, 1800);
        let mut bytes = std::io::Cursor::new(Vec::new());
        source.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let image = decode_remote_thumbnail(bytes.get_ref()).unwrap();
        assert!(image.size[0] <= 320 && image.size[1] <= 240);
        assert_eq!(image.rgba.len(), image.size[0] * image.size[1] * 4);
        assert!(decode_remote_thumbnail(b"<html>bad preview</html>").is_none());
    }

    #[test]
    fn oversized_file_is_not_decoded() {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "mattermost-lite-large-{}-{suffix}.png", std::process::id()));
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_INPUT_BYTES + 1).unwrap();
        drop(file); // Windows denies deleting an open file.
        assert!(decode(&path).is_none());
        fs::remove_file(&path).unwrap();
    }
}
