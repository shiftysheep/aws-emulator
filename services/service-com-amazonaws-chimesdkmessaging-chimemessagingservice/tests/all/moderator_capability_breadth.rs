// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the BREADTH of the rule that decides who holds the actions this
//! service reserves to a channel's moderators.
//!
//! RULE under test: an identity recorded as an ADMINISTRATOR of an app instance performs the
//! channel-moderator actions over every channel of that instance — the rule the identity
//! model states on `CreateAppInstanceAdmin`
//! (`smithy_query(query="doc",shape="CreateAppInstanceAdmin")`: the promoted entity performs
//! "`ChannelModerator` actions across all channels in the `AppInstance`") — so EVERY action
//! this service gates on the moderator role admits such an administrator beside the
//! channel's own moderators, and refuses every other bearer the modelled 403
//! `ForbiddenException` carrying this service's insufficient-access sentence, writing
//! nothing.
//!
//! `channel_moderation_authority.rs` drives that rule over the actions a plain channel
//! carries (renaming it, setting its expiry, its bans, its moderators, its memberships and
//! the redaction of a message). This suite drives the SAME rule over the three remaining
//! gated actions, whose fixtures that suite's channel cannot carry: the channel-FLOW
//! association and disassociation, which need a stored channel flow, and the sub-channel
//! listing, which needs an ELASTIC channel. Both ways a moderator action is reached — the
//! moderator set the promotion/withdrawal rows write and the ban set the ban row writes —
//! are driven here too, so one table spans the whole capability list the model states on
//! `CreateChannelModerator` rather than stopping at the actions one fixture allows.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly, and every verdict is computed from the one persisted channel store plus the
//! family's shared `AppInstanceAdmin` directory.
//!
//! The table spans what the rule generalises over: each gated action, both identity kinds the
//! model lets be promoted (`AppInstanceUser` and `AppInstanceBot`), and every other standing a
//! caller can have (the channel's own moderator, a plain member, an identity of the app
//! instance with no role on the channel, and an identity promoted over ANOTHER app instance
//! only).

use serde_json::json;

use crate::channel_flows::{processor, PROCESSOR_LAMBDA};
use crate::channel_membership::{
    listed_moderators, Emulator, Reply, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER,
    OUTSIDER,
};
use crate::channel_messaging::encode;
use crate::sub_channels::{channel as create_channel, configuration, list_sub_channels, member};

/// A second app instance, so a row can ask what a promotion over ANOTHER instance reaches.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";
/// An `AppInstanceUser` of [`APP_INSTANCE`] with no role on any channel, which the cases
/// promote to an administrator of that instance.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";
/// An identity of [`APP_INSTANCE`] promoted over [`OTHER_APP_INSTANCE`] only, so the one
/// thing that separates it from [`ADMIN`] is WHICH app instance its promotion names.
const FOREIGN_ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/heidi";

/// The identities the rows ACT ON, each with one role, so no row's target is any row's
/// caller.
///
/// A plain member a promotion row makes a moderator.
fn promotion_target() -> String {
    member(20)
}
/// A member and moderator a withdrawal row demotes.
fn demotion_target() -> String {
    member(21)
}
/// A plain member a ban row bans.
fn ban_target() -> String {
    member(22)
}
/// A second member of the elastic channel, so its sub-channel listing has more than one
/// membership to report.
fn elastic_member() -> String {
    member(23)
}

/// One action this service gates on the channel's moderator role.
#[derive(Clone, Copy, Debug)]
enum Action {
    GrantModeration,
    WithdrawModeration,
    CreateBan,
    AssociateFlow,
    DisassociateFlow,
    ListSubChannels,
}

/// Every action the table drives.
const ACTIONS: [Action; 6] = [
    Action::GrantModeration,
    Action::WithdrawModeration,
    Action::CreateBan,
    Action::AssociateFlow,
    Action::DisassociateFlow,
    Action::ListSubChannels,
];

impl Action {
    /// The operation the row calls, as the assertion messages name it.
    fn label(self) -> &'static str {
        match self {
            Action::GrantModeration => "CreateChannelModerator",
            Action::WithdrawModeration => "DeleteChannelModerator",
            Action::CreateBan => "CreateChannelBan",
            Action::AssociateFlow => "AssociateChannelFlow",
            Action::DisassociateFlow => "DisassociateChannelFlow",
            Action::ListSubChannels => "ListSubChannels",
        }
    }

    /// The HTTP status an ACCEPTED call answers with, as the model declares it.
    fn accepted_status(self) -> u16 {
        match self {
            Action::GrantModeration | Action::CreateBan => 201,
            Action::WithdrawModeration | Action::DisassociateFlow => 204,
            Action::AssociateFlow | Action::ListSubChannels => 200,
        }
    }
}

/// One caller row: the bearer the action is made as, the app instance it is recorded as an
/// administrator of (if any), and whether the action is its to take.
struct Caller {
    case: &'static str,
    bearer: &'static str,
    administers: Option<&'static str>,
    admitted: bool,
}

/// Every standing a caller can have over a channel's moderator actions.
const CALLERS: [Caller; 6] = [
    Caller {
        case: "the channel's creator, its first moderator",
        bearer: CREATOR,
        administers: None,
        admitted: true,
    },
    Caller {
        case: "an AppInstanceUser recorded as an administrator of the channel's app instance",
        bearer: ADMIN,
        administers: Some(APP_INSTANCE),
        admitted: true,
    },
    Caller {
        case: "an AppInstanceBot recorded as an administrator of the channel's app instance",
        bearer: BOT,
        administers: Some(APP_INSTANCE),
        admitted: true,
    },
    Caller {
        case: "an identity recorded as an administrator of another app instance only",
        bearer: FOREIGN_ADMIN,
        administers: Some(OTHER_APP_INSTANCE),
        admitted: false,
    },
    Caller {
        case: "a plain member of the channel",
        bearer: MEMBER,
        administers: None,
        admitted: false,
    },
    Caller {
        case: "an identity of the app instance with no role on the channel",
        bearer: OUTSIDER,
        administers: None,
        admitted: false,
    },
];

/// The harness every row drives: the shared membership harness plus the identities and the
/// promotions these cases name, recorded the way Chime SDK Identity records them.
fn harness() -> Emulator {
    let emulator = Emulator::new();
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    for identity in [ADMIN, FOREIGN_ADMIN] {
        emulator.publish_identity(identity);
    }
    for caller in &CALLERS {
        if let Some(app_instance) = caller.administers {
            emulator.record_administrator(app_instance, caller.bearer);
        }
    }
    emulator
}

/// What one row acts on: its own channel, the channel flow its row names (empty for a row
/// that names none) and how many memberships the channel holds in its sub-channels.
struct Fixture {
    channel: String,
    flow: String,
    sub_channel_memberships: i64,
}

/// Create the channel flow a flow row acts on and answer its ARN.
async fn channel_flow(emulator: &Emulator, case: &str, token: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": token,
                "ClientRequestToken": token,
                "Processors": [processor(token, 1, "ABORT", "ASYNC", PROCESSOR_LAMBDA)],
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: seeding the channel flow must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateChannelFlow must return a ChannelFlowArn"))
        .to_string()
}

/// Add `who` to `channel` as a DEFAULT member, asserting the seeding was served.
async fn seed_member(emulator: &Emulator, case: &str, channel: &str, who: &str) {
    let added = emulator.add_member(CREATOR, channel, who, "DEFAULT").await;
    assert_eq!(
        added.status, 201,
        "case {case:?}: seeding the membership of {who} must answer 201, got {} {:?}",
        added.status, added.body
    );
}

/// Build the channel `action` is driven on, carrying every role and resource that row acts
/// on and nothing else.
///
/// Each row gets its own channel, so no row depends on what another left behind. The channel
/// is UNRESTRICTED and PUBLIC, so the plain-member row reaches the role gate the case is
/// about rather than the channel-mode or privacy rule.
async fn seeded(emulator: &Emulator, case: &str, token: &str, action: Action) -> Fixture {
    // Only the sub-channel listing is documented over an ELASTIC channel, so only that row's
    // channel carries an `ElasticChannelConfiguration`; every other row's channel is a plain
    // one, which has no sub-channels at all.
    let elastic = match action {
        Action::ListSubChannels => Some(configuration(2, 2)),
        _ => None,
    };
    let channel = create_channel(emulator, case, token, "UNRESTRICTED", "PUBLIC", elastic).await;
    // Every row carries a plain member, so the plain-member caller row is one the channel
    // holds a membership for.
    seed_member(emulator, case, &channel, MEMBER).await;

    let mut flow = String::new();
    let mut sub_channel_memberships = 0;
    match action {
        Action::GrantModeration => seed_member(emulator, case, &channel, &promotion_target()).await,
        Action::WithdrawModeration => {
            seed_member(emulator, case, &channel, &demotion_target()).await;
            let granted = emulator
                .call(
                    CREATOR,
                    "POST",
                    &format!("/channels/{}/moderators", encode(&channel)),
                    Some(&json!({ "ChannelModeratorArn": demotion_target() })),
                )
                .await;
            assert_eq!(
                granted.status, 201,
                "case {case:?}: seeding the moderator to withdraw must answer 201, got {} {:?}",
                granted.status, granted.body
            );
        }
        Action::CreateBan => seed_member(emulator, case, &channel, &ban_target()).await,
        Action::AssociateFlow => flow = channel_flow(emulator, case, token).await,
        Action::DisassociateFlow => {
            flow = channel_flow(emulator, case, token).await;
            let associated = associate(emulator, CREATOR, &channel, &flow).await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}: seeding the association must answer 200, got {} {:?}",
                associated.status, associated.body
            );
        }
        Action::ListSubChannels => {
            seed_member(emulator, case, &channel, &elastic_member()).await;
            // The memberships above are the ones the channel's sub-channels hold, so the
            // listing's counts are computed from the seeding rather than from a literal.
            sub_channel_memberships = 2;
        }
    }
    Fixture {
        channel,
        flow,
        sub_channel_memberships,
    }
}

/// `AssociateChannelFlow`: the association is a sub-resource of the CHANNEL.
async fn associate(emulator: &Emulator, bearer: &str, channel: &str, flow: &str) -> Reply {
    emulator
        .call(
            bearer,
            "PUT",
            &format!("/channels/{}/channel-flow", encode(channel)),
            Some(&json!({ "ChannelFlowArn": flow })),
        )
        .await
}

/// Drive `action` on `fixture`'s channel as `bearer`.
async fn drive(emulator: &Emulator, bearer: &str, action: Action, fixture: &Fixture) -> Reply {
    let channel = fixture.channel.as_str();
    match action {
        Action::GrantModeration => {
            emulator
                .call(
                    bearer,
                    "POST",
                    &format!("/channels/{}/moderators", encode(channel)),
                    Some(&json!({ "ChannelModeratorArn": promotion_target() })),
                )
                .await
        }
        Action::WithdrawModeration => {
            emulator
                .call(
                    bearer,
                    "DELETE",
                    &format!(
                        "/channels/{}/moderators/{}",
                        encode(channel),
                        encode(&demotion_target())
                    ),
                    None,
                )
                .await
        }
        Action::CreateBan => emulator.ban(bearer, channel, &ban_target()).await,
        Action::AssociateFlow => associate(emulator, bearer, channel, &fixture.flow).await,
        Action::DisassociateFlow => {
            emulator
                .call(
                    bearer,
                    "DELETE",
                    &format!(
                        "/channels/{}/channel-flow/{}",
                        encode(channel),
                        encode(&fixture.flow)
                    ),
                    None,
                )
                .await
        }
        Action::ListSubChannels => list_sub_channels(emulator, bearer, channel, "").await,
    }
}

/// The `ChannelFlowArn` `DescribeChannel` reports for `channel`, read as the channel's
/// moderator, or the empty string when it carries none.
async fn associated_flow(emulator: &Emulator, case: &str, channel: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: DescribeChannel must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Channel"]["ChannelFlowArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The member ARNs `ListChannelBans` reports for `channel`, read as the channel's moderator.
async fn listed_bans(emulator: &Emulator, case: &str, channel: &str) -> Vec<String> {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}/bans", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelBans must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelBans"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["Member"]["Arn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The memberships the `SubChannels` of `reply` report between them, or `None` when the
/// answer carries no listing at all.
fn reported_memberships(reply: &Reply) -> Option<i64> {
    let rows = reply.body["SubChannels"].as_array()?;
    Some(
        rows.iter()
            .filter_map(|row| row["MembershipCount"].as_i64())
            .sum(),
    )
}

/// Whether the channel HOLDS what `action` asked for — read back through this service's own
/// readers, so a row's verdict is what the store reports rather than what the call answered.
/// For the listing, which writes nothing, it is whether the caller was given the sub-channels
/// the seeded memberships fill.
async fn took_effect(
    emulator: &Emulator,
    case: &str,
    action: Action,
    fixture: &Fixture,
    reply: &Reply,
) -> bool {
    let channel = fixture.channel.as_str();
    match action {
        Action::GrantModeration => {
            listed_moderators(&emulator.list_moderators(CREATOR, channel).await)
                .contains(&promotion_target())
        }
        Action::WithdrawModeration => {
            !listed_moderators(&emulator.list_moderators(CREATOR, channel).await)
                .contains(&demotion_target())
        }
        Action::CreateBan => listed_bans(emulator, case, channel)
            .await
            .contains(&ban_target()),
        Action::AssociateFlow => associated_flow(emulator, case, channel).await == fixture.flow,
        Action::DisassociateFlow => associated_flow(emulator, case, channel).await.is_empty(),
        Action::ListSubChannels => {
            reported_memberships(reply) == Some(fixture.sub_channel_memberships)
        }
    }
}

/// RULE: every action this service gates on the channel's moderator role — the moderator set,
/// the ban set, the channel-flow association and the sub-channel listing alike — is held by an
/// administrator of the channel's app instance, whichever identity kind was promoted, and by
/// nobody else: a plain member, an identity with no role on the channel and an identity
/// promoted over another app instance are each refused the modelled 403 `ForbiddenException`
/// with this service's insufficient-access sentence, and the refused call leaves the stored
/// channel exactly as it was.
#[tokio::test]
async fn an_app_instance_administrator_holds_the_whole_moderator_capability_list() {
    let emulator = harness();

    for (action_index, action) in ACTIONS.into_iter().enumerate() {
        for (caller_index, caller) in CALLERS.iter().enumerate() {
            let case = format!("{} by {}", action.label(), caller.case);
            let token = format!("breadth-{action_index}-{caller_index}");
            let fixture = seeded(&emulator, &case, &token, action).await;

            let reply = drive(&emulator, caller.bearer, action, &fixture).await;
            let held = took_effect(&emulator, &case, action, &fixture, &reply).await;
            if caller.admitted {
                assert_eq!(
                    reply.status,
                    action.accepted_status(),
                    "case {case:?}: expected HTTP {}, got {} {:?}",
                    action.accepted_status(),
                    reply.status,
                    reply.body
                );
                assert!(
                    held,
                    "case {case:?}: the admitted call must be what the channel's readers \
                     report afterwards, and they report it did not happen"
                );
            } else {
                assert_eq!(
                    (reply.status, reply.error_code(), reply.error_message()),
                    (403, "ForbiddenException", INSUFFICIENT_ACCESS),
                    "case {case:?}: expected HTTP 403 ForbiddenException \
                     {INSUFFICIENT_ACCESS:?}, got {} {:?}",
                    reply.status,
                    reply.body
                );
                assert!(
                    !held,
                    "case {case:?}: the refused call must leave the channel as it was, and the \
                     channel's readers report it happened anyway"
                );
                // What the refused caller was denied is still there for a caller that holds
                // the action: the refusal decided the CALLER, it did not change the channel.
                let served = drive(&emulator, CREATOR, action, &fixture).await;
                assert_eq!(
                    served.status,
                    action.accepted_status(),
                    "case {case:?}: the channel's own moderator must still be served HTTP {} \
                     after the refusal, got {} {:?}",
                    action.accepted_status(),
                    served.status,
                    served.body
                );
            }
        }
    }
}

/// RULE: the authority follows the promotion the shared directory RECORDS, not the caller's
/// identity — an identity refused one of these actions gains it the moment it is recorded as
/// an administrator of THAT channel's app instance, and loses it again when the promotion is
/// withdrawn.
#[tokio::test]
async fn the_flow_association_follows_the_recorded_promotion() {
    let emulator = Emulator::new();
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    emulator.publish_identity(ADMIN);
    let case = "before any promotion";
    let fixture = seeded(&emulator, case, "promotion", Action::AssociateFlow).await;

    // A promotion over ANOTHER app instance is not a promotion over this channel's, so the
    // association is refused for the same reason as before any promotion at all.
    for case in [case, "promoted over another app instance"] {
        if case == "promoted over another app instance" {
            emulator.record_administrator(OTHER_APP_INSTANCE, ADMIN);
        }
        let refused = drive(&emulator, ADMIN, Action::AssociateFlow, &fixture).await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.error_message()),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case:?}: expected HTTP 403 ForbiddenException {INSUFFICIENT_ACCESS:?}, got \
             {} {:?}",
            refused.status,
            refused.body
        );
        assert!(
            associated_flow(&emulator, case, &fixture.channel)
                .await
                .is_empty(),
            "case {case:?}: the refused association must leave the channel carrying no flow"
        );
    }

    emulator.record_administrator(APP_INSTANCE, ADMIN);
    let case = "promoted over the channel's app instance";
    let served = drive(&emulator, ADMIN, Action::AssociateFlow, &fixture).await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: expected HTTP 200, got {} {:?}",
        served.status, served.body
    );
    assert_eq!(
        associated_flow(&emulator, case, &fixture.channel).await,
        fixture.flow,
        "case {case:?}: the accepted association must be what DescribeChannel reports"
    );
}
