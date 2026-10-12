//! Procreate blend modes and their per-pixel formulas, which follow the PDF
//! blend mode specification as ported from silicate's compositing shader.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Add,
    Lighten,
    Exclusion,
    Difference,
    Subtract,
    LinearBurn,
    ColorDodge,
    ColorBurn,
    Overlay,
    HardLight,
    Color,
    Luminosity,
    Hue,
    Saturation,
    SoftLight,
    Darken,
    HardMix,
    VividLight,
    LinearLight,
    PinLight,
    LighterColor,
    DarkerColor,
    Divide,
    /// An id this library doesn't recognise; composited as `Normal`.
    #[serde(untagged)]
    Unknown(u32),
}

impl BlendMode {
    /// Procreate's UI order, for pickers.
    pub const ALL: [BlendMode; 26] = [
        BlendMode::Multiply,
        BlendMode::Darken,
        BlendMode::ColorBurn,
        BlendMode::LinearBurn,
        BlendMode::DarkerColor,
        BlendMode::Normal,
        BlendMode::Lighten,
        BlendMode::Screen,
        BlendMode::ColorDodge,
        BlendMode::Add,
        BlendMode::LighterColor,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::HardLight,
        BlendMode::VividLight,
        BlendMode::LinearLight,
        BlendMode::PinLight,
        BlendMode::HardMix,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Subtract,
        BlendMode::Divide,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];

    pub fn from_id(id: u32) -> Self {
        use BlendMode::*;
        match id {
            0 => Normal,
            1 => Multiply,
            2 => Screen,
            3 => Add,
            4 => Lighten,
            5 => Exclusion,
            6 => Difference,
            7 => Subtract,
            8 => LinearBurn,
            9 => ColorDodge,
            10 => ColorBurn,
            11 => Overlay,
            12 => HardLight,
            13 => Color,
            14 => Luminosity,
            15 => Hue,
            16 => Saturation,
            17 => SoftLight,
            19 => Darken,
            20 => HardMix,
            21 => VividLight,
            22 => LinearLight,
            23 => PinLight,
            24 => LighterColor,
            25 => DarkerColor,
            26 => Divide,
            other => Unknown(other),
        }
    }

    pub fn id(self) -> u32 {
        use BlendMode::*;
        match self {
            Normal => 0,
            Multiply => 1,
            Screen => 2,
            Add => 3,
            Lighten => 4,
            Exclusion => 5,
            Difference => 6,
            Subtract => 7,
            LinearBurn => 8,
            ColorDodge => 9,
            ColorBurn => 10,
            Overlay => 11,
            HardLight => 12,
            Color => 13,
            Luminosity => 14,
            Hue => 15,
            Saturation => 16,
            SoftLight => 17,
            Darken => 19,
            HardMix => 20,
            VividLight => 21,
            LinearLight => 22,
            PinLight => 23,
            LighterColor => 24,
            DarkerColor => 25,
            Divide => 26,
            Unknown(id) => id,
        }
    }

    pub fn name(self) -> &'static str {
        use BlendMode::*;
        match self {
            Normal | Unknown(_) => "Normal",
            Multiply => "Multiply",
            Screen => "Screen",
            Add => "Add",
            Lighten => "Lighten",
            Exclusion => "Exclusion",
            Difference => "Difference",
            Subtract => "Subtract",
            LinearBurn => "Linear Burn",
            ColorDodge => "Color Dodge",
            ColorBurn => "Color Burn",
            Overlay => "Overlay",
            HardLight => "Hard Light",
            Color => "Color",
            Luminosity => "Luminosity",
            Hue => "Hue",
            Saturation => "Saturation",
            SoftLight => "Soft Light",
            Darken => "Darken",
            HardMix => "Hard Mix",
            VividLight => "Vivid Light",
            LinearLight => "Linear Light",
            PinLight => "Pin Light",
            LighterColor => "Lighter Color",
            DarkerColor => "Darker Color",
            Divide => "Divide",
        }
    }

    /// The abbreviation Procreate shows in its layer list.
    pub fn short_name(self) -> &'static str {
        use BlendMode::*;
        match self {
            Normal | Unknown(_) => "N",
            Multiply => "M",
            Screen => "S",
            Add => "A",
            Lighten => "Li",
            Exclusion => "E",
            Difference => "Di",
            Subtract => "Su",
            LinearBurn => "Lb",
            ColorDodge => "Cd",
            ColorBurn => "Cb",
            Overlay => "O",
            HardLight => "Hl",
            Color => "Co",
            Luminosity => "L",
            Hue => "H",
            Saturation => "Sa",
            SoftLight => "Sl",
            Darken => "D",
            HardMix => "Hm",
            VividLight => "Vl",
            LinearLight => "Ll",
            PinLight => "Pl",
            LighterColor => "Lc",
            DarkerColor => "Dc",
            Divide => "Dv",
        }
    }

    /// The four-character Photoshop blend key.
    pub fn psd_key(self) -> &'static [u8; 4] {
        use BlendMode::*;
        match self {
            Normal | Unknown(_) => b"norm",
            Multiply => b"mul ",
            Screen => b"scrn",
            Add => b"lddg",
            Lighten => b"lite",
            Exclusion => b"smud",
            Difference => b"diff",
            Subtract => b"fsub",
            LinearBurn => b"lbrn",
            ColorDodge => b"div ",
            ColorBurn => b"idiv",
            Overlay => b"over",
            HardLight => b"hLit",
            Color => b"colr",
            Luminosity => b"lum ",
            Hue => b"hue ",
            Saturation => b"sat ",
            SoftLight => b"sLit",
            Darken => b"dark",
            HardMix => b"hMix",
            VividLight => b"vLit",
            LinearLight => b"lLit",
            PinLight => b"pLit",
            LighterColor => b"lgCl",
            DarkerColor => b"dkCl",
            Divide => b"fdiv",
        }
    }

    pub fn is_normal(self) -> bool {
        matches!(self, BlendMode::Normal | BlendMode::Unknown(_))
    }

    /// Blends straight (non-premultiplied) backdrop `b` with source `s`.
    pub fn apply(self, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
        use BlendMode::*;
        let out = match self {
            Normal | Unknown(_) => s,
            Multiply => map(b, s, |b, s| b * s),
            Screen => map(b, s, screen),
            Add => map(b, s, |b, s| (b + s).min(1.0)),
            Lighten => map(b, s, f32::max),
            Exclusion => map(b, s, |b, s| b + s - 2.0 * b * s),
            Difference => map(b, s, |b, s| (b - s).abs()),
            Subtract => map(b, s, |b, s| (b - s).max(0.0)),
            LinearBurn => map(b, s, linear_burn),
            ColorDodge => map(b, s, color_dodge),
            ColorBurn => map(b, s, color_burn),
            Overlay => map(b, s, |b, s| hard_light(s, b)),
            HardLight => map(b, s, hard_light),
            SoftLight => map(b, s, soft_light),
            Darken => map(b, s, f32::min),
            HardMix => map(b, s, |b, s| if vivid_light(b, s) < 0.5 { 0.0 } else { 1.0 }),
            VividLight => map(b, s, vivid_light),
            LinearLight => map(b, s, |b, s| if s <= 0.5 { linear_burn(b, 2.0 * s) } else { (b + 2.0 * (s - 0.5)).min(1.0) }),
            PinLight => map(b, s, |b, s| if s <= 0.5 { b.min(2.0 * s) } else { b.max(2.0 * (s - 0.5)) }),
            Divide => map(b, s, |b, s| if s <= 0.0 { if b > 0.0 { 1.0 } else { 0.0 } } else { (b / s).min(1.0) }),
            LighterColor => {
                if lum(b) < lum(s) {
                    s
                } else {
                    b
                }
            }
            DarkerColor => {
                if lum(b) > lum(s) {
                    s
                } else {
                    b
                }
            }
            Color => set_lum(s, lum(b)),
            Luminosity => set_lum(b, lum(s)),
            Hue => set_lum(set_sat(s, sat(b)), lum(b)),
            Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        };
        out.map(|c| c.clamp(0.0, 1.0))
    }
}

/// Composites premultiplied `src` (alpha already scaled by opacity, mask and clip)
/// over premultiplied `dst` using `mode`.
#[inline]
pub fn composite_pixel(mode: BlendMode, dst: &mut [f32; 4], src: [f32; 4]) {
    let sa = src[3];
    if sa <= 0.0 {
        return;
    }
    let da = dst[3];
    if mode.is_normal() || da <= 0.0 {
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * (1.0 - sa);
        }
        return;
    }
    let cs = [src[0] / sa, src[1] / sa, src[2] / sa].map(|c| c.min(1.0));
    let cb = [dst[0] / da, dst[1] / da, dst[2] / da].map(|c| c.min(1.0));
    let mixed = mode.apply(cb, cs);
    for i in 0..3 {
        dst[i] = sa * da * mixed[i] + sa * (1.0 - da) * cs[i] + (1.0 - sa) * dst[i];
    }
    dst[3] = sa + da - sa * da;
}

fn map(b: [f32; 3], s: [f32; 3], f: impl Fn(f32, f32) -> f32) -> [f32; 3] {
    [f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])]
}

fn screen(b: f32, s: f32) -> f32 {
    b + s - b * s
}

fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { b * 2.0 * s } else { screen(b, 2.0 * s - 1.0) }
}

fn linear_burn(b: f32, s: f32) -> f32 {
    (b + s - 1.0).max(0.0)
}

fn color_dodge(b: f32, s: f32) -> f32 {
    if b <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

fn color_burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

fn soft_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { 2.0 * b * s + b * b * (1.0 - 2.0 * s) } else { b.sqrt() * (2.0 * s - 1.0) + 2.0 * b * (1.0 - s) }
}

fn vivid_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { color_burn(b, 2.0 * s) } else { color_dodge(b, 2.0 * (s - 0.5)) }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut z = c;
    if n < 0.0 {
        z = z.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        z = z.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    z
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let min = c[0].min(c[1]).min(c[2]);
    let range = sat(c);
    if range > 0.0 { c.map(|v| (v - min) * s / range) } else { [0.0; 3] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for mode in BlendMode::ALL {
            assert_eq!(BlendMode::from_id(mode.id()), mode);
        }
        assert_eq!(BlendMode::from_id(18), BlendMode::Unknown(18));
    }

    #[test]
    fn separable_modes() {
        let b = [0.25, 0.5, 0.75];
        let s = [0.5, 0.5, 0.5];
        assert_eq!(BlendMode::Multiply.apply(b, s), [0.125, 0.25, 0.375]);
        assert_eq!(BlendMode::Screen.apply(b, s), [0.625, 0.75, 0.875]);
        assert_eq!(BlendMode::Add.apply(b, s), [0.75, 1.0, 1.0]);
        assert_eq!(BlendMode::Difference.apply(b, s), [0.25, 0.0, 0.25]);
        assert_eq!(BlendMode::Darken.apply(b, s), [0.25, 0.5, 0.5]);
        assert_eq!(BlendMode::Lighten.apply(b, s), [0.5, 0.5, 0.75]);
        assert_eq!(BlendMode::Overlay.apply([0.25; 3], [1.0; 3]), [0.5; 3]);
    }

    #[test]
    fn non_separable_modes_preserve_luminosity() {
        let b = [0.2, 0.4, 0.6];
        let s = [0.9, 0.1, 0.3];
        let out = BlendMode::Color.apply(b, s);
        assert!((lum(out) - lum(b)).abs() < 1e-4);
        let out = BlendMode::Luminosity.apply(b, s);
        assert!((lum(out) - lum(s)).abs() < 1e-4);
    }

    #[test]
    fn normal_over_opaque() {
        let mut dst = [1.0, 1.0, 1.0, 1.0];
        composite_pixel(BlendMode::Normal, &mut dst, [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(dst, [1.0, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn multiply_over_transparent_is_source() {
        let mut dst = [0.0; 4];
        composite_pixel(BlendMode::Multiply, &mut dst, [0.2, 0.4, 0.6, 1.0]);
        assert_eq!(dst, [0.2, 0.4, 0.6, 1.0]);
    }
}
