//! Sketch of the Makepad `HomeScreen`, replacing
//! `flutter/lib/screens/home_screen.dart` plus the room-list/message
//! slice of `active_room_controller.dart`'s job (opening a room, race
//! guard, send). Written against crates.io `makepad-widgets` 1.0.0's
//! real `live_design!`/`#[derive(Live, LiveHook, Widget)]` API, same as
//! `login_screen.rs` -- checked with a real `cargo check` on 2026-12-04.
//!
//! DELIBERATELY NARROWER than the Dart screen, to keep this pass's
//! compile-verified surface honest rather than padded:
//!   - Only the Home tab's room list. `RailNav`'s tabs (Direct/spaces),
//!     `RoomList`'s space-scoped variant, and `MemberDrawer` are not
//!     here yet -- same wiring pattern, just not written. Out of scope
//!     for this pass by explicit instruction, not an oversight.
//!   - The room list and message list are FIXED-SIZE slots (16 rooms,
//!     64 messages) -- Stage 2's job to replace with `PortalList`, not
//!     touched in this pass; `set_rooms`/`set_messages`'s signatures and
//!     `App::handle_signal`'s call sites are the seam that swap is meant
//!     to go through without changing.
//!
//! 2026-12-04, lifecycle pass: generation ownership moved entirely to
//! the worker (`MatrixRequest::OpenRoom` no longer takes one; this
//! screen keeps a monotonic `last_seen_generation` it only ever
//! *compares* against, never increments on its own -- see
//! `accept_generation`'s doc comment for why `>=` and not `==`). Also
//! added `reset`, called by `app_shell.rs`'s `show_login_screen` on
//! logout, since this widget has no `dispose()` to tear it down between
//! accounts -- without it, a second login on the same machine would
//! still be showing the first account's room list and messages for
//! however long it took the fresh `SubscribeRooms`/`OpenRoom` round trip
//! to overwrite them.

use makepad_widgets::*;

use crate::matrix_worker::{
    self, MatrixRequest, NotLoggedIn, RoomOpenAction, RoomSummary, SendTextAction, TimelineMessage,
};

const MAX_ROOMS: usize = 16;
const MAX_MESSAGES: usize = 64;

live_design! {
    link widgets;
    use link::theme::*;

    pub HomeScreen = {{HomeScreen}} {
        width: Fill, height: Fill,
        flow: Right,

        room_list = <View> {
            width: 220, height: Fill
            flow: Down, spacing: 4
            padding: 8

            logout_button = <Button> { text: "Log out" }
            error_label = <Label> { visible: false, draw_text: { color: #f55 } }

            // 16 fixed slots -- see this file's header on why not a
            // real `PortalList` yet. Each becomes visible and gets a
            // room's name as `set_rooms` fills them in.
            room_slot_0 = <Button> { visible: false, width: Fill }
            room_slot_1 = <Button> { visible: false, width: Fill }
            room_slot_2 = <Button> { visible: false, width: Fill }
            room_slot_3 = <Button> { visible: false, width: Fill }
            room_slot_4 = <Button> { visible: false, width: Fill }
            room_slot_5 = <Button> { visible: false, width: Fill }
            room_slot_6 = <Button> { visible: false, width: Fill }
            room_slot_7 = <Button> { visible: false, width: Fill }
            room_slot_8 = <Button> { visible: false, width: Fill }
            room_slot_9 = <Button> { visible: false, width: Fill }
            room_slot_10 = <Button> { visible: false, width: Fill }
            room_slot_11 = <Button> { visible: false, width: Fill }
            room_slot_12 = <Button> { visible: false, width: Fill }
            room_slot_13 = <Button> { visible: false, width: Fill }
            room_slot_14 = <Button> { visible: false, width: Fill }
            room_slot_15 = <Button> { visible: false, width: Fill }
        }

        room_view = <View> {
            width: Fill, height: Fill
            flow: Down

            room_title = <Label> { text: "Select a room" }

            messages_view = <View> {
                width: Fill, height: Fill
                flow: Down, spacing: 2
                scroll_bars: <ScrollBars> {}

                // 64 fixed slots -- same placeholder reasoning as
                // `room_slot_*` above, just a bigger budget since a
                // room's history is usually longer than the room list.
                message_slot_0 = <Label> { visible: false }
                message_slot_1 = <Label> { visible: false }
                message_slot_2 = <Label> { visible: false }
                message_slot_3 = <Label> { visible: false }
                message_slot_4 = <Label> { visible: false }
                message_slot_5 = <Label> { visible: false }
                message_slot_6 = <Label> { visible: false }
                message_slot_7 = <Label> { visible: false }
                message_slot_8 = <Label> { visible: false }
                message_slot_9 = <Label> { visible: false }
                message_slot_10 = <Label> { visible: false }
                message_slot_11 = <Label> { visible: false }
                message_slot_12 = <Label> { visible: false }
                message_slot_13 = <Label> { visible: false }
                message_slot_14 = <Label> { visible: false }
                message_slot_15 = <Label> { visible: false }
                message_slot_16 = <Label> { visible: false }
                message_slot_17 = <Label> { visible: false }
                message_slot_18 = <Label> { visible: false }
                message_slot_19 = <Label> { visible: false }
                message_slot_20 = <Label> { visible: false }
                message_slot_21 = <Label> { visible: false }
                message_slot_22 = <Label> { visible: false }
                message_slot_23 = <Label> { visible: false }
                message_slot_24 = <Label> { visible: false }
                message_slot_25 = <Label> { visible: false }
                message_slot_26 = <Label> { visible: false }
                message_slot_27 = <Label> { visible: false }
                message_slot_28 = <Label> { visible: false }
                message_slot_29 = <Label> { visible: false }
                message_slot_30 = <Label> { visible: false }
                message_slot_31 = <Label> { visible: false }
                message_slot_32 = <Label> { visible: false }
                message_slot_33 = <Label> { visible: false }
                message_slot_34 = <Label> { visible: false }
                message_slot_35 = <Label> { visible: false }
                message_slot_36 = <Label> { visible: false }
                message_slot_37 = <Label> { visible: false }
                message_slot_38 = <Label> { visible: false }
                message_slot_39 = <Label> { visible: false }
                message_slot_40 = <Label> { visible: false }
                message_slot_41 = <Label> { visible: false }
                message_slot_42 = <Label> { visible: false }
                message_slot_43 = <Label> { visible: false }
                message_slot_44 = <Label> { visible: false }
                message_slot_45 = <Label> { visible: false }
                message_slot_46 = <Label> { visible: false }
                message_slot_47 = <Label> { visible: false }
                message_slot_48 = <Label> { visible: false }
                message_slot_49 = <Label> { visible: false }
                message_slot_50 = <Label> { visible: false }
                message_slot_51 = <Label> { visible: false }
                message_slot_52 = <Label> { visible: false }
                message_slot_53 = <Label> { visible: false }
                message_slot_54 = <Label> { visible: false }
                message_slot_55 = <Label> { visible: false }
                message_slot_56 = <Label> { visible: false }
                message_slot_57 = <Label> { visible: false }
                message_slot_58 = <Label> { visible: false }
                message_slot_59 = <Label> { visible: false }
                message_slot_60 = <Label> { visible: false }
                message_slot_61 = <Label> { visible: false }
                message_slot_62 = <Label> { visible: false }
                message_slot_63 = <Label> { visible: false }
            }

            composer = <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 8
                padding: 8

                message_input = <TextInput> { width: Fill, height: Fit, empty_text: "Message" }
                send_button = <Button> { text: "Send" }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct HomeScreen {
    #[deref] view: View,

    /// Mirrors `_HomeScreenState._rooms`. Populated by `set_rooms`,
    /// called from `App::handle_signal`.
    #[rust]
    rooms: Vec<RoomSummary>,

    /// Mirrors `ActiveRoomController`'s `_room`/`_messages`.
    #[rust]
    open_room_id: Option<String>,
    #[rust]
    messages: Vec<TimelineMessage>,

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

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.view.draw_walk(cx, scope, walk)
    }
}

impl HomeScreen {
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
    pub fn set_rooms(&mut self, cx: &mut Cx, rooms: Vec<RoomSummary>) {
        self.rooms = rooms;
        for index in 0..MAX_ROOMS {
            let slot = self.view.button(room_slot_id(index));
            match self.rooms.get(index) {
                Some(room) => {
                    slot.set_text(cx, &room.display_name);
                    slot.set_visible(cx, true);
                }
                None => slot.set_visible(cx, false),
            }
        }
        if self.rooms.len() > MAX_ROOMS {
            // Flagged rather than silently truncated -- Stage 2's
            // `PortalList` swap removes this limit entirely.
            makepad_widgets::warning!(
                "HomeScreen: {} rooms, only showing the first {MAX_ROOMS} (placeholder fixed-slot list)",
                self.rooms.len()
            );
        }
        self.redraw(cx);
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
        self.messages = messages;
        for index in 0..MAX_MESSAGES {
            let slot = self.view.label(message_slot_id(index));
            match self.messages.get(index) {
                Some(message) => {
                    slot.set_text(cx, &format!("{}: {}", message.sender, message.body));
                    slot.set_visible(cx, true);
                }
                None => slot.set_visible(cx, false),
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
        self.messages.clear();
        self.open_room_id = None;
        self.last_seen_generation = 0;
        self.view.label(id!(room_title)).set_text(cx, "Select a room");
        self.view.text_input(id!(message_input)).set_text(cx, "");
        let error_label = self.view.label(id!(error_label));
        error_label.set_text(cx, "");
        error_label.set_visible(cx, false);
        for index in 0..MAX_ROOMS {
            self.view.button(room_slot_id(index)).set_visible(cx, false);
        }
        for index in 0..MAX_MESSAGES {
            self.view.label(message_slot_id(index)).set_visible(cx, false);
        }
        self.redraw(cx);
    }
}

fn room_slot_id(index: usize) -> &'static [LiveId] {
    // A `const`-indexed array would need `index` known at compile time;
    // these 16 entries are the same `id!(room_slot_N)` the live markup
    // above declares, just reachable by a runtime `index` instead of
    // writing out the match in every caller. `self.view.button`/`.label`
    // take `&[LiveId]` (a widget *path*, confirmed by the compiler --
    // `id!(name)` is one path segment, coerced from `&[LiveId; 1]` to
    // `&[LiveId]` at each use), not a bare `LiveId`.
    const IDS: [&[LiveId]; MAX_ROOMS] = [
        id!(room_slot_0), id!(room_slot_1), id!(room_slot_2), id!(room_slot_3),
        id!(room_slot_4), id!(room_slot_5), id!(room_slot_6), id!(room_slot_7),
        id!(room_slot_8), id!(room_slot_9), id!(room_slot_10), id!(room_slot_11),
        id!(room_slot_12), id!(room_slot_13), id!(room_slot_14), id!(room_slot_15),
    ];
    IDS[index]
}

fn message_slot_id(index: usize) -> &'static [LiveId] {
    const IDS: [&[LiveId]; MAX_MESSAGES] = [
        id!(message_slot_0), id!(message_slot_1), id!(message_slot_2), id!(message_slot_3),
        id!(message_slot_4), id!(message_slot_5), id!(message_slot_6), id!(message_slot_7),
        id!(message_slot_8), id!(message_slot_9), id!(message_slot_10), id!(message_slot_11),
        id!(message_slot_12), id!(message_slot_13), id!(message_slot_14), id!(message_slot_15),
        id!(message_slot_16), id!(message_slot_17), id!(message_slot_18), id!(message_slot_19),
        id!(message_slot_20), id!(message_slot_21), id!(message_slot_22), id!(message_slot_23),
        id!(message_slot_24), id!(message_slot_25), id!(message_slot_26), id!(message_slot_27),
        id!(message_slot_28), id!(message_slot_29), id!(message_slot_30), id!(message_slot_31),
        id!(message_slot_32), id!(message_slot_33), id!(message_slot_34), id!(message_slot_35),
        id!(message_slot_36), id!(message_slot_37), id!(message_slot_38), id!(message_slot_39),
        id!(message_slot_40), id!(message_slot_41), id!(message_slot_42), id!(message_slot_43),
        id!(message_slot_44), id!(message_slot_45), id!(message_slot_46), id!(message_slot_47),
        id!(message_slot_48), id!(message_slot_49), id!(message_slot_50), id!(message_slot_51),
        id!(message_slot_52), id!(message_slot_53), id!(message_slot_54), id!(message_slot_55),
        id!(message_slot_56), id!(message_slot_57), id!(message_slot_58), id!(message_slot_59),
        id!(message_slot_60), id!(message_slot_61), id!(message_slot_62), id!(message_slot_63),
    ];
    IDS[index]
}

impl WidgetMatchEvent for HomeScreen {
    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions, _scope: &mut Scope) {
        if self.view.button(id!(logout_button)).clicked(actions) {
            matrix_worker::submit_async_request(MatrixRequest::Logout);
            return;
        }

        for index in 0..MAX_ROOMS {
            let Some(room) = self.rooms.get(index) else { break };
            if !self.view.button(room_slot_id(index)).clicked(actions) {
                continue;
            }
            // Clone out of `self.rooms` before `set_messages` below
            // needs `&mut self` -- `room` otherwise keeps `self.rooms`
            // borrowed across that call.
            let (room_id, display_name) = (room.room_id.clone(), room.display_name.clone());
            self.open_room_id = Some(room_id.clone());
            self.view.label(id!(room_title)).set_text(cx, &display_name);
            // Optimistic, ungated clear: purely a view-level "loading"
            // cue for the room that's about to open, not a claim about
            // any particular generation -- `last_seen_generation` is
            // untouched here. The real generation (and the real
            // messages) arrive later via `set_messages`, which *is*
            // gated by it. No request carries a generation anymore --
            // see `MatrixRequest::OpenRoom`'s doc comment.
            self.messages.clear();
            for msg_index in 0..MAX_MESSAGES {
                self.view.label(message_slot_id(msg_index)).set_visible(cx, false);
            }
            matrix_worker::submit_async_request(MatrixRequest::OpenRoom { room_id });
            self.redraw(cx);
            break;
        }

        let message_input = self.view.text_input(id!(message_input));
        let send_button = self.view.button(id!(send_button));
        let submitted = send_button.clicked(actions) || message_input.returned(actions).is_some();
        if submitted {
            let body = message_input.text();
            if !body.is_empty() && self.open_room_id.is_some() {
                matrix_worker::submit_async_request(MatrixRequest::SendText { body });
            }
        }

        for action in actions {
            if let Some(send) = action.downcast_ref::<SendTextAction>() {
                match send {
                    // Only clear the composer once the send actually
                    // went out -- mirrors `_HomeScreenState._sendMessage`
                    // only calling `_messageController.clear()` when
                    // `_activeRoom.send(...)` returned `true`.
                    SendTextAction::Sent => {
                        self.view.text_input(id!(message_input)).set_text(cx, "");
                    }
                    SendTextAction::Failed(error) => {
                        let error_label = self.view.label(id!(error_label));
                        error_label.set_text(cx, error);
                        error_label.set_visible(cx, true);
                    }
                }
            }

            if let Some(room_open) = action.downcast_ref::<RoomOpenAction>() {
                match room_open {
                    RoomOpenAction::Opened { generation, .. } => {
                        self.accept_generation(*generation);
                    }
                    RoomOpenAction::Failed { generation, error, .. } => {
                        if self.accept_generation(*generation) {
                            let error_label = self.view.label(id!(error_label));
                            error_label.set_text(cx, error);
                            error_label.set_visible(cx, true);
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
