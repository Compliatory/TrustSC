//! A minimal PNG encoder (ADR-016 §7): 8-bit RGB, no filtering, and a zlib stream made only of
//! *stored* DEFLATE blocks. No compression means no heuristics, so the same pixels always produce
//! the same bytes — and no image or compression crate enters the SOUP register.

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
const MAX_STORED_BLOCK: usize = u16::MAX as usize;

/// Encodes tightly packed, row-major RGB8 pixels. `rgb.len()` must be `width * height * 3`.
pub fn encode_rgb(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let row_bytes = (width as usize)
        .checked_mul(3)
        .ok_or("image width overflows")?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or("image size overflows")?;
    if width == 0 || height == 0 || rgb.len() != expected {
        return Err(format!(
            "cannot encode a {width}x{height} RGB image from {} bytes",
            rgb.len()
        ));
    }

    // Each scanline is prefixed by its filter type; 0 = None.
    let mut scanlines = Vec::with_capacity(expected + height as usize);
    for row in rgb.chunks_exact(row_bytes) {
        scanlines.push(0);
        scanlines.extend_from_slice(row);
    }

    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    // bit depth 8, color type 2 (truecolor), deflate, adaptive filtering, no interlace.
    header.extend_from_slice(&[8, 2, 0, 0, 0]);

    let mut png = SIGNATURE.to_vec();
    push_chunk(&mut png, b"IHDR", &header)?;
    push_chunk(&mut png, b"IDAT", &zlib_stored(&scanlines))?;
    push_chunk(&mut png, b"IEND", &[])?;
    Ok(png)
}

fn push_chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Result<(), String> {
    let length = u32::try_from(data.len()).map_err(|_| "PNG chunk exceeds 4 GiB")?;
    png.extend_from_slice(&length.to_be_bytes());
    let checked_from = png.len();
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let crc = crc32(&png[checked_from..]);
    png.extend_from_slice(&crc.to_be_bytes());
    Ok(())
}

/// A zlib stream (RFC 1950) whose DEFLATE payload (RFC 1951) is only stored blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    // CMF 0x78 (deflate, 32 KiB window), FLG 0x01 makes the pair a multiple of 31.
    let mut stream = vec![0x78, 0x01];
    let mut blocks = data.chunks(MAX_STORED_BLOCK).peekable();
    while let Some(block) = blocks.next() {
        stream.push(u8::from(blocks.peek().is_none()));
        let length = block.len() as u16;
        stream.extend_from_slice(&length.to_le_bytes());
        stream.extend_from_slice(&(!length).to_le_bytes());
        stream.extend_from_slice(block);
    }
    stream.extend_from_slice(&adler32(data).to_be_bytes());
    stream
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 == 1 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
        }
        *entry = value;
    }
    !data.iter().fold(u32::MAX, |crc, byte| {
        table[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8)
    })
}

fn adler32(data: &[u8]) -> u32 {
    const MODULUS: u32 = 65_521;
    let (mut a, mut b) = (1u32, 0u32);
    // 5552 is the largest run that cannot overflow u32 before reducing.
    for chunk in data.chunks(5552) {
        for byte in chunk {
            a += u32::from(*byte);
            b += a;
        }
        a %= MODULUS;
        b %= MODULUS;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_published_vectors() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn encodes_a_single_pixel_exactly() {
        let png = encode_rgb(1, 1, &[10, 20, 30]).expect("encodes");
        assert_eq!(&png[..8], &SIGNATURE);
        // IDAT payload: zlib header, one final stored block of 4 bytes, Adler-32.
        let idat = png.windows(4).position(|window| window == b"IDAT").expect("IDAT") + 4;
        assert_eq!(&png[idat..idat + 11], &[0x78, 0x01, 1, 4, 0, 0xfb, 0xff, 0, 10, 20, 30]);
        assert!(png.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]));
    }

    #[test]
    fn splits_large_data_into_several_stored_blocks() {
        let data = vec![7u8; MAX_STORED_BLOCK + 3];
        let stream = zlib_stored(&data);
        assert_eq!(&stream[2..7], &[0, 0xff, 0xff, 0x00, 0x00]);
        let second = 7 + MAX_STORED_BLOCK;
        assert_eq!(&stream[second..second + 5], &[1, 3, 0, 0xfc, 0xff]);
        assert_eq!(stream.len(), 2 + 5 + MAX_STORED_BLOCK + 5 + 3 + 4);
    }

    #[test]
    fn rejects_a_mismatched_buffer() {
        assert!(encode_rgb(2, 2, &[0; 11]).is_err());
        assert!(encode_rgb(0, 1, &[]).is_err());
    }
}
