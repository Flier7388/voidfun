# Offline screen when the saved session cannot be restored (T8)

A restore that failed for a non-auth reason mounted no screen. The worker
now posts `RestoreFailed`; `App` shows the error and a Retry button
(`MatrixRequest::RetryRestore`). Also posted when the restore exceeds 30s
or the data directory cannot be made private. `session.json` and the
store are kept; an auth rejection still wipes them and shows the login.

Verified: clippy `-D warnings`, tests, build in `./nix#makepad`; under
Xvfb against a closed loopback port the offline screen renders and Retry
re-runs the restore. The auth-rejection branch is tested by passing the
verdict in: a restore sends no authenticated request to mock.

After review: "Sign in again" opens the login form, so a permanent
failure (server gone, damaged store, saved `http://` LAN session) no
longer needs files deleted by hand. A successful login replaces the old
session and its keys; a failed one brings them back.
