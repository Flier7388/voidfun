//! A flat, serializable snapshot of the joined room list.

use futures_util::{Stream, StreamExt};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room, RoomState};
use serde::Serialize;
use tokio::sync::broadcast;

use crate::client::MatrixClient;
use crate::error::ClientError;

/// A joined room's identity and display name, as of the last sync.
///
/// Deliberately flat and `Serialize`-friendly: this is the shape that will
/// eventually cross the Flutter bridge, so it stays simple on purpose
/// rather than exposing `matrix-sdk`'s richer `Room` type directly.
#[derive(Debug, Clone, Serialize)]
pub struct RoomSummary {
    /// The room's ID, e.g. `!abc123:example.org`.
    pub room_id: String,
    /// The room's computed display name.
    pub display_name: String,
    /// The room's `m.room.topic`, or `None` when it has no topic.
    ///
    /// Absence is the common case — most rooms never set one — so it is
    /// modelled as `None` rather than collapsed into an empty string, which
    /// a reader could not tell apart from a deliberately empty topic.
    pub topic: Option<String>,
}

impl MatrixClient {
    /// Returns a snapshot of all currently-joined chat rooms.
    ///
    /// Excludes spaces (`m.space` rooms) — a space isn't a chat room, it's
    /// a container that groups other rooms, and has no timeline to read or
    /// send into. Listing it alongside real rooms here would let the UI
    /// open it like a chat. Space support (listing a space's own child
    /// rooms, nested navigation) is a separate, not-yet-built feature.
    ///
    /// Excludes DMs: they have their own list ([`MatrixClient::direct_rooms`])
    /// and were otherwise shown in both.
    ///
    /// This is a snapshot, not a live-updating list — the sync service
    /// (via [`MatrixClient::start_sync`]) keeps the underlying store
    /// current, but each call here re-reads it fresh rather than
    /// subscribing to updates. Reactive updates are deferred to whichever
    /// phase wires this into the Flutter bridge.
    pub async fn rooms(&self) -> Result<Vec<RoomSummary>, ClientError> {
        let mut summaries = Vec::new();
        for room in self.client.rooms() {
            if room.state() != RoomState::Joined || room.is_space() || room.is_dm() {
                continue;
            }
            let display_name = room.display_name().await?.to_string();
            summaries.push(RoomSummary {
                room_id: room.room_id().to_string(),
                display_name,
                topic: room.topic(),
            });
        }
        Ok(summaries)
    }

    /// Returns the current joined-room list, plus a stream that yields a
    /// fresh full snapshot every time it changes (join, leave, rename,
    /// etc.) — the reactive counterpart to [`MatrixClient::rooms`].
    ///
    /// Built on `matrix_sdk::Client::rooms_stream()`, the same low-level
    /// primitive `matrix-sdk-ui`'s own `RoomListService::entries()` uses
    /// internally — `RoomListService`'s own `entries_with_dynamic_adapters`
    /// was deliberately not used here: it's built for Element X's sorted,
    /// paginated, multi-filter room list UI, far more machinery than this
    /// app's flat unsorted list needs.
    ///
    /// `rooms_stream()` alone is *not* enough, which cost a real bug: see
    /// [`room_snapshots`] for why this also listens to
    /// `subscribe_to_all_room_updates()`.
    pub async fn subscribe_rooms(
        &self,
    ) -> (
        Vec<RoomSummary>,
        impl Stream<Item = Vec<RoomSummary>> + use<'_>,
    ) {
        let (items, diffs) = self.client.rooms_stream();
        let initial = summarize(items.into_iter(), RoomFilter::Chats).await;
        let snapshots = room_snapshots(
            self.client.clone(),
            diffs,
            self.client.subscribe_to_all_room_updates(),
            RoomFilter::Chats,
        );
        (initial, snapshots)
    }

    /// Returns a snapshot of all currently-joined direct-message rooms:
    /// 1:1 rooms flagged via the `m.direct` account data (`Room::is_dm`),
    /// not just any 2-member room. This is the Direct Messages tab's data
    /// source; [`MatrixClient::rooms`] deliberately leaves DMs out because
    /// they are listed here instead.
    pub async fn direct_rooms(&self) -> Result<Vec<RoomSummary>, ClientError> {
        let mut summaries = Vec::new();
        for room in self.client.rooms() {
            if room.state() != RoomState::Joined || !room.is_dm() {
                continue;
            }
            let display_name = room.display_name().await?.to_string();
            summaries.push(RoomSummary {
                room_id: room.room_id().to_string(),
                display_name,
                topic: room.topic(),
            });
        }
        Ok(summaries)
    }

    /// The DM-filtered counterpart to [`MatrixClient::subscribe_rooms`] —
    /// same live-updating snapshot stream, restricted to `Room::is_dm`
    /// rooms.
    pub async fn subscribe_direct_rooms(
        &self,
    ) -> (
        Vec<RoomSummary>,
        impl Stream<Item = Vec<RoomSummary>> + use<'_>,
    ) {
        let (items, diffs) = self.client.rooms_stream();
        let initial = summarize(items.into_iter(), RoomFilter::DirectMessages).await;
        let snapshots = room_snapshots(
            self.client.clone(),
            diffs,
            self.client.subscribe_to_all_room_updates(),
            RoomFilter::DirectMessages,
        );
        (initial, snapshots)
    }
}

/// Which joined rooms a snapshot should contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoomFilter {
    /// Chat rooms: everything joined except spaces and DMs — the same rule
    /// as [`MatrixClient::rooms`].
    Chats,
    /// Only rooms flagged as direct messages by the `m.direct` account
    /// data, as [`MatrixClient::direct_rooms`] does.
    DirectMessages,
}

impl RoomFilter {
    /// Whether `room` belongs in a snapshot built with this filter.
    fn accepts(self, room: &Room) -> bool {
        if room.state() != RoomState::Joined {
            return false;
        }
        match self {
            // DMs have their own list (`DirectMessages`), so leaving them
            // in here made each DM appear in both lists — seen on screen
            // 2026-12-10. Do not drop the `is_dm` check.
            Self::Chats => !room.is_space() && !room.is_dm(),
            Self::DirectMessages => room.is_dm(),
        }
    }

    /// Wording for the per-room warning logged when a display name can't
    /// be computed.
    fn skip_message(self) -> &'static str {
        match self {
            Self::Chats => "failed to compute room display name, skipping",
            Self::DirectMessages => "failed to compute DM room display name, skipping",
        }
    }
}

/// Yields a fresh full snapshot of the filtered room list every time
/// anything that could change it happens.
///
/// It listens to **two** independent sources, and needs both:
///
/// - `diffs`, from `Client::rooms_stream()`, fires when the room *list*
///   changes — a room joined, a room left.
/// - `updates`, from `Client::subscribe_to_all_room_updates()`, fires
///   once per sync response that carried updates for any room, which is
///   what catches changes to an *already-listed* room's state.
///
/// Only having the first one was a real, user-visible bug: on a first
/// login the store is empty, so a room enters the list the instant sync
/// first mentions it — before its `m.room.name`/heroes state has been
/// processed. `display_name()` therefore returned matrix-sdk's `Empty`
/// fallback, and since no list change ever followed, every room stayed
/// titled "Empty Room" until the app was restarted against a populated
/// store. Found 2026-12-09 against a real homeserver; see
/// `reports/2026-12-09-makepad-port-first-run.md`.
///
/// Both sources are treated purely as "something changed" triggers: the
/// snapshot is re-read from `client.rooms()`, the store being the single
/// source of truth, rather than from a locally diff-applied copy of the
/// list. That is also why a lagged broadcast receiver is not a problem
/// here — a dropped update only ever means a redundant re-read, never a
/// missed change, so it's handled like any other trigger instead of
/// being surfaced as an error.
///
/// Ends only when *both* sources are done; either one drying up on its
/// own leaves the other still driving updates.
fn room_snapshots<D>(
    client: Client,
    diffs: D,
    mut updates: broadcast::Receiver<RoomUpdates>,
    filter: RoomFilter,
) -> impl Stream<Item = Vec<RoomSummary>>
// The diff payload is deliberately ignored — see the doc comment above
// on both sources being treated as bare triggers — so this is generic
// over any stream rather than naming `Vec<VectorDiff<Room>>`.
where
    D: Stream,
{
    async_stream::stream! {
        let mut diffs = std::pin::pin!(diffs);
        let mut list_done = false;
        let mut updates_done = false;

        while !(list_done && updates_done) {
            tokio::select! {
                next = diffs.next(), if !list_done => {
                    if next.is_none() {
                        list_done = true;
                        continue;
                    }
                }
                received = updates.recv(), if !updates_done => {
                    match received {
                        Ok(_) => {}
                        // See this function's doc comment: a lagged
                        // receiver is just another trigger, since the
                        // snapshot is re-read from the store anyway.
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => {
                            updates_done = true;
                            continue;
                        }
                    }
                }
            }

            yield summarize(client.rooms().into_iter(), filter).await;
        }
    }
}

/// Builds a [`RoomSummary`] for every room in `rooms` that `filter`
/// accepts.
///
/// A display-name lookup failure is logged and that one room is skipped
/// rather than failing the whole snapshot — a transient per-room issue on
/// a live subscription shouldn't blank out every other room until the
/// next change arrives.
async fn summarize<I>(rooms: I, filter: RoomFilter) -> Vec<RoomSummary>
where
    I: Iterator<Item = Room>,
{
    let mut summaries = Vec::new();
    for room in rooms {
        if !filter.accepts(&room) {
            continue;
        }
        match room.display_name().await {
            Ok(display_name) => summaries.push(RoomSummary {
                room_id: room.room_id().to_string(),
                display_name: display_name.to_string(),
                // A topic is optional and its absence is normal, so it
                // must not affect whether the room is listed.
                topic: room.topic(),
            }),
            Err(error) => {
                tracing::warn!(
                    room_id = %room.room_id(),
                    %error,
                    "{}", filter.skip_message()
                );
            }
        }
    }
    summaries
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{RoomVersionId, room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::JoinedRoomBuilder;
    use matrix_sdk_test::event_factory::EventFactory;

    use crate::client::test_support::test_client;

    // Regression test for the bug the project owner found by hand: a space
    // showing up in the room list as if it were an openable chat (and
    // letting messages be sent into it).
    #[tokio::test]
    async fn rooms_excludes_spaces() {
        let server = MatrixMockServer::new().await;
        server.mock_room_state_encryption().plain().mount().await;

        let client = test_client(&server).await;
        let user_id = client.client.user_id().unwrap();
        let factory = EventFactory::new();

        let plain_room_id = room_id!("!plain:example.org");
        let space_room_id = room_id!("!space:example.org");

        server
            .sync_room(
                &client.client,
                JoinedRoomBuilder::new(plain_room_id)
                    .add_state_event(factory.create(user_id, RoomVersionId::V1)),
            )
            .await;
        server
            .sync_room(
                &client.client,
                JoinedRoomBuilder::new(space_room_id)
                    .add_state_event(factory.create(user_id, RoomVersionId::V1).with_space_type()),
            )
            .await;

        let rooms = client.rooms().await.unwrap();
        let ids: Vec<_> = rooms.iter().map(|r| r.room_id.as_str()).collect();

        assert_eq!(ids, vec![plain_room_id.as_str()]);
    }

    // A topic is optional and most rooms have none. A missing topic must
    // surface as `None` (not an empty string) and must not skip the room,
    // while a room that does have one reports it.
    #[tokio::test]
    async fn rooms_report_topic_and_tolerate_its_absence() {
        let server = MatrixMockServer::new().await;
        server.mock_room_state_encryption().plain().mount().await;

        let client = test_client(&server).await;
        let user_id = client.client.user_id().unwrap();
        let factory = EventFactory::new().sender(user_id);

        let with_topic = room_id!("!with-topic:example.org");
        let without_topic = room_id!("!without-topic:example.org");

        server
            .mock_sync()
            .ok_and_run(&client.client, |builder| {
                builder
                    .add_joined_room(
                        JoinedRoomBuilder::new(with_topic)
                            .add_state_event(factory.create(user_id, RoomVersionId::V1))
                            .add_state_event(factory.room_topic("a real topic")),
                    )
                    .add_joined_room(
                        JoinedRoomBuilder::new(without_topic)
                            .add_state_event(factory.create(user_id, RoomVersionId::V1)),
                    );
            })
            .await;

        let rooms = client.rooms().await.unwrap();

        let with = rooms
            .iter()
            .find(|r| r.room_id == with_topic.as_str())
            .expect("the room with a topic should still be listed");
        assert_eq!(with.topic.as_deref(), Some("a real topic"));

        let without = rooms
            .iter()
            .find(|r| r.room_id == without_topic.as_str())
            .expect("a missing topic must not skip the room");
        assert_eq!(without.topic, None);
    }

    // A DM is listed in the Direct Messages tab, so it must not also show
    // up in the plain room list — it used to appear in both.
    #[tokio::test]
    async fn chats_snapshot_excludes_direct_messages() {
        let server = MatrixMockServer::new().await;
        server.mock_room_state_encryption().plain().mount().await;

        let client = test_client(&server).await;
        let user_id = client.client.user_id().unwrap();
        let factory = EventFactory::new();
        let other_user = user_id!("@other:example.org");

        let plain_room_id = room_id!("!plain:example.org");
        let dm_room_id = room_id!("!dm:example.org");

        server
            .mock_sync()
            .ok_and_run(&client.client, |builder| {
                builder
                    .add_joined_room(
                        JoinedRoomBuilder::new(plain_room_id)
                            .add_state_event(factory.create(user_id, RoomVersionId::V1)),
                    )
                    .add_joined_room(
                        JoinedRoomBuilder::new(dm_room_id)
                            .add_state_event(factory.create(user_id, RoomVersionId::V1)),
                    )
                    .add_global_account_data(
                        factory
                            .direct()
                            .add_user(other_user.to_owned().into(), dm_room_id),
                    );
            })
            .await;

        let rooms = client.rooms().await.unwrap();
        let ids: Vec<_> = rooms.iter().map(|r| r.room_id.as_str()).collect();
        assert_eq!(ids, vec![plain_room_id.as_str()]);

        let (initial, _snapshots) = client.subscribe_rooms().await;
        let ids: Vec<_> = initial.iter().map(|r| r.room_id.as_str()).collect();
        assert_eq!(ids, vec![plain_room_id.as_str()]);

        let direct = client.direct_rooms().await.unwrap();
        let ids: Vec<_> = direct.iter().map(|r| r.room_id.as_str()).collect();
        assert_eq!(ids, vec![dm_room_id.as_str()]);
    }

    // Regression test for the "every room is called Empty Room on a first
    // login" bug found 2026-12-09 against a real homeserver. See
    // `room_snapshots`' doc comment for the mechanism.
    //
    // The scenario is specifically a room whose *name* arrives in a later
    // sync than the room itself, with no change to the room list in
    // between — which is what a first login on an empty store looks like.
    // The old implementation derived its snapshots from
    // `Client::rooms_stream()` alone, so after the initial snapshot it had
    // no trigger left and the name stayed frozen at the `Empty` fallback.
    #[tokio::test]
    async fn subscribe_rooms_refreshes_name_without_a_list_change() {
        use futures_util::StreamExt;
        use std::time::Duration;

        let server = MatrixMockServer::new().await;
        server.mock_room_state_encryption().plain().mount().await;

        let client = test_client(&server).await;
        let user_id = client.client.user_id().unwrap().to_owned();
        let factory = EventFactory::new().sender(&user_id);

        let room_id = room_id!("!unnamed:example.org");

        // First sync: the room exists, but carries no `m.room.name`.
        server
            .sync_room(
                &client.client,
                JoinedRoomBuilder::new(room_id)
                    .add_state_event(factory.create(&user_id, RoomVersionId::V1)),
            )
            .await;

        let (initial, snapshots) = client.subscribe_rooms().await;
        assert_eq!(initial.len(), 1, "the unnamed room should still be listed");
        assert_ne!(
            initial[0].display_name, "test room",
            "precondition: the name cannot be known yet, so this snapshot \
             must show the fallback — if it already showed the real name \
             the test would prove nothing"
        );

        // Second sync: the name state event lands. The room list itself is
        // unchanged — same single room, already joined.
        server
            .sync_room(
                &client.client,
                JoinedRoomBuilder::new(room_id).add_state_event(factory.room_name("test room")),
            )
            .await;

        let mut snapshots = std::pin::pin!(snapshots);
        let refreshed = tokio::time::timeout(Duration::from_secs(5), async {
            // More than one snapshot can arrive (both trigger sources may
            // fire for the same sync), so keep reading until the name
            // shows up rather than asserting on whichever comes first.
            while let Some(snapshot) = snapshots.next().await {
                if snapshot
                    .first()
                    .is_some_and(|r| r.display_name == "test room")
                {
                    return Some(snapshot);
                }
            }
            None
        })
        .await
        .expect("timed out waiting for a refreshed room-list snapshot")
        .expect("the snapshot stream ended without ever reporting the name");

        assert_eq!(refreshed[0].room_id, room_id.as_str());
        assert_eq!(refreshed[0].display_name, "test room");
    }

    // `direct_rooms` must only pick up rooms flagged via the `m.direct`
    // account data (what `Room::is_dm` checks), not every joined room.
    #[tokio::test]
    async fn direct_rooms_includes_only_dm_flagged_rooms() {
        let server = MatrixMockServer::new().await;
        server.mock_room_state_encryption().plain().mount().await;

        let client = test_client(&server).await;
        let user_id = client.client.user_id().unwrap();
        let factory = EventFactory::new();
        let other_user = user_id!("@other:example.org");

        let plain_room_id = room_id!("!plain:example.org");
        let dm_room_id = room_id!("!dm:example.org");

        server
            .mock_sync()
            .ok_and_run(&client.client, |builder| {
                builder
                    .add_joined_room(
                        JoinedRoomBuilder::new(plain_room_id)
                            .add_state_event(factory.create(user_id, RoomVersionId::V1)),
                    )
                    .add_joined_room(
                        JoinedRoomBuilder::new(dm_room_id)
                            .add_state_event(factory.create(user_id, RoomVersionId::V1)),
                    )
                    .add_global_account_data(
                        factory
                            .direct()
                            .add_user(other_user.to_owned().into(), dm_room_id),
                    );
            })
            .await;

        let rooms = client.direct_rooms().await.unwrap();
        let ids: Vec<_> = rooms.iter().map(|r| r.room_id.as_str()).collect();

        assert_eq!(ids, vec![dm_room_id.as_str()]);
    }
}
