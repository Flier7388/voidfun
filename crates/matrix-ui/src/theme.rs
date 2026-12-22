//! Design tokens, ported from `design/style.css`'s `html[data-theme="mint"]`
//! block (the owner's own Cinny-based mockup — real values, not approximations)
//! and from the retired `flutter/lib/theme.dart` that previously held them.
//!
//! Two faces, because Makepad needs both:
//!
//! - the [`live_design!`] block below, whose constants other modules
//!   pull in with `use crate::theme::*` *inside* their own
//!   `live_design!` blocks, for styling declared in the DSL;
//! - the Rust [`Vec4`] constants, for colours chosen at runtime rather
//!   than declared — the per-user avatar colour being the only such
//!   case so far.
//!
//! Keep the two in step by hand: Makepad offers no way to read a DSL
//! constant from Rust, so a token used in both places is written twice.
//! Only [`MX_USER_COLORS`] is currently needed on both sides.

use makepad_widgets::*;

live_design! {
    // Base surface the whole app sits on, and text on top of it.
    pub COLOR_BG_CONTAINER = #101518
    pub COLOR_BG_CONTAINER_HOVER = #1B2429
    pub COLOR_BG_CONTAINER_ACTIVE = #243338
    pub COLOR_BG_CONTAINER_LINE = #3A474E
    pub COLOR_ON_CONTAINER = #E8EEF1
    // Solid mint-palette colours for dimmer text on the container.
    pub COLOR_ON_CONTAINER_DIM = #9CAEB7
    pub COLOR_ON_CONTAINER_FAINT = #7E929C

    // Raised panels: the room list and the member drawer.
    pub COLOR_SURFACE_CONTAINER = #171D21
    pub COLOR_SURFACE_CONTAINER_HOVER = #212C32
    pub COLOR_SURFACE_CONTAINER_ACTIVE = #28343A
    pub COLOR_SURFACE_CONTAINER_LINE = #414F57

    // Inputs and other inset controls.
    pub COLOR_SURFACE_VARIANT_CONTAINER = #222D33
    pub COLOR_SURFACE_VARIANT_LINE = #4A5A64

    pub COLOR_PRIMARY_MAIN = #5DE4C7
    pub COLOR_PRIMARY_CONTAINER = #183F39
    pub COLOR_PRIMARY_ON_CONTAINER = #A2F5E3

    pub COLOR_SECONDARY_CONTAINER = #2A373E
    pub COLOR_SECONDARY_ON_CONTAINER = #DCE7EC

    pub COLOR_CRITICAL_MAIN = #FF858F
    pub COLOR_CRITICAL_CONTAINER = #49252C

    pub COLOR_SUCCESS_MAIN = #94DE89

    // Layout metrics, from `design/style.css`'s `:root` block: `--rail-w`,
    // `--lobby-w`, `--members-w`, `--header-h`. The three-pane widths
    // the 0.1.0 layout is specified in.
    pub RAIL_WIDTH = 66.0
    pub LOBBY_WIDTH = 290.0
    pub MEMBERS_WIDTH = 266.0
    pub HEADER_HEIGHT = 58.0
    // The mockup separates its panes with 1px borders (`border-right` on
    // the rail and lobby, `border-left` on the member drawer). Makepad
    // has no single-side border on a `View`, so each separator is a
    // 1px-wide `View` of its own in the root flow. Needed as a token
    // because the pane-width budget in `home_screen.rs`'s `pane_layout`
    // has to count them.
    pub PANE_SEPARATOR_WIDTH = 1.0
    pub SPLITTER_GRAB = 8.0
    pub SLIDER_KNOB = 12.0
    // Narrowest room list; see `pane_layout` in `home_screen.rs`.
    pub LOBBY_MIN_WIDTH = 220.0

    // `design/style.css`'s `.overlay`: `rgba(0,0,0,0.6)` behind a
    // dialog. `0x99` is that 0.6 as an alpha byte.
    pub COLOR_SCRIM = #00000099

    // Fully transparent, for a shape that has to keep its place in a
    // layout while showing nothing — the rail's active-tab marker.
    pub COLOR_TRANSPARENT = #00000000

    // `design/style.css`'s `.rail-avatar`: every circle on the rail —
    // icon tab, space and account alike — is 42px, and the stacks that
    // hold them space their items 8px apart (`.rail-stack`'s `gap`).
    pub RAIL_AVATAR_SIZE = 42.0
    pub RAIL_ITEM_SPACING = 8.0
    // `.rail-sep`: a 32px hairline between rail groups.
    pub RAIL_SEPARATOR_WIDTH = 32.0

    // The mockup's inset room-row block is rounded, but that radius is
    // hard-coded on the row rule rather than being one of the `:root`
    // metrics above, so there was no token to port. This is the only
    // radius the app draws with a token; avatars keep their own values.
    pub ROOM_ROW_RADIUS = 4.0
}

/// Rust mirrors of the layout metrics in the [`live_design!`] block
/// above. Makepad's DSL constants cannot be read from Rust, so the
/// values are repeated here (the same hand-keeping `MX_USER_COLORS`
/// notes); the eviction rules in `home_screen.rs` need them to compute
/// the minimum viable window width from tokens rather than literals.
pub const RAIL_WIDTH: f64 = 66.0;
pub const LOBBY_WIDTH: f64 = 290.0;
pub const MEMBERS_WIDTH: f64 = 266.0;
pub const TIMELINE_MIN_WIDTH: f64 = 360.0;
pub const LOBBY_MIN_WIDTH: f64 = 220.0;
/// Dragged narrower than this, the room list shuts.
pub const LOBBY_SHUT_WIDTH: f64 = 110.0;
/// Widest the room list can be dragged.
pub const LOBBY_MAX_WIDTH: f64 = 520.0;
/// Narrowest the People column can be dragged.
pub const MEMBERS_MIN_WIDTH: f64 = 200.0;
/// Widest the People column can be dragged.
pub const MEMBERS_MAX_WIDTH: f64 = 480.0;
/// Width of a splitter's invisible grab zone.
pub const SPLITTER_GRAB: f64 = 8.0;
/// Width of the scale slider's knob.
pub const SLIDER_KNOB: f64 = 12.0;
/// `RAIL_FIXED_HEIGHT` with the not-yet-built controls left out, for short
/// windows: home, direct, account, one separator pair and their gaps.
pub const RAIL_COMPACT_HEIGHT: f64 = 212.0;
/// Mirror of the `PANE_SEPARATOR_WIDTH` DSL token above; the pane-width
/// budget in `home_screen.rs` counts one per pane boundary.
pub const PANE_SEPARATOR_WIDTH: f64 = 1.0;

/// Pixels one wheel notch moves a list.
///
/// Makepad's X11 backend does not report a wheel distance worth using.
/// `xlib_app.rs` builds one from the gap since the previous notch --
/// `1200.0 * (0.2 - 2.0 * dt).max(0.01)` -- under a comment that calls
/// it "a completely arbitrary scroll acceleration curve". It collapses
/// to its 0.01 floor at a 100ms gap, so notches 60ms apart move 96px
/// and notches 100ms apart move 12px: an eightfold change in speed from
/// a wheel turned at one rate, which is exactly how it read on screen
/// (reported 2026-12-16). `HomeScreen::handle_event` therefore throws
/// the reported distance away and moves this far per notch instead,
/// taking only the sign.
pub const WHEEL_STEP: f64 = 60.0;

/// Height one space occupies in the rail's list: the `RAIL_AVATAR_SIZE`
/// circle plus the `RAIL_ITEM_SPACING` margin each item carries. Needed
/// in Rust because the rail sizes its space list to its contents — the
/// mockup puts Explore and Add Space directly under the last space, so
/// the list cannot simply fill the rail.
pub const RAIL_SPACE_ROW_HEIGHT: f64 = 50.0;
/// Everything on the rail that is not the space list, in pixels: the
/// two 14px paddings, ten 42px circles (home, direct, explore, add,
/// feedback, search, inbox, account — plus the two separators at 1px
/// with 2px margins either side), and the 8px gaps between all twelve
/// children.
///
/// Subtracting this from the window height gives the space list the
/// room it may actually use. It has to be a number rather than a
/// measurement because the height is applied before the rail is laid
/// out; keep it in step with the rail's DSL by hand.
///
///   28 padding + 8*42 circles + 2*5 separators + 11*8 gaps = 462
pub const RAIL_FIXED_HEIGHT: f64 = 462.0;

/// Slack added to the space list's height when its contents fit. Its
/// scroll bar appears as soon as the list believes one item is cut
/// off, and an exactly-fitting height is close enough to that edge to
/// trip it — which is how two spaces ended up with a scroll bar.
pub const RAIL_SPACES_SLACK: f64 = 2.0;

/// Rust mirrors of the four colour tokens the icon-button hover state
/// swaps at run time, as packed `0xRRGGBBAA` for [`Vec4::from_u32`].
/// The mockup's `.icon-btn` rests on its pane's surface with a dim icon
/// and, on hover, takes the raised fill and the full-strength icon
/// colour. Written twice for the same reason the metrics above are: a
/// DSL constant cannot be read from Rust, and the hover colours are
/// chosen per event rather than declared.
pub const COLOR_SURFACE_CONTAINER: u32 = 0x171D_21FF;
/// See [`COLOR_SURFACE_CONTAINER`].
pub const COLOR_SURFACE_CONTAINER_HOVER: u32 = 0x212C_32FF;
/// See [`COLOR_SURFACE_CONTAINER`].
pub const COLOR_ON_CONTAINER: u32 = 0xE8EE_F1FF;
/// See [`COLOR_SURFACE_CONTAINER`].
pub const COLOR_ON_CONTAINER_DIM: u32 = 0x9CAE_B7FF;

/// Rust mirrors of the colours the rail's active tab swaps: the
/// mockup's `.rail-item.is-active` fills its circle, turns its icon
/// `--primary-main` and shows a bar at the rail's edge, and which tab
/// is active is known only at run time.
pub const COLOR_BG_CONTAINER: u32 = 0x1015_18FF;
/// See [`COLOR_BG_CONTAINER`].
pub const COLOR_BG_CONTAINER_HOVER: u32 = 0x1B24_29FF;
/// See [`COLOR_BG_CONTAINER`].
pub const COLOR_BG_CONTAINER_ACTIVE: u32 = 0x2433_38FF;
/// See [`COLOR_BG_CONTAINER`].
pub const COLOR_PRIMARY_MAIN: u32 = 0x5DE4_C7FF;
/// See [`COLOR_BG_CONTAINER`]. Alpha zero: the marker keeps its place
/// in the row while showing nothing, so the circle beside it does not
/// move when the active tab changes.
pub const COLOR_TRANSPARENT: u32 = 0x0000_0000;

/// The eight avatar colours from the mockup's `colorMXID.js`, in its own
/// order, as packed `0xRRGGBBAA`. Chosen per user by
/// [`color_for_mxid`].
pub const MX_USER_COLORS: [u32; 8] = [
    0x8BBF_F5FF, // голубой
    0xD5A1_E8FF, // сиреневый
    0xE0C8_79FF, // золотой
    0xEF98_AEFF, // розовый
    0xE9B1_84FF, // персиковый
    0x8FD3_A0FF, // зелёный
    0xAAA5_F0FF, // лавандовый
    0xBDD9_8BFF, // салатовый
];

/// `design/script.js`'s `hashCode()`, reproduced exactly.
///
/// The arithmetic is deliberately `i32`-wrapping and the input is
/// iterated as UTF-16 code units, because that is what the JavaScript
/// original does: `hash |= 0` truncates to a signed 32-bit integer on
/// every iteration, and `charCodeAt` yields UTF-16 code units.
///
/// The retired Dart port (`flutter/lib/theme.dart`) got this wrong: it
/// copied `hash |= 0` literally, which is a no-op on Dart's 64-bit
/// `int`, so the hash grew past 32 bits and `% 8` picked a different
/// colour than the mockup for some IDs — `@alice:matrix.org` rendered
/// as colour 1 in the app and colour 7 in the design. The test below
/// pins the JavaScript values so this port can't drift back.
fn hash_code(input: &str) -> u32 {
    let mut hash: i32 = 0;
    for unit in input.encode_utf16() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(unit));
    }
    // `unsigned_abs`, not `abs`: `i32::MIN.abs()` panics in debug and
    // wraps in release, and a hash landing exactly on `i32::MIN` is
    // reachable input, not a theoretical case. JavaScript's
    // `Math.abs` has no such edge because its numbers are doubles.
    hash.unsigned_abs()
}

/// The avatar colour for `user_id`, as a packed `0xRRGGBBAA` value —
/// the same user always gets the same colour, and the same one the
/// mockup would give them.
#[must_use]
pub fn color_for_mxid(user_id: &str) -> u32 {
    let index = hash_code(user_id) as usize % MX_USER_COLORS.len();
    MX_USER_COLORS[index]
}

/// The avatar colour for `user_id` as a Makepad colour.
#[must_use]
pub fn avatar_color(user_id: &str) -> Vec4 {
    Vec4::from_u32(color_for_mxid(user_id))
}

/// The name to show for a timeline message sender: the user's display
/// name if they have set one, otherwise their localpart (the part of the
/// MXID before the colon, with the leading `@` removed). Full MXIDs are
/// never shown in the timeline.
///
/// The leading `@` removal mirrors [`initials`], which is the same
/// function the tasks reference for dropping Matrix sigils.
#[must_use]
pub fn sender_name(display_name: Option<&str>, user_id: &str) -> String {
    if let Some(name) = display_name {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let trimmed = user_id.trim();
    let rest = match trimmed.chars().next() {
        Some('@') => &trimmed[1..],
        _ => trimmed,
    };
    rest.split(':').next().unwrap_or(rest).to_owned()
}

/// The single uppercase initial shown on an avatar that has no image,
/// or `?` for a name that is empty or only a Matrix sigil.
///
/// A leading `@`, `!` or `#` is a Matrix sigil, not part of the name:
/// the rail and settings avatars are handed raw MXIDs, and the first
/// character of `@lor1kos:voidfun.net` is the sigil, not `l`. Skipping
/// it keeps ID avatars from all reading `@`; a plain display name is
/// untouched because it does not start with one.
///
/// Takes the first `char`, not the first byte: display names are
/// routinely non-ASCII here (the owner's own rooms are Cyrillic), and
/// slicing by byte would panic mid-codepoint.
/// Used by the member drawer's initials avatars. Tested below.
#[must_use]
pub fn initials(name: &str) -> String {
    let trimmed = name.trim();
    // The three sigils are all single-byte ASCII, so slicing one byte
    // off is char-safe; taking the first char of what remains is what
    // protects non-ASCII names further down.
    let rest = match trimmed.chars().next() {
        Some('@' | '!' | '#') => &trimmed[1..],
        _ => trimmed,
    };
    rest.chars()
        .next()
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The expected values come from running `design/script.js`'s own
    // `hashCode()` semantics (int32-truncating) over these IDs, not
    // from this implementation — see `hash_code`'s doc comment for the
    // Dart port's divergence this guards against.
    #[test]
    fn hash_matches_the_javascript_original() {
        assert_eq!(hash_code("@test:example.org") % 8, 0);
        assert_eq!(hash_code("@alice:matrix.org") % 8, 7);
        assert_eq!(hash_code("@bob:example.org") % 8, 3);
    }

    #[test]
    fn same_user_always_gets_the_same_color() {
        assert_eq!(
            color_for_mxid("@alice:matrix.org"),
            color_for_mxid("@alice:matrix.org")
        );
        assert_eq!(color_for_mxid("@alice:matrix.org"), MX_USER_COLORS[7]);
    }

    #[test]
    fn initials_handle_empty_and_non_ascii_names() {
        assert_eq!(initials(""), "?");
        assert_eq!(initials("   "), "?");
        assert_eq!(initials("alice"), "A");
        assert_eq!(initials("  основной"), "О");
    }

    #[test]
    fn sender_name_prefers_display_name_and_falls_back_to_localpart() {
        assert_eq!(sender_name(Some("Alice"), "@alice:example.org"), "Alice");
        assert_eq!(sender_name(None, "@alice:example.org"), "alice");
        assert_eq!(sender_name(Some(""), "@bob:example.org"), "bob");
        assert_eq!(sender_name(None, "@bob"), "bob");
    }

    #[test]
    fn initials_skip_a_leading_matrix_sigil() {
        // The raw MXID every avatar falls back to: without the skip the
        // first char is the sigil and every user reads `@`.
        assert_eq!(initials("@lor1kos:voidfun.net"), "L");
        // Room and space IDs use the other two sigils.
        assert_eq!(initials("#general:example.org"), "G");
        assert_eq!(initials("!space:example.org"), "S");
        // A name that starts with a sigil-like character is skipped the
        // same way; a plain display name is not, which is why the member
        // drawer's output is unchanged.
        assert_eq!(initials("#channel"), "C");
        // Nothing but a sigil (or nothing at all) still falls back.
        assert_eq!(initials("@"), "?");
        assert_eq!(initials("#"), "?");
    }
}
