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

use crate::scale::UiScale;
use crate::settings;

use crate::home_screen::{HomeScreen, LanguageChanged};
use crate::i18n::{self, tr};
use crate::login_screen::LoginScreen;
use crate::matrix_worker::{self, LoginAction, MatrixRequest, NotLoggedIn, RestoreFailed};

live_design! {
    // `use link::widgets::*;`, NOT `link widgets;`. The two look alike
    // and do opposite things: `link widgets;` *publishes* this file's
    // definitions into the `widgets` link namespace (which is why
    // makepad's own `button.rs` carries it), while `use link::widgets::*`
    // *imports* from it. The draft had the publishing form, so `View`,
    // `Button` and `Label` were never in scope and the app died at
    // startup with "Can't find live definition of View". Found by
    // running it — `cargo check` cannot see inside the DSL.
    use link::widgets::*;
    use link::theme::*;
    use crate::theme::*;
    use crate::widgets::*;
    use crate::login_screen::LoginScreen;
    use crate::home_screen::HomeScreen;

    pub App = {{App}} {
        // `<Root>`, not a bare `Root`: without the angle brackets the
        // DSL parses the body as a property list (`key: value`) rather
        // than a widget instance, so the first child declaration
        // (`main_window = <Window>`) fails with "expected `:`
        // unexpected token `=`". That was the app's first real runtime
        // error — the live DSL is parsed at startup, so `cargo check`
        // cannot catch it.
        ui: <Root> {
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
                    // widget from `build()` does. All start invisible:
                    // none is correct before the startup restore
                    // attempt (`matrix_worker.rs`'s `matrix_worker_task`
                    // preamble) reports in, same as Dart's `restoring`
                    // stage showing neither screen, just a spinner (not
                    // reproduced here -- see this file's header on
                    // scope).
                    login_screen = <LoginScreen> { visible: false }
                    home_screen = <HomeScreen> { visible: false }
                    // The saved session exists but could not be restored.
                    offline_screen = <View> {
                        visible: false
                        width: Fill, height: Fill
                        align: {x: 0.5, y: 0.5}
                        flow: Down, spacing: 12
                        show_bg: true
                        draw_bg: { color: (COLOR_BG_CONTAINER) }

                        offline_title = <Label> {
                            text: "No connection"
                            draw_text: {
                                color: (COLOR_ON_CONTAINER)
                                text_style: <THEME_FONT_BOLD> { font_size: 14 }
                            }
                        }
                        offline_error = <Label> {
                            width: 360
                            draw_text: {
                                color: (COLOR_CRITICAL_MAIN)
                                text_style: { font_size: 10.0 }
                            }
                        }
                        retry_button = <MxButtonPrimary> {
                            width: 280, height: Fit
                            text: "Retry"
                        }
                        // The way out when retrying can never work: the
                        // server is gone, or the saved session is refused.
                        sign_in_button = <MxButton> {
                            width: 280, height: Fit
                            text: "Sign in again"
                        }
                    }
                }
            }
        }
    }
}

// `LiveRegister` is implemented by hand below, NOT derived. The derive
// expands to a literally empty `impl LiveRegister for App {}` (read
// makepad-derive-live 1.0.0's `derive_live_register_impl` — it emits
// `add("{}")` and nothing else), so deriving it registers no live
// design at all: neither `makepad_widgets`' own widgets nor this
// crate's modules. Nothing fails to compile — the DSL names in
// `live_design!` above are resolved from the live registry at run time,
// so the only symptom would have been the app failing to find
// `<Window>`/`<LoginScreen>`/`<HomeScreen>` on startup.
#[derive(Live, LiveHook)]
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

    /// The interface scale, applied to the window and the pointer.
    #[rust]
    scale: UiScale,

    /// Whether the offline screen's restore attempt is running.
    #[rust]
    retrying: bool,
}

// Expands to `pub fn app_main()`. It stays inside this private module
// and is called by `lib.rs`'s documented `run()` wrapper rather than
// re-exported: a generated item can carry no rustdoc of its own, and
// re-exporting it would make it publicly reachable and so trip the
// workspace's `missing_docs = "deny"` with nothing that could silence
// it (an `#[allow]` on this invocation does not reach the item the
// macro produces — verified 2026-12-09).
app_main!(App);

impl LiveRegister for App {
    /// Registers every live-design module this app's DSL refers to.
    ///
    /// Order matters: `makepad_widgets` first (it provides `Window`,
    /// `View`, `Label`, `Button`, `TextInput` and the base theme), then
    /// this crate's design tokens, then the styled widgets built from
    /// them, then the screens that use both.
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
        crate::theme::live_design(cx);
        // After `theme` (it uses those tokens), before the screens
        // (they use its `Mx*` widgets).
        crate::widgets::live_design(cx);
        crate::login_screen::live_design(cx);
        crate::home_screen::live_design(cx);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        // Nothing below may see unscaled coordinates.
        let translated = self.scale.translate(cx, event);
        let event = translated.as_ref().unwrap_or(event);
        // Ctrl+0 puts the interface back to x1.00, whatever has the focus:
        // at x0.20 the settings dialog can hardly be hit.
        if matches!(event, Event::KeyDown(key) if key.modifiers.is_primary()
            && matches!(key.key_code, KeyCode::Key0 | KeyCode::Numpad0))
        {
            self.reset_scale(cx);
        }
        self.ui.handle_event(cx, event, &mut Scope::empty());
        self.match_event(cx, event);
    }
}

impl MatchEvent for App {
    fn handle_startup(&mut self, cx: &mut Cx) {
        // Before the worker starts, so its first error is already in the
        // chosen language.
        i18n::set_preference(&settings::get().language);
        self.apply_language(cx);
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
            // Before anything is drained: the epoch these snapshots
            // are matched against. Taken from the worker rather than
            // from `LoginAction::Success`, because that action and this
            // signal have no ordering relative to each other -- see
            // `sync_session_epoch`.
            home_screen.sync_session_epoch(matrix_worker::current_session_epoch());
            // Each snapshot carries the login it was produced for;
            // the counts are logged before the screen's own epoch
            // check, so the log still shows a snapshot that is about to
            // be dropped rather than hiding it.
            if let Some(rooms) = matrix_worker::drain_rooms() {
                // Pairs with the worker's own count: the same number on
                // both sides means the snapshot crossed the bridge and
                // any remaining problem is in drawing, a different one
                // means the bridge itself is losing snapshots.
                tracing::info!("home screen received {} room(s)", rooms.value.len());
                home_screen.set_rooms(cx, rooms.epoch, rooms.value);
            }
            if let Some(rooms) = matrix_worker::drain_direct_rooms() {
                tracing::info!("home screen received {} direct room(s)", rooms.value.len());
                home_screen.set_direct_rooms(cx, rooms.epoch, rooms.value);
            }
            if let Some(spaces) = matrix_worker::drain_spaces() {
                tracing::info!("home screen received {} space(s)", spaces.value.len());
                home_screen.set_spaces(cx, spaces.epoch, spaces.value);
            }
            if let Some(snapshot) = matrix_worker::drain_timeline_messages() {
                home_screen.set_messages(cx, snapshot);
            }
        }
        // Drained so a stale snapshot never sits in the queue past this
        // signal; the backward-pagination indicator is still its own
        // roadmap item (see `home_screen.rs`'s header on scope).
        let _ = matrix_worker::drain_back_pagination_status();
    }

    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions) {
        if self
            .ui
            .button(id!(main_window.body.offline_screen.retry_button))
            .clicked(actions)
        {
            self.set_retrying(cx, true);
            matrix_worker::submit_async_request(MatrixRequest::RetryRestore);
        }
        if self
            .ui
            .button(id!(main_window.body.offline_screen.sign_in_button))
            .clicked(actions)
        {
            // The same as finding no session, for both this and the login
            // form. The saved session stays on disk: a login only sets it
            // aside and brings it back if it fails.
            cx.action(NotLoggedIn);
        }
        for action in actions {
            if action.downcast_ref::<LanguageChanged>().is_some() {
                self.apply_language(cx);
            }
            if let Some(RestoreFailed(error)) = action.downcast_ref::<RestoreFailed>() {
                self.show_offline_screen(cx, error);
            }
            if let Some(LoginAction::Success(session)) = action.downcast_ref::<LoginAction>() {
                self.show_home_screen(cx);
                // The settings panel's user ID and avatar colour come
                // from the session, not from `AccountAction` (which
                // carries only an optional display name). Handed over
                // the same way the room/space snapshots are, through a
                // method on `HomeScreen`.
                let home_screen_ref = self.ui.widget(id!(main_window.body.home_screen));
                if let Some(mut home_screen) = home_screen_ref.borrow_mut::<HomeScreen>() {
                    // The epoch of the client that was just installed:
                    // `install_client` bumps it immediately before this
                    // action is posted, and the only other bump is
                    // `shutdown_client`, whose own `NotLoggedIn` is
                    // queued behind this action and resets the screen.
                    // So reading it here names this login, not a later
                    // one. From now on the screen drops any tagged
                    // payload belonging to another epoch.
                    home_screen.set_session(
                        cx,
                        matrix_worker::current_session_epoch(),
                        session.user_id.to_string(),
                    );
                }
            }
            if action.downcast_ref::<NotLoggedIn>().is_some() {
                self.show_login_screen(cx);
            }
        }
    }
}

impl App {
    /// Retranslates every screen; `HomeScreen`'s own switch has already
    /// done its part, and doing it again is harmless.
    /// Goes through `HomeScreen`, which holds the copy of the preferences
    /// it saves; the screen exists (hidden) before login too.
    fn reset_scale(&mut self, cx: &mut Cx) {
        let home_screen_ref = self.ui.widget(id!(main_window.body.home_screen));
        if let Some(mut home_screen) = home_screen_ref.borrow_mut::<HomeScreen>() {
            home_screen.set_scale(cx, 1.0);
        }
    }

    fn apply_language(&mut self, cx: &mut Cx) {
        let home_screen_ref = self.ui.widget(id!(main_window.body.home_screen));
        if let Some(mut home_screen) = home_screen_ref.borrow_mut::<HomeScreen>() {
            home_screen.apply_language(cx);
        }
        let login_screen_ref = self.ui.widget(id!(main_window.body.login_screen));
        if let Some(mut login_screen) = login_screen_ref.borrow_mut::<LoginScreen>() {
            login_screen.apply_language(cx);
        }
        self.ui
            .label(id!(main_window.body.offline_screen.offline_title))
            .set_text(cx, &tr("offline.title"));
        self.ui
            .button(id!(main_window.body.offline_screen.sign_in_button))
            .set_text(cx, &tr("offline.sign_in"));
        let retrying = self.retrying;
        self.set_retrying(cx, retrying);
    }

    /// Replaces `main.dart`'s `_tryRestore`/`onLoggedIn` switching
    /// `_stage` to `loggedIn`. Also kicks off the three client-level
    /// subscriptions and the sync loop -- Dart did this in
    /// `HomeScreen.initState()` (run once, when the screen the
    /// `_stage` switch mounts), not here; Makepad's `home_screen`
    /// widget already exists before login (just hidden), so there is no
    /// equivalent "just mounted" moment to hook for it -- this is that
    /// moment instead.
    fn show_home_screen(&mut self, cx: &mut Cx) {
        self.ui
            .widget(id!(main_window.body.offline_screen))
            .set_visible(cx, false);
        self.ui
            .widget(id!(main_window.body.login_screen))
            .set_visible(cx, false);
        self.ui
            .widget(id!(main_window.body.home_screen))
            .set_visible(cx, true);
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
        self.ui
            .widget(id!(main_window.body.offline_screen))
            .set_visible(cx, false);
        self.ui
            .widget(id!(main_window.body.login_screen))
            .set_visible(cx, true);
        let home_screen_ref = self.ui.widget(id!(main_window.body.home_screen));
        home_screen_ref.set_visible(cx, false);
        if let Some(mut home_screen) = home_screen_ref.borrow_mut::<HomeScreen>() {
            home_screen.reset(cx);
        }
        self.subscribed = false;
        self.ui.redraw(cx);
    }

    /// Only reachable before any login, so no other screen is showing.
    fn show_offline_screen(&mut self, cx: &mut Cx, error: &str) {
        self.ui
            .label(id!(main_window.body.offline_screen.offline_error))
            .set_text(cx, error);
        self.set_retrying(cx, false);
        self.ui
            .widget(id!(main_window.body.offline_screen))
            .set_visible(cx, true);
        self.ui.redraw(cx);
    }

    /// Keeps a second restore from being queued behind a running one, and
    /// the login form from being opened while its outcome is unknown.
    fn set_retrying(&mut self, cx: &mut Cx, retrying: bool) {
        let button = self
            .ui
            .button(id!(main_window.body.offline_screen.retry_button));
        self.retrying = retrying;
        button.set_enabled(cx, !retrying);
        button.set_text(
            cx,
            &tr(if retrying {
                "offline.connecting"
            } else {
                "offline.retry"
            }),
        );
        self.ui
            .button(id!(main_window.body.offline_screen.sign_in_button))
            .set_enabled(cx, !retrying);
        self.ui.redraw(cx);
    }
}
