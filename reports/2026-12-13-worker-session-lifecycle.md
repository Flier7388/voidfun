# Worker session persistence and logout

Addresses findings 1 and 2 in the 2026-12-12 joint audit.

Password login, startup restore and explicit restore register the SDK rotation receiver before sampling the current session. Installation writes that snapshot before the writer starts consuming events. Each replacement uses a temporary file in the session directory and an atomic rename. Logout cancels the writer and joins any in-flight save before local cleanup.

After stopping sync, closing the room and draining client subscriptions, the worker takes ownership of the client and calls its consuming logout method. A server rejection or transport error is logged and local cleanup proceeds. The warning records whether the SDK classified the error as an authorization rejection.

The Linux worker regression uses a temporary XDG data directory and a loopback mock homeserver. It rotates tokens, starts a second worker on the saved store, requires a second refresh on the same device, and exercises logout with HTTP 200 and 403. Run it with the other worker session tests using:

    nix develop ./nix#makepad --command cargo test --locked -p matrix-ui --lib matrix_worker::session_tests

Verification in the editing sandbox: the UI library tests compiled. The queued-rotation file test and 16 existing tests passed. The worker HTTP test stopped at mock server creation because the sandbox denied opening a listening socket. Restart and the two server responses still require execution in an environment permitting loopback.
