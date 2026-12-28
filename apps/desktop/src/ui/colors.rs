//! The colors of the web app (apps/web/src/styles.css), as the theme of the components and as single colors.
use gpui_kit::{component::{Theme, ThemeMode}, font, px, rgb, rgba, App, Font, FontFallbacks, Hsla};

macro_rules! colors {
    ($($name:ident = $hex:expr;)*) => { $(pub fn $name() -> Hsla { rgb($hex).into() })* };
}
colors! {
    bg = 0x0b0807;
    panel = 0x14100d;
    panel2 = 0x1b1511;
    line = 0x2c231c;
    line2 = 0x3a2e24;
    fg = 0xe8e0d4;
    muted = 0x9a8e80;
    dim = 0x6b6156;
    accent = 0xd9a640;
    accent2 = 0xf2c96b;
    bad = 0xe5484d;
    warn = 0xf0883e;
    ok = 0x5fbf77;
    info = 0x7aa7d9;
    officer = 0xb48ee0;
}
pub fn selected() -> Hsla {
    rgba(0xd9a64024).into()
}
pub fn hover() -> Hsla {
    rgba(0xd9a64012).into()
}

/// EM, thermal, kinetic, explosive.
pub fn damage() -> [Hsla; 4] {
    [info(), bad(), muted(), warn()]
}

/// Lines of a chart and columns of a comparison, in this order.
pub fn series(index: usize) -> Hsla {
    [accent(), info(), ok(), officer(), warn(), bad(), fg()][index % 7]
}

/// The system's own font for Latin text and an explicit one for Chinese. Left alone, Windows chooses by the user's region: with an
/// English one Chinese text comes out in a mix of Japanese and Traditional Chinese fonts.
pub fn text_font() -> Font {
    Font { fallbacks: Some(FontFallbacks::from_fonts(["Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans SC", "PingFang SC"].map(str::to_owned).to_vec())), ..font(".SystemUIFont") }
}

pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.radius = px(3.);
        theme.radius_lg = px(4.);
        theme.shadow = false;
        let colors = &mut theme.colors;
        colors.background = bg();
        colors.foreground = fg();
        colors.border = line2();
        colors.input = line2();
        colors.muted = panel2();
        colors.muted_foreground = muted();
        colors.accent = selected();
        colors.accent_foreground = accent2();
        colors.primary = accent();
        colors.primary_hover = accent2();
        colors.primary_active = accent2();
        colors.primary_foreground = bg();
        colors.button_primary = accent();
        colors.button_primary_hover = accent2();
        colors.button_primary_active = accent2();
        colors.button_primary_foreground = bg();
        colors.secondary = panel2();
        colors.secondary_hover = line();
        colors.secondary_active = line2();
        colors.secondary_foreground = fg();
        colors.button = panel2();
        colors.button_hover = line();
        colors.button_active = line2();
        colors.button_foreground = fg();
        colors.popover = panel();
        colors.popover_foreground = fg();
        colors.ring = accent();
        colors.caret = accent2();
        colors.selection = rgba(0xd9a64050).into();
        colors.list = panel();
        colors.list_hover = hover();
        colors.list_active = selected();
        colors.list_active_border = accent();
        colors.danger = bad();
        colors.warning = warn();
        colors.success = ok();
        colors.info = info();
        colors.blue = info();
        colors.progress_bar = accent();
        colors.scrollbar = rgba(0x00000000).into();
        colors.scrollbar_thumb = line2();
        colors.scrollbar_thumb_hover = dim();
        colors.drag_border = accent();
        colors.title_bar = panel();
        colors.status_bar = panel();
        colors.status_bar_border = line();
        colors.window_border = line2();
    });
}
