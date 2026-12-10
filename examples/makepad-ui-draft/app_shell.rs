//! `App`'s real root `live_design!` and the login/home root-switch,
//! replacing `main.dart`'s `_MatrixClientAppState` (`_stage` enum,
//! `_tryRestore`, `_logout`). Supersedes this file's earlier draft,
//! which had no `live_design!` root at all and just placeholder
//! `rooms`/`timeline_messages` fields -- those moved into `HomeScreen`
//! itself (`home_screen.rs`'s `set_rooms`/`set_messages`), since that's
//! the widget that actually owns the room-list/message UI now.
//!
//! Checked with a real `cargo check` against `makepad-widgets` 1.0.0,
//! `matrix_worker.rs`, `login_screen.rs`, and `home_screen.rs` together,
//! on 2026-12-04.

use makepad_widgets::*;

use crate::home_screen::HomeScreen;
use crate::matrix_worker::{self, LoginAction, MatrixRequest, NotLoggedIn};

live_design! {
    link widgets;
    use link::theme::*;
    use crate::login_screen::LoginScreen;
    use crate::home_screen::HomeScreen;

    pub App = {{App}} {
        ui: Root {
            main_window = <Window> {
                window: { inner_size: vec2(1024, 768) }
                window: { title: "Matrix client" }
                body = <View> {
                    width: Fill, height: Fill
                    // Dart's `_stage` enum (`restoring`/`loggedOut`/
                    // `loggedIn`) picked which *widget* `build()`
                    // returned; here both screens exist in the tree the
                    // whole time and `show_login_screen`/
                    // `show_home_screen` toggle `visible` -- Makepad has
                    // no cheap way to construct/destroy a widget
                    // subtree on the fly the way returning a different
                    // widget from `build()` does. Both start invisible:
                    // neither is correct before the startup restore
                    // attempt (`matrix_worker.rs`'s `matrix_worker_task`
                    // preamble) reports in, same as Dart's `restoring`
                    // stage showing neither screen, just a spinner (not
                    // reproduced here -- see this file's header on
                    // scope).
                    login_screen = <LoginScreen> { visible: false }
                    home_screen = <HomeScreen> { visible: false }
                }
            }
        }
    }
}

#[derive(Live, LiveHook, LiveRegister)]
pub struct App {
    #[live]
    ui: WidgetRef,

    /// Guards `show_home_screen`'s `Subscribe*`/`StartSync` kickoff --
    /// without it, a `LoginAction::Success` that somehow fired twice for
    /// the same session (shouldn't happen, but nothing upstream
    /// *guarantees* it can't) would start a second set of client-level
    /// subscriptions on top of the first, both pushing into the same
    /// `ROOMS_QUEUE`/etc. Reset on `show_login_screen` so the *next*
    /// login's first `LoginAction::Success` does kick them off again.
    #[rust]
    subscribed: bool,
}

app_main!(App);

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        self.ui.handle_event(cx, event, &mut Scope::empty());
        self.match_event(cx, event);
    }
}

impl MatchEvent for App {
    fn handle_startup(&mut self, _cx: &mut Cx) {
        matrix_worker::start_matrix_tokio();
    }

    fn handle_signal(&mut self, cx: &mut Cx) {
        // Feeds `HomeScreen` the snapshots `matrix_worker`'s background
        // tasks pushed since the last signal -- the only place these
        // queues are drained (see `matrix_worker.rs`'s `ActiveClient`
        // doc comment on why `Event::Signal` never reaches a widget's
        // own `WidgetMatchEvent::widget_match_event`, only `App`'s
        // top-level `MatchEvent`).
        // `widget(path)` returns an owned `WidgetRef` (cheap: it's an
        // `Rc<RefCell<..>>` clone) -- bound to a local first so the
        // `RefMut` `borrow_mut` hands back doesn't try to borrow from a
        // temporary that would otherwise drop at the end of this
        // statement.
        let home_screen_ref = self.ui.widget(id!(main_window.body.home_screen));
        if let Some(mut home_screen) = home_screen_ref.borrow_mut::<HomeScreen>() {
            if let Some(rooms) = matrix_worker::drain_rooms() {
                home_screen.set_rooms(cx, rooms);
            }
            if let Some((generation, messages)) = matrix_worker::drain_timeline_messages() {
                home_screen.set_messages(cx, generation, messages);
            }
        }
        // Drained so a stale snapshot never sits in the queue past this
        // signal; real version wires these into `HomeScreen` once its
        // Direct Messages/Spaces tabs and backward-pagination indicator
        // exist (see `home_screen.rs`'s header on scope).
        let _ = matrix_worker::drain_direct_rooms();
        let _ = matrix_worker::drain_spaces();
        let _ = matrix_worker::drain_back_pagination_status();
    }

    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        for action in actions {
            if let Some(LoginAction::Success(_)) = action.downcast_ref::<LoginAction>() {
                self.show_home_screen(cx);
            }
            if action.downcast_ref::<NotLoggedIn>().is_some() {
                self.show_login_screen(cx);
            }
        }
    }
}

impl App {
    /// Replaces `main.dart`'s `_tryRestore`/`onLoggedIn` switching
    /// `_stage` to `loggedIn`. Also kicks off the three client-level
    /// subscriptions and the sync loop -- Dart did this in
    /// `HomeScreen.initState()` (run once, when the screen the
    /// `_stage` switch mounts), not here; Makepad's `home_screen`
    /// widget already exists before login (just hidden), so there is no
    /// equivalent "just mounted" moment to hook for it -- this is that
    /// moment instead.
    fn show_home_screen(&mut self, cx: &mut Cx) {
        self.ui.widget(id!(main_window.body.login_screen)).set_visible(cx, false);
        self.ui.widget(id!(main_window.body.home_screen)).set_visible(cx, true);
        // See `subscribed`'s doc comment: only the first
        // `LoginAction::Success` for a given session actually kicks
        // these off.
        if !self.subscribed {
            self.subscribed = true;
            matrix_worker::submit_async_request(MatrixRequest::StartSync);
            matrix_worker::submit_async_request(MatrixRequest::SubscribeRooms);
            matrix_worker::submit_async_request(MatrixRequest::SubscribeDirectRooms);
            matrix_worker::submit_async_request(MatrixRequest::SubscribeSpaces);
        }
        self.ui.redraw(cx);
    }

    /// Replaces `main.dart`'s `_tryRestore` falling back to
    /// `_Stage.loggedOut`, and `_logout()`'s switch back to it. Resets
    /// `HomeScreen` explicitly (see its own `reset` doc comment) rather
    /// than relying only on it reacting to the same `NotLoggedIn` action
    /// itself -- this is the call site the lifecycle pass requires, not
    /// a belt-and-suspenders duplicate of it.
    fn show_login_screen(&mut self, cx: &mut Cx) {
        self.ui.widget(id!(main_window.body.login_screen)).set_visible(cx, true);
        let home_screen_ref = self.ui.widget(id!(main_window.body.home_screen));
        home_screen_ref.set_visible(cx, false);
        if let Some(mut home_screen) = home_screen_ref.borrow_mut::<HomeScreen>() {
            home_screen.reset(cx);
        }
        self.subscribed = false;
        self.ui.redraw(cx);
    }
}
