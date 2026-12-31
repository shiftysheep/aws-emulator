// SPDX-License-Identifier: CC0-1.0

//! The automatic DELETION a channel's `ExpirationSettings` owe.
//!
//! Expiration settings are not a label on a channel: they are the interval after which the
//! service itself deletes it — "the period in days after which the system automatically
//! deletes a channel" (`smithy_query(query="doc", shape="ExpirationSettings",
//! member="ExpirationDays")`), with "the conditions that must be met for a channel to
//! expire" naming the instant the interval is counted from. So a channel whose interval has
//! elapsed is a channel the service goes on to delete, and once it has, every read of it
//! answers what it answers for one `DeleteChannel` took away.
//!
//! Elapsing is not the deletion, though: the deletion follows it after a window the model
//! states — "a background process deletes expired channels within 6 hours of expiration.
//! Actual deletion times may vary", and within it "expired channels that have not yet been
//! deleted appear as active, and you can update their expiration settings"
//! (`smithy_query(query="doc", shape="PutChannelExpirationSettings")`). So an expired
//! channel is still HELD for [`DELETION_WINDOW_MILLIS`] past its due instant: every read
//! serves it as the active channel it still is, and a write of new settings is honoured on
//! it, which is what lets a caller retain a channel whose interval has already run out.
//!
//! The deletion itself is owed by the CLOCK — no caller asks for it and no caller can be
//! waited on to ask — so it is MATERIALISED whenever a request reaches this service's store
//! ([`delete_expired_channels`], called from [`super::service_state`]), which is this
//! emulator's background process. A channel is removed there only once its interval AND the
//! deletion window that follows it have elapsed, so every request sees the same store it
//! would have seen had the deletion run the instant it fell due, and nothing a reader does
//! brings a deletion forward.
//!
//! The interval itself is the caller's own `ExpirationDays`, in days, and is never shortened
//! or rounded: a channel configured for one day lives a day, one configured for the modelled
//! maximum lives that many days.

use super::{
    chime_tags, now_millis, withdrawal_for, ChannelRecord,
    ComAmazonawsChimesdkmessagingChimemessagingserviceState, LAST_MESSAGE_TIMESTAMP_CRITERION,
};

/// How long one `ExpirationDays` day is in milliseconds, the unit every instant this store
/// keeps is held in.
///
/// `ExpirationDays` is "the period in days", so the interval a channel is given is that many
/// days exactly — the day count is the caller's and is not reinterpreted here.
pub const MILLIS_PER_EXPIRATION_DAY: i64 = 24 * 60 * 60 * 1_000;

/// The `ExpirationCriterion` wire value that counts the interval from the channel's own
/// creation — the other of the two values the modelled enum carries
/// (`EXPIRATION_CRITERION_VALUES`), beside [`LAST_MESSAGE_TIMESTAMP_CRITERION`].
pub const CREATED_TIMESTAMP_CRITERION: &str = "CREATED_TIMESTAMP";

/// How long a channel whose interval has elapsed is still held before the service's own
/// background process removes it.
///
/// The model states this window: "A background process deletes expired channels within 6
/// hours of expiration. Actual deletion times may vary", and that within it "expired channels
/// that have not yet been deleted appear as active, and you can update their expiration
/// settings" (`smithy_query(query="doc", shape="PutChannelExpirationSettings")`). The window
/// is therefore the documented one, in full: the deletion is materialised at its far end, the
/// latest instant the documented window allows, which is what gives the "expired but not yet
/// deleted" channel the model describes an extent a caller can actually reach.
pub const DELETION_WINDOW_MILLIS: i64 = 6 * 60 * 60 * 1_000;

impl ChannelRecord {
    /// The instant this channel's deletion falls due, and `None` for a channel carrying no
    /// expiration settings — one the service deletes only when a caller asks it to.
    ///
    /// The interval runs from the instant the channel's own `ExpirationCriterion` names: its
    /// `CreatedTimestamp`, or the `LastMessageTimestamp` of the last persistent message the
    /// channel still HOLDS ([`ChannelRecord::last_message_millis`]). A channel expiring on
    /// its last message that holds none has no such instant, so the interval runs from its
    /// creation: the criterion counts the span the channel has been without a message, and
    /// for a channel that holds none that span starts when the channel did. Sending a
    /// message therefore pushes the due instant out, which is what makes the criterion a
    /// message-activity interval rather than a second name for the creation one.
    #[must_use]
    pub fn expires_at_millis(&self) -> Option<i64> {
        let settings = self.expiration_settings.as_ref()?;
        let counted_from = match settings.expiration_criterion.as_str() {
            CREATED_TIMESTAMP_CRITERION => self.created_millis,
            LAST_MESSAGE_TIMESTAMP_CRITERION => {
                self.last_message_millis().unwrap_or(self.created_millis)
            }
            // No other value reaches the store: the modelled enum's catalog is enforced by
            // the boundary validator ahead of every handler that writes the settings. A
            // channel the service cannot place in time is left alone rather than deleted on
            // a criterion nothing defines.
            _ => return None,
        };
        Some(
            counted_from.saturating_add(
                i64::from(settings.expiration_days).saturating_mul(MILLIS_PER_EXPIRATION_DAY),
            ),
        )
    }

    /// Whether this channel's configured interval has elapsed at `now`, so its deletion is
    /// already owed.
    ///
    /// An expired channel is not yet a deleted one: it stays held, and served as active,
    /// until [`ChannelRecord::deleted_at_millis`].
    #[must_use]
    pub fn has_expired_at(&self, now: i64) -> bool {
        self.expires_at_millis().is_some_and(|due| now >= due)
    }

    /// The instant the service's background process REMOVES this channel — the documented
    /// deletion window ([`DELETION_WINDOW_MILLIS`]) after its interval elapsed — and `None`
    /// for a channel carrying no expiration settings.
    #[must_use]
    pub fn deleted_at_millis(&self) -> Option<i64> {
        Some(
            self.expires_at_millis()?
                .saturating_add(DELETION_WINDOW_MILLIS),
        )
    }

    /// Whether this channel's background deletion has already fallen due at `now`, so the
    /// channel is one the service no longer holds.
    #[must_use]
    pub fn is_deleted_at(&self, now: i64) -> bool {
        self.deleted_at_millis().is_some_and(|due| now >= due)
    }
}

impl ComAmazonawsChimesdkmessagingChimemessagingserviceState {
    /// Delete every channel whose background deletion has fallen due at `now` — its
    /// configured interval and the deletion window that follows it both elapsed — answering
    /// the ARNs removed.
    ///
    /// A channel whose interval has elapsed while that window has not is left where it is:
    /// it is the "expired but not yet deleted" channel the model describes, which every read
    /// serves as active and a write of new settings can retain.
    ///
    /// The channel owns its messages, memberships, bans and moderators, so removing the
    /// record removes them with it — the same reclamation `DeleteChannel` performs, and for
    /// the same reason its idempotency records are left where they are: each is the recorded
    /// outcome of a request rather than a property of the live channel.
    pub fn delete_due_channels(&mut self, now: i64) -> Vec<String> {
        let expired: Vec<String> = self
            .channels
            .values()
            .filter(|channel| channel.is_deleted_at(now))
            .map(|channel| channel.arn.clone())
            .collect();
        for arn in &expired {
            self.channels.remove(arn);
        }
        expired
    }
}

/// Materialise the deletions the clock owes on `store`: every channel whose expiration
/// interval, and the deletion window that follows it, have both elapsed is removed, and its
/// ARN is WITHDRAWN in the family's shared tag directory exactly as a `DeleteChannel` of the
/// same channel withdraws it.
///
/// The withdrawal travels with the deletion for the reason `DeleteChannel` states: the
/// member serving the next tagging call named by that ARN may be a sibling that cannot read
/// this store, and would otherwise take the ARN at its word and report a channel the service
/// has deleted as a live, untagged one.
///
/// LOCK ORDER: this service's store first, the shared directory second — the order every
/// reader of both takes, so it cannot invert.
pub fn delete_expired_channels<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &::engine::ServiceState<ComAmazonawsChimesdkmessagingChimemessagingserviceState>,
) {
    let expired = store.lock().delete_due_channels(now_millis());
    if expired.is_empty() {
        return;
    }
    let Some(directory) = chime_tags(engine) else {
        return;
    };
    let mut directory = directory.lock();
    for arn in &expired {
        directory.withdraw(arn, withdrawal_for(arn));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        ChannelMessageRecord, ChannelRecord, ExpirationSettings, FlowCallbackIdempotencyLedger,
        MessageIdempotencyLedger,
    };
    use super::{CREATED_TIMESTAMP_CRITERION, MILLIS_PER_EXPIRATION_DAY};

    /// One PERSISTENT message sent at `created_millis` — what gives a channel the
    /// last-message instant the criterion counts from.
    fn message(created_millis: i64) -> ChannelMessageRecord {
        ChannelMessageRecord {
            message_id: format!("m{created_millis}"),
            content: "hello".to_string(),
            content_type: None,
            metadata: None,
            r#type: "STANDARD".to_string(),
            persistence: "PERSISTENT".to_string(),
            created_millis,
            last_updated_millis: created_millis,
            last_edited_millis: None,
            sender_arn: "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice"
                .to_string(),
            redacted: false,
            status: "SENT".to_string(),
            flow_processing: None,
            message_attributes: None,
            target: None,
            // The channel these tests build is not elastic, so its messages belong to the
            // channel itself rather than to a sub-channel of it.
            sub_channel_id: None,
        }
    }

    /// A channel created at `created_millis` holding one persistent message sent at
    /// `last_message_millis`, if any, and carrying `settings`.
    fn channel(
        created_millis: i64,
        last_message_millis: Option<i64>,
        settings: Option<(i32, &str)>,
    ) -> ChannelRecord {
        ChannelRecord {
            arn: "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/channel/c1".to_string(),
            app_instance_arn: "arn:aws:chime:us-east-1:111122223333:app-instance/ai1".to_string(),
            channel_id: "c1".to_string(),
            name: "c1".to_string(),
            mode: "UNRESTRICTED".to_string(),
            privacy: "PUBLIC".to_string(),
            metadata: None,
            created_by_arn: "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice"
                .to_string(),
            created_millis,
            last_updated_millis: created_millis,
            elastic_channel_configuration: None,
            expiration_settings: settings.map(|(expiration_days, criterion)| ExpirationSettings {
                expiration_days,
                expiration_criterion: criterion.to_string(),
            }),
            channel_flow_arn: None,
            messages: last_message_millis.map(message).into_iter().collect(),
            message_idempotency: MessageIdempotencyLedger::default(),
            flow_callback_idempotency: FlowCallbackIdempotencyLedger::default(),
            memberships: Vec::new(),
            sub_channels: Vec::new(),
            bans: Vec::new(),
            moderators: Vec::new(),
        }
    }

    /// RULE: the due instant is the configured day count after the instant the channel's
    /// `ExpirationCriterion` names — its creation, or the last persistent message it holds,
    /// falling back to its creation when it holds none — and a channel carrying no settings
    /// has no due instant at all.
    #[test]
    fn the_due_instant_is_the_day_count_after_the_instant_the_criterion_names() {
        let created = 1_700_000_000_000;
        let last_message = created + 10 * MILLIS_PER_EXPIRATION_DAY;
        // Each row: what the channel holds, and the due instant it owes. The day counts span
        // the modelled `range 1..5475` (`smithy_query(query="shape",
        // shape="ExpirationSettings")`): both bounds and a value between them.
        let cases: [(&str, ChannelRecord, Option<i64>); 7] = [
            (
                "no settings at all",
                channel(created, Some(last_message), None),
                None,
            ),
            (
                "the modelled minimum day count on the creation instant",
                channel(created, None, Some((1, CREATED_TIMESTAMP_CRITERION))),
                Some(created + MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "a day count between the bounds on the creation instant",
                channel(created, Some(last_message), Some((90, CREATED_TIMESTAMP_CRITERION))),
                Some(created + 90 * MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "the modelled maximum day count on the creation instant",
                channel(created, None, Some((5475, CREATED_TIMESTAMP_CRITERION))),
                Some(created + 5475 * MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "the last-message instant of a channel that has one",
                channel(
                    created,
                    Some(last_message),
                    Some((30, super::LAST_MESSAGE_TIMESTAMP_CRITERION)),
                ),
                Some(last_message + 30 * MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "the last-message instant of a channel that has none",
                channel(created, None, Some((30, super::LAST_MESSAGE_TIMESTAMP_CRITERION))),
                Some(created + 30 * MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "the modelled maximum day count on the last-message instant",
                channel(
                    created,
                    Some(last_message),
                    Some((5475, super::LAST_MESSAGE_TIMESTAMP_CRITERION)),
                ),
                Some(last_message + 5475 * MILLIS_PER_EXPIRATION_DAY),
            ),
        ];

        for (case, record, expected) in cases {
            let due = record.expires_at_millis();
            assert_eq!(
                due, expected,
                "case {case:?}: expected the due instant {expected:?}, got {due:?}"
            );
            // And the interval is elapsed from that instant on, never before it.
            if let Some(due) = due {
                assert!(
                    !record.has_expired_at(due - 1),
                    "case {case:?}: the channel must still be held one millisecond before \
                     {due}"
                );
                assert!(
                    record.has_expired_at(due),
                    "case {case:?}: the channel must be expired at {due}"
                );
            } else {
                assert!(
                    !record.has_expired_at(i64::MAX),
                    "case {case:?}: a channel carrying no settings never expires"
                );
            }
        }
    }

    /// RULE: the deletion falls due the documented window after the interval elapsed, so a
    /// channel is still HELD for that whole window past its due instant and removed only from
    /// its far end on; a channel carrying no settings is never removed at all.
    #[test]
    fn the_deletion_falls_due_the_documented_window_after_the_interval_elapsed() {
        let created = 1_700_000_000_000;
        let last_message = created + 10 * MILLIS_PER_EXPIRATION_DAY;
        // Each row: what the channel holds, and the instant its interval elapses. Both
        // `ExpirationCriterion` values and the modelled `range 1..5475`'s bounds plus a value
        // between them (`smithy_query(query="shape", shape="ExpirationSettings")`).
        let cases: [(&str, ChannelRecord, Option<i64>); 5] = [
            (
                "no settings at all",
                channel(created, Some(last_message), None),
                None,
            ),
            (
                "the modelled minimum day count on the creation instant",
                channel(created, None, Some((1, CREATED_TIMESTAMP_CRITERION))),
                Some(created + MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "a day count between the bounds on the creation instant",
                channel(created, None, Some((90, CREATED_TIMESTAMP_CRITERION))),
                Some(created + 90 * MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "the modelled maximum day count on the creation instant",
                channel(created, None, Some((5475, CREATED_TIMESTAMP_CRITERION))),
                Some(created + 5475 * MILLIS_PER_EXPIRATION_DAY),
            ),
            (
                "the last-message instant of a channel that has one",
                channel(
                    created,
                    Some(last_message),
                    Some((30, super::LAST_MESSAGE_TIMESTAMP_CRITERION)),
                ),
                Some(last_message + 30 * MILLIS_PER_EXPIRATION_DAY),
            ),
        ];

        for (case, record, expires_at) in cases {
            let expected = expires_at.map(|due| due + super::DELETION_WINDOW_MILLIS);
            let deleted_at = record.deleted_at_millis();
            assert_eq!(
                deleted_at, expected,
                "case {case:?}: expected the deletion instant {expected:?}, got {deleted_at:?}"
            );
            let Some(due) = expires_at else {
                assert!(
                    !record.is_deleted_at(i64::MAX),
                    "case {case:?}: a channel carrying no settings is never deleted by the \
                     clock"
                );
                continue;
            };
            // Across the whole window — from the due instant itself to one millisecond
            // before the window closes — the channel is expired and still held.
            for inside in [due, due + 1, due + super::DELETION_WINDOW_MILLIS - 1] {
                assert!(
                    record.has_expired_at(inside),
                    "case {case:?}: the channel must be expired at {inside}"
                );
                assert!(
                    !record.is_deleted_at(inside),
                    "case {case:?}: an expired channel must still be held at {inside}, \
                     {} ms into the documented deletion window",
                    inside - due
                );
            }
            // And from the far end of the window on, it is gone.
            for past in [
                due + super::DELETION_WINDOW_MILLIS,
                due + super::DELETION_WINDOW_MILLIS + 1,
                due + MILLIS_PER_EXPIRATION_DAY,
            ] {
                assert!(
                    record.is_deleted_at(past),
                    "case {case:?}: the channel must be deleted at {past}, {} ms past its due \
                     instant",
                    past - due
                );
            }
        }
    }

    /// RULE: the sweep removes exactly the channels whose deletion has fallen due — interval
    /// and deletion window both elapsed — and answers their ARNs, leaving every other
    /// channel where it is, the expired one still inside its window included.
    #[test]
    fn the_sweep_removes_only_the_channels_whose_deletion_window_has_closed() {
        let created = 1_700_000_000_000;
        let now = created + 5 * MILLIS_PER_EXPIRATION_DAY;
        let mut store = super::ComAmazonawsChimesdkmessagingChimemessagingserviceState::default();
        for (suffix, settings) in [
            ("due", Some((1, CREATED_TIMESTAMP_CRITERION))),
            // Expired at exactly `now`, so inside the deletion window the model gives it.
            ("expired-inside-window", Some((5, CREATED_TIMESTAMP_CRITERION))),
            ("not-due", Some((30, CREATED_TIMESTAMP_CRITERION))),
            ("unset", None),
        ] {
            let mut record = channel(created, None, settings);
            record.arn = format!("{}-{suffix}", record.arn);
            store.channels.insert(record.arn.clone(), record);
        }

        let removed = store.delete_due_channels(now);
        assert_eq!(
            removed.len(),
            1,
            "expected exactly the one channel whose interval elapsed to be removed, got \
             {removed:?}"
        );
        assert!(
            removed[0].ends_with("-due"),
            "expected the removed ARN to be the expired channel's, got {removed:?}"
        );
        let mut held: Vec<&String> = store.channels.keys().collect();
        held.sort();
        assert_eq!(
            held.len(),
            3,
            "expected the channels inside their interval, and the expired one inside its \
             deletion window, to be held, got {held:?}"
        );
        assert!(
            held.iter().any(|arn| arn.ends_with("-expired-inside-window")),
            "expected the expired channel inside its deletion window to be held, got {held:?}"
        );
        assert_eq!(
            store.delete_due_channels(now),
            Vec::<String>::new(),
            "expected a second sweep at the same instant to remove nothing further"
        );
    }
}
