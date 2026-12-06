use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::ImageReader;

use crate::files::canonical_key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionMode {
    /// Palette quantization (imagequant) + lossless crush (oxipng)
    Indexed,
    /// Pure lossless PNG optimization (oxipng only)
    Lossless,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexedSettings {
    /// 2..=256 colors
    pub colours: u32,
    /// True = Floyd-Steinberg dithering (1.0), False = no dithering (0.0)
    pub dither: bool,
    /// 1 (best quality) ..= 10 (fastest)
    pub speed: i32,
}

impl Default for IndexedSettings {
    fn default() -> Self {
        Self {
            colours: 256,
            dither: true,
            speed: 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompressionSettings {
    pub mode: CompressionMode,
    /// oxipng optimization preset 0..=6 (shared between Indexed and Lossless)
    pub oxipng_preset: u8,
    pub indexed: IndexedSettings,
}

impl Default for CompressionSettings {
    fn default() -> Self {
        Self {
            mode: CompressionMode::Indexed,
            oxipng_preset: 2,
            indexed: IndexedSettings::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub original_size: usize,
}

#[derive(Debug, Clone)]
pub struct PreviewOutput {
    pub compressed_png: Vec<u8>,
    pub compressed_rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct FileCompressionResult {
    pub output_path: PathBuf,
    pub original_size: usize,
    pub final_size: usize,
    pub used_compressor: Option<&'static str>,
}

pub fn is_png(data: &[u8]) -> bool {
    const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    data.starts_with(&PNG_SIG)
}

pub fn decode_image_bytes(raw_bytes: &[u8]) -> Result<DecodedImage, String> {
    let reader = ImageReader::new(Cursor::new(raw_bytes))
        .with_guessed_format()
        .map_err(|e| format!("Cannot detect image format: {e}"))?;
    let dyn_img = reader
        .decode()
        .map_err(|e| format!("Invalid or unsupported image: {e}"))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(DecodedImage {
        rgba: rgba.into_raw(),
        width: w as usize,
        height: h as usize,
        original_size: raw_bytes.len(),
    })
}

pub fn decode_image_file(path: &Path) -> Result<DecodedImage, String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    decode_image_bytes(&bytes)
}

pub fn make_ie6_rgba(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        if px[3] != 255 {
            px[3] = 0;
        }
    }
    out
}

fn encode_rgba_png(rgba: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header error: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG encode error: {e}"))?;
        writer
            .finish()
            .map_err(|e| format!("PNG finish error: {e}"))?;
    }
    Ok(out)
}

fn encode_indexed_png(
    palette: &[imagequant::RGBA],
    indices: &[u8],
    width: usize,
    height: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);

        let plte: Vec<u8> = palette.iter().flat_map(|c| [c.r, c.g, c.b]).collect();
        encoder.set_palette(plte);

        if let Some(last_alpha) = palette.iter().rposition(|c| c.a < 255) {
            let trns: Vec<u8> = palette[..=last_alpha].iter().map(|c| c.a).collect();
            encoder.set_trns(trns);
        }

        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("Indexed PNG header error: {e}"))?;
        writer
            .write_image_data(indices)
            .map_err(|e| format!("Indexed PNG write error: {e}"))?;
        writer
            .finish()
            .map_err(|e| format!("Indexed PNG finish error: {e}"))?;
    }
    Ok(out)
}

fn crush_png_bytes(png_bytes: &[u8], preset: u8) -> Vec<u8> {
    let mut opts = oxipng::Options::from_preset(preset.min(6));
    opts.strip = oxipng::StripChunks::Safe;
    opts.interlace = Some(false);
    match oxipng::optimize_from_memory(png_bytes, &opts) {
        Ok(crushed) if crushed.len() < png_bytes.len() => crushed,
        _ => png_bytes.to_vec(),
    }
}

/// Quantizes RGBA buffer to palette PNG + returns RGBA preview buffer without re-decoding.
pub fn quantize_rgba_for_preview(
    rgba: &[u8],
    width: usize,
    height: usize,
    settings: &IndexedSettings,
    oxipng_preset: u8,
) -> Result<PreviewOutput, String> {
    let pixels: Vec<imagequant::RGBA> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| imagequant::RGBA {
            r: p[0],
            g: p[1],
            b: p[2],
            a: p[3],
        })
        .collect();

    let mut attr = imagequant::new();
    attr.set_speed(settings.speed.clamp(1, 10))
        .map_err(|e| format!("imagequant speed error: {e:?}"))?;
    attr.set_max_colors(settings.colours.clamp(2, 256))
        .map_err(|e| format!("imagequant max_colors error: {e:?}"))?;

    let mut iq_img = attr
        .new_image(pixels, width, height, 0.0)
        .map_err(|e| format!("imagequant image error: {e:?}"))?;

    let mut res = attr
        .quantize(&mut iq_img)
        .map_err(|e| format!("imagequant quantize error: {e:?}"))?;

    res.set_dithering_level(if settings.dither { 1.0 } else { 0.0 })
        .map_err(|e| format!("imagequant dither error: {e:?}"))?;

    let (palette, indices) = res
        .remapped(&mut iq_img)
        .map_err(|e| format!("imagequant remap error: {e:?}"))?;

    let mut preview_rgba = Vec::with_capacity(indices.len() * 4);
    for &idx in &indices {
        let c = palette[idx as usize];
        preview_rgba.extend_from_slice(&[c.r, c.g, c.b, c.a]);
    }

    let raw_indexed = encode_indexed_png(&palette, &indices, width, height)?;
    let compressed_png = crush_png_bytes(&raw_indexed, oxipng_preset);

    Ok(PreviewOutput {
        compressed_png,
        compressed_rgba: preview_rgba,
    })
}

pub fn compress_memory(
    raw_bytes: &[u8],
    settings: &CompressionSettings,
) -> Result<(Vec<u8>, &'static str), String> {
    match settings.mode {
        CompressionMode::Indexed => {
            let decoded = decode_image_bytes(raw_bytes)?;
            let out = quantize_rgba_for_preview(
                &decoded.rgba,
                decoded.width,
                decoded.height,
                &settings.indexed,
                settings.oxipng_preset,
            )?;
            Ok((out.compressed_png, "PNGQuant+Oxipng"))
        }
        CompressionMode::Lossless => {
            let png_input = if is_png(raw_bytes) {
                raw_bytes.to_vec()
            } else {
                let decoded = decode_image_bytes(raw_bytes)?;
                encode_rgba_png(&decoded.rgba, decoded.width, decoded.height)?
            };
            let crushed = crush_png_bytes(&png_input, settings.oxipng_preset);
            Ok((crushed, "Oxipng"))
        }
    }
}

pub fn compress_file_to(
    src_path: &Path,
    output_path: &Path,
    output_if_larger: bool,
    settings: &CompressionSettings,
) -> Result<FileCompressionResult, String> {
    let raw_bytes =
        fs::read(src_path).map_err(|e| format!("Cannot read {}: {e}", src_path.display()))?;
    let original_size = raw_bytes.len();
    let input_is_png = is_png(&raw_bytes);

    let (compressed, compressor_name) = compress_memory(&raw_bytes, settings)?;
    let keep_original = !output_if_larger && input_is_png && compressed.len() >= original_size;

    if keep_original {
        if canonical_key(output_path) != canonical_key(src_path) {
            fs::write(output_path, &raw_bytes)
                .map_err(|e| format!("Failed to write {}: {e}", output_path.display()))?;
        }
        Ok(FileCompressionResult {
            output_path: output_path.to_path_buf(),
            original_size,
            final_size: original_size,
            used_compressor: None,
        })
    } else {
        fs::write(output_path, &compressed)
            .map_err(|e| format!("Failed to write {}: {e}", output_path.display()))?;
        Ok(FileCompressionResult {
            output_path: output_path.to_path_buf(),
            original_size,
            final_size: compressed.len(),
            used_compressor: Some(compressor_name),
        })
    }
}

pub fn compress_file(
    src_path: &Path,
    output_dir: Option<&Path>,
    output_if_larger: bool,
    settings: &CompressionSettings,
) -> Result<FileCompressionResult, String> {
    let target_dir = match output_dir {
        Some(dir) => dir,
        None => src_path.parent().unwrap_or_else(|| Path::new(".")),
    };
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Invalid filename: {}", src_path.display()))?;
    let output_path = target_dir.join(format!("{stem}.png"));
    compress_file_to(src_path, &output_path, output_if_larger, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_png_bytes() -> Vec<u8> {
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4u8 {
            for x in 0..4u8 {
                rgba.extend_from_slice(&[x * 60, y * 60, 128, if x == 0 { 128 } else { 255 }]);
            }
        }
        encode_rgba_png(&rgba, 4, 4).expect("encode sample png")
    }

    #[test]
    fn ie6_alpha_drops_partial_transparency() {
        let rgba = [10, 20, 30, 255, 10, 20, 30, 254, 10, 20, 30, 0];
        let ie6 = make_ie6_rgba(&rgba);
        assert_eq!(ie6, [10, 20, 30, 255, 10, 20, 30, 0, 10, 20, 30, 0]);
    }

    #[test]
    fn compresses_indexed_and_lossless() {
        let input = sample_png_bytes();
        let indexed = compress_memory(&input, &CompressionSettings::default()).expect("indexed ok");
        assert!(is_png(&indexed.0));
        assert_eq!(indexed.1, "PNGQuant+Oxipng");

        let lossless_cfg = CompressionSettings {
            mode: CompressionMode::Lossless,
            ..CompressionSettings::default()
        };
        let lossless = compress_memory(&input, &lossless_cfg).expect("lossless ok");
        assert!(is_png(&lossless.0));
        assert_eq!(lossless.1, "Oxipng");
    }
}
