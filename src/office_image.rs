//! Strict self-contained PNG model for local Office documents.
use std::io;
pub const MAX_IMAGE_BYTES: usize = 128 * 1024;
pub const MAX_IMAGE_DIMENSION: u32 = 1024;
pub const MAX_IMAGES: usize = 4;
pub const MAX_ALL_IMAGE_BYTES: usize = 256 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImageInfo {
    pub bytes: usize,
    pub width: u32,
    pub height: u32,
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unsupported or oversized embedded PNG",
    )
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
fn number(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("checked fixed-width PNG field"))
}
/// The browser re-encodes a selected image onto an sRGB canvas before embedding.
/// We accept only a small, single-frame RGB/RGBA PNG without textual, EXIF,
/// animation or opaque private chunks; verify framing/CRC and decode under
/// a strict dimension and decoder allocation budget. No pathname or URL.
pub fn validate_png(encoded: &str, alt: &str) -> io::Result<ImageInfo> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if encoded.len() > MAX_IMAGE_BYTES.div_ceil(3) * 4 || alt.len() > 512 || alt.contains('\0') {
        return Err(invalid());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid())?;
    if bytes.len() > MAX_IMAGE_BYTES
        || STANDARD.encode(&bytes) != encoded
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return Err(invalid());
    }
    let mut offset = 8usize;
    let mut dimensions = None;
    let mut idat = false;
    let mut ended = false;
    let mut chunks = 0;
    let mut metadata = std::collections::BTreeSet::new();
    while offset < bytes.len() {
        chunks += 1;
        if chunks > 512 || bytes.len() - offset < 12 {
            return Err(invalid());
        }
        let len = number(&bytes[offset..offset + 4]) as usize;
        if len > bytes.len() - offset - 12 {
            return Err(invalid());
        }
        let tag = &bytes[offset + 4..offset + 8];
        let data = &bytes[offset + 8..offset + 8 + len];
        let crc = number(&bytes[offset + 8 + len..offset + 12 + len]);
        if crc32(&bytes[offset + 4..offset + 8 + len]) != crc {
            return Err(invalid());
        }
        if dimensions.is_none() && tag != b"IHDR" {
            return Err(invalid());
        }
        match tag {
            b"IHDR" if dimensions.is_none() && len == 13 => {
                let width = number(&data[..4]);
                let height = number(&data[4..8]);
                if !(1..=MAX_IMAGE_DIMENSION).contains(&width)
                    || !(1..=MAX_IMAGE_DIMENSION).contains(&height)
                    || u64::from(width) * u64::from(height) > 1_048_576
                    || data[8] != 8
                    || !matches!(data[9], 2 | 6)
                    || data[10..13] != [0, 0, 0]
                {
                    return Err(invalid());
                }
                dimensions = Some((width, height));
            }
            b"IDAT" if dimensions.is_some() => {
                idat = true;
            }
            b"IEND" if idat && len == 0 => {
                ended = true;
                offset += 12;
                if offset != bytes.len() {
                    return Err(invalid());
                }
                break;
            }
            b"sRGB" | b"gAMA" | b"cHRM" | b"pHYs" if !idat => {
                let expected = match tag {
                    b"sRGB" => 1,
                    b"gAMA" => 4,
                    b"cHRM" => 32,
                    b"pHYs" => 9,
                    _ => unreachable!(),
                };
                if len != expected || !metadata.insert(tag) {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
        offset += 12 + len;
    }
    let Some((width, height)) = dimensions.filter(|_| ended) else {
        return Err(invalid());
    };
    let decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(&bytes),
        png::Limits {
            bytes: 8 * 1024 * 1024,
        },
    );
    let mut reader = decoder.read_info().map_err(|_| invalid())?;
    if reader.info().animation_control.is_some()
        || reader.info().frame_control.is_some()
        || reader.info().interlaced
        || !matches!(
            reader.info().color_type,
            png::ColorType::Rgb | png::ColorType::Rgba
        )
        || reader.info().bit_depth != png::BitDepth::Eight
    {
        return Err(invalid());
    }
    let size = reader
        .output_buffer_size()
        .filter(|n| *n <= 4 * 1024 * 1024)
        .ok_or_else(invalid)?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).map_err(|_| invalid())?;
    if frame.width != width || frame.height != height || frame.buffer_size() != size {
        return Err(invalid());
    }
    reader.finish().map_err(|_| invalid())?;
    Ok(ImageInfo {
        bytes: bytes.len(),
        width,
        height,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[
                    200, 30, 40, 255, 1, 2, 3, 200, 40, 50, 60, 255, 0, 1, 2, 255,
                ])
                .unwrap();
        }
        bytes
    }
    #[test]
    fn tiny_real_png_is_valid() {
        let bytes = png();
        assert_eq!(
            validate_png(&STANDARD.encode(&bytes), "Фото").unwrap(),
            ImageInfo {
                bytes: bytes.len(),
                width: 2,
                height: 2
            }
        );
    }
    #[test]
    fn rejects_bad_signature_corruption_and_trailing() {
        let mut bytes = png();
        bytes[0] = 0;
        assert!(validate_png(&STANDARD.encode(bytes), "").is_err());
        let mut bytes = png();
        let n = bytes.len();
        bytes[n - 1] ^= 1;
        assert!(validate_png(&STANDARD.encode(bytes), "").is_err());
        let mut bytes = png();
        bytes.extend([0, 1, 2]);
        assert!(validate_png(&STANDARD.encode(bytes), "").is_err());
    }
    #[test]
    fn rejects_invalid_canonical_bytes_and_metadata_bounds() {
        assert!(validate_png("!!!!", "").is_err());
        assert!(validate_png(&STANDARD.encode(vec![0; MAX_IMAGE_BYTES + 1]), "").is_err());
        assert!(validate_png(&STANDARD.encode(png()), &"ё".repeat(257)).is_err());
        assert!(validate_png(&STANDARD.encode(png()), "x\0").is_err());
    }
    #[test]
    fn rejects_valid_crc_unsupported_metadata_and_invalid_dimensions() {
        let mut bytes = png();
        let pos = bytes.len() - 12;
        let mut chunk = vec![0, 0, 0, 5];
        chunk.extend(b"tEXt");
        chunk.extend(b"a\0bbb");
        let crc = super::crc32(&chunk[4..]);
        chunk.extend(crc.to_be_bytes());
        bytes.splice(pos..pos, chunk);
        assert!(validate_png(&STANDARD.encode(bytes), "").is_err());
        let mut bytes = png();
        bytes[16..20].copy_from_slice(&1025u32.to_be_bytes());
        let crc = super::crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(validate_png(&STANDARD.encode(bytes), "").is_err());
    }
    #[test]
    fn rejects_decoding_error_even_with_valid_chunk_crc() {
        let mut bytes = png();
        let mut offset = 8;
        while offset + 12 <= bytes.len() {
            let n = super::number(&bytes[offset..offset + 4]) as usize;
            if &bytes[offset + 4..offset + 8] == b"IDAT" {
                bytes[offset + 8..offset + 8 + n].fill(0);
                let crc = super::crc32(&bytes[offset + 4..offset + 8 + n]);
                bytes[offset + 8 + n..offset + 12 + n].copy_from_slice(&crc.to_be_bytes());
                break;
            }
            offset += 12 + n;
        }
        assert!(validate_png(&STANDARD.encode(bytes), "").is_err());
    }
    #[test]
    fn actual_chromium_canvas_png_passes_native_validation() {
        let asset = include_str!("../tools/office-image-canvas.fixture.b64").trim();
        let info = validate_png(asset, "Synthetic canvas image").unwrap();
        assert_eq!((info.width, info.height), (16, 16));
        assert!(info.bytes > 0 && info.bytes < 1024);
    }
    #[test]
    fn actual_office_editor_selected_png_reencoding_passes_native_validation() {
        let asset = include_str!("../tools/office-image-editor.fixture.b64").trim();
        let info = validate_png(asset, "Synthetic Office editor image").unwrap();
        assert_eq!((info.width, info.height), (256, 96));
        assert!(info.bytes > 0 && info.bytes <= MAX_IMAGE_BYTES);
    }
}
