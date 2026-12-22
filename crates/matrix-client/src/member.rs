//! A room's joined member list, grouped by admin/regular status.

use matrix_sdk::RoomMemberships;
use matrix_sdk::room::RoomMemberRole;
use matrix_sdk::ruma::RoomId;
use serde::Serialize;

use crate::client::MatrixClient;
use crate::error::ClientError;

/// A joined room member's identity, as of the last sync.
#[derive(Debug, Clone, Serialize)]
pub struct RoomMemberSummary {
    /// The member's fully-qualified user ID.
    pub user_id: String,
    /// The member's display name, falling back to their user ID's
    /// localpart if none is set (`matrix-sdk`'s own `RoomMember::name()`
    /// behavior). Already passed through [`safe_display_name`].
    pub display_name: String,
    /// `true` for moderators, administrators, and creators (power level
    /// 50+), matching `design/index.html`'s two-group "Admins"/"Members"
    /// member-drawer split — finer-grained role distinctions aren't
    /// surfaced yet since the design only has two buckets.
    pub is_admin: bool,
}

/// Makes a display name safe to use as the only thing identifying someone.
///
/// Anyone can set any display name, so two impersonation tricks have to be
/// undone before one is shown on its own:
///
/// - control, bidirectional-override and zero-width characters are
///   dropped: they reorder or hide text, and a newline can forge a row.
///   The zero-width joiner stays, because emoji sequences need it;
/// - a name shared by several members of the room gets the user ID
///   appended, as the Matrix specification asks of clients.
///
/// `None` when nothing visible is left, so the caller falls back to the ID.
pub(crate) fn safe_display_name(name: &str, user_id: &str, ambiguous: bool) -> Option<String> {
    let cleaned: String = name
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    *c,
                    '\u{061C}'
                        | '\u{200B}'
                        | '\u{200E}'
                        | '\u{200F}'
                        | '\u{2028}'..='\u{202E}'
                        | '\u{2060}'..='\u{2069}'
                        | '\u{FEFF}'
                )
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        None
    } else if ambiguous {
        Some(format!("{cleaned} ({user_id})"))
    } else {
        Some(cleaned.to_owned())
    }
}

impl MatrixClient {
    /// Returns the given room's joined members.
    pub async fn room_members(&self, room_id: &str) -> Result<Vec<RoomMemberSummary>, ClientError> {
        let room_id = RoomId::parse(room_id).map_err(|source| ClientError::InvalidRoomId {
            room_id: room_id.to_owned(),
            source,
        })?;
        let room = self
            .client
            .get_room(&room_id)
            .ok_or_else(|| ClientError::RoomNotFound(room_id.to_string()))?;
        let members = room.members(RoomMemberships::JOIN).await?;
        Ok(members
            .into_iter()
            .map(|member| RoomMemberSummary {
                user_id: member.user_id().to_string(),
                display_name: safe_display_name(
                    member.name(),
                    member.user_id().as_str(),
                    member.name_ambiguous(),
                )
                .unwrap_or_else(|| member.user_id().to_string()),
                is_admin: !matches!(
                    member.suggested_role_for_power_level(),
                    RoomMemberRole::User
                ),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::safe_display_name;

    const ID: &str = "@eve:example.org";

    #[test]
    fn an_ordinary_name_is_unchanged() {
        for name in ["Алиса", "Bob 💕", "👩\u{200D}💻 dev"] {
            assert_eq!(
                safe_display_name(name, ID, false).as_deref(),
                Some(name),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_shared_name_carries_the_user_id() {
        assert_eq!(
            safe_display_name("Alice", ID, true).as_deref(),
            Some("Alice (@eve:example.org)")
        );
    }

    #[test]
    fn invisible_and_reordering_characters_are_dropped() {
        assert_eq!(
            safe_display_name("\u{202E}Ali\u{200B}ce\n", ID, false).as_deref(),
            Some("Alice")
        );
        assert_eq!(safe_display_name("\u{200B}\u{2066} ", ID, false), None);
    }
}
