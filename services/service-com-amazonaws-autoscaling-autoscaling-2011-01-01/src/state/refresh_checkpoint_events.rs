// SPDX-License-Identifier: CC0-1.0

//! The CHECKPOINTS an instance refresh reaches, as this service announces them.
//!
//! A refresh running under checkpoint thresholds does not merely pause at each of them: it
//! ANNOUNCES the checkpoint it has reached. "Threshold values for each checkpoint in
//! ascending order. Each number must be unique"
//! (`smithy_query(query="doc",shape="RefreshPreferences",member="CheckpointPercentages")`)
//! and the refresh then waits "the amount of time, in seconds, to wait after a checkpoint
//! before continuing" (`…member="CheckpointDelay"`) — a wait that exists for work OUTSIDE
//! this service to be done in (a validation step between batches), so the step that reached
//! the threshold is published on the account's default event bus for a rule to deliver.
//! Without it the delay is a pause nobody can observe the start of, and a pipeline waiting
//! for the checkpoint never proceeds.
//!
//! What follows from that:
//!
//! * the event is owed when the threshold is REACHED — the instant the replacement that
//!   carried the refresh's progress up to it completed — not when the delay that follows it
//!   runs out, because the delay is what the announcement starts;
//! * ONE event per step, for the HIGHEST threshold that step crossed: one replacement of a
//!   small group carries the progress past several thresholds at once, and a threshold the
//!   progress has already passed is not reached again, so the lower one is skipped;
//! * a ROLLBACK passes no checkpoint ([`super::refresh_plan`]): it replaces the refresh's
//!   own replacements back rather than making progress through the group, so it announces
//!   nothing.
//!
//! The events are queued and published by the SAME drain and the SAME clock pump as the
//! group's instance lifecycle events ([`super::lifecycle_events`]), for the same reason: a
//! client that waits for a checkpoint makes no further Auto Scaling call, so an event
//! published only by the next reader would never be published at all. The queue is bounded
//! ([`MAX_PENDING_REFRESH_CHECKPOINT_EVENTS`], oldest dropped first), and a publication that
//! could NOT be made is still owed: the announcement goes back on the queue for a later
//! attempt ([`AutoScalingState::requeue_unpublished_refresh_checkpoint_event`]), exactly as
//! the instance steps beside it do, because this envelope is the only announcement the
//! checkpoint ever gets — the refresh then holds for its delay whatever the bus answered, and
//! no later call of this service reports the threshold it reached.

use std::collections::VecDeque;
use std::time::SystemTime;

use super::lifecycle_events::{
    publish_events, OutboundEvent, MAX_PUBLISH_ATTEMPTS, PUBLICATION_RETRY,
};
use super::sns_notifications::insert_text;
use super::AutoScalingState;

/// The `detail-type` of the event published when an instance refresh has reached one of the
/// checkpoints it runs under.
pub const INSTANCE_REFRESH_CHECKPOINT_REACHED: &str =
    "EC2 Auto Scaling Instance Refresh Checkpoint Reached";

/// How many checkpoint events the queue holds at once.
///
/// This module's OWN ceiling, not an AWS quota: the queue lives in memory and every
/// checkpoint a refresh reaches appends to it, so without a bound a client refreshing
/// without end could grow it without end. The oldest event is dropped first. It is far above
/// what any refresh produces (a refresh reaches at most one checkpoint per replacement, and
/// a group holds a bounded number of instances).
pub const MAX_PENDING_REFRESH_CHECKPOINT_EVENTS: usize = 1_000;

/// One checkpoint a refresh has reached, waiting to be published.
///
/// Every member is read off the refresh and its group when the threshold is reached, so the
/// event reports the refresh a reader can see rather than a second, invented copy of it.
#[derive(Debug, Clone)]
pub struct PendingRefreshCheckpointEvent {
    /// The Region the event is published in, which is the Region the group lives in.
    pub region: String,
    /// The ARN of the group being refreshed, which is the resource the event is about.
    pub group_arn: String,
    /// `AutoScalingGroupName` of that group.
    pub group_name: String,
    /// `InstanceRefreshId` of the refresh that reached the checkpoint.
    pub instance_refresh_id: String,
    /// The threshold reached, one of the refresh's own `CheckpointPercentages`.
    pub checkpoint_percentage: i32,
    /// The `CheckpointDelay` the refresh then holds for, in the seconds it runs under.
    pub checkpoint_delay_seconds: i64,
    /// When the checkpoint was reached, which is the event's own `time`.
    pub due: SystemTime,
    /// When the NEXT attempt at publishing it is owed, for an announcement whose publication
    /// could not be made ([`AutoScalingState::requeue_unpublished_refresh_checkpoint_event`]);
    /// `None` for one nothing has tried to publish yet.
    pub retry_at: Option<SystemTime>,
    /// How many attempts at publishing it have already failed, so an announcement nothing can
    /// ever publish is not owed for ever.
    pub attempts: u8,
}

/// The instant a queued checkpoint announcement's publication is owed at: when the checkpoint
/// was reached, or — once an attempt at it has failed — when the next attempt is owed.
fn publication_owed_at_instant(event: &PendingRefreshCheckpointEvent) -> SystemTime {
    match event.retry_at {
        Some(retry_at) => retry_at.max(event.due),
        None => event.due,
    }
}

impl AutoScalingState {
    /// Queue one checkpoint event for publication, keeping the queue bounded.
    pub(crate) fn queue_refresh_checkpoint_event(
        &mut self,
        event: PendingRefreshCheckpointEvent,
    ) {
        while self.pending_refresh_checkpoint_events.len() >= MAX_PENDING_REFRESH_CHECKPOINT_EVENTS
        {
            self.pending_refresh_checkpoint_events.pop_front();
            ::tracing::warn!(
                "the queue of Auto Scaling instance-refresh checkpoint events waiting to be \
                 published to EventBridge is full at \
                 {MAX_PENDING_REFRESH_CHECKPOINT_EVENTS}; the oldest event was dropped"
            );
        }
        self.pending_refresh_checkpoint_events.push_back(event);
    }

    /// Queue the checkpoint the refresh at `index` reached by moving from `from` percent
    /// complete to `to`, if it reached one.
    ///
    /// THE ONE place a checkpoint is announced, called by the step that completes a
    /// replacement ([`super::refresh_plan`]) with the progress that step made. The group's
    /// own Region and ARN are read off the group being refreshed, so the event is published
    /// where that group lives and names the resource a rule filters on.
    pub(crate) fn announce_refresh_checkpoint(
        &mut self,
        index: usize,
        from: i32,
        to: i32,
        at: SystemTime,
    ) {
        let Some(refresh) = self.instance_refreshes.get(index) else {
            return;
        };
        let Some(percentage) = refresh.checkpoint_reached(from, to) else {
            return;
        };
        let delay = i64::try_from(refresh.checkpoint_delay().as_secs()).unwrap_or(i64::MAX);
        let group_name = refresh.auto_scaling_group_name.clone();
        let instance_refresh_id = refresh.instance_refresh_id.clone();
        let Some(group) = self.groups.get(&group_name) else {
            return;
        };
        let event = PendingRefreshCheckpointEvent {
            region: group.region.clone(),
            group_arn: group.arn.clone(),
            group_name,
            instance_refresh_id,
            checkpoint_percentage: percentage,
            checkpoint_delay_seconds: delay,
            due: at,
            retry_at: None,
            attempts: 0,
        };
        self.queue_refresh_checkpoint_event(event);
    }

    /// Queue the announcement `event` AGAIN because the publication of it could not be made,
    /// owed at the next attempt's instant — or give up on it, with a log, once its attempts
    /// have run out.
    ///
    /// A publication this emulator could not make is still OWED, for the reason the instance
    /// steps beside it are re-queued ([`AutoScalingState::requeue_unpublished_event`]) and one
    /// of this announcement's own: it is the ONLY report that the refresh reached a threshold
    /// and which threshold it was, so an announcement dropped where its request failed is one
    /// no later read of this service can recover — the refresh carries on through its delay
    /// either way, and an automation waiting on the envelope waits for ever. The attempts are
    /// bounded ([`MAX_PUBLISH_ATTEMPTS`]) so an announcement nothing can ever publish is not
    /// owed for ever, and it is the NEXT DRAIN that makes the attempt.
    pub(crate) fn requeue_unpublished_refresh_checkpoint_event(
        &mut self,
        mut event: PendingRefreshCheckpointEvent,
        retry_at: SystemTime,
    ) {
        event.attempts = event.attempts.saturating_add(1);
        if event.attempts >= MAX_PUBLISH_ATTEMPTS {
            ::tracing::warn!(
                instance_refresh_id = %event.instance_refresh_id,
                checkpoint_percentage = event.checkpoint_percentage,
                attempts = event.attempts,
                "an Auto Scaling instance-refresh checkpoint event could not be published to \
                 EventBridge after every attempt, and is given up on"
            );
            return;
        }
        event.retry_at = Some(retry_at);
        self.queue_refresh_checkpoint_event(event);
    }

    /// Take at most `limit` of the queued checkpoint events the clock has made due at `now`,
    /// oldest first.
    ///
    /// Taking them out under the lock is what stops two concurrent drains from publishing one
    /// event twice, exactly as the events beside them are taken. An announcement whose next
    /// publication attempt is not owed yet stays queued
    /// ([`Self::requeue_unpublished_refresh_checkpoint_event`]).
    pub(crate) fn take_due_refresh_checkpoint_events(
        &mut self,
        now: SystemTime,
        limit: usize,
    ) -> Vec<PendingRefreshCheckpointEvent> {
        let mut taken = Vec::new();
        let mut kept = VecDeque::with_capacity(self.pending_refresh_checkpoint_events.len());
        while let Some(event) = self.pending_refresh_checkpoint_events.pop_front() {
            if taken.len() < limit && publication_owed_at_instant(&event) <= now {
                taken.push(event);
            } else {
                kept.push_back(event);
            }
        }
        self.pending_refresh_checkpoint_events = kept;
        taken
    }

    /// Whether any queued checkpoint event is already due at `now`.
    pub(crate) fn owes_refresh_checkpoint_event(&self, now: SystemTime) -> bool {
        self.pending_refresh_checkpoint_events
            .iter()
            .any(|event| publication_owed_at_instant(event) <= now)
    }

    /// How many queued checkpoint announcements are waiting to be published — reporting only,
    /// for a reader that has to tell "nothing reached a threshold" from "nothing was
    /// published".
    #[must_use]
    pub fn pending_refresh_checkpoint_event_count(&self) -> usize {
        self.pending_refresh_checkpoint_events.len()
    }

    /// How many publication ATTEMPTS the queued checkpoint announcements have already cost —
    /// reporting only, for a reader that has to tell an announcement nothing has tried to
    /// publish yet from one whose publication could not be made.
    #[must_use]
    pub fn pending_refresh_checkpoint_publication_attempts(&self) -> u32 {
        self.pending_refresh_checkpoint_events
            .iter()
            .map(|event| u32::from(event.attempts))
            .sum()
    }

    /// Every instant a queued checkpoint event is owed at, for the pump that waits on the
    /// earliest instant this store owes anything at.
    pub(crate) fn refresh_checkpoint_event_due_instants(&self) -> Vec<SystemTime> {
        self.pending_refresh_checkpoint_events
            .iter()
            .map(|event| event.due)
            .collect()
    }
}

/// The `detail` of a checkpoint event: the refresh, the group, the threshold reached and the
/// delay the refresh holds at it.
///
/// Every member is read off the queued checkpoint, and each is written as text — the form the
/// Amazon EC2 Auto Scaling User Guide's own checkpoint-event example carries them in, where
/// the two numbers appear quoted beside the refresh id and the group name.
fn checkpoint_detail(event: &PendingRefreshCheckpointEvent) -> ::serde_json::Value {
    let mut detail = ::serde_json::Map::new();
    insert_text(&mut detail, "InstanceRefreshId", &event.instance_refresh_id);
    insert_text(&mut detail, "AutoScalingGroupName", &event.group_name);
    insert_text(
        &mut detail,
        "CheckpointPercentage",
        &event.checkpoint_percentage.to_string(),
    );
    insert_text(
        &mut detail,
        "CheckpointDelay",
        &event.checkpoint_delay_seconds.to_string(),
    );
    ::serde_json::Value::Object(detail)
}

/// Publish `events` onto the account's default event bus, through the one request loop every
/// event of this service goes out by ([`publish_events`]), and queue every announcement the
/// publication could not be made for AGAIN.
///
/// Called with NO store lock held, by the same drain that publishes the group's instance
/// lifecycle events and over the same in-process callback; the store is taken here only for
/// the announcements that are still owed, and only after the requests are over. This envelope
/// is the one announcement of the threshold a refresh reached, so a request that failed is an
/// attempt rather than the end of it
/// ([`AutoScalingState::requeue_unpublished_refresh_checkpoint_event`]).
pub(crate) async fn publish<Eng: Send + Sync + 'static>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    events: &[PendingRefreshCheckpointEvent],
) {
    let outbound: Vec<OutboundEvent> = events
        .iter()
        .map(|event| OutboundEvent {
            region: event.region.clone(),
            detail_type: INSTANCE_REFRESH_CHECKPOINT_REACHED,
            // The event's `time` is when the checkpoint was reached, not when the queue was
            // drained.
            time: event.due,
            // The event names the Auto Scaling GROUP being refreshed: the refresh itself is
            // reported in the detail (`InstanceRefreshId`) rather than as a resource of the
            // envelope.
            resources: vec![event.group_arn.clone()],
            detail: checkpoint_detail(event).to_string(),
            subject: event.instance_refresh_id.clone(),
        })
        .collect();
    let unpublished = publish_events(callback, &outbound).await;
    if unpublished.is_empty() {
        return;
    }
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let retry_at = SystemTime::now() + PUBLICATION_RETRY;
    let mut guard = state.lock();
    for (_, event) in events
        .iter()
        .enumerate()
        .filter(|(index, _)| unpublished.contains(index))
    {
        guard.requeue_unpublished_refresh_checkpoint_event(event.clone(), retry_at);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        AutoScalingState, PendingRefreshCheckpointEvent, MAX_PENDING_REFRESH_CHECKPOINT_EVENTS,
    };
    use std::time::SystemTime;

    /// The instant every case below reads the clock at, so no case depends on the host's own.
    fn an_instant() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// One announcement of `percentage`, reached at `due`.
    fn announcement(percentage: i32, due: SystemTime) -> PendingRefreshCheckpointEvent {
        PendingRefreshCheckpointEvent {
            region: "us-west-2".to_string(),
            group_arn: "arn:aws:autoscaling:us-west-2:000000000000:autoScalingGroup:1\
                        :autoScalingGroupName/asg-checkpoints"
                .to_string(),
            group_name: "asg-checkpoints".to_string(),
            instance_refresh_id: "11111111-0000-4000-8000-000000000001".to_string(),
            checkpoint_percentage: percentage,
            checkpoint_delay_seconds: 3_600,
            due,
            retry_at: None,
            attempts: 0,
        }
    }

    /// RULE: an announcement whose publication could not be made is still OWED — it goes back
    /// on the queue, is not handed to a drain before its next attempt is owed, and is given up
    /// on only once its attempts have run out.
    ///
    /// The rows walk the attempts a retried announcement is given, so the case that matters at
    /// each end is covered: the first failure (still owed), every attempt in between, and the
    /// one past the last (given up on, so it is owed no longer).
    #[test]
    fn an_announcement_the_bus_did_not_take_is_owed_until_its_attempts_run_out() {
        let now = an_instant();
        let retry_at = now + Duration::from_millis(250);
        let mut state = AutoScalingState::default();
        state.queue_refresh_checkpoint_event(announcement(40, now));

        // The drain takes it, its publication fails, and it is owed again — at the retry
        // instant, so the SAME drain does not take it a second time.
        let taken = state.take_due_refresh_checkpoint_events(now, 10);
        assert_eq!(
            taken.len(),
            1,
            "case the first drain: expected one announcement, got {taken:?}"
        );
        state.requeue_unpublished_refresh_checkpoint_event(taken[0].clone(), retry_at);
        assert_eq!(
            state.pending_refresh_checkpoint_event_count(),
            1,
            "case re-queued: the announcement is still owed, got {} queued",
            state.pending_refresh_checkpoint_event_count()
        );
        assert!(
            !state.owes_refresh_checkpoint_event(now),
            "case before the retry instant: nothing is owed yet at {now:?}"
        );
        let early = state.take_due_refresh_checkpoint_events(now, 10);
        assert!(
            early.is_empty(),
            "case before the retry instant: no announcement may be taken, got {early:?}"
        );
        assert!(
            state.owes_refresh_checkpoint_event(retry_at),
            "case at the retry instant: the announcement is owed again"
        );

        // Every further attempt is owed again, until the attempts run out and it is dropped
        // with nothing left owed.
        let mut at = retry_at;
        let mut attempts = 1;
        loop {
            let taken = state.take_due_refresh_checkpoint_events(at, 10);
            if taken.is_empty() {
                break;
            }
            attempts += 1;
            at += Duration::from_millis(250);
            state.requeue_unpublished_refresh_checkpoint_event(taken[0].clone(), at);
            assert!(
                attempts <= super::MAX_PUBLISH_ATTEMPTS,
                "case attempt {attempts}: the attempts must be bounded"
            );
        }
        assert_eq!(
            attempts,
            super::MAX_PUBLISH_ATTEMPTS,
            "case the last attempt: expected {} attempts, got {attempts}",
            super::MAX_PUBLISH_ATTEMPTS
        );
        assert_eq!(
            state.pending_refresh_checkpoint_event_count(),
            0,
            "case given up on: nothing is owed any more, got {} queued",
            state.pending_refresh_checkpoint_event_count()
        );
        assert_eq!(
            state.pending_refresh_checkpoint_publication_attempts(),
            0,
            "case given up on: no attempt is held either"
        );
    }

    /// RULE: the queue of announcements is bounded, oldest dropped first — a refresh that
    /// reaches thresholds without end cannot grow it without end.
    #[test]
    fn the_queue_of_announcements_is_bounded() {
        let now = an_instant();
        let mut state = AutoScalingState::default();
        for index in 0..MAX_PENDING_REFRESH_CHECKPOINT_EVENTS + 8 {
            let percentage = i32::try_from(index % 100).unwrap_or(0);
            state.queue_refresh_checkpoint_event(announcement(percentage, now));
            assert!(
                state.pending_refresh_checkpoint_event_count()
                    <= MAX_PENDING_REFRESH_CHECKPOINT_EVENTS,
                "case announcement {index}: expected at most \
                 {MAX_PENDING_REFRESH_CHECKPOINT_EVENTS} queued, got {}",
                state.pending_refresh_checkpoint_event_count()
            );
        }
        assert_eq!(
            state.pending_refresh_checkpoint_event_count(),
            MAX_PENDING_REFRESH_CHECKPOINT_EVENTS,
            "case the full queue: expected it held at its bound, got {}",
            state.pending_refresh_checkpoint_event_count()
        );
    }
}
