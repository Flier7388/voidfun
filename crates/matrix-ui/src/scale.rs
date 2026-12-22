//! Interface scale.
//!
//! Makepad has one knob that scales everything -- the window's DPI factor
//! -- but its `dpi_override` only takes effect on the next resize and the
//! X11 and Windows backends do not remap the pointer for it. So the scale
//! is applied here: the window geometry is rewritten to `dpi * scale` and
//! `size / scale`, and pointer events are divided by the same scale before
//! any widget sees them.

use makepad_widgets::makepad_draw::cx_draw::CxDraw;
use makepad_widgets::*;

use crate::settings;

/// Geometry is `(logical size, dpi factor)`.
type Geom = (DVec2, f64);

/// Tracks what the OS reported apart from what the app draws with.
#[derive(Default)]
pub struct UiScale {
    os: Option<Geom>,
    applied: Option<Geom>,
    scale: Option<f64>,
}

fn scaled((size, dpi): Geom, scale: f64) -> Geom {
    (size / scale, dpi * scale)
}

impl UiScale {
    /// Brings the window's geometry in line with the chosen scale.
    ///
    /// Geometry that is not what was last written here came from the OS
    /// (creation, resize, move to another monitor) and becomes the new
    /// basis.
    fn sync(&mut self, cx: &mut Cx, window_id: WindowId) {
        if !cx.windows.is_valid(window_id) || !cx.windows[window_id].is_created {
            return;
        }
        let geom = &cx.windows[window_id].window_geom;
        let current = (geom.inner_size, geom.dpi_factor);
        if Some(current) != self.applied {
            self.os = Some(current);
        }
        let Some(os) = self.os else {
            return;
        };
        let scale = settings::scale();
        let target = scaled(os, scale);
        if current != target {
            let geom = &mut cx.windows[window_id].window_geom;
            geom.inner_size = target.0;
            geom.dpi_factor = target.1;
            cx.redraw_all();
        }
        self.applied = Some(target);
        if self.scale.replace(scale).is_some_and(|old| old != scale) {
            // Icons are rasterised per device size; without this the atlas
            // fills up with every scale ever tried.
            CxDraw::reset_icon_atlas(cx);
            cx.redraw_all();
        }
    }

    /// Call with every event before the widget tree sees it. Returns the
    /// event to deliver instead, or `None` to deliver the original.
    pub fn translate(&mut self, cx: &mut Cx, event: &Event) -> Option<Event> {
        match event {
            Event::Draw(_) => {
                self.sync(cx, CxWindowPool::id_zero());
                None
            }
            Event::WindowGeomChange(change) => {
                // The platform has just stored the OS values.
                self.applied = None;
                self.sync(cx, change.window_id);
                let scale = settings::scale();
                let mut change = change.clone();
                for geom in [&mut change.old_geom, &mut change.new_geom] {
                    geom.inner_size /= scale;
                    geom.dpi_factor *= scale;
                }
                Some(Event::WindowGeomChange(change))
            }
            _ => remap_pointer(event, settings::scale()),
        }
    }
}

/// Divides an event's coordinates by the scale.
fn remap_pointer(event: &Event, scale: f64) -> Option<Event> {
    if scale == 1.0 {
        return None;
    }
    macro_rules! remap {
        ($variant:ident, $event:expr) => {{
            let mut event = $event.clone();
            event.abs /= scale;
            Some(Event::$variant(event))
        }};
    }
    match event {
        Event::MouseDown(e) => remap!(MouseDown, e),
        Event::MouseMove(e) => remap!(MouseMove, e),
        Event::MouseUp(e) => remap!(MouseUp, e),
        Event::MouseLeave(e) => remap!(MouseLeave, e),
        Event::LongPress(e) => remap!(LongPress, e),
        Event::WindowDragQuery(e) => remap!(WindowDragQuery, e),
        Event::Scroll(e) => {
            let mut e = e.clone();
            e.abs /= scale;
            e.scroll /= scale;
            Some(Event::Scroll(e))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_keeps_the_pixel_size() {
        let os = (dvec2(1024.0, 768.0), 1.25);
        let (size, dpi) = scaled(os, 2.0);
        assert_eq!(size, dvec2(512.0, 384.0));
        assert_eq!(size.x * dpi, os.0.x * os.1);
    }
}
