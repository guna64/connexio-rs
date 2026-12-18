use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024; // 20 MB guard

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageAttachment {
    pub label: String,
    pub mime_type: String,
    pub base64_data: String,
    pub byte_len: usize,
    pub dimensions: Option<(usize, usize)>,
}

/// Read an image from the OS clipboard (bitmap screenshot OR copied image file from Explorer)
/// and encode it as an `ImageAttachment`.
pub fn read_clipboard_image() -> Result<ImageAttachment, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Failed to access clipboard: {}", e))?;

    if let Ok(img) = clipboard.get_image() {
        let width = img.width;
        let height = img.height;
        let png_bytes = encode_rgba_to_png(width, height, img.bytes.as_ref())?;
        if png_bytes.len() > MAX_IMAGE_BYTES {
            return Err("Clipboard image exceeds 20 MB limit".to_string());
        }
        let byte_len = png_bytes.len();
        let base64_data = encode_base64(&png_bytes);
        return Ok(ImageAttachment {
            label: format!("Clipboard {}x{}", width, height),
            mime_type: "image/png".to_string(),
            base64_data,
            byte_len,
            dimensions: Some((width, height)),
        });
    }

    // Fallback: user pressed Ctrl+C on an image file in File Explorer (CF_HDROP)
    if let Ok(files) = clipboard.get().file_list() {
        for path in files {
            if mime_for_image_path(&path).is_some() {
                return load_image_file(&path);
            }
        }
    }

    Err("No image in clipboard".to_string())
}

/// Read a clipboard image (or copied image file path) for pasting into a terminal tab.
/// Bitmap screenshots are saved as temporary PNG files; copied Explorer image files return their path directly.
pub fn save_clipboard_image_to_temp() -> Result<PathBuf, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Failed to access clipboard: {}", e))?;

    if let Ok(img) = clipboard.get_image() {
        let png_bytes = encode_rgba_to_png(img.width, img.height, img.bytes.as_ref())?;
        if png_bytes.len() > MAX_IMAGE_BYTES {
            return Err("Clipboard image exceeds 20 MB limit".to_string());
        }
        let dir = std::env::temp_dir().join("connexio-clipboard");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create clipboard temp dir: {}", e))?;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = dir.join(format!("paste-{}.png", ts));
        std::fs::write(&path, &png_bytes)
            .map_err(|e| format!("Failed to write clipboard PNG: {}", e))?;
        return Ok(path);
    }

    if let Ok(files) = clipboard.get().file_list() {
        for path in files {
            if mime_for_image_path(&path).is_some() && path.is_file() {
                return Ok(path);
            }
        }
    }

    Err("No image in clipboard".to_string())
}

/// Check physical Ctrl+V key state on Windows to work around `egui-winit` 0.31
/// swallowing `Ctrl+V` without emitting any event when the clipboard holds an image.
#[cfg(windows)]
pub fn is_ctrl_v_physically_down() -> bool {
    const VK_CONTROL: i32 = 0x11;
    const VK_MENU: i32 = 0x12; // Alt
    const VK_V: i32 = 0x56;

    extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }

    unsafe {
        let ctrl = (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
        let alt = (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0;
        let v = (GetAsyncKeyState(VK_V) as u16 & 0x8000) != 0;
        ctrl && !alt && v
    }
}

#[cfg(not(windows))]
pub fn is_ctrl_v_physically_down() -> bool {
    false
}

/// Edge detector that detects a non-text `Ctrl+V` press exactly once even when
/// `egui-winit` consumes the key-down event because clipboard text is empty.
#[derive(Debug, Default)]
pub struct ImagePasteDetector {
    prev_physical_down: bool,
    handled_current_press: bool,
}

impl ImagePasteDetector {
    pub fn poll(
        &mut self,
        window_focused: bool,
        physical_ctrl_v_down: bool,
        had_text_paste: bool,
        ctrl_v_released_event: bool,
    ) -> bool {
        if !window_focused {
            self.prev_physical_down = false;
            self.handled_current_press = false;
            return false;
        }

        if had_text_paste {
            self.handled_current_press = true;
            self.prev_physical_down = physical_ctrl_v_down;
            return false;
        }

        let mut fire = false;
        if physical_ctrl_v_down && !self.prev_physical_down {
            if !self.handled_current_press {
                fire = true;
                self.handled_current_press = true;
            }
        } else if !physical_ctrl_v_down {
            if ctrl_v_released_event && !self.handled_current_press {
                fire = true;
            }
            self.handled_current_press = false;
        }

        self.prev_physical_down = physical_ctrl_v_down;
        fire
    }
}

/// Load an image file from disk into an `ImageAttachment`.
pub fn load_image_file(path: &Path) -> Result<ImageAttachment, String> {
    let mime_type = mime_for_image_path(path)
        .ok_or_else(|| format!("Unsupported image file type: {}", path.display()))?;
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
    if meta.len() as usize > MAX_IMAGE_BYTES {
        return Err(format!(
            "Image '{}' exceeds 20 MB limit",
            path.display()
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
    if bytes.is_empty() {
        return Err(format!("Image file '{}' is empty", path.display()));
    }
    let byte_len = bytes.len();
    let base64_data = encode_base64(&bytes);
    let label = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "image".to_string());
    Ok(ImageAttachment {
        label,
        mime_type: mime_type.to_string(),
        base64_data,
        byte_len,
        dimensions: None,
    })
}

pub fn mime_for_image_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

/// Encode raw 8-bit RGBA pixels into PNG bytes.
pub fn encode_rgba_to_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("Image dimensions must be non-zero".to_string());
    }
    let expected = width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Image dimensions overflow".to_string())?;
    if rgba.len() != expected {
        return Err(format!(
            "Invalid RGBA buffer length: expected {}, got {}",
            expected,
            rgba.len()
        ));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header encode error: {}", e))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG data encode error: {}", e))?;
    }
    Ok(out)
}

/// Pure RFC 4648 standard Base64 encoder (zero extra dependencies).
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn encodes_rgba_into_valid_png_signature() {
        let rgba = [255u8, 0, 0, 255, 0, 255, 0, 255];
        let png_bytes = encode_rgba_to_png(2, 1, &rgba).unwrap();
        assert!(png_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
        assert!(encode_rgba_to_png(0, 1, &[]).is_err());
        assert!(encode_rgba_to_png(2, 1, &[0, 0, 0]).is_err());
    }

    #[test]
    fn detects_supported_image_mimes() {
        assert_eq!(mime_for_image_path(Path::new("a.PNG")), Some("image/png"));
        assert_eq!(mime_for_image_path(Path::new("a.jpg")), Some("image/jpeg"));
        assert_eq!(mime_for_image_path(Path::new("a.webp")), Some("image/webp"));
        assert_eq!(mime_for_image_path(Path::new("a.txt")), None);
    }

    #[test]
    fn image_paste_detector_fires_once_and_skips_text_paste() {
        let mut d = ImagePasteDetector::default();
        // Normal rising edge when clipboard has image (no text paste)
        assert!(d.poll(true, true, false, false));
        // Held down on subsequent frames -> does not re-fire
        assert!(!d.poll(true, true, false, false));
        // Release -> resets without double-firing
        assert!(!d.poll(true, false, false, true));

        // Text paste arrives -> must NOT trigger image paste on press or release
        assert!(!d.poll(true, true, true, false));
        assert!(!d.poll(true, false, false, true));

        // Ultra-fast tap where key already released by update() -> release fallback fires once
        assert!(d.poll(true, false, false, true));

        // Unfocused window never triggers
        assert!(!d.poll(false, true, false, false));
    }
}
