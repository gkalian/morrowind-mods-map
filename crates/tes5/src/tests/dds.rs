use super::*;
use crate::write::{dds_blocks, dds_rgba};

/// A BC1 block whose every pixel is the first colour, given in 5:6:5 bits.
fn bc1_block(color: u16) -> [u8; 8] {
    let mut block = [0u8; 8];
    block[..2].copy_from_slice(&color.to_le_bytes());
    block
}

#[test]
fn decodes_uncompressed_pixels() {
    let pixels = [10, 20, 30, 40, 50, 60, 70, 80];
    let image = decode(&dds_rgba(2, 1, &pixels)).unwrap();
    assert_eq!((image.width, image.height), (2, 1));
    assert_eq!(image.pixels, pixels);
}

#[test]
fn decodes_compressed_blocks_and_cuts_them_to_size() {
    // A 6x2 texture still takes two whole 4x4 blocks: red, then blue.
    let blocks = [bc1_block(0xF800), bc1_block(0x001F)].concat();
    let image = decode(&dds_blocks(6, 2, *b"DXT1", &blocks)).unwrap();
    assert_eq!(image.pixels.len(), 6 * 2 * 4);
    assert_eq!(&image.pixels[..4], &[255, 0, 0, 255]);
    assert_eq!(&image.pixels[5 * 4..6 * 4], &[0, 0, 255, 255]);
    assert_eq!(&image.pixels[6 * 4..6 * 4 + 4], &[255, 0, 0, 255]);
}

#[test]
fn decodes_single_and_double_channel_blocks() {
    // BC4: both end values 200, every index 0.
    let bc4 = [200, 200, 0, 0, 0, 0, 0, 0];
    let image = decode(&dds_blocks(4, 4, *b"ATI1", &bc4)).unwrap();
    assert_eq!(&image.pixels[..4], &[200, 200, 200, 255]);

    let bc5 = [[100, 100, 0, 0, 0, 0, 0, 0], [50, 50, 0, 0, 0, 0, 0, 0]].concat();
    let image = decode(&dds_blocks(4, 4, *b"ATI2", &bc5)).unwrap();
    assert_eq!(&image.pixels[..4], &[100, 50, 255, 255]);
}

#[test]
fn reads_the_format_from_the_dx10_header() {
    let mut bytes = dds_blocks(4, 4, *b"DX10", &[]);
    bytes.extend_from_slice(&71u32.to_le_bytes());
    bytes.extend_from_slice(&[0; 16]);
    bytes.extend_from_slice(&bc1_block(0x07E0));
    let image = decode(&bytes).unwrap();
    assert_eq!(&image.pixels[..4], &[0, 255, 0, 255]);

    let mut bytes = dds_blocks(1, 1, *b"DX10", &[]);
    bytes.extend_from_slice(&87u32.to_le_bytes());
    bytes.extend_from_slice(&[0; 16]);
    bytes.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(decode(&bytes).unwrap().pixels, [3, 2, 1, 4]);
}

#[test]
fn refuses_what_it_cannot_decode() {
    assert!(decode(b"not a texture").is_err());
    assert!(decode(&dds_blocks(4, 4, *b"DXT1", &[0; 4])).unwrap_err().to_string().contains("cut short"));
    assert!(decode(&dds_blocks(4, 4, *b"RXGB", &[0; 8])).is_err());
    assert!(decode(&dds_rgba(0, 0, &[])).is_err());
    assert!(decode(&dds_rgba(2, 2, &[0; 4])).is_err());
}
