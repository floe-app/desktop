//! Colours and palettes.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

/// A straight (non-premultiplied) 8-bit sRGB colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const TRANSPARENT: Rgba8 = Rgba8 {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    /// Opaque colour from a `0xRRGGBB` literal.
    pub const fn rgb(hex: u32) -> Self {
        Rgba8 {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
            a: 0xff,
        }
    }

    /// Colour from a `0xRRGGBBAA` literal.
    pub const fn rgba(hex: u32) -> Self {
        Rgba8 {
            r: ((hex >> 24) & 0xff) as u8,
            g: ((hex >> 16) & 0xff) as u8,
            b: ((hex >> 8) & 0xff) as u8,
            a: (hex & 0xff) as u8,
        }
    }

    /// Same colour with a different alpha (`0.0..=1.0`).
    pub fn with_alpha(self, alpha: f32) -> Self {
        Rgba8 {
            a: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }

    /// Packs the colour as `0xRRGGBBAA`.
    pub const fn to_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | self.a as u32
    }

    /// Linear interpolation in sRGB space. Only used to *build* palettes;
    /// rendering never blends after quantisation.
    pub fn mix(self, other: Rgba8, t: f32) -> Rgba8 {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgba8 {
            r: lerp(self.r, other.r),
            g: lerp(self.g, other.g),
            b: lerp(self.b, other.b),
            a: lerp(self.a, other.a),
        }
    }

    /// Parses `#rgb`, `#rrggbb` or `#rrggbbaa` (the leading `#` is optional).
    pub fn parse_hex(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        let nibble = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        if !hex.is_ascii() {
            return None;
        }
        match hex.len() {
            3 => Some(Rgba8 {
                r: nibble(0)? * 17,
                g: nibble(1)? * 17,
                b: nibble(2)? * 17,
                a: 0xff,
            }),
            6 => Some(Rgba8 {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: 0xff,
            }),
            8 => Some(Rgba8 {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: byte(6)?,
            }),
            _ => None,
        }
    }

    /// Formats the colour as `#rrggbb`, or `#rrggbbaa` when it is translucent.
    pub fn to_hex(self) -> String {
        if self.a == 0xff {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

// Colours are stored as hex strings so project files stay readable and easy to
// hand-edit.
impl Serialize for Rgba8 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba8 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Rgba8::parse_hex(&text).ok_or_else(|| D::Error::custom(format!("invalid colour `{text}`")))
    }
}

/// An ordered list of inks, from *paper* (tone 0) to full *ink* (tone 1).
///
/// With two stops this is a classic 1-bit dither. More stops give a
/// posterised multi-tone look while still only ever showing palette colours.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Palette {
    stops: Vec<Rgba8>,
}

// Project JSON is an input boundary: do not construct a palette that pick() cannot index.
impl<'de> Deserialize<'de> for Palette {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stops = Vec::<Rgba8>::deserialize(deserializer)?;
        if stops.len() < 2 {
            return Err(D::Error::custom(
                "a palette must contain at least two colours",
            ));
        }
        Ok(Self { stops })
    }
}

impl Palette {
    /// Builds a palette. Fewer than two stops would make dithering
    /// meaningless, so the last stop is repeated when needed.
    pub fn new(stops: impl IntoIterator<Item = Rgba8>) -> Self {
        let mut stops: Vec<Rgba8> = stops.into_iter().collect();
        if stops.is_empty() {
            stops.push(Rgba8::rgb(0x000000));
        }
        if stops.len() == 1 {
            stops.push(stops[0]);
        }
        Palette { stops }
    }

    /// The classic two-colour palette.
    pub fn duotone(paper: Rgba8, ink: Rgba8) -> Self {
        Palette::new([paper, ink])
    }

    /// `steps` evenly spaced inks between `paper` and `ink` (inclusive).
    pub fn ramp(paper: Rgba8, ink: Rgba8, steps: usize) -> Self {
        let steps = steps.max(2);
        Palette::new((0..steps).map(|i| paper.mix(ink, i as f32 / (steps - 1) as f32)))
    }

    pub fn stops(&self) -> &[Rgba8] {
        &self.stops
    }

    pub fn paper(&self) -> Rgba8 {
        self.stops[0]
    }

    pub fn ink(&self) -> Rgba8 {
        self.stops[self.stops.len() - 1]
    }

    /// Picks the palette colour for `tone` given a cell `threshold`.
    ///
    /// The tone is mapped onto the stop ramp; the fractional part decides,
    /// against the threshold, whether the cell rounds up or down.
    #[inline]
    pub fn pick(&self, tone: f32, threshold: f32) -> Rgba8 {
        let last = self.stops.len() - 1;
        // Clamp first: a tone a hair above 1.0 must not index past the last stop.
        let position = tone.clamp(0.0, 1.0) * last as f32;
        let base = position.floor();
        // A cell rounds up to the next stop when the leftover tone beats its
        // threshold, so `leftover` of every tile ends up on the brighter stop.
        let leftover = position - base;
        let index = (base as usize + usize::from(leftover > threshold)).min(last);
        self.stops[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        for text in ["#0b0d10", "#ff5b3a", "#7fe3ff80"] {
            assert_eq!(Rgba8::parse_hex(text).unwrap().to_hex(), text);
        }
        assert_eq!(Rgba8::parse_hex("#fff"), Some(Rgba8::rgb(0xffffff)));
        assert_eq!(Rgba8::parse_hex("nope"), None);
        assert_eq!(Rgba8::parse_hex("#ггг"), None);
    }

    #[test]
    fn pick_only_returns_palette_stops_and_respects_extremes() {
        let palette = Palette::ramp(Rgba8::rgb(0x000000), Rgba8::rgb(0xffffff), 4);
        for threshold in [0.03, 0.5, 0.97] {
            assert_eq!(palette.pick(0.0, threshold), palette.paper());
            assert_eq!(palette.pick(1.0, threshold), palette.ink());
            assert_eq!(palette.pick(7.5, threshold), palette.ink());
            assert_eq!(palette.pick(-3.0, threshold), palette.paper());
            assert!(palette.stops().contains(&palette.pick(0.4, threshold)));
        }
    }

    #[test]
    fn invalid_project_palettes_are_rejected() {
        for value in ["[]", r##"["#101010"]"##] {
            assert!(serde_json::from_str::<Palette>(value).is_err());
        }
    }

    #[test]
    fn serde_uses_hex_strings() {
        let palette = Palette::duotone(Rgba8::rgb(0x0b0d10), Rgba8::rgb(0xe9f1f5));
        let json = serde_json::to_string(&palette).unwrap();
        assert_eq!(json, r##"["#0b0d10","#e9f1f5"]"##);
        assert_eq!(serde_json::from_str::<Palette>(&json).unwrap(), palette);
    }
}
