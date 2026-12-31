// SPDX-License-Identifier: CC0-1.0

//! What one channel remembers about the sends its `ClientRequestToken`s stood for.
//!
//! `SendChannelMessage` models a `ClientRequestToken` as its `@idempotencyToken`
//! (`smithy_query(query="operation", operation="SendChannelMessage")`), and a token stands
//! for the REQUEST it was first carried on: a replay of it is answered with what that first
//! send answered, and the same token carrying a different message is the modelled conflict
//! ([`super::TOKEN_CONFLICT_MESSAGE`]) rather than a second message. So EVERY accepted send
//! records one entry here — the rule this crate's other token-bearing operations keep —
//! whatever `Persistence` says about keeping the message itself: `Persistence` decides what
//! the channel's READERS report, not what a token stands for.
//!
//! That is why a record carries the whole answer rather than a pointer to a stored message:
//! a NON_PERSISTENT send is answered with a `MessageId`, a `Status` and a `SubChannelId`
//! while the channel keeps no message at all, so there is nothing to read the answer back
//! from ([`super::ChannelRecord::remember_unpersisted_message`]).

use std::collections::{HashMap, VecDeque};

use super::MAX_MESSAGES_PER_CHANNEL;

/// How many `SendChannelMessage` idempotency records one channel keeps.
///
/// Every ACCEPTED send records one, whether or not the channel goes on to keep the message,
/// so the ledger cannot be bounded by the messages alone: past this many records the OLDEST
/// is dropped, exactly as [`super::MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS`] bounds the
/// store-wide `CreateChannel` ledger and with the same consequence — a replay of a very old
/// send mints a new message instead of answering with the first one's id. The value is
/// [`MAX_MESSAGES_PER_CHANNEL`], so a channel never holds more send records than it could
/// hold messages. This emulator's own choice, not a modelled or documented service limit.
pub const MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL: usize = MAX_MESSAGES_PER_CHANNEL;

/// What the FIRST `SendChannelMessage` carrying a `ClientRequestToken` answered with, and
/// the fingerprint of the request it answered it for.
///
/// The request itself is kept as a [`super::request_fingerprint`], for the reason
/// [`super::RememberedRequest`] states.
#[derive(Debug, Clone)]
pub struct RememberedSend {
    /// The `MessageId` the first send minted and answered with, and a replay of it is
    /// answered with.
    pub message_id: String,
    /// The fingerprint of that first send ([`super::request_fingerprint`]).
    pub fingerprint: String,
    /// The `SubChannelId` the first send placed the message in, and `None` on a channel
    /// with no sub-channels — the value that send answered with.
    pub sub_channel_id: Option<String>,
    /// Whether that send PERSISTED its message, i.e. whether the channel keeps it: a
    /// replay of a persisted send is answered from the message the channel still holds,
    /// while a replay of a NON_PERSISTENT one is answered from this record alone.
    pub persisted: bool,
}

/// One channel's ledger of those records, keyed by `ClientRequestToken`.
///
/// Bounded like every other idempotency ledger in this slice: the oldest record is dropped
/// past [`MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL`], because a send records one per
/// accepted request and no operation in the API deletes one.
#[derive(Debug, Clone, Default)]
pub struct MessageIdempotencyLedger {
    /// `ClientRequestToken -> what the send it was first carried on answered with`.
    records: HashMap<String, RememberedSend>,
    /// The order those records were written in, so the oldest can be dropped first.
    order: VecDeque<String>,
}

impl MessageIdempotencyLedger {
    /// What an earlier send carrying `client_request_token` answered with, if the record is
    /// still held.
    #[must_use]
    pub fn remembered(&self, client_request_token: &str) -> Option<&RememberedSend> {
        self.records.get(client_request_token)
    }

    /// Record what this send answered with, dropping the oldest record once the ledger is
    /// at [`MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL`].
    pub fn remember(&mut self, client_request_token: String, record: RememberedSend) {
        if self
            .records
            .insert(client_request_token.clone(), record)
            .is_none()
        {
            self.order.push_back(client_request_token);
        }
        while self.order.len() > MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL {
            if let Some(oldest) = self.order.pop_front() {
                self.records.remove(&oldest);
            }
        }
    }

    /// Drop the record that named the message `message_id`, which is what every path that
    /// takes a message OUT of its channel does with it
    /// ([`super::ChannelRecord::remove_message`]): a token whose message is gone can mint
    /// another rather than resolve to a message no reader can see.
    pub fn forget_message(&mut self, message_id: &str) {
        let Self { records, order } = self;
        records.retain(|_, remembered| remembered.message_id != message_id);
        order.retain(|token| records.contains_key(token));
    }

    /// How many records this ledger holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether this ledger holds no record at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MessageIdempotencyLedger, RememberedSend, MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL,
    };

    /// A record of a send of `message_id`, kept or not as `persisted` says.
    fn record(message_id: &str, persisted: bool) -> RememberedSend {
        RememberedSend {
            message_id: message_id.to_string(),
            fingerprint: format!("fingerprint-of-{message_id}"),
            sub_channel_id: None,
            persisted,
        }
    }

    /// RULE: a record is held for the token it was written under, whether or not the send
    /// kept its message, and writing the same token again replaces that one record rather
    /// than adding a second.
    #[test]
    fn a_record_is_held_for_its_token_whatever_the_send_kept() {
        let mut ledger = MessageIdempotencyLedger::default();
        assert!(ledger.is_empty(), "a fresh ledger holds no record");
        for (case, persisted) in [("a kept message", true), ("an unkept message", false)] {
            let token = format!("token-of-{case}");
            ledger.remember(token.clone(), record(case, persisted));
            let remembered = ledger
                .remembered(&token)
                .unwrap_or_else(|| panic!("case {case:?}: the record must be held"));
            assert_eq!(
                (remembered.message_id.as_str(), remembered.persisted),
                (case, persisted),
                "case {case:?}: wrong record held, got {remembered:?}"
            );
        }
        assert_eq!(ledger.len(), 2, "each token holds one record");

        ledger.remember(
            "token-of-a kept message".to_string(),
            record("rewritten", true),
        );
        assert_eq!(
            (
                ledger.len(),
                ledger
                    .remembered("token-of-a kept message")
                    .map(|remembered| remembered.message_id.as_str())
            ),
            (2, Some("rewritten")),
            "writing one token again replaces its record rather than adding a second"
        );
    }

    /// RULE: the ledger forgets the record of a message taken out of its channel, and holds
    /// every other record — including those of sends whose message the channel never kept,
    /// which no message id names.
    #[test]
    fn forgetting_a_message_takes_only_its_own_record() {
        let mut ledger = MessageIdempotencyLedger::default();
        ledger.remember("kept".to_string(), record("m-kept", true));
        ledger.remember("gone".to_string(), record("m-gone", true));
        ledger.remember("unkept".to_string(), record("m-unkept", false));

        ledger.forget_message("m-gone");
        for (case, token, held) in [
            ("the message that is gone", "gone", false),
            ("the message still held", "kept", true),
            ("a send that kept nothing", "unkept", true),
        ] {
            assert_eq!(
                ledger.remembered(token).is_some(),
                held,
                "case {case:?}: wrong record state after the removal, ledger holds {}",
                ledger.len()
            );
        }
    }

    /// RULE: the ledger never holds more than its cap, and what it drops is the OLDEST
    /// record — so the records a caller wrote last are the ones a replay still finds.
    #[test]
    fn the_oldest_record_is_dropped_at_the_cap() {
        let mut ledger = MessageIdempotencyLedger::default();
        let cap = MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL;
        let past_cap = cap + 8;
        for index in 0..past_cap {
            ledger.remember(format!("token-{index}"), record(&format!("m-{index}"), false));
        }
        assert_eq!(
            ledger.len(),
            cap,
            "the ledger stays at its cap after {past_cap} records"
        );
        for (case, index, held) in [
            ("the first record written", 0, false),
            ("the last record dropped", past_cap - cap - 1, false),
            ("the oldest record kept", past_cap - cap, true),
            ("the last record written", past_cap - 1, true),
        ] {
            assert_eq!(
                ledger.remembered(&format!("token-{index}")).is_some(),
                held,
                "case {case:?}: record {index} must {} be held",
                if held { "" } else { "not" }
            );
        }
    }
}
