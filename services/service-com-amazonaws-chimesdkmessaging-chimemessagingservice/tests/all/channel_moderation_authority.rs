// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO holds the actions this service reserves to a channel's
//! MODERATORS.
//!
//! RULE under test: an identity recorded as an ADMINISTRATOR of an app instance performs the
//! channel-moderator actions over every channel of that instance — the rule the identity
//! model states on `CreateAppInstanceAdmin`
//! (`smithy_query(query="doc",shape="CreateAppInstanceAdmin")`: the promoted entity performs
//! "`ChannelModerator` actions across all channels in the `AppInstance`") — so every action
//! this service reserves to a channel's moderators admits an administrator of the channel's
//! OWN app instance beside them, and refuses every other bearer the modelled 403
//! `ForbiddenException` carrying this service's insufficient-access sentence, writing
//! nothing.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly, and every verdict is computed from the one persisted channel store plus the
//! family's shared `AppInstanceAdmin` directory.
//!
//! The table spans what the rule generalises over: every action the moderator role carries —
//! the channel's own configuration (renaming it, setting its expiry), its bans (created and
//! lifted), its moderators (granted and withdrawn), its memberships (removed, and added with
//! the HIDDEN type the model reserves to moderators) and the redaction of another identity's
//! message —, both identity kinds the model lets be promoted (`AppInstanceUser` and
//! `AppInstanceBot`), and every other standing a caller can have (a moderator of the channel,
//! a plain member, an identity of the app instance with no role on the channel, and an
//! identity promoted over ANOTHER app instance only).
//!
//! The sibling suite `ban_lifting_authority.rs` takes ONE of those actions — lifting a ban —
//! further along the dimensions this table holds fixed (the channel's `Mode` and `Privacy`,
//! who created the ban, and the record the channel holds for the caller), and drives it from
//! THIS file's harness, caller table and readers rather than from a second copy of them.

use serde_json::{json, Value};
use service_common::chime_app_instance_admins::AppInstanceAdminDirectory;

use crate::channel_membership::{
    listed_members, listed_moderators, Emulator, Reply, APP_INSTANCE, BOT, CREATOR,
    INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// A second app instance, so a row can ask what a promotion over ANOTHER instance reaches.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";
/// An `AppInstanceUser` of [`APP_INSTANCE`] with no role on any channel, which the cases
/// promote to an administrator of that instance.
pub(crate) const ADMIN: &str =
    "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";
/// An identity of [`APP_INSTANCE`] promoted over [`OTHER_APP_INSTANCE`] only, so the one
/// thing that separates it from [`ADMIN`] is WHICH app instance its promotion names.
const FOREIGN_ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/heidi";

/// The `Name` a rename asks for, which only an admitted rename may leave on the channel.
const RENAMED: &str = "renamed-by-the-caller";

/// One of the numbered identities the shared harness registers.
///
/// `pub(crate)` for the reason [`harness`] is: the sibling suite that drives the ban-lifting
/// dimensions names its identities through this one helper.
pub(crate) fn member(index: u32) -> String {
    format!("{APP_INSTANCE}/user/member{index}")
}

/// The identities the rows ACT ON, each with one role, so no row's target is any row's
/// caller — a caller removing or redacting its own would be answered by a different rule.
struct Cast {
    /// A member that sends the message a redaction row redacts.
    sender: String,
    /// A plain member a removal row removes.
    removal_target: String,
    /// A plain member a ban row bans.
    ban_target: String,
    /// A plain member a promotion row makes a moderator.
    promotion_target: String,
    /// An identity no channel holds, which a HIDDEN add row adds.
    hidden_target: String,
    /// A member and moderator a withdrawal row demotes.
    demotion_target: String,
    /// A member the channel bans, so a lift row has a ban to lift.
    banned_member: String,
}

impl Cast {
    fn new() -> Self {
        Self {
            sender: member(10),
            removal_target: member(11),
            ban_target: member(12),
            promotion_target: member(13),
            hidden_target: member(14),
            demotion_target: member(15),
            banned_member: member(16),
        }
    }
}

/// One action this service reserves to the channel's moderators.
#[derive(Clone, Copy, Debug)]
enum Action {
    Rename,
    SetExpiry,
    CreateBan,
    LiftBan,
    GrantModeration,
    WithdrawModeration,
    RemoveMember,
    AddHiddenMember,
    RedactMessage,
}

/// Every action the table drives, one per moderator capability the service gates.
const ACTIONS: [Action; 9] = [
    Action::Rename,
    Action::SetExpiry,
    Action::CreateBan,
    Action::LiftBan,
    Action::GrantModeration,
    Action::WithdrawModeration,
    Action::RemoveMember,
    Action::AddHiddenMember,
    Action::RedactMessage,
];

impl Action {
    /// The operation the row calls, as the assertion messages name it.
    fn label(self) -> &'static str {
        match self {
            Action::Rename => "UpdateChannel",
            Action::SetExpiry => "PutChannelExpirationSettings",
            Action::CreateBan => "CreateChannelBan",
            Action::LiftBan => "DeleteChannelBan",
            Action::GrantModeration => "CreateChannelModerator",
            Action::WithdrawModeration => "DeleteChannelModerator",
            Action::RemoveMember => "DeleteChannelMembership",
            Action::AddHiddenMember => "CreateChannelMembership of a HIDDEN member",
            Action::RedactMessage => "RedactChannelMessage",
        }
    }

    /// The HTTP status an ACCEPTED call answers with, as the model declares it.
    fn accepted_status(self) -> u16 {
        match self {
            Action::Rename | Action::SetExpiry | Action::RedactMessage => 200,
            Action::CreateBan | Action::GrantModeration | Action::AddHiddenMember => 201,
            Action::LiftBan | Action::WithdrawModeration | Action::RemoveMember => 204,
        }
    }
}

/// The expiration settings a `PutChannelExpirationSettings` row asks for: both members
/// inside their modelled bounds, so only the authorization decides the answer.
fn expiration_settings() -> Value {
    json!({ "ExpirationDays": 2, "ExpirationCriterion": "CREATED_TIMESTAMP" })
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
///
/// `pub(crate)` so the sibling suite that drives the ban-lifting dimensions of the same rule
/// stands its world up through this one function rather than copying it.
pub(crate) fn harness() -> Emulator {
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

/// Create a channel carrying every role the table's rows act on, and answer its ARN beside
/// the id of the message a redaction row redacts.
///
/// Each row gets its own channel, so no row depends on what another left behind and every
/// row's channel carries exactly the same roles. The channel is UNRESTRICTED, so the plain
/// member row reaches the gate the case is about rather than the channel-mode rule.
async fn seeded_channel(
    emulator: &Emulator,
    case: &str,
    token: &str,
    cast: &Cast,
) -> (String, String) {
    let channel = emulator.channel(case, token, "UNRESTRICTED", "PUBLIC").await;
    for member_arn in [
        MEMBER.to_string(),
        cast.sender.clone(),
        cast.removal_target.clone(),
        cast.ban_target.clone(),
        cast.promotion_target.clone(),
        cast.demotion_target.clone(),
        cast.banned_member.clone(),
    ] {
        let added = emulator
            .add_member(CREATOR, &channel, &member_arn, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {case:?}: seeding the membership of {member_arn} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    let granted = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/moderators", encode(&channel)),
            Some(&json!({ "ChannelModeratorArn": cast.demotion_target })),
        )
        .await;
    assert_eq!(
        granted.status, 201,
        "case {case:?}: seeding the moderator to withdraw must answer 201, got {} {:?}",
        granted.status, granted.body
    );
    let banned = emulator.ban(CREATOR, &channel, &cast.banned_member).await;
    assert_eq!(
        banned.status, 201,
        "case {case:?}: seeding the ban to lift must answer 201, got {} {:?}",
        banned.status, banned.body
    );
    // The message a redaction row acts on is ANOTHER identity's, so what the row turns on is
    // the moderator capability and not the sender's own right to redact what it sent.
    let sent = emulator
        .send(&cast.sender, &channel, "on the record", &format!("{token}-m"))
        .await;
    assert_eq!(
        sent.status, 201,
        "case {case:?}: seeding the message to redact must answer 201, got {} {:?}",
        sent.status, sent.body
    );
    let message_id = sent.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: SendChannelMessage must return a MessageId"))
        .to_string();
    (channel, message_id)
}

/// Drive `action` on `channel` as `bearer`.
async fn drive(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    message_id: &str,
    action: Action,
    cast: &Cast,
) -> Reply {
    match action {
        Action::Rename => {
            emulator
                .call(
                    bearer,
                    "PUT",
                    &format!("/channels/{}", encode(channel)),
                    Some(&json!({ "Name": RENAMED })),
                )
                .await
        }
        Action::SetExpiry => {
            emulator
                .call(
                    bearer,
                    "PUT",
                    &format!("/channels/{}/expiration-settings", encode(channel)),
                    Some(&json!({ "ExpirationSettings": expiration_settings() })),
                )
                .await
        }
        Action::CreateBan => emulator.ban(bearer, channel, &cast.ban_target).await,
        Action::LiftBan => lift_ban(emulator, bearer, channel, &cast.banned_member).await,
        Action::GrantModeration => {
            emulator
                .call(
                    bearer,
                    "POST",
                    &format!("/channels/{}/moderators", encode(channel)),
                    Some(&json!({ "ChannelModeratorArn": cast.promotion_target })),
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
                        encode(&cast.demotion_target)
                    ),
                    None,
                )
                .await
        }
        Action::RemoveMember => {
            emulator
                .remove_member(bearer, channel, &cast.removal_target)
                .await
        }
        Action::AddHiddenMember => {
            emulator
                .add_member(bearer, channel, &cast.hidden_target, "HIDDEN")
                .await
        }
        Action::RedactMessage => emulator.redact(bearer, channel, message_id).await,
    }
}

/// `DELETE /channels/{channel}/bans/{member}` as `bearer` — the one request every case that
/// lifts a ban is driven with, this file's and its sibling's.
pub(crate) async fn lift_ban(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    member: &str,
) -> Reply {
    emulator
        .call(
            bearer,
            "DELETE",
            &format!("/channels/{}/bans/{}", encode(channel), encode(member)),
            None,
        )
        .await
}

/// The `Channel` `DescribeChannel` reports for `channel`, read as the channel's moderator.
async fn channel_body(emulator: &Emulator, case: &str, channel: &str) -> Value {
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
    reply.body["Channel"].clone()
}

/// The member ARNs `ListChannelBans` reports for `channel`, read as the channel's moderator.
///
/// `pub(crate)` for the reason [`harness`] is: the sibling ban-lifting suite reads the stored
/// ban set through this one reader.
pub(crate) async fn listed_bans(emulator: &Emulator, case: &str, channel: &str) -> Vec<String> {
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

/// Whether the channel HOLDS what `action` asked for, read back through this service's own
/// readers — so a row's verdict is what the store reports rather than what the call answered.
async fn took_effect(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    message_id: &str,
    action: Action,
    cast: &Cast,
) -> bool {
    match action {
        Action::Rename => {
            channel_body(emulator, case, channel).await["Name"].as_str() == Some(RENAMED)
        }
        Action::SetExpiry => {
            channel_body(emulator, case, channel).await["ExpirationSettings"]
                == expiration_settings()
        }
        Action::CreateBan => listed_bans(emulator, case, channel)
            .await
            .contains(&cast.ban_target),
        Action::LiftBan => !listed_bans(emulator, case, channel)
            .await
            .contains(&cast.banned_member),
        Action::GrantModeration => {
            listed_moderators(&emulator.list_moderators(CREATOR, channel).await)
                .contains(&cast.promotion_target)
        }
        Action::WithdrawModeration => {
            !listed_moderators(&emulator.list_moderators(CREATOR, channel).await)
                .contains(&cast.demotion_target)
        }
        Action::RemoveMember => {
            !listed_members(&emulator.list_memberships(CREATOR, channel, None).await)
                .contains(&cast.removal_target)
        }
        Action::AddHiddenMember => listed_members(
            &emulator
                .list_memberships(CREATOR, channel, Some("HIDDEN"))
                .await,
        )
        .contains(&cast.hidden_target),
        Action::RedactMessage => {
            emulator
                .get_message(CREATOR, channel, message_id)
                .await
                .body["ChannelMessage"]["Redacted"]
                .as_bool()
                == Some(true)
        }
    }
}

/// RULE: every action this service reserves to a channel's moderators is also held by an
/// administrator of the channel's app instance — whichever identity kind was promoted — and
/// by nobody else: a plain member, an identity with no role on the channel and an identity
/// promoted over another app instance are each refused the modelled 403 `ForbiddenException`
/// with this service's insufficient-access sentence, and the refused call writes nothing the
/// channel's own readers report.
#[tokio::test]
async fn an_app_instance_administrator_holds_every_moderator_action() {
    let emulator = harness();
    let cast = Cast::new();

    for (action_index, action) in ACTIONS.into_iter().enumerate() {
        for (caller_index, caller) in CALLERS.iter().enumerate() {
            let case = format!("{} by {}", action.label(), caller.case);
            let token = format!("moderation-{action_index}-{caller_index}");
            let (channel, message_id) = seeded_channel(&emulator, &case, &token, &cast).await;

            let reply = drive(&emulator, caller.bearer, &channel, &message_id, action, &cast).await;
            let held = took_effect(&emulator, &case, &channel, &message_id, action, &cast).await;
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
                    "case {case:?}: the accepted call must be what the channel's readers \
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
                    "case {case:?}: the refused call must write nothing, and the channel's \
                     readers report it happened anyway"
                );
            }
        }
    }
}

/// RULE: the authority follows the promotion the shared directory RECORDS, not the caller's
/// identity — an identity refused a moderator action gains it the moment it is recorded as an
/// administrator of THAT channel's app instance, a promotion over another app instance leaves
/// it refused, and withdrawing the promotion refuses it again.
#[tokio::test]
async fn the_moderation_authority_follows_the_recorded_promotion() {
    let emulator = Emulator::new();
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    emulator.publish_identity(ADMIN);
    let cast = Cast::new();
    // `UpdateChannel` is the action this walks, read back through `DescribeChannel`: the
    // rename lands on the channel only while the directory holds the promotion. The message
    // id no rename names is the empty one.
    let (channel, _) =
        seeded_channel(&emulator, "the recorded promotion", "promotion", &cast).await;

    for (case, promoted_over) in [
        ("before any promotion", None),
        ("promoted over another app instance", Some(OTHER_APP_INSTANCE)),
    ] {
        if let Some(app_instance) = promoted_over {
            emulator.record_administrator(app_instance, ADMIN);
        }
        let refused = drive(&emulator, ADMIN, &channel, "", Action::Rename, &cast).await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.error_message()),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case:?}: expected HTTP 403 ForbiddenException {INSUFFICIENT_ACCESS:?}, got \
             {} {:?}",
            refused.status,
            refused.body
        );
        assert_ne!(
            channel_body(&emulator, case, &channel).await["Name"].as_str(),
            Some(RENAMED),
            "case {case:?}: the refused rename must leave the stored Name alone"
        );
    }

    emulator.record_administrator(APP_INSTANCE, ADMIN);
    let served = drive(&emulator, ADMIN, &channel, "", Action::Rename, &cast).await;
    assert_eq!(
        served.status, 200,
        "case {:?}: expected HTTP 200, got {} {:?}",
        "promoted over the channel's app instance", served.status, served.body
    );
    assert_eq!(
        channel_body(&emulator, "promoted over the channel's app instance", &channel).await["Name"]
            .as_str(),
        Some(RENAMED),
        "case {:?}: the accepted rename must be what DescribeChannel reports",
        "promoted over the channel's app instance"
    );

    // The promotion WITHDRAWN is the promotion gone: the directory is the only place this
    // service reads the role from, so the next call is refused exactly as the first was.
    emulator
        .engine()
        .state::<AppInstanceAdminDirectory>()
        .lock()
        .demote(APP_INSTANCE, ADMIN);
    let refused_again = drive(&emulator, ADMIN, &channel, "", Action::Rename, &cast).await;
    assert_eq!(
        (
            refused_again.status,
            refused_again.error_code(),
            refused_again.error_message()
        ),
        (403, "ForbiddenException", INSUFFICIENT_ACCESS),
        "case {:?}: expected HTTP 403 ForbiddenException {INSUFFICIENT_ACCESS:?}, got {} {:?}",
        "after the promotion is withdrawn",
        refused_again.status,
        refused_again.body
    );
}
