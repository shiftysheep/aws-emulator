// SPDX-License-Identifier: CC0-1.0

//! Every participant a `CreateChannel` SEEDS is held to ONE registration rule.
//!
//! RULE under test: an ARN a `CreateChannel` would write into one of the channel's
//! participant sets — `MemberArns` and `ModeratorArns` alike — has to name an
//! `AppInstanceUser` or `AppInstanceBot` the family's identity directory holds; a create
//! naming one that does not is refused with the modelled `ForbiddenException` (HTTP 403,
//! `Code` `Forbidden`, "An invalid app instance user ARN was supplied for the input
//! parameter.") and mints NO channel at all. Which of the two lists carried the unbacked ARN
//! does not change the answer: the moderator set is written by the same create, read back by
//! the same projections and consulted as the same authorization gate as the membership set,
//! so both pass the one gate every writer of a participant record asks
//! (`unregistered_channel_members.rs` and `unregistered_channel_moderators.rs` pin each list
//! on its own; this suite pins that the two lists are held to the SAME standard inside one
//! request, and that the refusal leaves nothing the later reads can project).
//!
//! What a seeded moderator record is READ for is why a create that wrote one for an ARN no
//! identity backs would matter: `ListChannelModerators` and `DescribeChannelModerator`
//! project it as an `Identity`, `ListChannelsModeratedByAppInstanceUser` reports the channel
//! for it, and the moderator set is the gate `UpdateChannel` and the other moderator-only
//! actions are decided against — so every refused case here also asks those three questions
//! as the refused ARN, and every served case reads the seeded moderators back through them.
//!
//! Each case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — and every answer is checked against the persisted sets the
//! listings page, so a response reporting a participant the store does not hold cannot pass.
//! The identities that DO exist are registered in the family's shared identity directory the
//! way Chime SDK Identity registers them
//! ([`crate::channel_membership::Emulator::publish_identity`]).
//!
//! The rows span what the rule generalises over: which list carries the unbacked ARN
//! (members, moderators, both lists, one in each), both identity kinds an app instance owns
//! (`/user/<id>` and `/bot/<id>`), an identity that was registered and then DELETED, how many
//! participants the create seeds, both `ChannelMode` values, both `ChannelPrivacy` values, and
//! the served controls whose every seeded participant is registered.

use serde_json::json;

use crate::channel_membership::{
    APP_INSTANCE, CREATOR, Emulator, INSUFFICIENT_ACCESS, Reply, listed_members, listed_moderators,
};
use crate::channel_messaging::encode;
use crate::moderated_channels_for_app_instance_user::list as moderated_channels;

/// The sentence a participant ARN that names no app instance identity is refused with. Fixed
/// text: neither the ARN, nor the channel, nor the list it arrived in is interpolated into it.
const INVALID_APP_INSTANCE_USER_ARN: &str =
    "An invalid app instance user ARN was supplied for the input parameter.";

/// One row of the table: the participants a create seeds and what the create owes.
struct Seeded {
    case: &'static str,
    /// The `MemberArns` the create seeds, in request order; omitted from the request when
    /// empty, because the member is modelled `len 1..10`.
    members: Vec<String>,
    /// The `ModeratorArns` the create seeds, in request order; omitted when empty for the
    /// same reason.
    moderators: Vec<String>,
    /// The seeded ARNs no identity backs — empty for a served row. Each is asked, after the
    /// create has answered, whether the create granted it anything.
    unbacked: Vec<String>,
    /// The `ChannelMode` the create asks for.
    mode: &'static str,
    /// The `ChannelPrivacy` the create asks for.
    privacy: &'static str,
}

impl Seeded {
    /// Whether the create is refused: exactly when one seeded participant names no identity.
    fn refused(&self) -> bool {
        !self.unbacked.is_empty()
    }
}

/// The ARN of an identity this emulator never created, numbered so a row can name as many
/// distinct ones as it needs. `kind` is the segment an app instance's identities are written
/// under — `user` for an `AppInstanceUser`, `bot` for an `AppInstanceBot`
/// (`smithy_query(query="shape", shape="ChimeArn")` admits both).
fn unregistered(kind: &str, index: usize) -> String {
    format!("{APP_INSTANCE}/{kind}/seeded-ghost-{index}")
}

/// The ARN of an identity the row REGISTERS before seeding it, of either kind.
fn registered(emulator: &Emulator, kind: &str, index: usize) -> String {
    let arn = format!("{APP_INSTANCE}/{kind}/seeded-real-{index}");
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

/// `CreateChannel` as [`CREATOR`], seeding the row's participants under the row's own
/// `ChannelId`, so the ARN the create would take is known whether or not it is minted.
async fn create(emulator: &Emulator, row: &Seeded, channel_id: &str) -> Reply {
    let mut body = json!({
        "AppInstanceArn": APP_INSTANCE,
        "Name": channel_id,
        "ChannelId": channel_id,
        "ClientRequestToken": format!("{channel_id}-token"),
        "Mode": row.mode,
        "Privacy": row.privacy,
    });
    if !row.members.is_empty() {
        body["MemberArns"] = json!(row.members);
    }
    if !row.moderators.is_empty() {
        body["ModeratorArns"] = json!(row.moderators);
    }
    emulator.call(CREATOR, "POST", "/channels", Some(&body)).await
}

/// The moderator set `ListChannelModerators` pages for `channel`, read as `bearer` through
/// the harness's own reader.
///
/// Asked as a seeded MODERATOR rather than as the creator: a create that names its moderators
/// mints the set it names, so the creator of such a channel holds no moderator record of its
/// own.
async fn moderator_set(emulator: &Emulator, bearer: &str, channel: &str, case: &str) -> Vec<String> {
    let reply = emulator.list_moderators(bearer, channel).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelModerators must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    listed_moderators(&reply)
}

/// The channel ARNs `ListChannelsModeratedByAppInstanceUser` reports for `identity`, asked as
/// that identity itself — the projection a seeded moderator record feeds.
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

/// RULE: a `CreateChannel` whose `MemberArns` or `ModeratorArns` carries an ARN that names no
/// app instance identity is refused with the modelled 403 and mints no channel — so neither
/// list can seed a participant the directory does not hold, and the refused ARN is granted
/// nothing — while a create whose every seeded participant is registered is served and its
/// seeded members and moderators read back.
#[tokio::test]
async fn a_create_holds_member_arns_and_moderator_arns_to_the_same_registration_rule() {
    let emulator = Emulator::new();

    // Every ARN no identity backs, bound once so a row names the very value it seeds rather
    // than restating its form in two places. The two `forgotten_*` ones were REGISTERED and
    // then deleted — the other way an ARN inside the identity grammar ends up naming no
    // identity — and the rest were never registered at all.
    let ghost_member = unregistered("user", 1);
    let ghost_moderator = unregistered("user", 2);
    let ghost_in_both = unregistered("user", 4);
    let ghost_member_among_registered = unregistered("user", 5);
    let ghost_moderator_among_registered = unregistered("bot", 6);
    let forgotten_moderator = forgotten(&emulator, "user", 8);
    let forgotten_member = forgotten(&emulator, "bot", 9);

    let rows: Vec<Seeded> = vec![
        Seeded {
            case: "an unbacked member beside a registered moderator",
            members: vec![ghost_member.clone()],
            moderators: vec![registered(&emulator, "user", 1)],
            unbacked: vec![ghost_member.clone()],
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Seeded {
            case: "an unbacked moderator beside a registered member",
            members: vec![registered(&emulator, "user", 2)],
            moderators: vec![ghost_moderator.clone()],
            unbacked: vec![ghost_moderator.clone()],
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
        },
        Seeded {
            case: "the same unbacked ARN in both lists",
            members: vec![ghost_in_both.clone()],
            moderators: vec![ghost_in_both.clone()],
            unbacked: vec![ghost_in_both.clone()],
            mode: "UNRESTRICTED",
            privacy: "PRIVATE",
        },
        Seeded {
            case: "one unbacked ARN in each list, among registered ones",
            members: vec![
                registered(&emulator, "user", 5),
                ghost_member_among_registered.clone(),
            ],
            moderators: vec![
                ghost_moderator_among_registered.clone(),
                registered(&emulator, "bot", 6),
            ],
            unbacked: vec![
                ghost_member_among_registered.clone(),
                ghost_moderator_among_registered.clone(),
            ],
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Seeded {
            case: "a moderator whose registration was deleted before the create",
            members: vec![registered(&emulator, "user", 7)],
            moderators: vec![forgotten_moderator.clone()],
            unbacked: vec![forgotten_moderator.clone()],
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
        },
        Seeded {
            case: "a member whose registration was deleted before the create",
            members: vec![forgotten_member.clone()],
            moderators: vec![registered(&emulator, "user", 10)],
            unbacked: vec![forgotten_member.clone()],
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Seeded {
            case: "every seeded participant registered, one of each",
            members: vec![registered(&emulator, "user", 11)],
            moderators: vec![registered(&emulator, "user", 12)],
            unbacked: Vec::new(),
            mode: "RESTRICTED",
            privacy: "PRIVATE",
        },
        Seeded {
            case: "every seeded participant registered, several of both kinds",
            members: vec![
                registered(&emulator, "user", 13),
                registered(&emulator, "bot", 14),
            ],
            moderators: vec![
                registered(&emulator, "user", 15),
                registered(&emulator, "bot", 16),
            ],
            unbacked: Vec::new(),
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let channel_id = format!("seeded-participants-{index}");
        let channel_arn = format!("{APP_INSTANCE}/channel/{channel_id}");
        let reply = create(&emulator, row, &channel_id).await;

        if row.refused() {
            let actual = (reply.status, reply.error_code(), reply.error_message());
            let expected = (403, "ForbiddenException", INVALID_APP_INSTANCE_USER_ARN);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (status, code, message) = {expected:?}, got {actual:?}"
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

            for unbacked in &row.unbacked {
                // The projection a moderator record feeds reports nothing for it, because no
                // record was written.
                let moderated = moderated_by(&emulator, unbacked, case).await;
                assert!(
                    moderated.is_empty(),
                    "case {case:?}: expected {unbacked:?} to moderate no channel, got \
                     {moderated:?}"
                );

                // And neither is the CAPABILITY a moderator record carries: a moderator-only
                // action asked for as the refused ARN is refused.
                let update = emulator
                    .call(
                        unbacked,
                        "PUT",
                        &format!("/channels/{}", encode(&channel_arn)),
                        Some(&json!({ "Name": "hijacked", "Mode": "UNRESTRICTED" })),
                    )
                    .await;
                let actual = (update.status, update.error_code(), update.error_message());
                let expected = (403, "ForbiddenException", INSUFFICIENT_ACCESS);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected UpdateChannel as {unbacked:?} to be refused with \
                     {expected:?}, got {actual:?}"
                );
            }
            continue;
        }

        assert_eq!(
            reply.status, 201,
            "case {case:?}: CreateChannel must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        let reported = reply.body["ChannelArn"].as_str();
        assert_eq!(
            reported,
            Some(channel_arn.as_str()),
            "case {case:?}: expected the minted ChannelArn, got {reported:?}"
        );

        // The moderator set the create minted is exactly the `ModeratorArns` it named, read
        // back as one of them.
        let reader = row.moderators.first().map_or(CREATOR, String::as_str);
        let listed = moderator_set(&emulator, reader, &channel_arn, case).await;
        let mut expected: Vec<String> = row.moderators.clone();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected exactly the seeded moderators, got {listed:?}"
        );

        // And the seeded members are its roster, read as the same moderator: a create that
        // names its participants mints exactly the sets it names.
        let memberships = emulator.list_memberships(reader, &channel_arn, None).await;
        assert_eq!(
            memberships.status, 200,
            "case {case:?}: ListChannelMemberships must answer 200, got {} {:?}",
            memberships.status, memberships.body
        );
        let members = listed_members(&memberships);
        let mut expected: Vec<String> = row.members.clone();
        expected.sort();
        assert_eq!(
            members, expected,
            "case {case:?}: expected exactly the seeded members, got {members:?}"
        );

        for moderator in &row.moderators {
            let described = emulator
                .describe_moderator(reader, &channel_arn, moderator)
                .await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: DescribeChannelModerator for {moderator:?} must answer 200, got \
                 {} {:?}",
                described.status, described.body
            );
            let reported = described.body["ChannelModerator"]["Moderator"]["Arn"].as_str();
            assert_eq!(
                reported,
                Some(moderator.as_str()),
                "case {case:?}: expected the seeded moderator read back, got {reported:?}"
            );

            // The same record is what the per-identity listing reports the channel through.
            let moderated = moderated_by(&emulator, moderator, case).await;
            assert!(
                moderated.contains(&channel_arn),
                "case {case:?}: expected {moderator:?} to moderate {channel_arn:?}, got \
                 {moderated:?}"
            );
        }
    }
}
