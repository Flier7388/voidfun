//! The Makepad `HomeScreen`: the three-pane layout, the room list and
//! the room timeline, replacing `flutter/lib/screens/home_screen.dart`
//! plus the room-list/message slice of `active_room_controller.dart`'s
//! job (opening a room, race guard, send).
//!
//! 2026-12-09, layout pass: the fixed 16-room/64-message slots this
//! file started as are gone, replaced by two real `PortalList`s, and
//! the panes and colours now come from `crate::theme`'s design tokens
//! instead of makepad's default theme. The seam the earlier pass
//! designed for that swap held: `set_rooms`/`set_messages` keep their
//! signatures and `app_shell.rs`'s `handle_signal` call sites are
//! untouched — they now only store the data and ask for a redraw, since
//! a `PortalList` pulls what it needs during `draw_walk` instead of
//! being pushed into.
//!
//! 2026-12-09, DM pass: the rail's Direct tab is live. The lobby pane
//! now shows one of two snapshots (`rooms`/`direct_rooms`) chosen by
//! `tab`, and every room-list index goes through `visible_rooms` so
//! the list, the hover index and `open_room` cannot end up disagreeing
//! about which of the two they meant. Nothing changed on the worker
//! side: `SubscribeDirectRooms` was already being sent and its
//! snapshots already arriving, into a `let _ = drain_direct_rooms();`.
//!
//! 2026-12-10, rail pass: the rail is now the space list, matching
//! `design/index.html`. Its top group is two icon tabs (Home and
//! Direct); its middle is one letter-avatar button per joined space,
//! driven by a `PortalList` because the count is only known at runtime;
//! and its bottom is the signed-in account's avatar, which opens the
//! settings panel. Picking a space circle re-aims the lobby at that
//! space's child rooms via the same `select_space`/`FetchSpaceRooms`
//! path the old Spaces tab used, so those rooms then open like any
//! other. The lobby therefore never lists spaces itself: a selected
//! space is rail state, and `LobbyTab::Space` means "show its rooms".
//! The Back and header logout buttons are gone with the old shape:
//! there is no space list to go back to, and logout lives in the
//! settings panel reachable from the account avatar.
//!
//! 2026-12-09, settings pass: the settings panel is still the same
//! read-only account view (avatar, display name, MXID, logout) and
//! still fetches the display name only on the transition into it, not
//! on every draw. The worker's `FetchAccountDisplayName` was already
//! written and unused; this is its first caller. Editing,
//! notification/appearance settings and device management are
//! deliberately out of this alpha pass -- the latter is an explicit
//! 0.2.0 item.
//!
//! Still deliberately narrower than the Dart screen: the member drawer
//! (the fourth pane, `MEMBERS_WIDTH`) is a snapshot taken when a room
//! opens -- see `open_room`/`set_members` -- not a live list; live
//! updates are a later item.
//!
//! Two makepad behaviours worth knowing before editing this file, both
//! invisible to `cargo check` and both verified in
//! `makepad-widgets` 1.0.0's own source:
//!
//! 1. **A `View` only emits input actions if it has a `cursor` set**
//!    (or an animator) — `view.rs` guards its whole hit-testing block
//!    on `self.cursor.is_some() || self.animator.live_ptr.is_some()`.
//!    `RoomRow` therefore carries `cursor: Hand`, which it wants
//!    anyway; without it the rows would be inert with no error
//!    anywhere.
//! 2. **`Label` has no `visible` field** (unlike `Button`, which
//!    carries `#[visible] visible: bool`). Setting it in the DSL is an
//!    apply-time error and `set_visible` on a label silently does
//!    nothing from Rust, so labels are emptied rather than hidden.
//!    `error_label` relies on this.
//!
//! The earlier lifecycle pass's rules still hold: generation ownership
//! lives entirely in the worker (this screen keeps a monotonic
//! `last_seen_generation` it only ever *compares* — see
//! `accept_generation` for why `>=` and not `==`), and `reset` exists
//! because this widget is never destroyed between accounts.

use makepad_widgets::*;

use crate::i18n::{self, tr, trf, trn};
use crate::settings::{self, UiSettings};

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};

use crate::matrix_worker::{
    self, AccountAction, MatrixRequest, NotLoggedIn, RoomMemberSummary, RoomMembersAction,
    RoomOpenAction, RoomSummary, SendTextAction, SpaceRoomsAction, SpaceSummary, TimelineMessage,
    TimelineSnapshot,
};
use crate::theme::{
    LOBBY_MAX_WIDTH, LOBBY_MIN_WIDTH, LOBBY_SHUT_WIDTH, MEMBERS_MAX_WIDTH, MEMBERS_MIN_WIDTH,
    PANE_SEPARATOR_WIDTH, RAIL_WIDTH, SLIDER_KNOB, SPLITTER_GRAB, TIMELINE_MIN_WIDTH, WHEEL_STEP,
};

live_design! {
    use link::widgets::*;
    use link::theme::*;
    use link::shaders::*;
    // This project's own tokens (`crates/matrix-ui/src/theme.rs`),
    // ported from `design/style.css`. Imported *after* makepad's
    // `link::theme::*` so a name collision would resolve in our favour.
    use crate::theme::*;
    // The app-styled `Mx*` base widgets. A live-design `use` is
    // per-file: registering `widgets.rs` in `app_shell.rs` makes its
    // definitions exist, but each DSL block still has to import them.
    use crate::widgets::*;

    // One row of the room list. The three variants exist as separate
    // `PortalList` templates rather than one row whose colour Rust
    // overwrites per frame: picking a template by state keeps every
    // colour in the DSL next to the token it comes from, instead of
    // duplicating those tokens as Rust `Vec4`s — which `theme.rs`
    // explicitly warns has to be kept in step by hand. `PortalList::
    // item_with_existed` rebuilds an item when its template changes,
    // so switching variants mid-list is supported.
    RoomRow = <RoundedView> {
        width: Fill, height: Fit
        flow: Right, spacing: 10.0
        align: {y: 0.5}
        // The inset is what makes the hover/selected fills a block
        // inside the pane rather than a full-bleed rectangle. The
        // resting fill matches the pane behind it, so the margin is
        // invisible until a variant changes the colour.
        margin: {left: 8.0, right: 8.0}
        padding: {left: 10.0, right: 10.0, top: 7.0, bottom: 7.0}
        // Load-bearing — see this file's header, point 1.
        cursor: Hand
        show_bg: true
        draw_bg: {
            // Resting fill matches the lobby pane behind it, so the
            // inset margin is invisible until a variant changes the
            // colour. The lobby pane is `COLOR_BG_CONTAINER` per
            // `design/style.css`'s `.lobby` — the rows sit on that;
            // hover uses `--bg-container-hover`, selected uses
            // `--primary-container` like `.room-row.is-active`.
            color: (COLOR_BG_CONTAINER)
            border_radius: (ROOM_ROW_RADIUS)
        }

        // The mockup prefixes the display name with a dim `#` on a
        // 30x30 tile (`.room-avatar`, `--secondary-container`). The
        // glyph is an `Icon` using the mockup's own SVG so it carries
        // that drawing's stroke weight; its colour is the tile's own
        // on-token. The room name stays real data. The tile is a
        // `RoundedView` with `border_radius` set to HALF the mockup's
        // 9px visual radius (see the border_radius trap in this file's
        // header).
        //
        // An `Icon` has no `visible` field (same trap as `Label`), so
        // the tile is what `draw_room_list` hides on the Direct tab: a
        // DM is addressed by a person's name, and a room sigil in front
        // of it would be misleading. Space and Home rows keep it.
        hash_holder = <RoundedView> {
            width: 30.0, height: 30.0
            align: {x: 0.5, y: 0.5}
            show_bg: true
            draw_bg: {
                border_radius: 4.5
                color: (COLOR_SECONDARY_CONTAINER)
            }
            hash = <MxIcon> {
                width: Fit, height: Fit
                icon_walk: { width: 15.0, height: Fit }
                draw_icon: {
                    svg_file: dep("crate://self/resources/icons/hash.svg")
                    color: (COLOR_SECONDARY_ON_CONTAINER)
                }
            }
        }

        // A DM row names a person, so on the Direct tab the `#` tile is
        // swapped for this round letter avatar: the other user's single
        // initial, bold, `COLOR_BG_CONTAINER` on their `colorMXID`
        // colour. Both colour and initial are computed from Rust in
        // `draw_room_list` (the DSL cannot hash an ID) with the same
        // `theme::` calls as `show_room_avatar`'s DM header, so the row
        // and the header can never disagree. `visible: false` is the
        // resting state; `RoundedView` — not `View` — because it needs
        // the radius.
        dm_avatar = <RoundedView> {
            visible: false
            width: 30.0, height: 30.0
            align: {x: 0.5, y: 0.5}
            show_bg: true
            draw_bg: {
                border_radius: 7.5
                color: (COLOR_SECONDARY_CONTAINER)
            }
            dm_initial = <Label> {
                draw_text: {
                    color: (COLOR_BG_CONTAINER)
                    text_style: <THEME_FONT_BOLD> { font_size: 9.0 }
                }
            }
        }
        // `name` has to stay a *direct* child here: `draw_room_list`
        // reaches it as `row.label(id!(name))`. That is also why this
        // row is `flow: Right` with the hash as a sibling, not a
        // horizontal wrapper view around the two labels.
        name = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_ON_CONTAINER)
                text_style: { font_size: 11.0 }
            }
        }
    }
    RoomRowSelected = <RoomRow> {
        draw_bg: { color: (COLOR_PRIMARY_CONTAINER) }
        name = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_PRIMARY_ON_CONTAINER)
                text_style: { font_size: 11.0 }
            }
        }
    }

    // One timeline event: a 36px avatar gutter with a round 34×34
    // letter avatar, then the content column. `width: Fill` on the
    // labels is what fixes the message text being clipped at the right
    // window edge: makepad's `Label` already defaults to `wrap: Word`
    // (verified in `label.rs`), so it only ever needed a width to wrap
    // within — the fixed-slot skeleton gave it none.
    //
    // The sender and its time share one line: `sender` fills the content
    // width, so the `Fit` time label lands flush right. The avatar and
    // the time text are filled from `set_message_header` — the DSL
    // cannot turn an epoch into `HH:MM`, nor hash a user ID to a colour.
    MessageRow = <View> {
        width: Fill, height: Fit
        flow: Right, spacing: 12.0
        padding: {left: 18.0, right: 18.0, top: 3.0, bottom: 3.0}

        gutter = <View> {
            width: 36.0, height: Fit
            align: {x: 0.5, y: 0.0}

            avatar = <RoundedView> {
                width: 34.0, height: 34.0
                align: {x: 0.5, y: 0.5}
                draw_bg: {
                    border_radius: 8.5
                    color: (COLOR_SURFACE_CONTAINER_ACTIVE)
                }

                // The per-sender colour and initials come from Rust
                // (`set_message_header`): colour is chosen by hashing the
                // user ID (`theme::avatar_color`), which the DSL can't
                // express.
                initial = <Label> {
                    draw_text: {
                        color: (COLOR_BG_CONTAINER)
                        text_style: <THEME_FONT_BOLD> { font_size: 9.75 }
                    }
                }
            }
        }
        content = <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 1.0

            header = <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 8.0
                align: {y: 1.0}

                sender = <Label> {
                    padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                    width: Fill
                    draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 10.5, line_spacing: 1.0 } }
                }
                time = <Label> {
                    width: Fit
                    draw_text: {
                        color: (COLOR_ON_CONTAINER_FAINT)
                        text_style: { font_size: 8.25, line_spacing: 1.0 }
                    }
                }
            }
            body = <Label> {
                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                width: Fill
                draw_text: {
                    color: (COLOR_ON_CONTAINER)
                    text_style: { font_size: 10.5, line_spacing: 1.2 }
                }
            }
        }
    }

    // A consecutive message from the same sender: the body only. The
    // spacer gutter is the same 36px as `MessageRow`'s avatar gutter,
    // so the body starts at exactly the same x and lines up under the
    // body above it. A separate template rather than hiding
    // `MessageRow`'s header and avatar: a `Label` has no `visible`
    // field, and an emptied header would still reserve its line box
    // (this file's header, point 2).
    MessageRowContinuation = <View> {
        width: Fill, height: Fit
        flow: Right, spacing: 12.0
        padding: {left: 18.0, right: 18.0, top: 1.0, bottom: 1.0}

        gutter = <View> {
            width: 36.0, height: 1.0
        }
        content = <View> {
            width: Fill, height: Fit
            flow: Down

            body = <Label> {
                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                width: Fill
                draw_text: {
                    color: (COLOR_ON_CONTAINER)
                    text_style: { font_size: 10.5, line_spacing: 1.2 }
                }
            }
        }
    }

    // A message that opens a new calendar day: the same gutter, avatar and
    // content as `MessageRow`, with the day divider above them. A third
    // template rather than an extra list item, because an extra item
    // would shift every `PortalList` index and the precomputed
    // `continued` flags that were calculated against those indices.
    //
    // The divider is two fixed-height rules either side of the caption,
    // so the text is centred without any layout arithmetic. The caption
    // is never hidden: this template is only used for day openers, which
    // always have a caption (an empty `Label` would still reserve its
    // line box anyway -- see this file's header, point 2).
    MessageRowDayHeader = <View> {
        width: Fill, height: Fit
        flow: Down
        padding: {left: 18.0, right: 18.0, top: 3.0, bottom: 3.0}

        day_header = <View> {
            width: Fill, height: Fit
            flow: Right, spacing: 8.0
            align: {y: 0.5}
            padding: {top: 10.0, bottom: 10.0}

            day_line_left = <View> {
                width: Fill, height: 1.0
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
            }
            day_label = <Label> {
                width: Fit
                draw_text: {
                    color: (COLOR_ON_CONTAINER_DIM)
                    text_style: { font_size: 9.0 }
                }
            }
            day_line_right = <View> {
                width: Fill, height: 1.0
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
            }
        }

        msg = <View> {
            width: Fill, height: Fit
            flow: Right, spacing: 12.0

            gutter = <View> {
                width: 36.0, height: Fit
                align: {x: 0.5, y: 0.0}

                avatar = <RoundedView> {
                    width: 34.0, height: 34.0
                    align: {x: 0.5, y: 0.5}
                    draw_bg: {
                        border_radius: 8.5
                        color: (COLOR_SURFACE_CONTAINER_ACTIVE)
                    }

                    initial = <Label> {
                        draw_text: {
                            color: (COLOR_BG_CONTAINER)
                            text_style: <THEME_FONT_BOLD> { font_size: 9.75 }
                        }
                    }
                }
            }
            content = <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 1.0

                header = <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 8.0
                    align: {y: 1.0}

                    sender = <Label> {
                        padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                        width: Fill
                        draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 10.5, line_spacing: 1.0 } }
                    }
                    time = <Label> {
                        width: Fit
                        draw_text: {
                            color: (COLOR_ON_CONTAINER_FAINT)
                            text_style: { font_size: 8.25, line_spacing: 1.0 }
                        }
                    }
                }
                body = <Label> {
                    padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                    width: Fill
                    draw_text: {
                        color: (COLOR_ON_CONTAINER)
                        text_style: { font_size: 10.5, line_spacing: 1.2 }
                    }
                }
            }
        }
    }

    // A group heading inside the member drawer. A header is a row of the
    // same `PortalList` as the members themselves rather than a separate
    // widget above each bucket, so the two labelled groups scroll
    // together and the list's item range stays one contiguous index
    // space.
    MemberGroupHeader = <View> {
        width: Fill, height: Fit
        padding: {left: 16.0, right: 16.0, top: 14.0, bottom: 4.0}

        group_label = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_ON_CONTAINER_DIM)
                text_style: <THEME_FONT_BOLD> { font_size: 9.0 }
            }
        }
    }

    // One member row: the initials avatar plus the display name.
    //
    // The row itself is a `RoundedView` with a flat (radius 0) resting
    // fill, because `cursor` — and therefore hover — is only reported by
    // a widget that declares one (see this file's header, point 1). The
    // hover fill is applied from Rust by recolouring `draw_bg`, not by
    // swapping in a hover template — a template swap creates a NEW
    // widget, which loses the old one's HoverOut on exit. There is no
    // click action, so the cursor stays `Default`, not `Hand`.
    //
    // The avatar's round fill is a `RoundedView`, not a `View`: a
    // `View`'s `DrawColor` has no radius, and `border_radius` on it is
    // silently ignored. The avatar's fill is the per-user colour from
    // `theme::avatar_color`, applied from Rust because the DSL can't hash
    // a user ID.
    MemberRow = <RoundedView> {
        width: Fill, height: Fit
        flow: Right, spacing: 8.0
        align: {y: 0.5}
        padding: {left: 16.0, right: 16.0, top: 5.0, bottom: 5.0}
        // Flat by design: `border_radius` is HALF the visual radius, so
        // `0.0` draws no rounding (see this file's header).
        cursor: Default
        show_bg: true
        draw_bg: {
            color: (COLOR_BG_CONTAINER)
            border_radius: 0.0
        }

        avatar = <RoundedView> {
            width: 24.0, height: 24.0
            align: {x: 0.5, y: 0.5}
            draw_bg: {
                border_radius: 6.0
                color: (COLOR_SURFACE_CONTAINER_ACTIVE)
            }

            initial = <Label> {
                draw_text: {
                    color: (COLOR_BG_CONTAINER)
                    text_style: { font_size: 10.0 }
                }
            }
        }
        name = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_ON_CONTAINER)
                text_style: { font_size: 10.0 }
            }
        }
    }
    // One icon tab at the top of the rail. Deliberately flat: the rail
    // is a navigation strip, not a row of buttons.
    //
    // A `View` wrapping an `Icon`, not a bare `Icon`, and that is
    // forced rather than stylistic: **`Icon` reports no input at all**
    // (`icon.rs`'s `handle_event` is a no-op). A clickable rail tab
    // therefore has to be a `View`, which does emit `ViewAction::
    // FingerUp` -- subject to this file's header point 1, hence
    // `cursor: Hand`. This is the same shape of trap as the two
    // already in the header: no error anywhere, the tab would simply
    // never respond.
    //
    // The 19px `icon_walk` is the mockup's `.icon` size; `height: Fit`
    // keeps each SVG's own aspect ratio. The `color` uniform tints the
    // glyph, which is why the files are black. `align: {x: 0.5}` on the
    // parent is what centres the `Fit`-width icon in the rail column.
    //
    // Which tab is active is shown by `marker`, a 2px underline, and
    // *not* by changing the icon's colour. `theme.rs` deliberately
    // keeps every colour in the DSL and warns against duplicating the
    // tokens as Rust `Vec4`s; a colour swap would need exactly that
    // (`apply_over` takes a Rust expression), while toggling a child
    // view's `visible` keeps both states' colours declared here.
    RailTab = <View> {
        width: Fill, height: Fit
        flow: Right
        align: {y: 0.5}
        cursor: Hand

        // `.rail-item::before`: a 4x24 bar against the rail's left
        // edge, rounded on its right side, shown for the active tab
        // only. It is always mounted and merely transparent when idle
        // — hiding it would take its 4px out of the row and shift the
        // circle sideways every time the active tab changed.
        marker = <RoundedView> {
            width: 4.0, height: 24.0
            draw_bg: {
                border_radius: 1.0
                color: (COLOR_TRANSPARENT)
            }
        }

        // Holds the circle centred in what is left of the rail's
        // width, so the marker sits outside it rather than pushing it.
        body = <View> {
            width: Fill, height: Fit
            flow: Down
            align: {x: 0.5}

        // `design/style.css`'s `.rail-avatar--outlined`: the icon sits
        // in a 42px circle with a 1px rule and no fill of its own, the
        // same circle a space or the account avatar fills with colour.
        // Without it the rail's icons float as bare glyphs while its
        // avatars are discs — the mockup draws one shape throughout.
        //
        // `border_radius` is half the visual radius (CLAUDE.md), so a
        // 42px circle is 10.5 and not 21.0, which would collapse the
        // quad into a diamond.
        circle = <RoundedView> {
            width: (RAIL_AVATAR_SIZE), height: (RAIL_AVATAR_SIZE)
            align: {x: 0.5, y: 0.5}
            draw_bg: {
                border_radius: 10.5
                color: (COLOR_BG_CONTAINER)
                border_size: 1.0
                border_color: (COLOR_BG_CONTAINER_LINE)
            }

            icon = <MxIcon> {
                icon_walk: { width: 19.0, height: Fit }
                draw_icon: {
                    // `.rail-avatar` is `--on-container-dim`; the
                    // mockup reserves full strength for the active tab.
                    color: (COLOR_ON_CONTAINER_DIM)
                }
            }
        }
        }
    }

    // A circular letter avatar, used both for a space in the rail's
    // middle group and for the signed-in account at its bottom. The fill
    // and initial are per-ID and therefore set from Rust
    // (`theme::avatar_color`/`initials`), since the DSL cannot hash an
    // ID. `marker` is the same left-edge bar a selected rail tab uses,
    // so "this space is open" reads the same way as "this tab is open".
    RailAvatar = <View> {
        width: Fill, height: Fit
        flow: Right
        align: {y: 0.5}
        cursor: Hand

        marker = <RoundedView> {
            width: 4.0, height: 24.0
            draw_bg: {
                border_radius: 1.0
                color: (COLOR_TRANSPARENT)
            }
        }
        body = <View> {
            width: Fill, height: Fit
            flow: Down
            align: {x: 0.5}

            avatar = <RoundedView> {
                width: (RAIL_AVATAR_SIZE), height: (RAIL_AVATAR_SIZE)
                align: {x: 0.5, y: 0.5}
                draw_bg: {
                    border_radius: 10.5
                    color: (COLOR_SURFACE_CONTAINER_ACTIVE)
                }

                initial = <Label> {
                    draw_text: {
                        // `.rail-avatar[style*="--mx"]` puts the initial
                        // in `--surface-container` on the per-ID fill,
                        // bold at 12px.
                        color: (COLOR_SURFACE_CONTAINER)
                        text_style: <THEME_FONT_BOLD> { font_size: 12.0 }
                    }
                }
            }
        }
    }
    // A rail tab for a surface that does not exist yet. The icon is
    // faint and the cursor stays an arrow, the same way the room
    // header's search/pins/call controls are marked: it draws, so the
    // rail has the mockup's shape, but it never pretends to respond.
    // Each becomes a live `RailTab` together with the surface it opens.
    RailTabInert = <RailTab> {
        cursor: Default
        body = { circle = {
            icon = {
                draw_icon: { color: (COLOR_ON_CONTAINER_FAINT) }
            }
        } }
    }

    // `.dialog__nav-item`: one row of the settings dialog's section
    // list. Live rows override `cursor` and their colours; the ones
    // whose section does not exist keep the dim label and an arrow.
    SettingsNavItem = <RoundedView> {
        width: Fill, height: Fit
        padding: {left: 12.0, right: 12.0, top: 9.0, bottom: 9.0}
        cursor: Hand
        draw_bg: {
            border_radius: 2.0
            color: (COLOR_BG_CONTAINER)
        }
        nav_label = <Label> {
            text: "Account"
            draw_text: {
                color: (COLOR_ON_CONTAINER_DIM)
                text_style: { font_size: 11.0 }
            }
        }
    }

    // `design/style.css`'s `.rail-sep`: a 32px hairline that separates
    // the rail's groups from each other. `left: 13` centres it in the
    // 66px rail once its two 4px paddings are taken out:
    // (66 − 8 − 32) / 2 = 13.
    RailGroupSep = <View> {
        width: (RAIL_SEPARATOR_WIDTH), height: 1.0
        margin: {top: 2.0, bottom: 2.0, left: 13.0}
        show_bg: true
        draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
    }

    pub HomeScreen = {{HomeScreen}} {
        width: Fill, height: Fill
        // `Overlay`, not `Right`: the panes are one child of it and the
        // settings dialog another, drawn on top rather than beside.
        flow: Overlay
        show_bg: true
        draw_bg: { color: (COLOR_BG_CONTAINER) }

        // The three panes, in one layer: the rail, the lobby, the
        // open room and the member drawer, in that order. Wrapped
        // because the root is an `Overlay` -- the settings dialog is
        // a sibling of this row and draws over it, and a `Modal` left
        // in a `Right` flow takes width from the panes instead.
        panes = <View> {
            width: Fill, height: Fill
            flow: Right

            // Pane 1 of 3: the rail. `RAIL_WIDTH`/`LOBBY_WIDTH`/
            // `HEADER_HEIGHT` are `design/style.css`'s own `--rail-w`,
            // `--lobby-w` and `--header-h`.
            rail = <View> {
                width: (RAIL_WIDTH), height: Fill
                // `.rail-stack`'s own `gap` is 8px, and its `padding` and
                // `.rail__scroll`'s `padding-top` put 10-18px at the ends.
                flow: Down, spacing: (RAIL_ITEM_SPACING)
                padding: {top: 14.0, bottom: 14.0, left: 4.0, right: 4.0}
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER) }

                // The top group: navigation. There are no text labels --
                // the mockup's rail is icon-only above the space circles.
                // Home carries the active colours here, not in `RailTab`'s
                // own definition: it is the tab the screen starts on, and
                // `sync_rail_markers` keeps every tab in step from then on.
                home_tab = <RailTab> {
                    marker = { draw_bg: { color: (COLOR_PRIMARY_MAIN) } }
                    body = { circle = {
                        draw_bg: { color: (COLOR_BG_CONTAINER_HOVER) }
                        icon = {
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/home.svg")
                                color: (COLOR_PRIMARY_MAIN)
                            }
                        }
                    } }
                }
                dm_tab = <RailTab> {
                    body = { circle = {
                        icon = {
                            draw_icon: { svg_file: dep("crate://self/resources/icons/user.svg") }
                        }
                    } }
                }

                // The middle group is the space list itself. Its height is
                // set from Rust (`sync_rail_spaces_height`) rather than
                // filled, because the mockup puts Explore and Add Space
                // directly under the last space: a list that filled the
                // rail would push them to its foot.
                spaces_list = <PortalList> {
                    width: Fill, height: 0.0
                    reuse_items: true
                    // No rubber band above the first item: the default
                    // `max_pull_down` (80px) let a two-item list be
                    // dragged up into empty space, which reads as a
                    // broken list rather than as a bounce.
                    max_pull_down: 0.0

                    // `PortalList` lays items out with a spacing-0 flow of
                    // its own, so the gap between circles comes from each
                    // item's margin rather than the list's `spacing`.
                    space_avatar = <RailAvatar> { margin: {bottom: (RAIL_ITEM_SPACING)} }
                }

                <RailGroupSep> {}

                // Explore and Add Space, the mockup's third group. Both are
                // 0.6.0 surfaces, so both are drawn inert for now.
                explore_tab = <RailTabInert> {
                    body = { circle = {
                        icon = {
                            draw_icon: { svg_file: dep("crate://self/resources/icons/compass.svg") }
                        }
                    } }
                }
                create_space_tab = <RailTabInert> {
                    body = { circle = {
                        icon = {
                            draw_icon: { svg_file: dep("crate://self/resources/icons/plus.svg") }
                        }
                    } }
                }

                // What pins the bottom group to the rail's foot, the way
                // the mockup's `.rail__scroll` does with `flex: 1`.
                rail_spacer = <View> { width: Fill, height: Fill }

                footer_sep = <RailGroupSep> {}

                // The bottom group: feedback, global search and the inbox —
                // none of which have a surface yet — and then the signed-in
                // account, which does. The account's marker is shown by
                // `sync_rail_markers` while Settings is the active view.
                feedback_tab = <RailTabInert> {
                    body = { circle = {
                        icon = {
                            draw_icon: { svg_file: dep("crate://self/resources/icons/star.svg") }
                        }
                    } }
                }
                search_tab = <RailTabInert> {
                    body = { circle = {
                        icon = {
                            draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg") }
                        }
                    } }
                }
                inbox_tab = <RailTabInert> {
                    body = { circle = {
                        icon = {
                            draw_icon: { svg_file: dep("crate://self/resources/icons/inbox.svg") }
                        }
                    } }
                }
                user_avatar = <RailAvatar> {
                    body = { avatar = {
                        initial = {
                            // `.rail-avatar--user` is the one rail circle
                            // the mockup sets larger, at 15px.
                            draw_text: { text_style: { font_size: 15.0 } }
                        }
                    } }
                }
            }

            // The mockup separates every pane with a 1px border; Makepad
            // has no single-side border on a `View`, so each boundary is a
            // 1px-wide `View` of its own in this root flow. `pane_layout`
            // counts these in its width budget (see `PANE_SEPARATOR_WIDTH`).
            rail_sep = <View> {
                width: (PANE_SEPARATOR_WIDTH), height: Fill
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
            }

            // Pane 2 of 3: the room list.
            lobby = <View> {
                width: (LOBBY_WIDTH), height: Fill
                flow: Down
                show_bg: true
                // `design/style.css`'s `.lobby` is `--bg-container`, not
                // `--surface-container` — the lobby is the same colour as
                // the rail, and the rail/lobby boundary is the separator
                // above, not a colour change.
                draw_bg: { color: (COLOR_BG_CONTAINER) }

                lobby_header = <View> {
                    width: Fill, height: (HEADER_HEIGHT)
                    flow: Right, spacing: 10.0
                    align: {y: 0.5}
                    padding: {left: 16.0, right: 10.0}

                    // The rail's selected space, as a round 28x28 letter
                    // avatar against the header. Shown only on the Space
                    // view -- `sync_lobby_header` fills the initial and
                    // colour from Rust with the same `theme::` calls as
                    // the rail, so this tile and the rail's space circle
                    // can never disagree. `RoundedView`, not `View`,
                    // because it needs the radius.
                    lobby_space_avatar = <RoundedView> {
                        visible: false
                        width: 28.0, height: 28.0
                        align: {x: 0.5, y: 0.5}
                        show_bg: true
                        draw_bg: {
                            border_radius: 7.0
                            color: (COLOR_SECONDARY_CONTAINER)
                        }
                        lobby_space_initial = <Label> {
                            draw_text: {
                                color: (COLOR_BG_CONTAINER)
                                text_style: <THEME_FONT_BOLD> { font_size: 9.0 }
                            }
                        }
                    }

                    // Named so `sync_lobby_header` can retitle it; the
                    // pane shows rooms, direct messages, the rail's
                    // selected space, or the settings panel, and the header
                    // says which. There is no Back button: the rail keeps
                    // every space visible, so there is no space list to
                    // return to.
                    lobby_title = <Label> {
                        width: Fill
                        // Home's title, because Home is the tab the screen
                        // starts on and `sync_lobby_header` only runs on a
                        // change. Same reasoning as the rail marker below.
                        text: "Home"
                        draw_text: {
                            color: (COLOR_ON_CONTAINER)
                            text_style: <THEME_FONT_BOLD> { font_size: 11.0 }
                        }
                    }
                }

                // The mockup's header border (`.lobby__header` carries a
                // `border-bottom`): a 1px rule under the lobby header,
                // continuing the line the timeline's `room_header_line`
                // draws under the room header.
                lobby_header_line = <View> {
                    width: Fill, height: 1.0
                    show_bg: true
                    draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
                }

                // `design/style.css`'s `.lobby-cat-btn`: the collapsible
                // heading the mockup groups rooms under. A chevron that
                // points down when the group is open and right when it is
                // shut, then the label in small bold uppercase.
                //
                // Two chevrons rather than one with a swapped `svg_file`:
                // the icon source is a compile-time `dep()`, and `Icon`
                // has no `visible` of its own, so each direction is its
                // own `Icon` inside its own `View` and
                // `sync_lobby_category` picks which `View` is mounted.
                //
                // Hidden on the Direct tab, which the mockup lists without
                // a heading, and on Settings, which is not a list at all.
                lobby_category = <View> {
                    // Mounted from the start: Home is the opening tab and
                    // the mockup groups it. `sync_lobby_category` takes
                    // over on the first tab change.
                    width: Fit, height: Fit
                    flow: Right, spacing: 6.0
                    align: {y: 0.5}
                    cursor: Hand
                    margin: {left: 12.0, top: 4.0, bottom: 2.0}
                    padding: {left: 8.0, right: 12.0, top: 6.0, bottom: 6.0}

                    category_chevron_down = <View> {
                        width: Fit, height: Fit
                        <MxIcon> {
                            icon_walk: { width: 13.0, height: Fit }
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/chevron-down.svg")
                                color: (COLOR_ON_CONTAINER_DIM)
                            }
                        }
                    }
                    category_chevron_right = <View> {
                        visible: false
                        width: Fit, height: Fit
                        <MxIcon> {
                            icon_walk: { width: 13.0, height: Fit }
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/chevron-right.svg")
                                color: (COLOR_ON_CONTAINER_DIM)
                            }
                        }
                    }
                    category_label = <Label> {
                        // `.lobby-cat-btn` is `text-transform: uppercase`;
                        // Makepad has no such property, so the text is
                        // written the way it is drawn.
                        text: "ROOMS"
                        draw_text: {
                            color: (COLOR_ON_CONTAINER_DIM)
                            text_style: <THEME_FONT_BOLD> { font_size: 9.0 }
                        }
                    }
                }

                // Starts hidden, and `set_lobby_error` is the only thing that
                // ever shows it. `height: Fit` on a `Label` fits the *line
                // box*, not the glyphs, so an empty label is not a
                // zero-height one: it held a full blank line (62px with this
                // font and padding) between the header and the room list,
                // which read as a mysterious gap above the first room.
                //
                // The wrapping `View` is what carries `visible` -- makepad's
                // `Label` has no `visible` field at all (grep `label.rs`:
                // zero hits), so `visible: false` on the label itself and
                // `set_visible` through a `WidgetRef` to it are both silent
                // no-ops that leave the blank line exactly where it was.
                error_row = <View> {
                    visible: false
                    width: Fill, height: Fit
                    error_label = <Label> {
                        width: Fill
                        padding: {left: 16.0, right: 16.0, bottom: 4.0}
                        draw_text: {
                            color: (COLOR_CRITICAL_MAIN)
                            text_style: { font_size: 10.0 }
                        }
                    }
                }

                // Shown when the selected tab's list is empty. Without it
                // an empty Direct tab is a blank pane, which is exactly
                // what a broken one looks like -- and the Direct tab will
                // legitimately be empty for any account with no DMs, so
                // "nothing here" has to be stated rather than implied.
                //
                // Same `View`-carries-`visible` construction as
                // `error_row`, and for the same reason (header point 2).
                empty_row = <View> {
                    visible: false
                    width: Fill, height: Fit
                    empty_label = <Label> {
                        width: Fill
                        padding: {left: 16.0, right: 16.0, top: 12.0}
                        draw_text: {
                            color: (COLOR_ON_CONTAINER_DIM)
                            text_style: { font_size: 10.0 }
                        }
                    }
                }

                // The list lives in a `View` because `PortalList` carries no
                // `visible` field at all -- unlike `Label`, which is why
                // labels are emptied rather than hidden, but with the same
                // consequence: hiding the list itself is silently ignored.
                // The wrapper is what the settings view toggles.
                room_list_holder = <View> {
                    width: Fill, height: Fill
                    room_list = <PortalList> {
                        width: Fill, height: Fill
                    // No rubber band above the first item: the default
                    // `max_pull_down` (80px) let a two-item list be
                    // dragged up into empty space, which reads as a
                    // broken list rather than as a bounce.
                    max_pull_down: 0.0
                        // Recycles row widgets instead of keeping one per
                        // room forever — the point of using `PortalList` at
                        // all.
                        reuse_items: true

                        room_row = <RoomRow> {}
                        room_row_selected = <RoomRowSelected> {}
                    }
                }

                // The settings panel replaces the room list rather than
                // sitting beside it: nothing about an account's own name and
                // ID belongs in a list of rooms, and the pane has one job at
                // a time. Read-only by design -- editing is a later item --
                // so this is the avatar, the two names and the one action
                // (logout), which now lives here alone.
            }

            lobby_sep = <View> {
                width: (PANE_SEPARATOR_WIDTH), height: Fill
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
            }

            // Pane 3 of 3: the open room.
            room_view = <View> {
                width: Fill, height: Fill
                flow: Down
                show_bg: true
                // `design/style.css`'s `.room` is `--surface-container`:
                // the timeline pane is the one raised surface, and the
                // header hairline, the composer and the messages all sit
                // on it.
                draw_bg: { color: (COLOR_SURFACE_CONTAINER) }

                // The mockup's `.room__header`: avatar, name/topic column,
                // then the control cluster — a horizontal row, centred.
                room_header = <View> {
                    width: Fill, height: (HEADER_HEIGHT)
                    flow: Right, spacing: 12.0
                    align: {y: 0.5}
                    padding: {left: 16.0, right: 16.0}

                    // The mockup's `.room__avatar`: a 36px circle. A room
                    // carries the `#` sigil on `--secondary-container`; a
                    // DM carries the other user's initial on their
                    // `colorMXID` colour — set from Rust, because the DSL
                    // cannot hash a room ID. Two sibling widgets rather
                    // than one with a hidden child: `Icon` has no
                    // `visible` and an emptied `Label` still reserves its
                    // line box, so each state is its own widget and
                    // `show_room_avatar` picks which one is visible.
                    room_avatar_holder = <View> {
                        visible: false
                        width: Fit, height: Fit

                        room_avatar_hash = <RoundedView> {
                            width: 36.0, height: 36.0
                            align: {x: 0.5, y: 0.5}
                            draw_bg: {
                                // `border_radius` is HALF the visual radius
                                // (CLAUDE.md): a 36px circle needs 9.0, not
                                // 18.0 — 18.0 degenerates into a diamond.
                                border_radius: 9.0
                                color: (COLOR_SECONDARY_CONTAINER)
                            }
                            // The mockup sizes this icon at 17px
                            // (`.room__avatar .icon`), not the generic 19.
                            room_avatar_hash_icon = <MxIcon> {
                                icon_walk: { width: 17.0, height: Fit }
                                draw_icon: {
                                    svg_file: dep("crate://self/resources/icons/hash.svg")
                                    color: (COLOR_SECONDARY_ON_CONTAINER)
                                }
                            }
                        }

                        room_avatar_dm = <RoundedView> {
                            visible: false
                            width: 36.0, height: 36.0
                            align: {x: 0.5, y: 0.5}
                            draw_bg: {
                                border_radius: 9.0
                                // Overwritten from Rust with the DM's
                                // avatar colour; the DSL value is only the
                                // resting default the room state reuses.
                                color: (COLOR_SECONDARY_CONTAINER)
                            }
                            room_avatar_dm_initial = <Label> {
                                draw_text: {
                                    color: (COLOR_BG_CONTAINER)
                                    text_style: { font_size: 12.0 }
                                }
                            }
                        }
                    }

                    room_title_block = <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 2.0

                        room_title = <MxEllipsisLabel> {
                            padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                            width: Fill, height: Fit
                            text: "Select a room"
                            draw_text: {
                                // `.room__name` inherits the body colour
                                // (`--on-container`), not the dim one — the
                                // name is the loudest thing in the header.
                                color: (COLOR_ON_CONTAINER)
                                text_style: <THEME_FONT_BOLD> { font_size: 12.0 }
                            }
                        }

                        // The topic is a smaller second line under the name.
                        // `visible` lives on this wrapper, not on the label:
                        // `Label` has no such field at all, and a hidden-but-
                        // mounted label would still occupy its line box because
                        // `height: Fit` fits the line, not the glyphs. Hiding the
                        // wrapper removes the row from the Down flow entirely,
                        // so a topicless room keeps the header at name height.
                        //
                        // Both header lines are `MxEllipsisLabel`: one line
                        // each, cut with an ellipsis, never wrapped into the
                        // timeline below.
                        room_topic_row = <View> {
                            visible: false
                            width: Fill, height: Fit
                            room_topic = <MxEllipsisLabel> {
                                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                                width: Fill, height: Fit
                                draw_text: {
                                    color: (COLOR_ON_CONTAINER_DIM)
                                    text_style: { font_size: 10.0 }
                                }
                            }
                        }
                    }

                    // The mockup's five header controls. Only the members
                    // toggle is wired (it shows/hides the drawer); search
                    // (a 0.4.0+ feature), pins (backlog), call (0.8.0) and
                    // the room menu (0.6.0) are marked, not fake: their
                    // icons sit at `--on-container-faint` and the wrapping
                    // views carry no cursor, so they draw but never respond
                    // — an inert control reads as "not ready", which is the
                    // honest state. Each becomes live together with the
                    // surface it opens.
                    room_actions = <View> {
                        visible: false
                        width: Fit, height: Fill
                        flow: Right, spacing: 2.0
                        align: {y: 0.5}

                        header_search_btn = <View> {
                            width: 36.0, height: 36.0
                            // A cursor spec is what makes a `View` report hover at
                            // all; the arrow is already the default, so this marks
                            // nothing visually and only lets the Soon tip fire.
                            cursor: Default
                            align: {x: 0.5, y: 0.5}
                            search_icon = <MxIcon> {
                                icon_walk: { width: 19.0, height: Fit }
                                draw_icon: {
                                    svg_file: dep("crate://self/resources/icons/search.svg")
                                    color: (COLOR_ON_CONTAINER_FAINT)
                                }
                            }
                        }
                        header_pin_btn = <View> {
                            width: 36.0, height: 36.0
                            // A cursor spec is what makes a `View` report hover at
                            // all; the arrow is already the default, so this marks
                            // nothing visually and only lets the Soon tip fire.
                            cursor: Default
                            align: {x: 0.5, y: 0.5}
                            pin_icon = <MxIcon> {
                                icon_walk: { width: 19.0, height: Fit }
                                draw_icon: {
                                    svg_file: dep("crate://self/resources/icons/pin.svg")
                                    color: (COLOR_ON_CONTAINER_FAINT)
                                }
                            }
                        }
                        header_call_btn = <View> {
                            width: 36.0, height: 36.0
                            // A cursor spec is what makes a `View` report hover at
                            // all; the arrow is already the default, so this marks
                            // nothing visually and only lets the Soon tip fire.
                            cursor: Default
                            align: {x: 0.5, y: 0.5}
                            call_icon = <MxIcon> {
                                icon_walk: { width: 19.0, height: Fit }
                                draw_icon: {
                                    svg_file: dep("crate://self/resources/icons/phone.svg")
                                    color: (COLOR_ON_CONTAINER_FAINT)
                                }
                            }
                        }
                        // The one live control: tap toggles the member
                        // drawer. A `View` with `cursor: Hand`, not the
                        // `Icon` itself — `Icon` reports no input at all
                        // (same trap as `RailTab`).
                        members_btn = <RoundedView> {
                            width: 36.0, height: 36.0
                            align: {x: 0.5, y: 0.5}
                            cursor: Hand
                            show_bg: true
                            // The mockup's `.icon-btn` is an 8px-radius
                            // square that only shows its fill on hover, so
                            // the resting colour is the pane's own surface
                            // and `hover_icon_btn` swaps it. 8px visual
                            // needs 2.0: `border_radius` is half the radius
                            // (CLAUDE.md).
                            draw_bg: {
                                border_radius: 2.0
                                color: (COLOR_SURFACE_CONTAINER)
                            }
                            members_icon = <MxIcon> {
                                icon_walk: { width: 19.0, height: Fit }
                                draw_icon: {
                                    svg_file: dep("crate://self/resources/icons/user.svg")
                                    color: (COLOR_ON_CONTAINER_DIM)
                                }
                            }
                        }
                        room_menu_btn = <View> {
                            width: 36.0, height: 36.0
                            // A cursor spec is what makes a `View` report hover at
                            // all; the arrow is already the default, so this marks
                            // nothing visually and only lets the Soon tip fire.
                            cursor: Default
                            align: {x: 0.5, y: 0.5}
                            menu_icon = <MxIcon> {
                                icon_walk: { width: 19.0, height: Fit }
                                draw_icon: {
                                    svg_file: dep("crate://self/resources/icons/dots.svg")
                                    color: (COLOR_ON_CONTAINER_FAINT)
                                }
                            }
                        }
                    }
                }

                // The mockup's header border (`.room__header` carries a
                // `border-bottom`): a 1px rule between header and timeline.
                room_header_line = <View> {
                    width: Fill, height: 1.0
                    show_bg: true
                    draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
                }

                timeline = <PortalList> {
                    width: Fill, height: Fill
                    reuse_items: true
                    // Same reason as the other three lists, and it also
                    // removes one source of the timeline appearing to
                    // jump: a pull-down that springs back is a position
                    // the user did not ask for.
                    max_pull_down: 0.0
                    // Following the newest message is decided in
                    // `set_messages`. `auto_tail` would re-arm itself on
                    // every `apply_over` of the list and yank a reader
                    // back down.
                    auto_tail: false

                    message_row = <MessageRow> {}
                    message_row_continuation = <MessageRowContinuation> {}
                    message_row_day_header = <MessageRowDayHeader> {}
                }

                // The mockup's `.composer`: attach, the message box, emoji,
                // send. No background of its own — it sits on the room's
                // surface like the mockup's does. The mockup bottom-aligns
                // the row (`align-items: flex-end`); this centres instead,
                // which is visually identical for the single-line input
                // Makepad's `TextInput` is, and is the alignment pattern
                // the rest of the app already proves out.
                composer = <View> {
                    width: Fill, height: Fit
                    flow: Right, spacing: 6.0
                    align: {y: 0.5}
                    padding: {left: 16.0, right: 16.0, top: 8.0, bottom: 16.0}

                    // Attach is marked, not fake: media is 0.7.0. Faint
                    // icon, no cursor, inert — the same marking language
                    // as the header's not-yet-live controls.
                    attach_btn = <View> {
                        width: 36.0, height: 36.0
                        // A cursor spec is what makes a `View` report hover at
                        // all; the arrow is already the default, so this marks
                        // nothing visually and only lets the Soon tip fire.
                        cursor: Default
                        align: {x: 0.5, y: 0.5}
                        attach_icon = <MxIcon> {
                            icon_walk: { width: 19.0, height: Fit }
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/paperclip.svg")
                                color: (COLOR_ON_CONTAINER_FAINT)
                            }
                        }
                    }
                    message_input = <MxTextInput> {
                        width: Fill, height: 48.0
                        // The mockup's `.composer__box`: 48px tall with a 1px
                        // border (radius 10 → 5, font 14px → 10.5); colour in `MxTextInput`.
                        padding: {left: 14.0, right: 14.0, top: 13.0, bottom: 13.0}
                        draw_bg: { border_size: 1.0, border_radius: 5.0 }
                        draw_text: { text_style: { font_size: 10.5 } }
                        empty_text: "Message"
                    }
                    // Both live buttons: emoji appends the mockup's own
                    // insert (🙂, `design/script.js`'s `emojiBtn`), send
                    // submits. A `View` with `cursor: Hand` each, because
                    // `Icon` reports no input (the `RailTab` trap).
                    emoji_btn = <RoundedView> {
                        width: 36.0, height: 36.0
                        align: {x: 0.5, y: 0.5}
                        cursor: Hand
                        show_bg: true
                        draw_bg: {
                            border_radius: 2.0
                            color: (COLOR_SURFACE_CONTAINER)
                        }
                        emoji_icon = <MxIcon> {
                            icon_walk: { width: 19.0, height: Fit }
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/smile.svg")
                                color: (COLOR_ON_CONTAINER_DIM)
                            }
                        }
                    }
                    send_btn = <RoundedView> {
                        width: 36.0, height: 36.0
                        align: {x: 0.5, y: 0.5}
                        cursor: Hand
                        show_bg: true
                        draw_bg: {
                            border_radius: 2.0
                            color: (COLOR_SURFACE_CONTAINER)
                        }
                        send_icon = <MxIcon> {
                            icon_walk: { width: 19.0, height: Fit }
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/send.svg")
                                color: (COLOR_ON_CONTAINER_DIM)
                            }
                        }
                    }
                }
            }

            // Pane 4: the People column, an ordinary column of this row,
            // so opening it narrows the timeline instead of covering it.
            // Only the header's People button and its own close button
            // open or shut it. `members_sep` is its left border and hides
            // with it.
            members_sep = <View> {
                visible: false
                width: (PANE_SEPARATOR_WIDTH), height: Fill
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
            }
            members_drawer = <View> {
                visible: false
                width: (MEMBERS_WIDTH), height: Fill
                flow: Down
                show_bg: true
                // `.members` is `--bg-container`, like the rail and lobby.
                // Opaque, so a floating drawer does not let the timeline
                // show through it.
                draw_bg: { color: (COLOR_BG_CONTAINER) }

                members_header = <View> {
                    width: Fill, height: (HEADER_HEIGHT)
                    align: {y: 0.5}
                    padding: {left: 16.0, right: 16.0}

                    members_title = <Label> {
                        width: Fill
                        // The mockup's drawer header reads "People".
                        text: "People"
                        draw_text: {
                            color: (COLOR_ON_CONTAINER)
                            text_style: <THEME_FONT_BOLD> { font_size: 11.0 }
                        }
                    }

                    members_close_btn = <View> {
                        width: 24.0, height: 24.0
                        align: {x: 0.5, y: 0.5}
                        cursor: Hand
                        members_close_icon = <MxIcon> {
                            icon_walk: { width: 16.0, height: Fit }
                            draw_icon: {
                                svg_file: dep("crate://self/resources/icons/x.svg")
                                color: (COLOR_ON_CONTAINER_DIM)
                            }
                        }
                    }
                }

                // The mockup's header border (`.members__header` carries a
                // `border-bottom`): a 1px rule under the People header,
                // continuing the line the room header draws.
                members_header_line = <View> {
                    width: Fill, height: 1.0
                    show_bg: true
                    draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
                }

                // Same `View`-carries-`visible` construction as the lobby's
                // error row, for the same reason (`Label` has no `visible`).
                members_error_row = <View> {
                    visible: false
                    width: Fill, height: Fit
                    members_error_label = <Label> {
                        width: Fill
                        padding: {left: 16.0, right: 16.0, bottom: 4.0}
                        draw_text: {
                            color: (COLOR_CRITICAL_MAIN)
                            text_style: { font_size: 10.0 }
                        }
                    }
                }

                // Loading / "no members" line. Also a wrapped `Label`, same
                // as the error row.
                members_empty_row = <View> {
                    visible: false
                    width: Fill, height: Fit
                    members_empty_label = <Label> {
                        width: Fill
                        padding: {left: 16.0, right: 16.0, top: 12.0}
                        draw_text: {
                            color: (COLOR_ON_CONTAINER_DIM)
                            text_style: { font_size: 10.0 }
                        }
                    }
                }

                // One `PortalList` over the precomputed entry rows: group
                // headings and members share an index space, so the layout
                // need not guess how many headers a given snapshot has.
                members_list = <PortalList> {
                    width: Fill, height: Fill
                    reuse_items: true
                    // No rubber band above the first item: the default
                    // `max_pull_down` (80px) let a two-item list be
                    // dragged up into empty space, which reads as a
                    // broken list rather than as a bounce.
                    max_pull_down: 0.0

                    member_group = <MemberGroupHeader> {}
                    member_row = <MemberRow> {}
                }
            }
        }

        // Invisible grab zones over the two resizable borders, placed by
        // `apply_pane_layout`. `handle_event` serves them before the
        // panes, so a press here never reaches what is underneath.
        lobby_splitter = <View> {
            width: (SPLITTER_GRAB), height: Fill
            show_bg: true
            draw_bg: { color: (COLOR_TRANSPARENT) }
        }
        members_splitter = <View> {
            visible: false
            width: (SPLITTER_GRAB), height: Fill
            show_bg: true
            draw_bg: { color: (COLOR_TRANSPARENT) }
        }

        // The mockup's settings dialog (`#settingsOverlay`): a scrim
        // over the whole window with a panel centred in it, rather
        // than the pane swap this started as.
        //
        // Makepad's own `Modal`, not a hand-rolled overlay. It draws
        // into an overlay draw list, which is what lets it cover the
        // panes instead of being laid out beside them — an absolutely
        // positioned `View` in this root flow covered the lobby only
        // and clipped the dialog. It also sweep-locks the window, so
        // clicks cannot fall through to the panes behind, and closes
        // itself on Escape or a click outside the panel.
        settings_modal = <Modal> {
            bg_view: <View> {
                width: Fill, height: Fill
                show_bg: true
                draw_bg: {
                    // `.overlay` is `rgba(0,0,0,0.6)`; the widget's
                    // own default is 0.7.
                    fn pixel(self) -> vec4 {
                        return vec4(0.0, 0.0, 0.0, 0.6)
                    }
                }
            }

            content: <View> {
                width: Fit, height: Fit
                flow: Overlay

                settings_dialog = <RoundedView> {
                    width: 560.0, height: 380.0
                    flow: Right
                    cursor: Default
                    draw_bg: {
                        // `.dialog` is 14px; half the visual radius.
                        border_radius: 3.5
                        color: (COLOR_SURFACE_CONTAINER)
                    }

                    // `.dialog__nav`: the section list, on the darker
                    // surface, with Logout parted from it by a rule.
                    settings_nav = <View> {
                        width: 168.0, height: Fill
                        flow: Down, spacing: 2.0
                        padding: {left: 10.0, right: 10.0, top: 14.0, bottom: 14.0}
                        show_bg: true
                        draw_bg: { color: (COLOR_BG_CONTAINER) }

                        nav_account = <SettingsNavItem> {
                            show_bg: true
                            draw_bg: { color: (COLOR_BG_CONTAINER_ACTIVE) }
                            nav_label = { draw_text: { color: (COLOR_ON_CONTAINER) } }
                        }
                        nav_appearance = <SettingsNavItem> {
                            nav_label = { text: "Appearance" }
                        }
                        nav_language = <SettingsNavItem> {
                            nav_label = { text: "Language / Язык" }
                        }
                        // Not built yet: inert, with the Soon tip.
                        nav_notifications = <SettingsNavItem> {
                            cursor: Default
                            nav_label = { text: "Notifications" }
                        }
                        nav_voice = <SettingsNavItem> {
                            cursor: Default
                            nav_label = { text: "Voice & Video" }
                        }

                        <View> {
                            width: Fill, height: 1.0
                            margin: {top: 8.0, bottom: 8.0, left: 4.0, right: 4.0}
                            show_bg: true
                            draw_bg: { color: (COLOR_BG_CONTAINER_LINE) }
                        }

                        // The one destructive control, kept as a real
                        // button rather than a nav row so it stays
                        // unmistakable.
                        settings_logout = <MxButton> { text: "Log out" }
                    }

                    // `.dialog__content`: the account itself, with the
                    // close control in its top-right corner.
                    settings_content = <View> {
                        width: Fill, height: Fill
                        flow: Down, spacing: 10.0
                        padding: {left: 24.0, right: 16.0, top: 16.0, bottom: 24.0}

                        settings_content_head = <View> {
                            width: Fill, height: Fit
                            flow: Right
                            align: {y: 0.5}

                            settings_heading = <Label> {
                                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                                width: Fill
                                text: "Account"
                                draw_text: {
                                    color: (COLOR_ON_CONTAINER)
                                    text_style: <THEME_FONT_BOLD> { font_size: 14.0 }
                                }
                            }
                            settings_close_btn = <RoundedView> {
                                width: 36.0, height: 36.0
                                align: {x: 0.5, y: 0.5}
                                cursor: Hand
                                show_bg: true
                                draw_bg: {
                                    border_radius: 2.0
                                    color: (COLOR_SURFACE_CONTAINER)
                                }
                                settings_close_icon = <MxIcon> {
                                    icon_walk: { width: 19.0, height: Fit }
                                    draw_icon: {
                                        svg_file: dep("crate://self/resources/icons/x.svg")
                                        color: (COLOR_ON_CONTAINER_DIM)
                                    }
                                }
                            }
                        }

                        account_page = <View> {
                            width: Fill, height: Fill
                            flow: Down, spacing: 10.0

                            // Same construction as `MemberRow`'s avatar,
                            // scaled up: `RoundedView` because `View`'s
                            // `DrawColor` has no radius, and the fill comes
                            // from `avatar_color` in Rust (the DSL cannot
                            // hash a user ID).
                            settings_avatar = <RoundedView> {
                                width: 56.0, height: 56.0
                                align: {x: 0.5, y: 0.5}
                                margin: {top: 8.0}
                                draw_bg: {
                                    border_radius: 14.0
                                    color: (COLOR_SURFACE_CONTAINER_ACTIVE)
                                }

                                initial = <Label> {
                                    draw_text: {
                                        color: (COLOR_BG_CONTAINER)
                                        text_style: { font_size: 18.0 }
                                    }
                                }
                            }
                            settings_name = <Label> {
                                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                                width: Fill
                                draw_text: {
                                    color: (COLOR_ON_CONTAINER)
                                    text_style: <THEME_FONT_BOLD> { font_size: 13.0 }
                                }
                            }
                            settings_user_id = <Label> {
                                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                                width: Fill
                                draw_text: {
                                    color: (COLOR_ON_CONTAINER_DIM)
                                    text_style: { font_size: 10.0 }
                                }
                            }
                        }

                        appearance_page = <View> {
                            visible: false
                            width: Fill, height: Fill
                            flow: Down, spacing: 12.0
                            padding: {top: 8.0, right: 8.0}

                            scale_title = <Label> {
                                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                                width: Fill
                                text: "Interface scale"
                                draw_text: {
                                    color: (COLOR_ON_CONTAINER)
                                    text_style: { font_size: 11.0 }
                                }
                            }
                            scale_value = <Label> {
                                padding: {left: 0.0, right: 3.0, top: 3.0, bottom: 3.0}
                                text: "x1.00"
                                draw_text: {
                                    color: (COLOR_PRIMARY_MAIN)
                                    text_style: <THEME_FONT_BOLD> { font_size: 13.0 }
                                }
                            }
                            // One quad that draws track, fill and knob
                            // from its own width, so it stays right when
                            // the dialog narrows. Sizing child views in
                            // pixels from Rust left the knob off the end
                            // in a small window.
                            scale_slider = <View> {
                                width: Fill, height: 28.0
                                cursor: Hand
                                show_bg: true
                                draw_bg: {
                                    instance fraction: 0.5
                                    uniform knob_width: (SLIDER_KNOB)
                                    uniform fill_color: (COLOR_PRIMARY_MAIN)
                                    uniform rest_color: (COLOR_SURFACE_CONTAINER_ACTIVE)
                                    uniform knob_color: (COLOR_ON_CONTAINER)
                                    fn pixel(self) -> vec4 {
                                        let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                                        let x = (self.rect_size.x - self.knob_width) * self.fraction;
                                        let y = self.rect_size.y * 0.5;
                                        sdf.rect(0.0, y - 3.0, x, 6.0);
                                        sdf.fill(self.fill_color);
                                        sdf.rect(x, y - 3.0, self.rect_size.x - x, 6.0);
                                        sdf.fill(self.rest_color);
                                        sdf.box(x, y - 11.0, self.knob_width, 22.0, 2.0);
                                        sdf.fill(self.knob_color);
                                        return sdf.result;
                                    }
                                }
                            }
                            scale_reset = <MxButton> { text: "Reset to x1.00" }
                        }

                        // Fixed slots: "System" and then one per file in
                        // `i18n/`, named by `apply_language`. A scrolling
                        // list does not draw inside a `Modal`.
                        language_page = <View> {
                            visible: false
                            width: Fill, height: Fill
                            flow: Down, spacing: 2.0

                            lang_0 = <SettingsNavItem> {}
                            lang_1 = <SettingsNavItem> {}
                            lang_2 = <SettingsNavItem> {}
                            lang_3 = <SettingsNavItem> { visible: false }
                            lang_4 = <SettingsNavItem> { visible: false }
                            lang_5 = <SettingsNavItem> { visible: false }
                        }
                    }
                }
            }
        }

        // The tooltip the mockup hangs off every control (`data-tip`),
        // here carrying one word for the controls that are drawn but
        // not built yet. Hovering one says so instead of leaving the
        // user to work out why nothing happened.
        //
        // Last in the root flow and positioned absolutely, so it is
        // drawn over the panes rather than taking space between them.
        // `abs_pos` is set from Rust against the hovered control's own
        // rect, which the hover event carries -- anchoring to the
        // control rather than to the pointer keeps it still while the
        // pointer moves inside the button.
        soon_tip = <RoundedView> {
            visible: false
            width: Fit, height: Fit
            abs_pos: vec2(0.0, 0.0)
            padding: {left: 9.0, right: 9.0, top: 5.0, bottom: 5.0}
            draw_bg: {
                border_radius: 1.5
                color: (COLOR_SURFACE_CONTAINER_ACTIVE)
            }
            soon_label = <Label> {
                text: "Soon"
                draw_text: {
                    color: (COLOR_ON_CONTAINER)
                    text_style: <THEME_FONT_BOLD> { font_size: 9.5 }
                }
            }
        }
    }
}

/// Which view the lobby pane is showing. Replaces
/// `home_screen.dart`'s `_tab` index. There is no "list of spaces"
/// variant any more: the rail draws that list, so `Space` means a
/// space circle is selected and `selected_space` names which one.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum LobbyTab {
    #[default]
    Home,
    Direct,
    Space,
}

/// Which section of the settings dialog is showing.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum SettingsPage {
    #[default]
    Account,
    Appearance,
    Language,
}

/// Posted when the user picks another interface language, so the
/// screens `HomeScreen` does not own can be retranslated too.
#[derive(Debug)]
pub struct LanguageChanged;

/// A splitter being dragged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Splitter {
    Lobby,
    Members,
}

const LANGUAGE_SLOTS: [LiveId; 6] = [
    live_id!(lang_0),
    live_id!(lang_1),
    live_id!(lang_2),
    live_id!(lang_3),
    live_id!(lang_4),
    live_id!(lang_5),
];

/// One item of the members drawer's `PortalList`. Built when a
/// `RoomMembersAction::Fetched` snapshot arrives, so the two-bucket
/// split lives in one place and the draw loop only has to map an index
/// to a precomputed row. A heading carries its uppercase title and the
/// bucket size, because the count is only known after the split (and
/// the draw loop must not re-derive it); the member rows carry the
/// summary they were built from, because the drawer needs its
/// `user_id` for the avatar colour.
enum MemberEntry {
    Header { admins: bool, count: usize },
    Member(RoomMemberSummary),
}

#[derive(Live, LiveHook, Widget)]
pub struct HomeScreen {
    #[deref]
    view: View,

    /// Mirrors `_HomeScreenState._rooms`. Populated by `set_rooms`,
    /// called from `App::handle_signal`, and read by `draw_room_list`.
    #[rust]
    rooms: Vec<RoomSummary>,

    /// The same, for the Direct tab. A separate snapshot rather than a
    /// filter over `rooms`: the two arrive on their own worker
    /// subscriptions (`SubscribeRooms`/`SubscribeDirectRooms`) and
    /// `RoomSummary` carries no `is_dm` flag to filter on -- the DM
    /// decision is made server-side, by `Room::is_dm()` inside
    /// `subscribe_direct_rooms`. A room can legitimately appear in
    /// both lists; nothing here assumes otherwise.
    #[rust]
    direct_rooms: Vec<RoomSummary>,

    /// Which list the lobby pane is showing. The open room is
    /// deliberately *not* reset when this changes: switching tabs
    /// re-aims the left pane, it doesn't close the conversation on the
    /// right -- and because selection is compared by room ID, a room
    /// visible in both lists stays highlighted in both.
    #[rust]
    tab: LobbyTab,

    /// The rail's middle group: the account's top-level joined spaces,
    /// drained from `SPACES_QUEUE` via `set_spaces` -- snapshots that
    /// were already arriving into a discarded `let _ = drain_spaces();`,
    /// the same situation the Direct tab was in before its pass.
    ///
    /// Stored as `RoomSummary` rows rather than `SpaceSummary` on
    /// purpose: an avatar needs the same `{room_id, display_name}` pair
    /// `SpaceSummary` already is. These rows are never handed to
    /// `open_room`: that only ever addresses `visible_rooms()`, which
    /// is `space_rooms` once a space is selected, and `OpenRoom` on a
    /// space has no timeline to open or send into.
    #[rust]
    spaces: Vec<RoomSummary>,

    /// The space whose child rooms the lobby is showing, if any. Set by
    /// `select_space` from a rail circle; deliberately survives a
    /// switch to Home, Direct or Settings so returning to that space
    /// (or opening one of its rooms) doesn't lose your place. Only
    /// `reset` clears it. `LobbyTab::Space` means this is `Some`; a
    /// `None` with that tab is not reachable.
    #[rust]
    selected_space: Option<SpaceSummary>,

    /// The child rooms of `selected_space`, from `SpaceRoomsAction`.
    /// Unlike `rooms`/`direct_rooms` this is NOT live: `FetchSpaceRooms`
    /// is a one-shot request/response, not a subscription, so a room
    /// joined into the space from elsewhere won't appear here until the
    /// space is selected again. Cleared by `select_space`, never merged
    /// into.
    #[rust]
    space_rooms: Vec<RoomSummary>,

    /// The signed-in account's MXID, handed over by `app_shell.rs` on
    /// `LoginAction::Success`. It is the one identity fact the worker's
    /// `AccountAction` cannot supply (that action carries only a display
    /// name), so the avatar colour and the fallback name both need it
    /// from the session instead; `app_shell.rs` hands it over as soon as
    /// `LoginAction::Success` arrives. Empty only between logout and the
    /// next login, when the settings panel is not reachable.
    #[rust]
    user_id: String,

    /// The latest `AccountAction::DisplayName` answer for the settings
    /// panel. `None` means "no name", not "not fetched": the panel
    /// deliberately falls back to `user_id` in both cases, so an
    /// in-flight fetch cannot show a blank or the word "None".
    #[rust]
    account_display_name: Option<String>,

    /// True between sending `FetchSpaceRooms` and its answer arriving,
    /// purely so the empty-state line can say "Loading..." instead of
    /// the misleading "No rooms in this space yet." while the hierarchy
    /// pages are being fetched (up to ten round trips -- see
    /// `MAX_HIERARCHY_PAGES` in `matrix-client`). Any answer clears it,
    /// and `reset` clears it too, so a fetch interrupted by a logout
    /// can't leave it stuck on.
    #[rust]
    space_fetch_pending: bool,

    /// Mirrors `ActiveRoomController`'s `_room`/`_messages`.
    #[rust]
    open_room_id: Option<String>,
    #[rust]
    messages: Vec<TimelineMessage>,

    /// Parallel to `messages`: true where a message continues the
    /// sender of the one directly above it. Computed in `set_messages`,
    /// where the whole list is available, not inside `draw_timeline`,
    /// which only ever holds one item index during a `PortalList` pass.
    #[rust]
    continued: Vec<bool>,

    /// Parallel to `messages`: true where a message opens a new calendar
    /// day (local date). Computed in `set_messages` from the whole list,
    /// for the same reason as `continued`: `draw_timeline` only ever
    /// holds one item index during a `PortalList` pass. A day opener is
    /// also forced out of `continued`, so the day-header template always
    /// wins even when the sender repeats.
    #[rust]
    starts_new_day: Vec<bool>,

    /// The open room's member snapshot, already split into its
    /// "Admins" and "Members" rows. Not live: `FetchRoomMembers` is a
    /// one-shot request sent alongside `OpenRoom`, and only a fresh open
    /// replaces it. `RoomMemberSummary` is exactly what the worker hands
    /// over -- the `is_admin` boolean is the only role information the
    /// alpha uses.
    #[rust]
    members: Vec<MemberEntry>,

    /// True between sending `FetchRoomMembers` for the open room and its
    /// answer arriving, purely so the drawer can say "Loading..." rather
    /// than "No members." while the fetch is still in flight.
    #[rust]
    members_pending: bool,

    /// The `Failed` half of `RoomMembersAction` for the currently open
    /// room. Kept separately from the lobby's error line: a member-fetch
    /// failure is a fact about the drawer and has to stay visible there
    /// even if the timeline opens fine.
    #[rust]
    members_error: Option<String>,

    /// Pane widths, scale and language, as last saved. `HomeScreen` is
    /// the only writer.
    #[rust(settings::get())]
    prefs: UiSettings,

    /// The widths in force, recomputed on every draw pass.
    #[rust]
    layout: PaneLayout,

    /// The splitter under the pointer's captured drag, if any.
    #[rust]
    dragging: Option<Splitter>,

    #[rust]
    settings_open: bool,

    #[rust]
    settings_page: SettingsPage,

    /// The scale under the slider while it is being dragged. Applied only
    /// on release: rescaling mid-drag would move the slider out from
    /// under the pointer.
    #[rust]
    dragged_scale: Option<f64>,

    /// The dialog size last applied, so it is written only on change.
    #[rust]
    applied_dialog: DVec2,

    /// Whether the rail has dropped its not-yet-built controls to fit a
    /// short window.
    #[rust]
    rail_compact: bool,

    /// Set on submit and cleared when the message shows up, so the
    /// timeline jumps to it wherever the reader is.
    #[rust]
    awaiting_own_message: bool,

    /// The open room's name, kept to retranslate the composer hint.
    #[rust]
    open_room_name: String,

    /// Whether the currently open room is a DM, decided at open time
    /// from the lobby tab (`Direct` rows are exactly the
    /// `m.direct`-flagged rooms, `RoomFilter::Chats` excludes them).
    /// Drives the header avatar (initial on a colour vs the `#`
    /// sigil) and the composer placeholder's shape. `false` between
    /// rooms.
    #[rust]
    open_room_is_dm: bool,

    /// The window's width as of the last draw pass. `handle_actions`
    /// has only a `Cx`, which cannot be asked for the pass size, so
    /// the Soon tip reads the width from here to decide which side of
    /// a control to sit on.
    #[rust]
    window_width: f64,

    /// The space-list height last applied by `sync_rail_spaces_height`,
    /// so the live tree is written only when the number of spaces or
    /// the window height actually changes it. `-1.0` before the first
    /// pass, which simply forces that first application.
    #[rust(-1.0)]
    applied_spaces_height: f64,

    /// Whether the lobby's room category is collapsed, the mockup's
    /// `.lobby-cat.is-closed`. A view preference, not account state:
    /// it survives tab switches but nothing persists it, and `reset`
    /// opens the next account's lobby expanded.
    #[rust]
    rooms_collapsed: bool,

    /// Index into the *visible* list (`visible_rooms`) of the row the
    /// pointer is currently over, for recolouring the row's background.
    /// The background is repainted rather than a hover template swapped
    /// in, because a template swap would create a NEW widget and lose the
    /// HoverOut on exit. Index rather than room ID because `PortalList`
    /// addresses its items by index, and the two are only ever compared
    /// within a single draw pass.
    #[rust]
    hovered_room: Option<usize>,

    /// Index into the member list (`self.members`) of the row the
    /// pointer is currently over, for recolouring the row's background.
    /// Same index-rather-than-ID reasoning as `hovered_room`.
    #[rust]
    hovered_member: Option<usize>,

    /// The highest room-open generation this screen has accepted so
    /// far -- never incremented locally (see `MatrixRequest::OpenRoom`'s
    /// doc comment in `matrix_worker.rs`: the worker mints the number,
    /// this screen only compares). Starts at `0`, which is lower than
    /// any real generation the worker hands out (`ROOM_GENERATION`
    /// starts at `0` and `OpenRoom` always `fetch_add`s before using
    /// it, so the first real generation is `1`) -- the first
    /// `RoomOpenAction`/timeline update this screen ever sees is always
    /// accepted.
    #[rust]
    last_seen_generation: u64,

    /// The login every tagged worker answer is matched against (the
    /// worker's `SESSION_EPOCH`, handed over by `app_shell.rs` on
    /// `LoginAction::Success`). `0` means "no session": the worker's
    /// first real epoch is `1`, so nothing tagged can match a screen
    /// that has been `reset`. A room id alone would not do -- the
    /// static queues are not drained on logout, so a payload from the
    /// previous account passes a room-only check whenever the next
    /// account opens the same room id.
    #[rust]
    session_epoch: u64,

    /// The composer's per-room memory. See `Drafts`.
    #[rust]
    drafts: Drafts,

    /// The scroll-bar width last applied to each of the four lists, in
    /// the order `sync_list_scroll_bars` walks them.
    ///
    /// `None`, not `0.0`: the first version of this started at `0.0`
    /// and so believed every bar was already hidden, which left all
    /// four at `ScrollBar`'s own default width -- the bars were still
    /// on screen after the fix that was supposed to remove them.
    /// `None` means "never written", so the first pass always writes.
    #[rust]
    applied_bar_sizes: [Option<f64>; 4],
}

/// The composer's per-room memory, kept out of `HomeScreen` itself so
/// every rule below can be tested without a `Cx` or a window.
///
/// Why it exists: the composer is one widget shared by every room, and
/// its text used to be cleared only on a successful send and on logout
/// -- so a draft typed for room A was sent to room B after a click
/// (2026-12-12 audit, finding 3). Clearing on a switch was rejected by
/// the owner: it removes the misdelivery by destroying what the user
/// typed. One draft per room, restored on reopen, is the decision.
///
/// Drafts live in memory only (no disk I/O -- that needs
/// `matrix-storage` and an account-scoped key, out of scope) and are
/// dropped on logout, which is what makes them per *account* as well as
/// per room.
#[derive(Default)]
struct Drafts {
    /// Room id -> the unsent text left in the composer for it. A room
    /// whose draft is empty has no entry at all, so a cleared draft
    /// cannot come back on the next visit.
    texts: std::collections::HashMap<String, String>,
    /// Room id -> the id of the newest send submitted for it. Two sends
    /// with identical bodies can be in flight at once, and only the
    /// newest one's answer is allowed to clear anything.
    newest_send: std::collections::HashMap<String, u64>,
    /// Source of those ids. Monotonic for the process and deliberately
    /// *not* reset on logout, so an id minted before it can never match
    /// one minted after.
    next_send_id: u64,
}

impl Drafts {
    /// A room switch: stores the composer's current text under the room
    /// being left and returns the text the composer should now show.
    ///
    /// `outgoing` is `None` only when no room was open. Clicking the
    /// already-open room is a no-op by construction (store A, read A
    /// back), the cleared case included.
    fn switch(&mut self, outgoing: Option<&str>, incoming: &str, composer_text: &str) -> String {
        if let Some(previous) = outgoing {
            if composer_text.is_empty() {
                self.texts.remove(previous);
            } else {
                self.texts
                    .insert(previous.to_owned(), composer_text.to_owned());
            }
        }
        self.texts.get(incoming).cloned().unwrap_or_default()
    }

    /// Mints the id for a send that is going out now and records it as
    /// `room_id`'s newest.
    fn mint_send(&mut self, room_id: &str) -> u64 {
        let send_id = self.next_send_id;
        self.next_send_id += 1;
        self.newest_send.insert(room_id.to_owned(), send_id);
        send_id
    }

    /// A `SendTextAction::Sent` answer. Returns whether the *live*
    /// composer should be cleared; the stored draft is dealt with here.
    ///
    /// `open_composer` is the composer's current text, and only when the
    /// room that answered is still the open one -- `None` otherwise, so
    /// the caller cannot accidentally clear another room's composer.
    ///
    /// Two conditions, two different losses:
    /// - a body that no longer matches means the user kept typing after
    ///   Enter, so the text stays;
    /// - an id that is not the room's newest means an older send is
    ///   answering, so it must not touch what a newer one is about to
    ///   resolve.
    fn sent(
        &mut self,
        room_id: &str,
        body: &str,
        send_id: u64,
        open_composer: Option<&str>,
    ) -> bool {
        if self.newest_send.get(room_id) != Some(&send_id) {
            return false;
        }
        if self.texts.get(room_id).map(String::as_str) == Some(body) {
            self.texts.remove(room_id);
        }
        open_composer == Some(body)
    }

    /// Logout. `next_send_id` deliberately keeps counting.
    fn clear(&mut self) {
        self.texts.clear();
        self.newest_send.clear();
    }
}

impl Widget for HomeScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        // A wheel notch has to be caught on both sides of the delegate
        // call: `PortalList` reads the event itself, from inside the
        // tree, and nothing can stop it. See `steady_wheel_before`.
        // Before the tree: a splitter's grab zone overlaps the panes on
        // both sides and has to claim the pointer first.
        self.handle_splitters(cx, event);
        let wheel = self.steady_wheel_before(cx, event);
        self.view.handle_event(cx, event, scope);
        if let Some(wheel) = wheel {
            self.steady_wheel_after(cx, wheel);
        }
        self.widget_match_event(cx, event, scope);
    }

    /// Drives all four `PortalList`s.
    ///
    /// A `PortalList` can't be filled ahead of time the way the old
    /// fixed slots were: it asks the parent for the items it has decided
    /// are visible, from inside the parent's own draw. `View::draw_walk`
    /// signals that by *returning* the list widget as a `DrawStep`,
    /// which is what the `while let` below is stepping through.
    ///
    /// With several lists in the tree, each step has to be identified.
    /// `widget_uid` is compared rather than looking the lists up by path
    /// again, since the uid is exactly what `DrawStep` carries. Every
    /// uid is read up front, before any `borrow_mut()` exists -- see the
    /// loop's note on why that order matters.
    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        // The three fixed panes overflow before the timeline does, so
        // the width budget is settled here, once per pass, before any
        // of the lists are drawn. See `apply_pane_layout`.
        let window_size = cx.current_pass_size();
        self.window_width = window_size.x;
        self.apply_pane_layout(cx, window_size.x);
        self.size_settings_dialog(cx, window_size);
        // Same budget, vertically: how much rail is left for the space
        // list once its fixed furniture is accounted for.
        self.sync_rail_spaces_height(cx, window_size.y);
        self.sync_list_scroll_bars(cx);

        let spaces_list_uid = self
            .view
            .portal_list(id!(panes.rail.spaces_list))
            .widget_uid();
        let room_list_uid = self
            .view
            .portal_list(id!(panes.lobby.room_list_holder.room_list))
            .widget_uid();
        let timeline_uid = self
            .view
            .portal_list(id!(panes.room_view.timeline))
            .widget_uid();
        let members_list_uid = self
            .view
            .portal_list(id!(panes.members_drawer.members_list))
            .widget_uid();

        while let Some(step) = self.view.draw_walk(cx, scope, walk).step() {
            // `widget_uid()` MUST be read before `borrow_mut()`, not
            // after. Both go through the same `RefCell`: `widget_uid`
            // takes a shared borrow to ask the inner widget for its id,
            // and with a live `RefMut` outstanding that borrow fails —
            // whereupon it returns `WidgetUid(0)` rather than panicking
            // or returning an `Option`.
            //
            // Read in the wrong order this compiles, runs, and silently
            // never matches: every step looked like "not the room
            // list", so both `PortalList`s were drawn as the timeline
            // and the room list got `set_item_range(.., messages.len())`
            // — zero rows. On screen that is indistinguishable from
            // "sync returned no rooms", which is exactly how it was
            // misread; the logs showed two rooms arriving while the
            // pane stayed blank.
            let step_uid = step.widget_uid();
            let list_ref = step.as_portal_list();
            let Some(mut list) = list_ref.borrow_mut() else {
                continue;
            };
            if step_uid == spaces_list_uid {
                self.draw_spaces(cx, &mut list);
            } else if step_uid == room_list_uid {
                self.draw_room_list(cx, &mut list);
            } else if step_uid == timeline_uid {
                self.draw_timeline(cx, &mut list);
            } else if step_uid == members_list_uid {
                self.draw_members(cx, &mut list);
            }
        }
        DrawStep::done()
    }
}

/// The scroll offset one wheel notch leaves a list at.
///
/// Clamped to zero at the top of the list. `set_first_id_and_scroll`
/// writes the offset raw, bypassing the `max_pull_down: 0` clamp the
/// list's own handler would apply, so an unclamped notch upwards on the
/// first item left a positive offset: the items were laid out
/// `WHEEL_STEP` lower, everything pushed past the viewport was never
/// drawn, and the list then snapped back to the top with those rows
/// missing. On the rail that made the second of two spaces vanish
/// (found by Codex's QA pass, 2026-12-17).
fn steady_wheel_scroll(first_id: usize, first_scroll: f64, down: bool) -> f64 {
    let step = if down { -WHEEL_STEP } else { WHEEL_STEP };
    let target = first_scroll + step;
    if first_id == 0 {
        target.min(0.0)
    } else {
        target
    }
}

/// One wheel notch in flight: the list it landed on and that list's
/// scroll position before `PortalList` acted on the notch. See
/// `HomeScreen::steady_wheel_before`.
struct SteadyWheel {
    list: PortalListRef,
    first_id: usize,
    first_scroll: f64,
    at_end: bool,
    down: bool,
}

/// The widths of the three resizable areas; `0.0` means not in the row.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct PaneLayout {
    lobby_width: f64,
    timeline_width: f64,
    members_width: f64,
}

/// Below this the room list gives up its place rather than squeeze the
/// timeline any further.
const TIMELINE_FLOOR_WIDTH: f64 = 200.0;

/// Fits the panes into `window_width`. `lobby` and `members` are the
/// widths the user chose, `None` for a shut pane.
///
/// The People column shrinks first, then the room list, each no further
/// than its minimum, to keep the timeline at `TIMELINE_MIN_WIDTH`. In a
/// window (or at a scale) too small even for that, the room list is left
/// out until there is room again. Nothing ever extends past the window.
fn pane_layout(window_width: f64, lobby: Option<f64>, members: Option<f64>) -> PaneLayout {
    let separators = |lobby: f64, members: f64| {
        let count = 1.0 + f64::from(u8::from(lobby > 0.0)) + f64::from(u8::from(members > 0.0));
        count * PANE_SEPARATOR_WIDTH
    };
    let mut lobby_width = lobby.unwrap_or(0.0);
    let mut members_width = members.unwrap_or(0.0);
    let free = |lobby: f64, members: f64| window_width - RAIL_WIDTH - separators(lobby, members);

    let mut over =
        lobby_width + members_width + TIMELINE_MIN_WIDTH - free(lobby_width, members_width);
    if over > 0.0 && members_width > 0.0 {
        let cut = over.min((members_width - MEMBERS_MIN_WIDTH).max(0.0));
        members_width -= cut;
        over -= cut;
    }
    if over > 0.0 && lobby_width > 0.0 {
        lobby_width -= over.min((lobby_width - LOBBY_MIN_WIDTH).max(0.0));
    }
    if lobby_width > 0.0
        && free(lobby_width, members_width) - lobby_width - members_width < TIMELINE_FLOOR_WIDTH
    {
        // Without the room list the People column is fitted afresh: it
        // still gives way to the timeline down to its minimum.
        return pane_layout(window_width, None, members);
    }
    if members_width > 0.0 {
        let room = free(lobby_width, members_width) - lobby_width;
        members_width = members_width
            .min((room - TIMELINE_FLOOR_WIDTH).max(MEMBERS_MIN_WIDTH))
            .min(room)
            .max(0.0);
    }
    let timeline_width = (free(lobby_width, members_width) - lobby_width - members_width).max(0.0);
    PaneLayout {
        lobby_width,
        timeline_width,
        members_width,
    }
}

/// The room list's preference after its border is dragged to `x`: its
/// width, held at the minimum down to `LOBBY_SHUT_WIDTH`, or `None` below
/// that.
fn dragged_lobby_width(x: f64, window_width: f64, members_width: f64) -> Option<f64> {
    let width = x - RAIL_WIDTH - PANE_SEPARATOR_WIDTH;
    if width < LOBBY_SHUT_WIDTH {
        return None;
    }
    let most = window_width - RAIL_WIDTH - members_width - TIMELINE_MIN_WIDTH;
    Some(width.clamp(
        LOBBY_MIN_WIDTH,
        most.clamp(LOBBY_MIN_WIDTH, LOBBY_MAX_WIDTH),
    ))
}

/// The People column's width after its border is dragged to `x`. It stops
/// at its minimum and never shuts this way.
fn dragged_members_width(x: f64, window_width: f64, lobby_width: f64) -> f64 {
    let most = window_width - RAIL_WIDTH - lobby_width - TIMELINE_MIN_WIDTH;
    (window_width - x).clamp(
        MEMBERS_MIN_WIDTH,
        most.clamp(MEMBERS_MIN_WIDTH, MEMBERS_MAX_WIDTH),
    )
}

/// Whether the People column is drawn at all.
fn members_drawer_shown(room_open: bool, user_wanted: bool) -> bool {
    room_open && user_wanted
}

/// Which edge of a control the "Soon" tip hangs from. `Beside` is the
/// rail-tooltip position (to the right, or left near the window's edge);
/// `Above`/`Below` centre on the control so they never start on top of
/// the field or header icons they annotate.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TipSide {
    Beside,
    Above,
    Below,
}

/// Where a Soon tip of the given side is pinned for a control at `rect`.
/// Pure on purpose: no `Cx`, so the position logic sits next to its test.
fn soon_tip_pos(rect: Rect, side: TipSide, window_width: f64) -> DVec2 {
    const GAP: f64 = 8.0;
    // The tip is `Fit`, so its width is not known before it is drawn;
    // this is the width it has at the current font size, used only to
    // flip it to the other side near an edge and to centre it.
    const APPROX_WIDTH: f64 = 44.0;
    const APPROX_HEIGHT: f64 = 22.0;
    let x = match side {
        TipSide::Beside => {
            let right = rect.pos.x + rect.size.x + GAP;
            if right + APPROX_WIDTH > window_width {
                (rect.pos.x - GAP - APPROX_WIDTH).max(0.0)
            } else {
                right
            }
        }
        // Above and below centre on the control, clamped so the tip
        // (with its approximate width) never leaves the window.
        TipSide::Above | TipSide::Below => (rect.pos.x + rect.size.x / 2.0 - APPROX_WIDTH / 2.0)
            .clamp(0.0, window_width - APPROX_WIDTH),
    };
    let y = match side {
        TipSide::Beside => rect.pos.y + (rect.size.y - APPROX_HEIGHT) / 2.0,
        TipSide::Above => rect.pos.y - GAP - APPROX_HEIGHT,
        TipSide::Below => rect.pos.y + rect.size.y + GAP,
    };
    DVec2 { x, y }
}

impl HomeScreen {
    /// Applies the pane widths and the drawer's position for the
    /// current window. Called from `draw_walk`, so a resize is picked
    /// up on the next pass. Only writes when a value actually changes,
    /// because `apply_over` dirties the widget.
    ///
    /// The drawer and its separator are always `abs_pos`-pinned to the
    /// right edge: wide, the timeline is given the width the docked
    /// drawer leaves it; narrow, the timeline keeps the full remainder
    /// and the drawer lies over its right edge. The separator sits one
    /// pixel to the drawer's left in both modes.
    /// The list a wheel notch landed on, and where that list stood
    /// before `PortalList` got to act on the notch.
    ///
    /// Read before the event is handed to the tree, applied again
    /// after. The override cannot be done any earlier: `PortalList`
    /// hit-tests `Event::Scroll` itself and acts on it immediately, and
    /// the `handled_y` flag that looks like it would suppress that is
    /// never read -- `finger.rs`'s `Event::Scroll` arm tests only the
    /// rectangle (checked in makepad-platform 1.0.0). So the notch is
    /// allowed through and its effect is overwritten with a steady one.
    fn steady_wheel_before(&mut self, cx: &Cx, event: &Event) -> Option<SteadyWheel> {
        let Event::Scroll(scroll) = event else {
            return None;
        };
        if scroll.scroll.y == 0.0 {
            return None;
        }
        let lists = [
            self.view.portal_list(id!(panes.rail.spaces_list)),
            self.view
                .portal_list(id!(panes.lobby.room_list_holder.room_list)),
            self.view.portal_list(id!(panes.room_view.timeline)),
            self.view
                .portal_list(id!(panes.members_drawer.members_list)),
        ];
        let list = lists
            .into_iter()
            .find(|list| list.area().clipped_rect(cx).contains(scroll.abs))?;
        Some(SteadyWheel {
            first_id: list.first_id(),
            first_scroll: list.scroll_position(),
            at_end: list.is_at_end(),
            down: scroll.scroll.y > 0.0,
            list,
        })
    }

    /// Replaces whatever the notch did with one `WHEEL_STEP`.
    ///
    /// `tail_range` has to be maintained by hand here, because the
    /// bookkeeping `PortalList` does for it lives in the handler being
    /// overridden: scrolling up leaves the bottom, and scrolling down
    /// re-sticks only from a list that was already at its end. Without
    /// this, a timeline scrolled up would be yanked back down by
    /// `auto_tail` as soon as the next message arrived.
    fn steady_wheel_after(&mut self, cx: &mut Cx, wheel: SteadyWheel) {
        wheel.list.set_tail_range(wheel.down && wheel.at_end);
        wheel.list.set_first_id_and_scroll(
            wheel.first_id,
            steady_wheel_scroll(wheel.first_id, wheel.first_scroll, wheel.down),
        );
        wheel.list.redraw(cx);
    }

    fn apply_pane_layout(&mut self, cx: &mut Cx, window_width: f64) {
        let shown = members_drawer_shown(self.open_room_id.is_some(), self.prefs.members_open);
        let layout = pane_layout(
            window_width,
            (!self.prefs.lobby_hidden).then_some(self.prefs.lobby_width),
            shown.then_some(self.prefs.members_width),
        );
        if layout == self.layout {
            return;
        }
        let timeline = self.view.portal_list(id!(panes.room_view.timeline));
        let was_at_end = timeline.is_at_end();

        let lobby = self.view.view(id!(panes.lobby));
        lobby.set_visible(cx, layout.lobby_width > 0.0);
        lobby.apply_over(cx, live! { width: (layout.lobby_width) });
        self.view
            .view(id!(panes.lobby_sep))
            .set_visible(cx, layout.lobby_width > 0.0);
        self.view
            .view(id!(panes.room_view))
            .apply_over(cx, live! { width: (layout.timeline_width) });
        if layout.members_width > 0.0 {
            self.view
                .view(id!(panes.members_drawer))
                .apply_over(cx, live! { width: (layout.members_width) });
        }

        // The room list's grab zone is centred on its 1px line. The People
        // one starts at its line: the timeline's scroll bar is just left
        // of it.
        let centred = |line: f64| line + PANE_SEPARATOR_WIDTH / 2.0 - SPLITTER_GRAB / 2.0;
        let lobby_line = if layout.lobby_width > 0.0 {
            RAIL_WIDTH + PANE_SEPARATOR_WIDTH + layout.lobby_width
        } else {
            RAIL_WIDTH
        };
        self.view
            .view(id!(lobby_splitter))
            .apply_over(cx, live! { margin: {left: (centred(lobby_line))} });
        let members_splitter = self.view.view(id!(members_splitter));
        members_splitter.set_visible(cx, layout.members_width > 0.0);
        if layout.members_width > 0.0 {
            let line = window_width - layout.members_width - PANE_SEPARATOR_WIDTH;
            members_splitter.apply_over(cx, live! { margin: {left: (line)} });
        }

        // In a narrow timeline the not-yet-built header buttons give their
        // room to the title.
        let roomy = layout.timeline_width >= ROOMY_HEADER_WIDTH;
        for path in [
            id!(panes.room_view.room_header.room_actions.header_search_btn),
            id!(panes.room_view.room_header.room_actions.header_pin_btn),
            id!(panes.room_view.room_header.room_actions.header_call_btn),
            id!(panes.room_view.room_header.room_actions.room_menu_btn),
        ] {
            self.view.view(path).set_visible(cx, roomy);
        }

        // Narrower rows are taller; a reader at the newest message stays
        // there.
        if was_at_end && !self.messages.is_empty() {
            follow_newest(&timeline, self.messages.len());
        }
        self.layout = layout;
        self.sync_composer_hint(cx);
    }

    /// Drag handling for both borders. Runs before the tree sees the
    /// event, so the pane underneath never gets the press.
    fn handle_splitters(&mut self, cx: &mut Cx, event: &Event) {
        for which in [Splitter::Lobby, Splitter::Members] {
            let area = match which {
                Splitter::Lobby => self.view.widget(id!(lobby_splitter)).area(),
                Splitter::Members => {
                    if self.layout.members_width <= 0.0 {
                        continue;
                    }
                    self.view.widget(id!(members_splitter)).area()
                }
            };
            match event.hits(cx, area) {
                Hit::FingerHoverIn(_) | Hit::FingerHoverOver(_) => {
                    cx.set_cursor(MouseCursor::ColResize);
                }
                Hit::FingerDown(down) if down.is_primary_hit() => {
                    self.dragging = Some(which);
                    cx.set_cursor(MouseCursor::ColResize);
                }
                Hit::FingerMove(finger) if self.dragging == Some(which) => {
                    cx.set_cursor(MouseCursor::ColResize);
                    self.drag_splitter(cx, which, finger.abs.x);
                }
                Hit::FingerUp(_) if self.dragging == Some(which) => {
                    self.dragging = None;
                    self.save_prefs();
                }
                _ => {}
            }
        }
    }

    fn drag_splitter(&mut self, cx: &mut Cx, which: Splitter, x: f64) {
        match which {
            Splitter::Lobby => {
                let width = dragged_lobby_width(x, self.window_width, self.layout.members_width);
                self.prefs.lobby_hidden = width.is_none();
                if let Some(width) = width {
                    self.prefs.lobby_width = width;
                }
            }
            Splitter::Members => {
                self.prefs.members_width =
                    dragged_members_width(x, self.window_width, self.layout.lobby_width);
            }
        }
        self.redraw(cx);
    }

    fn save_prefs(&self) {
        let prefs = self.prefs.clone();
        settings::update(|saved| *saved = prefs);
    }

    fn set_members_open(&mut self, cx: &mut Cx, open: bool) {
        self.prefs.members_open = open;
        self.save_prefs();
        self.sync_members_drawer(cx);
        self.redraw(cx);
    }

    /// Keeps the dialog inside the window at any scale.
    fn size_settings_dialog(&mut self, cx: &mut Cx, window: DVec2) {
        let size = dvec2(
            (window.x - 24.0).clamp(0.0, 560.0),
            (window.y - 56.0).clamp(0.0, 380.0),
        );
        if size == self.applied_dialog {
            return;
        }
        self.applied_dialog = size;
        self.view
            .view(id!(settings_modal.settings_dialog))
            .apply_over(cx, live! { width: (size.x), height: (size.y) });
    }

    fn open_settings(&mut self, cx: &mut Cx) {
        if self.settings_open {
            return;
        }
        self.settings_open = true;
        self.sync_settings_panel(cx);
        self.sync_settings_page(cx);
        self.sync_rail_markers(cx);
        self.view.modal(id!(settings_modal)).open(cx);
        // Fetched on opening, not on every draw pass.
        matrix_worker::submit_async_request(MatrixRequest::FetchAccountDisplayName);
        self.redraw(cx);
    }

    fn close_settings(&mut self, cx: &mut Cx) {
        self.settings_open = false;
        self.dragged_scale = None;
        self.view.modal(id!(settings_modal)).close(cx);
        self.sync_rail_markers(cx);
        self.redraw(cx);
    }

    /// The dialog's section list, heading and visible page.
    fn sync_settings_page(&self, cx: &mut Cx) {
        let page = self.settings_page;
        let content = |which| page == which;
        self.view
            .view(id!(settings_content.account_page))
            .set_visible(cx, content(SettingsPage::Account));
        self.view
            .view(id!(settings_content.appearance_page))
            .set_visible(cx, content(SettingsPage::Appearance));
        self.view
            .view(id!(settings_content.language_page))
            .set_visible(cx, content(SettingsPage::Language));
        let heading = match page {
            SettingsPage::Account => "settings.account",
            SettingsPage::Appearance => "settings.appearance",
            SettingsPage::Language => "settings.language",
        };
        self.view
            .label(id!(settings_content.settings_content_head.settings_heading))
            .set_text(cx, &tr(heading));
        for (path, which) in [
            (id!(settings_nav.nav_account), SettingsPage::Account),
            (id!(settings_nav.nav_appearance), SettingsPage::Appearance),
            (id!(settings_nav.nav_language), SettingsPage::Language),
        ] {
            highlight_nav(cx, &self.view.widget(path), page == which);
        }
        self.show_scale(cx, self.dragged_scale.unwrap_or(self.prefs.scale));
        self.sync_language_slots(cx);
    }

    fn sync_language_slots(&self, cx: &mut Cx) {
        let mut choices = vec![(i18n::SYSTEM, tr("language.system"))];
        choices.extend(i18n::languages().map(|(code, name)| (code, name.to_owned())));
        for (slot, id) in LANGUAGE_SLOTS.iter().enumerate() {
            let row = self.view.widget(&[*id]);
            row.set_visible(cx, slot < choices.len());
            let Some((code, name)) = choices.get(slot) else {
                continue;
            };
            row.label(id!(nav_label)).set_text(cx, name);
            highlight_nav(cx, &row, self.prefs.language == *code);
        }
    }

    /// Writes `scale` into the slider and its caption.
    fn show_scale(&self, cx: &mut Cx, scale: f64) {
        self.view
            .label(id!(appearance_page.scale_value))
            .set_text(cx, &format!("x{scale:.2}"));
        let fraction = (scale - settings::SCALE_MIN) / (settings::SCALE_MAX - settings::SCALE_MIN);
        self.view
            .view(id!(appearance_page.scale_slider))
            .apply_over(cx, live! { draw_bg: { fraction: (fraction) } });
    }

    pub(crate) fn set_scale(&mut self, cx: &mut Cx, scale: f64) {
        self.dragged_scale = None;
        self.prefs.scale = settings::snap_scale(scale);
        self.save_prefs();
        self.show_scale(cx, self.prefs.scale);
        // The next draw event picks the new scale up (`scale.rs`).
        cx.redraw_all();
    }

    /// The pointer events of the settings dialog's own controls.
    fn handle_settings_actions(&mut self, cx: &mut Cx, actions: &Actions) -> bool {
        for (path, page) in [
            (id!(settings_nav.nav_account), SettingsPage::Account),
            (id!(settings_nav.nav_appearance), SettingsPage::Appearance),
            (id!(settings_nav.nav_language), SettingsPage::Language),
        ] {
            if tapped(&self.view.view(path), actions) {
                self.settings_page = page;
                self.sync_settings_page(cx);
                self.redraw(cx);
                return true;
            }
        }

        let slider = self.view.view(id!(appearance_page.scale_slider));
        let scale_at = |abs: DVec2, rect: Rect| {
            let fraction =
                (abs.x - rect.pos.x - SLIDER_KNOB / 2.0) / (rect.size.x - SLIDER_KNOB).max(1.0);
            settings::snap_scale(
                settings::SCALE_MIN
                    + fraction.clamp(0.0, 1.0) * (settings::SCALE_MAX - settings::SCALE_MIN),
            )
        };
        let dragged = slider
            .finger_down(actions)
            .map(|down| scale_at(down.abs, down.rect))
            .or_else(|| {
                slider
                    .finger_move(actions)
                    .map(|finger| scale_at(finger.abs, finger.rect))
            });
        if let Some(scale) = dragged {
            self.dragged_scale = Some(scale);
            self.show_scale(cx, scale);
            self.redraw(cx);
        }
        if let Some(up) = slider.finger_up(actions) {
            self.set_scale(cx, scale_at(up.abs, up.rect));
            return true;
        }
        if self
            .view
            .button(id!(appearance_page.scale_reset))
            .clicked(actions)
        {
            self.set_scale(cx, 1.0);
            return true;
        }

        let codes = std::iter::once(i18n::SYSTEM).chain(i18n::languages().map(|(code, _)| code));
        for (id, code) in LANGUAGE_SLOTS.iter().zip(codes) {
            if tapped(&self.view.view(&[*id]), actions) {
                self.prefs.language = code.to_owned();
                self.save_prefs();
                i18n::set_preference(code);
                self.apply_language(cx);
                cx.action(LanguageChanged);
                return true;
            }
        }
        false
    }

    /// Rewrites every string this screen shows in the current language.
    /// Rows of the lists translate themselves when drawn.
    pub fn apply_language(&mut self, cx: &mut Cx) {
        self.view
            .label(id!(panes.lobby.lobby_category.category_label))
            .set_text(cx, &tr("lobby.rooms"));
        self.view
            .label(id!(panes.members_drawer.members_header.members_title))
            .set_text(cx, &tr("members.title"));
        for (path, key) in [
            (id!(settings_nav.nav_account), "settings.account"),
            (id!(settings_nav.nav_appearance), "settings.appearance"),
            (id!(settings_nav.nav_language), "settings.language"),
            (
                id!(settings_nav.nav_notifications),
                "settings.notifications",
            ),
            (id!(settings_nav.nav_voice), "settings.voice"),
        ] {
            self.view
                .widget(path)
                .label(id!(nav_label))
                .set_text(cx, &tr(key));
        }
        self.view
            .button(id!(settings_nav.settings_logout))
            .set_text(cx, &tr("settings.logout"));
        self.view
            .label(id!(appearance_page.scale_title))
            .set_text(cx, &tr("settings.scale"));
        self.view
            .button(id!(appearance_page.scale_reset))
            .set_text(cx, &tr("settings.scale_reset"));
        self.view
            .label(id!(soon_tip.soon_label))
            .set_text(cx, &tr("tip.soon"));
        self.sync_settings_page(cx);
        self.sync_lobby_header(cx);
        self.after_list_changed(cx);
        if let Some(room_id) = self.open_room_id.clone() {
            self.sync_composer_hint(cx);
            // An error already on screen is in the old language: ask
            // again rather than leave it.
            if self.members_error.take().is_some() {
                self.members_pending = true;
                matrix_worker::submit_async_request(MatrixRequest::FetchRoomMembers { room_id });
            }
        } else {
            self.sync_room_header(cx, &tr("room.select"), None);
            self.sync_composer_hint(cx);
        }
        self.sync_members_drawer(cx);
        self.set_lobby_error(cx, "");
        cx.redraw_all();
    }

    fn sync_composer_hint(&self, cx: &mut Cx) {
        let name = [("name", self.open_room_name.as_str())];
        let hint = match (&self.open_room_id, self.open_room_is_dm) {
            (None, _) => tr("composer.message"),
            (Some(_), true) => trf("composer.message_dm", &name),
            (Some(_), false) => trf("composer.message_room", &name),
        };
        // The input wraps rather than clips, and its box holds one line:
        // a hint that would not fit falls back to the short one, and to
        // none at all if even that is too long.
        let hint = composer_hint(hint, tr("composer.message"), self.layout.timeline_width);
        self.view
            .text_input(id!(panes.room_view.composer.message_input))
            .set_empty_text(cx, hint);
    }

    /// The list the lobby pane is currently showing. Every index the
    /// room list deals in -- `PortalList` item indices, `hovered_room`,
    /// the one `open_room` is handed -- is an index into *this* slice,
    /// never into `rooms` specifically. Going through one accessor is
    /// what keeps those three from disagreeing about which list they
    /// meant after a tab switch or a space selection.
    fn visible_rooms(&self) -> &[RoomSummary] {
        match self.tab {
            LobbyTab::Home => &self.rooms,
            LobbyTab::Direct => &self.direct_rooms,
            // The rail owns the space list, so the lobby's Space view
            // is only ever the selected space's own rooms.
            LobbyTab::Space => &self.space_rooms,
        }
    }

    /// Fills the rail's space list. Mirrors `draw_room_list`'s shape:
    /// the item range and every index come from `self.spaces`, the list
    /// this `PortalList` owns. The initial and fill are set here because
    /// both derive from the space's name/ID, which the DSL cannot hash.
    /// The selected underline is the same `marker` the rail tabs use,
    /// shown only while `Space` is the active view -- the rail's own
    /// list this time, not the lobby's.
    fn draw_spaces(&self, cx: &mut Cx2d, list: &mut PortalList) {
        list.set_item_range(cx, 0, self.spaces.len());

        while let Some(index) = list.next_visible_item(cx) {
            let Some(space) = self.spaces.get(index) else {
                continue;
            };
            let row = list.item(cx, index, live_id!(space_avatar));
            row.label(id!(body.avatar.initial))
                .set_text(cx, &crate::theme::initials(&space.display_name));
            row.widget(id!(body.avatar)).apply_over(
                cx,
                live! {
                    draw_bg: { color: (crate::theme::avatar_color(&space.room_id)) }
                },
            );
            let is_selected = self.tab == LobbyTab::Space
                && self
                    .selected_space
                    .as_ref()
                    .is_some_and(|selected| selected.room_id == space.room_id);
            row.widget(id!(marker)).apply_over(
                cx,
                live! {
                    draw_bg: { color: (Vec4::from_u32(marker_color(is_selected))) }
                },
            );
            row.draw_all(cx, &mut Scope::empty());
        }
    }

    /// Fills the room-list pane for the rows `list` reports as visible.
    ///
    /// Takes `&self`: the room list is derived entirely from `rooms`,
    /// `open_room_id` and `hovered_room`, so a draw pass never mutates
    /// this screen's state.
    fn draw_room_list(&self, cx: &mut Cx2d, list: &mut PortalList) {
        let rooms = self.visible_rooms();
        list.set_item_range(cx, 0, rooms.len());

        // DMs are Matrix rooms too, but a DM row names a person, so the
        // `#` room sigil would read as the wrong kind of thing. The
        // Home and Space lists keep it.
        let show_hash = self.tab != LobbyTab::Direct;

        while let Some(index) = list.next_visible_item(cx) {
            let Some(room) = rooms.get(index) else {
                continue;
            };
            let is_selected = self.open_room_id.as_deref() == Some(room.room_id.as_str());
            let template = if is_selected {
                live_id!(room_row_selected)
            } else {
                live_id!(room_row)
            };
            let row = list.item(cx, index, template);
            if !is_selected {
                let bg = if self.hovered_room == Some(index) {
                    crate::theme::COLOR_BG_CONTAINER_HOVER
                } else {
                    crate::theme::COLOR_BG_CONTAINER
                };
                row.apply_over(cx, live! { draw_bg: { color: (Vec4::from_u32(bg)) } });
            }
            // An `Icon` has no `visible`, so the tile that carries it is
            // what hides on the Direct tab -- see `hash_holder`'s DSL
            // comment. The DM avatar shows there instead: the other
            // user's initial on their `colorMXID` colour, the exact
            // computation `show_room_avatar` uses for a DM header, so
            // the row and the header can never disagree. Both are
            // toggled every pass because rows are reused.
            row.view(id!(hash_holder)).set_visible(cx, show_hash);
            row.view(id!(dm_avatar)).set_visible(cx, !show_hash);
            if !show_hash {
                row.label(id!(dm_avatar.dm_initial))
                    .set_text(cx, &crate::theme::initials(&room.display_name));
                row.widget(id!(dm_avatar)).apply_over(
                    cx,
                    live! {
                        draw_bg: { color: (crate::theme::avatar_color(&room.room_id)) }
                    },
                );
            }
            row.label(id!(name)).set_text(cx, &room.display_name);
            row.draw_all(cx, &mut Scope::empty());
        }
    }

    /// Fills the timeline pane for the rows `list` reports as visible.
    fn draw_timeline(&self, cx: &mut Cx2d, list: &mut PortalList) {
        list.set_item_range(cx, 0, self.messages.len());

        while let Some(index) = list.next_visible_item(cx) {
            let Some(message) = self.messages.get(index) else {
                continue;
            };
            // Both flags were precomputed in `set_messages`;
            // `starts_new_day` outranks `continued`, so a message that
            // opens a day never renders as a bare continuation body.
            // Switching templates is what `item_with_existed` supports,
            // the same mechanism the room rows use.
            let starts_new_day = self.starts_new_day.get(index).copied().unwrap_or(false);
            let continued = self.continued.get(index).copied().unwrap_or(false);
            let row = if starts_new_day {
                let row = list.item(cx, index, live_id!(message_row_day_header));
                row.label(id!(day_header.day_label))
                    .set_text(cx, &format_day_label(message.timestamp_ms));
                set_message_header(cx, &row, message);
                row
            } else if continued {
                list.item(cx, index, live_id!(message_row_continuation))
            } else {
                let row = list.item(cx, index, live_id!(message_row));
                set_message_header(cx, &row, message);
                row
            };
            row.label(id!(body)).set_text(cx, &message_text(message));
            row.draw_all(cx, &mut Scope::empty());
        }
    }

    /// Fills the member drawer for the rows `list` reports as visible.
    /// The entries were grouped when the snapshot arrived (see
    /// `set_members`), so this only maps an index to its precomputed
    /// record -- it must not re-derive the buckets, or the item range
    /// and the rows could disagree about how many headers exist.
    fn draw_members(&self, cx: &mut Cx2d, list: &mut PortalList) {
        list.set_item_range(cx, 0, self.members.len());

        while let Some(index) = list.next_visible_item(cx) {
            let Some(entry) = self.members.get(index) else {
                continue;
            };
            match entry {
                MemberEntry::Header { admins, count } => {
                    let key = if *admins {
                        "members.admins"
                    } else {
                        "members.members"
                    };
                    let row = list.item(cx, index, live_id!(member_group));
                    row.label(id!(group_label)).set_text(cx, &trn(key, *count));
                    row.draw_all(cx, &mut Scope::empty());
                }
                MemberEntry::Member(member) => {
                    let row = list.item(cx, index, live_id!(member_row));
                    let bg = if self.hovered_member == Some(index) {
                        crate::theme::COLOR_BG_CONTAINER_HOVER
                    } else {
                        crate::theme::COLOR_BG_CONTAINER
                    };
                    row.apply_over(cx, live! { draw_bg: { color: (Vec4::from_u32(bg)) } });
                    // An empty display name is legitimate (a user who
                    // set none); showing the MXID is more useful than a
                    // blank line, and `initials` would otherwise answer
                    // `?`.
                    let name = if member.display_name.is_empty() {
                        &member.user_id
                    } else {
                        &member.display_name
                    };
                    row.label(id!(name)).set_text(cx, name);
                    row.label(id!(avatar.initial))
                        .set_text(cx, &crate::theme::initials(name));
                    row.widget(id!(avatar)).apply_over(
                        cx,
                        live! {
                            draw_bg: { color: (crate::theme::avatar_color(&member.user_id)) }
                        },
                    );
                    row.draw_all(cx, &mut Scope::empty());
                }
            }
        }
    }

    /// `>=`, not `==`: a timeline/pagination update for the generation
    /// this screen *just* opened can arrive (via `TIMELINE_MESSAGES_QUEUE`/
    /// `Event::Signal`) before or after the matching `RoomOpenAction::
    /// Opened` (via `Cx::post_action`/`Event::Actions`) -- those are two
    /// different event kinds with no guaranteed ordering relative to
    /// each other, only internally consistent within each one's own
    /// delivery. Accepting anything not older than what's already been
    /// seen means whichever of the two arrives first is still accepted,
    /// and an actually-stale generation (strictly less than the current
    /// one) is still correctly rejected either way.
    fn accept_generation(&mut self, generation: u64) -> bool {
        if generation < self.last_seen_generation {
            false
        } else {
            self.last_seen_generation = generation;
            true
        }
    }

    /// Called from `App::handle_signal` after draining
    /// `matrix_worker::drain_rooms()`. Replaces Dart's
    /// `setState(() => _rooms = roomList)` in the `roomsStream`
    /// listener.
    ///
    /// Storing and redrawing is the whole job now — `draw_room_list`
    /// reads `rooms` during the next draw pass. There is no longer any
    /// per-row work here, and no room-count ceiling to warn about.
    pub fn set_rooms(&mut self, cx: &mut Cx, epoch: u64, rooms: Vec<RoomSummary>) {
        // The account these lists belong to. A subscription whose
        // initial snapshot was produced for the previous login can
        // still be sitting in the queue -- nothing drains it on logout
        // -- so it is dropped here rather than shown under the new
        // account. See `Tagged` in `matrix_worker.rs`.
        if epoch != self.session_epoch {
            return;
        }
        self.rooms = rooms;
        self.after_list_changed(cx);
        self.redraw(cx);
    }

    /// The Direct tab's half of `set_rooms`, called from
    /// `App::handle_signal` after draining
    /// `matrix_worker::drain_direct_rooms()` -- a snapshot that was
    /// already arriving and being thrown away (`let _ =
    /// drain_direct_rooms();`) before this tab existed, which is why
    /// nothing on the worker side had to change for it.
    pub fn set_direct_rooms(&mut self, cx: &mut Cx, epoch: u64, rooms: Vec<RoomSummary>) {
        // The account these lists belong to. A subscription whose
        // initial snapshot was produced for the previous login can
        // still be sitting in the queue -- nothing drains it on logout
        // -- so it is dropped here rather than shown under the new
        // account. See `Tagged` in `matrix_worker.rs`.
        if epoch != self.session_epoch {
            return;
        }
        self.direct_rooms = rooms;
        self.after_list_changed(cx);
        // Unconditional, including while the Home tab is showing: the
        // Direct tab's own row count is what `PortalList` will ask for
        // the moment it is selected, and a redraw of an unchanged pane
        // is cheap.
        self.redraw(cx);
    }

    /// The rail's space-list half of `set_rooms`, called from
    /// `App::handle_signal` after draining
    /// `matrix_worker::drain_spaces()` -- a snapshot that was already
    /// arriving and being thrown away (`let _ = drain_spaces();`)
    /// before the old Spaces tab existed, exactly like the Direct
    /// tab's was. Converts to room rows here, once, rather than at
    /// every draw -- see `spaces`' doc comment for why the rail wants
    /// that shape and what keeps the rows out of `open_room`.
    pub fn set_spaces(&mut self, cx: &mut Cx, epoch: u64, spaces: Vec<SpaceSummary>) {
        // The account these lists belong to. A subscription whose
        // initial snapshot was produced for the previous login can
        // still be sitting in the queue -- nothing drains it on logout
        // -- so it is dropped here rather than shown under the new
        // account. See `Tagged` in `matrix_worker.rs`.
        if epoch != self.session_epoch {
            return;
        }
        self.spaces = spaces
            .into_iter()
            .map(|space| RoomSummary {
                room_id: space.room_id,
                display_name: space.display_name,
                // A space has no topic (SpaceSummary carries none), so
                // there is nothing to look up: `None` is the honest
                // answer, not a forgotten fetch.
                topic: None,
            })
            .collect();
        // The rail list is the one this snapshot feeds, so its scroll
        // position has to be clamped when the count shrinks. Guarded
        // like `reset`, and harmless when it hasn't changed.
        self.view
            .portal_list(id!(panes.rail.spaces_list))
            .set_first_id(0);
        self.after_list_changed(cx);
        // Unconditional: the rail draws the space list on every pass,
        // regardless of which lobby view is showing.
        self.redraw(cx);
    }

    /// Adopts the worker's current session epoch, called once per
    /// signal before any queue is drained.
    ///
    /// This, not `set_session`, is what makes the epoch checks safe.
    /// `Cx::post_action` and `SignalToUI` have no ordering relative to
    /// each other -- the trap `accept_generation`'s doc comment is
    /// built around -- so a subscription snapshot can be drained in a
    /// signal that runs *before* `LoginAction::Success` is handled. If
    /// the screen only learned its epoch from that action, the first
    /// room-list snapshot would be dropped and never re-sent: these
    /// subscriptions push again only when something changes, so the
    /// room list would stay empty for the whole session.
    ///
    /// Adopting the worker's own counter cannot accept a stale payload
    /// instead: the bump happens in `install_client`/`shutdown_client`
    /// *before* any payload of the new epoch exists, so anything left
    /// over from an earlier login always carries a lower number than
    /// the one adopted here.
    pub fn sync_session_epoch(&mut self, epoch: u64) {
        self.session_epoch = epoch;
    }

    /// Records the account identity supplied by `LoginAction::Success`:
    /// the MXID for the settings panel, and the worker's session epoch,
    /// which every tagged answer from here on is matched against.
    /// Separate from the display-name fetch because the two arrive on
    /// different paths: the MXID with the session at login, the name as
    /// a later `AccountAction`. Clearing the previous name here is what
    /// keeps one account's name from showing under the next one's ID.
    pub fn set_session(&mut self, cx: &mut Cx, epoch: u64, user_id: String) {
        self.session_epoch = epoch;
        self.user_id = user_id;
        self.account_display_name = None;
        self.sync_settings_panel(cx);
        self.redraw(cx);
    }

    /// Applies the one-shot `FetchAccountDisplayName` answer. A `None`
    /// or a blank name is a valid answer and both fall back to the
    /// MXID -- see `account_display_name`'s doc comment.
    fn set_account_display_name(&mut self, cx: &mut Cx, name: Option<String>) {
        self.account_display_name = name;
        self.sync_settings_panel(cx);
        self.redraw(cx);
    }

    /// Brings the settings panel and the rail's account avatar in step
    /// with the two identity fields. One place because the panel's name
    /// label and both avatars' initial and colour all derive from the
    /// same choice of "display name if usable, otherwise the MXID", and
    /// they must not disagree while a fetch is in flight.
    fn sync_settings_panel(&self, cx: &mut Cx) {
        let name = self
            .account_display_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.user_id);
        self.view
            .label(id!(settings_modal
                .settings_dialog
                .settings_content
                .account_page
                .settings_name))
            .set_text(cx, name);
        self.view
            .label(id!(settings_modal
                .settings_dialog
                .settings_content
                .account_page
                .settings_user_id))
            .set_text(cx, &self.user_id);
        self.view
            .label(id!(settings_modal
                .settings_dialog
                .settings_content
                .account_page
                .settings_avatar
                .initial))
            .set_text(cx, &crate::theme::initials(name));
        self.view
            .widget(id!(settings_modal
                .settings_dialog
                .settings_content
                .account_page
                .settings_avatar))
            .apply_over(
                cx,
                live! {
                    draw_bg: { color: (crate::theme::avatar_color(&self.user_id)) }
                },
            );
        // The rail's account circle is the same construction, from the
        // same identity: it must not disagree with the panel's avatar.
        self.view
            .label(id!(panes.rail.user_avatar.body.avatar.initial))
            .set_text(cx, &crate::theme::initials(name));
        self.view
            .widget(id!(panes.rail.user_avatar.body.avatar))
            .apply_over(
                cx,
                live! {
                    draw_bg: { color: (crate::theme::avatar_color(&self.user_id)) }
                },
            );
    }

    /// Selects row `index` of the rail's space list: records the space,
    /// switches the lobby to its rooms, empties that list as a loading
    /// cue (the fetch takes real round trips -- see
    /// `space_fetch_pending`), and asks the worker for the child rooms,
    /// which arrive later as a `SpaceRoomsAction` in `handle_actions`.
    /// This is the old Spaces tab's code path, now driven from a rail
    /// circle instead of a lobby row.
    fn select_space(&mut self, cx: &mut Cx, index: usize) {
        let Some(space) = self.spaces.get(index) else {
            return;
        };
        // Cloned out before the `&mut self` work below, which would
        // otherwise keep the list borrowed -- same shape as
        // `open_room`'s. Reconstructed as the `SpaceSummary` the row
        // came in as: `selected_space` stores the honest type even
        // though the list itself is kept as room rows (see `spaces`'
        // doc comment).
        let (room_id, display_name) = (space.room_id.clone(), space.display_name.clone());
        self.selected_space = Some(SpaceSummary {
            room_id: room_id.clone(),
            display_name,
        });
        self.tab = LobbyTab::Space;
        self.space_rooms.clear();
        self.space_fetch_pending = true;
        // Everything a rail tab switch would do: header, markers,
        // hover, list visibility and the room list's scroll reset.
        self.apply_tab_state(cx);
        matrix_worker::submit_async_request(MatrixRequest::FetchSpaceRooms { space_id: room_id });
        self.redraw(cx);
    }

    /// Applies the one-shot answer to `FetchSpaceRooms`, posted as a
    /// `SpaceRoomsAction` -- a request/response pair, not a
    /// subscription, which is why this arrives as a posted action
    /// while the room/DM/space *snapshot* lists all arrive as drained
    /// queues. `Err` goes to the same error line a failed open uses;
    /// the list stays empty behind it.
    ///
    /// The action carries the login and the space it was fetched for,
    /// and this applies it only when both still match the selection, so
    /// an older space's rooms can no longer appear under a newer
    /// space's title.
    fn set_space_rooms(
        &mut self,
        cx: &mut Cx,
        epoch: u64,
        space_id: &str,
        result: &Result<Vec<RoomSummary>, String>,
    ) {
        if epoch != self.session_epoch
            || self
                .selected_space
                .as_ref()
                .map(|space| space.room_id.as_str())
                != Some(space_id)
        {
            return;
        }
        self.space_fetch_pending = false;
        match result {
            Ok(rooms) => self.space_rooms = rooms.clone(),
            Err(error) => self.set_lobby_error(cx, error),
        }
        self.after_list_changed(cx);
        self.redraw(cx);
    }

    /// Applies a `RoomMembersAction::Fetched` snapshot to the drawer.
    ///
    /// The action carries the room it was fetched for, and this is the
    /// whole staleness guard: if the user has opened another room since
    /// the request went out, the snapshot describes a room that is no
    /// longer on screen and is dropped. Unlike `SpaceRoomsAction` --
    /// which has no ID to compare and shipped with exactly this bug --
    /// there is nothing to be clever about here.
    ///
    /// Splits the snapshot into the design's two buckets, `Admins`
    /// (`is_admin`, already power-level 50+ worker-side) before the
    /// rest, and precomputes the entry rows so the draw pass is a plain
    /// index lookup.
    fn set_members(&mut self, cx: &mut Cx, room_id: &str, members: &[RoomMemberSummary]) {
        if self.open_room_id.as_deref() != Some(room_id) {
            return;
        }
        self.members_pending = false;
        self.members_error = None;
        self.hovered_member = None;

        let (admins, regular): (Vec<&RoomMemberSummary>, Vec<&RoomMemberSummary>) =
            members.iter().partition(|member| member.is_admin);

        self.members.clear();
        if !admins.is_empty() {
            self.members.push(MemberEntry::Header {
                admins: true,
                count: admins.len(),
            });
            self.members
                .extend(admins.into_iter().cloned().map(MemberEntry::Member));
        }
        if !regular.is_empty() {
            self.members.push(MemberEntry::Header {
                admins: false,
                count: regular.len(),
            });
            self.members
                .extend(regular.into_iter().cloned().map(MemberEntry::Member));
        }

        self.sync_members_drawer(cx);
        self.redraw(cx);
    }

    /// The `Failed` half of the same one-shot fetch. Same staleness
    /// rule as `set_members`; the message goes to the drawer's own error
    /// row so it can't be mistaken for, or hidden by, the timeline's
    /// state. Clearing the rows is intentional: they belonged to an
    /// attempt that failed, not to the room.
    fn set_members_error(&mut self, cx: &mut Cx, room_id: &str, error: &str) {
        if self.open_room_id.as_deref() != Some(room_id) {
            return;
        }
        self.members_pending = false;
        self.members_error = Some(error.to_owned());
        self.members.clear();
        self.hovered_member = None;
        self.sync_members_drawer(cx);
        self.redraw(cx);
    }

    /// Brings the drawer's visibility and its two status lines in step
    /// with `open_room_id`, `members_pending`, `members_error` and the
    /// user's own toggle (`members_user_wanted`). One place, because
    /// "no room -> hidden" and "loading vs empty vs failed" must never
    /// disagree with the list that is about to be drawn. Called on
    /// open, on both fetch outcomes, on the members-button toggle and
    /// on `reset`.
    ///
    fn sync_members_drawer(&self, cx: &mut Cx) {
        let show = members_drawer_shown(self.open_room_id.is_some(), self.prefs.members_open);
        self.view
            .view(id!(panes.members_drawer))
            .set_visible(cx, show);
        self.view.view(id!(members_sep)).set_visible(cx, show);
        if !show {
            return;
        }

        let error = self.members_error.as_deref().unwrap_or("");
        self.view
            .label(id!(panes
                .members_drawer
                .members_error_row
                .members_error_label))
            .set_text(cx, error);
        // The row, not the label: see `members_error_row`'s DSL.
        self.view
            .view(id!(panes.members_drawer.members_error_row))
            .set_visible(cx, !error.is_empty());

        // An error line and "no members" would both be true for a failed
        // empty fetch; the error is the higher-priority fact and the
        // status line stays empty rather than contradicting it.
        let status = if !error.is_empty() {
            String::new()
        } else if self.members_pending {
            tr("members.loading")
        } else if self.members.is_empty() {
            tr("members.empty")
        } else {
            String::new()
        };
        self.view
            .label(id!(panes
                .members_drawer
                .members_empty_row
                .members_empty_label))
            .set_text(cx, &status);
        self.view
            .view(id!(panes.members_drawer.members_empty_row))
            .set_visible(cx, !status.is_empty());
    }

    /// Sets the open room's name and optional topic. One place because
    /// the two lines and the topic wrapper's visibility have to move
    /// together: `None` must remove the second line entirely rather
    /// than leave an empty label reserving its line box (`Label` has no
    /// `visible`, and `height: Fit` still fits the line). The wrapper
    /// is the row the DSL hides -- see `room_topic_row`.
    fn sync_room_header(&self, cx: &mut Cx, name: &str, topic: Option<&str>) {
        // A blank topic is as absent as `None`; keeping it would show
        // the empty second line this helper exists to prevent.
        let topic = topic.filter(|topic| !topic.trim().is_empty());
        self.view
            .widget(id!(panes.room_view.room_header.room_title))
            .set_text(cx, name);
        self.view
            .widget(id!(panes.room_view.room_header.room_topic_row.room_topic))
            .set_text(cx, topic.unwrap_or_default());
        self.view
            .view(id!(panes.room_view.room_header.room_topic_row))
            .set_visible(cx, topic.is_some());
    }

    /// Shows the header avatar and control cluster for the room `open_room`
    /// just opened, and shapes the composer placeholder to it. The
    /// avatar is two widgets rather than one with a hidden child (see
    /// `room_avatar_holder`'s DSL): a DM gets the other user's initial
    /// on their `colorMXID` colour — hashed from the room ID, which is
    /// stable for the conversation, the same role the MXID plays in the
    /// mockup — and a room gets the `#` sigil on the secondary
    /// container. The colour is applied from Rust because the DSL
    /// cannot hash an ID.
    fn show_room_avatar(&self, cx: &mut Cx, is_dm: bool, name: &str, room_id: &str) {
        self.view
            .view(id!(panes.room_view.room_header.room_avatar_holder))
            .set_visible(cx, true);
        self.view
            .view(id!(panes.room_view.room_header.room_actions))
            .set_visible(cx, true);
        if is_dm {
            self.view
                .view(id!(panes
                    .room_view
                    .room_header
                    .room_avatar_holder
                    .room_avatar_hash))
                .set_visible(cx, false);
            let dm_avatar = self
                .view
                .widget(id!(room_view.room_header.room_avatar_holder.room_avatar_dm));
            dm_avatar.set_visible(cx, true);
            dm_avatar.apply_over(
                cx,
                live! {
                    draw_bg: { color: (crate::theme::avatar_color(room_id)) }
                },
            );
            self.view
                .label(id!(room_view
                    .room_header
                    .room_avatar_holder
                    .room_avatar_dm
                    .room_avatar_dm_initial))
                .set_text(cx, &crate::theme::initials(name));
        } else {
            self.view
                .view(id!(panes
                    .room_view
                    .room_header
                    .room_avatar_holder
                    .room_avatar_hash))
                .set_visible(cx, true);
            self.view
                .view(id!(panes
                    .room_view
                    .room_header
                    .room_avatar_holder
                    .room_avatar_dm))
                .set_visible(cx, false);
        }
        self.sync_composer_hint(cx);
    }

    /// Hides the header avatar and control cluster and returns the
    /// composer to its no-room state. The counterpart of
    /// `show_room_avatar` for `reset`: between accounts none of it may
    /// stay mounted, and the placeholder must not keep the previous
    /// room's name.
    fn hide_room_furniture(&self, cx: &mut Cx) {
        self.view
            .view(id!(panes.room_view.room_header.room_avatar_holder))
            .set_visible(cx, false);
        self.view
            .view(id!(panes.room_view.room_header.room_actions))
            .set_visible(cx, false);
        self.view
            .text_input(id!(panes.room_view.composer.message_input))
            .set_empty_text(cx, tr("composer.message"));
    }

    /// Retitles the lobby header to match the current view. One place,
    /// because the title is derived from two facts (`tab` and, on the
    /// Space view, `selected_space`) and every path that touches either
    /// -- tab switches, space selection, `reset` -- would otherwise
    /// have to remember it.
    fn sync_lobby_header(&self, cx: &mut Cx) {
        // The mockup's own titles (`design/script.js`'s `selectTab`):
        // the Home view is "Home", not "Rooms" -- "Rooms" is the
        // category heading *inside* it.
        let title = match self.tab {
            LobbyTab::Home => tr("lobby.home"),
            LobbyTab::Direct => tr("lobby.direct"),
            LobbyTab::Space => self
                .selected_space
                .as_ref()
                .map_or_else(|| tr("lobby.home"), |space| space.display_name.clone()),
        };
        self.view
            .label(id!(panes.lobby.lobby_header.lobby_title))
            .set_text(cx, &title);

        // The selected space's round avatar sits against the header, but
        // only on the Space view and only while a space is actually
        // selected. It is colour-matched to the rail's space circle: the
        // same `theme::avatar_color`/`initials` calls, so the two can
        // never disagree. Every other view hides it.
        let space_avatar = if let LobbyTab::Space = self.tab {
            self.selected_space.as_ref()
        } else {
            None
        };
        if let Some(space) = space_avatar {
            self.view
                .view(id!(panes.lobby.lobby_header.lobby_space_avatar))
                .set_visible(cx, true);
            self.view
                .label(id!(panes
                    .lobby
                    .lobby_header
                    .lobby_space_avatar
                    .lobby_space_initial))
                .set_text(cx, &crate::theme::initials(&space.display_name));
            self.view
                .widget(id!(panes.lobby.lobby_header.lobby_space_avatar))
                .apply_over(
                    cx,
                    live! {
                        draw_bg: { color: (crate::theme::avatar_color(&space.room_id)) }
                    },
                );
        } else {
            self.view
                .view(id!(panes.lobby.lobby_header.lobby_space_avatar))
                .set_visible(cx, false);
        }
    }

    /// Everything that has to follow a change to *which rows the lobby
    /// shows* -- a new snapshot for any view, a tab switch, or selecting
    /// a space. One place, because both halves are easy to forget on
    /// one of the call sites and silent when forgotten.
    ///
    /// 1. Drops a hover index that no longer addresses a row. A
    ///    shorter list can leave it pointing past the end (a room left
    ///    while the pointer sat on it; a tab switched to a shorter
    ///    list), which would otherwise highlight whatever room later
    ///    landed at that index.
    /// 2. Shows or hides the empty-state line.
    fn after_list_changed(&mut self, cx: &mut Cx) {
        let len = self.visible_rooms().len();
        if self.hovered_room.is_some_and(|index| index >= len) {
            self.hovered_room = None;
        }
        self.hovered_member = None;
        // Worded per view: "no rooms" and "no direct messages" are
        // different facts, and on the Direct view the second one is the
        // ordinary case rather than a sign anything went wrong. A
        // selected space has two of its own -- rooms still being fetched
        // vs an empty space (`space_fetch_pending`, so the wait doesn't
        // read as "this space is empty").
        let text = match (len, self.tab, self.space_fetch_pending) {
            (0, LobbyTab::Home, _) => tr("lobby.empty_home"),
            (0, LobbyTab::Direct, _) => tr("lobby.empty_direct"),
            (0, LobbyTab::Space, true) => tr("lobby.loading"),
            (0, LobbyTab::Space, false) => tr("lobby.empty_space"),
            _ => String::new(),
        };
        self.view
            .label(id!(panes.lobby.empty_row.empty_label))
            .set_text(cx, &text);
        // The row, not the label: see `error_row`'s DSL comment.
        self.view
            .view(id!(panes.lobby.empty_row))
            .set_visible(cx, !text.is_empty());
    }

    /// Switches which view the lobby shows. Idempotent, so the
    /// repeated taps a rail invites cost nothing.
    ///
    /// The open room, the timeline and `last_seen_generation` are all
    /// left alone -- see the `tab` field's doc comment. The hover index
    /// is *not*: it addresses the list being replaced.
    fn select_tab(&mut self, cx: &mut Cx, tab: LobbyTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.apply_tab_state(cx);
    }

    /// Everything that follows a change of lobby view, regardless of
    /// how it was made: a rail tab, a space selection or `reset`. One
    /// place so the header, the three fixed markers, the hover index,
    /// the list/settings swap and the list's scroll position cannot
    /// drift apart between those callers.
    fn apply_tab_state(&mut self, cx: &mut Cx) {
        self.hovered_room = None;
        self.hovered_member = None;
        self.after_list_changed(cx);
        self.sync_lobby_header(cx);
        // The selected space's marker is drawn with its own list item;
        // this covers the fixed rail controls.
        self.sync_rail_markers(cx);
        self.sync_lobby_category(cx);
        // A `PortalList` has one scroll position: without this the new
        // view opens scrolled to wherever the old list was left, which
        // past the end of a shorter list is a blank pane. Same
        // reasoning as `reset`'s `set_first_id(0)` calls.
        self.view
            .portal_list(id!(panes.lobby.room_list_holder.room_list))
            .set_first_id(0);
        self.redraw(cx);
    }

    /// Mounts the room category and the list under it to match the
    /// current view: the heading on the two tabs the mockup groups
    /// (Home and a space), the chevron to the collapsed state, and the
    /// list only when there is a list and it is not shut.
    ///
    /// The list's wrapper is what carries `visible`, because
    /// `PortalList` has no such field -- asking the list itself to
    /// hide is silently ignored.
    fn sync_lobby_category(&self, cx: &mut Cx) {
        let grouped = matches!(self.tab, LobbyTab::Home | LobbyTab::Space);
        self.view
            .view(id!(panes.lobby.lobby_category))
            .set_visible(cx, grouped);
        self.view
            .view(id!(panes.lobby.lobby_category.category_chevron_down))
            .set_visible(cx, !self.rooms_collapsed);
        self.view
            .view(id!(panes.lobby.lobby_category.category_chevron_right))
            .set_visible(cx, self.rooms_collapsed);
        let listed = !(grouped && self.rooms_collapsed);
        self.view
            .view(id!(panes.lobby.room_list_holder))
            .set_visible(cx, listed);
    }

    /// Marks Home, Direct or the account avatar as the active view,
    /// the way `design/style.css`'s `.rail-item.is-active` does. The
    /// selected space's marker belongs to its `PortalList` item and is
    /// set in `draw_spaces`.
    fn sync_rail_markers(&self, cx: &mut Cx) {
        self.set_rail_tab_active(
            cx,
            id!(panes.rail.home_tab.marker),
            id!(panes.rail.home_tab.body.circle),
            id!(panes.rail.home_tab.body.circle.icon),
            self.tab == LobbyTab::Home,
        );
        self.set_rail_tab_active(
            cx,
            id!(panes.rail.dm_tab.marker),
            id!(panes.rail.dm_tab.body.circle),
            id!(panes.rail.dm_tab.body.circle.icon),
            self.tab == LobbyTab::Direct,
        );
        // The account avatar carries its own fill, so only its marker
        // answers to the active state.
        self.view
            .widget(id!(panes.rail.user_avatar.marker))
            .apply_over(
                cx,
                live! {
                    draw_bg: { color: (Vec4::from_u32(marker_color(self.settings_open))) }
                },
            );
    }

    /// The mockup's `.rail-item.is-active`, for one icon tab: the bar
    /// at the rail's edge appears, the circle takes the raised fill and
    /// the icon goes to `--primary-main`.
    fn set_rail_tab_active(
        &self,
        cx: &mut Cx,
        marker_path: &[LiveId],
        circle_path: &[LiveId],
        icon_path: &[LiveId],
        active: bool,
    ) {
        let fill = if active {
            crate::theme::COLOR_BG_CONTAINER_HOVER
        } else {
            crate::theme::COLOR_BG_CONTAINER
        };
        let icon = if active {
            crate::theme::COLOR_PRIMARY_MAIN
        } else {
            crate::theme::COLOR_ON_CONTAINER_DIM
        };
        self.view.widget(marker_path).apply_over(
            cx,
            live! {
                draw_bg: { color: (Vec4::from_u32(marker_color(active))) }
            },
        );
        self.view.widget(circle_path).apply_over(
            cx,
            live! {
                draw_bg: { color: (Vec4::from_u32(fill)) }
            },
        );
        self.view.widget(icon_path).apply_over(
            cx,
            live! {
                draw_icon: { color: (Vec4::from_u32(icon)) }
            },
        );
    }

    /// Called from `App::handle_signal` after draining
    /// `matrix_worker::drain_timeline_messages()`. `generation` is
    /// checked against `last_seen_generation` (see `accept_generation`)
    /// before anything is applied -- a snapshot for a room this screen
    /// isn't showing anymore (superseded by a later click, already
    /// resolved) is silently dropped, same staleness rule
    /// `active_room_controller.dart`'s `open()` applied via `_isStale`.
    pub fn set_messages(&mut self, cx: &mut Cx, snapshot: TimelineSnapshot) {
        // Order matters. `accept_generation` *mutates*
        // `last_seen_generation`, so a snapshot belonging to another
        // login or another room has to be rejected before it can
        // advance that shared number on its way out.
        if snapshot.epoch != self.session_epoch {
            return;
        }
        if self.open_room_id.as_deref() != Some(snapshot.room_id.as_str()) {
            return;
        }
        // Known and accepted: a stale snapshot for a *reopened* room
        // (open A, go to B, return to A) passes all three checks, since
        // its room matches and `>=` holds, and renders A's slightly
        // stale list under A's own header until the current snapshot
        // lands. Cosmetic and self-correcting. Closing it means the UI
        // learning the authoritative generation from
        // `RoomOpenAction::Opened`, which changes the ordering argument
        // `accept_generation`'s doc comment rests on -- a follow-up, not
        // this pass.
        if !self.accept_generation(snapshot.generation) {
            return;
        }
        let messages = snapshot.messages;
        let timeline = self.view.portal_list(id!(panes.room_view.timeline));
        // Decided from what was on screen before this snapshot.
        let near_end = self.messages.is_empty()
            || timeline.is_at_end()
            || hidden_below(cx, &timeline, self.messages.len()) <= FOLLOW_ZONE;
        let own_arrived = self.awaiting_own_message
            && newest_from(&messages, &self.user_id) > newest_from(&self.messages, &self.user_id);
        if own_arrived {
            self.awaiting_own_message = false;
        }
        let follow = near_end || own_arrived;
        // Older history can be inserted above; a reader stays on the
        // message they were on, not on its old index.
        let anchor = self
            .messages
            .get(timeline.first_id())
            .filter(|_| !follow)
            .and_then(|old| {
                messages.iter().position(|new| {
                    new.timestamp_ms == old.timestamp_ms && new.sender == old.sender
                })
            });
        // The whole list is in hand here, so this is where "same sender
        // as the message above" and "opens a new local calendar day" are
        // decided. Doing either in `draw_timeline` would mean reaching
        // backwards from an arbitrary item index while the list widget
        // is borrowed.
        let day_starts = compute_day_starts(&messages);
        self.continued = compute_continued(&messages, &day_starts);
        self.starts_new_day = day_starts;
        self.messages = messages;
        if follow && !self.messages.is_empty() {
            follow_newest(&timeline, self.messages.len());
        } else {
            timeline.set_tail_range(false);
            if let Some(anchor) = anchor {
                timeline.set_first_id(anchor);
            }
        }
        self.redraw(cx);
    }

    /// Called by `app_shell.rs`'s `show_login_screen` on logout -- this
    /// widget is never destroyed (no Dart-style `dispose()`), so without
    /// an explicit reset its fields and child-widget contents would
    /// still hold the previous account's room list, open room, and
    /// messages the next time `show_home_screen` makes it visible again.
    /// `last_seen_generation` resets to `0` too: the worker's own
    /// `ROOM_GENERATION` keeps counting up across the logout (it's a
    /// single process-wide counter, not reset by `Logout`), so the next
    /// login's first real `OpenRoom` will mint a generation comfortably
    /// higher than whatever this screen last saw -- `0` here is just "at
    /// least as low as the lowest possible real one", not an assumption
    /// that the worker's counter restarts.
    pub fn reset(&mut self, cx: &mut Cx) {
        self.rooms.clear();
        self.direct_rooms.clear();
        self.spaces.clear();
        self.space_rooms.clear();
        self.selected_space = None;
        self.space_fetch_pending = false;
        self.messages.clear();
        self.continued.clear();
        self.starts_new_day.clear();
        self.open_room_id = None;
        self.members.clear();
        self.members_pending = false;
        self.members_error = None;
        self.awaiting_own_message = false;
        self.open_room_name.clear();
        self.settings_page = SettingsPage::Account;
        self.close_settings(cx);
        // A view preference of the account that just left; the next
        // one opens its lobby expanded.
        self.rooms_collapsed = false;
        self.open_room_is_dm = false;
        self.hovered_room = None;
        self.hovered_member = None;
        self.last_seen_generation = 0;
        // Back to "no session": the worker's first real epoch is `1`, so
        // nothing tagged by the account that just left can match.
        self.session_epoch = 0;
        // Drafts belong to the account that typed them -- clearing the
        // visible composer below is not enough on its own, or the next
        // account inherits them.
        self.drafts.clear();
        self.user_id.clear();
        self.account_display_name = None;
        // Back to Home for the next account, header and rail markers
        // included. Called before the `set_first_id(0)` below, which
        // `select_tab` would otherwise be relied on to do -- and does
        // not, when the screen was already on Home.
        self.select_tab(cx, LobbyTab::Home);
        // Not redundant with the line above: `select_tab` returns
        // early when the tab is already Home, which it usually is at
        // logout -- and the lists were just emptied, so the empty-state
        // line has to be brought up to date either way.
        self.after_list_changed(cx);
        // Same story for the header and the fixed rail markers: when
        // the tab was already Home the early return above skipped both,
        // and the selected space was just cleared, so they have to be
        // brought back in line either way.
        self.sync_lobby_header(cx);
        self.sync_rail_markers(cx);
        // `open_room_id` is already `None`, so this hides the drawer
        // rather than leaving the previous account's members in it.
        self.sync_members_drawer(cx);
        // Same for the settings panel: clears the previous account's
        // name and avatar rather than leaving them mounted behind a
        // hidden view until the next login.
        self.sync_settings_panel(cx);
        // No room selected, so no topic either -- the helper clears
        // both lines and hides the topic row.
        self.sync_room_header(cx, &tr("room.select"), None);
        // The avatar, the control cluster and the room-shaped
        // placeholder belong to the previous account's room; none of
        // them may stay mounted.
        self.hide_room_furniture(cx);
        self.view
            .text_input(id!(panes.room_view.composer.message_input))
            .set_text(cx, "");
        self.set_lobby_error(cx, "");
        // Every list is scrolled back to the top explicitly: the item
        // range shrinking to zero doesn't by itself reset a
        // `PortalList`'s first visible index, so the next account's list
        // would start scrolled to wherever the previous one was left.
        self.view
            .portal_list(id!(panes.rail.spaces_list))
            .set_first_id(0);
        self.view
            .portal_list(id!(panes.lobby.room_list_holder.room_list))
            .set_first_id(0);
        self.view
            .portal_list(id!(panes.room_view.timeline))
            .set_first_id(0);
        self.view
            .portal_list(id!(panes.members_drawer.members_list))
            .set_first_id(0);
        self.redraw(cx);
    }

    /// Shows `text` above the room list, or hides the label when `text`
    /// is empty. Going through one place keeps the text and the
    /// visibility from drifting apart -- an empty but visible label still
    /// takes a full line's height (see `error_label`'s DSL comment).
    fn set_lobby_error(&self, cx: &mut Cx, text: &str) {
        self.view
            .label(id!(panes.lobby.error_row.error_label))
            .set_text(cx, text);
        // The row, not the label: see `error_row`'s DSL comment.
        self.view
            .view(id!(panes.lobby.error_row))
            .set_visible(cx, !text.is_empty());
    }

    /// Opens `index` in the currently visible lobby list (`visible_rooms`,
    /// so a Direct-view index resolves against the DM snapshot and a
    /// Space-view index against that space's rooms): tells the worker,
    /// and clears the timeline as a loading cue.
    ///
    /// Only ever reached from the lobby's room rows. Spaces themselves
    /// live in the rail and go through `select_space`; `OpenRoom` on a
    /// space has no timeline to open or send into.
    fn open_room(&mut self, cx: &mut Cx, index: usize) {
        let Some(room) = self.visible_rooms().get(index) else {
            return;
        };
        // Cloned out before the `&mut self` work below, which would
        // otherwise keep the list borrowed.
        let (room_id, display_name, topic) = (
            room.room_id.clone(),
            room.display_name.clone(),
            room.topic.clone(),
        );
        // A row of the Direct tab is by definition an `m.direct`-flagged
        // room (`RoomFilter::DirectMessages`); every other list excludes
        // them (`RoomFilter::Chats`). The tab the row was clicked in is
        // the only honest source of the fact — `RoomSummary` carries no
        // flag of its own.
        let is_dm = self.tab == LobbyTab::Direct;
        self.open_room_is_dm = is_dm;
        // The draft hand-off, and it has to happen here: `open_room_id`
        // still names the room being *left*, and the line below
        // overwrites it. Read while it is still true, write after.
        let composer = self
            .view
            .text_input(id!(panes.room_view.composer.message_input));
        let composer_text = composer.text();
        let outgoing = self.open_room_id.clone();
        let restored = self
            .drafts
            .switch(outgoing.as_deref(), &room_id, &composer_text);
        // Set in both branches, empty included: leaving the composer
        // untouched for a room with no draft is the defect being fixed.
        composer.set_text(cx, &restored);
        self.open_room_id = Some(room_id.clone());
        self.open_room_name.clone_from(&display_name);
        self.awaiting_own_message = false;
        self.sync_room_header(cx, &display_name, topic.as_deref());
        self.show_room_avatar(cx, is_dm, &display_name, &room_id);
        // Optimistic, ungated clear: purely a view-level "loading" cue
        // for the room that's about to open, not a claim about any
        // particular generation -- `last_seen_generation` is untouched
        // here. The real generation (and the real messages) arrive later
        // via `set_messages`, which *is* gated by it. No request carries
        // a generation anymore -- see `MatrixRequest::OpenRoom`'s doc
        // comment.
        self.messages.clear();
        self.view
            .portal_list(id!(panes.room_view.timeline))
            .set_first_id(0);
        // The drawer follows the open room, not the room list: empty it,
        // mark the fetch pending, and show it now so the "Loading..."
        // line has somewhere to appear. `sync_members_drawer` also
        // re-hides it if this whole path is ever reached with no room.
        self.members.clear();
        self.members_pending = true;
        self.members_error = None;
        self.sync_members_drawer(cx);
        self.view
            .portal_list(id!(panes.members_drawer.members_list))
            .set_first_id(0);
        matrix_worker::submit_async_request(MatrixRequest::OpenRoom {
            room_id: room_id.clone(),
        });
        matrix_worker::submit_async_request(MatrixRequest::FetchRoomMembers { room_id });
        self.redraw(cx);
    }

    /// Sizes the rail's space list to the number of spaces, so the
    /// Explore and Add Space tabs sit directly under the last space the
    /// way the mockup draws them. A `PortalList` that filled the rail
    /// would push both to its foot, and one left at `Fit` cannot be
    /// trusted to measure a virtualised list.
    ///
    /// The height is the spaces' own height while they fit in what the
    /// rail has left, and that remainder once they do not. Only then
    /// does the list scroll, which is the one case the mockup's
    /// `overflow-y: auto` exists for: with two spaces there is nothing
    /// to scroll and no bar may appear. The list's bar shows as soon
    /// as it believes one item is cut off, so an exactly-fitting
    /// height gets [`RAIL_SPACES_SLACK`] on top -- without it two
    /// spaces drew a scroll bar over empty rail.
    ///
    /// Re-applied only when the value changes: `apply_over` is a write
    /// into the live tree, and this runs on every draw pass.
    fn sync_rail_spaces_height(&mut self, cx: &mut Cx, window_height: f64) {
        let content = self.spaces.len() as f64 * crate::theme::RAIL_SPACE_ROW_HEIGHT
            + crate::theme::RAIL_SPACES_SLACK;
        // A short window (or a large scale) must not push the account
        // circle -- the way into settings -- off the bottom.
        let compact = window_height
            < crate::theme::RAIL_FIXED_HEIGHT + 2.0 * crate::theme::RAIL_SPACE_ROW_HEIGHT;
        if compact != self.rail_compact {
            self.rail_compact = compact;
            for path in [
                id!(panes.rail.explore_tab),
                id!(panes.rail.create_space_tab),
                id!(panes.rail.footer_sep),
                id!(panes.rail.feedback_tab),
                id!(panes.rail.search_tab),
                id!(panes.rail.inbox_tab),
            ] {
                self.view.view(path).set_visible(cx, !compact);
            }
        }
        let fixed = if compact {
            crate::theme::RAIL_COMPACT_HEIGHT
        } else {
            crate::theme::RAIL_FIXED_HEIGHT
        };
        let room_left = (window_height - fixed).max(0.0);
        let height = content.min(room_left);
        if (height - self.applied_spaces_height).abs() < f64::EPSILON {
            return;
        }
        self.applied_spaces_height = height;
        // `PortalList` cannot be trusted to decide this for itself. Its
        // `view_window` is `visible_items.max(4) - 3`
        // (`portal_list.rs`), so a list showing two of two items
        // computes a window of one, concludes it is scrolled, and
        // draws a bar over empty rail — at *any* height, unless the
        // list is tall enough for three phantom rows beyond its
        // contents. The bar is therefore sized here: zero while
        // everything fits, the widget default once it genuinely does
        // not.
        self.view
            .portal_list(id!(panes.rail.spaces_list))
            .apply_over(cx, live! { height: (height) });
    }

    /// Hides each list's scroll bar while its contents fit.
    ///
    /// `PortalList` cannot be trusted to decide this for itself, and
    /// this is the second time that has cost something. Its
    /// `view_window` is `visible_items.max(4) - 3`
    /// (`makepad-widgets-1.0.0/src/portal_list.rs`), so a list showing
    /// two of two items computes a window of one and a `total_views` of
    /// two -- it concludes it is showing half its contents and draws a
    /// bar over the empty half. That is the stray half-length bar
    /// reported on 2026-12-16 in rooms with few messages, and it was
    /// already known for the rail's space list, where it had been
    /// patched from the list's own content height. One rule for all
    /// four lists now, and it asks the widget instead of recomputing
    /// what it knows:
    ///
    /// `further_items_bellow_exist()` is `!(at_end ||
    /// not_filling_viewport)` -- exactly "there is something below the
    /// fold". It is false for a list that fits, which is the case the
    /// bar must not appear in. A list that has been scrolled down keeps
    /// its bar (`first_id() > 0`) so the bar cannot vanish under the
    /// pointer mid-scroll.
    ///
    /// Reads the state the *previous* pass left, which is why the
    /// comparison against the applied value matters: without it this
    /// would write into the live tree on every draw.
    fn sync_list_scroll_bars(&mut self, cx: &mut Cx) {
        // Four separate statements rather than a loop over paths:
        // `id!` expands to a fixed-size array, so paths of different
        // depths have different types and cannot share one slice.
        let lists = [
            self.view.portal_list(id!(panes.rail.spaces_list)),
            self.view
                .portal_list(id!(panes.lobby.room_list_holder.room_list)),
            self.view.portal_list(id!(panes.room_view.timeline)),
            self.view
                .portal_list(id!(panes.members_drawer.members_list)),
        ];
        for (index, list) in lists.into_iter().enumerate() {
            let needed = list.further_items_bellow_exist() || list.first_id() > 0;
            let bar_size: f64 = if needed { 10.0 } else { 0.0 };
            if self.applied_bar_sizes[index] == Some(bar_size) {
                continue;
            }
            self.applied_bar_sizes[index] = Some(bar_size);
            list.apply_over(cx, live! { scroll_bar: { bar_size: (bar_size) } });
        }
    }

    /// Places the Soon tip on the `side` of the control at `rect` and
    /// mounts it. The side is chosen per control so the tip never covers
    /// the thing it annotates: field- and header-adjacent controls put
    /// it above or below, everything else keeps the rail's beside spot.
    fn show_soon_tip(&self, cx: &mut Cx, rect: Rect, side: TipSide) {
        let DVec2 { x, y } = soon_tip_pos(rect, side, self.window_width);
        let tip = self.view.view(id!(soon_tip));
        tip.apply_over(
            cx,
            live! {
                abs_pos: (DVec2 { x, y })
            },
        );
        tip.set_visible(cx, true);
    }

    /// Applies the mockup's `.icon-btn:hover` to one icon button: the
    /// fill appears and the icon goes from dim to full strength while
    /// the pointer is over it. Returns whether anything changed, so the
    /// caller redraws once for all of them rather than once each.
    ///
    /// Only the buttons that actually do something get this. The inert
    /// ones (search, pins, call, room menu, attach) keep a faint icon
    /// and no reaction, which is what marks them as not-yet-live.
    ///
    /// The colours come from `theme`'s Rust mirrors rather than the DSL
    /// tokens of the same name, because a hover colour is chosen per
    /// event and Makepad cannot read a DSL constant from Rust. The
    /// `View` carries the state, not the `Icon`: an `Icon` reports no
    /// input at all, the same trap the tap handlers below work around.
    fn hover_icon_btn(
        &self,
        cx: &mut Cx,
        actions: &Actions,
        button_path: &[LiveId],
        icon_path: &[LiveId],
    ) -> bool {
        let button = self.view.view(button_path);
        let (fill, icon) = if button.finger_hover_in(actions).is_some() {
            (
                crate::theme::COLOR_SURFACE_CONTAINER_HOVER,
                crate::theme::COLOR_ON_CONTAINER,
            )
        } else if button.finger_hover_out(actions).is_some() {
            (
                crate::theme::COLOR_SURFACE_CONTAINER,
                crate::theme::COLOR_ON_CONTAINER_DIM,
            )
        } else {
            return false;
        };
        button.apply_over(
            cx,
            live! {
                draw_bg: { color: (Vec4::from_u32(fill)) }
            },
        );
        self.view.widget(icon_path).apply_over(
            cx,
            live! {
                draw_icon: { color: (Vec4::from_u32(icon)) }
            },
        );
        true
    }
}

/// Narrowest timeline that still has room for every header control.
const ROOMY_HEADER_WIDTH: f64 = 440.0;

/// Whether `hint` fits on the composer's one line beside its three
/// buttons, judged by an average glyph width at its font size.
fn fits_composer(hint: &str, timeline_width: f64) -> bool {
    const GLYPH: f64 = 8.5;
    const FURNITURE: f64 = 190.0;
    hint.chars().count() as f64 * GLYPH <= timeline_width - FURNITURE
}

/// The first of `full` and `short` that fits the composer, else nothing.
fn composer_hint(full: String, short: String, timeline_width: f64) -> String {
    [full, short]
        .into_iter()
        .find(|hint| fits_composer(hint, timeline_width))
        .unwrap_or_default()
}

/// Hidden height under the viewport, about one message, within which a
/// reader still counts as being at the newest one.
const FOLLOW_ZONE: f64 = 64.0;

/// Roughly one row, for messages too far down to have been drawn.
const UNDRAWN_ROW_HEIGHT: f64 = 24.0;

/// How far the newest of `len` messages ends below the timeline's lower
/// edge, as of the last draw.
fn hidden_below(cx: &Cx, list: &PortalListRef, len: usize) -> f64 {
    let viewport = list.area().rect(cx);
    for index in (len.saturating_sub(4)..len).rev() {
        let Some((_, item)) = list.get_item(index) else {
            continue;
        };
        let row = item.area().rect(cx);
        if row.size.y <= 0.0 {
            continue;
        }
        let drawn = row.pos.y + row.size.y - viewport.pos.y - viewport.size.y;
        return drawn + (len - 1 - index) as f64 * UNDRAWN_ROW_HEIGHT;
    }
    f64::INFINITY
}

/// Puts the newest of `len` messages at the bottom of the timeline.
fn follow_newest(list: &PortalListRef, len: usize) {
    list.set_tail_range(true);
    list.set_first_id_and_scroll(len.saturating_sub(1), 0.0);
}

/// The newest timestamp among `sender`'s messages.
fn newest_from(messages: &[TimelineMessage], sender: &str) -> Option<u64> {
    messages
        .iter()
        .filter(|message| message.sender == sender)
        .map(|message| message.timestamp_ms)
        .max()
}

/// The text of a message row. The one line the client writes itself -- a
/// message it could not decrypt -- is translated here.
fn message_text(message: &TimelineMessage) -> String {
    match message.undecryptable {
        None => message.body.clone(),
        Some("utd.message") => tr("utd.message"),
        Some(reason) => trf("utd.with_reason", &[("reason", &tr(reason))]),
    }
}

/// A click that ended on the view it started on, not a drag.
fn tapped(view: &ViewRef, actions: &Actions) -> bool {
    view.finger_up(actions)
        .is_some_and(|finger| finger.was_tap() && finger.is_over)
}

/// Marks a settings row as the current one.
fn highlight_nav(cx: &mut Cx, row: &WidgetRef, active: bool) {
    let (fill, text) = if active {
        (
            crate::theme::COLOR_BG_CONTAINER_ACTIVE,
            crate::theme::COLOR_ON_CONTAINER,
        )
    } else {
        (
            crate::theme::COLOR_BG_CONTAINER,
            crate::theme::COLOR_ON_CONTAINER_DIM,
        )
    };
    row.apply_over(cx, live! { draw_bg: { color: (Vec4::from_u32(fill)) } });
    row.label(id!(nav_label))
        .apply_over(cx, live! { draw_text: { color: (Vec4::from_u32(text)) } });
}

/// The rail's active-tab bar: `--primary-main` when the tab is the
/// one showing, and fully transparent otherwise. Transparent rather
/// than hidden, so the bar keeps its 4px of the row and the circle
/// beside it never shifts.
fn marker_color(active: bool) -> u32 {
    if active {
        crate::theme::COLOR_PRIMARY_MAIN
    } else {
        crate::theme::COLOR_TRANSPARENT
    }
}

impl WidgetMatchEvent for HomeScreen {
    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions, _scope: &mut Scope) {
        // Hover first, and before any of the tap handlers below: those
        // return early once they have claimed the frame, and a button
        // whose pointer-enter was swallowed that way would keep its
        // fill after the pointer left.
        let mut hovered = false;
        hovered |= self.hover_icon_btn(
            cx,
            actions,
            id!(panes.room_view.room_header.room_actions.members_btn),
            id!(panes
                .room_view
                .room_header
                .room_actions
                .members_btn
                .members_icon),
        );
        hovered |= self.hover_icon_btn(
            cx,
            actions,
            id!(panes.room_view.composer.emoji_btn),
            id!(panes.room_view.composer.emoji_btn.emoji_icon),
        );
        hovered |= self.hover_icon_btn(
            cx,
            actions,
            id!(panes.room_view.composer.send_btn),
            id!(panes.room_view.composer.send_btn.send_icon),
        );
        if hovered {
            self.redraw(cx);
        }

        // The settings panel's logout is now the only one: the lobby
        // header's copy went with the rail pass, since Settings is
        // reached from the rail's account avatar.
        if self
            .view
            .button(id!(settings_modal
                .settings_dialog
                .settings_nav
                .settings_logout))
            .clicked(actions)
        {
            matrix_worker::submit_async_request(MatrixRequest::Logout);
            return;
        }

        // Rail navigation. `finger_up` on the tab `View`, not a
        // `clicked` on a button and not anything on the `Icon` inside
        // it -- see `RailTab`'s DSL comment: `Icon` reports nothing.
        // `was_tap()` guards the same thing it does for room rows, a
        // press that turned into a drag.
        for (tab, path) in [
            (LobbyTab::Home, id!(panes.rail.home_tab)),
            (LobbyTab::Direct, id!(panes.rail.dm_tab)),
        ] {
            if let Some(finger_up) = self.view.view(path).finger_up(actions)
                && finger_up.was_tap()
                && finger_up.is_over
            {
                self.select_tab(cx, tab);
                return;
            }
        }

        // The rail's account avatar opens the settings dialog, over
        // whatever the lobby is showing.
        if tapped(&self.view.view(id!(panes.rail.user_avatar)), actions) {
            self.open_settings(cx);
            return;
        }

        // Closing it: the ✕, or anything `Modal` itself counts as a
        // dismissal -- Escape, or a click on the scrim.
        if self.settings_open {
            let closed = self.view.modal(id!(settings_modal)).dismissed(actions)
                || tapped(
                    &self.view.view(id!(settings_content
                        .settings_content_head
                        .settings_close_btn)),
                    actions,
                );
            if closed {
                self.close_settings(cx);
                return;
            }
            if self.handle_settings_actions(cx, actions) {
                return;
            }
        }

        // Every control that is drawn but has no surface behind it
        // yet. Hovering one raises the Soon tip; nothing else about
        // them responds, which is the point.
        // Each control's side follows how it sits in the layout: the
        // attach button hangs off the field and tips above it, the four
        // header actions sit under a line and tip below, and the rail
        // and settings nav keep the rail's beside position.
        let inert: [(&[LiveId], TipSide); 12] = [
            (id!(panes.rail.explore_tab), TipSide::Beside),
            (id!(panes.rail.create_space_tab), TipSide::Beside),
            (id!(panes.rail.feedback_tab), TipSide::Beside),
            (id!(panes.rail.search_tab), TipSide::Beside),
            (id!(panes.rail.inbox_tab), TipSide::Beside),
            (
                id!(panes.room_view.room_header.room_actions.header_search_btn),
                TipSide::Below,
            ),
            (
                id!(panes.room_view.room_header.room_actions.header_pin_btn),
                TipSide::Below,
            ),
            (
                id!(panes.room_view.room_header.room_actions.header_call_btn),
                TipSide::Below,
            ),
            (
                id!(panes.room_view.room_header.room_actions.room_menu_btn),
                TipSide::Below,
            ),
            (id!(panes.room_view.composer.attach_btn), TipSide::Above),
            (
                id!(settings_modal
                    .settings_dialog
                    .settings_nav
                    .nav_notifications),
                TipSide::Beside,
            ),
            (
                id!(settings_modal.settings_dialog.settings_nav.nav_voice),
                TipSide::Beside,
            ),
        ];
        for (path, side) in inert {
            let control = self.view.view(path);
            if let Some(hover) = control.finger_hover_in(actions) {
                self.show_soon_tip(cx, hover.rect, side);
                self.redraw(cx);
            }
            if control.finger_hover_out(actions).is_some() {
                self.view.view(id!(soon_tip)).set_visible(cx, false);
                self.redraw(cx);
            }
        }

        // The lobby's category heading folds its room list away, the
        // mockup's `.lobby-cat-btn`. Before the room rows below, which
        // are gone from the tree while it is shut.
        if let Some(finger_up) = self
            .view
            .view(id!(panes.lobby.lobby_category))
            .finger_up(actions)
            && finger_up.was_tap()
            && finger_up.is_over
        {
            self.rooms_collapsed = !self.rooms_collapsed;
            // The pointer cannot be over a row that is no longer
            // mounted, and a stale index would highlight whatever row
            // reappears there when the group is opened again.
            self.hovered_room = None;
            self.hovered_member = None;
            self.sync_lobby_category(cx);
            self.redraw(cx);
            return;
        }

        // The People column opens and shuts from these two controls only.
        if tapped(
            &self
                .view
                .view(id!(panes.room_view.room_header.room_actions.members_btn)),
            actions,
        ) {
            self.set_members_open(cx, !self.prefs.members_open);
            return;
        }
        if tapped(
            &self
                .view
                .view(id!(panes.members_drawer.members_header.members_close_btn)),
            actions,
        ) {
            self.set_members_open(cx, false);
            return;
        }

        // Member rows are not clickable, but they recolour on hover by
        // repainting their background, not by swapping in a hover
        // template (a template swap would create a NEW widget and lose
        // the HoverOut on exit). The row polled is the drawer's own
        // list. Like the room rows below, only a hover change triggers
        // a redraw.
        let mut member_hover_changed = false;
        for (index, item) in self
            .view
            .portal_list(id!(panes.members_drawer.members_list))
            .items_with_actions(actions)
        {
            let row = item.as_view();
            if row.finger_hover_in(actions).is_some() && self.hovered_member != Some(index) {
                self.hovered_member = Some(index);
                member_hover_changed = true;
            }
            if row.finger_hover_out(actions).is_some() && self.hovered_member == Some(index) {
                self.hovered_member = None;
                member_hover_changed = true;
            }
        }
        if member_hover_changed {
            self.redraw(cx);
        }

        // Space circles. These are rows of the rail's own list, so the
        // tapped index is resolved by that list's accessor inside
        // `select_space`, never against the lobby's visible list.
        let mut clicked_space = None;
        for (index, item) in self
            .view
            .portal_list(id!(panes.rail.spaces_list))
            .items_with_actions(actions)
        {
            let row = item.as_view();
            if let Some(finger_up) = row.finger_up(actions)
                && finger_up.was_tap()
                && finger_up.is_over
            {
                clicked_space = Some(index);
            }
        }
        if let Some(index) = clicked_space {
            self.select_space(cx, index);
            return;
        }

        // Room rows report through the list that owns them, so the
        // clicked/hovered row is found by asking it which of its items
        // produced actions this frame, rather than by polling every row.
        let mut clicked = None;
        let mut hover_changed = false;
        for (index, item) in self
            .view
            .portal_list(id!(panes.lobby.room_list_holder.room_list))
            .items_with_actions(actions)
        {
            let row = item.as_view();

            // `was_tap()` and `is_over` together are what keep a
            // drag-scroll from counting as a click: a `PortalList` is
            // scrolled by dragging, which ends in a `FingerUp` on
            // whichever row the pointer happened to be over.
            if let Some(finger_up) = row.finger_up(actions)
                && finger_up.was_tap()
                && finger_up.is_over
            {
                clicked = Some(index);
            }

            // Hover recolours the row's background (see `hovered_room`),
            // never swaps in a hover template — a template swap would
            // create a NEW widget and lose the HoverOut on exit.
            if row.finger_hover_in(actions).is_some() && self.hovered_room != Some(index) {
                self.hovered_room = Some(index);
                hover_changed = true;
            }
            if row.finger_hover_out(actions).is_some() && self.hovered_room == Some(index) {
                self.hovered_room = None;
                hover_changed = true;
            }
        }
        if let Some(index) = clicked {
            // Lobby rows are always rooms now; spaces live in the rail
            // and take the `select_space` path above.
            self.open_room(cx, index);
        } else if hover_changed {
            // Only when nothing was opened: `open_room` already
            // redraws, and the hover template is picked in the same
            // draw pass either way.
            self.redraw(cx);
        }

        // The composer's two live controls. Emoji appends the
        // mockup's own insert (`design/script.js`'s `emojiBtn` puts a
        // 🙂 into the box); send submits, alongside the input's own
        // Return key. Both are `View`s with a cursor, tapped like the
        // rail tabs — an `Icon` reports no input at all.
        let message_input = self
            .view
            .text_input(id!(panes.room_view.composer.message_input));
        if let Some(finger_up) = self
            .view
            .view(id!(panes.room_view.composer.emoji_btn))
            .finger_up(actions)
            && finger_up.was_tap()
            && finger_up.is_over
        {
            let text = message_input.text();
            message_input.set_text(cx, &format!("{text}🙂"));
            return;
        }
        let send_tapped = self
            .view
            .view(id!(panes.room_view.composer.send_btn))
            .finger_up(actions)
            .is_some_and(|finger_up| finger_up.was_tap() && finger_up.is_over);
        let submitted = send_tapped || message_input.returned(actions).is_some();
        if submitted {
            let body = message_input.text();
            if !body.is_empty()
                && let Some(room_id) = self.open_room_id.clone()
            {
                // The id travels out with the request and comes back on
                // the answer, so the composer can tell this send's
                // answer from an older one's when two identical bodies
                // are in flight.
                let send_id = self.drafts.mint_send(&room_id);
                matrix_worker::submit_async_request(MatrixRequest::SendText {
                    room_id,
                    body,
                    send_id,
                });
                // Sending always brings the reader to their message.
                self.awaiting_own_message = true;
                if !self.messages.is_empty() {
                    let timeline = self.view.portal_list(id!(panes.room_view.timeline));
                    follow_newest(&timeline, self.messages.len());
                    self.redraw(cx);
                }
            }
        }

        for action in actions {
            // The answer to the settings view's `FetchAccountDisplayName`.
            // `None` is a real answer, so it is stored as such and the
            // panel falls back to the MXID rather than treating it as
            // "still loading".
            if let Some(AccountAction::DisplayName { epoch, name }) =
                action.downcast_ref::<AccountAction>()
            {
                // Tagged with the login it was fetched for: an answer
                // for the account that has just logged out never
                // reaches the next account's settings panel.
                if *epoch == self.session_epoch {
                    self.set_account_display_name(cx, name.clone());
                }
            }

            // The answer to the selected space's `FetchSpaceRooms`. See
            // `set_space_rooms` for what it can and cannot promise.
            if let Some(space_rooms) = action.downcast_ref::<SpaceRoomsAction>() {
                self.set_space_rooms(
                    cx,
                    space_rooms.epoch,
                    &space_rooms.space_id,
                    &space_rooms.result,
                );
            }

            // The answer to `open_room`'s `FetchRoomMembers`. Unlike the
            // spaces action this one carries the room it answers for,
            // which `set_members`/`set_members_error` use to drop a
            // snapshot that arrives after another room was opened.
            if let Some(room_members) = action.downcast_ref::<RoomMembersAction>() {
                match room_members {
                    RoomMembersAction::Fetched { room_id, members } => {
                        self.set_members(cx, room_id, members);
                    }
                    RoomMembersAction::Failed { room_id, error } => {
                        self.set_members_error(cx, room_id, error);
                    }
                }
            }

            if let Some(send) = action.downcast_ref::<SendTextAction>() {
                match send {
                    // Only clear the composer once the send actually
                    // went out -- mirrors `_HomeScreenState._sendMessage`
                    // only calling `_messageController.clear()` when
                    // `_activeRoom.send(...)` returned `true`. The
                    // answer's own room, body and send id decide
                    // *whether* there is anything to clear: see
                    // `Drafts::sent`.
                    SendTextAction::Sent {
                        room_id,
                        body,
                        send_id,
                    } => {
                        let composer = self
                            .view
                            .text_input(id!(panes.room_view.composer.message_input));
                        let open_text = (self.open_room_id.as_deref() == Some(room_id.as_str()))
                            .then(|| composer.text());
                        if self
                            .drafts
                            .sent(room_id, body, *send_id, open_text.as_deref())
                        {
                            composer.set_text(cx, "");
                        }
                    }
                    // A failure touches neither the composer nor the
                    // draft map: the text has to stay recoverable. The
                    // room and the send id go to the log rather than to
                    // the error line, which has no room for them --
                    // without them a failure says nothing about which
                    // of several in-flight sends it answers.
                    SendTextAction::Failed {
                        room_id,
                        error,
                        send_id,
                    } => {
                        tracing::warn!(%room_id, send_id, %error, "a send failed");
                        self.awaiting_own_message = false;
                        self.set_lobby_error(cx, error);
                    }
                }
            }

            if let Some(room_open) = action.downcast_ref::<RoomOpenAction>() {
                match room_open {
                    RoomOpenAction::Opened { generation, .. } => {
                        self.accept_generation(*generation);
                    }
                    RoomOpenAction::Failed {
                        generation, error, ..
                    } => {
                        if self.accept_generation(*generation) {
                            self.set_lobby_error(cx, error);
                        }
                    }
                }
            }

            // Posted by `matrix_worker` on logout, same as a failed
            // startup restore. `app_shell.rs`'s `show_login_screen`
            // calls `reset` explicitly on this same action (that's the
            // required call site per the lifecycle pass); handling it
            // here too is belt-and-suspenders, not a second source of
            // truth -- both ultimately call the same `reset`.
            if action.downcast_ref::<NotLoggedIn>().is_some() {
                self.reset(cx);
            }
        }
    }
}

/// Formats `timestamp_ms` (`origin_server_ts`) as the mockup's 24-hour
/// local `HH:MM`.
///
/// Every conversion step is fallible, and a failure deliberately renders
/// as an empty string: a missing time is a cosmetic gap, whereas a panic
/// would take the draw pass with it and the Unix epoch would put a wrong
/// fact on screen. `u64` is narrowed first because `origin_server_ts` is
/// unsigned while chrono's millisecond constructor is signed.
fn format_timestamp(timestamp_ms: u64) -> String {
    i64::try_from(timestamp_ms)
        .ok()
        .and_then(DateTime::<Utc>::from_timestamp_millis)
        .map(|utc| utc.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Sets the sender/time header and the letter avatar shared by
/// `MessageRow` and `MessageRowDayHeader` (both now carry a
/// `gutter.avatar`). Every assignment here must run on *every* call —
/// never conditionally — because the `PortalList` reuses rows
/// (`reuse_items: true`), so a skipped set would leak the previous
/// sender's initials or colour into a recycled row. The per-sender
/// colour has to be applied from Rust: it's chosen by hashing the user
/// ID (`theme::avatar_color`), which the DSL can't express.
fn set_message_header(cx: &mut Cx2d, row: &WidgetRef, message: &TimelineMessage) {
    let name = crate::theme::sender_name(message.sender_display_name.as_deref(), &message.sender);
    let sender = row.label(id!(header.sender));
    sender.set_text(cx, &name);
    sender.apply_over(
        cx,
        live! {
            draw_text: { color: (crate::theme::avatar_color(&message.sender)) }
        },
    );
    row.label(id!(avatar.initial))
        .set_text(cx, &crate::theme::initials(&name));
    row.widget(id!(avatar)).apply_over(
        cx,
        live! {
            draw_bg: { color: (crate::theme::avatar_color(&message.sender)) }
        },
    );
    row.label(id!(header.time))
        .set_text(cx, &format_timestamp(message.timestamp_ms));
}

/// The longest gap, in milliseconds, between two messages from one
/// sender that still renders the second as a bare continuation of the
/// first. A longer pause starts a new group with its own avatar, name
/// and time, so messages sent at different times are not shown under
/// the first one's timestamp.
const CONTINUATION_GAP_MS: u64 = 30_000;

/// True where the message at that index continues the group above it:
/// same sender, at most `CONTINUATION_GAP_MS` after the previous
/// message, and not the opener of a new day -- a day opener needs the
/// full row because it carries the day header.
fn compute_continued(messages: &[TimelineMessage], day_starts: &[bool]) -> Vec<bool> {
    messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let Some(previous) = index.checked_sub(1).map(|i| &messages[i]) else {
                return false;
            };
            let starts_new_day = day_starts.get(index).copied().unwrap_or(false);
            // `abs_diff`: out-of-order timestamps are possible (server
            // clocks), and must not underflow into a huge gap or wrap to
            // a small one.
            let close_in_time =
                message.timestamp_ms.abs_diff(previous.timestamp_ms) <= CONTINUATION_GAP_MS;
            previous.sender == message.sender && close_in_time && !starts_new_day
        })
        .collect()
}

/// The local calendar date of `timestamp_ms`, or `None` when the value
/// is not a representable instant. Narrowing comes first because
/// `origin_server_ts` is unsigned while chrono's constructor is signed;
/// every step is fallible on purpose (see `format_timestamp`).
fn local_date(timestamp_ms: u64) -> Option<NaiveDate> {
    i64::try_from(timestamp_ms)
        .ok()
        .and_then(DateTime::<Utc>::from_timestamp_millis)
        .map(|utc| utc.with_timezone(&Local).date_naive())
}

/// True where the message at that index opens a new local calendar day.
/// The first message always opens one. A message whose timestamp cannot
/// be converted neither opens a day nor replaces the last known date, so
/// one bad value can't split the day around it.
fn compute_day_starts(messages: &[TimelineMessage]) -> Vec<bool> {
    let mut starts = Vec::with_capacity(messages.len());
    let mut previous_date: Option<NaiveDate> = None;
    for (index, message) in messages.iter().enumerate() {
        let date = local_date(message.timestamp_ms);
        let opens_day =
            index == 0 || (date.is_some() && previous_date.is_some() && date != previous_date);
        starts.push(opens_day);
        if date.is_some() {
            previous_date = date;
        }
    }
    starts
}

/// The divider caption for a message: today, yesterday, or a
/// day-and-month date, with the year only when it differs from the current
/// one. Compared by local date, not UTC.
fn format_day_label(timestamp_ms: u64) -> String {
    format_day_label_at(i18n::current_code(), timestamp_ms, &Local::now())
}

/// Testable half of `format_day_label`: the language and `now` are passed
/// in.
///
/// An unconvertible timestamp renders as an empty string, matching
/// `format_timestamp`: a blank divider is a cosmetic gap, whereas a
/// panic would take the draw pass with it and the epoch would put a
/// wrong date on screen.
fn format_day_label_at(language: &str, timestamp_ms: u64, now: &DateTime<Local>) -> String {
    let Some(date) = local_date(timestamp_ms) else {
        return String::new();
    };
    let today = now.date_naive();
    if date == today {
        return i18n::trf_in(language, "date.today", &[]);
    }
    if Some(date) == today.pred_opt() {
        return i18n::trf_in(language, "date.yesterday", &[]);
    }
    let month = i18n::trf_in(language, &format!("month.{}", date.month()), &[]);
    let key = if date.year() == today.year() {
        "date.day_month"
    } else {
        "date.day_month_year"
    };
    i18n::trf_in(
        language,
        key,
        &[
            ("day", &date.day().to_string()),
            ("month", &month),
            ("year", &date.year().to_string()),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Wheel steps ----------------------------------------------------

    #[test]
    fn a_wheel_notch_up_at_the_top_does_not_push_the_list_down() {
        // The rail case: two spaces, nothing scrolled, notch up.
        assert_eq!(steady_wheel_scroll(0, 0.0, false), 0.0);
        // Part-way into the first item, a notch up stops at the top.
        assert_eq!(steady_wheel_scroll(0, -20.0, false), 0.0);
        // Further down the list the step is unclamped.
        assert_eq!(steady_wheel_scroll(3, -10.0, false), -10.0 + WHEEL_STEP);
        assert_eq!(steady_wheel_scroll(0, 0.0, true), -WHEEL_STEP);
    }

    // --- Timeline grouping --------------------------------------------

    fn timeline_message(sender: &str, timestamp_ms: u64) -> TimelineMessage {
        TimelineMessage {
            undecryptable: None,
            sender: sender.to_owned(),
            sender_display_name: None,
            body: String::new(),
            timestamp_ms,
        }
    }

    #[test]
    fn a_pause_longer_than_thirty_seconds_starts_a_new_group() {
        let base = 1_700_000_000_000;
        let messages = [
            timeline_message("@a:x", base),
            // 30 s exactly: still the same group.
            timeline_message("@a:x", base + 30_000),
            // 30.001 s after the previous one: a new group.
            timeline_message("@a:x", base + 60_001),
            // Another sender right away: a new group regardless.
            timeline_message("@b:x", base + 60_002),
        ];
        let day_starts = [true, false, false, false];
        assert_eq!(
            compute_continued(&messages, &day_starts),
            [false, true, false, false]
        );
    }

    #[test]
    fn a_day_opener_is_never_a_continuation() {
        let messages = [
            timeline_message("@a:x", 1_000),
            timeline_message("@a:x", 2_000),
        ];
        assert_eq!(compute_continued(&messages, &[true, true]), [false, false]);
    }

    // --- Drafts: the per-room composer memory ------------------------
    //
    // All of these exercise `Drafts` directly, which is why it is a
    // plain struct: the composer itself needs a `Cx` and a window, and
    // none of these rules do.

    #[test]
    fn a_draft_is_kept_per_room_and_restored_on_return() {
        let mut drafts = Drafts::default();
        // Nothing open yet, then A is opened: no draft to restore.
        assert_eq!(drafts.switch(None, "!a", ""), "");
        // Type in A, click B: B's composer comes up empty.
        assert_eq!(drafts.switch(Some("!a"), "!b", "for a"), "");
        // Back to A: the text is there.
        assert_eq!(drafts.switch(Some("!b"), "!a", ""), "for a");
    }

    #[test]
    fn an_emptied_draft_does_not_come_back() {
        let mut drafts = Drafts::default();
        drafts.switch(Some("!a"), "!b", "for a");
        // Return to A and clear it by hand, then leave again.
        assert_eq!(drafts.switch(Some("!b"), "!a", ""), "for a");
        assert_eq!(drafts.switch(Some("!a"), "!b", ""), "");
        assert_eq!(drafts.switch(Some("!b"), "!a", ""), "");
    }

    #[test]
    fn reopening_the_same_room_leaves_its_draft_alone() {
        let mut drafts = Drafts::default();
        assert_eq!(
            drafts.switch(Some("!a"), "!a", "half a sentence"),
            "half a sentence"
        );
    }

    #[test]
    fn logout_drops_every_draft_but_keeps_the_send_ids_climbing() {
        let mut drafts = Drafts::default();
        drafts.switch(Some("!a"), "!b", "for a");
        let before = drafts.mint_send("!b");
        drafts.clear();
        assert_eq!(drafts.switch(None, "!a", ""), "");
        // The next account's first send id is still above the last one
        // the previous account minted, so an answer from before the
        // logout can never match.
        assert!(drafts.mint_send("!b") > before);
    }

    #[test]
    fn a_send_completing_in_another_room_leaves_the_open_draft_alone() {
        let mut drafts = Drafts::default();
        // Send from A, then switch to B and type there.
        let send_id = drafts.mint_send("!a");
        assert_eq!(drafts.switch(Some("!a"), "!b", "sent from a"), "");
        // A's answer arrives while B is open: `None` because the room
        // that answered is not the open one.
        assert!(!drafts.sent("!a", "sent from a", send_id, None));
        // A's stored draft was exactly what went out, so it is gone --
        // and B's own draft is untouched.
        assert_eq!(drafts.switch(Some("!b"), "!a", "for b"), "");
        assert_eq!(drafts.switch(Some("!a"), "!b", ""), "for b");
    }

    #[test]
    fn text_typed_after_enter_survives_the_answer() {
        let mut drafts = Drafts::default();
        let send_id = drafts.mint_send("!a");
        // The composer no longer holds what was sent.
        assert!(!drafts.sent("!a", "first", send_id, Some("first and more")));
    }

    #[test]
    fn an_answer_to_the_newest_send_clears_the_composer() {
        let mut drafts = Drafts::default();
        let send_id = drafts.mint_send("!a");
        assert!(drafts.sent("!a", "first", send_id, Some("first")));
    }

    #[test]
    fn an_older_identical_send_clears_nothing() {
        let mut drafts = Drafts::default();
        // Send `ok`, type `ok` again, send that too.
        let first = drafts.mint_send("!a");
        let second = drafts.mint_send("!a");
        // The first answer arrives while the composer holds the second
        // `ok`: identical bodies, but it is not the newest send.
        assert!(!drafts.sent("!a", "ok", first, Some("ok")));
        // So when the second send fails, the text is still there to
        // retry -- and the newest answer is the one that may clear it.
        assert!(drafts.sent("!a", "ok", second, Some("ok")));
    }

    #[test]
    fn unrenderable_timestamp_is_empty_not_the_epoch() {
        assert_eq!(format_timestamp(u64::MAX), "");
        assert_eq!(format_timestamp(i64::MAX as u64), "");
    }

    #[test]
    fn renderable_timestamp_is_hh_mm() {
        let text = format_timestamp(0);
        assert_eq!(text.len(), 5);
        assert_eq!(text.as_bytes()[2], b':');
    }

    /// Local noon on a date, so converting it back through UTC can't
    /// land on a different calendar day regardless of the test machine's
    /// timezone.
    fn local_noon(year: i32, month: u32, day: u32) -> DateTime<Local> {
        use chrono::TimeZone;
        Local
            .with_ymd_and_hms(year, month, day, 12, 0, 0)
            .single()
            .expect("local noon should be unambiguous")
    }

    fn timestamp_of(local: DateTime<Local>) -> u64 {
        u64::try_from(local.timestamp_millis()).expect("timestamp should fit u64")
    }

    #[test]
    fn day_label_says_today_and_yesterday() {
        let now = local_noon(2026, 12, 10);
        assert_eq!(
            format_day_label_at("ru", timestamp_of(local_noon(2026, 12, 10)), &now),
            "Сегодня"
        );
        assert_eq!(
            format_day_label_at("ru", timestamp_of(local_noon(2026, 12, 9)), &now),
            "Вчера"
        );
    }

    #[test]
    fn day_label_without_year_for_same_year() {
        let now = local_noon(2026, 12, 10);
        assert_eq!(
            format_day_label_at("ru", timestamp_of(local_noon(2026, 12, 8)), &now),
            "8 декабря"
        );
        assert_eq!(
            format_day_label_at("ru", timestamp_of(local_noon(2026, 7, 1)), &now),
            "1 июля"
        );
    }

    #[test]
    fn day_label_adds_year_outside_the_current_year() {
        let now = local_noon(2026, 12, 10);
        assert_eq!(
            format_day_label_at("ru", timestamp_of(local_noon(2025, 12, 8)), &now),
            "8 декабря 2025"
        );
        assert_eq!(
            format_day_label_at("ru", timestamp_of(local_noon(2027, 1, 3)), &now),
            "3 января 2027"
        );
    }

    #[test]
    fn unrenderable_day_label_is_empty_not_the_epoch() {
        assert_eq!(format_day_label(u64::MAX), "");
    }

    #[test]
    fn a_wide_window_gives_every_pane_its_chosen_width() {
        let layout = pane_layout(1600.0, Some(300.0), Some(280.0));
        assert_eq!(layout.lobby_width, 300.0);
        assert_eq!(layout.members_width, 280.0);
        assert_eq!(layout.timeline_width, 1600.0 - 66.0 - 3.0 - 580.0);
    }

    #[test]
    fn shut_panes_leave_their_room_to_the_timeline() {
        let layout = pane_layout(1024.0, None, None);
        assert_eq!(layout.lobby_width, 0.0);
        assert_eq!(layout.members_width, 0.0);
        assert_eq!(layout.timeline_width, 1024.0 - 66.0 - 1.0);
    }

    #[test]
    fn no_pane_ever_leaves_the_window() {
        for width in 100..2000 {
            let width = f64::from(width);
            for (lobby, members) in [
                (Some(520.0), Some(480.0)),
                (Some(290.0), None),
                (None, Some(266.0)),
            ] {
                let layout = pane_layout(width, lobby, members);
                let used = 66.0 + layout.lobby_width + layout.members_width + layout.timeline_width;
                assert!(used <= width || layout.timeline_width == 0.0, "{width}");
                assert!(layout.members_width <= (width - 67.0).max(0.0), "{width}");
                assert_eq!(
                    layout.members_width > 0.0,
                    members.is_some() && width > 68.0
                );
            }
        }
    }

    #[test]
    fn a_tight_window_shrinks_people_then_rooms_then_drops_rooms() {
        let layout = pane_layout(900.0, Some(290.0), Some(266.0));
        assert_eq!(layout.members_width, MEMBERS_MIN_WIDTH);
        assert_eq!(layout.lobby_width, 900.0 - 66.0 - 3.0 - 200.0 - 360.0);
        // 1024px at x2.00.
        let layout = pane_layout(512.0, Some(290.0), Some(266.0));
        assert_eq!(layout.lobby_width, 0.0);
        assert_eq!(layout.members_width, MEMBERS_MIN_WIDTH);
        assert_eq!(layout.timeline_width, 512.0 - 66.0 - 2.0 - 200.0);
    }

    #[test]
    fn a_composer_hint_that_does_not_fit_is_left_out() {
        let hint = |width| composer_hint("Message #a-long-room".into(), "Message".into(), width);
        assert_eq!(hint(600.0), "Message #a-long-room");
        assert_eq!(hint(300.0), "Message");
        assert_eq!(hint(244.0), "");
    }

    #[test]
    fn dragging_the_room_list_below_its_minimum_shuts_it() {
        // Shut below 110px; held at the minimum from there up to it.
        assert_eq!(dragged_lobby_width(176.0, 1600.0, 0.0), None);
        assert_eq!(
            dragged_lobby_width(177.0, 1600.0, 0.0),
            Some(LOBBY_MIN_WIDTH)
        );
        assert_eq!(
            dragged_lobby_width(200.0, 1600.0, 0.0),
            Some(LOBBY_MIN_WIDTH)
        );
        assert_eq!(dragged_lobby_width(367.0, 1600.0, 0.0), Some(300.0));
        assert_eq!(
            dragged_lobby_width(1500.0, 1600.0, 0.0),
            Some(LOBBY_MAX_WIDTH)
        );
    }

    #[test]
    fn every_language_has_a_slot_beside_system() {
        // Strictly fewer: the first slot is System.
        assert!(i18n::languages().count() < LANGUAGE_SLOTS.len());
    }

    #[test]
    fn the_people_column_stops_at_its_minimum() {
        assert_eq!(
            dragged_members_width(1599.0, 1600.0, 290.0),
            MEMBERS_MIN_WIDTH
        );
        assert_eq!(dragged_members_width(1300.0, 1600.0, 290.0), 300.0);
        assert_eq!(dragged_members_width(0.0, 1600.0, 290.0), MEMBERS_MAX_WIDTH);
    }

    #[test]
    fn only_the_users_own_messages_count_as_their_newest() {
        let messages = [timeline_message("@me:x", 1), timeline_message("@you:x", 9)];
        assert_eq!(newest_from(&messages, "@me:x"), Some(1));
        assert_eq!(newest_from(&messages, "@nobody:x"), None);
    }

    #[test]
    fn soon_tip_sides() {
        // A rail-sized control at (100, 500), 36×36, tip ≈44×22.
        let rect = Rect {
            pos: DVec2 { x: 100.0, y: 500.0 },
            size: DVec2 { x: 36.0, y: 36.0 },
        };
        let above = soon_tip_pos(rect, TipSide::Above, 1000.0);
        assert_eq!(above.y, 470.0);
        assert_eq!(above.x, 96.0);
        let below = soon_tip_pos(rect, TipSide::Below, 1000.0);
        assert_eq!(below.y, 544.0);
        let beside = soon_tip_pos(rect, TipSide::Beside, 1000.0);
        assert_eq!(beside.x, 144.0);
        // Above against the right edge clamps to stay inside the window.
        let edge = soon_tip_pos(
            Rect {
                pos: DVec2 { x: 980.0, y: 500.0 },
                size: DVec2 { x: 36.0, y: 36.0 },
            },
            TipSide::Above,
            1000.0,
        );
        assert_eq!(edge.x, 956.0);
    }
}
