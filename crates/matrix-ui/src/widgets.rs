//! App-styled base widgets.
//!
//! `makepad-widgets`' stock `Button` and `TextInput` are drawn by
//! shaders carrying their own light-theme colours as `uniform`s
//! (`THEME_COLOR_OUTSET`, `THEME_COLOR_INSET`, the bevel palettes).
//! Those are per-widget defaults, not something a global theme switch
//! overrides — so every button and input placed in this app would keep
//! makepad's own look no matter how the surrounding panes are coloured.
//! 0.1.0's layout criterion ("no default Makepad theme visible
//! anywhere") rules that out.
//!
//! This module therefore defines the handful of base widgets the app
//! actually uses, each a stock widget with its colour uniforms pointed
//! at [`crate::theme`]'s tokens. Screens use `MxButton`/`MxTextInput`
//! instead of `Button`/`TextInput`.
//!
//! Kept separate from `theme.rs` on purpose: that file is design
//! *tokens* (values from `design/style.css`), this one is widget
//! *styling* built out of them. Mixing the two would make it unclear
//! which values are the mockup's and which are this port's decisions.
//!
//! Only the `uniform`s the stock widgets already expose are overridden
//! — no shader is reimplemented here. The bevel borders are flattened
//! to a single flat colour per state, which is what the mockup's
//! controls look like.
//!
//! NOTE: comments inside a `live_design!` block must be `//`, never
//! `///`. A doc comment reaches the macro as a `#[doc = ".."]`
//! attribute, and the live parser rejects it with
//! `Unexpected token # in class body` — pointing at the comment, with
//! every widget defined after it then reported as missing. Cost one
//! run to learn; `cargo check` is happy either way.

use makepad_widgets::*;

live_design! {
    use link::widgets::*;
    use link::theme::*;
    use crate::theme::*;

    // An icon whose quad lands on whole device pixels. `DrawIcon` snaps
    // before the layout applies `align`, so a centred icon could end up
    // half a pixel off and be resampled into a blur; snapping again in
    // the vertex shader, after every shift, keeps the raster 1:1.
    pub MxIcon = <Icon> {
        draw_icon: {
            fn vertex(self) -> vec4 {
                let origin = self.rect_pos + self.view_shift
                let snapped = floor(origin * self.dpi_factor + vec2(0.5, 0.5)) / self.dpi_factor
                return self.clip_and_transform_vertex(snapped - self.view_shift, self.rect_size)
            }
        }
    }

    pub MxEllipsisLabelBase = {{MxEllipsisLabel}} {}
    // One line of text, cut with an ellipsis where it would not fit.
    pub MxEllipsisLabel = <MxEllipsisLabelBase> {
        width: Fill, height: Fit,
        padding: <THEME_MSPACE_1> {}
        draw_text: {
            color: (THEME_COLOR_LABEL_OUTER),
            text_style: <THEME_FONT_REGULAR> {
                line_spacing: (THEME_FONT_WDGT_LINE_SPACING),
            },
        }
    }

    // The app's standard button: flat, rounded, surface-coloured.
    pub MxButton = <Button> {
        padding: {left: 14.0, right: 14.0, top: 7.0, bottom: 7.0}
        draw_bg: {
            border_radius: 4.0
            // The stock shader dithers its fill to fake a gradient;
            // the mockup's controls are flat, so it's turned off.
            color_dither: 0.0
            border_size: 0.0

            color: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_hover: (COLOR_SURFACE_CONTAINER_HOVER)
            color_down: (COLOR_SURFACE_CONTAINER_ACTIVE)
            color_focus: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_disabled: (COLOR_SURFACE_CONTAINER)

            border_color_1: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_hover: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_down: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_focus: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_disabled: (COLOR_SURFACE_VARIANT_LINE)

            border_color_2: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_hover: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_down: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_focus: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_disabled: (COLOR_SURFACE_VARIANT_LINE)
        }
        draw_text: {
            text_style: { font_size: 10.0 }
            color: (COLOR_ON_CONTAINER)
            color_hover: (COLOR_ON_CONTAINER)
            color_down: (COLOR_ON_CONTAINER)
            color_focus: (COLOR_ON_CONTAINER)
            color_disabled: (COLOR_ON_CONTAINER_FAINT)
        }
    }

    // The primary-action variant — the login button, and anything else
    // that is the one obvious thing to press on a screen.
    pub MxButtonPrimary = <MxButton> {
        draw_bg: {
            color: (COLOR_PRIMARY_CONTAINER)
            color_hover: (COLOR_PRIMARY_MAIN)
            color_down: (COLOR_PRIMARY_MAIN)
            color_focus: (COLOR_PRIMARY_CONTAINER)
            color_disabled: (COLOR_SURFACE_CONTAINER)
        }
        draw_text: {
            color: (COLOR_PRIMARY_ON_CONTAINER)
            color_hover: (COLOR_BG_CONTAINER)
            color_down: (COLOR_BG_CONTAINER)
            color_focus: (COLOR_PRIMARY_ON_CONTAINER)
            color_disabled: (COLOR_ON_CONTAINER_FAINT)
        }
    }

    // The app's standard text field.
    pub MxTextInput = <TextInput> {
        padding: {left: 10.0, right: 10.0, top: 7.0, bottom: 7.0}
        draw_bg: {
            border_radius: 4.0
            color_dither: 0.0
            border_size: 0.0

            color: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_hover: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_focus: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_down: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_empty: (COLOR_SURFACE_VARIANT_CONTAINER)
            color_disabled: (COLOR_SURFACE_CONTAINER)

            border_color_1: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_hover: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_focus: (COLOR_PRIMARY_MAIN)
            border_color_1_down: (COLOR_PRIMARY_MAIN)
            border_color_1_empty: (COLOR_SURFACE_VARIANT_LINE)
            border_color_1_disabled: (COLOR_SURFACE_CONTAINER_LINE)

            border_color_2: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_hover: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_focus: (COLOR_PRIMARY_MAIN)
            border_color_2_down: (COLOR_PRIMARY_MAIN)
            border_color_2_empty: (COLOR_SURFACE_VARIANT_LINE)
            border_color_2_disabled: (COLOR_SURFACE_CONTAINER_LINE)
        }
        draw_text: {
            text_style: { font_size: 10.0 }
            color: (COLOR_ON_CONTAINER)
            color_hover: (COLOR_ON_CONTAINER)
            color_focus: (COLOR_ON_CONTAINER)
            color_down: (COLOR_ON_CONTAINER)
            color_disabled: (COLOR_ON_CONTAINER_FAINT)
            color_empty: (COLOR_ON_CONTAINER_FAINT)
            color_empty_hover: (COLOR_ON_CONTAINER_DIM)
        }
    }
}

/// A one-line label that ends in an ellipsis when its text does not fit.
/// makepad's `Label` can only wrap or clip through the middle of a glyph.
#[derive(Live, LiveHook, Widget)]
pub struct MxEllipsisLabel {
    #[redraw]
    #[live]
    draw_text: DrawText,
    #[walk]
    walk: Walk,
    #[live]
    padding: Padding,
    #[live]
    text: ArcStringMut,
    #[rust]
    area: Area,
}

impl Widget for MxEllipsisLabel {
    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        let walk = walk.with_add_padding(self.padding);
        cx.begin_turtle(walk, Layout::default());
        let width = cx.turtle().padded_rect().size.x;
        let line = self.text.as_ref().replace('\n', " ");
        let draw_text = &self.draw_text;
        let shown = elide(&line, width, |text| {
            let laidout = draw_text.layout(cx, 0.0, 0.0, None, false, Align::default(), text);
            f64::from(laidout.size_in_lpxs.width * draw_text.font_scale)
        });
        // An empty string draws nothing, not even its line box.
        let shown = if shown.is_empty() { " " } else { &shown };
        self.draw_text.draw_walk(cx, walk, Align::default(), shown);
        cx.end_turtle_with_area(&mut self.area);
        DrawStep::done()
    }

    fn text(&self) -> String {
        self.text.as_ref().to_string()
    }

    fn set_text(&mut self, cx: &mut Cx, v: &str) {
        self.text.as_mut_empty().push_str(v);
        self.redraw(cx);
    }
}

/// `text` if it is no wider than `width`, else its longest beginning that
/// fits with an ellipsis after it; nothing if not even that does.
fn elide(text: &str, width: f64, mut measure: impl FnMut(&str) -> f64) -> String {
    if measure(text) <= width {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let cut = |end: usize| format!("{}\u{2026}", text[..end].trim_end());
    // Longer beginnings are wider, so the ones that fit come first.
    let fitting = ends.partition_point(|&end| measure(&cut(end)) <= width);
    match fitting.checked_sub(1) {
        Some(last) => cut(ends[last]),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::elide;

    fn ten_per_char(text: &str) -> f64 {
        text.chars().count() as f64 * 10.0
    }

    #[test]
    fn text_is_cut_with_an_ellipsis_only_when_too_wide() {
        assert_eq!(elide("Комната", 70.0, ten_per_char), "Комната");
        assert_eq!(elide("Комната", 69.0, ten_per_char), "Комна\u{2026}");
        assert_eq!(elide("ab cd", 40.0, ten_per_char), "ab\u{2026}");
        assert_eq!(elide("abc", 10.0, ten_per_char), "\u{2026}");
        assert_eq!(elide("abc", 9.0, ten_per_char), "");
    }
}
