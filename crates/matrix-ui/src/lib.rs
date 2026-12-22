//! The Makepad desktop UI for the Matrix client.
//!
//! Replaces the retired Flutter/Dart UI and its `flutter_rust_bridge`
//! bridge crate: this crate depends on [`matrix_client`] directly, so
//! there is no FFI boundary anywhere in the project any more and no
//! mirror structs to keep in step with it (the bridge's mirror types
//! turned out to be exact duplicates of `matrix-client`'s own, not
//! conversions from richer ones).
//!
//! Layering, mirroring the retired Dart one so the reasoning behind it
//! survives the port:
//!
//! - [`matrix_worker`] owns the Tokio runtime, the logged-in client, and
//!   every background subscription. It is the only module that touches
//!   `matrix-client`. UI code never awaits anything: it submits a
//!   request and later receives an action or drains a queue. The pattern
//!   is `git/robrix`'s (`src/sliding_sync.rs`, `src/app.rs`).
//! - [`app_shell`] is the root widget and the login/home switch.
//! - [`login_screen`] and [`home_screen`] are the two screens.
//! - [`theme`] holds the design tokens ported from `design/style.css`.
//!
//! Use the `matrix-client` binary target (`src/main.rs`) to run it.

// `matrix_worker::open_room` nests several `async move` blocks and
// `tokio::spawn` calls inside one `async fn`, which blows past rustc's
// default query-depth limit ("queries overflow the depth limit!",
// reproduced here on 2026-12-09 — the error names `open_room`'s async
// body directly and asks for exactly this). `git/robrix`'s own `lib.rs`
// carries the same attribute for the same reason, and so does
// `matrix-client`'s, for `Timeline::send`'s future type.
#![recursion_limit = "256"]

// Makepad's generated code refers to the widget crate through
// `crate::makepad_widgets::..` paths, so it has to be reachable under
// that name from this crate's root.
pub use makepad_widgets;

// Private on purpose: this is an application, not a library, and
// [`app_main`] is its entire public surface. The workspace's
// `missing_docs = "deny"` lint only fires on publicly *reachable*
// items, so keeping these private stops it demanding rustdoc for the
// `pub fn live_design` and trait impls that `live_design!` and
// `#[derive(Live, Widget)]` generate — boilerplate no human wrote and
// documenting it would say nothing. Items that are a real contract
// between modules (`matrix_worker::MatrixRequest` above all) are
// documented regardless of what the lint can see.
mod app_shell;
mod home_screen;
mod i18n;
mod login_screen;
mod matrix_worker;
mod scale;
mod settings;
mod theme;
mod widgets;

/// Installs the `tracing` subscriber that makes `RUST_LOG` work.
///
/// `matrix-sdk` reports everything it does — sync requests and their
/// responses, room-list updates, store errors, token refreshes —
/// exclusively as `tracing` events. With no subscriber installed those
/// events are dropped before they are even formatted, so the app ran
/// completely silently and a wrong-looking room list gave no signal at
/// all about whether sync had failed, succeeded and returned nothing,
/// or never started. That is what this fixes; it is diagnostics only
/// and changes no behaviour.
///
/// The default filter is deliberately quiet: this app's own crates at
/// `info`, everything else (`matrix-sdk` very much included) at `warn`,
/// since `matrix_sdk=debug` logs every HTTP round trip and would bury
/// the app's own messages. `RUST_LOG` overrides it wholesale, so
/// `RUST_LOG=matrix_sdk=debug` is available when sync itself is what's
/// under suspicion.
///
/// Errors are ignored on purpose: the only way this fails is a
/// subscriber already being installed, and losing logs must never stop
/// the app from starting.
fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,matrix_ui=info,matrix_client=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        // Wall-clock timestamps are what let a log line be lined up
        // with "I clicked the room just now".
        .with_target(true)
        .try_init();
}

/// Runs the application: opens the window, starts the Tokio worker, and
/// does not return until the window closes.
///
/// A wrapper around the `app_main` that makepad-platform's `app_main!`
/// macro generates inside the private `app_shell` module — see the
/// comment at that invocation for why it is wrapped rather than
/// re-exported.
pub fn run() {
    // Before `app_main`, so even failures during window or worker
    // startup are reported rather than lost.
    init_tracing();
    app_shell::app_main();
}
