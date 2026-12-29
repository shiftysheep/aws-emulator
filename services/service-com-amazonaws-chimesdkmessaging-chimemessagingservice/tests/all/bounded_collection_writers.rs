// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO writes each collection this crate's own storage bounds count.
//!
//! RULE under test: each of this crate's storage bounds rests on the set of writers the
//! collection it counts has, so every writer that set names really does write that ONE
//! collection — a channel's message list, the channel map, a channel's membership set and
//! its moderator set each have more than one, and a write the CLOCK owes is one of them.
//! The cases drive each writer and read the collection the bound counts afterwards, so a
//! writer that stopped writing it, or one the store never reaches, fails here.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — and then reads the stored collection itself rather than a
//! listing, because what the bounds count is the collection and not what a reader pages from
//! it. The tables span the writers each collection has: for the messages, the send, an
//! administrator's delete and a channel flow's denial; for the channel map, the create, the
//! caller's delete and the deletion a channel's own expiration settings owe; for the
//! memberships, the single add, the batch add, the seeds a create carries, the removal and
//! the ban; for the moderators, the create's bearer, the moderators a create seeds, the
//! promotion, the withdrawal and the ban.
//!
//! The expiry row's interval is measured in DAYS, so no case waits for one: the stored
//! channel's own creation instant is placed in the past (nothing in the API moves it), which
//! is the same store the service would hold had the channel been created that long ago.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::{
    ComAmazonawsChimesdkmessagingChimemessagingserviceState, DELETION_WINDOW_MILLIS,
    MILLIS_PER_EXPIRATION_DAY,
};

// ONE bearer-aware harness, ONE percent-encoder, ONE numbered identity and ONE processor
// description per test binary: this suite drives the siblings' helpers rather than copying
// any of them.
use crate::channel_flow_processing::{callback_id, processor};
use crate::channel_membership::{Emulator, APP_INSTANCE, CREATOR};
use crate::channel_messaging::encode;
use crate::channel_moderation_authority::member;

/// An identity of [`APP_INSTANCE`] recorded as an ADMINISTRATOR of it: the model reserves
/// `DeleteChannelMessage` to that role, so it is the bearer the message-removal row calls as.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/frank";

/// The `ExpirationDays` the clock-owed deletion row configures: the modelled minimum
/// (`smithy_query(query="shape", shape="ExpirationSettings")`, `range 1..5475`), so the row
/// places the channel's creation the fewest days back that owes its deletion.
const EXPIRATION_DAYS: i64 = 1;

/// The entries each bounded collection of one stored channel holds right now.
///
/// Read from the store the bounds count rather than from a listing: what a census is about is
/// the collection the bound counts, so a row that read a response could not tell a collection
/// that was written from one a reader merely reports.
#[derive(Debug)]
struct Stored {
    /// The `MessageId`s the channel holds, sorted.
    messages: Vec<String>,
    /// The member ARNs the channel's membership set holds, sorted.
    members: Vec<String>,
    /// The moderator ARNs the channel's moderator set holds, sorted.
    moderators: Vec<String>,
}

/// [`Stored`] for the channel `channel_arn` names.
fn stored(emulator: &Emulator, case: &str, channel_arn: &str) -> Stored {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let store = store.lock();
    let channel = store
        .channels
        .get(channel_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the channel under test must be stored"));
    let mut messages: Vec<String> = channel
        .messages
        .iter()
        .map(|message| message.message_id.clone())
        .collect();
    let mut members: Vec<String> = channel
        .memberships
        .iter()
        .map(|membership| membership.member_arn.clone())
        .collect();
    let mut moderators: Vec<String> = channel
        .moderators
        .iter()
        .map(|moderator| moderator.moderator_arn.clone())
        .collect();
    messages.sort();
    members.sort();
    moderators.sort();
    Stored {
        messages,
        members,
        moderators,
    }
}

/// The ARNs the channel map holds, sorted — the collection the stored-channel bound counts.
fn stored_channels(emulator: &Emulator) -> Vec<String> {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let store = store.lock();
    let mut arns: Vec<String> = store.channels.keys().cloned().collect();
    arns.sort();
    arns
}

/// Assert the collection `what` holds exactly `expected`, naming the case and the entries it
/// actually holds.
fn assert_entries(case: &str, what: &str, actual: &[String], expected: &[String]) {
    let mut wanted = expected.to_vec();
    wanted.sort();
    assert_eq!(
        actual, wanted,
        "case {case:?}: {what} must hold {wanted:?}, got {actual:?}"
    );
}

/// `POST /channels` as [`CREATOR`] carrying `extra` beside the members every row shares,
/// answering the minted ARN.
async fn create_channel(
    emulator: &Emulator,
    case: &str,
    token: &str,
    extra: &[(&str, Value)],
) -> String {
    let mut request = json!({
        "AppInstanceArn": APP_INSTANCE,
        "Name": token,
        "Mode": "UNRESTRICTED",
        "Privacy": "PUBLIC",
        "ClientRequestToken": token,
    });
    for (member_name, value) in extra {
        request[*member_name] = value.clone();
    }
    let reply = emulator
        .call(CREATOR, "POST", "/channels", Some(&request))
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: CreateChannel must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateChannel must return a ChannelArn"))
        .to_string()
}

/// `SendChannelMessage` as `bearer`, answering the `MessageId` the send acknowledged.
async fn send_message(
    emulator: &Emulator,
    case: &str,
    bearer: &str,
    channel: &str,
    token: &str,
) -> String {
    let reply = emulator.send(bearer, channel, "a body", token).await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: SendChannelMessage must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: SendChannelMessage must return a MessageId"))
        .to_string()
}

#[tokio::test]
/// RULE: a channel's message list has more than one writer — `SendChannelMessage` appends to
/// it, an administrator's `DeleteChannelMessage` takes one out of it, and a channel flow's
/// `ChannelFlowCallback` carrying `DeleteResource` takes one out of it as well — and every one
/// of them writes the ONE list the per-channel message bound counts.
async fn every_writer_of_a_channels_message_list_writes_the_list_the_bound_counts() {
    let emulator = Emulator::new();
    emulator.publish_identity(ADMIN);
    emulator.record_administrator(APP_INSTANCE, ADMIN);

    // The send and the administrator's delete, on a channel no channel flow processes.
    let case = "an administrator's delete";
    let channel = create_channel(&emulator, case, "writers-message-delete", &[]).await;
    let kept = send_message(&emulator, case, CREATOR, &channel, "writers-kept").await;
    let doomed = send_message(&emulator, case, CREATOR, &channel, "writers-doomed").await;
    assert_entries(
        case,
        "the channel's message list after two sends",
        &stored(&emulator, case, &channel).messages,
        &[kept.clone(), doomed.clone()],
    );

    let deleted = emulator
        .call(
            ADMIN,
            "DELETE",
            &format!(
                "/channels/{}/messages/{}",
                encode(&channel),
                encode(&doomed)
            ),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: DeleteChannelMessage must answer 204, got {} {:?}",
        deleted.status, deleted.body
    );
    assert_entries(
        case,
        "the channel's message list after the delete",
        &stored(&emulator, case, &channel).messages,
        &[kept],
    );

    // The channel flow's DENIAL, on a channel whose associated flow is processing the message.
    let case = "a channel flow's denial";
    let flow_channel = create_channel(&emulator, case, "writers-message-denial", &[]).await;
    let flow = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": "writers-flow",
                "ClientRequestToken": "writers-flow",
                "Processors": [processor(1, "CONTINUE")],
            })),
        )
        .await;
    assert_eq!(
        flow.status, 201,
        "case {case:?}: CreateChannelFlow must answer 201, got {} {:?}",
        flow.status, flow.body
    );
    let flow_arn = flow.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateChannelFlow must return a ChannelFlowArn"))
        .to_string();
    let associated = emulator
        .call(
            CREATOR,
            "PUT",
            &format!("/channels/{}/channel-flow", encode(&flow_channel)),
            Some(&json!({ "ChannelFlowArn": flow_arn })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: AssociateChannelFlow must answer 200, got {} {:?}",
        associated.status, associated.body
    );

    let processing = send_message(
        &emulator,
        case,
        CREATOR,
        &flow_channel,
        "writers-processing",
    )
    .await;
    assert_entries(
        case,
        "the channel's message list while the flow processes the message",
        &stored(&emulator, case, &flow_channel).messages,
        std::slice::from_ref(&processing),
    );

    let denied = emulator
        .call(
            CREATOR,
            "POST",
            &format!(
                "/channels/{}?operation=channel-flow-callback",
                encode(&flow_channel)
            ),
            Some(&json!({
                "CallbackId": callback_id("writers-denial"),
                "DeleteResource": true,
                "ChannelMessage": { "MessageId": processing },
            })),
        )
        .await;
    assert_eq!(
        denied.status, 200,
        "case {case:?}: ChannelFlowCallback must answer 200, got {} {:?}",
        denied.status, denied.body
    );
    assert_entries(
        case,
        "the channel's message list after the denial",
        &stored(&emulator, case, &flow_channel).messages,
        &[],
    );
}

#[tokio::test]
/// RULE: the channel map has more than one writer — `CreateChannel` adds a channel,
/// `DeleteChannel` reclaims one for the caller that asks, and the deletion a channel's own
/// `ExpirationSettings` owe removes one with no caller asking at all — and every one of them
/// writes the ONE map the stored-channel bound counts.
async fn every_writer_of_the_channel_map_writes_the_map_the_bound_counts() {
    let emulator = Emulator::new();
    assert_entries(
        "an empty store",
        "the channel map before any create",
        &stored_channels(&emulator),
        &[],
    );

    // `CreateChannel`, three times: one channel each row goes on to write differently.
    let kept = create_channel(&emulator, "the create", "writers-channel-kept", &[]).await;
    let reclaimed = create_channel(&emulator, "the create", "writers-channel-deleted", &[]).await;
    let expiring = create_channel(
        &emulator,
        "the create",
        "writers-channel-expiring",
        &[(
            "ExpirationSettings",
            json!({
                "ExpirationDays": EXPIRATION_DAYS,
                "ExpirationCriterion": "CREATED_TIMESTAMP",
            }),
        )],
    )
    .await;
    assert_entries(
        "the create",
        "the channel map after three creates",
        &stored_channels(&emulator),
        &[kept.clone(), reclaimed.clone(), expiring.clone()],
    );

    // `DeleteChannel`: the reclamation a caller asks for.
    let case = "the caller's delete";
    let deleted = emulator
        .call(
            CREATOR,
            "DELETE",
            &format!("/channels/{}", encode(&reclaimed)),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: DeleteChannel must answer 204, got {} {:?}",
        deleted.status, deleted.body
    );
    assert_entries(
        case,
        "the channel map after the delete",
        &stored_channels(&emulator),
        &[kept.clone(), expiring.clone()],
    );

    // The deletion the CLOCK owes: the channel's configured interval, and the deletion window
    // that follows it, are placed in the past, with a whole further day of room so nothing
    // here depends on how fast the host runs.
    let case = "the deletion the clock owes";
    {
        let store = emulator
            .engine()
            .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
        let mut store = store.lock();
        let channel = store
            .channels
            .get_mut(&expiring)
            .unwrap_or_else(|| panic!("case {case:?}: the expiring channel must be stored"));
        channel.created_millis -= EXPIRATION_DAYS * MILLIS_PER_EXPIRATION_DAY
            + DELETION_WINDOW_MILLIS
            + MILLIS_PER_EXPIRATION_DAY;
    }
    // No caller asks for that channel's deletion: a request addressed to ANOTHER channel is
    // what reaches the store, and the deletion is materialised there.
    let unrelated = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}", encode(&kept)),
            None,
        )
        .await;
    assert_eq!(
        unrelated.status, 200,
        "case {case:?}: DescribeChannel of the channel that is NOT expiring must answer 200, \
         got {} {:?}",
        unrelated.status, unrelated.body
    );
    assert_entries(
        case,
        "the channel map after the clock-owed deletion",
        &stored_channels(&emulator),
        &[kept],
    );
}

#[tokio::test]
/// RULE: a channel's membership set has more than one writer — `CreateChannelMembership`,
/// each member of a `BatchCreateChannelMembership` and each member `CreateChannel` seeds all
/// add to it, while `DeleteChannelMembership` and `CreateChannelBan` both take a member out
/// of it — and every one of them writes the ONE set the per-channel membership bound counts.
async fn every_writer_of_a_channels_membership_set_writes_the_set_the_bound_counts() {
    let emulator = Emulator::new();
    let seeded = [member(1), member(2)];
    let added = member(3);
    let batched = [member(4), member(5)];
    let removed = member(6);
    let banned = member(7);

    // `CreateChannel`: its bearer is the channel's first member, and each `MemberArns` entry
    // the create seeds is written by the same membership write the adds below reach.
    let case = "the members a create seeds";
    let channel = create_channel(
        &emulator,
        case,
        "writers-memberships",
        &[("MemberArns", json!(seeded))],
    )
    .await;
    let mut expected = vec![CREATOR.to_string()];
    expected.extend(seeded.iter().cloned());
    assert_entries(
        case,
        "the membership set a create seeded",
        &stored(&emulator, case, &channel).members,
        &expected,
    );

    // `CreateChannelMembership`, and the two members a removal row and a ban row act on.
    let case = "the single-member add";
    for joining in [&added, &removed, &banned] {
        let reply = emulator
            .add_member(CREATOR, &channel, joining, "DEFAULT")
            .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: CreateChannelMembership of {joining} must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        expected.push(joining.clone());
    }
    assert_entries(
        case,
        "the membership set after the single-member adds",
        &stored(&emulator, case, &channel).members,
        &expected,
    );

    // `BatchCreateChannelMembership`: one membership write per member of the batch.
    let case = "the batch add";
    let batch = emulator
        .call(
            CREATOR,
            "POST",
            &format!(
                "/channels/{}/memberships?operation=batch-create",
                encode(&channel)
            ),
            Some(&json!({ "MemberArns": batched, "Type": "DEFAULT" })),
        )
        .await;
    assert_eq!(
        batch.status, 200,
        "case {case:?}: BatchCreateChannelMembership must answer 200, got {} {:?}",
        batch.status, batch.body
    );
    assert_eq!(
        batch.body["Errors"],
        json!([]),
        "case {case:?}: the batch must refuse nobody, got {:?}",
        batch.body
    );
    expected.extend(batched.iter().cloned());
    assert_entries(
        case,
        "the membership set after the batch add",
        &stored(&emulator, case, &channel).members,
        &expected,
    );

    // `DeleteChannelMembership`: the removal a caller asks for.
    let case = "the membership removal";
    let left = emulator.remove_member(CREATOR, &channel, &removed).await;
    assert_eq!(
        left.status, 204,
        "case {case:?}: DeleteChannelMembership must answer 204, got {} {:?}",
        left.status, left.body
    );
    expected.retain(|arn| arn != &removed);
    assert_entries(
        case,
        "the membership set after the removal",
        &stored(&emulator, case, &channel).members,
        &expected,
    );

    // `CreateChannelBan`: the ban takes the banned identity out of the channel, membership
    // and all.
    let case = "the ban";
    let ban = emulator.ban(CREATOR, &channel, &banned).await;
    assert_eq!(
        ban.status, 201,
        "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
        ban.status, ban.body
    );
    expected.retain(|arn| arn != &banned);
    assert_entries(
        case,
        "the membership set after the ban",
        &stored(&emulator, case, &channel).members,
        &expected,
    );
}

#[tokio::test]
/// RULE: a channel's moderator set has more than one writer — `CreateChannel` records its
/// bearer and each moderator it seeds, and `CreateChannelModerator` promotes one — while
/// `DeleteChannelModerator` withdraws a moderation and `CreateChannelBan` takes one away with
/// the rest of the banned identity's roles — and every one of them writes the ONE set the
/// per-channel moderator bound counts.
async fn every_writer_of_a_channels_moderator_set_writes_the_set_the_bound_counts() {
    let emulator = Emulator::new();
    let seeded = member(11);
    let promoted = member(12);
    let banned = member(13);

    // `CreateChannel`: its bearer moderates the channel it created, and each `ModeratorArns`
    // entry is recorded beside it.
    let case = "the moderators a create seeds";
    let channel = create_channel(
        &emulator,
        case,
        "writers-moderators",
        &[("ModeratorArns", json!([seeded, banned]))],
    )
    .await;
    let mut expected = vec![CREATOR.to_string(), seeded.clone(), banned.clone()];
    assert_entries(
        case,
        "the moderator set a create seeded",
        &stored(&emulator, case, &channel).moderators,
        &expected,
    );

    // `CreateChannelModerator`: the promotion a moderator asks for.
    let case = "the promotion";
    let joined = emulator
        .add_member(CREATOR, &channel, &promoted, "DEFAULT")
        .await;
    assert_eq!(
        joined.status, 201,
        "case {case:?}: seeding the promoted identity's membership must answer 201, got {} {:?}",
        joined.status, joined.body
    );
    let promotion = emulator.add_moderator(CREATOR, &channel, &promoted).await;
    assert_eq!(
        promotion.status, 201,
        "case {case:?}: CreateChannelModerator must answer 201, got {} {:?}",
        promotion.status, promotion.body
    );
    expected.push(promoted.clone());
    assert_entries(
        case,
        "the moderator set after the promotion",
        &stored(&emulator, case, &channel).moderators,
        &expected,
    );

    // `DeleteChannelModerator`: the withdrawal a moderator asks for.
    let case = "the withdrawal";
    let withdrawn = emulator
        .call(
            CREATOR,
            "DELETE",
            &format!(
                "/channels/{}/moderators/{}",
                encode(&channel),
                encode(&promoted)
            ),
            None,
        )
        .await;
    assert_eq!(
        withdrawn.status, 204,
        "case {case:?}: DeleteChannelModerator must answer 204, got {} {:?}",
        withdrawn.status, withdrawn.body
    );
    expected.retain(|arn| arn != &promoted);
    assert_entries(
        case,
        "the moderator set after the withdrawal",
        &stored(&emulator, case, &channel).moderators,
        &expected,
    );

    // `CreateChannelBan`: the ban takes the banned identity's moderation away too.
    let case = "the ban";
    let ban = emulator.ban(CREATOR, &channel, &banned).await;
    assert_eq!(
        ban.status, 201,
        "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
        ban.status, ban.body
    );
    expected.retain(|arn| arn != &banned);
    assert_entries(
        case,
        "the moderator set after the ban",
        &stored(&emulator, case, &channel).moderators,
        &expected,
    );
}
