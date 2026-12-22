# Security

The project owner has flagged that this project's final work will get a
strict, dedicated security review. The notes below are the policy that
review will be checked against — keep this file in sync with what's
actually true in the code, not what's aspirational.

## E2EE and storage: delegated, not reimplemented
There is no cryptography in this repo. Olm/Megolm, device keys and the
SQLite message/crypto store belong to `matrix-sdk` and `matrix-sdk-sqlite`,
used unmodified.

What this repo does own is where those files live
(`crates/matrix-ui/src/matrix_worker.rs`):

- `session.json` holds the access and refresh tokens, `store/` the SDK's
  databases. **Both are unencrypted on disk.** The only protection is the
  data directory's mode, 0700 on Unix (set on creation, tightened at every
  start if an older version left it wider), and the user profile's ACLs on
  Windows. Encryption with a key from the OS keyring is an open 0.2.0 item
  in `ROADMAP.md`; until then, anything running as the same user, and any
  unencrypted backup, can read the keys.
- With no application data directory, a random private temporary directory
  is used, never a guessable name under `/tmp`.
- If the directory cannot be created or made private (including one owned by
  another user), nothing is written and login is refused before the password
  is sent.
- Logout deletes the session file and any earlier session set aside, asks the homeserver to revoke the token
  (at most 10 seconds), then deletes the store. An offline logout therefore
  leaves the token valid on the server until another client removes the
  device. The login screen says so whenever the server did not confirm, and
  names any local data that could not be deleted.
- A logout cut short by closing the app is finished on the next start.
- A stored session is deleted only by a logout, by the homeserver rejecting
  it, or by a *successful* new login whose own session has been saved. The last case does not revoke the
  replaced device's token on the server.

**Accepted, not implemented yet** (owner, 2026-12-23): the planned keyring
storage uses `keyring` 3.6.3, which creates Windows Credential Manager entries
with `CRED_PERSIST_ENTERPRISE`, with no option to change it. On a domain
account with a roaming profile the tokens and the database key therefore
travel to the user's other machines.

## Transport
`matrix-client` refuses to send a password or token over plain HTTP: the
homeserver address is checked as typed, after `.well-known` discovery and
after login. Only loopback is exempt, for `local-server/` and the tests.
TLS is rustls; `openssl-sys` is banned in `deny.toml`.

## What other people can put on screen
Display names are chosen by their owners. `safe_display_name`
(`crates/matrix-client/src/member.rs`) strips control, bidirectional and
zero-width characters and appends the user ID when a name is shared by
several members of the room.

**Not there yet:** no device verification and no indicator of whether a
room or message is encrypted (both 0.2.0).

## Secrets in logs
`Session`'s `Debug` redacts both tokens. Keep it hand-written: the type is
carried inside other `Debug` types.

## `unsafe` policy
Workspace-wide `unsafe_code = "deny"` (see root `Cargo.toml`). `matrix-core`,
`matrix-storage`, `feedback-dto`, and `matrix-client` additionally carry
`#![forbid(unsafe_code)]` — no exception is possible in those crates
without editing the crate root itself. `matrix-ui` has no exceptions today; if
one becomes necessary it must be narrow, per-item and commented.

## Dependency supply chain
`cargo deny check` (licenses/bans/sources/advisories) and `cargo audit`
both run in CI (`.github/workflows/ci.yml`) against the committed
`Cargo.lock`. `deny.toml` currently allows **no** git dependencies
(`sources.allow-git = []`) and denies unpinned wildcard version
requirements (`bans.wildcards = "deny"`) — the moment either of those needs
to change for a real reason, that change must come with a comment in
`deny.toml` explaining exactly why, the same way the exceptions below
are documented.

`matrix-sdk` **0.20.1 is a security floor** (2026-12-22): 0.19.1 carries
RUSTSEC-2026-0699 to 0704, among them messages sent unencrypted in a newly
created encrypted room and forged verification. The same upgrade closed the
earlier `libsqlite3-sys` exception (RUSTSEC-2026-0459).

Exceptions in force, all transitive or without a fixed version:
- **License**: `xxhash-rust` (BSL-1.0, via `matrix-sdk-base`).
- **Advisories**, "unmaintained" only, no vulnerability: `chrono`
  (RUSTSEC-2026-0543), `fxhash` (RUSTSEC-2025-0057) and `ttf-parser`
  (RUSTSEC-2026-0192), the last two via Makepad.

Re-verify them on every `matrix-sdk` or Makepad version bump. CI actions
are pinned to version tags, not commit hashes.

## Matrix-sdk / server compatibility 
See `docs/ARCHITECTURE.md`'s matching section — the compatibility checks
listed there (sliding sync/MSC support, `matrix-sdk-sqlite` schema
forward-compatibility, E2EE device-verification flows) are security-
relevant, not just functional: a homeserver mismatch in any of them can
silently degrade E2EE guarantees rather than just break a feature visibly.

## Owner-facing report/feedback feature
Not designed yet. Per the project owner: a report (scored 0–10, with notes
on what to fix/add/remove) delivered as a Matrix message to a specific
user, triggered from a button in the app. Whatever this becomes, treat the
"which Matrix account/room it sends to" configuration as sensitive
(credentials or a hardcoded recipient ID are both review-worthy) and do not
let it reuse or leak the active user's own E2EE session state.
