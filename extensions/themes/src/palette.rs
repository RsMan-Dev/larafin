//! The palettes: the core's colour variables a theme sets on the page's root, as `r, g, b` triplets.
//! `original` sets none: the core's own palette shows.

use serde::Serialize;

#[derive(Serialize)]
pub struct Palette {
    pub id: &'static str,
    pub vars: &'static [(&'static str, &'static str)],
}

pub const PALETTES: &[Palette] = &[
    Palette { id: "original", vars: &[] },
    Palette {
        id: "midnight",
        vars: &[
            ("--c-ink", "10, 18, 38"),
            ("--c-panel", "18, 30, 58"),
            ("--c-raised", "30, 46, 84"),
            ("--c-soft", "214, 222, 240"),
            ("--c-fg", "255, 255, 255"),
            ("--c-muted", "165, 178, 206"),
            ("--c-line", "52, 70, 110"),
            ("--c-edge", "30, 44, 76"),
            ("--c-veil", "255, 255, 255"),
        ],
    },
    Palette {
        id: "oled",
        vars: &[
            ("--c-ink", "0, 0, 0"),
            ("--c-panel", "12, 12, 12"),
            ("--c-raised", "26, 26, 26"),
            ("--c-soft", "222, 222, 222"),
            ("--c-fg", "255, 255, 255"),
            ("--c-muted", "160, 160, 160"),
            ("--c-line", "48, 48, 48"),
            ("--c-edge", "24, 24, 24"),
            ("--c-veil", "255, 255, 255"),
        ],
    },
    Palette {
        id: "light",
        vars: &[
            ("--c-ink", "248, 248, 248"),
            ("--c-panel", "236, 236, 236"),
            ("--c-raised", "222, 222, 222"),
            ("--c-soft", "34, 34, 34"),
            ("--c-fg", "17, 17, 17"),
            ("--c-muted", "84, 84, 84"),
            ("--c-line", "186, 186, 186"),
            ("--c-edge", "208, 208, 208"),
            ("--c-veil", "0, 0, 0"),
            ("color-scheme", "light"),
        ],
    },
    Palette {
        id: "sepia",
        vars: &[
            ("--c-ink", "244, 234, 212"),
            ("--c-panel", "234, 220, 190"),
            ("--c-raised", "222, 206, 170"),
            ("--c-soft", "62, 46, 30"),
            ("--c-fg", "36, 24, 12"),
            ("--c-muted", "98, 78, 58"),
            ("--c-line", "190, 170, 136"),
            ("--c-edge", "214, 198, 164"),
            ("--c-veil", "0, 0, 0"),
            ("color-scheme", "light"),
        ],
    },
    Palette {
        id: "high-contrast",
        vars: &[
            ("--c-ink", "0, 0, 0"),
            ("--c-panel", "10, 10, 10"),
            ("--c-raised", "30, 30, 30"),
            ("--c-soft", "255, 255, 255"),
            ("--c-fg", "255, 255, 255"),
            ("--c-muted", "235, 235, 235"),
            ("--c-line", "255, 255, 255"),
            ("--c-edge", "255, 255, 255"),
            ("--c-veil", "255, 255, 255"),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::{PALETTES, Palette};

    /// The core's `:root` values of the texts and backgrounds (resources/css/tokens/palette.css).
    const BASE: &[(&str, &str)] = &[
        ("--c-ink", "16, 16, 16"),
        ("--c-panel", "32, 32, 32"),
        ("--c-raised", "48, 48, 48"),
        ("--c-soft", "221, 221, 221"),
        ("--c-fg", "255, 255, 255"),
        ("--c-muted", "153, 153, 153"),
    ];

    fn value(palette: &Palette, name: &str) -> &'static str {
        palette.vars.iter().chain(BASE).find(|(k, _)| *k == name).expect(name).1
    }

    /// WCAG relative luminance of an `r, g, b` triplet.
    fn luminance(rgb: &str) -> f64 {
        let c: Vec<f64> = rgb
            .split(',')
            .map(|v| v.trim().parse::<f64>().unwrap() / 255.0)
            .map(|v| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
            .collect();
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    fn ratio(a: &str, b: &str) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_contrast() {
        for palette in PALETTES {
            let min = if palette.id == "high-contrast" { 7.0 } else { 4.5 };
            for bg in ["--c-ink", "--c-panel", "--c-raised"] {
                for text in ["--c-soft", "--c-fg", "--c-muted"] {
                    let r = ratio(value(palette, text), value(palette, bg));
                    assert!(r >= min, "{} {text} on {bg}: {r:.2}", palette.id);
                }
            }
        }
    }
}
