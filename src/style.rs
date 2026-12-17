//! AppKit rendering: turns `format::Span`s into coloured `NSAttributedString`s
//! and applies the Light / Dark / Automatic appearance setting.
//!
//! Must be called on the main thread (the tao event loop callback).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSAttributedStringNSStringDrawing, NSColor, NSFont, NSFontAttributeName,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSMenu,
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment, NSTextTab,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString,
    NSString,
};
use tray_icon::TrayIcon;
use tray_icon::menu::{ContextMenu, Menu};

use crate::config::Appearance;
use crate::format::{Level, Role, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

/// Where the text is drawn: decides font size and whether tab stops apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    MenuBar,
    Menu,
}

/// Widest dropdown label and value; the column tab stops are measured from them
/// so the layout holds at any menu font size.
const WIDEST_LABEL: &str = "Weekly (all models)";
const WIDEST_PCT: &str = "100%";
/// Gaps between columns, in points.
const GAP_LABEL: f64 = 18.0;
const GAP_PCT: f64 = 10.0;
const GAP_RESET: f64 = 14.0;

/// Claude's brand orange, for the ✳ mark.
const CLAUDE_ORANGE: u32 = 0xD97757;

fn srgb(hex: u32, alpha: f64) -> Retained<NSColor> {
    let c = |shift: u32| f64::from((hex >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c(16), c(8), c(0), alpha)
}

/// macOS system colours, except yellow on light: system yellow is unreadable
/// on a light menu bar, so a darker amber is used there.
fn level_color(level: Level, theme: Theme) -> Retained<NSColor> {
    let hex = match (theme, level) {
        (Theme::Dark, Level::Ok) => 0x30D158,
        (Theme::Dark, Level::Warn) => 0xFFD60A,
        (Theme::Dark, Level::High) => 0xFF9F0A,
        (Theme::Dark, Level::Critical) => 0xFF453A,
        (Theme::Light, Level::Ok) => 0x34C759,
        (Theme::Light, Level::Warn) => 0xB58900,
        (Theme::Light, Level::High) => 0xFF9500,
        (Theme::Light, Level::Critical) => 0xFF3B30,
    };
    srgb(hex, 1.0)
}

fn dim_color(theme: Theme) -> Retained<NSColor> {
    match theme {
        Theme::Dark => srgb(0xEBEBF5, 0.55),
        Theme::Light => srgb(0x3C3C43, 0.6),
    }
}

fn normal_color(theme: Theme) -> Retained<NSColor> {
    match theme {
        Theme::Dark => srgb(0xFFFFFF, 0.92),
        Theme::Light => srgb(0x000000, 0.85),
    }
}

fn piece(
    text: &str,
    font: &NSFont,
    color: &NSColor,
    paragraph: &NSMutableParagraphStyle,
) -> Retained<NSAttributedString> {
    // SAFETY: the attribute-name statics are exported by AppKit and live forever.
    let keys: [&NSAttributedStringKey; 3] = unsafe {
        [
            NSForegroundColorAttributeName,
            NSFontAttributeName,
            NSParagraphStyleAttributeName,
        ]
    };
    let values: [&AnyObject; 3] = [color.as_ref(), font.as_ref(), paragraph.as_ref()];
    let attrs = NSDictionary::from_slices(&keys, &values);
    // SAFETY: every value has the type AppKit expects for its key.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attrs),
        )
    }
}

fn width(text: &str, font: &NSFont) -> f64 {
    let plain = NSMutableParagraphStyle::new();
    piece(text, font, &NSColor::blackColor(), &plain)
        .size()
        .width
}

/// Tab stops for label | bar | percentage (right-aligned) | reset text.
fn tab_stops(regular: &NSFont, bold: &NSFont) -> Retained<NSArray<NSTextTab>> {
    let bar_x = width(WIDEST_LABEL, regular) + GAP_LABEL;
    let pct_right = bar_x + width(&"▓".repeat(10), bold) + GAP_PCT + width(WIDEST_PCT, bold);
    let reset_x = pct_right + GAP_RESET;
    let tab = |alignment, location| {
        // SAFETY: an empty options dictionary is valid for NSTextTab.
        unsafe {
            NSTextTab::initWithTextAlignment_location_options(
                NSTextTab::alloc(),
                alignment,
                location,
                &NSDictionary::new(),
            )
        }
    };
    NSArray::from_retained_slice(&[
        tab(NSTextAlignment::Left, bar_x),
        tab(NSTextAlignment::Right, pct_right),
        tab(NSTextAlignment::Left, reset_x),
    ])
}

pub fn attributed(spans: &[Span], theme: Theme, surface: Surface) -> Retained<NSAttributedString> {
    let size = match surface {
        Surface::MenuBar => NSFont::menuBarFontOfSize(0.0).pointSize(),
        Surface::Menu => NSFont::menuFontOfSize(0.0).pointSize(),
    };
    // SAFETY: the weight constants are plain CGFloat statics exported by AppKit.
    let (regular, bold) = unsafe {
        (
            NSFont::monospacedDigitSystemFontOfSize_weight(size, NSFontWeightRegular),
            NSFont::monospacedDigitSystemFontOfSize_weight(size, NSFontWeightSemibold),
        )
    };
    let paragraph = NSMutableParagraphStyle::new();
    if surface == Surface::Menu {
        paragraph.setTabStops(Some(&tab_stops(&regular, &bold)));
    }

    let out = NSMutableAttributedString::new();
    for s in spans {
        // In the dropdown, plain and dim text use the dynamic system colours: the
        // menu's vibrant material turns a fixed near-white into grey. They still
        // follow a forced appearance, since apply_appearance sets it app-wide.
        let (font, color) = match (s.role, surface) {
            (Role::Normal, Surface::Menu) => (&regular, NSColor::labelColor()),
            (Role::Dim, Surface::Menu) => (&regular, NSColor::secondaryLabelColor()),
            (Role::Normal, Surface::MenuBar) => (&regular, normal_color(theme)),
            (Role::Dim, Surface::MenuBar) => (&regular, dim_color(theme)),
            (Role::Value(level), _) => (&bold, level_color(level, theme)),
            (Role::Brand, _) => (&regular, srgb(CLAUDE_ORANGE, 1.0)),
        };
        out.appendAttributedString(&piece(&s.text, font, &color, &paragraph));
    }
    Retained::into_super(out)
}

fn is_dark(appearance: &NSAppearance) -> bool {
    // SAFETY: appearance-name statics are exported by AppKit and live forever.
    let (aqua, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[aqua, dark]);
    appearance
        .bestMatchFromAppearancesWithNames(&names)
        .is_some_and(|name| name.isEqualToString(dark))
}

/// Theme of the menu bar itself (it can differ from the app, e.g. with a light wallpaper).
fn menu_bar_theme(tray: &TrayIcon, mtm: MainThreadMarker) -> Theme {
    let dark = tray
        .ns_status_item()
        .and_then(|item| item.button(mtm))
        .is_some_and(|button| is_dark(&button.effectiveAppearance()));
    if dark { Theme::Dark } else { Theme::Light }
}

/// Palette for the menu bar text and dropdown under the chosen setting. In
/// Automatic mode both follow the menu bar: a status item's menu takes the
/// menu bar's appearance, not the app's.
pub fn theme(tray: &TrayIcon, appearance: Appearance) -> Theme {
    match appearance {
        Appearance::Light => Theme::Light,
        Appearance::Dark => Theme::Dark,
        Appearance::Auto => match MainThreadMarker::new() {
            Some(mtm) => menu_bar_theme(tray, mtm),
            None => Theme::Dark,
        },
    }
}

/// Forces the dropdown (and its submenus) Light / Dark, or hands it back to macOS.
/// The status item's NSMenu ignores the app-wide appearance, so it is set directly.
pub fn apply_appearance(appearance: Appearance, menu: &Menu) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: appearance-name statics are exported by AppKit and live forever.
    let forced = unsafe {
        match appearance {
            Appearance::Auto => None,
            Appearance::Light => NSAppearance::appearanceNamed(NSAppearanceNameAqua),
            Appearance::Dark => NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua),
        }
    };
    NSApplication::sharedApplication(mtm).setAppearance(forced.as_deref());
    // SAFETY: muda returns the live NSMenu it owns (the one tray-icon pops up);
    // `menu` keeps it alive for the duration of this call.
    if let Some(ns_menu) = unsafe { menu.ns_menu().cast::<NSMenu>().as_ref() } {
        ns_menu.setAppearance(forced.as_deref());
    }
}
