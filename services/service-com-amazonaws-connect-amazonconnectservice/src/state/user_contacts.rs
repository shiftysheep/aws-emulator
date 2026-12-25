// SPDX-License-Identifier: CC0-1.0

//! The contacts at an agent's Contact Control Panel, and the dismissal that clears one of
//! them.
//!
//! One concern, so one file. A dismissal is the agent's, not the contact's — it clears a
//! contact the agent is still being shown and returns that agent to an available state — so it
//! is recorded on the user account the panel belongs to
//! ([`super::UserRecord::dismissed_contacts`]), which is what drops it with the user and with
//! the instance that holds them both. The contact itself is left exactly as it was: a
//! dismissal clears a panel, it ends nothing, and the contact stays a contact of the instance
//! that every contact read still reports.
//!
//! What a dismissal ADDRESSES is therefore a contact of an instance and an agent of that same
//! instance: both have to be ones the instance holds, and the agent is resolved first, because
//! the panel is that agent's and a request naming one this instance does not hold has no panel
//! to clear a contact from. The two faults are different answers
//! ([`DismissRefusal`]), which is why this states the rule and the handler words it.
//!
//! The contact's own state is NOT a condition of the call. `DismissUserContact` documents that
//! "Contacts can only be dismissed if they are in a MISSED, ERROR, ENDED, or REJECTED state in
//! the Agent Event Stream" (`smithy_query(query="operation",operation="DismissUserContact")`),
//! and the recorded behaviour this service is held to serves a dismissal of a contact that has
//! NOT disconnected, so that sentence describes when an agent's panel offers the dismissal
//! rather than a request the service refuses: a panel showing a contact clears it whatever the
//! contact is doing.

use std::time::SystemTime;

use super::{InstanceRecord, UserRecord};

/// How many dismissals one agent's panel keeps.
///
/// The emulator's own bound on the store: the records live for the life of the process and a
/// caller can drive a dismissal per contact, so the set has to be capped — the longest-ago
/// dismissal is dropped to make room ([`UserRecord::remember_dismissal`]), which loses only the
/// knowledge that a long-ago contact had already been cleared. Released by deleting the user or
/// the instance.
pub const DISMISSED_CONTACTS_PER_USER: usize = 1_000;

/// Why a dismissal cleared no contact from a panel.
///
/// The two faults are the two resources the call addresses, and this service answers them in
/// different sentences, so the rule names them rather than wording them: the handler that
/// applies it is where this service's sentences live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DismissRefusal {
    /// The addressed instance holds no user account under that identifier, so there is no panel
    /// to clear a contact from.
    NoSuchUser,
    /// The addressed instance holds no contact under that identifier, so the panel was asked to
    /// clear nothing it could hold.
    NoSuchContact,
}

impl InstanceRecord {
    /// Whether this instance holds a contact under `contact_id`, whichever start recorded it.
    ///
    /// ONE lookup over every contact the instance holds, for the same reason
    /// [`InstanceRecord::contact_detail`] is one lookup: an operation addresses a contact
    /// without saying which kind of start made it, so a reader that went to one of the maps
    /// would answer "no such contact" for a contact the instance does hold.
    #[must_use]
    pub fn holds_contact(&self, contact_id: &str) -> bool {
        self.chat_contacts.contains_key(contact_id) || self.task_contacts.contains_key(contact_id)
    }

    /// Clear the contact `contact_id` from the panel of this instance's user `user_id` at
    /// `now`, or say why nothing was cleared.
    ///
    /// The whole rule in one place, so the decision is made from the stored records: the agent
    /// whose panel it is and the contact being cleared both have to be ones this instance
    /// holds, and the agent is resolved first because the panel is theirs. Nothing is cleared,
    /// and nothing is written, for a request that resolves either to nothing; the module docs
    /// state why the contact's own state is no part of this.
    ///
    /// A contact this agent has ALREADY dismissed stays dismissed as it was: the panel no
    /// longer shows it, so clearing it again changes nothing and keeps the instant it was first
    /// cleared at.
    pub fn dismiss_contact_from_panel(
        &mut self,
        user_id: &str,
        contact_id: &str,
        now: SystemTime,
    ) -> Result<(), DismissRefusal> {
        if !self.users.contains_key(user_id) {
            return Err(DismissRefusal::NoSuchUser);
        }
        if !self.holds_contact(contact_id) {
            return Err(DismissRefusal::NoSuchContact);
        }
        let user = self
            .users
            .get_mut(user_id)
            .ok_or(DismissRefusal::NoSuchUser)?;
        user.remember_dismissal(contact_id, now);
        Ok(())
    }
}

impl UserRecord {
    /// When this agent dismissed the contact `contact_id` from their panel, if they have.
    #[must_use]
    pub fn dismissed_contact_at(&self, contact_id: &str) -> Option<SystemTime> {
        self.dismissed_contacts.get(contact_id).copied()
    }

    /// Record that this agent's panel no longer shows the contact `contact_id`, cleared at
    /// `now`.
    ///
    /// A contact already cleared keeps the instant it was cleared at, so a repeated dismissal
    /// leaves the same state the first one did. The set is capped by
    /// [`DISMISSED_CONTACTS_PER_USER`]: the longest-ago dismissal makes room for a new one.
    pub fn remember_dismissal(&mut self, contact_id: &str, now: SystemTime) {
        if self.dismissed_contacts.contains_key(contact_id) {
            return;
        }
        while self.dismissed_contacts.len() >= DISMISSED_CONTACTS_PER_USER {
            let Some(oldest) = self
                .dismissed_contacts
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.dismissed_contacts.remove(&oldest);
        }
        self.dismissed_contacts.insert(contact_id.to_string(), now);
    }
}
