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
