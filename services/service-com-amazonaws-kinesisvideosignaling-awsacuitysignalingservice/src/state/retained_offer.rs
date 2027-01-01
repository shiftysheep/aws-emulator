// SPDX-License-Identifier: CC0-1.0

//! The Alexa offers a channel RETAINS because no master peer was there to take them, and the
//! window it retains each one for.
//!
//! `SendAlexaOfferToMaster` is documented as delivering the offer "as soon as the master is
//! connected to the specified signaling channel… If the master is not connected to the
//! signaling channel, redelivery requests are made until the message expires"
//! (`smithy_query(query="doc", shape="SendAlexaOfferToMaster")`), and the control plane's
//! `SingleMasterConfiguration$MessageTtlSeconds` is "the period of time (in seconds) a
//! signaling channel retains undelivered messages before they are discarded". So an offer the
//! channel could not hand to a master is not lost when the CALL returns: the channel keeps it,
//! hands it to the master that attaches next, and discards it once that window has passed.
//!
//! This module owns the KEEPING — the records, their bounds, and which of them the clock still
//! leaves deliverable; the channel owns handing them to a master
//! ([`super::SignalingChannel::deliver_retained_offers`]), and the socket that attaches one
//! calls that ([`crate::service::wss`]).

use std::time::{Duration, SystemTime};

/// How many undelivered offers one channel retains at once.
///
/// Not an AWS quota — a chosen bound. Every retained record holds a caller's
/// `MessagePayload`, so without a ceiling a caller looping this route with no master attached
/// would choose how much this process keeps. At the cap the OLDEST retained offer is dropped:
/// the newest offer is the one a master connecting now is waiting for.
pub const MAX_RETAINED_OFFERS_PER_CHANNEL: usize = 32;

/// How many BYTES of retained offer content one channel keeps.
///
/// Not an AWS quota — a chosen bound, and the one that bounds the SIZE rather than the count:
/// the modelled maximum on `MessagePayload` is not applied to a request on this endpoint
/// ([`crate::service::unenforced_member_patterns`]), so a count alone would leave one channel
/// holding [`MAX_RETAINED_OFFERS_PER_CHANNEL`] of whatever size the caller sent. Offers are
/// dropped oldest-first until the set fits, and the offer just taken is always kept.
pub const MAX_RETAINED_OFFER_BYTES: usize = 256 * 1024;

/// One Alexa offer a channel is holding for the master that connects next.
#[derive(Debug, Clone)]
pub struct RetainedOffer {
    /// The client that sent it, delivered as the frame's `senderClientId`.
    pub sender_client_id: String,
    /// The base64-encoded SDP offer, byte for byte as the sender supplied it.
    pub message_payload: String,
    /// When the channel took it, which is when its retention window starts.
    pub received_at: SystemTime,
}

impl RetainedOffer {
    /// How many bytes of caller content this record holds.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.sender_client_id.len() + self.message_payload.len()
    }

    /// Whether `retention` still covers this offer at `now` — the channel's own
    /// `MessageTtlSeconds` measured from when it was taken. An offer the window no longer
    /// covers is discarded rather than delivered.
    #[must_use]
    pub fn is_live_at(&self, now: SystemTime, retention: Duration) -> bool {
        now < self.received_at + retention
    }
}

/// The offers one channel retains, oldest first, under the bounds above.
#[derive(Debug, Default)]
pub struct RetainedOffers {
    held: Vec<RetainedOffer>,
}

impl RetainedOffers {
    /// Keep `offer` for the master that attaches next, dropping the oldest records the
    /// bounds no longer leave room for. The offer just taken is always kept.
    pub fn retain(&mut self, offer: RetainedOffer) {
        let over_cap = (self.held.len() + 1).saturating_sub(MAX_RETAINED_OFFERS_PER_CHANNEL);
        self.held.drain(..over_cap);
        self.held.push(offer);
        let mut bytes = self.held_bytes();
        let mut dropped = 0;
        while self.held.len() - dropped > 1 && bytes > MAX_RETAINED_OFFER_BYTES {
            bytes -= self.held[dropped].held_bytes();
            dropped += 1;
        }
        self.held.drain(..dropped);
    }

    /// Take every retained offer `retention` still covers at `now`, oldest first, and
    /// DISCARD the ones it no longer does.
    ///
    /// The set is emptied either way: what the clock has run out on is gone, and what is
    /// handed back is the caller's to deliver — a record it could not hand to a peer is given
    /// back with [`retain`](Self::retain), so nothing is dropped by being read.
    pub fn take_live(&mut self, now: SystemTime, retention: Duration) -> Vec<RetainedOffer> {
        std::mem::take(&mut self.held)
            .into_iter()
            .filter(|offer| offer.is_live_at(now, retention))
            .collect()
    }

    /// Drop every retained offer `retention` no longer covers at `now` — the materialisation
    /// of the discard the clock has already made due, with nothing delivered.
    pub fn discard_expired(&mut self, now: SystemTime, retention: Duration) {
        self.held.retain(|offer| offer.is_live_at(now, retention));
    }

    /// How many offers are retained.
    #[must_use]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Whether nothing is retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// How many bytes of caller content the retained offers hold.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.held.iter().map(RetainedOffer::held_bytes).sum()
    }

    /// The retained offers, oldest first — for a reader that reports what a channel is
    /// holding.
    #[must_use]
    pub fn held(&self) -> &[RetainedOffer] {
        &self.held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One record `seconds_ago` old carrying `payload`.
    fn offer(now: SystemTime, seconds_ago: u64, payload: &str) -> RetainedOffer {
        RetainedOffer {
            sender_client_id: "alexa-1".to_string(),
            message_payload: payload.to_string(),
            received_at: now - Duration::from_secs(seconds_ago),
        }
    }

    /// RULE: an offer is deliverable while the channel's retention window covers it and is
    /// discarded once that window has passed.
    ///
    /// The rows span the window against the age: both published bounds of
    /// `SingleMasterConfiguration$MessageTtlSeconds` (5..120) and a value between them, each
    /// with an offer inside the window, one exactly at its edge and one past it.
    #[test]
    fn a_retained_offer_lives_exactly_as_long_as_the_channels_retention() {
        let now = SystemTime::now();
        let cases: &[(&str, u64, u64, bool)] = &[
            ("the lowest retention, fresh", 5, 0, true),
            ("the lowest retention, one second in", 5, 1, true),
            ("the lowest retention, at the edge", 5, 5, false),
            ("the lowest retention, past it", 5, 6, false),
            ("a middling retention, inside", 60, 59, true),
            ("a middling retention, at the edge", 60, 60, false),
            ("the highest retention, inside", 120, 119, true),
            ("the highest retention, past it", 120, 121, false),
        ];
        for (case, retention_secs, age_secs, expected) in cases {
            let retention = Duration::from_secs(*retention_secs);
            let held = offer(now, *age_secs, "eA==");
            let live = held.is_live_at(now, retention);
            assert_eq!(
                live, *expected,
                "case {case:?}: expected deliverable == {expected}, got {live}"
            );

            let mut retained = RetainedOffers::default();
            retained.retain(held);
            let taken = retained.take_live(now, retention);
            assert_eq!(
                taken.len(),
                usize::from(*expected),
                "case {case:?}: expected {} offer(s) handed over, got {taken:?}",
                usize::from(*expected)
            );
            assert!(
                retained.is_empty(),
                "case {case:?}: taking the live offers must leave nothing behind, got {:?}",
                retained.held()
            );
        }
    }

    /// RULE: the retained set is bounded by count and by bytes, oldest first, and the offer
    /// just taken is always kept.
    #[test]
    fn the_retained_set_is_bounded_oldest_first() {
        let now = SystemTime::now();
        let retention = Duration::from_secs(120);
        let mut retained = RetainedOffers::default();
        for index in 0..(MAX_RETAINED_OFFERS_PER_CHANNEL * 2) {
            retained.retain(offer(now, 0, &format!("payload-{index}")));
            assert!(
                retained.len() <= MAX_RETAINED_OFFERS_PER_CHANNEL,
                "case \"offer {index}\": expected at most {MAX_RETAINED_OFFERS_PER_CHANNEL} \
                 retained, got {}",
                retained.len()
            );
        }
        let newest = retained
            .held()
            .last()
            .map(|offer| offer.message_payload.clone());
        assert_eq!(
            newest.as_deref(),
            Some(format!("payload-{}", MAX_RETAINED_OFFERS_PER_CHANNEL * 2 - 1).as_str()),
            "case \"past the count bound\": the offer just taken must be kept, got {newest:?}"
        );

        // By SIZE: one offer larger than the byte bound is kept alone, and the records before
        // it are dropped.
        let large = "p".repeat(MAX_RETAINED_OFFER_BYTES + 1);
        retained.retain(offer(now, 0, &large));
        assert_eq!(
            retained.len(),
            1,
            "case \"past the byte bound\": expected only the offer just taken, got {}",
            retained.len()
        );
        assert_eq!(
            retained.held().first().map(|offer| offer.message_payload.len()),
            Some(large.len()),
            "case \"past the byte bound\": the offer just taken must be the one kept"
        );

        // And the clock's own discard, with nothing delivered.
        retained.discard_expired(now + Duration::from_secs(121), retention);
        assert!(
            retained.is_empty(),
            "case \"the window has passed\": expected the retained offer to be discarded, got {:?}",
            retained.held()
        );
    }
}
