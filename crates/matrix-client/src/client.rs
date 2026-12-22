//! The core [`MatrixClient`] type: owns a logged-in `matrix-sdk` [`Client`]
//! and the `matrix-sdk-ui` [`SyncService`] that drives sync for it.

use std::path::Path;

use futures_util::Stream;
use matrix_sdk::reqwest::Url;
use matrix_sdk::{Client, SessionChange};
use matrix_sdk_ui::spaces::SpaceService;
use matrix_sdk_ui::sync_service::SyncService;
use tokio::sync::broadcast;

use crate::error::ClientError;
use crate::session::Session;

/// A logged-in Matrix client, wrapping `matrix-sdk`'s [`Client`] and the
/// `matrix-sdk-ui` [`SyncService`]/[`SpaceService`] used to drive sync,
/// room list, space, and timeline access.
pub struct MatrixClient {
    pub(crate) client: Client,
    pub(crate) sync_service: SyncService,
    pub(crate) space_service: SpaceService,
    pub(crate) homeserver_url: String,
}

/// Rejects a homeserver address that would carry credentials in the clear.
///
/// Loopback is exempt because nothing leaves the machine; that is what
/// `local-server/` and the mock-server tests use.
fn ensure_secure_transport(url: &Url) -> Result<(), ClientError> {
    let is_loopback = url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if url.scheme() == "https" || (url.scheme() == "http" && is_loopback) {
        Ok(())
    } else {
        Err(ClientError::InsecureHomeserver(
            url.host_str().unwrap_or("this address").to_owned(),
        ))
    }
}

async fn build_client(homeserver_url: &str, store_path: &Path) -> Result<Client, ClientError> {
    // Before any request: discovery over plain HTTP could itself be
    // tampered with. A bare server name does not parse as an `http` URL
    // and is always looked up over HTTPS by the SDK.
    let homeserver_url = homeserver_url.trim();
    if let Ok(url) = Url::parse(homeserver_url)
        && url.scheme() == "http"
    {
        ensure_secure_transport(&url)?;
    }

    // `server_name_or_homeserver_url` (not `homeserver_url`) accepts
    // either a bare server name or a full URL, assumes HTTPS, and does
    // `.well-known/matrix/client` discovery for the bare-name case —
    // without it, typing just a domain (e.g. `matrix.org`) into the
    // login screen failed to find the server; only a full
    // `https://matrix.org` worked.
    let client = Client::builder()
        .server_name_or_homeserver_url(homeserver_url)
        .sqlite_store(store_path, None)
        // Without this, an expired access token is handed back to the
        // caller as `M_UNKNOWN_TOKEN` and every request fails until the
        // user logs in again by hand. With it, the SDK refreshes the
        // token and retries the request, so a session with a refresh
        // token can outlive its short-lived access token.
        .handle_refresh_tokens()
        .build()
        .await?;
    // Again on the address discovery settled on: `.well-known` may name
    // an `http://` homeserver whatever scheme it was served over.
    ensure_secure_transport(&client.homeserver())?;
    Ok(client)
}

impl MatrixClient {
    /// Logs in with a username and password against `homeserver_url`,
    /// using `store_path` as the on-disk `matrix-sdk-sqlite` store
    /// directory (room state, E2EE keys, etc. — see `matrix-sdk-sqlite`'s
    /// own docs for what lives there).
    pub async fn login(
        homeserver_url: &str,
        user: &str,
        password: &str,
        store_path: &Path,
    ) -> Result<Self, ClientError> {
        let client = build_client(homeserver_url, store_path).await?;
        client
            .matrix_auth()
            .login_username(user, password)
            .initial_device_display_name("matrix-client")
            // A homeserver only issues a refresh token when asked; that
            // token is what lets the session survive past its first
            // access-token expiry. Asking for it here is also what makes
            // `build_client`'s automatic refresh possible at all.
            .request_refresh_token()
            .send()
            .await?;
        // The login response may move the client to another base URL.
        ensure_secure_transport(&client.homeserver())?;
        let sync_service = SyncService::builder(client.clone()).build().await?;
        let space_service = SpaceService::new(client.clone()).await;
        Ok(Self {
            client,
            sync_service,
            space_service,
            homeserver_url: homeserver_url.to_owned(),
        })
    }

    /// Rebuilds a client from a previously-saved [`Session`], without
    /// logging in again.
    pub async fn restore(store_path: &Path, session: Session) -> Result<Self, ClientError> {
        let homeserver_url = session.homeserver_url.clone();
        let client = build_client(&homeserver_url, store_path).await?;
        client.restore_session(session.into_auth_session()).await?;
        let sync_service = SyncService::builder(client.clone()).build().await?;
        let space_service = SpaceService::new(client.clone()).await;
        Ok(Self {
            client,
            sync_service,
            space_service,
            homeserver_url,
        })
    }

    /// Returns the current session for persistence, or `None` if somehow
    /// not logged in (shouldn't happen for a `MatrixClient` that exists at
    /// all, since both constructors require a successful login/restore).
    #[must_use]
    pub fn session(&self) -> Option<Session> {
        current_session(&self.client, &self.homeserver_url)
    }

    /// Streams a fresh [`Session`] every time `matrix-sdk` rotates the
    /// access/refresh tokens.
    ///
    /// Token rotation happens invisibly inside the SDK, and the rotated
    /// refresh token replaces the old one permanently — a caller that
    /// persists only the session it saw at login will eventually restore
    /// a dead token and log the user out. Subscribing here is how a
    /// caller keeps its stored [`Session`] in step with the client.
    ///
    /// Only rotation events produce an item; an expired/invalid session
    /// (`M_UNKNOWN_TOKEN`) is surfaced by the SDK as a login-again
    /// condition and has no new [`Session`] to hand out. If the caller
    /// falls behind, the missed rotations collapse into one current
    /// snapshot on the next read rather than replaying stale tokens.
    pub fn subscribe_to_session_updates(&self) -> impl Stream<Item = Session> + Send + use<> {
        session_updates(
            self.client.clone(),
            self.homeserver_url.clone(),
            self.client.subscribe_to_session_changes(),
        )
    }

    /// Returns the logged-in account's own display name, or `None` if
    /// none is set (the UI falls back to the user ID in that case, same
    /// as everywhere else display names are shown).
    pub async fn account_display_name(&self) -> Result<Option<String>, ClientError> {
        Ok(self.client.account().get_display_name().await?)
    }

    /// Revokes the session on the homeserver, not just locally.
    ///
    /// Clearing local state alone leaves the access token valid on the
    /// server until it expires, which is why this makes the real logout
    /// request. Sync is stopped before the request: a running sync would
    /// keep using the very token being revoked, and its failure would
    /// otherwise race the logout result.
    ///
    /// The caller must still clear its own persisted session/store files —
    /// this crate does not touch them (see `docs/ARCHITECTURE.md`). That
    /// is true whether the server call succeeds or fails: a network or
    /// dead-token error still means the caller should treat the session as
    /// gone locally, so the error is returned to let it proceed with that
    /// cleanup. Taking `self` makes "cannot be used afterwards" a
    /// compile-time guarantee rather than a convention.
    pub async fn logout(self) -> Result<(), ClientError> {
        self.sync_service.stop().await;
        self.client
            .matrix_auth()
            .logout()
            .await
            .map_err(matrix_sdk::Error::from)?;
        Ok(())
    }
}

/// Reads the client's current session in this crate's own shape, or `None`
/// when there is no Matrix session to snapshot.
///
/// The store is the single source of truth here for the same reason
/// `room.rs`'s snapshots re-read the room list: a missed rotation event
/// only ever means the old value is stale, never that re-reading gives a
/// wrong one.
fn current_session(client: &Client, homeserver_url: &str) -> Option<Session> {
    let auth_session = client.session()?;
    Session::from_auth_session(homeserver_url.to_owned(), auth_session).ok()
}

/// Maps `matrix-sdk`'s rotation broadcasts into this crate's [`Session`],
/// keeping SDK types out of the public API.
fn session_updates(
    client: Client,
    homeserver_url: String,
    mut changes: broadcast::Receiver<SessionChange>,
) -> impl Stream<Item = Session> {
    async_stream::stream! {
        loop {
            match changes.recv().await {
                Ok(SessionChange::TokensRefreshed) => {
                    if let Some(session) = current_session(&client, &homeserver_url) {
                        yield session;
                    }
                }
                // A dead session needs a new login, not a fresh token; there
                // is nothing persistable to emit.
                Ok(SessionChange::UnknownToken(_)) => {}
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    // Rotations are cumulative, so the current tokens are
                    // still the right thing to persist even after missing
                    // intermediate events.
                    tracing::warn!(
                        skipped,
                        "session update stream lagged; emitting the current session"
                    );
                    if let Some(session) = current_session(&client, &homeserver_url) {
                        yield session;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

/// Test-only helper shared by `room.rs`/`space.rs`'s mock-server tests.
///
/// Builds a `MatrixClient` straight from a `matrix-sdk` test client rather
/// than through [`MatrixClient::login`] — [`MatrixMockServer`]'s client is
/// already "logged in" to a synthetic test user, so there's no real
/// homeserver login flow to exercise here. Lives in this module (not a
/// `tests/` integration test) because `MatrixClient`'s fields are
/// `pub(crate)`, not public.
#[cfg(test)]
pub(crate) mod test_support {
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_ui::spaces::SpaceService;
    use matrix_sdk_ui::sync_service::SyncService;

    use super::MatrixClient;

    pub(crate) async fn test_client(server: &MatrixMockServer) -> MatrixClient {
        let client = server.client_builder().build().await;
        let sync_service = SyncService::builder(client.clone())
            .build()
            .await
            .expect("building a SyncService against a mock client never fails");
        let space_service = SpaceService::new(client.clone()).await;
        MatrixClient {
            client,
            sync_service,
            space_service,
            homeserver_url: server.uri(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use futures_util::StreamExt;
    use matrix_sdk::HttpError;
    use matrix_sdk::SessionChange;
    use matrix_sdk::ruma::{owned_device_id, owned_user_id};
    use matrix_sdk::test_utils::mocks::{LoginResponseTemplate200, MatrixMockServer};
    use serde_json::json;
    use tokio::sync::broadcast;

    use super::{MatrixClient, Url, build_client, ensure_secure_transport, session_updates};
    use crate::ClientError;
    use crate::client::test_support::test_client;
    use crate::session::Session;

    /// A fresh store directory per test: `sqlite_store` refuses to share
    /// one across clients, and the tests would otherwise collide.
    fn temp_store_path() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after 1970")
            .as_nanos();
        std::env::temp_dir().join(format!("matrix-client-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn plain_http_is_only_allowed_on_loopback() {
        for allowed in [
            "https://matrix.org",
            "http://localhost:6167",
            "http://127.0.0.1:6167",
            "http://[::1]:6167",
        ] {
            let url = Url::parse(allowed).expect("a valid URL");
            assert!(ensure_secure_transport(&url).is_ok(), "{allowed}");
        }
        for refused in [
            "http://matrix.org",
            "http://192.168.1.5:8008",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example",
            "ftp://matrix.org",
        ] {
            let url = Url::parse(refused).expect("a valid URL");
            assert!(ensure_secure_transport(&url).is_err(), "{refused}");
        }
    }

    // The refusal has to come before the password is sent anywhere.
    #[tokio::test]
    async fn login_refuses_a_plain_http_homeserver() {
        let store_path = temp_store_path();
        let result =
            MatrixClient::login("http://matrix.invalid", "test", "password", &store_path).await;

        assert!(matches!(result, Err(ClientError::InsecureHomeserver(_))));
        assert!(!store_path.exists(), "refused before the store was opened");
    }

    // An HTTPS or loopback lookup can still point at an `http://` server.
    #[tokio::test]
    async fn login_refuses_a_plain_http_server_named_by_discovery() {
        let server = MatrixMockServer::new().await;
        server.mock_versions().ok().mount().await;
        server
            .mock_well_known()
            .respond_with_code_and_json(
                200,
                json!({"m.homeserver": {"base_url": "http://matrix.invalid"}}),
            )
            .mount()
            .await;
        server.mock_login().ok().never().mount().await;

        let store_path = temp_store_path();
        let result = MatrixClient::login(&server.uri(), "test", "password", &store_path).await;
        assert!(result.is_err(), "the password must not be sent");
        let _ = std::fs::remove_dir_all(&store_path);
    }

    // Regression test for the missing `.request_refresh_token()`: the mock
    // only matches a login body carrying `"refresh_token": true`, and an
    // unmatched request fails the login outright. Without that call the
    // homeserver never issues a refresh token, so every session dies at
    // the first access-token expiry.
    #[tokio::test]
    async fn login_requests_a_refresh_token() {
        let server = MatrixMockServer::new().await;
        server.mock_versions().ok().mount().await;
        server
            .mock_login()
            .body_matches_partial_json(json!({"refresh_token": true}))
            .ok_with(
                LoginResponseTemplate200::new(
                    "access-token",
                    owned_device_id!("DEVICEID"),
                    owned_user_id!("@test:localhost"),
                )
                .refresh_token("refresh-token"),
            )
            .mount()
            .await;

        let store_path = temp_store_path();
        let client = MatrixClient::login(&server.uri(), "test", "password", &store_path)
            .await
            .expect("login must ask for a refresh token");

        let session = client.session().expect("login established a session");
        assert_eq!(session.access_token, "access-token");
        assert_eq!(session.refresh_token.as_deref(), Some("refresh-token"));

        drop(client);
        let _ = std::fs::remove_dir_all(&store_path);
    }

    // Regression test for the missing `.handle_refresh_tokens()`: on an
    // `M_UNKNOWN_TOKEN` the SDK either gives the error straight back
    // (handling disabled) or tries the refresh endpoint first. Refreshing
    // is deliberately left unmocked, so the handler's attempt ends in a
    // `RefreshToken` error — which is exactly what distinguishes the fixed
    // client from the old one.
    #[tokio::test]
    async fn build_client_attempts_automatic_token_refresh() {
        let server = MatrixMockServer::new().await;
        server.mock_versions().ok().mount().await;
        server
            .mock_who_am_i()
            .error_unknown_token(false)
            .mount()
            .await;

        let store_path = temp_store_path();
        let client = build_client(&server.uri(), &store_path)
            .await
            .expect("building a client against the mock server succeeds");

        let session = Session {
            homeserver_url: server.uri(),
            user_id: owned_user_id!("@test:localhost"),
            device_id: owned_device_id!("DEVICEID"),
            access_token: "1234".to_owned(),
            refresh_token: Some("refresh-token".to_owned()),
        };
        client
            .restore_session(session.into_auth_session())
            .await
            .expect("restoring the mock session succeeds");

        let error = client
            .whoami()
            .await
            .expect_err("the mocked access token is rejected");
        assert!(
            matches!(error, HttpError::RefreshToken(_)),
            "automatic refresh should have been attempted, got {error:?}"
        );

        drop(client);
        let _ = std::fs::remove_dir_all(&store_path);
    }

    // The rotation stream must hand callers this crate's `Session`, not
    // SDK token types, and must re-read the store after a refresh rather
    // than replaying the tokens captured at subscription time.
    #[tokio::test]
    async fn session_updates_emit_the_current_session_after_rotation() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;

        let (sender, receiver) = broadcast::channel(4);
        let mut updates = Box::pin(session_updates(client, server.uri(), receiver));

        sender
            .send(SessionChange::TokensRefreshed)
            .expect("the stream holds a receiver");

        let session = updates
            .next()
            .await
            .expect("a token rotation must yield a session");
        assert_eq!(session.access_token, "1234");
        assert_eq!(session.homeserver_url, server.uri());
    }

    // Regression test for a local-only logout: clearing local state never
    // told the homeserver to revoke the token, so it stayed valid forever.
    // `mock_logout` is mounted exactly once, so a logout that only touched
    // local state would leave the expectation unsatisfied and fail.
    #[tokio::test]
    async fn logout_revokes_the_session_on_the_homeserver() {
        let server = MatrixMockServer::new().await;
        server
            .mock_logout()
            .ok()
            .mock_once()
            .named("logout")
            .mount()
            .await;

        let client = test_client(&server).await;
        client
            .logout()
            .await
            .expect("logout should reach the server");
    }

    // A server-side logout can fail (network down, token already dead).
    // The caller still has to clear local state, so the failure must be
    // reported rather than swallowed, while `self` is consumed either way.
    #[tokio::test]
    async fn logout_propagates_a_failed_server_logout() {
        let server = MatrixMockServer::new().await;
        server
            .mock_logout()
            .error_unknown_token(false)
            .mock_once()
            .named("logout")
            .mount()
            .await;

        let client = test_client(&server).await;
        let error = client
            .logout()
            .await
            .expect_err("a rejected logout must be reported to the caller");
        assert!(
            matches!(error, ClientError::Sdk(_)),
            "a homeserver logout failure should surface as an SDK error, got {error:?}"
        );
    }
}
