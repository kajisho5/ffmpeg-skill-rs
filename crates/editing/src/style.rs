//! How letters look. Whoever draws them, the program or a browser, draws them from this.

/// The family of the face the program carries.
pub const OWN: &str = "Inter";

/// A colour and how solid it is, 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ink(pub u8, pub u8, pub u8, pub f32);

impl Ink {
    pub const WHITE: Ink = Ink(255, 255, 255, 1.0);
    pub const BLACK: Ink = Ink(0, 0, 0, 1.0);
    pub const NONE: Ink = Ink(0, 0, 0, 0.0);

    /// `#rrggbb` or `rrggbb`.
    pub fn hex(text: &str) -> Option<Ink> {
        let t = text.trim().trim_start_matches('#');
        if t.len() != 6 || !t.is_ascii() {
            return None;
        }
        let part = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
        Some(Ink(part(0)?, part(2)?, part(4)?, 1.0))
    }

    pub fn at(self, solid: f32) -> Ink {
        Ink(self.0, self.1, self.2, self.3 * solid)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// A family by name; [`OWN`] is always there.
    pub family: String,
    pub weight: u16,
    /// The height of the letters' box in pixels.
    pub size: f32,
    /// Between letters, in parts of the size.
    pub spacing: f32,
    pub ink: Ink,
    /// The outline: how far it reaches outside the letter, in pixels.
    pub edge: f32,
    pub edge_ink: Ink,
    /// The shadow: how far down, how soft.
    pub drop: f32,
    pub soft: f32,
    pub drop_ink: Ink,
}

impl Style {
    /// White with a dark edge and a soft shadow: readable over anything.
    pub fn caption(size: f32) -> Style {
        Style {
            family: OWN.into(),
            weight: 800,
            size,
            spacing: -0.01,
            ink: Ink::WHITE,
            edge: size * 0.07,
            edge_ink: Ink(12, 12, 14, 1.0),
            drop: size * 0.05,
            soft: size * 0.14,
            drop_ink: Ink(0, 0, 0, 0.55),
        }
    }
}

/// Whoever knows how wide a text is when it is drawn.
pub trait Measure {
    fn width(&mut self, text: &str, style: &Style) -> f32;
}
