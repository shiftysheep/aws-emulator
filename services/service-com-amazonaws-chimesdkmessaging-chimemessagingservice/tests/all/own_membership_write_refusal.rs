// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for every write a caller makes of its OWN membership of a channel.
//!
//! RULE under test: a write of the caller's own membership is served only while the channel
//! holds that membership, and refused with the modelled `ForbiddenException` (HTTP 403,
//! `Code` `Forbidden`) otherwise, worded for WHICH of the two things emptied it — a caller
//! the channel BANS is out of the channel altogether, so it carries the ban's sentence,
//! while a caller that simply holds no membership of the channel carries this service's
//! insufficient-access sentence. The model states the member capability on
//! `CreateChannelMembership` ("Leave the channel", marking it read, its own preferences) and
//! on `CreateChannelBan` that a banned identity "is automatically kicked from the channel",
//! so each such write has nothing of its own to change for either caller — and every one of
//! them has to say the same thing about the same membership, since they are one fact about
//! one record.
//!
//! The rows span what the rule generalises over: WHICH write addresses the own membership
//! (`DeleteChannelMembership` leaving, `UpdateChannelReadMarker`,
//! `PutChannelMembershipPreferences`), WHY the caller holds no membership (banned out of the
//! channel, removed from it, never joined it), WHICH identity kind calls (an
//! `AppInstanceUser` the harness names, a numbered one, an `AppInstanceBot`) and which
//! channel `Mode` and `Privacy` the membership would live on.
//!
//! Every case drives real HTTP through the production router — restJson1 in, restJson1 out —
//! so nothing passes by reading a handler's Rust types, and the verdicts are computed from
//! the one persisted channel store.

use serde_json::json;

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator` and `channel_messaging.rs`'s `@httpLabel` encoder
// rather than copying either.
use crate::channel_membership::{
    listed_members, Emulator, Reply, APP_INSTANCE, BANNED, BOT, CREATOR, INSUFFICIENT_ACCESS,
    MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// Which write of the caller's OWN membership a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// `DELETE /channels/{ChannelArn}/memberships/{MemberArn}` with `MemberArn` equal to the
    /// bearer: the member leaving the channel.
    Leave,
    /// `PUT /channels/{ChannelArn}/readMarker`: the marker kept on the caller's membership.
    MarkRead,
    /// `PUT /channels/{ChannelArn}/memberships/{MemberArn}/preferences` for the caller's own
    /// membership.
    SetPreferences,
}

impl Write {
    /// The status this write answers a caller that DOES hold the membership, as the model
    /// binds it (`smithy_query(query="operation",
    /// operation="DeleteChannelMembership,UpdateChannelReadMarker,PutChannelMembershipPreferences")`).
    fn served_status(self) -> u16 {
        match self {
            Self::Leave => 204,
            Self::MarkRead | Self::SetPreferences => 200,
        }
    }
}

/// What the channel holds for the caller when the write is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The caller is a member of the channel.
    Member,
    /// The caller was a member and `CreateChannelBan` took it out of the channel.
    Banned,
    /// The caller was a member and a moderator removed its membership.
    Removed,
    /// The caller never joined the channel.
    NeverJoined,
}

impl Standing {
    /// The `Message` a write of the caller's own membership owes this standing, and `None`
    /// for the standing the write is served to.
    fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Member => None,
            Self::Banned => Some(BANNED),
            Self::Removed | Self::NeverJoined => Some(INSUFFICIENT_ACCESS),
        }
    }
}

/// One row: the channel the membership would live on, the bearer that writes its own
/// membership, what the channel holds for that bearer, and which write it makes.
struct Case {
    label: &'static str,
    mode: &'static str,
    privacy: &'static str,
    caller: String,
    standing: Standing,
    write: Write,
}

/// Drive `write` as `bearer` against its OWN membership of `channel`.
async fn own_membership_write(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    write: Write,
) -> Reply {
    match write {
        Write::Leave => emulator.remove_member(bearer, channel, bearer).await,
        Write::MarkRead => {
            emulator
                .call(
                    bearer,
                    "PUT",
                    &format!("/channels/{}/readMarker", encode(channel)),
                    None,
                )
                .await
        }
        Write::SetPreferences => {
            emulator
                .call(
                    bearer,
                    "PUT",
                    &format!(
                        "/channels/{}/memberships/{}/preferences",
                        encode(channel),
                        encode(bearer)
                    ),
                    Some(&json!({
                        "Preferences": { "PushNotifications": { "AllowNotifications": "ALL" } }
                    })),
                )
                .await
        }
    }
}

/// Build the channel the row needs and bring `case.caller` to the standing it names.
async fn channel_for(emulator: &Emulator, case: &Case, token: &str) -> String {
    // The channel's creator is its first member and stays one throughout, so no verdict
    // below can be the answer a channel with an empty roster always gives.
    let channel = emulator
        .channel(case.label, token, case.mode, case.privacy)
        .await;

    if case.standing != Standing::NeverJoined {
        let joined = emulator
            .add_member(CREATOR, &channel, &case.caller, "DEFAULT")
            .await;
        assert_eq!(
            joined.status, 201,
            "case {:?}: seeding the caller's membership must answer 201, got {} {:?}",
            case.label, joined.status, joined.body
        );
    }
    match case.standing {
        Standing::Banned => {
            let banned = emulator.ban(CREATOR, &channel, &case.caller).await;
            assert_eq!(
                banned.status, 201,
                "case {:?}: banning the caller must answer 201, got {} {:?}",
                case.label, banned.status, banned.body
            );
        }
        Standing::Removed => {
            let removed = emulator
                .remove_member(CREATOR, &channel, &case.caller)
                .await;
            assert_eq!(
                removed.status, 204,
                "case {:?}: removing the caller's membership must answer 204, got {} {:?}",
                case.label, removed.status, removed.body
            );
        }
        Standing::Member | Standing::NeverJoined => {}
    }
    channel
}

/// Assert `reply` is this service's membership refusal, whole: status, `x-amzn-errortype`,
/// the restJson1 `__type` discriminator, `Code` and the sentence the standing owes.
fn assert_refused(label: &str, write: Write, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 403,
        "case {label:?}, {write:?}: expected HTTP 403, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type, "ForbiddenException",
        "case {label:?}, {write:?}: expected x-amzn-errortype \"ForbiddenException\", got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.error_code(),
        "ForbiddenException",
        "case {label:?}, {write:?}: expected __type \"ForbiddenException\", got {:?}",
        reply.body
    );
    assert_eq!(
        reply.body["Code"].as_str(),
        Some("Forbidden"),
        "case {label:?}, {write:?}: expected Code \"Forbidden\", got {:?}",
        reply.body["Code"]
    );
    assert_eq!(
        reply.error_message(),
        message,
        "case {label:?}, {write:?}: expected Message {message:?}, got {:?}",
        reply.body
    );
}

/// The rows of the table: every standing crossed with every write, over both `ChannelMode`
/// values, both `ChannelPrivacy` values and three identity kinds.
fn cases() -> Vec<Case> {
    // A numbered `AppInstanceUser` the shared harness registers, so one caller is an identity
    // neither of the suite's named constants.
    let numbered = format!("{APP_INSTANCE}/user/member3");
    let mut cases = Vec::new();
    for (index, (caller, mode, privacy)) in [
        (MEMBER.to_string(), "UNRESTRICTED", "PUBLIC"),
        (BOT.to_string(), "RESTRICTED", "PRIVATE"),
        (numbered.clone(), "RESTRICTED", "PUBLIC"),
        (OUTSIDER.to_string(), "UNRESTRICTED", "PRIVATE"),
    ]
    .into_iter()
    .enumerate()
    {
        for standing in [
            Standing::Member,
            Standing::Banned,
            Standing::Removed,
            Standing::NeverJoined,
        ] {
            for write in [Write::Leave, Write::MarkRead, Write::SetPreferences] {
                cases.push(Case {
                    label: LABELS[index],
                    mode,
                    privacy,
                    caller: caller.clone(),
                    standing,
                    write,
                });
            }
        }
    }
    cases
}

/// One label per channel shape in [`cases`], in the same order.
const LABELS: [&str; 4] = [
    "an AppInstanceUser on an unrestricted public channel",
    "an AppInstanceBot on a restricted private channel",
    "a numbered AppInstanceUser on a restricted public channel",
    "an identity with no other role on an unrestricted private channel",
];

/// RULE: every write of the caller's own membership weighs the one fact — whether the
/// channel holds that membership — and words its refusal for WHY it does not: the ban's
/// sentence for a caller the channel bans, this service's insufficient-access sentence for a
/// caller that holds no membership at all. The same caller on the same channel therefore
/// gets the same answer from each of the three writes.
#[tokio::test]
async fn every_write_of_the_callers_own_membership_answers_the_one_way() {
    let emulator = Emulator::new();
    for (index, case) in cases().iter().enumerate() {
        let channel = channel_for(&emulator, case, &format!("own-membership-{index}")).await;
        let reply = own_membership_write(&emulator, &case.caller, &channel, case.write).await;

        match case.standing.refusal() {
            Some(message) => {
                assert_refused(case.label, case.write, &reply, message);
                // A refused write leaves the channel exactly as it was: the member that
                // stayed is still listed and the caller still is not.
                let roster =
                    listed_members(&emulator.list_memberships(CREATOR, &channel, None).await);
                assert!(
                    roster.contains(&CREATOR.to_string()) && !roster.contains(&case.caller),
                    "case {:?}, {:?}: the refused write must leave the roster alone, got \
                     {roster:?}",
                    case.label,
                    case.write
                );
            }
            None => {
                assert_eq!(
                    reply.status,
                    case.write.served_status(),
                    "case {:?}, {:?}: expected HTTP {}, got {} {:?}",
                    case.label,
                    case.write,
                    case.write.served_status(),
                    reply.status,
                    reply.body
                );
                // The write reached the STORE: leaving drops the membership, and the other
                // two leave it in place for the member to keep writing.
                let roster =
                    listed_members(&emulator.list_memberships(CREATOR, &channel, None).await);
                let held = roster.contains(&case.caller);
                assert_eq!(
                    held,
                    case.write != Write::Leave,
                    "case {:?}, {:?}: expected the caller's membership {} the write, got \
                     roster {roster:?}",
                    case.label,
                    case.write,
                    if case.write == Write::Leave {
                        "gone after"
                    } else {
                        "still held after"
                    }
                );
            }
        }
    }
}

/// RULE, read the other direction: the standing is what decides, not the identity or the
/// path — the very same caller that was refused is served again once the channel holds its
/// membership once more, and a ban lifted is not by itself a membership.
#[tokio::test]
async fn the_refusal_tracks_the_membership_rather_than_the_caller() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("ban lifted", "own-membership-relifted", "UNRESTRICTED", "PUBLIC")
        .await;
    let joined = emulator.add_member(CREATOR, &channel, OUTSIDER, "DEFAULT").await;
    assert_eq!(
        joined.status, 201,
        "seeding the caller's membership must answer 201, got {} {:?}",
        joined.status, joined.body
    );
    let banned = emulator.ban(CREATOR, &channel, OUTSIDER).await;
    assert_eq!(
        banned.status, 201,
        "banning the caller must answer 201, got {} {:?}",
        banned.status, banned.body
    );

    // Banned: every write of the own membership carries the ban's sentence.
    for write in [Write::Leave, Write::MarkRead, Write::SetPreferences] {
        let reply = own_membership_write(&emulator, OUTSIDER, &channel, write).await;
        assert_refused("banned", write, &reply, BANNED);
    }

    // The ban lifted is not a membership: the channel holds none for the caller again, so the
    // same three writes now carry the insufficient-access sentence instead.
    let unbanned = emulator
        .call(
            CREATOR,
            "DELETE",
            &format!("/channels/{}/bans/{}", encode(&channel), encode(OUTSIDER)),
            None,
        )
        .await;
    assert_eq!(
        unbanned.status, 204,
        "lifting the ban must answer 204, got {} {:?}",
        unbanned.status, unbanned.body
    );
    for write in [Write::Leave, Write::MarkRead, Write::SetPreferences] {
        let reply = own_membership_write(&emulator, OUTSIDER, &channel, write).await;
        assert_refused("ban lifted, no membership", write, &reply, INSUFFICIENT_ACCESS);
    }

    // Re-added, the same caller is served by each of the three writes again — the marker and
    // the preferences on the membership it regained, and finally the leave that gives it up.
    let readded = emulator.add_member(CREATOR, &channel, OUTSIDER, "DEFAULT").await;
    assert_eq!(
        readded.status, 201,
        "re-adding the caller must answer 201, got {} {:?}",
        readded.status, readded.body
    );
    for write in [Write::MarkRead, Write::SetPreferences, Write::Leave] {
        let reply = own_membership_write(&emulator, OUTSIDER, &channel, write).await;
        assert_eq!(
            reply.status,
            write.served_status(),
            "case \"re-added\", {write:?}: expected HTTP {}, got {} {:?}",
            write.served_status(),
            reply.status,
            reply.body
        );
    }

    // And the leave above really removed it: the roster no longer lists the caller, and the
    // next write of that membership is refused as a caller holding none.
    let roster = listed_members(&emulator.list_memberships(CREATOR, &channel, None).await);
    assert!(
        !roster.contains(&OUTSIDER.to_string()),
        "case \"re-added\": the leave must drop the caller from the roster, got {roster:?}"
    );
    let after = own_membership_write(&emulator, OUTSIDER, &channel, Write::MarkRead).await;
    assert_refused("left again", Write::MarkRead, &after, INSUFFICIENT_ACCESS);
    assert_eq!(
        after.body.get("ChannelArn"),
        None,
        "case \"left again\": the refusal must carry no channel, got {:?}",
        after.body
    );
}
