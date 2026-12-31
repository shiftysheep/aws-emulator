// SPDX-License-Identifier: CC0-1.0

//! MEDIA REPLICATION: which meeting a `PrimaryMeetingId` may name, and what becomes of the
//! replicas attached to a meeting when that meeting is deleted.
//!
//! `CreateMeetingRequest$PrimaryMeetingId` documents "When specified, replicates the media
//! from the primary meeting to the new meeting"
//! (`smithy_query(query="doc",shape="CreateMeetingRequest",member="PrimaryMeetingId")`, which
//! `CreateMeetingWithAttendeesRequest$PrimaryMeetingId` repeats word for word), so a meeting
//! created with that member carries no media of its own: what its attendees send and receive
//! is the PRIMARY's, which is already why the replica's attendees' capability set is not the
//! replica's to write ([`super::replica_capability_write_refusal`]).
//!
//! Two facts follow from that one link, and both are stated here so the operations that read
//! them cannot disagree about it:
//!
//! * a meeting whose media is itself replicated from another has no media to replicate on, so
//!   it cannot be a primary ([`primary_meeting_refusal`]);
//! * a replica's media is the primary's, so it does not outlive the primary: deleting the
//!   primary ends every meeting replicating it
//!   ([`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::forget_meeting_and_replicas`]).
//!
//! The link itself is the stored `Meeting$PrimaryMeetingId` of each replica — the one record
//! of it, written by the create that was given the member and read back by every projection —
//! so no second index of "who replicates whom" can disagree with what a `GetMeeting` reports.

use super::*;

/// How a create naming a `PrimaryMeetingId` that cannot be a primary is refused.
///
/// Entirely fixed text: nothing of the request or of this store is interpolated into it — the
/// fact being reported is that the meeting named is not one whose media can be replicated,
/// which is the same fact whichever meeting it was.
pub const INVALID_PRIMARY_MEETING_MESSAGE: &str = "Invalid primary meeting";

/// `BadRequestException`'s payload for a create whose `PrimaryMeetingId` names a meeting that
/// cannot be a primary.
pub fn invalid_primary_meeting() -> BadRequestException {
    bad_request(INVALID_PRIMARY_MEETING_MESSAGE)
}

/// `None` when a create may replicate the media of the meeting its `PrimaryMeetingId` names,
/// or the modelled `BadRequestException` when that meeting is itself a REPLICA.
///
/// A replica's media is the primary's rather than its own, so there is nothing of its own for
/// a further meeting to replicate: a chain of replicas is refused at the second link. The
/// verdict is read from the meeting the id RESOLVES to in this store, which is the only place
/// that fact is recorded.
///
/// A create naming no `PrimaryMeetingId` asks to replicate nothing, and an id this store holds
/// no meeting under resolves to nothing this verdict can read — neither is refused here: what
/// is refused is naming a meeting that exists and is a replica.
///
/// Both creates read this ONE verdict, so neither can admit a replication the other would
/// refuse, and both read it BEFORE anything is minted, stored or recorded against the
/// request's `ClientRequestToken` — a refused create leaves the stores exactly as they were,
/// so the same token names no meeting afterwards and a retry of it against a genuine primary
/// creates the replica it asks for.
#[must_use]
pub fn primary_meeting_refusal(
    store: &ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState,
    primary_meeting_id: Option<&str>,
) -> Option<BadRequestException> {
    let primary = primary_meeting_id.filter(|id| !id.is_empty())?;
    store
        .meetings
        .get(primary)
        .is_some_and(StoredMeeting::is_replica)
        .then(invalid_primary_meeting)
}

impl ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState {
    /// The `MeetingId` of every meeting this store holds whose stored `PrimaryMeetingId` names
    /// `meeting_id` — the meetings replicating that meeting's media.
    ///
    /// In `MeetingId` order, which is a total order over the ids themselves, so the answer does
    /// not depend on how the map was filled and a caller acting on it does so in one order.
    #[must_use]
    pub fn replicas_of(&self, meeting_id: &str) -> Vec<String> {
        let mut replicas: Vec<String> = self
            .meetings
            .iter()
            .filter(|(_, stored)| {
                stored.meeting.primary_meeting_id.as_deref() == Some(meeting_id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        replicas.sort();
        replicas
    }

    /// End the meeting `meeting_id` names together with every replica attached to it, and
    /// answer the records removed — the named meeting first, then its replicas in
    /// [`Self::replicas_of`] order. Empty when this store held no meeting under that id.
    ///
    /// The named meeting is forgotten as [`Self::forget_meeting`] forgets one, so a later
    /// reader of its id is told the meeting ENDED. A replica is removed WITHOUT that record
    /// ([`Self::drop_meeting_record`]): the delete stated an outcome for the meeting the call
    /// NAMED, and the replica is gone because the media it replicated is, which no call of the
    /// client's asked for — so its id reads as one this service holds no meeting under, the
    /// answer every other unheld `MeetingId` earns
    /// ([`Self::meeting_absent`]).
    ///
    /// Only meetings replicating the named meeting are removed; an unrelated meeting, and a
    /// replica of a DIFFERENT primary, are left exactly as they were. A replica cannot itself
    /// be a primary ([`primary_meeting_refusal`]), so the removal is one level deep by
    /// construction rather than by choice.
    ///
    /// The caller is the one that publishes what follows from each removed record — the
    /// withdrawal of its ARN from the family's shared tag directory, and the meeting and
    /// attendee events its `NotificationsConfiguration` targets are owed — for every record
    /// answered, because those live in stores this one does not reach.
    pub fn forget_meeting_and_replicas(&mut self, meeting_id: &str) -> Vec<StoredMeeting> {
        let Some(ended) = self.forget_meeting(meeting_id) else {
            return Vec::new();
        };
        let mut removed = vec![ended];
        for replica in self.replicas_of(meeting_id) {
            removed.extend(self.drop_meeting_record(&replica));
        }
        removed
    }
}
