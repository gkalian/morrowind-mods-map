//! DDS textures: block-compressed BC1 to BC7 and uncompressed ones. Only the largest image is
//! decoded; the smaller copies after it are left alone.

use crate::bytes::Reader;
use crate::{Error, Result};

/// A decoded texture: rows from the top, four bytes per pixel in the order red, green, blue, alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    Bc1,
    Bc2,
    Bc3,
    Bc4,
    Bc5,
    Bc7,
    /// Pixels of 8 to 32 bits with the channels where the masks say.
    Masks { bits: u32, masks: [u32; 4] },
}

const FOURCC: u32 = 0x4;
const RGB: u32 = 0x40;
const ALPHA_PIXELS: u32 = 0x1;
const LUMINANCE: u32 = 0x20000;

pub fn decode(bytes: &[u8]) -> Result<Image> {
    let mut reader = Reader::new(bytes);
    if reader.array::<4>()? != *b"DDS " {
        return Err(Error::new("not a DDS texture"));
    }
    reader.skip(8)?;
    let height = reader.u32()?;
    let width = reader.u32()?;
    let mut pixel_format = Reader::new(bytes.get(76..108).ok_or_else(|| Error::new("DDS header is cut short"))?);
    pixel_format.skip(4)?;
    let flags = pixel_format.u32()?;
    let fourcc = pixel_format.array::<4>()?;
    let bits = pixel_format.u32()?;
    let masks = [pixel_format.u32()?, pixel_format.u32()?, pixel_format.u32()?, pixel_format.u32()?];

    let mut data_start = 128;
    let format = if flags & FOURCC != 0 {
        match &fourcc {
            b"DXT1" => Format::Bc1,
            b"DXT2" | b"DXT3" => Format::Bc2,
            b"DXT4" | b"DXT5" => Format::Bc3,
            b"ATI1" | b"BC4U" => Format::Bc4,
            b"ATI2" | b"BC5U" => Format::Bc5,
            b"DX10" => {
                let mut extension = Reader::new(bytes.get(128..).unwrap_or_default());
                let dxgi = extension.u32()?;
                data_start = 148;
                dxgi_format(dxgi)?
            }
            other => return Err(Error::new(format!("DDS format {} is not supported", String::from_utf8_lossy(other)))),
        }
    } else if flags & (RGB | LUMINANCE) != 0 && (8..=32).contains(&bits) && bits % 8 == 0 {
        let alpha = if flags & ALPHA_PIXELS != 0 { masks[3] } else { 0 };
        Format::Masks { bits, masks: [masks[0], masks[1], masks[2], alpha] }
    } else {
        return Err(Error::new("DDS pixel format is not supported"));
    };

    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(Error::new(format!("DDS size {width}x{height} is not supported")));
    }
    let data = bytes.get(data_start..).unwrap_or_default();
    let pixels = match format {
        Format::Masks { bits, masks } => decode_masks(data, width, height, bits, masks, flags & LUMINANCE != 0)?,
        _ => decode_blocks(data, width, height, format)?,
    };
    Ok(Image { width, height, pixels })
}

fn dxgi_format(dxgi: u32) -> Result<Format> {
    Ok(match dxgi {
        70..=72 => Format::Bc1,
        73..=75 => Format::Bc2,
        76..=78 => Format::Bc3,
        79 | 80 => Format::Bc4,
        82 | 83 => Format::Bc5,
        97..=99 => Format::Bc7,
        27..=29 => Format::Masks { bits: 32, masks: [0xFF, 0xFF00, 0xFF_0000, 0xFF00_0000] },
        87 | 90 | 91 => Format::Masks { bits: 32, masks: [0xFF_0000, 0xFF00, 0xFF, 0xFF00_0000] },
        88 | 92 | 93 => Format::Masks { bits: 32, masks: [0xFF_0000, 0xFF00, 0xFF, 0] },
        61 => Format::Masks { bits: 8, masks: [0xFF, 0xFF, 0xFF, 0] },
        other => return Err(Error::new(format!("DDS format DXGI {other} is not supported"))),
    })
}

fn decode_blocks(data: &[u8], width: u32, height: u32, format: Format) -> Result<Vec<u8>> {
    let (width, height) = (width as usize, height as usize);
    let (blocks_x, blocks_y) = (width.div_ceil(4), height.div_ceil(4));
    let block_size = if matches!(format, Format::Bc1 | Format::Bc4) { 8 } else { 16 };
    if data.len() < blocks_x * blocks_y * block_size {
        return Err(Error::new("DDS data is cut short"));
    }
    // Whole blocks are decoded into a canvas rounded up to them, then cut to size.
    let pitch = blocks_x * 4 * 4;
    let mut canvas = vec![0u8; pitch * blocks_y * 4];
    let mut channels = [0u8; 4 * 4 * 2];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let block = &data[(by * blocks_x + bx) * block_size..][..block_size];
            let at = by * 4 * pitch + bx * 16;
            match format {
                Format::Bc1 => bcdec_rs::bc1(block, &mut canvas[at..], pitch),
                Format::Bc2 => bcdec_rs::bc2(block, &mut canvas[at..], pitch),
                Format::Bc3 => bcdec_rs::bc3(block, &mut canvas[at..], pitch),
                Format::Bc7 => bcdec_rs::bc7(block, &mut canvas[at..], pitch),
                Format::Bc4 | Format::Bc5 => {
                    let two = format == Format::Bc5;
                    if two {
                        bcdec_rs::bc5(block, &mut channels, 8, false);
                    } else {
                        bcdec_rs::bc4(block, &mut channels, 4, false);
                    }
                    for y in 0..4 {
                        for x in 0..4 {
                            let pixel = &mut canvas[at + y * pitch + x * 4..][..4];
                            if two {
                                let (red, green) = (channels[(y * 4 + x) * 2], channels[(y * 4 + x) * 2 + 1]);
                                pixel.copy_from_slice(&[red, green, 255, 255]);
                            } else {
                                let value = channels[y * 4 + x];
                                pixel.copy_from_slice(&[value, value, value, 255]);
                            }
                        }
                    }
                }
                Format::Masks { .. } => unreachable!("not a block format"),
            }
        }
    }
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        pixels.extend_from_slice(&canvas[y * pitch..][..width * 4]);
    }
    Ok(pixels)
}

fn decode_masks(data: &[u8], width: u32, height: u32, bits: u32, masks: [u32; 4], luminance: bool) -> Result<Vec<u8>> {
    let bytes_per_pixel = (bits / 8) as usize;
    let count = width as usize * height as usize;
    if data.len() < count * bytes_per_pixel {
        return Err(Error::new("DDS data is cut short"));
    }
    let channel = |value: u32, mask: u32| -> u8 {
        if mask == 0 {
            return 255;
        }
        let shifted = (value & mask) >> mask.trailing_zeros();
        let max = mask >> mask.trailing_zeros();
        ((shifted * 255 + max / 2) / max) as u8
    };
    let mut pixels = Vec::with_capacity(count * 4);
    for chunk in data.chunks_exact(bytes_per_pixel).take(count) {
        let mut word = [0u8; 4];
        word[..bytes_per_pixel].copy_from_slice(chunk);
        let value = u32::from_le_bytes(word);
        let red = channel(value, masks[0]);
        let (green, blue) = if luminance { (red, red) } else { (channel(value, masks[1]), channel(value, masks[2])) };
        pixels.extend_from_slice(&[red, green, blue, channel(value, masks[3])]);
    }
    Ok(pixels)
}

#[cfg(test)]
#[path = "tests/dds.rs"]
mod tests;
