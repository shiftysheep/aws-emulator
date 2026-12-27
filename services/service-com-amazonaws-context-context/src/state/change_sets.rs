// SPDX-License-Identifier: CC0-1.0

//! The change-set resource of this service's store.
//!
//! A change set is how a write reaches an agent context: it is created, evaluated
//! against the agent context's curation policies, and then applied. Everything a read
//! of one reports is on the record, and the status it reports is the STORED one —
//! materialised when the instant the application was due has passed, never slept for.
//!
//! The derivations (the id, the status lifecycle) live beside the record rather than
//! in one operation's file, because the operations that create change sets and the
//! operations that read them are not the same ones.

use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::ChangeSetSummary;

/// The sequence a change-set page cursor names, so a cursor minted for one
/// collection cannot be replayed against another.
const CHANGE_SET_PAGE_TOKEN_PREFIX: &str = "change-sets:";

/// The prefix of a `ChangeSetId`, as the model's own examples write one
/// (`cs-8e1f3a5c7b9d4e2f6a0c1b3d5e7f9a2b`).
pub const CHANGE_SET_ID_PREFIX: &str = "cs-";

/// `ChangeSetStatus`: "AWS Context is evaluating the change set against the agent
/// context's curation policies."
pub const CHANGE_SET_STATUS_DRAFT: &str = "DRAFT";

/// `ChangeSetStatus`: "AWS Context applied the change set. This status is final."
pub const CHANGE_SET_STATUS_PUBLISHED: &str = "PUBLISHED";

/// `AccessControl`: "Every caller may read the content."
pub const ACCESS_CONTROL_NO_ACL: &str = "NO_ACL";

/// The `changeSetVersion` a freshly created change set carries, from the member's own
/// `@range(min: 1)`.
pub const FIRST_CHANGE_SET_VERSION: i32 = 1;

/// How long after it was created a change set's application falls due.
///
/// `ChangeSetStatus` walks DRAFT -> … -> PUBLISHED, so a change set is not applied at
/// the instant it is created. The span is the emulator's own choice — the model
/// documents no duration — and it is recorded as a due INSTANT on the record rather
/// than waited for, so no request ever blocks on it.
pub const CHANGE_SET_APPLIES_AFTER: Duration = STATUS_SETTLE_AFTER;

/// A stored change set: what created it, and where it has reached in its lifecycle.
#[derive(Debug, Clone)]
pub struct StoredChangeSet {
    pub id: String,
    /// The agent context the change set writes to, by its `agentContextId`.
    pub agent_context_id: String,
    pub status: String,
    /// `accessControl`: who may read the change set's content.
    pub access_control: String,
    /// `generatedBy`: the activity that produced it, or `None` for a change set no
    /// activity of this API version claims.
    pub generated_by: Option<String>,
    /// `changeSetVersion`, which "increases on each edit and each status change".
    pub version: i32,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// When the change set's application falls due, or `None` once it has been
    /// applied. Recorded as an instant rather than waited for.
    pub applies_at: Option<SystemTime>,
    /// Position in this store's insertion order, so a listing pages deterministically.
    pub seq: u64,
}

impl StoredChangeSet {
    /// A change set an activity has just written, which AWS Context has yet to apply:
    /// DRAFT, at its first version, due to be applied one span from `now`.
    pub fn drafted(
        id: &str,
        agent_context_id: &str,
        generated_by: &str,
        now: SystemTime,
        seq: u64,
    ) -> Self {
        Self {
            id: id.to_string(),
            agent_context_id: agent_context_id.to_string(),
            status: CHANGE_SET_STATUS_DRAFT.to_string(),
            // The content an import task writes is readable by every reader of the
            // agent context, which `AccessControl.NO_ACL` is: "Every caller may read
            // the content."
            access_control: ACCESS_CONTROL_NO_ACL.to_string(),
            generated_by: Some(generated_by.to_string()),
            version: FIRST_CHANGE_SET_VERSION,
            created_at: now,
            // `updatedAt` is when the change set last changed, which is its creation
            // until its status moves.
            updated_at: now,
            applies_at: Some(now + CHANGE_SET_APPLIES_AFTER),
            seq,
        }
    }

    /// Materialise the application the clock has made due, if any.
    ///
    /// The change set was owed PUBLISHED at [`applies_at`](Self::applies_at) whether
    /// or not anybody called, so reporting it is not a change the caller caused. The
    /// version moves with the status, which `ChangeSetStatus` requires:
    /// "`changeSetVersion` increases on each edit and each status change."
    pub fn settle(&mut self, now: SystemTime) {
        let Some(due) = self.applies_at.filter(|due| now >= *due) else {
            return;
        };
        self.status = CHANGE_SET_STATUS_PUBLISHED.to_string();
        self.version = self.version.saturating_add(1);
        self.updated_at = due;
        self.applies_at = None;
    }

    /// Whether the change set has been applied — the status `ChangeSetStatus` calls
    /// final: "AWS Context applied the change set."
    pub fn is_published(&self) -> bool {
        self.status == CHANGE_SET_STATUS_PUBLISHED
    }

    /// The record as a listing reports it: "A summary of a change set's latest
    /// version, as returned by ListChangeSets", which carries the change set's
    /// metadata and none of its operations.
    ///
    /// Every member comes from the stored record, so a listed summary and a
    /// `GetChangeSet` of the same change set can never disagree.
    pub fn summary(&self) -> ChangeSetSummary {
        ChangeSetSummary {
            id: self.id.clone(),
            agent_context_id: self.agent_context_id.clone(),
            status: self.status.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            access_control: Some(self.access_control.clone()),
            generated_by: self.generated_by.clone(),
            // "Absent when AWS Context gave no reason": the activities this service
            // writes change sets for give none, which is what `GetChangeSet` reports
            // for the same record.
            status_reason: None,
        }
    }
}

impl ComAmazonawsContextContextState {
    /// Mint a `changeSetId` no stored change set holds.
    pub fn mint_change_set_id(&self) -> String {
        loop {
            let candidate = format!("{CHANGE_SET_ID_PREFIX}{}", fresh_hex32());
            if !self.change_sets.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Materialise every change-set application the clock has already made due.
    pub fn settle_change_sets(&mut self, now: SystemTime) {
        for change_set in self.change_sets.values_mut() {
            change_set.settle(now);
        }
    }

    /// The stored change set `change_set_id` names under the agent context
    /// `identifier` addresses, settled against `now` — or `None` when this account
    /// holds no such change set, which includes one whose agent context is gone.
    ///
    /// Every transition the clock owes is materialised first, the tasks that write
    /// change sets included, so one walk both reports and settles the store.
    pub fn settled_change_set(
        &mut self,
        identifier: &str,
        change_set_id: &str,
        now: SystemTime,
    ) -> Option<StoredChangeSet> {
        self.settle_tasks(now);
        let agent_context_id = self.settled_agent_context(identifier, now)?.id.clone();
        self.change_sets
            .get(change_set_id)
            .filter(|change_set| change_set.agent_context_id == agent_context_id)
            .cloned()
    }

    /// One page of the change-set listing of the agent context `agent_context_id`:
    /// the summaries of the stored change sets the request's filters admit, at most
    /// `page_size` of them, and the token the NEXT page resumes after — `None` when
    /// nothing is left over. The whole answer is `None` when `next_token` is a value
    /// this store did not mint, which the caller refuses.
    ///
    /// The filters are the operation's own: `status` is required, so only the change
    /// sets standing in it are reported; `accessControl` keeps only the change sets
    /// carrying the value it names ("If you omit it, every change set in the status
    /// is listed"); and `generatedBy` keeps only the change sets that activity wrote
    /// ("If you omit it, change sets from every activity are listed. A change set
    /// without a `generatedBy` … matches no value").
    ///
    /// The order is the operation's own — "Lists an agent context's change sets that
    /// have the specified `status`, newest first" — so the walk is over when each
    /// change set was CREATED, the insertion sequence breaking a tie between two
    /// created in the same instant, which is what makes the order total and so a
    /// cursor over it sound.
    pub fn change_set_page(
        &self,
        agent_context_id: &str,
        status: &str,
        access_control: Option<&str>,
        generated_by: Option<&str>,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<ChangeSetSummary>, Option<String>)> {
        let resume_after = match next_token {
            None => None,
            Some(token) => Some(decode_page_cursor(
                &self.page_token_key,
                CHANGE_SET_PAGE_TOKEN_PREFIX,
                token,
            )?),
        };
        let (page, resume_at) = page_of(
            self.change_sets
                .values()
                .filter(|record| record.agent_context_id == agent_context_id)
                .filter(|record| record.status == status)
                .filter(|record| {
                    access_control.is_none_or(|wanted| record.access_control == wanted)
                })
                .filter(|record| {
                    generated_by
                        .is_none_or(|wanted| record.generated_by.as_deref() == Some(wanted))
                })
                .map(|record| (record_cursor(record.created_at, record.seq), record)),
            resume_after,
            page_size,
        );
        Some((
            page.iter().map(|record| record.summary()).collect(),
            resume_at.map(|cursor| {
                encode_page_cursor(&self.page_token_key, CHANGE_SET_PAGE_TOKEN_PREFIX, cursor)
            }),
        ))
    }
}

/// The modelled 404 for a change set this account does not hold under the agent
/// context the request named.
///
/// `ResourceType` carries no value for a change set, so the member every refusal of
/// this service fills with the kind it addressed is absent here; a change set carries
/// no ARN in this model either ("The change set's opaque instance ID. Requests take
/// it as `changeSetId`"), so the sentence names it by the id the request sent, and
/// spells the kind the way the service's own refusal does — one word, as the shape
/// `ChangeSetId` and the member `changeSetId` write it.
pub fn change_set_not_found(change_set_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("ChangeSet not found: {change_set_id}"),
        resource_id: Some(change_set_id.to_string()),
        resource_type: None,
    }
}
