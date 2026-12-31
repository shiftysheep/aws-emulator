// SPDX-License-Identifier: CC0-1.0

//! What this service remembers about the requests its `@idempotencyToken`s stood for.
//!
//! A token stands for ONE request: a replay of it is answered the way the first one was
//! answered, and the same token carrying a DIFFERENT request is the modelled conflict rather
//! than a second write. Remembering that takes a record — what the first request answered
//! with, and enough of that request to tell a replay of it from a different one
//! ([`RememberedRequest`]) — and nothing in the API deletes such a record, so every ledger of
//! them needs a bound of its own or a caller could grow it without limit.
//!
//! [`IdempotencyLedger`] is that one ledger type, and it takes its bound as a parameter
//! rather than reading one constant: an eviction costs the caller something DIFFERENT in each
//! ledger, so each ledger states its own bound, at the record it bounds, next to the
//! consequence losing that record has. An evicted CREATE record costs a replay the answer it
//! would have been given and the caller mints a second resource instead; a
//! `ChannelFlowCallback` record has no second resource to mint, so losing it turns a retry
//! into a terminal client error — which is why that ledger is kept per CHANNEL
//! ([`MAX_FLOW_CALLBACK_IDEMPOTENCY_RECORDS_PER_CHANNEL`]) rather than store-wide.

use std::borrow::Borrow;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// How many `CreateChannel` idempotency records this emulator keeps.
///
/// The records are the emulator's own bookkeeping rather than an emulated resource, and
/// no operation in the API deletes one, so the map needs a bound of its own or a caller
/// could grow it without limit: past this many records the OLDEST is dropped. The
/// consequence is that a replay of a very old `CreateChannel` mints a new channel
/// instead of answering with the first one's ARN — the replay still succeeds. A record is a
/// `ChimeArn` (modelled `len 5..1600`) keyed by an `AppInstanceArn` (1600) and a
/// `ClientRequestToken` (modelled `len 2..64`), so 4096 records bound this map at about
/// 13 MiB. This emulator's own choice, not a modelled or documented service limit.
pub const MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS: usize = 4096;

/// How many `CreateChannelFlow` idempotency records this emulator keeps.
///
/// Bounded like [`MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS`], for the same reason, at the same
/// size and with the same consequence: a replay of a very old `CreateChannelFlow` mints a new
/// channel flow instead of answering with the first one's ARN, and that replay still
/// succeeds.
pub const MAX_CREATE_CHANNEL_FLOW_IDEMPOTENCY_RECORDS: usize =
    MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS;

/// How many `ChannelFlowCallback` idempotency records ONE CHANNEL keeps.
///
/// Losing a callback record does not cost a caller what losing a create record costs it.
/// A `ChannelFlowCallback` APPLIES a processor's answer to a message that is still being
/// processed, and there is no second resource for a retry to mint: once the record is gone
/// the retry no longer answers from it but reaches the gates instead, where it finds the
/// message already settled — or, after a denial, gone from the channel altogether — and is
/// refused a terminal client error rather than answered the way the first callback was.
///
/// So these records are kept on the CHANNEL the callbacks were addressed to, bounded per
/// channel: callbacks to other channels can never cost a channel its own records, and the
/// records are reclaimed when the channel is, at which point every call addressed to that ARN
/// — a first callback as much as a retry — is refused as an unresolvable channel anyway. The
/// value is [`super::MAX_MESSAGES_PER_CHANNEL`], so a channel never holds more callback
/// records than it could hold messages for a callback to answer for, and the whole store holds
/// no more of them than the channels it may hold ([`super::MAX_STORED_CHANNELS`]) times this —
/// the same per-channel bound, and so the same worst case, as the send ledger each channel
/// already carries ([`super::MAX_MESSAGE_IDEMPOTENCY_RECORDS_PER_CHANNEL`]). Past this many
/// the OLDEST is dropped, and the consequence of that eviction is the terminal client error
/// stated above, for a retry of a callback that old. This emulator's own choice, not a
/// modelled or documented service limit.
pub const MAX_FLOW_CALLBACK_IDEMPOTENCY_RECORDS_PER_CHANNEL: usize =
    super::MAX_MESSAGES_PER_CHANNEL;

/// What the FIRST request carrying an `@idempotencyToken` produced, and the fingerprint of
/// the request that produced it.
///
/// One token stands for one request ([`super::TOKEN_CONFLICT_MESSAGE`]), so answering a
/// replay takes BOTH: the result to hand back, and enough of the first request to tell a
/// replay of it from a different request carrying the same token. The request is kept as a
/// [`request_fingerprint`] rather than as its members, so a remembered record is a fixed
/// size however large the request was and nothing the caller sent is held a second time.
#[derive(Debug, Clone)]
pub struct RememberedRequest {
    /// What the first request returned and a replay of it is answered with: the ARN of the
    /// resource it minted, or the id of the message it appended or settled.
    pub result: String,
    /// The fingerprint of that first request ([`request_fingerprint`]).
    pub fingerprint: String,
}

/// A fixed-size fingerprint of a rendered request, so what one remembered idempotency
/// record holds can never be request-sized however large the request was.
///
/// The caller renders every member of the request that DETERMINES the resource, with
/// modelled defaults already resolved and every map rendered in sorted-key order (a map's
/// iteration order is no part of its value, while a list's own order is). Two requests that
/// differ in any of those members therefore fingerprint differently, which is what deciding
/// a replay from a reused token needs. The mixing is SHA-256 from the maintained `sha2`
/// crate — the same one every id this service mints is drawn from — so a caller-supplied
/// value, including a `@sensitive` one, is not recoverable from what is stored.
pub fn request_fingerprint(rendered: &str) -> String {
    ::hex::encode(<sha2::Sha256 as sha2::Digest>::digest(rendered.as_bytes()))
}

/// The ledger of those records, keyed by whatever identifies one token's request inside the
/// scope the ledger is kept in, and bounded at `CAP` records.
///
/// One type for every operation in this slice that models such a token, so the eviction
/// ORDER is written once — the oldest record is dropped, because no operation in the API
/// deletes one and the map would otherwise grow with the request stream — while the BOUND
/// stays with each ledger: `CAP` is that ledger's own, stated beside the consequence its own
/// eviction has.
#[derive(Debug, Clone)]
pub struct IdempotencyLedger<K, const CAP: usize> {
    /// `key -> what the request it first stood for produced`.
    records: HashMap<K, RememberedRequest>,
    /// The order those records were written in, so the oldest can be dropped first.
    order: VecDeque<K>,
}

/// An empty ledger, whatever its key and its bound — a derived `Default` would ask the KEY to
/// be `Default` too, which the keys a ledger here is read by are not.
impl<K, const CAP: usize> Default for IdempotencyLedger<K, CAP> {
    fn default() -> Self {
        Self {
            records: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}

impl<K: Eq + Hash + Clone, const CAP: usize> IdempotencyLedger<K, CAP> {
    /// What an earlier request with this key produced, if the record is still held.
    #[must_use]
    pub fn remembered<Q>(&self, key: &Q) -> Option<&RememberedRequest>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.records.get(key)
    }

    /// Record what this request produced, dropping the OLDEST record once the ledger is at
    /// its own bound, `CAP`.
    pub fn remember(&mut self, key: K, result: String, fingerprint: String) {
        let record = RememberedRequest {
            result,
            fingerprint,
        };
        if self.records.insert(key.clone(), record).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > CAP {
            if let Some(oldest) = self.order.pop_front() {
                self.records.remove(&oldest);
            }
        }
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

/// The store-wide ledger of what each `CreateChannel` `ClientRequestToken` minted, keyed by
/// `(AppInstanceArn, ClientRequestToken)`: the scope the token is unique inside, and the
/// token itself.
pub type CreateChannelIdempotencyLedger =
    IdempotencyLedger<(String, String), MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS>;

/// The same for `CreateChannelFlow`, under its own bound.
pub type CreateChannelFlowIdempotencyLedger =
    IdempotencyLedger<(String, String), MAX_CREATE_CHANNEL_FLOW_IDEMPOTENCY_RECORDS>;

/// ONE CHANNEL's ledger of what each `ChannelFlowCallback` `CallbackId` settled, keyed by the
/// `CallbackId` alone: the channel the callbacks were addressed to is the ledger's own scope,
/// because the channel is what holds it
/// ([`super::ChannelRecord::flow_callback_idempotency`]).
pub type FlowCallbackIdempotencyLedger =
    IdempotencyLedger<String, MAX_FLOW_CALLBACK_IDEMPOTENCY_RECORDS_PER_CHANNEL>;

#[cfg(test)]
mod tests {
    use super::{IdempotencyLedger, MAX_FLOW_CALLBACK_IDEMPOTENCY_RECORDS_PER_CHANNEL};

    /// RULE: a record is held under the key it was written for, and writing that key again
    /// REPLACES the one record rather than adding a second.
    #[test]
    fn a_record_is_held_under_its_own_key() {
        let mut ledger: IdempotencyLedger<String, 4> = IdempotencyLedger::default();
        assert!(ledger.is_empty(), "a fresh ledger holds no record");
        for case in ["a callback", "another callback"] {
            ledger.remember(
                case.to_string(),
                format!("settled-by-{case}"),
                format!("fingerprint-of-{case}"),
            );
            let remembered = ledger
                .remembered(case)
                .unwrap_or_else(|| panic!("case {case:?}: the record must be held"));
            assert_eq!(
                (
                    remembered.result.clone(),
                    remembered.fingerprint.clone()
                ),
                (
                    format!("settled-by-{case}"),
                    format!("fingerprint-of-{case}")
                ),
                "case {case:?}: wrong record held, got {remembered:?}"
            );
        }
        assert_eq!(ledger.len(), 2, "each key holds one record");

        ledger.remember(
            "a callback".to_string(),
            "rewritten".to_string(),
            "rewritten-fingerprint".to_string(),
        );
        assert_eq!(
            (
                ledger.len(),
                ledger
                    .remembered("a callback")
                    .map(|remembered| remembered.result.as_str())
            ),
            (2, Some("rewritten")),
            "writing one key again replaces its record rather than adding a second"
        );
    }

    /// Fill a ledger of bound `CAP` past that bound and assert it stayed inside it, dropping
    /// the OLDEST records and keeping the newest — the one eviction order every ledger here
    /// shares, whatever bound it carries.
    fn the_oldest_records_are_dropped_at<const CAP: usize>(case: &str) {
        let mut ledger: IdempotencyLedger<String, CAP> = IdempotencyLedger::default();
        let past_cap = CAP + 8;
        for index in 0..past_cap {
            ledger.remember(
                format!("key-{index}"),
                format!("result-{index}"),
                format!("fingerprint-{index}"),
            );
        }
        assert_eq!(
            ledger.len(),
            CAP,
            "case {case:?}: the ledger must stay at its bound of {CAP} after {past_cap} records",
        );
        for (row, index, held) in [
            ("the first record written", 0, false),
            ("the last record dropped", past_cap - CAP - 1, false),
            ("the oldest record kept", past_cap - CAP, true),
            ("the last record written", past_cap - 1, true),
        ] {
            assert_eq!(
                ledger.remembered(&format!("key-{index}")).is_some(),
                held,
                "case {case:?}/{row:?}: record {index} must {}be held",
                if held { "" } else { "not " }
            );
        }
    }

    /// RULE: a ledger is bounded at ITS OWN `CAP` — the bound travels with the ledger rather
    /// than being one constant every ledger of the type reads — and what it drops past that
    /// bound is the oldest record.
    ///
    /// The rows span what the bound generalises over: the smallest bound a ledger can
    /// usefully carry, one small enough to read off by hand, and the real per-channel
    /// callback bound — so no row is the only size this crate happens to use.
    #[test]
    fn a_ledger_is_bounded_at_its_own_cap() {
        the_oldest_records_are_dropped_at::<1>("a single-record ledger");
        the_oldest_records_are_dropped_at::<7>("a small ledger");
        the_oldest_records_are_dropped_at::<MAX_FLOW_CALLBACK_IDEMPOTENCY_RECORDS_PER_CHANNEL>(
            "one channel's callback ledger",
        );
    }

    /// RULE: each ledger is bounded on its own, so records written to ONE ledger never evict
    /// the records of another — which is what keeps one channel's callback records out of
    /// reach of the callbacks addressed to every other channel.
    #[test]
    fn a_ledger_evicts_only_its_own_records() {
        const CAP: usize = 4;
        let case = "a ledger filled beside another";
        let mut filled: IdempotencyLedger<String, CAP> = IdempotencyLedger::default();
        let mut untouched: IdempotencyLedger<String, CAP> = IdempotencyLedger::default();
        untouched.remember(
            "first-callback".to_string(),
            "settled-message".to_string(),
            "fingerprint".to_string(),
        );
        for index in 0..CAP * 4 {
            filled.remember(
                format!("key-{index}"),
                format!("result-{index}"),
                format!("fingerprint-{index}"),
            );
        }
        assert_eq!(
            untouched
                .remembered("first-callback")
                .map(|remembered| remembered.result.as_str()),
            Some("settled-message"),
            "case {case:?}: {} records written to another ledger must leave this one's record \
             held, it holds {}",
            CAP * 4,
            untouched.len()
        );
        assert_eq!(
            filled.len(),
            CAP,
            "case {case:?}: the filled ledger must still sit at its own bound, it holds {}",
            filled.len()
        );
    }
}
