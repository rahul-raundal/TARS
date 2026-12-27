//! A font whose letters are made of dots, like those on an LED sign. It is put
//! together here, so Tars needs no font file of someone else.

use std::collections::BTreeMap;

/// The name to use the font with.
pub const DOT_FONT: &str = "Tars Dots";

/// Units from the middle of one dot to the middle of the next. A capital is
/// seven dots high, a bit more than in most fonts, so that the dots stay apart.
/// The font has 1000 units.
const STEP: i16 = 112;
const UNITS: u16 = 1000;
const ASCENT: i16 = 1020;
const DESCENT: i16 = -230;
const WIDTH: usize = 5;
/// Without a bold font of its own, Windows draws each dot twice.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Weight {
    Regular,
    Bold,
}

impl Weight {
    const fn radius(self) -> i16 {
        match self {
            Self::Regular => 42,
            Self::Bold => 46,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Regular => "Regular",
            Self::Bold => "Bold",
        }
    }
}

/// Rows of dots above the letters, for accents.
const ABOVE: usize = 2;

/// The dots of a letter, column by column from the left. The lowest bit is the
/// top of a capital, and the highest one is below the line.
type Dots = [u8; WIDTH];

/// The characters from `!` to `~`.
#[rustfmt::skip]
const LETTERS: [Dots; 94] = [
    [0x00, 0x00, 0x5F, 0x00, 0x00], [0x00, 0x07, 0x00, 0x07, 0x00], // ! "
    [0x14, 0x7F, 0x14, 0x7F, 0x14], [0x24, 0x2A, 0x7F, 0x2A, 0x12], // # $
    [0x23, 0x13, 0x08, 0x64, 0x62], [0x36, 0x49, 0x55, 0x22, 0x50], // % &
    [0x00, 0x00, 0x07, 0x00, 0x00], [0x00, 0x1C, 0x22, 0x41, 0x00], // ' (
    [0x00, 0x41, 0x22, 0x1C, 0x00], [0x2A, 0x1C, 0x7F, 0x1C, 0x2A], // ) *
    [0x08, 0x08, 0x3E, 0x08, 0x08], [0x00, 0x80, 0x60, 0x00, 0x00], // + ,
    [0x08, 0x08, 0x08, 0x08, 0x08], [0x00, 0x00, 0x40, 0x00, 0x00], // - .
    [0x20, 0x10, 0x08, 0x04, 0x02], [0x3E, 0x41, 0x41, 0x41, 0x3E], // / 0
    [0x00, 0x42, 0x7F, 0x40, 0x00], [0x62, 0x51, 0x49, 0x49, 0x46], // 1 2
    [0x22, 0x41, 0x49, 0x49, 0x36], [0x18, 0x14, 0x12, 0x7F, 0x10], // 3 4
    [0x27, 0x45, 0x45, 0x45, 0x39], [0x3E, 0x49, 0x49, 0x49, 0x32], // 5 6
    [0x01, 0x71, 0x09, 0x05, 0x03], [0x36, 0x49, 0x49, 0x49, 0x36], // 7 8
    [0x26, 0x49, 0x49, 0x49, 0x3E], [0x00, 0x00, 0x24, 0x00, 0x00], // 9 :
    [0x00, 0x80, 0x64, 0x00, 0x00], [0x08, 0x14, 0x22, 0x41, 0x00], // ; <
    [0x14, 0x14, 0x14, 0x14, 0x14], [0x00, 0x41, 0x22, 0x14, 0x08], // = >
    [0x02, 0x01, 0x51, 0x09, 0x06], [0x3E, 0x41, 0x5D, 0x55, 0x1E], // ? @
    [0x7E, 0x09, 0x09, 0x09, 0x7E], [0x7F, 0x49, 0x49, 0x49, 0x36], // A B
    [0x3E, 0x41, 0x41, 0x41, 0x22], [0x7F, 0x41, 0x41, 0x41, 0x3E], // C D
    [0x7F, 0x49, 0x49, 0x49, 0x41], [0x7F, 0x09, 0x09, 0x09, 0x01], // E F
    [0x3E, 0x41, 0x49, 0x49, 0x3A], [0x7F, 0x08, 0x08, 0x08, 0x7F], // G H
    [0x00, 0x41, 0x7F, 0x41, 0x00], [0x20, 0x40, 0x40, 0x40, 0x3F], // I J
    [0x7F, 0x08, 0x14, 0x22, 0x41], [0x7F, 0x40, 0x40, 0x40, 0x40], // K L
    [0x7F, 0x02, 0x0C, 0x02, 0x7F], [0x7F, 0x04, 0x08, 0x10, 0x7F], // M N
    [0x3E, 0x41, 0x41, 0x41, 0x3E], [0x7F, 0x09, 0x09, 0x09, 0x06], // O P
    [0x3E, 0x41, 0x51, 0x21, 0x5E], [0x7F, 0x09, 0x19, 0x29, 0x46], // Q R
    [0x26, 0x49, 0x49, 0x49, 0x32], [0x01, 0x01, 0x7F, 0x01, 0x01], // S T
    [0x3F, 0x40, 0x40, 0x40, 0x3F], [0x1F, 0x20, 0x40, 0x20, 0x1F], // U V
    [0x7F, 0x20, 0x18, 0x20, 0x7F], [0x63, 0x14, 0x08, 0x14, 0x63], // W X
    [0x03, 0x04, 0x78, 0x04, 0x03], [0x61, 0x51, 0x49, 0x45, 0x43], // Y Z
    [0x00, 0x7F, 0x41, 0x41, 0x00], [0x02, 0x04, 0x08, 0x10, 0x20], // [ \
    [0x00, 0x41, 0x41, 0x7F, 0x00], [0x04, 0x02, 0x01, 0x02, 0x04], // ] ^
    [0x40, 0x40, 0x40, 0x40, 0x40], [0x00, 0x01, 0x02, 0x04, 0x00], // _ `
    [0x20, 0x54, 0x54, 0x54, 0x78], [0x7F, 0x44, 0x44, 0x44, 0x38], // a b
    [0x38, 0x44, 0x44, 0x44, 0x28], [0x38, 0x44, 0x44, 0x44, 0x7F], // c d
    [0x38, 0x54, 0x54, 0x54, 0x18], [0x00, 0x08, 0x7E, 0x09, 0x02], // e f
    [0x18, 0xA4, 0xA4, 0xA4, 0x7C], [0x7F, 0x08, 0x04, 0x04, 0x78], // g h
    [0x00, 0x00, 0x7D, 0x00, 0x00], [0x00, 0x80, 0x80, 0x7D, 0x00], // i j
    [0x00, 0x7F, 0x10, 0x28, 0x44], [0x00, 0x3F, 0x40, 0x40, 0x00], // k l
    [0x7C, 0x04, 0x78, 0x04, 0x78], [0x7C, 0x08, 0x04, 0x04, 0x78], // m n
    [0x38, 0x44, 0x44, 0x44, 0x38], [0xFC, 0x24, 0x24, 0x24, 0x18], // o p
    [0x18, 0x24, 0x24, 0x24, 0xFC], [0x00, 0x7C, 0x08, 0x04, 0x04], // q r
    [0x48, 0x54, 0x54, 0x54, 0x24], [0x00, 0x04, 0x3F, 0x44, 0x20], // s t
    [0x3C, 0x40, 0x40, 0x20, 0x7C], [0x1C, 0x20, 0x40, 0x20, 0x1C], // u v
    [0x3C, 0x40, 0x30, 0x40, 0x3C], [0x44, 0x28, 0x10, 0x28, 0x44], // w x
    [0x1C, 0xA0, 0xA0, 0xA0, 0x7C], [0x44, 0x64, 0x54, 0x4C, 0x44], // y z
    [0x00, 0x08, 0x36, 0x41, 0x00], [0x00, 0x00, 0x7F, 0x00, 0x00], // { |
    [0x00, 0x41, 0x36, 0x08, 0x00], [0x08, 0x04, 0x08, 0x10, 0x08], // } ~
];

/// Columns with a dot, in the upper and the lower row above a letter.
const ACCENTS: [(&str, [&[usize]; 2]); 6] = [
    // Each letter is followed by the same one with the accent.
    ("AÀEÈIÌOÒUÙaàeèiìoòuù", [&[1], &[2]]),
    ("AÁEÉIÍOÓUÚYÝaáeéiíoóuúyýCĆcćNŃnńSŚsśZŹzź", [&[3], &[2]]),
    ("AÂEÊIÎOÔUÛaâeêiîoôuû", [&[2], &[1, 3]]),
    ("AÃNÑOÕaãnñoõ", [&[1, 4], &[0, 3]]),
    ("AÄEËIÏOÖUÜaäeëiïoöuüyÿ", [&[], &[1, 3]]),
    ("AÅaåUŮuůZŻzż", [&[2], &[2]]),
];

/// Characters that look the same in dots.
const ALIKE: [(char, char); 8] = [
    ('\u{2018}', '\''),
    ('\u{2019}', '\''),
    ('\u{201c}', '"'),
    ('\u{201d}', '"'),
    ('\u{2010}', '-'),
    ('\u{2011}', '-'),
    ('\u{2013}', '-'),
    ('\u{2014}', '-'),
];

/// Where the dots of a character are: columns from the left, and rows from the
/// top of a capital, which are negative for accents.
fn drawings() -> BTreeMap<char, Vec<(i16, i16)>> {
    let mut drawings: BTreeMap<char, Vec<(i16, i16)>> = ('!'..='~')
        .zip(LETTERS)
        .map(|(char, columns)| (char, dots(columns)))
        .collect();
    for (letters, [upper, lower]) in ACCENTS {
        let letters: Vec<char> = letters.chars().collect();
        for pair in letters.as_chunks::<2>().0 {
            let [plain, accented] = *pair;
            let mut dots = drawings[&plain].clone();
            if plain == 'i' {
                // The accent takes the place of its dot.
                dots.retain(|(_, row)| *row > 0);
            }
            // Small letters start two rows lower.
            let line = if plain.is_uppercase() { 0 } else { 2 };
            for (row, columns) in [(line - ABOVE as i16, upper), (line - 1, lower)] {
                dots.extend(columns.iter().map(|column| (*column as i16, row)));
            }
            drawings.insert(accented, dots);
        }
    }
    for (plain, with_tail) in [('C', 'Ç'), ('c', 'ç')] {
        let mut dots = drawings[&plain].clone();
        dots.push((2, 7));
        drawings.insert(with_tail, dots);
    }
    for (other, same) in ALIKE {
        drawings.insert(other, drawings[&same].clone());
    }
    drawings.insert('\u{2026}', vec![(0, 6), (2, 6), (4, 6)]);
    for middle in ['\u{b7}', '\u{2022}'] {
        drawings.insert(middle, vec![(2, 3)]);
    }
    drawings.insert(' ', Vec::new());
    drawings.insert('\u{a0}', Vec::new());
    drawings
}

fn dots(columns: Dots) -> Vec<(i16, i16)> {
    let columns = (0..).zip(columns);
    columns
        .flat_map(|(column, bits)| {
            (0..8)
                .filter(move |row| bits & (1 << row) != 0)
                .map(move |row| (column, row))
        })
        .collect()
}

struct Glyph {
    advance: u16,
    left: i16,
    /// What the `glyf` table says about it. Empty for a space.
    outline: Vec<u8>,
    contours: u16,
}

/// The four sides of a dot, and the corners that bend the lines between them.
const ROUND: [(i16, i16, bool); 8] = [
    (0, 1, true),
    (1, 1, false),
    (1, 0, true),
    (1, -1, false),
    (0, -1, true),
    (-1, -1, false),
    (-1, 0, true),
    (-1, 1, false),
];

impl Glyph {
    fn new(char: char, dots: &[(i16, i16)], radius: i16) -> Self {
        let first = dots.iter().map(|(column, _)| *column).min().unwrap_or(0);
        let last = dots.iter().map(|(column, _)| *column).max().unwrap_or(1);
        // All digits are equally wide, so numbers don't jump as they change.
        let (first, last) = if char.is_ascii_digit() {
            (0, WIDTH as i16 - 1)
        } else {
            (first, last)
        };
        let middle = |(column, row): (i16, i16)| {
            (
                (column - first) * STEP + STEP / 2 + STEP / 4,
                (6 - row) * STEP + STEP / 2,
            )
        };
        let advance = ((last - first + 1) * STEP + STEP * 3 / 5) as u16;
        let centres: Vec<(i16, i16)> = dots.iter().copied().map(middle).collect();
        let edge = |values: &mut dyn Iterator<Item = i16>| {
            values.fold((i16::MAX, i16::MIN), |(least, most), value| {
                (least.min(value - radius), most.max(value + radius))
            })
        };
        if centres.is_empty() {
            return Self {
                advance,
                left: 0,
                outline: Vec::new(),
                contours: 0,
            };
        }
        let (left, right) = edge(&mut centres.iter().map(|(x, _)| *x));
        let (bottom, top) = edge(&mut centres.iter().map(|(_, y)| *y));
        let mut outline = Vec::new();
        let mut put = |value: i16| outline.extend(value.to_be_bytes());
        put(centres.len() as i16);
        [left, bottom, right, top].into_iter().for_each(&mut put);
        for contour in 1..=centres.len() {
            put((contour * ROUND.len() - 1) as i16);
        }
        // No instructions for small sizes.
        put(0);
        let points: Vec<(i16, i16, bool)> = centres
            .iter()
            .flat_map(|(x, y)| {
                ROUND.map(|(right, up, on)| (x + right * radius, y + up * radius, on))
            })
            .collect();
        outline.extend(points.iter().map(|(_, _, on)| u8::from(*on)));
        let mut steps = |part: fn(&(i16, i16, bool)) -> i16| {
            let mut before = 0;
            for point in &points {
                outline.extend((part(point) - before).to_be_bytes());
                before = part(point);
            }
        };
        steps(|point| point.0);
        steps(|point| point.1);
        // Each one has to start at a multiple of four.
        outline.resize(outline.len().next_multiple_of(4), 0);
        Self {
            advance,
            left,
            outline,
            contours: centres.len() as u16,
        }
    }
}

/// Numbers in the order that font files have them.
#[derive(Default)]
struct Table(Vec<u8>);

impl Table {
    fn u16(&mut self, values: impl IntoIterator<Item = u16>) -> &mut Self {
        for value in values {
            self.0.extend(value.to_be_bytes());
        }
        self
    }

    fn i16(&mut self, values: impl IntoIterator<Item = i16>) -> &mut Self {
        for value in values {
            self.0.extend(value.to_be_bytes());
        }
        self
    }

    fn u32(&mut self, values: impl IntoIterator<Item = u32>) -> &mut Self {
        for value in values {
            self.0.extend(value.to_be_bytes());
        }
        self
    }
}

/// The font for normal and for bold text, as TrueType files.
pub fn dot_fonts() -> [Vec<u8>; 2] {
    [Weight::Regular, Weight::Bold].map(font)
}

fn font(weight: Weight) -> Vec<u8> {
    let radius = weight.radius();
    let is_bold = weight == Weight::Bold;
    let drawings = drawings();
    // The first glyph is for characters that the font lacks: an empty box.
    let ring = (0..5).flat_map(|column| {
        (0..7)
            .filter(move |row| column % 4 == 0 || row % 6 == 0)
            .map(move |row| (column, row))
    });
    let mut glyphs = vec![Glyph::new('\0', &ring.collect::<Vec<_>>(), radius)];
    glyphs.extend(
        drawings
            .iter()
            .map(|(char, dots)| Glyph::new(*char, dots, radius)),
    );
    let codes: Vec<u16> = drawings
        .keys()
        .map(|char| u32::from(*char) as u16)
        .collect();

    let mut outlines = Vec::new();
    let mut places = Table::default();
    let mut widths = Table::default();
    for glyph in &glyphs {
        places.u32([outlines.len() as u32]);
        outlines.extend(&glyph.outline);
        widths.u16([glyph.advance]).i16([glyph.left]);
    }
    places.u32([outlines.len() as u32]);

    let widest = glyphs.iter().map(|glyph| glyph.advance).max().unwrap_or(0);
    let most_dots = glyphs.iter().map(|glyph| glyph.contours).max().unwrap_or(0);
    let count = glyphs.len() as u16;

    let mut head = Table::default();
    head.u32([0x0001_0000, 0x0001_0000, 0, 0x5F0F_3CF5])
        .u16([0b11, UNITS])
        // Made and changed at the start of 1904.
        .u32([0; 4])
        .i16([0, DESCENT, widest as i16, ASCENT])
        .u16([u16::from(is_bold), 8])
        .i16([2, 1, 0]);

    let mut across = Table::default();
    across
        .u32([0x0001_0000])
        .i16([ASCENT, DESCENT, 0])
        .u16([widest])
        .i16([0, 0, widest as i16, 1, 0, 0, 0, 0, 0, 0, 0])
        .u16([count]);

    let mut most = Table::default();
    most.u32([0x0001_0000])
        .u16([count, most_dots * ROUND.len() as u16, most_dots])
        .u16([0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);

    let mut windows = Table::default();
    windows
        .u16([4, 500, if is_bold { 700 } else { 400 }, 5, 0])
        .i16([650, 600, 0, 75, 650, 600, 0, 350, STEP, 300, 0]);
    windows.0.extend([0; 10]);
    windows.u32([0b11, 0, 0, 0]);
    windows.0.extend(b"TARS");
    windows
        .u16([if is_bold { 0x20 } else { 0x40 }])
        .u16([codes[0], codes[codes.len() - 1]])
        .i16([ASCENT, DESCENT, 0])
        .u16([ASCENT as u16, DESCENT.unsigned_abs()])
        .u32([1, 0])
        .i16([5 * STEP, 7 * STEP])
        .u16([0, 32, 1]);

    let mut post = Table::default();
    post.u32([0x0003_0000, 0]).i16([-150, STEP]).u32([0; 5]);

    file(vec![
        (*b"OS/2", windows.0),
        (*b"cmap", characters(&codes)),
        (*b"glyf", outlines),
        (*b"head", head.0),
        (*b"hhea", across.0),
        (*b"hmtx", widths.0),
        (*b"loca", places.0),
        (*b"maxp", most.0),
        (*b"name", names(weight)),
        (*b"post", post.0),
    ])
}

/// Which glyph each character has. They are numbered in the same order.
fn characters(codes: &[u16]) -> Vec<u8> {
    // Characters that follow each other share an entry.
    let mut runs: Vec<(u16, u16, u16)> = Vec::new();
    for (glyph, code) in (1..).zip(codes) {
        match runs.last_mut() {
            Some((_, last, _)) if *last + 1 == *code => *last = *code,
            _ => runs.push((*code, *code, glyph)),
        }
    }
    runs.push((0xFFFF, 0xFFFF, 0));
    let count = runs.len() as u16;
    let power = 1 << count.ilog2();
    let mut table = Table::default();
    table
        .u16([0, 1, 3, 1])
        .u32([12])
        .u16([4, 16 + 8 * count, 0])
        .u16([count * 2, power * 2, count.ilog2() as u16])
        .u16([(count - power) * 2])
        .u16(runs.iter().map(|(_, last, _)| *last))
        .u16([0])
        .u16(runs.iter().map(|(first, _, _)| *first))
        .u16(
            runs.iter()
                .map(|(first, _, glyph)| glyph.wrapping_sub(*first)),
        )
        .u16(runs.iter().map(|_| 0));
    table.0
}

fn names(weight: Weight) -> Vec<u8> {
    let style = weight.name();
    let whole = format!("{DOT_FONT} {style}");
    let names = [
        (1, DOT_FONT),
        (2, style),
        (3, &whole),
        (4, &whole),
        (5, "Version 1.0"),
        (6, &whole.replace(' ', "")),
    ];
    let mut table = Table::default();
    table.u16([0, names.len() as u16, 6 + 12 * names.len() as u16]);
    let mut texts = Table::default();
    for (id, name) in names {
        let start = texts.0.len() as u16;
        texts.u16(name.encode_utf16());
        // For Windows, in Unicode, in American English.
        table.u16([3, 1, 0x409, id, texts.0.len() as u16 - start, start]);
    }
    table.0.extend(texts.0);
    table.0
}

fn sum(bytes: &[u8]) -> u32 {
    bytes.chunks(4).fold(0, |sum: u32, part| {
        let mut word = [0; 4];
        word[..part.len()].copy_from_slice(part);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// Puts the tables behind each other, with a list of them at the start.
fn file(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let count = tables.len() as u16;
    let power = 1 << count.ilog2();
    let mut start = Table::default();
    start.u32([0x0001_0000]).u16([
        count,
        power * 16,
        count.ilog2() as u16,
        (count - power) * 16,
    ]);
    let mut rest: Vec<u8> = Vec::new();
    let before = start.0.len() + 16 * tables.len();
    let mut head = 0;
    for (name, table) in tables {
        let place = before + rest.len();
        if name == *b"head" {
            head = place;
        }
        start.0.extend(name);
        start.u32([sum(&table), place as u32, table.len() as u32]);
        rest.extend(table);
        rest.resize(rest.len().next_multiple_of(4), 0);
    }
    let mut file = start.0;
    file.extend(rest);
    let whole = 0xB1B0_AFBA_u32.wrapping_sub(sum(&file));
    file[head + 8..head + 12].copy_from_slice(&whole.to_be_bytes());
    file
}

#[cfg(test)]
mod tests {
    use resvg::usvg;

    use super::*;

    fn draw(text: &str) -> Option<(f32, resvg::tiny_skia::Pixmap)> {
        let mut options = usvg::Options::default();
        for font in dot_fonts() {
            options.fontdb_mut().load_font_data(font);
        }
        assert_eq!(options.fontdb.len(), 2);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="140"><text x="10" y="100" font-size="100" font-family="{DOT_FONT}">{text}</text></svg>"#
        );
        let tree = usvg::Tree::from_str(&svg, &options).unwrap();
        let width = tree.root().bounding_box().width();
        (width > 0.).then(|| (width, crate::draw_map(&tree, 1.).unwrap()))
    }

    #[test]
    fn the_font_draws_its_letters_as_dots() {
        let (_, map) = draw("I").unwrap();
        let ink = |x: u32, y: u32| map.pixel(x, y).unwrap().alpha();
        // The middle column of an I, whose dots are eleven pixels apart.
        let x = 10 + 19;
        assert_eq!(ink(x, 100 - 6), 255);
        assert_eq!(ink(x, 100 - 17), 255);
        assert!(ink(x, 100 - 12) < 128, "there is space between the dots");
        assert_eq!(ink(x, 100 - 73), 255);
        assert_eq!(ink(x, 100 - 85), 0, "a capital is seven dots high");
    }

    #[test]
    fn letters_have_their_own_widths_and_digits_the_same() {
        let width = |text| draw(text).unwrap().0;
        assert!(width("iiii") < width("mmmm") / 2.);
        assert!((width("8118") - width("8008")).abs() < 0.1);
    }

    #[test]
    fn accents_are_part_of_the_font() {
        let drawings = drawings();
        let small = &drawings[&'é'];
        assert!(small.contains(&(3, 0)) && small.contains(&(2, 1)));
        assert!(drawings[&'É'].contains(&(2, -1)));
        // No i has both its dot and an accent.
        assert!(!drawings[&'î'].contains(&(2, 1)));
        for char in "Ça été naïf, “señor” – ÿ…".chars() {
            assert!(drawings.contains_key(&char), "{char}");
        }
    }
}
