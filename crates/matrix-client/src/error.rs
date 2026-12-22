//! Unified error type for everything `matrix-client` returns.

use matrix_sdk::ruma::api::error::ErrorKind;

/// Everything that can go wrong in this crate's public API.
///
/// Wraps the several distinct error types `matrix-sdk` and `matrix-sdk-ui`
/// actually return (login, sync, room lookup, timeline, send) behind one
/// type so callers don't need to match on four different error enums.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// A `matrix-sdk` client-level error (login, restore, sending a
    /// message).
    #[error("matrix-sdk error: {0}")]
    Sdk(#[from] matrix_sdk::Error),
    /// Failed to build the `matrix-sdk` `Client` itself (homeserver
    /// discovery, opening the sqlite store, etc.).
    #[error("failed to build client: {0}")]
    ClientBuild(#[from] matrix_sdk::ClientBuildError),
    /// The homeserver would be reached over plain HTTP, which would put
    /// the password and the access token on the network in the clear.
    /// Only a loopback address is exempt (local test servers).
    #[error("refusing an unencrypted connection to {0}: use an https:// homeserver address")]
    InsecureHomeserver(String),
    /// Failed to read from the local `matrix-sdk-sqlite` store.
    #[error("store error: {0}")]
    Store(#[from] matrix_sdk::StoreError),
    /// Failed to parse a room ID string into a real `RoomId`.
    #[error("invalid room id {room_id:?}: {source}")]
    InvalidRoomId {
        /// The string that failed to parse.
        room_id: String,
        /// The underlying parse error.
        source: matrix_sdk::ruma::IdParseError,
    },
    /// The given room ID is not in this client's known room list.
    #[error("room {0} not found")]
    RoomNotFound(String),
    /// A `matrix-sdk-ui` sync-service-level error.
    #[error("sync service error: {0}")]
    SyncService(#[from] matrix_sdk_ui::sync_service::Error),
    /// A `matrix-sdk-ui` timeline-level error (building or paginating).
    #[error("timeline error: {0}")]
    Timeline(#[from] matrix_sdk_ui::timeline::Error),
    /// The client's current session isn't a plain username/password
    /// (`AuthSession::Matrix`) session — e.g. it's an OAuth session. This
    /// crate only ever performs username/password login itself, so this
    /// should not occur against a session this crate created.
    #[error("session is not a plain username/password session")]
    UnsupportedSession,
}

impl ClientError {
    /// Whether the homeserver answered `M_FORBIDDEN`: a wrong password at
    /// login, or an action the account may not take.
    #[must_use]
    pub fn is_forbidden(&self) -> bool {
        let Self::Sdk(error) = self else {
            return false;
        };
        matches!(error.client_api_error_kind(), Some(ErrorKind::Forbidden))
    }

    /// Whether the homeserver itself rejected the user's session.
    ///
    /// Only a direct client-API error with the `M_UNKNOWN_TOKEN` or
    /// `M_FORBIDDEN` code counts. The former is the spec's explicit "this
    /// access token is not valid" signal. The latter is broader, but a
    /// homeserver answering a session-bearing request with it is still
    /// rejecting the caller's credentials rather than failing to receive
    /// them.
    ///
    /// Everything else is deliberately reported as *not* an auth
    /// rejection: network, DNS, TLS, store, build, sync-service and
    /// unrecognised API errors, including a malformed response that
    /// merely looks like a Matrix error. The caller uses this to decide
    /// whether to wipe a saved session. A false negative leaves a dead
    /// session in place for one more attempt, which is recoverable; a
    /// false positive logs the user out because their connection
    /// blipped, which is not.
    #[must_use]
    pub fn is_auth_rejection(&self) -> bool {
        let Self::Sdk(error) = self else {
            return false;
        };

        matches!(
            error.client_api_error_kind(),
            Some(ErrorKind::UnknownToken(_) | ErrorKind::Forbidden)
        )
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::client::uiaa::UiaaResponse;
    use matrix_sdk::ruma::api::error::{
        Error as RumaApiError, ErrorBody, FromHttpResponseError, StandardErrorBody,
        UnknownTokenErrorData,
    };
    use matrix_sdk::ruma::exports::http::StatusCode;
    use matrix_sdk::{ClientBuildError, Error as SdkError, HttpError, StoreError};

    use super::ClientError;

    fn matrix_api_rejection(kind: matrix_sdk::ruma::api::error::ErrorKind) -> ClientError {
        let body = StandardErrorBody::new(kind, "server says no".to_owned());
        let response = RumaApiError::new(StatusCode::UNAUTHORIZED, ErrorBody::Standard(body));
        let http = HttpError::Api(Box::new(FromHttpResponseError::Server(
            UiaaResponse::MatrixError(response),
        )));
        ClientError::Sdk(SdkError::Http(Box::new(http)))
    }

    #[test]
    fn unknown_token_is_an_auth_rejection() {
        let error = matrix_api_rejection(matrix_sdk::ruma::api::error::ErrorKind::UnknownToken(
            UnknownTokenErrorData::new(),
        ));

        assert!(error.is_auth_rejection());
    }

    #[test]
    fn forbidden_is_an_auth_rejection() {
        let error = matrix_api_rejection(matrix_sdk::ruma::api::error::ErrorKind::Forbidden);

        assert!(error.is_auth_rejection());
    }

    #[test]
    fn transport_error_is_not_an_auth_rejection() {
        let reqwest_error = matrix_sdk::reqwest::Client::new()
            .get("http://")
            .build()
            .expect_err("an empty URL cannot be turned into a request");
        let error = ClientError::Sdk(SdkError::Http(Box::new(HttpError::Reqwest(reqwest_error))));

        assert!(!error.is_auth_rejection());
    }

    #[test]
    fn well_known_discovery_failure_is_not_an_auth_rejection() {
        // 2026-12-10: the owner's homeserver answered `.well-known` with a
        // transient 502, whose non-Matrix body fails to deserialize. That is
        // a discovery failure, not the server rejecting the session, and it
        // must never justify wiping the saved session.
        let body_error = serde_json::from_str::<serde_json::Value>("<html>502 Bad Gateway</html>")
            .expect_err("an HTML error page is not JSON");
        let discovery = FromHttpResponseError::Deserialization(body_error.into());
        let error = ClientError::ClientBuild(ClientBuildError::AutoDiscovery(Box::new(discovery)));

        assert!(!error.is_auth_rejection());
    }

    #[test]
    fn store_error_is_not_an_auth_rejection() {
        let error = ClientError::Store(StoreError::StoreLocked);

        assert!(!error.is_auth_rejection());
    }
}
