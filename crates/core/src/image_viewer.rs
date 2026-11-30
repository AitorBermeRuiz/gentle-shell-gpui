//! Pure image-viewer helpers: supported formats, zoom/fit math, and header
//! dimension parsing (no GPUI, no filesystem).

/// Image formats rendered by the in-app file viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Webp,
    Ico,
    Svg,
}

impl ImageKind {
    /// Detect a supported image format from a file extension (case-insensitive).
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::Webp),
            "ico" => Some(Self::Ico),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }

    pub fn is_svg(self) -> bool {
        matches!(self, Self::Svg)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Ico => "ICO",
            Self::Svg => "SVG",
        }
    }
}

pub const MIN_ZOOM: f32 = 0.10;
pub const MAX_ZOOM: f32 = 8.0;
const ZOOM_STEP: f32 = 1.25;

/// Zoom state for the image canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageZoom {
    /// Scale down if needed so the whole image fits inside the pane; never upscales past 100%.
    Fit,
    /// Explicit zoom factor (`1.0` = 100% actual size).
    Scale(f32),
}

impl ImageZoom {
    pub fn clamp(scale: f32) -> f32 {
        if !scale.is_finite() {
            return 1.0;
        }
        scale.clamp(MIN_ZOOM, MAX_ZOOM)
    }

    /// Effective zoom factor given the current image dimensions and pane viewport.
    pub fn effective(self, image: Option<(u32, u32)>, viewport: (f32, f32), padding: f32) -> f32 {
        match self {
            Self::Fit => image
                .map(|dims| fit_scale(dims, viewport, padding))
                .unwrap_or(1.0),
            Self::Scale(s) => Self::clamp(s),
        }
    }

    pub fn zoom_in(self, current_effective: f32) -> Self {
        Self::Scale(Self::clamp(current_effective * ZOOM_STEP))
    }

    pub fn zoom_out(self, current_effective: f32) -> Self {
        Self::Scale(Self::clamp(current_effective / ZOOM_STEP))
    }

    pub fn scale_by(self, current_effective: f32, factor: f32) -> Self {
        if !factor.is_finite() || factor <= 0.0 {
            return self;
        }
        Self::Scale(Self::clamp(current_effective * factor))
    }

    pub fn display_percent(self, effective: f32) -> u16 {
        let factor = match self {
            Self::Fit => effective,
            Self::Scale(s) => Self::clamp(s),
        };
        (factor * 100.0).round().clamp(1.0, 999.0) as u16
    }
}

/// Scale factor that fits `image` inside `viewport` (minus `padding` on each axis),
/// capped at `1.0` so small images are not blown up when fitting.
pub fn fit_scale(image: (u32, u32), viewport: (f32, f32), padding: f32) -> f32 {
    if image.0 == 0 || image.1 == 0 {
        return 1.0;
    }
    let avail_w = (viewport.0 - padding).max(1.0);
    let avail_h = (viewport.1 - padding).max(1.0);
    let scale = (avail_w / image.0 as f32)
        .min(avail_h / image.1 as f32)
        .min(1.0);
    ImageZoom::clamp(scale)
}

/// Format image dimensions and byte size for the viewer header.
pub fn format_facts(dims: Option<(u32, u32)>, size_bytes: u64) -> String {
    let size = crate::attachments::human_size(size_bytes);
    match dims {
        Some((w, h)) if w > 0 && h > 0 => format!("{w} × {h} · {size}"),
        _ => size,
    }
}

/// Extract `(width, height)` from image header bytes without decoding pixels.
pub fn dimensions(kind: ImageKind, bytes: &[u8]) -> Option<(u32, u32)> {
    match kind {
        ImageKind::Png => png_dimensions(bytes),
        ImageKind::Jpeg => jpeg_dimensions(bytes),
        ImageKind::Webp => webp_dimensions(bytes),
        ImageKind::Ico => ico_dimensions(bytes),
        ImageKind::Svg => svg_dimensions(bytes),
    }
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[..8] != SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 1 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        // Standalone markers without length (RST0..7, SOI, EOI, TEM).
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if len < 2 || i + len > bytes.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && len >= 7 {
            let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return (w > 0 && h > 0).then_some((w, h));
        }
        i += len;
    }
    None
}

fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8 " if bytes.len() >= 30 && &bytes[23..26] == b"\x9d\x01\x2a" => {
            let w = u16::from_le_bytes([bytes[26], bytes[27]]) as u32 & 0x3FFF;
            let h = u16::from_le_bytes([bytes[28], bytes[29]]) as u32 & 0x3FFF;
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8L" if bytes.len() >= 25 && bytes[20] == 0x2F => {
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Some((w, h))
        }
        b"VP8X" if bytes.len() >= 30 => {
            let w = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
            let h = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
            Some((w, h))
        }
        _ => None,
    }
}

fn ico_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 22 || bytes[0..4] != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if count == 0 {
        return None;
    }
    let mut best: Option<(u32, u32)> = None;
    for i in 0..count {
        let offset = 6 + i * 16;
        if offset + 16 > bytes.len() {
            break;
        }
        let w = if bytes[offset] == 0 {
            256
        } else {
            u32::from(bytes[offset])
        };
        let h = if bytes[offset + 1] == 0 {
            256
        } else {
            u32::from(bytes[offset + 1])
        };
        if best.is_none_or(|(bw, bh)| w * h > bw * bh) {
            best = Some((w, h));
        }
    }
    best
}

fn svg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let head = std::str::from_utf8(&bytes[..bytes.len().min(4096)]).ok()?;
    let start = head.find("<svg")?;
    let end = head[start..].find('>')? + start;
    let tag = &head[start..=end];
    if let Some(vb) = attr_value(tag, "viewBox").or_else(|| attr_value(tag, "viewbox")) {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some((nums[2].round() as u32, nums[3].round() as u32));
        }
    }
    let w = attr_value(tag, "width").and_then(parse_svg_len)?;
    let h = attr_value(tag, "height").and_then(parse_svg_len)?;
    (w > 0 && h > 0).then_some((w, h))
}

fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let idx = tag.find(name)?;
    let rest = tag[idx + name.len()..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let inner = &rest[1..];
    let close = inner.find(quote)?;
    Some(&inner[..close])
}

fn parse_svg_len(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.ends_with('%') {
        return None;
    }
    let num = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
    let val = num.parse::<f32>().ok()?;
    (val > 0.0).then_some(val.round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_extensions() {
        assert_eq!(ImageKind::from_extension("png"), Some(ImageKind::Png));
        assert_eq!(ImageKind::from_extension("JPG"), Some(ImageKind::Jpeg));
        assert_eq!(ImageKind::from_extension("jpeg"), Some(ImageKind::Jpeg));
        assert_eq!(ImageKind::from_extension("WebP"), Some(ImageKind::Webp));
        assert_eq!(ImageKind::from_extension("ICO"), Some(ImageKind::Ico));
        assert_eq!(ImageKind::from_extension("svg"), Some(ImageKind::Svg));
        assert_eq!(ImageKind::from_extension("rs"), None);
        assert!(ImageKind::Svg.is_svg());
        assert!(!ImageKind::Png.is_svg());
    }

    #[test]
    fn fits_and_steps_zoom_within_bounds() {
        assert_eq!(fit_scale((1000, 500), (540.0, 540.0), 40.0), 0.5);
        // Small images do not upscale in Fit mode.
        assert_eq!(fit_scale((100, 100), (800.0, 800.0), 40.0), 1.0);
        let z = ImageZoom::Fit.zoom_in(1.0);
        assert_eq!(z, ImageZoom::Scale(1.25));
        assert_eq!(z.display_percent(1.25), 125);
        assert_eq!(z.scale_by(1.25, 2.0), ImageZoom::Scale(2.5));
        assert_eq!(z.scale_by(1.25, -1.0), z);
        assert_eq!(
            ImageZoom::Scale(99.0).effective(None, (100.0, 100.0), 0.0),
            MAX_ZOOM
        );
        assert_eq!(
            ImageZoom::Scale(0.01).effective(None, (100.0, 100.0), 0.0),
            MIN_ZOOM
        );
    }

    #[test]
    fn parses_png_jpeg_webp_and_svg_dimensions() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&320u32.to_be_bytes());
        png[20..24].copy_from_slice(&240u32.to_be_bytes());
        assert_eq!(dimensions(ImageKind::Png, &png), Some((320, 240)));

        let jpg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x01,
            0xE0, 0x02, 0x80, 0x03, 0x01, 0x11, 0x00,
        ];
        assert_eq!(dimensions(ImageKind::Jpeg, &jpg), Some((640, 480)));

        let mut webp = vec![0u8; 30];
        webp[0..4].copy_from_slice(b"RIFF");
        webp[8..12].copy_from_slice(b"WEBP");
        webp[12..16].copy_from_slice(b"VP8X");
        // width - 1 = 799 (0x031F), height - 1 = 599 (0x0257)
        webp[24..27].copy_from_slice(&[0x1F, 0x03, 0x00]);
        webp[27..30].copy_from_slice(&[0x57, 0x02, 0x00]);
        assert_eq!(dimensions(ImageKind::Webp, &webp), Some((800, 600)));

        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60"></svg>"#;
        assert_eq!(dimensions(ImageKind::Svg, svg), Some((120, 60)));

        let svg_px = br#"<svg width="48px" height="24"></svg>"#;
        assert_eq!(dimensions(ImageKind::Svg, svg_px), Some((48, 24)));

        // ICO with 16x16 and 256x256 (0 means 256) entries.
        let mut ico = vec![0u8; 6 + 32];
        ico[0..4].copy_from_slice(&[0, 0, 1, 0]);
        ico[4..6].copy_from_slice(&2u16.to_le_bytes());
        ico[6] = 16;
        ico[7] = 16;
        ico[22] = 0;
        ico[23] = 0;
        assert_eq!(dimensions(ImageKind::Ico, &ico), Some((256, 256)));
    }
}
