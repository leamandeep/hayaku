use image::RgbaImage;

use super::blend;

const GLYPH_W: u32 = 3;
const GLYPH_H: u32 = 5;
const SCALE: u32 = 2;
const SPACING: u32 = 1;

/// Draw a tiny uppercase ASCII label. Unknown characters are skipped.
pub(crate) fn draw(img: &mut RgbaImage, x: u32, y: u32, text: &str, color: [u8; 4]) {
    let mut cursor = x;
    for ch in text.chars().take(32) {
        let Some(bits) = glyph(ch.to_ascii_uppercase()) else {
            cursor += (GLYPH_W + SPACING) * SCALE;
            continue;
        };
        for row in 0..GLYPH_H {
            for col in 0..GLYPH_W {
                let shift = 14 - (row * GLYPH_W + col);
                if bits & (1 << shift) == 0 {
                    continue;
                }
                for sy in 0..SCALE {
                    for sx in 0..SCALE {
                        let px = cursor + col * SCALE + sx;
                        let py = y + row * SCALE + sy;
                        if px < img.width() && py < img.height() {
                            blend(img, px, py, color);
                        }
                    }
                }
            }
        }
        cursor += (GLYPH_W + SPACING) * SCALE;
        if cursor >= img.width() {
            break;
        }
    }
}

fn glyph(c: char) -> Option<u16> {
    // 3x5 bitmap, rows packed top to bottom (15 bits).
    Some(match c {
        'A' => 0b010_101_111_101_101,
        'B' => 0b110_101_110_101_110,
        'C' => 0b011_100_100_100_011,
        'D' => 0b110_101_101_101_110,
        'E' => 0b111_100_110_100_111,
        'F' => 0b111_100_110_100_100,
        'G' => 0b011_100_101_101_011,
        'H' => 0b101_101_111_101_101,
        'I' => 0b111_010_010_010_111,
        'J' => 0b001_001_001_101_010,
        'K' => 0b101_101_110_101_101,
        'L' => 0b100_100_100_100_111,
        'M' => 0b101_111_111_101_101,
        'N' => 0b101_111_111_111_101,
        'O' => 0b010_101_101_101_010,
        'P' => 0b110_101_110_100_100,
        'Q' => 0b010_101_101_111_011,
        'R' => 0b110_101_110_101_101,
        'S' => 0b011_100_010_001_110,
        'T' => 0b111_010_010_010_010,
        'U' => 0b101_101_101_101_111,
        'V' => 0b101_101_101_101_010,
        'W' => 0b101_101_111_111_101,
        'X' => 0b101_101_010_101_101,
        'Y' => 0b101_101_010_010_010,
        'Z' => 0b111_001_010_100_111,
        '0' => 0b111_101_101_101_111,
        '1' => 0b010_110_010_010_111,
        '2' => 0b110_001_010_100_111,
        '3' => 0b111_001_011_001_111,
        '4' => 0b101_101_111_001_001,
        '5' => 0b111_100_110_001_110,
        '6' => 0b011_100_111_101_111,
        '7' => 0b111_001_010_010_010,
        '8' => 0b111_101_111_101_111,
        '9' => 0b111_101_111_001_110,
        '-' => 0b000_000_111_000_000,
        '.' => 0b000_000_000_000_010,
        '_' => 0b000_000_000_000_111,
        ':' => 0b000_010_000_010_000,
        '/' => 0b001_001_010_100_100,
        ' ' => 0b000_000_000_000_000,
        _ => return None,
    })
}
