// SPDX-License-Identifier: CC0-1.0

//! The message ARCHIVE of a topic, as the store keeps it: what a publish puts into it, what
//! the clock has run the retention out on, and what a replay reads back out of it.
//!
//! The bookkeeping of one concern of
//! [`super::ComAmazonawsSnsAmazonsimplenotificationserviceState`], held beside the struct
//! rather than inside its one impl block: the archive is written by `Publish` and read by a
//! subscription's replay, and nothing else of the store touches it.

use super::*;

impl ComAmazonawsSnsAmazonsimplenotificationserviceState {
    /// Keep `message` in the message archive of `topic_arn`, after dropping what
    /// `retention` has run out on, then bring the archive back within
    /// [`MAX_ARCHIVED_MESSAGES_PER_TOPIC`] and [`MAX_ARCHIVED_BYTES`] by dropping its
    /// oldest messages. This is the ONLY way to write `archive`.
    ///
    /// Only a topic that holds an [`ARCHIVE_POLICY_ATTRIBUTE`] archives, so the caller
    /// decides whether to archive at all; `retention` is that policy's retention period
    /// ([`TopicRecord::archive_retention`]), and dropping what it has run out on is a
    /// write the CLOCK already owed — a message leaves the archive the moment its
    /// retention period ends, whether or not anyone publishes or replays.
    pub fn archive_message(
        &mut self,
        topic_arn: &str,
        retention: Option<Duration>,
        message: ::std::sync::Arc<PublishedMessage>,
    ) {
        if let Some(retention) = retention {
            self.expire_archive(topic_arn, retention);
        }
        self.archived_bytes = self.archived_bytes.saturating_add(message.retained_bytes());
        self.archive
            .entry(topic_arn.to_string())
            .or_default()
            .push(message);
        while self
            .archive
            .get(topic_arn)
            .is_some_and(|held| held.len() > MAX_ARCHIVED_MESSAGES_PER_TOPIC)
        {
            self.drop_oldest_archived(topic_arn);
        }
        while self.archived_bytes > MAX_ARCHIVED_BYTES {
            let Some(fullest) = self
                .archive
                .iter()
                .max_by_key(|(_, held)| held.len())
                .map(|(arn, _)| arn.clone())
            else {
                break;
            };
            self.drop_oldest_archived(&fullest);
        }
    }

    /// Drop `topic_arn`'s oldest archived message, keeping the retained-byte count in
    /// step with it.
    pub(super) fn drop_oldest_archived(&mut self, topic_arn: &str) {
        let Some(held) = self.archive.get_mut(topic_arn) else {
            return;
        };
        if held.is_empty() {
            self.archive.remove(topic_arn);
            return;
        }
        let dropped = held.remove(0);
        if held.is_empty() {
            self.archive.remove(topic_arn);
        }
        self.archived_bytes = self.archived_bytes.saturating_sub(dropped.retained_bytes());
    }

    /// Forget every archived message of `topic_arn` whose `retention` has run out: the
    /// archive holds nothing older than the retention period its policy states.
    pub fn expire_archive(&mut self, topic_arn: &str, retention: Duration) {
        let Some(held) = self.archive.get_mut(topic_arn) else {
            return;
        };
        let now = SystemTime::now();
        let mut released = 0;
        held.retain(|message| {
            let kept = now
                .duration_since(message.published_at)
                .is_ok_and(|age| age < retention);
            if !kept {
                released += message.retained_bytes();
            }
            kept
        });
        if held.is_empty() {
            self.archive.remove(topic_arn);
        }
        self.archived_bytes = self.archived_bytes.saturating_sub(released);
    }

    /// The archived messages of `topic_arn` inside the window `from ..= until` (`until`
    /// of `None` being every message from `from` on), oldest publish first — which is
    /// the order a replay redelivers them in.
    pub fn archived_messages(
        &self,
        topic_arn: &str,
        from: SystemTime,
        until: Option<SystemTime>,
    ) -> Vec<::std::sync::Arc<PublishedMessage>> {
        self.archive
            .get(topic_arn)
            .into_iter()
            .flatten()
            .filter(|message| {
                message.published_at >= from
                    && until.is_none_or(|until| message.published_at <= until)
            })
            .map(::std::sync::Arc::clone)
            .collect()
    }

    /// The payload bytes the message archives currently retain, for a test or a
    /// diagnostic.
    pub fn archived_bytes(&self) -> usize {
        self.archived_bytes
    }

    /// Forget the whole message archive of `topic_arn` — the topic is gone, or it stopped
    /// archiving, so there is nothing left to replay and the bytes it held are released.
    pub fn forget_archive(&mut self, topic_arn: &str) {
        if let Some(held) = self.archive.remove(topic_arn) {
            let released: usize = held.iter().map(|message| message.retained_bytes()).sum();
            self.archived_bytes = self.archived_bytes.saturating_sub(released);
        }
    }
}
