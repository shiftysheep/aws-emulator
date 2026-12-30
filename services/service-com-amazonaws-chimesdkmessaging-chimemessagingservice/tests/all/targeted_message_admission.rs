// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for which `Target` a `SendChannelMessage` is allowed to address.
//!
//! RULE under test: a message's `Target` addresses MEMBERS of the channel the message is sent
//! to — "Must be a member of the channel, such as another user, a bot, or the sender"
//! (`smithy_query(query="doc", shape="SendChannelMessageRequest", member="Target")`) — so the
//! send is accepted only when the channel holds a membership for every identity the target
//! names, and is otherwise refused with the modelled `BadRequestException` (HTTP 400, `Code`
//! `BadRequest`) with nothing appended. The `MemberArn` inside it is documented as the ARN of
//! a channel member, so it passes the same input-ARN admission as every other member of this
//! service that names an app instance identity: a value that names another resource kind is
//! refused with the sentence that kind owes.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and the
//! tables span what the rule generalises over: the ROLE the targeted identity holds on the
//! channel (a member, an `AppInstanceBot` member, the sender itself, the creator, a moderator
//! the channel holds no membership for, an identity whose membership was removed, a banned
//! former member, an identity of no channel at all), the KIND of resource an inadmissible value
//! names, and a target entry that names nothing at all.

use serde_json::{json, Value};

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, BOT, CREATOR, MEMBER, OUTSIDER};
use crate::channel_messaging::encode;

/// The sentence a send whose `Target` the channel cannot address is refused with. Stated here
/// rather than read from the implementation for the reason the sibling suites state it: the
/// sentence is what the service owes its callers, so a suite that read it from the
/// implementation could not tell a changed sentence from an unchanged one.
const TARGET_NOT_A_MEMBER: &str = "Target must be a member of the channel.";

/// The sentence a value that names a CHANNEL where an identity belongs is refused with,
/// stated here for the same reason.
const INVALID_CHANNEL_ARN: &str = "An invalid Channel ARN was supplied for the input parameter.";
/// The same for every other value an identity-typed member cannot be read from: the API words
/// a sentence of its own for the CHANNEL kind alone.
const INVALID_ARN: &str = "An invalid ARN was supplied for the input parameter.";

/// `POST /channels/{ChannelArn}/messages` as `sender`, carrying `target` verbatim as the
/// request's `Target` member when the case names one.
async fn send(
    emulator: &Emulator,
    sender: &str,
    channel: &str,
    token: &str,
    target: Option<Value>,
) -> Reply {
    let mut request = json!({
        "Content": "addressed",
        "Type": "STANDARD",
        "Persistence": "PERSISTENT",
        "ClientRequestToken": token,
    });
    if let Some(target) = target {
        request
            .as_object_mut()
            .expect("the request is an object")
            .insert("Target".to_string(), target);
    }
    emulator
        .call(
            sender,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&request),
        )
        .await
}

/// `POST /channels/{ChannelArn}/moderators`, for a case that needs an identity the channel
/// MODERATES without holding a membership for it.
async fn add_moderator(emulator: &Emulator, bearer: &str, channel: &str, moderator: &str) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/moderators", encode(channel)),
            Some(&json!({ "ChannelModeratorArn": moderator })),
        )
        .await
}

/// Every `MessageId` the channel reports to `bearer`, so a case can show a refused send
/// appended nothing.
async fn listed_ids(emulator: &Emulator, bearer: &str, channel: &str) -> Vec<String> {
    let reply = emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/messages", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "ListChannelMessages must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMessages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| message["MessageId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `reply` is a refusal of an input parameter carrying `message`.
fn assert_bad_request(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.body["Code"].as_str(),
        Some("BadRequest"),
        "case {case:?}: expected Code BadRequest, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.error_message(),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        reply.body
    );
}

/// RULE: the identities a `Target` may name are the channel's MEMBERS — another member, a bot,
/// the sender itself — and a send addressed at any other identity is refused with the modelled
/// 400 and nothing is appended, while an accepted one reads back through `GetChannelMessage`
/// carrying the target it was sent with.
///
/// The rows span every role an identity can hold on the channel: an `AppInstanceUser` member,
/// an `AppInstanceBot` member, the sender addressing itself, a moderator the channel holds no
/// membership for, an identity whose membership was removed, a former member the channel BANS,
/// and an identity that belongs to no channel at all.
#[tokio::test]
async fn a_target_is_admitted_only_for_a_member_of_the_channel() {
    /// One row: the identity the send addresses and whether the channel holds a membership for
    /// it.
    struct Case {
        label: &'static str,
        target: String,
        admitted: bool,
    }

    // A member the case REMOVES again, and a member it BANS, so "held a role once" is told
    // apart from "holds one now"; both are registered by the shared harness.
    let removed = format!("{APP_INSTANCE}/user/member1");
    let banned = format!("{APP_INSTANCE}/user/member2");
    // An identity the channel MODERATES without holding a membership for it: moderation is not
    // the membership the model names, so it is no target.
    let moderator_only = format!("{APP_INSTANCE}/user/member3");

    let cases = [
        Case {
            label: "another AppInstanceUser member of the channel",
            target: MEMBER.to_string(),
            admitted: true,
        },
        Case {
            label: "an AppInstanceBot member of the channel",
            target: BOT.to_string(),
            admitted: true,
        },
        Case {
            label: "the sender itself, a member of the channel",
            target: CREATOR.to_string(),
            admitted: true,
        },
        Case {
            label: "a moderator the channel holds no membership for",
            target: moderator_only.clone(),
            admitted: false,
        },
        Case {
            label: "an identity whose membership was removed",
            target: removed.clone(),
            admitted: false,
        },
        Case {
            label: "a former member the channel bans",
            target: banned.clone(),
            admitted: false,
        },
        Case {
            label: "an identity that belongs to no channel",
            target: OUTSIDER.to_string(),
            admitted: false,
        },
    ];

    let emulator = Emulator::new();
    let channel = emulator
        .channel("target roles", "target-roles-chan", "UNRESTRICTED", "PUBLIC")
        .await;
    for member in [MEMBER.to_string(), BOT.to_string(), removed.clone(), banned.clone()] {
        let added = emulator
            .add_member(CREATOR, &channel, &member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "seeding member {member} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    let moderated = add_moderator(&emulator, CREATOR, &channel, &moderator_only).await;
    assert_eq!(
        moderated.status, 201,
        "seeding moderator {moderator_only} must answer 201, got {} {:?}",
        moderated.status, moderated.body
    );
    // The membership one row addresses is taken away again, and another row's member is put
    // out of the channel by a ban: each identity exists, and the channel holds nothing for it.
    let dropped = emulator.remove_member(CREATOR, &channel, &removed).await;
    assert_eq!(
        dropped.status, 204,
        "removing member {removed} must answer 204, got {} {:?}",
        dropped.status, dropped.body
    );
    let ban = emulator.ban(CREATOR, &channel, &banned).await;
    assert_eq!(
        ban.status, 201,
        "banning member {banned} must answer 201, got {} {:?}",
        ban.status, ban.body
    );

    for (index, case) in cases.iter().enumerate() {
        let before = listed_ids(&emulator, CREATOR, &channel).await;
        let reply = send(
            &emulator,
            CREATOR,
            &channel,
            &format!("target-role-{index}"),
            Some(json!([{ "MemberArn": case.target }])),
        )
        .await;
        let after = listed_ids(&emulator, CREATOR, &channel).await;

        if case.admitted {
            assert_eq!(
                reply.status, 201,
                "case {:?}: expected HTTP 201, got {} {:?}",
                case.label, reply.status, reply.body
            );
            let message_id = reply.body["MessageId"].as_str().unwrap_or_else(|| {
                panic!(
                    "case {:?}: the send must return a MessageId, got {:?}",
                    case.label, reply.body
                )
            });
            let read = emulator.get_message(CREATOR, &channel, message_id).await;
            assert_eq!(
                read.body["ChannelMessage"]["Target"][0]["MemberArn"].as_str(),
                Some(case.target.as_str()),
                "case {:?}: the stored message must report the Target it was sent with, got {:?}",
                case.label,
                read.body["ChannelMessage"]["Target"]
            );
            assert_eq!(
                after.len(),
                before.len() + 1,
                "case {:?}: the accepted send must append exactly one message, the channel held \
                 {before:?} and now holds {after:?}",
                case.label
            );
        } else {
            assert_bad_request(case.label, &reply, TARGET_NOT_A_MEMBER);
            assert_eq!(
                after, before,
                "case {:?}: the refused send must append nothing",
                case.label
            );
        }
    }
}

/// RULE: a `Target`'s `MemberArn` is documented as the ARN of a channel MEMBER, so a value
/// that names another kind of resource is refused on the input with the sentence that kind
/// owes — the same admission every member of this service that names an app instance identity
/// passes — and a target entry that names no identity at all addresses nobody, so it is
/// refused the way a target outside the channel is.
///
/// The rows span the kinds a `ChimeArn` can name beside an identity: the app instance's own
/// ARN, a channel of it, a channel flow of it, another vendor's ARN of the same shape, and a
/// resource of this family outside the app-instance scope — plus the empty target entry.
#[tokio::test]
async fn a_target_that_names_no_app_instance_identity_is_refused_on_the_input() {
    // (case, the `Target` the send carries, the sentence its refusal owes). The ARN layout is
    // the family's: an app instance is `arn:<partition>:chime:<region>:<account>:app-instance/
    // <id>`, its identities hang off it as `/user/<id>` and `/bot/<id>`, and this service's own
    // resources as `/channel/<id>` and `/channel-flow/<id>`.
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "the app instance's own ARN",
            json!([{ "MemberArn": APP_INSTANCE }]),
            INVALID_ARN,
        ),
        (
            "a channel of the app instance",
            json!([{ "MemberArn": format!("{APP_INSTANCE}/channel/c1") }]),
            INVALID_CHANNEL_ARN,
        ),
        (
            "a channel flow of the app instance",
            json!([{ "MemberArn": format!("{APP_INSTANCE}/channel-flow/f1") }]),
            INVALID_ARN,
        ),
        (
            "another vendor's ARN of the same shape",
            json!([{ "MemberArn": MEMBER.replace(":chime:", ":iam:") }]),
            INVALID_ARN,
        ),
        (
            "another resource of this family, outside the app-instance scope",
            json!([{ "MemberArn": "arn:aws:chime:us-east-1:111122223333:vc/vc1" }]),
            INVALID_ARN,
        ),
        (
            "a target entry that names no identity at all",
            json!([{}]),
            TARGET_NOT_A_MEMBER,
        ),
    ];

    let emulator = Emulator::new();
    let channel = emulator
        .channel("target kinds", "target-kinds-chan", "UNRESTRICTED", "PUBLIC")
        .await;
    let added = emulator
        .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        added.status, 201,
        "seeding member {MEMBER} must answer 201, got {} {:?}",
        added.status, added.body
    );

    for (index, (case, target, message)) in cases.iter().enumerate() {
        let reply = send(
            &emulator,
            CREATOR,
            &channel,
            &format!("target-kind-{index}"),
            Some(target.clone()),
        )
        .await;
        assert_bad_request(case, &reply, message);
    }

    // Nothing above was written, and the member the channel does hold is still addressable:
    // the refusals are about the value each send carried, not about the channel.
    let held = listed_ids(&emulator, CREATOR, &channel).await;
    assert!(
        held.is_empty(),
        "case {:?}: every refused send must append nothing, the channel holds {held:?}",
        "after every refused send"
    );
    let accepted = send(
        &emulator,
        CREATOR,
        &channel,
        "target-kind-accepted",
        Some(json!([{ "MemberArn": MEMBER }])),
    )
    .await;
    assert_eq!(
        accepted.status, 201,
        "case {:?}: a target the channel holds must still be accepted, got {} {:?}",
        "after every refused send", accepted.status, accepted.body
    );
}
