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

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};

use crate::matrix_worker::{
    self, AccountAction, MatrixRequest, NotLoggedIn, RoomMemberSummary, RoomMembersAction,
    RoomOpenAction, RoomSummary, SendTextAction, SpaceRoomsAction, SpaceSummary, TimelineMessage,
};
use crate::theme::{
    LOBBY_MIN_WIDTH, LOBBY_WIDTH, MEMBERS_WIDTH, RAIL_WIDTH, TIMELINE_MIN_WIDTH,
};

live_design! {
    use link::widgets::*;
    use link::theme::*;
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
        flow: Right, spacing: 5.0
        align: {y: 0.5}
        // The inset is what makes the hover/selected fills a block
        // inside the pane rather than a full-bleed rectangle. The
        // resting fill matches the pane behind it, so the margin is
        // invisible until a variant changes the colour.
        margin: {left: 8.0, right: 8.0}
        padding: {left: 12.0, right: 12.0, top: 9.0, bottom: 9.0}
        // Load-bearing — see this file's header, point 1.
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: (COLOR_SURFACE_CONTAINER)
            border_radius: (ROOM_ROW_RADIUS)
        }

        // The mockup prefixes the display name with a dim `#`. The
        // glyph is an `Icon` using the mockup's own SVG so it carries
        // that drawing's stroke weight; its colour matches the dim text
        // the old text `#` used. The room name stays real data.
        //
        // An `Icon` has no `visible` field (same trap as `Label`), so
        // the wrapping `View` is what `draw_room_list` hides on the
        // Direct tab: a DM is addressed by a person's name, and a room
        // sigil in front of it would be misleading. Space and Home rows
        // keep it.
        hash_holder = <View> {
            width: Fit, height: Fit
            hash = <Icon> {
                width: Fit, height: Fit
                icon_walk: { width: 15.0, height: Fit }
                draw_icon: {
                    svg_file: dep("crate://self/resources/icons/hash.svg")
                    color: (COLOR_ON_CONTAINER_DIM)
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
    RoomRowHover = <RoomRow> {
        draw_bg: { color: (COLOR_SURFACE_CONTAINER_HOVER) }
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

    // One timeline event. `width: Fill` on both labels is what fixes
    // the message text being clipped at the right window edge: makepad's
    // `Label` already defaults to `wrap: Word` (verified in `label.rs`),
    // so it only ever needed a width to wrap within — the fixed-slot
    // skeleton gave it none.
    //
    // The sender and its time share one line: `sender` fills the row,
    // so the `Fit` time label lands flush right. The time text itself
    // is formatted and set from `draw_timeline` — the DSL cannot turn
    // an epoch into `HH:MM`.
    MessageRow = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 2.0
        padding: {left: 16.0, right: 16.0, top: 6.0, bottom: 6.0}

        header = <View> {
            width: Fill, height: Fit
            flow: Right, spacing: 8.0
            align: {y: 0.5}

            // Colour is assigned per sender from Rust (see
            // `draw_timeline`) — the one genuinely runtime-chosen colour
            // in the app, which is why `theme.rs` keeps the avatar
            // palette on the Rust side too.
            sender = <Label> {
                width: Fill
                draw_text: { text_style: { font_size: 10.0 } }
            }
            time = <Label> {
                width: Fit
                draw_text: {
                    color: (COLOR_ON_CONTAINER_FAINT)
                    text_style: { font_size: 9.0 }
                }
            }
        }
        body = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_ON_CONTAINER)
                text_style: { font_size: 11.0 }
            }
        }
    }

    // A consecutive message from the same sender: the body only, with
    // the same padding as `MessageRow`, so it lines up under the body
    // above it. A separate template rather than hiding `MessageRow`'s
    // header: a `Label` has no `visible` field, and an emptied header
    // would still reserve its line box (this file's header, point 2).
    MessageRowContinuation = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 2.0
        padding: {left: 16.0, right: 16.0, top: 6.0, bottom: 6.0}

        body = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_ON_CONTAINER)
                text_style: { font_size: 11.0 }
            }
        }
    }

    // A message that opens a new calendar day: the same sender/time
    // header and body as `MessageRow`, with the day divider above them.
    // A third template rather than an extra list item, because an extra
    // item would shift every `PortalList` index and the precomputed
    // `continued` flags that were calculated against those indices.
    //
    // The divider is two fixed-height rules either side of the caption,
    // so the text is centred without any layout arithmetic. The caption
    // is never hidden: this template is only used for day openers, which
    // always have a caption (an empty `Label` would still reserve its
    // line box anyway -- see this file's header, point 2).
    MessageRowDayHeader = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 2.0
        padding: {left: 16.0, right: 16.0, top: 6.0, bottom: 6.0}

        day_header = <View> {
            width: Fill, height: Fit
            flow: Right, spacing: 8.0
            align: {y: 0.5}
            padding: {top: 2.0, bottom: 2.0}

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

        header = <View> {
            width: Fill, height: Fit
            flow: Right, spacing: 8.0
            align: {y: 0.5}

            sender = <Label> {
                width: Fill
                draw_text: { text_style: { font_size: 10.0 } }
            }
            time = <Label> {
                width: Fit
                draw_text: {
                    color: (COLOR_ON_CONTAINER_FAINT)
                    text_style: { font_size: 9.0 }
                }
            }
        }
        body = <Label> {
            width: Fill
            draw_text: {
                color: (COLOR_ON_CONTAINER)
                text_style: { font_size: 11.0 }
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
    // `RoundedView`, not `View`: a `View`'s `DrawColor` has no radius, and
    // `border_radius` on it is silently ignored. The avatar's fill is the
    // per-user colour from `theme::avatar_color`, applied from Rust
    // because the DSL can't hash a user ID.
    MemberRow = <View> {
        width: Fill, height: Fit
        flow: Right, spacing: 8.0
        align: {y: 0.5}
        padding: {left: 16.0, right: 16.0, top: 5.0, bottom: 5.0}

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
        flow: Down, spacing: 3.0
        align: {x: 0.5}
        cursor: Hand

        icon = <Icon> {
            icon_walk: { width: 19.0, height: Fit }
            draw_icon: {
                color: (COLOR_ON_CONTAINER)
            }
        }
        marker = <View> {
            visible: false
            width: Fill, height: 2.0
            show_bg: true
            draw_bg: { color: (COLOR_PRIMARY_MAIN) }
        }
    }

    // A circular letter avatar, used both for a space in the rail's
    // middle group and for the signed-in account at its bottom. The fill
    // and initial are per-ID and therefore set from Rust
    // (`theme::avatar_color`/`initials`), since the DSL cannot hash an
    // ID. `marker` is the same 2px underline a selected rail tab uses,
    // so "this space is open" reads the same way as "this tab is open".
    RailAvatar = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 3.0
        align: {x: 0.5}
        cursor: Hand

        avatar = <RoundedView> {
            width: 38.0, height: 38.0
            align: {x: 0.5, y: 0.5}
            draw_bg: {
                border_radius: 9.5
                color: (COLOR_SURFACE_CONTAINER_ACTIVE)
            }

            initial = <Label> {
                draw_text: {
                    color: (COLOR_BG_CONTAINER)
                    text_style: { font_size: 13.0 }
                }
            }
        }
        marker = <View> {
            visible: false
            width: Fill, height: 2.0
            show_bg: true
            draw_bg: { color: (COLOR_PRIMARY_MAIN) }
        }
    }
    pub HomeScreen = {{HomeScreen}} {
        width: Fill, height: Fill
        flow: Right
        show_bg: true
        draw_bg: { color: (COLOR_BG_CONTAINER) }

        // Pane 1 of 3: the rail. `RAIL_WIDTH`/`LOBBY_WIDTH`/
        // `HEADER_HEIGHT` are `design/style.css`'s own `--rail-w`,
        // `--lobby-w` and `--header-h`.
        rail = <View> {
            width: (RAIL_WIDTH), height: Fill
            flow: Down, spacing: 14.0
            padding: {top: 14.0, bottom: 14.0, left: 4.0, right: 4.0}
            show_bg: true
            draw_bg: { color: (COLOR_BG_CONTAINER) }

            // The top group: navigation. There are no text labels --
            // the mockup's rail is icon-only above the space circles.
            // `marker: {visible: true}` here, not in `RailTab`'s own
            // definition: Home is the tab the screen starts on, and
            // `apply_tab_state` keeps the markers in step from then on.
            home_tab = <RailTab> {
                icon = {
                    draw_icon: { svg_file: dep("crate://self/resources/icons/home.svg") }
                }
                marker = { visible: true }
            }
            dm_tab = <RailTab> {
                icon = {
                    draw_icon: { svg_file: dep("crate://self/resources/icons/user.svg") }
                }
            }

            // The middle group is the space list itself. A `PortalList`
            // because the account's space count is only known at runtime.
            // `height: Fill` is also what pins the account avatar below
            // to the rail's bottom edge.
            spaces_list = <PortalList> {
                width: Fill, height: Fill
                reuse_items: true

                // `PortalList` lays items out with a spacing-0 flow of
                // its own, so the gap between circles comes from each
                // item's margin rather than the list's `spacing`.
                space_avatar = <RailAvatar> { margin: {bottom: 14.0} }
            }

            // The bottom group: the signed-in account, opening Settings.
            // Its marker is shown by `sync_rail_markers` while Settings
            // is the active view.
            user_avatar = <RailAvatar> {}
        }

        // Pane 2 of 3: the room list.
        lobby = <View> {
            width: (LOBBY_WIDTH), height: Fill
            flow: Down
            show_bg: true
            draw_bg: { color: (COLOR_SURFACE_CONTAINER) }

            lobby_header = <View> {
                width: Fill, height: (HEADER_HEIGHT)
                flow: Right, spacing: 8.0
                align: {y: 0.5}
                padding: {left: 16.0, right: 10.0}

                // Named so `sync_lobby_header` can retitle it; the
                // pane shows rooms, direct messages, the rail's
                // selected space, or the settings panel, and the header
                // says which. There is no Back button: the rail keeps
                // every space visible, so there is no space list to
                // return to.
                lobby_title = <Label> {
                    width: Fill
                    text: "Rooms"
                    draw_text: {
                        color: (COLOR_ON_CONTAINER)
                        text_style: <THEME_FONT_BOLD> { font_size: 11.0 }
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
                    // Recycles row widgets instead of keeping one per
                    // room forever — the point of using `PortalList` at
                    // all.
                    reuse_items: true

                    room_row = <RoomRow> {}
                    room_row_hover = <RoomRowHover> {}
                    room_row_selected = <RoomRowSelected> {}
                }
            }

            // The settings panel replaces the room list rather than
            // sitting beside it: nothing about an account's own name and
            // ID belongs in a list of rooms, and the pane has one job at
            // a time. Read-only by design -- editing is a later item --
            // so this is the avatar, the two names and the one action
            // (logout), which now lives here alone.
            settings_panel = <View> {
                visible: false
                width: Fill, height: Fill
                flow: Down, spacing: 12.0
                padding: {left: 16.0, right: 16.0, top: 20.0, bottom: 16.0}

                // Same construction as `MemberRow`'s avatar, scaled up:
                // `RoundedView` because `View`'s `DrawColor` has no
                // radius, and the fill comes from `avatar_color` in
                // Rust (the DSL cannot hash a user ID).
                settings_avatar = <RoundedView> {
                    width: 56.0, height: 56.0
                    align: {x: 0.5, y: 0.5}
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
                    width: Fill
                    draw_text: {
                        color: (COLOR_ON_CONTAINER)
                        text_style: <THEME_FONT_BOLD> { font_size: 13.0 }
                    }
                }
                settings_user_id = <Label> {
                    width: Fill
                    draw_text: {
                        color: (COLOR_ON_CONTAINER_DIM)
                        text_style: { font_size: 10.0 }
                    }
                }
                settings_logout = <MxButton> { text: "Log out" }
            }
        }

        // Pane 3 of 3: the open room.
        room_view = <View> {
            width: Fill, height: Fill
            flow: Down

            room_header = <View> {
                width: Fill, height: (HEADER_HEIGHT)
                flow: Down, spacing: 2.0
                align: {y: 0.5}
                padding: {left: 16.0, right: 16.0}

                room_title = <Label> {
                    width: Fill
                    flow: Right
                    text: "Select a room"
                    draw_text: {
                        color: (COLOR_ON_CONTAINER_DIM)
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
                // `flow: Right` on the label turns off word wrap, so a
                // long topic stays on one clipped line instead of
                // wrapping into the timeline below. The label's own
                // `clip_x` keeps it inside the header width.
                room_topic_row = <View> {
                    visible: false
                    width: Fill, height: Fit
                    room_topic = <Label> {
                        width: Fill
                        flow: Right
                        draw_text: {
                            color: (COLOR_ON_CONTAINER_DIM)
                            text_style: { font_size: 10.0 }
                        }
                    }
                }
            }

            timeline = <PortalList> {
                width: Fill, height: Fill
                reuse_items: true
                // Stick to the newest message as the timeline grows,
                // which is what a chat log should do and what the
                // fixed-slot version could not do at all.
                auto_tail: true

                message_row = <MessageRow> {}
                message_row_continuation = <MessageRowContinuation> {}
                message_row_day_header = <MessageRowDayHeader> {}
            }

            composer = <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 8.0
                padding: 10.0
                show_bg: true
                draw_bg: { color: (COLOR_BG_CONTAINER) }

                message_input = <MxTextInput> {
                    width: Fill, height: Fit
                    empty_text: "Message"
                }
                send_button = <MxButtonPrimary> { text: "Send" }
            }
        }

        // Pane 4: the member drawer. Starts hidden and is shown only
        // once a room is open -- with no room there is nothing to list,
        // and the drawer must not read as an empty frame around a
        // hypothetical list. `open_room`/`reset` and the fetch actions
        // drive `sync_members_drawer`.
        members_drawer = <View> {
            visible: false
            width: (MEMBERS_WIDTH), height: Fill
            flow: Down
            show_bg: true
            draw_bg: { color: (COLOR_SURFACE_CONTAINER) }

            members_header = <View> {
                width: Fill, height: (HEADER_HEIGHT)
                align: {y: 0.5}
                padding: {left: 16.0, right: 16.0}

                members_title = <Label> {
                    width: Fill
                    text: "Members"
                    draw_text: {
                        color: (COLOR_ON_CONTAINER)
                        text_style: <THEME_FONT_BOLD> { font_size: 11.0 }
                    }
                }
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

                member_group = <MemberGroupHeader> {}
                member_row = <MemberRow> {}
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
    Settings,
}

/// One item of the members drawer's `PortalList`. Built when a
/// `RoomMembersAction::Fetched` snapshot arrives, so the two-bucket
/// split lives in one place and the draw loop only has to map an index
/// to a precomputed row. A heading carries its uppercase title and the
/// bucket size, because the count is only known after the split (and
/// the draw loop must not re-derive it); the member rows carry the
/// summary they were built from, because the drawer needs its
/// `user_id` for the avatar colour.
enum MemberEntry {
    Header { title: &'static str, count: usize },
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

    /// Whether the window is wide enough to show the member drawer
    /// without squeezing the timeline below `TIMELINE_MIN_WIDTH`.
    /// Recomputed from the live pass size in `draw_walk`; the drawer's
    /// own visibility is `open_room_id.is_some() && members_fit`.
    #[rust]
    members_fit: bool,

    /// The lobby width last applied from `apply_pane_layout`, so the
    /// width is only re-applied when the eviction rules actually change
    /// it rather than on every draw pass. `0.0` before the first draw,
    /// which simply forces that first application.
    #[rust]
    applied_lobby_width: f64,

    /// Index into the *visible* list (`visible_rooms`) of the row the
    /// pointer is currently over, for
    /// picking the `room_row_hover` template. Index rather than room ID
    /// because `PortalList` addresses its items by index, and the two
    /// are only ever compared within a single draw pass.
    #[rust]
    hovered_room: Option<usize>,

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
}

impl Widget for HomeScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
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
        let window_width = cx.current_pass_size().x;
        self.apply_pane_layout(cx, window_width);

        let spaces_list_uid = self.view.portal_list(id!(rail.spaces_list)).widget_uid();
        let room_list_uid = self
            .view
            .portal_list(id!(lobby.room_list_holder.room_list))
            .widget_uid();
        let timeline_uid = self.view.portal_list(id!(room_view.timeline)).widget_uid();
        let members_list_uid = self
            .view
            .portal_list(id!(members_drawer.members_list))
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

/// The three-pane widths after the "members first, then lobby"
/// eviction rules are applied for a given window width.
struct PaneLayout {
    lobby_width: f64,
    members_visible: bool,
}

/// Decides which panes fit at `window_width`, keeping the timeline at
/// or above `TIMELINE_MIN_WIDTH` whenever the window allows it. Order
/// is fixed: the member drawer is dropped before the lobby is squeezed
/// below its default, and the rail never shrinks.
///
/// The threshold is derived from the same tokens the DSL uses, not a
/// literal: the member drawer only stays while the full-width lobby
/// still leaves the timeline its minimum.
fn pane_layout(window_width: f64) -> PaneLayout {
    let members_visible =
        window_width >= RAIL_WIDTH + LOBBY_WIDTH + TIMELINE_MIN_WIDTH + MEMBERS_WIDTH;
    let lobby_width = if members_visible {
        LOBBY_WIDTH
    } else {
        // Only reached once the drawer is gone; shrink the lobby from
        // its default down to its own minimum as the window tightens.
        (window_width - RAIL_WIDTH - TIMELINE_MIN_WIDTH).clamp(LOBBY_MIN_WIDTH, LOBBY_WIDTH)
    };
    PaneLayout {
        lobby_width,
        members_visible,
    }
}

impl HomeScreen {
    /// Applies the pane widths for the current window. Called from
    /// `draw_walk`, so a resize is picked up on the next pass. Only
    /// writes when a value actually changes, because `apply_over`
    /// dirties the widget.
    fn apply_pane_layout(&mut self, cx: &mut Cx, window_width: f64) {
        let layout = pane_layout(window_width);
        if layout.lobby_width != self.applied_lobby_width {
            self.view.view(id!(lobby)).apply_over(
                cx,
                live! { width: (layout.lobby_width) },
            );
            self.applied_lobby_width = layout.lobby_width;
        }
        if layout.members_visible != self.members_fit {
            self.members_fit = layout.members_visible;
            self.sync_members_drawer(cx);
        }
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
            // The panel is not a room list, so there are never any rows
            // to address; returning a real empty slice keeps every
            // index-taking path (draw, hover, open) trivially safe
            // while the list itself is hidden.
            LobbyTab::Settings => &[],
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
            row.label(id!(avatar.initial))
                .set_text(cx, &crate::theme::initials(&space.display_name));
            row.widget(id!(avatar)).apply_over(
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
            row.view(id!(marker)).set_visible(cx, is_selected);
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
            } else if self.hovered_room == Some(index) {
                live_id!(room_row_hover)
            } else {
                live_id!(room_row)
            };
            let row = list.item(cx, index, template);
            // An `Icon` has no `visible`, so the wrapper View carries it
            // -- see `hash_holder`'s DSL comment.
            row.view(id!(hash_holder)).set_visible(cx, show_hash);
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
            row.label(id!(body)).set_text(cx, &message.body);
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
                MemberEntry::Header { title, count } => {
                    let row = list.item(cx, index, live_id!(member_group));
                    row.label(id!(group_label))
                        .set_text(cx, &format!("{title} \u{2014} {count}"));
                    row.draw_all(cx, &mut Scope::empty());
                }
                MemberEntry::Member(member) => {
                    let row = list.item(cx, index, live_id!(member_row));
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
    pub fn set_rooms(&mut self, cx: &mut Cx, rooms: Vec<RoomSummary>) {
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
    pub fn set_direct_rooms(&mut self, cx: &mut Cx, rooms: Vec<RoomSummary>) {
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
    pub fn set_spaces(&mut self, cx: &mut Cx, spaces: Vec<SpaceSummary>) {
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
            .portal_list(id!(rail.spaces_list))
            .set_first_id(0);
        self.after_list_changed(cx);
        // Unconditional: the rail draws the space list on every pass,
        // regardless of which lobby view is showing.
        self.redraw(cx);
    }

    /// Records the account identity supplied by `LoginAction::Success`.
    /// Separate from the display-name fetch because the two arrive on
    /// different paths: the MXID with the session at login, the name as
    /// a later `AccountAction`. Clearing the previous name here is what
    /// keeps one account's name from showing under the next one's ID.
    pub fn set_user_id(&mut self, cx: &mut Cx, user_id: String) {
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
            .label(id!(lobby.settings_panel.settings_name))
            .set_text(cx, name);
        self.view
            .label(id!(lobby.settings_panel.settings_user_id))
            .set_text(cx, &self.user_id);
        self.view
            .label(id!(lobby.settings_panel.settings_avatar.initial))
            .set_text(cx, &crate::theme::initials(name));
        self.view
            .widget(id!(lobby.settings_panel.settings_avatar))
            .apply_over(
                cx,
                live! {
                    draw_bg: { color: (crate::theme::avatar_color(&self.user_id)) }
                },
            );
        // The rail's account circle is the same construction, from the
        // same identity: it must not disagree with the panel's avatar.
        self.view
            .label(id!(rail.user_avatar.avatar.initial))
            .set_text(cx, &crate::theme::initials(name));
        self.view
            .widget(id!(rail.user_avatar.avatar))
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
    /// Known gap, accepted for the alpha: the action carries no space
    /// ID, so it cannot be matched to the request that produced it.
    /// Requests are answered strictly in submission order
    /// (`matrix_worker_task`'s `while let Some(request) = ...recv()`
    /// loop is sequential), but selecting another space before the
    /// first fetch answers can land an older space's rooms under the
    /// newer space's title until the newer fetch answers and replaces
    /// them. Fixing that for real means tagging the response, which is
    /// a worker-side change outside this pass.
    fn set_space_rooms(&mut self, cx: &mut Cx, result: &Result<Vec<RoomSummary>, String>) {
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

        let (admins, regular): (Vec<&RoomMemberSummary>, Vec<&RoomMemberSummary>) =
            members.iter().partition(|member| member.is_admin);

        self.members.clear();
        if !admins.is_empty() {
            self.members.push(MemberEntry::Header {
                title: "ADMINS",
                count: admins.len(),
            });
            self.members
                .extend(admins.into_iter().cloned().map(MemberEntry::Member));
        }
        if !regular.is_empty() {
            self.members.push(MemberEntry::Header {
                title: "MEMBERS",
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
        self.sync_members_drawer(cx);
        self.redraw(cx);
    }

    /// Brings the drawer's visibility and its two status lines in step
    /// with `open_room_id`, `members_pending` and `members_error`. One
    /// place, because "no room -> hidden" and "loading vs empty vs
    /// failed" must never disagree with the list that is about to be
    /// drawn. Called on open, on both fetch outcomes and on `reset`.
    ///
    /// The drawer is also hidden when `members_fit` is false: the width
    /// eviction rule in `apply_pane_layout` drops the pane entirely
    /// before it lets the timeline fall below its minimum.
    fn sync_members_drawer(&self, cx: &mut Cx) {
        let show = self.open_room_id.is_some() && self.members_fit;
        self.view.view(id!(members_drawer)).set_visible(cx, show);
        if !show {
            return;
        }

        let error = self.members_error.as_deref().unwrap_or("");
        self.view
            .label(id!(members_drawer.members_error_row.members_error_label))
            .set_text(cx, error);
        // The row, not the label: see `members_error_row`'s DSL.
        self.view
            .view(id!(members_drawer.members_error_row))
            .set_visible(cx, !error.is_empty());

        // An error line and "no members" would both be true for a failed
        // empty fetch; the error is the higher-priority fact and the
        // status line stays empty rather than contradicting it.
        let status = if !error.is_empty() {
            ""
        } else if self.members_pending {
            "Loading..."
        } else if self.members.is_empty() {
            "No members."
        } else {
            ""
        };
        self.view
            .label(id!(members_drawer.members_empty_row.members_empty_label))
            .set_text(cx, status);
        self.view
            .view(id!(members_drawer.members_empty_row))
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
            .label(id!(room_view.room_header.room_title))
            .set_text(cx, name);
        self.view
            .label(id!(room_view.room_header.room_topic_row.room_topic))
            .set_text(cx, topic.unwrap_or_default());
        self.view
            .view(id!(room_view.room_header.room_topic_row))
            .set_visible(cx, topic.is_some());
    }

    /// Retitles the lobby header to match the current view. One place,
    /// because the title is derived from two facts (`tab` and, on the
    /// Space view, `selected_space`) and every path that touches either
    /// -- tab switches, space selection, `reset` -- would otherwise
    /// have to remember it.
    fn sync_lobby_header(&self, cx: &mut Cx) {
        let title = match self.tab {
            LobbyTab::Home => "Rooms".to_owned(),
            LobbyTab::Direct => "Direct".to_owned(),
            LobbyTab::Space => self
                .selected_space
                .as_ref()
                .map_or_else(|| "Rooms".to_owned(), |space| space.display_name.clone()),
            LobbyTab::Settings => "Settings".to_owned(),
        };
        self.view
            .label(id!(lobby.lobby_header.lobby_title))
            .set_text(cx, &title);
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
        // Worded per view: "no rooms" and "no direct messages" are
        // different facts, and on the Direct view the second one is the
        // ordinary case rather than a sign anything went wrong. A
        // selected space has two of its own -- rooms still being fetched
        // vs an empty space (`space_fetch_pending`, so the wait doesn't
        // read as "this space is empty").
        let text = match (len, self.tab, self.space_fetch_pending) {
            (0, LobbyTab::Home, _) => "No rooms yet.",
            (0, LobbyTab::Direct, _) => "No direct messages yet.",
            (0, LobbyTab::Space, true) => "Loading...",
            (0, LobbyTab::Space, false) => "No rooms in this space yet.",
            _ => "",
        };
        self.view
            .label(id!(lobby.empty_row.empty_label))
            .set_text(cx, text);
        // The row, not the label: see `error_row`'s DSL comment.
        self.view
            .view(id!(lobby.empty_row))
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
        self.after_list_changed(cx);
        self.sync_lobby_header(cx);
        // The underline, not a colour -- see `RailTab`'s DSL comment
        // for why the active state is expressed this way. The selected
        // space's underline is drawn with its own list item; this
        // covers the fixed rail controls.
        self.sync_rail_markers(cx);
        // The panel and the room list occupy the same slot in the
        // pane; exactly one is visible at a time. The list sits in a
        // wrapper because `PortalList` itself has no `visible` field,
        // so asking the list to hide is silently ignored (same trap as
        // `Label`, see this file's header point 2).
        let settings = self.tab == LobbyTab::Settings;
        self.view
            .view(id!(lobby.room_list_holder))
            .set_visible(cx, !settings);
        self.view
            .view(id!(lobby.settings_panel))
            .set_visible(cx, settings);
        if settings {
            // Only on the transition *into* the view: the tap that
            // selects it is the fetch trigger, not every draw pass.
            self.sync_settings_panel(cx);
            matrix_worker::submit_async_request(MatrixRequest::FetchAccountDisplayName);
        }
        // A `PortalList` has one scroll position: without this the new
        // view opens scrolled to wherever the old list was left, which
        // past the end of a shorter list is a blank pane. Same
        // reasoning as `reset`'s `set_first_id(0)` calls.
        self.view
            .portal_list(id!(lobby.room_list_holder.room_list))
            .set_first_id(0);
        self.redraw(cx);
    }

    /// Shows the underline under Home, Direct or the account avatar to
    /// match the active view. The selected space's underline belongs to
    /// its `PortalList` item and is set in `draw_spaces`.
    fn sync_rail_markers(&self, cx: &mut Cx) {
        self.view
            .view(id!(rail.home_tab.marker))
            .set_visible(cx, self.tab == LobbyTab::Home);
        self.view
            .view(id!(rail.dm_tab.marker))
            .set_visible(cx, self.tab == LobbyTab::Direct);
        self.view
            .view(id!(rail.user_avatar.marker))
            .set_visible(cx, self.tab == LobbyTab::Settings);
    }

    /// Called from `App::handle_signal` after draining
    /// `matrix_worker::drain_timeline_messages()`. `generation` is
    /// checked against `last_seen_generation` (see `accept_generation`)
    /// before anything is applied -- a snapshot for a room this screen
    /// isn't showing anymore (superseded by a later click, already
    /// resolved) is silently dropped, same staleness rule
    /// `active_room_controller.dart`'s `open()` applied via `_isStale`.
    pub fn set_messages(&mut self, cx: &mut Cx, generation: u64, messages: Vec<TimelineMessage>) {
        if !self.accept_generation(generation) {
            return;
        }
        // The whole list is in hand here, so this is where "same sender
        // as the message above" and "opens a new local calendar day" are
        // decided. Doing either in `draw_timeline` would mean reaching
        // backwards from an arbitrary item index while the list widget
        // is borrowed.
        let day_starts = compute_day_starts(&messages);
        self.continued.clear();
        self.continued.reserve(messages.len());
        for (index, message) in messages.iter().enumerate() {
            let same_sender = index > 0 && messages[index - 1].sender == message.sender;
            let starts_new_day = day_starts.get(index).copied().unwrap_or(false);
            // A day opener is never a continuation, even if the sender
            // is unchanged: the day header needs the full message row.
            self.continued.push(same_sender && !starts_new_day);
        }
        self.starts_new_day = day_starts;
        self.messages = messages;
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
        self.hovered_room = None;
        self.last_seen_generation = 0;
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
        self.sync_room_header(cx, "Select a room", None);
        self.view
            .text_input(id!(room_view.composer.message_input))
            .set_text(cx, "");
        self.set_lobby_error(cx, "");
        // Every list is scrolled back to the top explicitly: the item
        // range shrinking to zero doesn't by itself reset a
        // `PortalList`'s first visible index, so the next account's list
        // would start scrolled to wherever the previous one was left.
        self.view
            .portal_list(id!(rail.spaces_list))
            .set_first_id(0);
        self.view
            .portal_list(id!(lobby.room_list_holder.room_list))
            .set_first_id(0);
        self.view
            .portal_list(id!(room_view.timeline))
            .set_first_id(0);
        self.view
            .portal_list(id!(members_drawer.members_list))
            .set_first_id(0);
        self.redraw(cx);
    }

    /// Shows `text` above the room list, or hides the label when `text`
    /// is empty. Going through one place keeps the text and the
    /// visibility from drifting apart -- an empty but visible label still
    /// takes a full line's height (see `error_label`'s DSL comment).
    fn set_lobby_error(&self, cx: &mut Cx, text: &str) {
        self.view
            .label(id!(lobby.error_row.error_label))
            .set_text(cx, text);
        // The row, not the label: see `error_row`'s DSL comment.
        self.view
            .view(id!(lobby.error_row))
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
        self.open_room_id = Some(room_id.clone());
        self.sync_room_header(cx, &display_name, topic.as_deref());
        // Optimistic, ungated clear: purely a view-level "loading" cue
        // for the room that's about to open, not a claim about any
        // particular generation -- `last_seen_generation` is untouched
        // here. The real generation (and the real messages) arrive later
        // via `set_messages`, which *is* gated by it. No request carries
        // a generation anymore -- see `MatrixRequest::OpenRoom`'s doc
        // comment.
        self.messages.clear();
        self.view
            .portal_list(id!(room_view.timeline))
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
            .portal_list(id!(members_drawer.members_list))
            .set_first_id(0);
        matrix_worker::submit_async_request(MatrixRequest::OpenRoom {
            room_id: room_id.clone(),
        });
        matrix_worker::submit_async_request(MatrixRequest::FetchRoomMembers { room_id });
        self.redraw(cx);
    }
}

impl WidgetMatchEvent for HomeScreen {
    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions, _scope: &mut Scope) {
        // The settings panel's logout is now the only one: the lobby
        // header's copy went with the rail pass, since Settings is
        // reached from the rail's account avatar.
        if self
            .view
            .button(id!(lobby.settings_panel.settings_logout))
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
            (LobbyTab::Home, id!(rail.home_tab)),
            (LobbyTab::Direct, id!(rail.dm_tab)),
        ] {
            if let Some(finger_up) = self.view.view(path).finger_up(actions)
                && finger_up.was_tap()
                && finger_up.is_over
            {
                self.select_tab(cx, tab);
                return;
            }
        }

        // The rail's account avatar opens Settings, which has no tab of
        // its own any more. Same `View` tap rule as the tabs above.
        if let Some(finger_up) = self.view.view(id!(rail.user_avatar)).finger_up(actions)
            && finger_up.was_tap()
            && finger_up.is_over
        {
            self.select_tab(cx, LobbyTab::Settings);
            return;
        }

        // Space circles. These are rows of the rail's own list, so the
        // tapped index is resolved by that list's accessor inside
        // `select_space`, never against the lobby's visible list.
        let mut clicked_space = None;
        for (index, item) in self
            .view
            .portal_list(id!(rail.spaces_list))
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
            .portal_list(id!(lobby.room_list_holder.room_list))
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

        let message_input = self.view.text_input(id!(room_view.composer.message_input));
        let send_button = self.view.button(id!(room_view.composer.send_button));
        let submitted = send_button.clicked(actions) || message_input.returned(actions).is_some();
        if submitted {
            let body = message_input.text();
            if !body.is_empty() && self.open_room_id.is_some() {
                matrix_worker::submit_async_request(MatrixRequest::SendText { body });
            }
        }

        for action in actions {
            // The answer to the settings view's `FetchAccountDisplayName`.
            // `None` is a real answer, so it is stored as such and the
            // panel falls back to the MXID rather than treating it as
            // "still loading".
            if let Some(AccountAction::DisplayName(name)) = action.downcast_ref::<AccountAction>() {
                self.set_account_display_name(cx, name.clone());
            }

            // The answer to the selected space's `FetchSpaceRooms`. See
            // `set_space_rooms` for what it can and cannot promise.
            if let Some(space_rooms) = action.downcast_ref::<SpaceRoomsAction>() {
                self.set_space_rooms(cx, &space_rooms.0);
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
                    // `_activeRoom.send(...)` returned `true`.
                    SendTextAction::Sent => {
                        self.view
                            .text_input(id!(room_view.composer.message_input))
                            .set_text(cx, "");
                    }
                    SendTextAction::Failed(error) => {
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

/// Sets the sender/time header shared by `MessageRow` and
/// `MessageRowDayHeader`. The per-sender colour has to be applied from
/// Rust: it's chosen by hashing the user ID (`theme::avatar_color`),
/// which the DSL can't express.
fn set_message_header(cx: &mut Cx2d, row: &WidgetRef, message: &TimelineMessage) {
    let sender = row.label(id!(header.sender));
    sender.set_text(
        cx,
        &crate::theme::sender_name(message.sender_display_name.as_deref(), &message.sender),
    );
    sender.apply_over(
        cx,
        live! {
            draw_text: { color: (crate::theme::avatar_color(&message.sender)) }
        },
    );
    row.label(id!(header.time))
        .set_text(cx, &format_timestamp(message.timestamp_ms));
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
        let opens_day = index == 0
            || (date.is_some() && previous_date.is_some() && date != previous_date);
        starts.push(opens_day);
        if date.is_some() {
            previous_date = date;
        }
    }
    starts
}

/// Russian genitive month names, indexed by `month0` (January = 0).
const MONTHS_RU_GENITIVE: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

/// The divider caption for a message: `Сегодня`, `Вчера`, or a
/// day-and-month date in Russian, with the year only when it differs
/// from the current one. Compared by local date, not UTC.
fn format_day_label(timestamp_ms: u64) -> String {
    format_day_label_at(timestamp_ms, &Local::now())
}

/// Testable half of `format_day_label`: `now` is passed in so the
/// today/yesterday/year branches can be pinned without a clock.
///
/// An unconvertible timestamp renders as an empty string, matching
/// `format_timestamp`: a blank divider is a cosmetic gap, whereas a
/// panic would take the draw pass with it and the epoch would put a
/// wrong date on screen.
fn format_day_label_at(timestamp_ms: u64, now: &DateTime<Local>) -> String {
    let Some(date) = local_date(timestamp_ms) else {
        return String::new();
    };
    let today = now.date_naive();
    if date == today {
        return "Сегодня".to_owned();
    }
    if Some(date) == today.pred_opt() {
        return "Вчера".to_owned();
    }
    let month = MONTHS_RU_GENITIVE[date.month0() as usize];
    if date.year() == today.year() {
        format!("{} {}", date.day(), month)
    } else {
        format!("{} {} {}", date.day(), month, date.year())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            format_day_label_at(timestamp_of(local_noon(2026, 12, 10)), &now),
            "Сегодня"
        );
        assert_eq!(
            format_day_label_at(timestamp_of(local_noon(2026, 12, 9)), &now),
            "Вчера"
        );
    }

    #[test]
    fn day_label_without_year_for_same_year() {
        let now = local_noon(2026, 12, 10);
        assert_eq!(
            format_day_label_at(timestamp_of(local_noon(2026, 12, 8)), &now),
            "8 декабря"
        );
        assert_eq!(
            format_day_label_at(timestamp_of(local_noon(2026, 7, 1)), &now),
            "1 июля"
        );
    }

    #[test]
    fn day_label_adds_year_outside_the_current_year() {
        let now = local_noon(2026, 12, 10);
        assert_eq!(
            format_day_label_at(timestamp_of(local_noon(2025, 12, 8)), &now),
            "8 декабря 2025"
        );
        assert_eq!(
            format_day_label_at(timestamp_of(local_noon(2027, 1, 3)), &now),
            "3 января 2027"
        );
    }

    #[test]
    fn unrenderable_day_label_is_empty_not_the_epoch() {
        assert_eq!(format_day_label(u64::MAX), "");
    }

    #[test]
    fn wide_window_keeps_every_pane() {
        for width in [1280.0, 1600.0] {
            let layout = pane_layout(width);
            assert!(layout.members_visible, "members should fit at {width}");
            assert_eq!(layout.lobby_width, LOBBY_WIDTH);
            // Timeline is the remainder and is above its minimum.
            assert!(width - RAIL_WIDTH - layout.lobby_width - MEMBERS_WIDTH >= TIMELINE_MIN_WIDTH);
        }
    }

    #[test]
    fn narrow_window_drops_members_before_lobby() {
        let layout = pane_layout(930.0);
        assert!(!layout.members_visible);
        // Full lobby still leaves the timeline readable at 930px.
        assert_eq!(layout.lobby_width, LOBBY_WIDTH);
        assert!(930.0 - RAIL_WIDTH - layout.lobby_width >= TIMELINE_MIN_WIDTH);
    }

    #[test]
    fn threshold_is_the_sum_of_the_pane_tokens() {
        let threshold = RAIL_WIDTH + LOBBY_WIDTH + TIMELINE_MIN_WIDTH + MEMBERS_WIDTH;
        assert!(pane_layout(threshold).members_visible);
        assert!(!pane_layout(threshold - 1.0).members_visible);
    }

    #[test]
    fn lobby_stops_at_its_own_minimum() {
        let layout = pane_layout(RAIL_WIDTH + LOBBY_MIN_WIDTH + TIMELINE_MIN_WIDTH);
        assert!(!layout.members_visible);
        assert_eq!(layout.lobby_width, LOBBY_MIN_WIDTH);
    }
}
