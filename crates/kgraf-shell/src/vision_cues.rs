//! Colors for the indicators that must follow the color vision mode (decision 0070):
//! the progress gradient, the count badge and the selection tint. Each is derived from
//! the mode's semantic palette, never a fixed color, and each keeps the contrast its
//! text or neighbor needs. `Vision::Standard` keeps the style guide's literal tokens.

use egui::Color32;
use kgraf_core::palette::{Semantic, Vision};

use crate::theme::{self, Gradient, blend_over, contrast_ratio, rgb};

/// WCAG AA for normal text.
const TEXT_CONTRAST: f32 = 4.5;

/// The progress gradient of a mode: its progress color up to the stop, then toward its
/// far end. Standard gives `theme::PROGRESS`.
pub fn progress_gradient(sem: &Semantic) -> Gradient {
    Gradient {
        from: rgb(sem.progress),
        to: rgb(sem.progress_end),
        stop: theme::PROGRESS.stop,
    }
}

/// The count badge's fill and the color of the number on it. Standard keeps `--indicator`
/// with white text. Another mode fills with its progress color; the number takes white or
/// the dark page color, whichever reads better, and the fill moves toward the opposite
/// end until the number holds 4.5:1.
pub fn badge_colors(vision: Vision, sem: &Semantic) -> (Color32, Color32) {
    if vision == Vision::Standard {
        return (theme::INDICATOR, Color32::WHITE);
    }
    let fill = rgb(sem.progress);
    let (light, dark) = (Color32::WHITE, Color32::from_rgb(0x0D, 0x0F, 0x17));
    let (text, toward) = if contrast_ratio(light, fill) >= contrast_ratio(dark, fill) {
        (light, Color32::BLACK)
    } else {
        (dark, Color32::WHITE)
    };
    for step in 0..=100u8 {
        let f = blend_over(toward, f32::from(step) / 100.0, fill);
        if contrast_ratio(text, f) >= TEXT_CONTRAST {
            return (f, text);
        }
    }
    (blend_over(toward, 1.0, fill), text)
}

/// The live dot of a card head: the mode's progress color while live, dim gray otherwise.
pub fn live_dot(p: &crate::theme::Palette, live: bool) -> Color32 {
    if live {
        p.indicator(theme::Indicator::Progress)
    } else {
        p.text_dis
    }
}

/// The tint behind a search match or a selected row: the mode's selection color over
/// `base`, at the largest weight up to 0.18 that keeps `text` at 4.5:1. Standard keeps the
/// style guide's literal tint (the caller passes it as `standard`).
pub fn selection_fill(
    vision: Vision,
    standard: Color32,
    selection: Color32,
    base: Color32,
    text: Color32,
) -> Color32 {
    if vision == Vision::Standard {
        return standard;
    }
    let mut lo = 0.0_f32;
    let mut hi = 0.18_f32;
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if contrast_ratio(text, blend_over(selection, mid, base)) >= TEXT_CONTRAST {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    blend_over(selection, lo, base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;
    use kgraf_core::palette::Surface;

    #[test]
    fn standard_keeps_the_guide_tokens() {
        let s = Semantic::for_surface(Surface::PageDark, Vision::Standard);
        assert_eq!(
            badge_colors(Vision::Standard, &s),
            (theme::INDICATOR, Color32::WHITE)
        );
        let stage = Semantic::for_surface(Surface::Stage, Vision::Standard);
        assert_eq!(progress_gradient(&stage), theme::PROGRESS);
    }

    #[test]
    fn every_mode_badge_text_reads() {
        for vision in Vision::ALL {
            for surface in [Surface::PageDark, Surface::PageLight] {
                let s = Semantic::for_surface(surface, vision);
                let (fill, text) = badge_colors(vision, &s);
                let r = contrast_ratio(text, fill);
                assert!(
                    r >= TEXT_CONTRAST,
                    "{vision:?} {surface:?}: badge text {r:.2}"
                );
            }
        }
    }

    #[test]
    fn badge_and_gradient_follow_the_mode() {
        let std = Semantic::for_surface(Surface::PageDark, Vision::Standard);
        for vision in Vision::ALL.into_iter().filter(|v| *v != Vision::Standard) {
            let s = Semantic::for_surface(Surface::PageDark, vision);
            assert_ne!(badge_colors(vision, &s).0, theme::INDICATOR, "{vision:?}");
            let g = progress_gradient(&s);
            assert_eq!((g.from, g.to), (rgb(s.progress), rgb(s.progress_end)));
            assert_ne!(g.from, progress_gradient(&std).from, "{vision:?}");
        }
    }

    #[test]
    fn the_live_dot_and_the_sandbox_dot_follow_the_mode() {
        use crate::settings_sandbox::{State, state_color};
        let std = Palette::dark_with_vision(Vision::Standard);
        let std_light = Palette::light_with_vision(Vision::Standard);
        for vision in Vision::ALL.into_iter().filter(|v| *v != Vision::Standard) {
            for p in [
                Palette::dark_with_vision(vision),
                Palette::light_with_vision(vision),
            ] {
                assert_eq!(live_dot(&p, true), rgb(p.semantic.progress));
                assert_eq!(live_dot(&p, false), p.text_dis);
                let std_same = if p.dark { &std } else { &std_light };
                assert_ne!(live_dot(&p, true), live_dot(std_same, true), "{vision:?}");
                assert_eq!(state_color(&p, State::Confined), rgb(p.semantic.neutral));
                assert_eq!(state_color(&p, State::Partial), rgb(p.semantic.danger));
                assert_eq!(state_color(&p, State::Unavailable), rgb(p.semantic.danger));
                assert_ne!(
                    state_color(&p, State::Confined),
                    state_color(&p, State::Partial)
                );
            }
        }
    }

    #[test]
    fn selection_fill_follows_the_mode_and_keeps_text_readable() {
        let dist = |a: Color32, b: Color32| {
            (i32::from(a.r()) - i32::from(b.r())).abs()
                + (i32::from(a.g()) - i32::from(b.g())).abs()
                + (i32::from(a.b()) - i32::from(b.b())).abs()
        };
        for vision in Vision::ALL.into_iter().filter(|v| *v != Vision::Standard) {
            for p in [
                Palette::dark_with_vision(vision),
                Palette::light_with_vision(vision),
            ] {
                let fill = p.suggested;
                assert_eq!(fill.a(), 255);
                assert!(
                    contrast_ratio(p.text, fill) >= TEXT_CONTRAST,
                    "{vision:?} dark={}",
                    p.dark
                );
                assert_ne!(fill, p.base, "{vision:?}: the tint must show");
                // Pulled toward the mode's selection color, not the standard cyan.
                let sel = rgb(p.semantic.selection);
                assert!(dist(fill, sel) < dist(p.base, sel), "{vision:?}");
            }
        }
    }
}
