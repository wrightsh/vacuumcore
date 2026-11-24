//! Colour parsing, the OKLCH accent ramp, and contrast.

use egui::Color32;

/// `#rrggbb` or `#rrggbbaa`.
pub fn parse_hex(text: &str) -> Option<Color32> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.is_ascii() || !(hex.len() == 6 || hex.len() == 8) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let (r, g, b) = (byte(0)?, byte(2)?, byte(4)?);
    let a = if hex.len() == 8 { byte(6)? } else { 255 };
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// `#rrggbb`, or `#rrggbbaa` when not opaque.
pub fn format_hex(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB (0..1 per channel) to OKLab.
fn to_oklab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (r, g, b) = (srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab to linear sRGB, unclamped.
fn from_oklab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

fn in_gamut(rgb: [f32; 3]) -> bool {
    rgb.iter().all(|c| (-0.000_5..=1.000_5).contains(c))
}

/// An OKLCH colour as sRGB, with the chroma reduced until it fits the gamut.
fn oklch_to_color(l: f32, c: f32, h: f32) -> Color32 {
    let lab = |c: f32| [l, c * h.cos(), c * h.sin()];
    let mut lo = 0.0_f32;
    let mut chroma = c;
    if !in_gamut(from_oklab(lab(chroma))) {
        let mut hi = c;
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if in_gamut(from_oklab(lab(mid))) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        chroma = lo;
    }
    let [r, g, b] = from_oklab(lab(chroma)).map(|c| linear_to_srgb(c.clamp(0.0, 1.0)));
    let byte = |c: f32| (c * 255.0).round() as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

/// Lightness of step 50 and step 900.
const L_LIGHTEST: f32 = 0.97;
const L_DARKEST: f32 = 0.22;
/// Chroma at the two ends, as a share of the seed's.
const END_CHROMA: f32 = 0.35;

/// The ten steps (50, 100, 200, …, 900) of a ramp computed from `seed`: the
/// seed's hue, lightness stepped evenly in OKLCH from near white to near
/// black, and chroma reduced at both ends.
pub fn ramp_from_seed(seed: Color32) -> [Color32; 10] {
    let [r, g, b, _] = seed.to_srgba_unmultiplied();
    let [l, a, b] = to_oklab([r, g, b].map(|c| f32::from(c) / 255.0));
    let _ = l;
    let chroma = (a * a + b * b).sqrt();
    let hue = b.atan2(a);
    std::array::from_fn(|i| {
        let t = i as f32 / 9.0;
        let lightness = L_LIGHTEST + (L_DARKEST - L_LIGHTEST) * t;
        let edge = (2.0 * t - 1.0).powi(2);
        let scale = 1.0 - (1.0 - END_CHROMA) * edge;
        oklch_to_color(lightness, chroma * scale, hue)
    })
}

fn luminance(color: Color32) -> f32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let l = |c: u8| srgb_to_linear(f32::from(c) / 255.0);
    0.2126 * l(r) + 0.7152 * l(g) + 0.0722 * l(b)
}

/// WCAG contrast ratio of two colours, 1 to 21. Alpha is ignored.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Whether the colour is closer to black than to white.
pub(crate) fn is_dark(color: Color32) -> bool {
    luminance(color) < 0.18
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        for text in ["#000000", "#ffffff", "#ffb000", "#ffffff80"] {
            assert_eq!(format_hex(parse_hex(text).unwrap()), text);
        }
        assert_eq!(parse_hex(" #FFB000 "), parse_hex("#ffb000"));
        for bad in ["ffb000", "#ffb00", "#ggb000", "#ffb0000", "", "#é12345"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_translucent_colour_survives_being_written_and_read() {
        for a in 1..=255u16 {
            for p in 0..=a {
                let (a, p) = (a as u8, p as u8);
                let color = Color32::from_rgba_premultiplied(p, p, p, a);
                assert_eq!(parse_hex(&format_hex(color)), Some(color), "{color:?}");
            }
        }
    }

    #[test]
    fn contrast_extremes() {
        let (black, white) = (Color32::BLACK, Color32::WHITE);
        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 0.001);
    }

    #[test]
    fn a_ramp_steps_evenly_from_light_to_dark_in_the_seeds_hue() {
        let seed = parse_hex("#ffb000").unwrap();
        let ramp = ramp_from_seed(seed);
        // Lightness only goes down.
        let lum: Vec<f32> = ramp.iter().map(|c| luminance(*c)).collect();
        assert!(lum.windows(2).all(|w| w[0] > w[1]), "{lum:?}");
        assert!(
            contrast_ratio(ramp[0], Color32::WHITE) < 1.2,
            "step 50 is near white"
        );
        assert!(
            contrast_ratio(ramp[9], Color32::BLACK) < 2.0,
            "step 900 is near black"
        );
        // The hue is the seed's: the middle steps are warm (red above blue).
        let [r, _, b, _] = ramp[5].to_srgba_unmultiplied();
        assert!(r > b);
    }

    #[test]
    fn a_grey_seed_gives_a_grey_ramp() {
        let ramp = ramp_from_seed(parse_hex("#808080").unwrap());
        for c in ramp {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{c:?}");
        }
    }
}
