// GENERATED FILE — do not edit by hand. Regenerate with:
//   node tools/gen-icon-font.mjs --source <lucide-static package folder>
//
// source-package: lucide-static 1.82.0 (npm), font/lucide.ttf
// source-sha256: ea5e58bc0c46660e3cb17be23634aa1289d376196d1ee20d596e070d4a435a40
// output: assets/lucide-subset.ttf
// output-sha256: 41b3202499dfc3f39a4b4ac1b0cdf4a13fca36944ee5fecf42b1d41b2123a51b
// output-bytes: 3384
// licence: ISC, some icons MIT (Feather); assets/LICENSE-lucide.txt
// icons (8; variant = lucide name, codepoint):
//   Check = check U+E06C
//   CircleX = circle-x U+E084
//   Plus = plus U+E13D
//   RefreshCw = refresh-cw U+E145
//   Search = search U+E151
//   Shield = shield U+E158
//   Trash = trash U+E18D
//   Pencil = pencil U+E1F9

/// Lucide icons in the embedded subset font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Check,
    CircleX,
    Plus,
    RefreshCw,
    Search,
    Shield,
    Trash,
    Pencil,
}

impl Icon {
    pub const ALL: [Icon; 8] = [
        Icon::Check,
        Icon::CircleX,
        Icon::Plus,
        Icon::RefreshCw,
        Icon::Search,
        Icon::Shield,
        Icon::Trash,
        Icon::Pencil,
    ];

    /// Codepoint of the glyph in the subset font (lucide's own codepoint).
    pub const fn char(self) -> char {
        match self {
            Icon::Check => '\u{E06C}',
            Icon::CircleX => '\u{E084}',
            Icon::Plus => '\u{E13D}',
            Icon::RefreshCw => '\u{E145}',
            Icon::Search => '\u{E151}',
            Icon::Shield => '\u{E158}',
            Icon::Trash => '\u{E18D}',
            Icon::Pencil => '\u{E1F9}',
        }
    }

    /// lucide icon name (glyph name in the font).
    pub const fn lucide_name(self) -> &'static str {
        match self {
            Icon::Check => "check",
            Icon::CircleX => "circle-x",
            Icon::Plus => "plus",
            Icon::RefreshCw => "refresh-cw",
            Icon::Search => "search",
            Icon::Shield => "shield",
            Icon::Trash => "trash",
            Icon::Pencil => "pencil",
        }
    }
}
