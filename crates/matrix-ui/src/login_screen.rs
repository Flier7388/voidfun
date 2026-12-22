//! Sketch of the Makepad `LoginScreen`, replacing
//! `flutter/lib/screens/login_screen.dart`.
//!
//! IMPORTANT CAVEAT, found while writing this: `project-robius/robrix`
//! (the reference project `matrix_worker.rs`/`app_shell.rs` were modeled
//! on) does NOT depend on the published `makepad-widgets` crate at all --
//! its `Cargo.toml` pins a git fork (`kevinaboos/makepad`, branch
//! `text_input_multiline_align_robrix`), which carries a newer,
//! unpublished widget-definition DSL (`script_mod!`,
//! `#[derive(Script, ScriptHook, Widget)]`). That DSL does not exist in
//! `makepad-widgets = "1.0.0"` from crates.io -- confirmed by grepping
//! the actual downloaded crate source, no `script_mod!` anywhere in it.
//!
//! `matrix_worker.rs`/`app_shell.rs`'s use of `Cx::post_action`,
//! `SignalToUI`, `MatchEvent`, and `Actions` are unaffected -- those are
//! present and unchanged in crates.io 1.0.0, confirmed by the `cargo
//! check` that already passed against it. Only the *widget-definition*
//! layer differs. This file is written against crates.io 1.0.0's real,
//! stable API instead: `live_design!` + `#[derive(Live, LiveHook,
//! Widget)]`, the same pattern `makepad-widgets` 1.0.0's own `Button`/
//! `TextInput` are built with (`button.rs`, `text_input.rs`).
//!
//! Decision this surfaces for later: pin Robrix's exact git fork (to
//! reuse its wider widget set and any Robrix-specific fixes) vs. stay on
//! crates.io 1.0.0 (stable, published, what this file compiles against).
//! Not decided here -- flagged for the user.
//!
//! 2026-12-04: the form now starts disabled (`is_busy: true` by
//! default) and only enables once the worker's startup-restore attempt
//! reports in (`NotLoggedIn`, meaning "no session to restore, this is
//! really a fresh login") -- closes the race a manual login submitted
//! during `matrix_worker_task`'s restore-at-startup window could land
//! in, fighting the restore attempt over who gets to call
//! `install_client`/write the session file. See `matrix_worker.rs`'s
//! `matrix_worker_task` for the other half of this.

use makepad_widgets::*;

use crate::i18n::tr;
use crate::matrix_worker::{self, LoginAction, MatrixRequest, NotLoggedIn};

live_design! {
    use link::widgets::*;
    use link::theme::*;
    // This project's own tokens — see `crate::theme`. Without these the
    // login screen would be the one place makepad's default light theme
    // still showed through, which 0.1.0's layout criterion rules out.
    use crate::theme::*;
    // The app-styled `Mx*` base widgets. A live-design `use` is
    // per-file: registering `widgets.rs` in `app_shell.rs` makes its
    // definitions exist, but each DSL block still has to import them.
    use crate::widgets::*;

    pub LoginScreen = {{LoginScreen}} {
        width: Fill, height: Fill,
        align: {x: 0.5, y: 0.5},
        flow: Down, spacing: 12,
        show_bg: true
        draw_bg: { color: (COLOR_BG_CONTAINER) }

        title = <Label> {
            text: "Matrix client"
            draw_text: {
                color: (COLOR_ON_CONTAINER)
                text_style: <THEME_FONT_BOLD> { font_size: 14 }
            }
        }

        error_label = <Label> {
            width: 280
            draw_text: {
                color: (COLOR_CRITICAL_MAIN)
                text_style: { font_size: 10.0 }
            }
        }

        // Starts read-only/disabled -- must stay in sync with
        // `LoginScreen::is_busy`'s `#[rust(true)]` default below; both
        // exist so the very first frame (before any Rust logic runs)
        // already matches the "restore in flight" state, not just every
        // frame after.
        homeserver_input = <MxTextInput> {
            width: 280, height: Fit
            empty_text: "https://matrix.org"
            is_read_only: true
        }
        username_input = <MxTextInput> {
            width: 280, height: Fit
            empty_text: "Username"
            is_read_only: true
        }
        password_input = <MxTextInput> {
            width: 280, height: Fit
            is_password: true
            empty_text: "Password"
            is_read_only: true
        }

        login_button = <MxButtonPrimary> {
            width: 280, height: Fit
            text: "Log in"
            enabled: false
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct LoginScreen {
    #[deref]
    view: View,

    /// Mirrors Dart's `_busy`, extended to also cover the startup-restore
    /// window (see this file's header): `true` disables the whole form,
    /// not just the button. Starts `true` -- there is no "the client
    /// handed itself back to me" step anymore (`MatrixClient` lives in
    /// the worker's `CLIENT` slot, not passed around) -- this screen
    /// only ever shows busy/error, the worker's `LoginAction`/
    /// `NotLoggedIn` response is what clears it.
    #[rust(true)]
    is_busy: bool,
}

impl Widget for LoginScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        self.widget_match_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.view.draw_walk(cx, scope, walk)
    }
}

impl LoginScreen {
    /// Toggles the whole form together -- the three inputs' `is_read_only`
    /// and the button's `enabled`/label -- instead of the button alone,
    /// which is all the first draft disabled (a manual login attempt
    /// could still edit the fields mid-request, and nothing stopped
    /// typing into them during the startup-restore window this pass
    /// added).
    /// Rewrites the form's own strings in the current language.
    pub fn apply_language(&mut self, cx: &mut Cx) {
        self.view.label(id!(title)).set_text(cx, &tr("login.title"));
        self.view
            .text_input(id!(username_input))
            .set_empty_text(cx, tr("login.username"));
        self.view
            .text_input(id!(password_input))
            .set_empty_text(cx, tr("login.password"));
        // An error shown before the switch is in the old language.
        self.view.label(id!(error_label)).set_text(cx, "");
        let busy = self.is_busy;
        self.set_form_busy(cx, busy);
        self.redraw(cx);
    }

    fn set_form_busy(&mut self, cx: &mut Cx, busy: bool) {
        self.is_busy = busy;
        for input_id in [
            id!(homeserver_input),
            id!(username_input),
            id!(password_input),
        ] {
            self.view.text_input(input_id).set_is_read_only(cx, busy);
        }
        let login_button = self.view.button(id!(login_button));
        login_button.set_enabled(cx, !busy);
        login_button.set_text(cx, &tr(if busy { "login.busy" } else { "login.button" }));
    }
}

impl WidgetMatchEvent for LoginScreen {
    fn handle_actions(&mut self, cx: &mut Cx, actions: &Actions, _scope: &mut Scope) {
        // crates.io 1.0.0's generated accessors take only the widget's
        // own `LiveId` (`id!`, singular -- these are direct children of
        // this screen's root `View`, not a nested path), not `cx` and
        // not `ids!`'s `&[LiveId]` path. Both differences from Robrix's
        // git-fork API seen earlier were found by actually running
        // `cargo check`, not by reading either version's source by eye.
        let homeserver_input = self.view.text_input(id!(homeserver_input));
        let username_input = self.view.text_input(id!(username_input));
        let password_input = self.view.text_input(id!(password_input));
        let login_button = self.view.button(id!(login_button));
        let error_label = self.view.label(id!(error_label));

        let submitted = login_button.clicked(actions)
            || username_input.returned(actions).is_some()
            || password_input.returned(actions).is_some();

        if submitted && !self.is_busy {
            let homeserver_url = homeserver_input.text();
            let username = username_input.text();
            let password = password_input.text();
            if username.is_empty() || password.is_empty() {
                error_label.set_text(cx, &tr("login.missing"));
                self.redraw(cx);
                return;
            }
            self.set_form_busy(cx, true);
            error_label.set_text(cx, "");
            matrix_worker::submit_async_request(MatrixRequest::Login {
                homeserver_url,
                username,
                password,
            });
            self.redraw(cx);
        }

        for action in actions {
            if let Some(login) = action.downcast_ref::<LoginAction>() {
                self.set_form_busy(cx, false);
                match login {
                    // Real version: switch the app's root view to the
                    // home screen here (an action posted upward, same as
                    // Dart's `widget.onLoggedIn(client)` callback, just
                    // via `Cx::post_action` instead of a passed-in
                    // closure -- there's no caller to call back into).
                    // The field outlives the login: left alone, the
                    // password would still be sitting in it after logout.
                    LoginAction::Success(_session) => password_input.set_text(cx, ""),
                    LoginAction::Failure(error) => {
                        error_label.set_text(cx, error);
                    }
                }
                self.redraw(cx);
            }

            // Startup-restore resolved to "no usable session" -- this is
            // a real, fresh login opportunity now, not a race against
            // the worker's own restore attempt. See this file's header.
            if action.downcast_ref::<NotLoggedIn>().is_some() {
                self.set_form_busy(cx, false);
                password_input.set_text(cx, "");
                self.redraw(cx);
            }
        }
    }
}
