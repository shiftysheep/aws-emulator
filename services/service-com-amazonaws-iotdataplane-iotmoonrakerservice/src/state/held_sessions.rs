// SPDX-License-Identifier: CC0-1.0

//! WHICH client ids this plane holds a SESSION for, and which it only holds the CONNECTION
//! information of.
//!
//! The broker keeps one record per client id: the connection it last served, and the session
//! that connection opened. The two have different lifetimes, and the operations of this plane
//! read different halves of it.
//!
//! * The CONNECTION information — that the client is connected or disconnected, since when,
//!   and why — is reported for as long as the model says a disconnected client's information is
//!   (`GetConnectionResponse$disconnectedSince`), whatever session kind that connection asked
//!   for. `GetConnection` answers from it.
//! * The SESSION is what the operations ABOUT a session read: the topic filters it subscribes
//!   to, the queue a delivery joins, the state a caller cleans. MQTT keeps such a session only
//!   while the connection is open, unless the CONNECT asked for a PERSISTENT one — "a list of
//!   all subscriptions for MQTT clients with active sessions, including offline clients with
//!   persistent sessions" is exactly that half — and a caller may delete one outright
//!   (`DeleteConnection` with `cleanSession`, which "delete[s] all session information,
//!   including subscriptions and queued messages").
//!
//! So a client id can be one this plane reports a connection for and holds no session under,
//! and an operation about the session then answers the family's shared not-found condition
//! ([`crate::state::CLIENT_NOT_FOUND`]) rather than an empty page — which is what lets a caller
//! tell a session that was cleaned up from a connected client subscribed to nothing.
//!
//! The sessions this plane DELETED are its own record, because deleting one is an act of this
//! plane rather than of the broker: [`DeletedSessions`] holds them, keyed by client id and
//! naming the session by the identifier it was opened under, so a later connection of that
//! client id — a second session, with an identifier of its own — is untouched by the mark the
//! first one left. The record is dropped as soon as the broker no longer reports the client id
//! it belongs to, which is what bounds it by the broker's own session-table ceiling.

use std::collections::BTreeMap;

use ::service_common::iot_mqtt_broker::{MqttBrokerState, MqttSession};

/// The sessions this plane deleted: the identifier of the deleted session, by the client id it
/// belonged to.
///
/// Held on this service's own store ([`crate::state::ComAmazonawsIotdataplaneIotmoonrakerserviceState`]).
#[derive(Debug, Default)]
pub struct DeletedSessions {
    deleted: BTreeMap<String, String>,
}

impl DeletedSessions {
    /// The session this plane deleted for `client_id`, by its identifier, and `None` for a
    /// client id whose session it has not deleted.
    #[must_use]
    pub fn of(&self, client_id: &str) -> Option<&str> {
        self.deleted.get(client_id).map(String::as_str)
    }

    /// Record that the session `session_identifier` of `client_id` was deleted, and forget
    /// every record whose client id `broker` no longer reports.
    ///
    /// The forgetting is what bounds this record: it holds at most one entry per client id the
    /// broker's own session table holds, so a sequence of deletes under fresh client ids cannot
    /// size this store.
    pub fn remember(
        &mut self,
        client_id: &str,
        session_identifier: &str,
        broker: &MqttBrokerState,
    ) {
        self.deleted
            .retain(|held, _| broker.sessions.contains_key(held));
        self.deleted
            .insert(client_id.to_string(), session_identifier.to_string());
    }
}

/// Whether the broker holds a SESSION under this record, where `deleted` is the session this
/// plane deleted for that client id ([`DeletedSessions::of`]).
///
/// A connected client has one. Past the connection, only a client that asked for a persistent
/// session does, and only while nothing deleted it: a clean session is discarded when its
/// connection ends, and a deleted one ends just as its own connection would have ended it.
#[must_use]
pub fn session_is_held(session: &MqttSession, deleted: Option<&str>) -> bool {
    session.connected
        || !(session.clean_session || deleted == Some(session.session_identifier.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::service_common::iot_mqtt_broker::DISCONNECT_INFORMATION_RETENTION_MILLIS;

    /// One session the rule is read over.
    struct Row {
        case: &'static str,
        /// The session kind the CONNECT asked for.
        clean_session: bool,
        /// Whether the client's network connection is still open.
        connected: bool,
        /// Whether a caller deleted this session.
        deleted: bool,
        /// How long ago the connection closed, for a client that is gone.
        ago_millis: i64,
        /// Whether the broker then holds a session under that client id.
        holds_a_session: bool,
    }

    /// The rows span what the rule generalises over: the session kind, whether the connection
    /// is open, whether a caller deleted the session, and how long ago the connection closed —
    /// inside the window a disconnected client's information is reported for, and at it.
    const ROWS: &[Row] = &[
        Row {
            case: "a connected persistent session",
            clean_session: false,
            connected: true,
            deleted: false,
            ago_millis: 0,
            holds_a_session: true,
        },
        Row {
            case: "a connected clean session",
            clean_session: true,
            connected: true,
            deleted: false,
            ago_millis: 0,
            holds_a_session: true,
        },
        Row {
            case: "a persistent session that closed a moment ago",
            clean_session: false,
            connected: false,
            deleted: false,
            ago_millis: 1_000,
            holds_a_session: true,
        },
        Row {
            case: "a persistent session that closed a moment ago and was deleted",
            clean_session: false,
            connected: false,
            deleted: true,
            ago_millis: 1_000,
            holds_a_session: false,
        },
        Row {
            case: "a clean session that closed a moment ago",
            clean_session: true,
            connected: false,
            deleted: false,
            ago_millis: 1_000,
            holds_a_session: false,
        },
        Row {
            case: "a clean session that closed a moment ago and was deleted",
            clean_session: true,
            connected: false,
            deleted: true,
            ago_millis: 1_000,
            holds_a_session: false,
        },
        Row {
            case: "a persistent session at the end of the reporting window",
            clean_session: false,
            connected: false,
            deleted: false,
            ago_millis: DISCONNECT_INFORMATION_RETENTION_MILLIS,
            holds_a_session: true,
        },
    ];

    /// The instant the rows are read at.
    const NOW: i64 = 1_700_000_000_000;

    /// The session a row describes, with the identifier its connection opened it under.
    fn session_of(row: &Row) -> MqttSession {
        let mut session = MqttSession {
            client_id: format!("client-of-{}", row.case.replace(' ', "-")),
            session_identifier: format!("session-of-{}", row.case.replace(' ', "-")),
            clean_session: row.clean_session,
            connected: row.connected,
            disconnected_since_millis: if row.connected {
                0
            } else {
                NOW - row.ago_millis
            },
            ..MqttSession::default()
        };
        session.subscriptions.insert("orders/+".to_string(), 1);
        session
    }

    #[test]
    fn only_a_persistent_session_nothing_deleted_outlives_its_connection() {
        for row in ROWS {
            let session = session_of(row);
            let deleted = row.deleted.then(|| session.session_identifier.clone());
            assert_eq!(
                session_is_held(&session, deleted.as_deref()),
                row.holds_a_session,
                "case {:?}: expected the broker to hold a session: {}",
                row.case,
                row.holds_a_session
            );
        }
    }

    #[test]
    fn a_deletion_marks_the_session_it_was_asked_about_and_no_later_one() {
        let mut deleted = DeletedSessions::default();
        let mut broker = MqttBrokerState::default();
        let client_id = "returning-client";
        let first = MqttSession {
            client_id: client_id.to_string(),
            session_identifier: "the-session-that-was-deleted".to_string(),
            ..MqttSession::default()
        };
        broker.sessions.insert(client_id.to_string(), first.clone());
        deleted.remember(client_id, &first.session_identifier, &broker);
        assert!(
            !session_is_held(&first, deleted.of(client_id)),
            "expected the deleted session to hold nothing"
        );

        // The client returns: a second session under the same client id, with an identifier of
        // its own, which the mark the first one left does not name.
        let mut second = first.clone();
        second.session_identifier = "the-session-the-client-just-opened".to_string();
        second.subscriptions.insert("orders/+".to_string(), 1);
        assert!(
            session_is_held(&second, deleted.of(client_id)),
            "expected the session the client opened after the deletion to be its own"
        );

        // The record is dropped as soon as the broker no longer reports that client id, so it
        // cannot grow past the broker's own session table.
        broker.sessions.remove(client_id);
        let elsewhere = MqttSession {
            client_id: "another-client".to_string(),
            session_identifier: "another-session".to_string(),
            ..MqttSession::default()
        };
        broker
            .sessions
            .insert(elsewhere.client_id.clone(), elsewhere.clone());
        deleted.remember(
            &elsewhere.client_id,
            &elsewhere.session_identifier,
            &broker,
        );
        assert_eq!(
            deleted.of(client_id),
            None,
            "expected the record of a client id the broker no longer reports to be forgotten"
        );
        assert_eq!(
            deleted.of(&elsewhere.client_id),
            Some(elsewhere.session_identifier.as_str()),
            "expected the session just deleted to be the one recorded"
        );
    }
}
