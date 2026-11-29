// GENERATED FILE — do not edit by hand. Regenerate with:
//   node tools/gen-icon-font.mjs --source <lucide-static package folder>
//
// source-package: lucide-static 1.82.0 (npm), font/lucide.ttf
// source-sha256: ea5e58bc0c46660e3cb17be23634aa1289d376196d1ee20d596e070d4a435a40
// output: assets/lucide-subset.ttf
// output-sha256: 4851579c4e55ecba7199bae690164c3f9e1f425a9f30d2bb68bccdf6cff6a637
// output-bytes: 4784
// licence: ISC, some icons MIT (Feather); assets/LICENSE-lucide.txt
// icons (13; variant = lucide name, codepoint):
//   ArrowDown = arrow-down U+E042
//   ArrowUp = arrow-up U+E04A
//   Check = check U+E06C
//   CircleX = circle-x U+E084
//   Copy = copy U+E09E
//   Plus = plus U+E13D
//   RefreshCw = refresh-cw U+E145
//   Search = search U+E151
//   Shield = shield U+E158
//   Trash = trash U+E18D
//   TriangleAlert = triangle-alert U+E193
//   Pencil = pencil U+E1F9
//   CircleCheck = circle-check U+E226

/// Lucide icons in the embedded subset font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    ArrowDown,
    ArrowUp,
    Check,
    CircleX,
    Copy,
    Plus,
    RefreshCw,
    Search,
    Shield,
    Trash,
    TriangleAlert,
    Pencil,
    CircleCheck,
}

impl Icon {
    pub const ALL: [Icon; 13] = [
        Icon::ArrowDown,
        Icon::ArrowUp,
        Icon::Check,
        Icon::CircleX,
        Icon::Copy,
        Icon::Plus,
        Icon::RefreshCw,
        Icon::Search,
        Icon::Shield,
        Icon::Trash,
        Icon::TriangleAlert,
        Icon::Pencil,
        Icon::CircleCheck,
    ];

    /// Codepoint of the glyph in the subset font (lucide's own codepoint).
    pub const fn char(self) -> char {
        match self {
            Icon::ArrowDown => '\u{E042}',
            Icon::ArrowUp => '\u{E04A}',
            Icon::Check => '\u{E06C}',
            Icon::CircleX => '\u{E084}',
            Icon::Copy => '\u{E09E}',
            Icon::Plus => '\u{E13D}',
            Icon::RefreshCw => '\u{E145}',
            Icon::Search => '\u{E151}',
            Icon::Shield => '\u{E158}',
            Icon::Trash => '\u{E18D}',
            Icon::TriangleAlert => '\u{E193}',
            Icon::Pencil => '\u{E1F9}',
            Icon::CircleCheck => '\u{E226}',
        }
    }

    /// lucide icon name (glyph name in the font).
    pub const fn lucide_name(self) -> &'static str {
        match self {
            Icon::ArrowDown => "arrow-down",
            Icon::ArrowUp => "arrow-up",
            Icon::Check => "check",
            Icon::CircleX => "circle-x",
            Icon::Copy => "copy",
            Icon::Plus => "plus",
            Icon::RefreshCw => "refresh-cw",
            Icon::Search => "search",
            Icon::Shield => "shield",
            Icon::Trash => "trash",
            Icon::TriangleAlert => "triangle-alert",
            Icon::Pencil => "pencil",
            Icon::CircleCheck => "circle-check",
        }
    }
}
