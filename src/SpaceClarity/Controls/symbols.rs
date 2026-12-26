// SPDX-License-Identifier: GPL-3.0-only
//! The small drawings that the app chooses between while it runs. The renderer
//! draws them in the size in which they're shown. The build script reads this
//! file too, and checks each of them like the icons in this folder.

macro_rules! drawing {
    ($side:literal, $width:literal, $path:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width=""#,
            $side,
            r#"" height=""#,
            $side,
            r#"" viewBox="0 0 "#,
            $side,
            " ",
            $side,
            r#""><path fill="none" stroke="black" stroke-linecap="round" stroke-linejoin="round" stroke-width=""#,
            $width,
            r#"" d=""#,
            $path,
            r#""/></svg>"#
        )
    };
}

pub const DRAWINGS: [&str; 18] = [
    // A tick, up, down and another window.
    drawing!(24, 1.9, "M4 12l5 5L20 6"),
    drawing!(24, 1.9, "M5 15l7-7 7 7"),
    drawing!(24, 1.9, "M5 9l7 7 7-7"),
    drawing!(24, 1.9, "M14 4h6v6M20 4L10 14M10 5H4v15h15v-6"),
    // The categories of a cleanup.
    drawing!(
        24,
        1.9,
        "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7"
    ),
    drawing!(
        24,
        1.9,
        "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M3 12h18M12 3c-6 5-6 13 0 18M12 3c6 5 6 13 0 18"
    ),
    drawing!(
        24,
        1.9,
        "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z"
    ),
    drawing!(24, 1.9, "M12 2l9 5-9 5-9-5zM3 12l9 5 9-5M3 17l9 5 9-5"),
    drawing!(24, 1.9, "M12 3l10 17H2zM12 9v4M12 16v.4"),
    drawing!(24, 1.9, "M12 3v12M7 10l5 5 5-5M3 15v5h18v-5"),
    drawing!(24, 1.9, "M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11z"),
    drawing!(
        24,
        1.9,
        "M8 7h8q4 0 5 9t-6 0H9q-7 9-6 0t5-9M6 12h4M8 10v4M15 13v.2M18 11v.2"
    ),
    drawing!(24, 1.9, "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M12 6v6l4 2"),
    drawing!(24, 1.9, "M3 5h7l2 3h9v12H3zM3 10h18"),
    // What the progress page is doing, inside its ring, and what is done.
    drawing!(
        108,
        3.3,
        "M63 50A13 13 0 1 1 37 50A13 13 0 1 1 63 50M59 59L70 70"
    ),
    drawing!(
        108,
        3.3,
        "M37 43H71M47 43L49 37H59L61 43M41 43L43 69Q43 71 45 71H63Q65 71 65 69L67 43M50 50V64M58 50V64"
    ),
    drawing!(
        108,
        3.3,
        "M39 54H69M54 33V47M48 41L54 47L60 41M54 75V61M48 67L54 61L60 67"
    ),
    drawing!(16, 2, "M2 8L6 12L14 4"),
];
