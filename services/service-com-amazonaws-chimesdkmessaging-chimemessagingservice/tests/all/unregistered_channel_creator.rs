// SPDX-License-Identifier: CC0-1.0

//! The CREATOR a `CreateChannel` writes into the channel it mints is held to the same
//! registration as every other participant it writes.
//!
//! RULE under test: an app instance identity a `CreateChannel` records on the channel it mints
//! has to name an `AppInstanceUser` or `AppInstanceBot` the family's shared identity directory
//! HOLDS, and the `x-amz-chime-bearer` is one of those identities — it is the channel's
//! `CreatedBy`, the identity every participant record the create writes is created by, and the
//! first entry of each participant set the request leaves unnamed. So a create whose bearer is
//! inside the app-instance identity grammar but names an identity nothing registered is refused
//! with the modelled `UnauthorizedClientException` (HTTP 401, `Code` `Unauthorized`, "An invalid
//! app instance user ARN was supplied for the x-amz-chime-bearer HTTP header.") and mints NO
//! channel, exactly as a bearer whose ARN cannot be read as an identity at all is refused: the
//! header is resolved against the identities that EXIST, not against its spelling alone.
//!
//! Why the records matter is what each refused row then asks: a channel minted for a bearer
//! nothing backs would report that identity as its `CreatedBy`, page it as a `DEFAULT` member
//! and as a moderator, and — because the moderator set is the gate every rule that asks whether
//! a caller moderates a channel reads — let it update, ban on and delete the channel, while the
//! sibling writers (`CreateChannelMembership`, `BatchCreateChannelMembership`,
//! `CreateChannelModerator`, `CreateChannelBan`) all refuse that very ARN.
//! `seeded_channel_participants.rs` pins the same rule over `MemberArns` and `ModeratorArns`;
//! this suite pins it over the identity the request carries in the header.
//!
//! The rows span what the rule generalises over: both identity kinds a bearer can name
//! (`/user/<id>` and `/bot/<id>`), an identity that was registered and then DELETED, which
//! participant lists the request names — so a bearer that lands in no participant set at all,
//! and is only the channel's `CreatedBy`, is covered too — and both `ChannelMode` and both
//! `ChannelPrivacy` values, beside the served controls whose bearer the directory holds.
//!
//! Every row drives real HTTP through the production router — restJson1 in, restJson1 out — and
//! checks each answer against the persisted channel: the served rows read their participant sets
//! back as an ADMINISTRATOR of the app instance, a role that comes from the app instance rather
//! than from the channel, so what a row reads never depends on the records it is checking. The
//! identities that DO exist are registered in the family's shared identity directory the way
//! Chime SDK Identity registers them
//! ([`crate::channel_membership::Emulator::publish_identity`]).

use serde_json::json;

use crate::channel_membership::{
    listed_members, listed_moderators, Emulator, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS,
};
use crate::channel_messaging::encode;
use crate::moderated_channels_for_app_instance_user::list as moderated_channels;

/// The sentence an `x-amz-chime-bearer` that names no app instance identity is refused with.
/// Fixed text: the header's NAME is part of it and no value from the request is.
const INVALID_BEARER: &str =
    "An invalid app instance user ARN was supplied for the x-amz-chime-bearer HTTP header.";

/// The identity the served rows read the participant sets as: an administrator of
/// [`APP_INSTANCE`], whose authority over the channel comes from the app instance.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";

/// One row: the bearer a create is made as, the lists it names, and what the create owes.
struct Creating {
    case: &'static str,
    /// The `x-amz-chime-bearer` the create is made as.
    bearer: String,
    /// Whether the family's identity directory holds that bearer — which is the whole of what
    /// decides the row.
    registered: bool,
    /// The `MemberArns` the create names; `None` leaves the member out of the request, which is
    /// what an unnamed set is (the member is modelled `@length(min: 1)`).
    members: Option<Vec<String>>,
    /// The `ModeratorArns` the create names, left out for the same reason.
    moderators: Option<Vec<String>>,
    mode: &'static str,
    privacy: &'static str,
}

/// The ARN of an identity this emulator never created, numbered so a row can name as many
/// distinct ones as it needs. `kind` is the segment an app instance's identities are written
/// under — `user` for an `AppInstanceUser`, `bot` for an `AppInstanceBot`
/// (`smithy_query(query="shape", shape="ChimeArn")` admits both).
fn unregistered(kind: &str, index: usize) -> String {
    format!("{APP_INSTANCE}/{kind}/creator-ghost-{index}")
}

/// The ARN of an identity the row REGISTERS before using it, of either kind.
fn registered(emulator: &Emulator, kind: &str, index: usize) -> String {
    let arn = format!("{APP_INSTANCE}/{kind}/creator-real-{index}");
    emulator.publish_identity(&arn);
    arn
}

/// The ARN of an identity that was registered and then DELETED — the other way an ARN inside
/// the identity grammar ends up naming no identity at all.
fn forgotten(emulator: &Emulator, kind: &str, index: usize) -> String {
    let arn = registered(emulator, kind, index);
    emulator.forget_identity(&arn);
    arn
}

/// The channel ARNs `ListChannelsModeratedByAppInstanceUser` reports for `identity`, asked as
/// that identity itself — the projection a moderator record feeds.
async fn moderated_by(emulator: &Emulator, identity: &str, case: &str) -> Vec<String> {
    let reply = moderated_channels(emulator, identity, None, None, None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelsModeratedByAppInstanceUser must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let mut channels: Vec<String> = reply.body["Channels"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row["ChannelSummary"]["ChannelArn"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    channels.sort();
    channels
}

/// The ARNs `arns` names, sorted and de-duplicated, so a row compares SETS rather than one
/// listing order.
fn as_set(arns: &[String]) -> Vec<String> {
    let mut set = arns.to_vec();
    set.sort();
    set.dedup();
    set
}

/// RULE: a `CreateChannel` whose `x-amz-chime-bearer` names no app instance identity the
/// family's directory holds is refused with the modelled 401 and mints no channel — so no
/// participant record, and no `CreatedBy`, is ever written for an identity nothing backs —
/// while a create whose bearer the directory holds is served and that bearer is read back as
/// the channel's creator and as the first entry of each set the request left unnamed.
#[tokio::test]
async fn a_create_holds_its_bearer_to_the_registration_every_participant_write_asks() {
    let emulator = Emulator::new();
    emulator.publish_identity(ADMIN);
    emulator.record_administrator(APP_INSTANCE, ADMIN);

    let ghost_user = unregistered("user", 1);
    let ghost_bot = unregistered("bot", 2);
    let ghost_naming_members = unregistered("user", 3);
    let ghost_naming_moderators = unregistered("bot", 4);
    let ghost_naming_both = unregistered("user", 5);
    let deleted_creator = forgotten(&emulator, "user", 6);

    let seeded_member = registered(&emulator, "user", 10);
    let seeded_moderator = registered(&emulator, "bot", 11);
    let served_user = registered(&emulator, "user", 12);
    let served_bot = registered(&emulator, "bot", 13);
    let served_naming_both = registered(&emulator, "user", 14);

    let rows: Vec<Creating> = vec![
        Creating {
            case: "an AppInstanceUser nothing registered, naming neither list",
            bearer: ghost_user.clone(),
            registered: false,
            members: None,
            moderators: None,
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Creating {
            case: "an AppInstanceBot nothing registered, naming neither list",
            bearer: ghost_bot.clone(),
            registered: false,
            members: None,
            moderators: None,
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
        },
        Creating {
            case: "an unregistered bearer that names its members",
            bearer: ghost_naming_members.clone(),
            registered: false,
            members: Some(vec![seeded_member.clone()]),
            moderators: None,
            mode: "RESTRICTED",
            privacy: "PUBLIC",
        },
        Creating {
            case: "an unregistered bearer that names its moderators",
            bearer: ghost_naming_moderators.clone(),
            registered: false,
            members: None,
            moderators: Some(vec![seeded_moderator.clone()]),
            mode: "UNRESTRICTED",
            privacy: "PRIVATE",
        },
        Creating {
            // The bearer lands in NEITHER participant set here: it is only the channel's
            // `CreatedBy` and the creator of each record the create writes, which is itself a
            // record of an identity.
            case: "an unregistered bearer that names both lists",
            bearer: ghost_naming_both.clone(),
            registered: false,
            members: Some(vec![seeded_member.clone()]),
            moderators: Some(vec![seeded_moderator.clone()]),
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Creating {
            case: "a bearer whose registration was deleted before the create",
            bearer: deleted_creator.clone(),
            registered: false,
            members: None,
            moderators: None,
            mode: "UNRESTRICTED",
            privacy: "PRIVATE",
        },
        Creating {
            case: "a registered AppInstanceUser naming neither list",
            bearer: served_user.clone(),
            registered: true,
            members: None,
            moderators: None,
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Creating {
            case: "a registered AppInstanceBot naming neither list",
            bearer: served_bot.clone(),
            registered: true,
            members: None,
            moderators: None,
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
        },
        Creating {
            case: "a registered bearer that names both lists",
            bearer: served_naming_both.clone(),
            registered: true,
            members: Some(vec![seeded_member.clone()]),
            moderators: Some(vec![seeded_moderator.clone()]),
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // The row names its own `ChannelId`, so the ARN the create would take is known whether
        // or not a channel is minted under it.
        let channel_id = format!("creator-registration-{index}");
        let channel_arn = format!("{APP_INSTANCE}/channel/{channel_id}");
        let mut body = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": channel_id,
            "ChannelId": channel_id,
            "ClientRequestToken": format!("{channel_id}-token"),
            "Mode": row.mode,
            "Privacy": row.privacy,
        });
        if let Some(members) = &row.members {
            body["MemberArns"] = json!(members);
        }
        if let Some(moderators) = &row.moderators {
            body["ModeratorArns"] = json!(moderators);
        }
        let created = emulator
            .call(&row.bearer, "POST", "/channels", Some(&body))
            .await;

        if !row.registered {
            let actual = (
                created.status,
                created.error_code(),
                created.body["Code"].as_str().unwrap_or("<no Code>"),
                created.error_message(),
            );
            let expected = (
                401,
                "UnauthorizedClientException",
                "Unauthorized",
                INVALID_BEARER,
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (status, __type, Code, Message) = {expected:?}, got \
                 {actual:?}"
            );

            // Nothing was minted: the ARN the create would have taken resolves to no channel,
            // which a read of a channel this service does not hold answers as access it will
            // not grant.
            let described = emulator
                .call(
                    CREATOR,
                    "GET",
                    &format!("/channels/{}", encode(&channel_arn)),
                    None,
                )
                .await;
            let actual = (
                described.status,
                described.error_code(),
                described.error_message(),
            );
            let expected = (403, "ForbiddenException", INSUFFICIENT_ACCESS);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the refused create to have minted no channel, got \
                 {actual:?}"
            );

            // And the refused bearer was granted nothing: the projection a moderator record
            // feeds reports no channel for it, and the capability such a record carries is
            // refused, because no record was written.
            let moderated = moderated_by(&emulator, &row.bearer, case).await;
            assert!(
                moderated.is_empty(),
                "case {case:?}: expected {:?} to moderate no channel, got {moderated:?}",
                row.bearer
            );
            let update = emulator
                .call(
                    &row.bearer,
                    "PUT",
                    &format!("/channels/{}", encode(&channel_arn)),
                    Some(&json!({ "Name": "hijacked", "Mode": "UNRESTRICTED" })),
                )
                .await;
            let actual = (update.status, update.error_code(), update.error_message());
            let expected = (403, "ForbiddenException", INSUFFICIENT_ACCESS);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected UpdateChannel as the refused bearer to be refused with \
                 {expected:?}, got {actual:?}"
            );
            continue;
        }

        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateChannel must answer 201, got {} {:?}",
            created.status, created.body
        );
        let reported = created.body["ChannelArn"].as_str();
        assert_eq!(
            reported,
            Some(channel_arn.as_str()),
            "case {case:?}: expected the minted ChannelArn, got {reported:?}"
        );

        // The creator the channel records, read as the app instance's administrator.
        let described = emulator
            .call(
                ADMIN,
                "GET",
                &format!("/channels/{}", encode(&channel_arn)),
                None,
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeChannel must answer 200, got {} {:?}",
            described.status, described.body
        );
        let created_by = described.body["Channel"]["CreatedBy"]["Arn"].as_str();
        assert_eq!(
            created_by,
            Some(row.bearer.as_str()),
            "case {case:?}: expected CreatedBy to be the creating bearer, got {created_by:?}"
        );

        // Each participant set is the one the request named, and the bearer is the first entry
        // of a set it left unnamed — the records the registration above is asked for.
        let memberships = emulator.list_memberships(ADMIN, &channel_arn, None).await;
        assert_eq!(
            memberships.status, 200,
            "case {case:?}: ListChannelMemberships must answer 200, got {} {:?}",
            memberships.status, memberships.body
        );
        let roster = listed_members(&memberships);
        let expected = as_set(
            &row.members
                .clone()
                .unwrap_or_else(|| vec![row.bearer.clone()]),
        );
        assert_eq!(
            roster, expected,
            "case {case:?}: expected the membership set {expected:?}, got {roster:?}"
        );

        let moderators = emulator.list_moderators(ADMIN, &channel_arn).await;
        assert_eq!(
            moderators.status, 200,
            "case {case:?}: ListChannelModerators must answer 200, got {} {:?}",
            moderators.status, moderators.body
        );
        let listed = listed_moderators(&moderators);
        let expected = as_set(
            &row.moderators
                .clone()
                .unwrap_or_else(|| vec![row.bearer.clone()]),
        );
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the moderator set {expected:?}, got {listed:?}"
        );
    }

    // The caller is resolved BEFORE the request's own resources are, so a create whose bearer
    // names no identity is answered as that identity problem rather than as a conflict with a
    // channel this store already holds: the same `ChannelId`, asked for twice.
    let held = "creator-registration-held";
    let seeded = emulator
        .call(
            CREATOR,
            "POST",
            "/channels",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": held,
                "ChannelId": held,
                "ClientRequestToken": format!("{held}-token"),
            })),
        )
        .await;
    assert_eq!(
        seeded.status, 201,
        "seeding the held channel: CreateChannel must answer 201, got {} {:?}",
        seeded.status, seeded.body
    );
    let conflicting = emulator
        .call(
            &ghost_user,
            "POST",
            "/channels",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": held,
                "ChannelId": held,
                "ClientRequestToken": format!("{held}-ghost-token"),
            })),
        )
        .await;
    let actual = (
        conflicting.status,
        conflicting.error_code(),
        conflicting.error_message(),
    );
    let expected = (401, "UnauthorizedClientException", INVALID_BEARER);
    assert_eq!(
        actual, expected,
        "case {:?}: expected the unregistered bearer to be refused before the channel id is \
         resolved, got {actual:?}",
        "an unregistered bearer asking for a channel id this store already holds"
    );
}

/// RULE, read from the other side: the identity a create is refused for is the identity every
/// other writer of a channel's participant sets refuses too, and the one a create IS served for
/// is the one they all admit — so a channel can never hold a participant its own service would
/// not add.
///
/// The rows span the four sibling writers: the single-member add, the batch add, the moderator
/// add and the ban, each asked for the same two identities.
#[tokio::test]
async fn the_identity_a_create_refuses_is_the_identity_every_participant_writer_refuses() {
    let emulator = Emulator::new();
    let ghost = unregistered("user", 30);
    let real = registered(&emulator, "user", 31);

    for (case, identity, served) in [
        ("an identity nothing registered", ghost.as_str(), false),
        ("a registered identity", real.as_str(), true),
    ] {
        let label = if served { "real" } else { "ghost" };
        // The create, as that identity: served only for the identity the directory holds.
        let channel_id = format!("creator-cross-{label}");
        let created = emulator
            .call(
                identity,
                "POST",
                "/channels",
                Some(&json!({
                    "AppInstanceArn": APP_INSTANCE,
                    "Name": channel_id,
                    "ChannelId": channel_id,
                    "ClientRequestToken": format!("{channel_id}-token"),
                })),
            )
            .await;
        let create_served = created.status == 201;
        assert_eq!(
            create_served, served,
            "case {case:?}: expected CreateChannel to be served = {served}, got {} {:?}",
            created.status, created.body
        );

        // And the writers of a channel's participant sets, each on a channel of its own so no
        // write decides another's answer, asked for that same identity as the channel's
        // creator: every one of them agrees with the create.
        for (writer, index) in [
            ("CreateChannelMembership", 0),
            ("CreateChannelModerator", 1),
            ("CreateChannelBan", 2),
        ] {
            let channel = emulator
                .channel(
                    &format!("cross-{label}-{index}"),
                    &format!("cross-{label}-{index}-token"),
                    "RESTRICTED",
                    "PRIVATE",
                )
                .await;
            let reply = match writer {
                "CreateChannelMembership" => {
                    emulator
                        .add_member(CREATOR, &channel, identity, "DEFAULT")
                        .await
                }
                "CreateChannelModerator" => emulator.add_moderator(CREATOR, &channel, identity).await,
                _ => emulator.ban(CREATOR, &channel, identity).await,
            };
            let write_served = reply.status == 201;
            assert_eq!(
                write_served, served,
                "case {case:?}: expected {writer} for the same identity to be served = {served}, \
                 got {} {:?}",
                reply.status, reply.body
            );
        }

        // The batch add reports that same verdict per member rather than failing the request,
        // which is how its model reports a member it will not admit.
        let channel = emulator
            .channel(
                &format!("cross-{label}-batch"),
                &format!("cross-{label}-batch-token"),
                "RESTRICTED",
                "PRIVATE",
            )
            .await;
        let batch = emulator
            .call(
                CREATOR,
                "POST",
                &format!(
                    "/channels/{}/memberships?operation=batch-create",
                    encode(&channel)
                ),
                Some(&json!({ "MemberArns": [identity], "Type": "DEFAULT" })),
            )
            .await;
        assert_eq!(
            batch.status, 200,
            "case {case:?}: BatchCreateChannelMembership must answer 200, got {} {:?}",
            batch.status, batch.body
        );
        let errors = batch.body["Errors"].as_array().cloned().unwrap_or_default();
        let batch_served = errors.is_empty();
        assert_eq!(
            batch_served, served,
            "case {case:?}: expected BatchCreateChannelMembership to admit the member = \
             {served}, got {:?}",
            batch.body
        );
    }
}
