// SPDX-License-Identifier: CC0-1.0

//! The user-defined attributes a contact of an instance carries, and the one rule that
//! writes them.
//!
//! The attributes are recorded on the contact itself — [`super::ChatContactRecord`] and
//! [`super::TaskContactRecord`] each hold their own map — because they are part of that
//! contact and are dropped with it. They are reached here rather than from one operation's
//! file because the operations that READ them and the ones that WRITE them address a
//! contact of an instance without saying which kind of start recorded it, exactly as a
//! contact read does ([`super::InstanceRecord::contact_detail`]): a writer that went to one
//! of the maps would report "no such contact" for a contact the instance does hold, and
//! would leave the two maps disagreeing about what an update does.
//!
//! The update rule itself is one sentence (see [`merged_attributes`]): the attributes a
//! request carries are written OVER the ones the contact already holds, so a key the
//! request does not mention keeps its value, and a key the request gives an empty value is
//! dropped.

use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use super::InstanceRecord;

/// The attributes a contact would hold after `update` is written over `stored`.
///
/// `UpdateContactAttributes` "creates or updates user-defined contact attributes
/// associated with the specified contact": it names the attributes to create or change
/// rather than the whole set the contact is to hold, so an entry the request does not
/// mention is left exactly as it was, and one it does mention takes the request's value.
///
/// An entry the request gives an EMPTY value is removed, which is what the operation's own
/// `Attributes` documentation states the way to take attributes off a contact is — "Remove
/// unnecessary attributes by setting their values to empty" — so the contact that comes out
/// of such an update holds neither the key nor the value.
///
/// Pure: it computes the result and writes nothing, so a caller can hold the result to the
/// bound a contact's attributes have to satisfy before anything is stored.
pub fn merged_attributes(
    stored: &BTreeMap<String, String>,
    update: &HashMap<String, String>,
) -> BTreeMap<String, String> {
    let mut merged = stored.clone();
    for (key, value) in update {
        if value.is_empty() {
            merged.remove(key);
        } else {
            merged.insert(key.clone(), value.clone());
        }
    }
    merged
}

/// What is wrong with the attributes a contact would HOLD, or `None` when nothing is.
///
/// One contact's attributes are bounded however they came to be — "You can have up to
/// 32,768 UTF-8 bytes across all attributes for a contact" — so the set an update leaves
/// behind is held to the same bound the set a start carried is, in the same words
/// ([`super::attributes_size_problem`]). The keys need no second check here: every key in
/// the set either came off a request that was held to the key rule
/// ([`super::attributes_problem`]) or was already stored under it.
pub fn stored_attributes_problem(attributes: &BTreeMap<String, String>) -> Option<String> {
    super::attributes_size_problem(
        attributes
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum(),
    )
}

impl InstanceRecord {
    /// The attributes the contact `contact_id` of this instance carries, whichever start
    /// recorded it, or `None` for an identifier this instance holds no contact under.
    ///
    /// The read half of [`InstanceRecord::contact_attributes_mut`], over the same two maps
    /// and in the same order, so a read and a write of one contact cannot resolve to
    /// different records.
    pub fn contact_attributes(&self, contact_id: &str) -> Option<&BTreeMap<String, String>> {
        if let Some(chat) = self.chat_contacts.get(contact_id) {
            return Some(&chat.attributes);
        }
        self.task_contacts
            .get(contact_id)
            .map(|task| &task.attributes)
    }

    /// The attributes of that same contact, to be WRITTEN, or `None` for an identifier this
    /// instance holds no contact under.
    ///
    /// A caller that writes through this moves the contact's last-update instant with it
    /// ([`InstanceRecord::write_contact_attributes`] is that one write), because a change to
    /// the contact that left the instant behind would have a contact read report a stale
    /// one.
    fn contact_attributes_mut(
        &mut self,
        contact_id: &str,
    ) -> Option<(&mut BTreeMap<String, String>, &mut SystemTime)> {
        if let Some(chat) = self.chat_contacts.get_mut(contact_id) {
            return Some((&mut chat.attributes, &mut chat.last_updated_at));
        }
        self.task_contacts
            .get_mut(contact_id)
            .map(|task| (&mut task.attributes, &mut task.last_updated_at))
    }

    /// Record `attributes` as the attributes the contact `contact_id` of this instance now
    /// carries, as of `now`, answering whether the instance holds such a contact at all.
    ///
    /// The ONE write of a contact's attributes: it stores the set the caller computed and
    /// moves the contact's last-update instant to `now`, so every operation that changes
    /// them leaves the record a contact read reports consistent with itself.
    pub fn write_contact_attributes(
        &mut self,
        contact_id: &str,
        attributes: BTreeMap<String, String>,
        now: SystemTime,
    ) -> bool {
        match self.contact_attributes_mut(contact_id) {
            None => false,
            Some((stored, last_updated_at)) => {
                *stored = attributes;
                *last_updated_at = now;
                true
            }
        }
    }
}
