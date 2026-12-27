//! Pictures behind the window: the user's own, and a few that are drawn here.
//! Each comes with a blurred copy for what is in front, and its colours.

use std::path::Path;

use image::{
    DynamicImage, Rgba, RgbaImage,
    imageops::{self, FilterType},
};

use crate::{Picture, Result, Rgb, thumbnail::open_picture};

/// Enough for a sharp screen, without filling the memory of the graphics card.
const WIDEST: u32 = 2560;
/// Blurred pictures have no details, so a small one looks the same.
const SOFT_WIDTH: u32 = 480;
const SCENE_SIZE: (u32, u32) = (960, 600);

/// A picture that Tars draws itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scene {
    /// Orange clouds in a blue sky.
    Clouds,
    /// Northern lights.
    Aurora,
    /// Hills behind each other in the mist.
    Hills,
    /// Soft folds of colour.
    Silk,
}

pub enum BackdropSource<'a> {
    Scene(Scene),
    File(&'a Path),
}

#[derive(Debug, Clone)]
pub struct Backdrop {
    pub sharp: Picture,
    pub soft: Picture,
    pub tone: Tone,
}

/// The colours of a picture that decide how text on it can be read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub average: Rgb,
    /// The strongest colour that is unlike the rest. `None` in a grey picture.
    pub accent: Option<Rgb>,
    /// The darkest and lightest parts of the blurred picture.
    pub darkest: Rgb,
    pub lightest: Rgb,
}

/// Loads or draws a picture. `blur` is how far colours run into each other,
/// compared with the width.
pub fn backdrop(source: BackdropSource<'_>, blur: f32) -> Result<Backdrop> {
    let picture = match source {
        BackdropSource::Scene(scene) => {
            let (width, height) = SCENE_SIZE;
            imageops::resize(
                &draw(scene, width, height),
                width * 2,
                height * 2,
                FilterType::CatmullRom,
            )
        }
        BackdropSource::File(path) => {
            let picture = open_picture(path)?;
            if picture.width().max(picture.height()) > WIDEST {
                picture.resize(WIDEST, WIDEST, FilterType::Triangle)
            } else {
                picture
            }
            .into_rgba8()
        }
    };
    let picture = on_black(picture);
    let soft_height = (picture.height() * SOFT_WIDTH / picture.width()).max(1);
    let small = DynamicImage::ImageRgba8(picture.clone()).thumbnail_exact(SOFT_WIDTH, soft_height);
    let soft = imageops::fast_blur(&small.into_rgba8(), (SOFT_WIDTH as f32 * blur).max(0.5));
    let tone = tone(&soft);
    Ok(Backdrop {
        sharp: to_picture(picture),
        soft: to_picture(soft),
        tone,
    })
}

/// A small copy of a scene, to choose it by.
pub fn scene_thumbnail(scene: Scene, width: u32) -> Picture {
    let height = width * SCENE_SIZE.1 / SCENE_SIZE.0;
    to_picture(draw(scene, width, height))
}

/// Nothing can be seen through the window, so a picture has no holes.
fn on_black(mut picture: RgbaImage) -> RgbaImage {
    for Rgba([red, green, blue, alpha]) in picture.pixels_mut() {
        for part in [red, green, blue] {
            *part = (u16::from(*part) * u16::from(*alpha) / 255) as u8;
        }
        *alpha = 255;
    }
    picture
}

/// Puts blue first.
fn to_picture(mut pixels: RgbaImage) -> Picture {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let (width, height) = pixels.dimensions();
    Picture {
        width,
        height,
        pixels: pixels.into_raw(),
    }
}

// Colours

/// How light a colour looks, from 0 to 1, as the rules for readable text count it.
pub fn luminance(Rgb(red, green, blue): Rgb) -> f32 {
    let linear = |part: u8| {
        let part = f32::from(part) / 255.;
        if part <= 0.040_45 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

/// Hue from 0 to 1, how strong the colour is, and its lightest part.
fn hue(Rgb(red, green, blue): Rgb) -> (f32, f32, f32) {
    let [red, green, blue] = [red, green, blue].map(|part| f32::from(part) / 255.);
    let most = red.max(green).max(blue);
    let spread = most - red.min(green).min(blue);
    if spread <= 0. {
        return (0., 0., most);
    }
    let hue = if most == red {
        (green - blue) / spread
    } else if most == green {
        2. + (blue - red) / spread
    } else {
        4. + (red - green) / spread
    };
    ((hue / 6.).rem_euclid(1.), spread, most)
}

fn tone(soft: &RgbaImage) -> Tone {
    const HUES: usize = 24;
    let mut colors: Vec<Rgb> = soft
        .pixels()
        .map(|Rgba([red, green, blue, _])| Rgb(*red, *green, *blue))
        .collect();
    let average = mean(colors.iter().copied().map(|color| (color, 1.)));
    let (main, ..) = hue(average);

    let mut strengths = [0.; HUES];
    let slot = |hue: f32| ((hue * HUES as f32) as usize).min(HUES - 1);
    for color in &colors {
        let (hue, strength, _) = hue(*color);
        strengths[slot(hue)] += strength;
    }
    let share = |index: usize| strengths[index] / colors.len() as f32;
    let best = (0..HUES)
        // Too little of a colour would look like a mistake.
        .filter(|index| share(*index) > 0.004)
        .max_by(|one, other| {
            let score = |index: usize| {
                let here = (index as f32 + 0.5) / HUES as f32;
                let away = (here - main).abs();
                let away = away.min(1. - away) * 2.;
                share(index).sqrt() * (0.4 + away)
            };
            score(*one).total_cmp(&score(*other))
        });
    let accent = best.map(|best| {
        mean(colors.iter().filter_map(|color| {
            let (hue, strength, _) = hue(*color);
            (slot(hue) == best).then_some((*color, strength * strength))
        }))
    });

    colors.sort_by(|one, other| luminance(*one).total_cmp(&luminance(*other)));
    let part = |share: f32| colors[((colors.len() - 1) as f32 * share) as usize];
    Tone {
        average,
        accent,
        darkest: part(0.01),
        lightest: part(0.99),
    }
}

fn mean(colors: impl Iterator<Item = (Rgb, f32)>) -> Rgb {
    let mut sum = [0.; 3];
    let mut weights = 0.;
    for (Rgb(red, green, blue), weight) in colors {
        for (sum, part) in sum.iter_mut().zip([red, green, blue]) {
            *sum += f32::from(part) * weight;
        }
        weights += weight;
    }
    let [red, green, blue] = sum.map(|sum| (sum / weights.max(f32::EPSILON)).round() as u8);
    Rgb(red, green, blue)
}

// Scenes

type Color = [f32; 3];

const fn color(hex: u32) -> Color {
    [
        ((hex >> 16) & 0xFF) as f32,
        ((hex >> 8) & 0xFF) as f32,
        (hex & 0xFF) as f32,
    ]
}

fn mix(from: Color, to: Color, amount: f32) -> Color {
    let amount = amount.clamp(0., 1.);
    std::array::from_fn(|part| from[part] + (to[part] - from[part]) * amount)
}

/// 0 up to `from`, 1 after `to`, and a soft bend between them.
fn step(from: f32, to: f32, value: f32) -> f32 {
    let value = ((value - from) / (to - from)).clamp(0., 1.);
    value * value * (3. - 2. * value)
}

/// A number from 0 to 1 that is always the same for a place.
fn chance(x: i32, y: i32) -> f32 {
    let mut bits = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0xC2B2_AE3D);
    bits = (bits ^ (bits >> 13)).wrapping_mul(0x27D4_EB2F);
    (bits ^ (bits >> 16)) as f32 / u32::MAX as f32
}

/// Soft noise, with waves about 1 long.
fn noise(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (across, down) = (step(0., 1., x - left), step(0., 1., y - top));
    let (left, top) = (left as i32, top as i32);
    let row = |y| {
        let (from, to) = (chance(left, y), chance(left + 1, y));
        from + (to - from) * across
    };
    let (upper, lower) = (row(top), row(top + 1));
    upper + (lower - upper) * down
}

/// Noise with smaller and smaller waves on top of it.
fn rough(x: f32, y: f32, layers: u32) -> f32 {
    let (mut sum, mut size, mut whole) = (0., 0.5, 0.);
    let (mut x, mut y) = (x, y);
    for _ in 0..layers {
        sum += noise(x, y) * size;
        whole += size;
        size *= 0.5;
        // Turned a little, so that the layers don't line up.
        (x, y) = (x * 1.6 - y * 1.2 + 17., x * 1.2 + y * 1.6 + 5.);
    }
    sum / whole
}

fn draw(scene: Scene, width: u32, height: u32) -> RgbaImage {
    let paint = match scene {
        Scene::Clouds => clouds,
        Scene::Aurora => aurora,
        Scene::Hills => hills,
        Scene::Silk => silk,
    };
    let wide = width as f32 / height as f32;
    RgbaImage::from_fn(width, height, |x, y| {
        let (across, down) = (
            (x as f32 + 0.5) / height as f32,
            (y as f32 + 0.5) / height as f32,
        );
        // A little noise keeps smooth colours from showing as stripes.
        let grain = (chance(x as i32, y as i32) - 0.5) * 2.5;
        let [red, green, blue] =
            paint(across, down, wide).map(|part| (part + grain).clamp(0., 255.) as u8);
        Rgba([red, green, blue, 255])
    })
}

fn clouds(x: f32, y: f32, wide: f32) -> Color {
    let sky = mix(color(0x0f4f8f), color(0x5b9bc8), step(0., 0.85, y));
    let sky = mix(sky, color(0xf2c9a0), step(0.62, 1.1, y) * 0.75);
    // More of them to the right and at the bottom.
    let thick = |x: f32, y: f32| {
        let bend = rough(x * 1.3 + 3., y * 1.3, 3) * 0.8;
        let body = rough(x * 1.9 + bend, y * 2.2 + bend + 8., 5);
        body + (x / wide - 0.62) * 0.26 + (y - 0.62) * 0.42
    };
    let here = thick(x, y);
    let cover = step(0.50, 0.60, here);
    // The sun is low at the left.
    let lit = ((here - thick(x - 0.05, y - 0.035)) * 4.2 + 0.52).clamp(0., 1.);
    let cloud = mix(color(0x8a7f9e), color(0xffa75e), step(0.1, 0.75, lit));
    let cloud = mix(cloud, color(0xffe3b8), step(0.65, 1., lit) * 0.9);
    let cloud = mix(cloud, color(0x9d8fa8), step(0.72, 1.05, here) * 0.55);
    mix(sky, cloud, cover * 0.96)
}

fn aurora(x: f32, y: f32, wide: f32) -> Color {
    let night = mix(color(0x050b1f), color(0x0d2b45), step(0., 1., y));
    let star = chance((x * 420.) as i32, (y * 420.) as i32);
    let night = mix(night, [235., 240., 255.], step(0.9985, 1., star) * (1. - y));
    let curtain = |shift: f32, place: f32, tall: f32| {
        let wave = place + (rough(x * 1.3 + shift, shift, 3) - 0.5) * 0.55;
        // Bright at its lower edge, and fading upwards.
        let above = wave - y;
        let edge = step(-0.05, 0.02, above) * (-above.max(0.) / tall).exp();
        edge * (0.55 + 0.75 * noise(x * 26. + shift * 9., y * 0.7 + shift))
    };
    let green = curtain(1.3, 0.66, 0.24);
    let blue = curtain(7.1, 0.52, 0.30);
    let violet = curtain(4.2, 0.40, 0.28);
    let mut sky = mix(night, color(0x3b2a86), violet * 0.75);
    sky = mix(sky, color(0x1f9bb0), blue * 0.60);
    sky = mix(sky, color(0x4ff0a4), green * 0.72);
    // Hills in front.
    let ground = 0.86 + (rough(x * 2.2 + 40., 3., 5) - 0.5) * 0.20 + (x / wide - 0.5) * 0.04;
    mix(sky, color(0x040a14), step(-0.003, 0.004, y - ground))
}

fn hills(x: f32, y: f32, _: f32) -> Color {
    let sky = mix(color(0x9fb4d8), color(0xf7d3bd), step(0., 0.55, y));
    let sun = ((x - 1.12).powi(2) + (y - 0.30).powi(2)).sqrt();
    let mut seen = mix(sky, color(0xfff1d6), (1. - step(0.045, 0.05, sun)) * 0.95);
    seen = mix(seen, color(0xffe4bf), (-sun * 4.).exp() * 0.7);
    const HILLS: [(f32, f32, f32, u32); 5] = [
        (0.44, 0.16, 1.6, 0xb7b3cf),
        (0.55, 0.18, 2.0, 0x8b95bd),
        (0.66, 0.18, 1.7, 0x5f779f),
        (0.78, 0.20, 2.1, 0x37587d),
        (0.92, 0.20, 1.5, 0x173652),
    ];
    for (index, (place, tall, waves, shade)) in HILLS.into_iter().enumerate() {
        let shift = index as f32 * 13.7;
        let ridge = place + (rough(x * waves + shift, shift, 6) - 0.5) * tall;
        // Mist lies in front of the foot of each one.
        let mist = step(0., 0.26, y - ridge) * 0.62;
        let hill = mix(color(shade), color(0xe9d5d3), mist);
        seen = mix(seen, hill, step(-0.0015, 0.0025, y - ridge));
    }
    seen
}

fn silk(x: f32, y: f32, _: f32) -> Color {
    let bend = |x: f32, y: f32| rough(x * 0.9, y * 0.9, 2);
    let (first, second) = (bend(x + 2., y), bend(x + 9., y + 4.));
    let fold = bend(x + first * 2.2, y + second * 2.2);
    let light = (fold * 22. + x * 1.4).sin() * 0.5 + 0.5;
    let mut seen = mix(color(0x27236b), color(0x8b3a86), step(0.25, 0.62, fold));
    seen = mix(seen, color(0xe8776a), step(0.42, 0.80, first));
    seen = mix(seen, color(0x3f7fd6), step(0.45, 0.85, second) * 0.85);
    seen = mix(seen, color(0x140f3d), (1. - light) * 0.45);
    mix(seen, color(0xffe1c9), step(0.80, 1., light) * 0.28)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves(left: [u8; 3], right: [u8; 3]) -> RgbaImage {
        RgbaImage::from_fn(90, 60, |x, _| {
            let [red, green, blue] = if x < 60 { left } else { right };
            Rgba([red, green, blue, 255])
        })
    }

    #[test]
    fn the_accent_is_the_colour_that_stands_out() {
        let Rgb(red, _, blue) = tone(&halves([30, 90, 170], [250, 150, 70])).accent.unwrap();
        assert!(red > 200 && blue < 100, "orange in a blue picture");
        assert_eq!(tone(&halves([20, 20, 20], [200, 200, 200])).accent, None);
    }

    #[test]
    fn the_darkest_and_lightest_parts_are_found() {
        let tone = tone(&halves([10, 10, 10], [240, 240, 240]));
        assert_eq!(tone.darkest, Rgb(10, 10, 10));
        assert_eq!(tone.lightest, Rgb(240, 240, 240));
        assert!(luminance(Rgb(255, 255, 255)) > 0.999);
        assert!(luminance(Rgb(0, 0, 0)) < 0.001);
    }

    #[test]
    fn a_file_is_made_smaller_and_blurred() {
        let path = std::env::temp_dir().join(format!("tars-backdrop-{}.png", std::process::id()));
        halves([255, 0, 0], [0, 0, 255]).save(&path).unwrap();
        let made = backdrop(BackdropSource::File(&path), 0.05).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((made.sharp.width, made.sharp.height), (90, 60));
        assert_eq!((made.soft.width, made.soft.height), (480, 320));
        // Blue comes first. Where the halves meet, the colours have mixed.
        assert_eq!(made.sharp.pixels[..4], [0, 0, 255, 255]);
        let middle = &made.soft.pixels[(160 * 480 + 320) * 4..][..4];
        assert!(middle[0] > 60 && middle[2] > 60, "{middle:?}");
        assert!(backdrop(BackdropSource::File(Path::new(file!())), 0.05).is_err());
    }

    #[test]
    fn every_scene_has_colours() {
        for scene in [Scene::Clouds, Scene::Aurora, Scene::Hills, Scene::Silk] {
            let small = scene_thumbnail(scene, 96);
            assert_eq!((small.width, small.height), (96, 60));
            let mut pixels = RgbaImage::from_raw(96, 60, small.pixels).unwrap();
            pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
            assert!(tone(&pixels).accent.is_some(), "{scene:?}");
        }
    }
}
