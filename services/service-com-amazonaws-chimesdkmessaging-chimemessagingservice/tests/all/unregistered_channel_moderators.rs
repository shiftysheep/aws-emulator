// SPDX-License-Identifier: CC0-1.0

//! A channel admits only MODERATORS and BANS that ARE app instance identities.
//!
//! The rule under test: every writer of a channel's participant records — the moderator set
//! and the ban set beside the membership set — refuses an ARN inside the app-instance
//! identity grammar that names no `AppInstanceUser` or `AppInstanceBot` this emulator holds,
//! with the modelled `ForbiddenException` (HTTP 403, `Code` `Forbidden`, "An invalid app
//! instance user ARN was supplied for the input parameter."), and writes nothing. So
//! `CreateChannelModerator`, the `ModeratorArns` a `CreateChannel` SEEDS and
//! `CreateChannelBan` answer a participant nothing registered exactly as
//! `CreateChannelMembership` answers a `MemberArn` nothing registered
//! (`unregistered_channel_members.rs` pins that half).
//!
//! What makes a ghost MODERATOR worse than a ghost member is what the record is read for:
//! `ListChannelModerators` and `DescribeChannelModerator` project it as an `Identity`, and
//! the moderator set is the authorization gate `UpdateChannel`, `CreateChannelBan`,
//! `CreateChannelModerator` and the other moderator-only actions consult — so a case here
//! also drives `UpdateChannel` as the refused ARN, which must stay refused.
//!
//! The rule is not about one call shape, so every case drives a TABLE spanning what it
//! generalises over: both identity kinds an app instance owns (`/user/<id>` and `/bot/<id>`),
//! an identity that was created and then DELETED, what the channel already holds for that ARN
//! (nothing, a membership, a moderator record), both `ChannelMode` values, how many entries a
//! create seeds and where in `ModeratorArns` the refused one sits.
//!
//! Every case drives real HTTP through the production router, and every answer is checked
//! against the persisted sets `ListChannelModerators`, `DescribeChannelModerator` and
//! `ListChannelBans` page, so a response that reports a participant the store does not hold
//! cannot pass. The identities that DO exist are registered in the family's shared identity
//! directory the way Chime SDK Identity registers them
//! ([`crate::channel_membership::Emulator::publish_identity`]).

use serde_json::json;

use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS};
use crate::channel_messaging::encode;

/// The sentence a participant ARN that names no app instance identity is refused with. Fixed
/// text: neither the ARN nor the channel is interpolated into it.
const INVALID_APP_INSTANCE_USER_ARN: &str =
    "An invalid app instance user ARN was supplied for the input parameter.";

/// The sentence `DescribeChannelModerator` reports a moderator the channel does not hold
/// with, stated here independently of the service's own constant.
const NOT_A_MODERATOR: &str = "App instance user is not a moderator of the specified Channel.";

/// What the channel already holds for the ARN a case promotes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seed {
    /// Nothing at all: the ARN is a stranger to the channel.
    Nothing,
    /// A membership, written while the identity was still registered.
    Member,
    /// A moderator record, written while the identity was still registered.
    Moderator,
}

/// One row of the promotion table.
struct Promotion {
    case: &'static str,
    /// The `ChannelModeratorArn` the case promotes.
    moderator: String,
    /// What the channel holds for it before the promotion under test.
    seed: Seed,
    /// Whether the identity's registration is DELETED after the seed and before the
    /// promotion — the other way an ARN ends up naming no identity.
    forget: bool,
    /// Whether the same promotion is asked for TWICE, the second answer being the one the row
    /// asserts: nothing about the first call changes what the second one is answered.
    repeat: bool,
    /// Whether `CreateChannelModerator` is served.
    admitted: bool,
    /// Whether the channel holds a moderator record for the ARN once the call has answered.
    held_after: bool,
    /// The `ChannelMode` the channel is created with.
    mode: &'static str,
}

/// The ARN of an identity this emulator never created, numbered so a case can name as many
/// distinct ones as its table needs. `kind` is the identity segment an app instance's
/// identities are written under — `user` for an `AppInstanceUser`, `bot` for an
/// `AppInstanceBot` (`smithy_query(query="shape", shape="ChimeArn")` admits both).
fn unregistered(kind: &str, index: usize) -> String {
    format!("{APP_INSTANCE}/{kind}/ghost-moderator-{index}")
}

/// The ARN of an identity the case REGISTERS before using it, of either kind.
fn registered(emulator: &Emulator, kind: &str, index: usize) -> String {
    let arn = format!("{APP_INSTANCE}/{kind}/real-moderator-{index}");
    emulator.publish_identity(&arn);
    arn
}

/// `CreateChannelModerator` on `channel` as `bearer`. Nothing here registers an identity:
/// whether the moderator exists is what the case decides.
async fn promote(emulator: &Emulator, bearer: &str, channel: &str, moderator: &str) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/moderators", encode(channel)),
            Some(&json!({ "ChannelModeratorArn": moderator })),
        )
        .await
}

/// `CreateChannelBan` on `channel` as `bearer`. Nothing here registers an identity either.
async fn ban(emulator: &Emulator, bearer: &str, channel: &str, member: &str) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/bans", encode(channel)),
            Some(&json!({ "MemberArn": member })),
        )
        .await
}

/// `CreateChannelMembership` on `channel` as [`CREATOR`], which moderates every channel a
/// case here creates.
async fn add_member(emulator: &Emulator, channel: &str, member: &str) -> Reply {
    emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/memberships", encode(channel)),
            Some(&json!({ "MemberArn": member, "Type": "DEFAULT" })),
        )
        .await
}

/// The moderator ARNs `ListChannelModerators` reports, sorted so a case compares SETS rather
/// than one listing order.
///
/// Asked as `bearer`, because the listing is one of the channel's moderator-only reads: a
/// create that NAMES its moderators mints the set it names and no record for the caller, so a
/// case whose channel seeded `ModeratorArns` reads the set as one of those moderators.
async fn listed_moderators(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    case: &str,
) -> Vec<String> {
    let reply = emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/moderators", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelModerators must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let mut moderators: Vec<String> = reply.body["ChannelModerators"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ListChannelModerators must carry ChannelModerators, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| {
            row["Moderator"]["Arn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    moderators.sort();
    moderators
}

/// The banned ARNs `ListChannelBans` reports, sorted for the same reason.
async fn listed_bans(emulator: &Emulator, channel: &str, case: &str) -> Vec<String> {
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
    let mut banned: Vec<String> = reply.body["ChannelBans"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ListChannelBans must carry ChannelBans, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| row["Member"]["Arn"].as_str().unwrap_or_default().to_string())
        .collect();
    banned.sort();
    banned
}

/// `DescribeChannelModerator` for `moderator` on `channel`, read as [`CREATOR`].
async fn describe_moderator(emulator: &Emulator, channel: &str, moderator: &str) -> Reply {
    emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/moderators/{}",
                encode(channel),
                encode(moderator)
            ),
            None,
        )
        .await
}

/// RULE: `CreateChannelModerator` refuses a `ChannelModeratorArn` that names no app instance
/// identity with the modelled 403 and the fixed sentence, and writes no moderator record —
/// while the same promotion of a REGISTERED identity is served and reads back.
///
/// The rows span both identity kinds, an identity whose registration was deleted, what the
/// channel already holds for the ARN (nothing, a membership, a moderator record) and both
/// `ChannelMode` values, because the verdict depends on whether the moderator exists and on
/// nothing else about the request.
#[tokio::test]
async fn the_moderator_add_refuses_a_moderator_no_identity_was_registered_for() {
    let emulator = Emulator::new();

    let rows: Vec<Promotion> = vec![
        Promotion {
            case: "an AppInstanceUser nothing registered",
            moderator: unregistered("user", 1),
            seed: Seed::Nothing,
            forget: false,
            repeat: false,
            admitted: false,
            held_after: false,
            mode: "RESTRICTED",
        },
        Promotion {
            case: "an AppInstanceBot nothing registered",
            moderator: unregistered("bot", 2),
            seed: Seed::Nothing,
            forget: false,
            repeat: false,
            admitted: false,
            held_after: false,
            mode: "UNRESTRICTED",
        },
        Promotion {
            case: "a registered AppInstanceUser",
            moderator: registered(&emulator, "user", 1),
            seed: Seed::Nothing,
            forget: false,
            repeat: false,
            admitted: true,
            held_after: true,
            mode: "RESTRICTED",
        },
        Promotion {
            case: "a registered AppInstanceBot",
            moderator: registered(&emulator, "bot", 2),
            seed: Seed::Nothing,
            forget: false,
            repeat: false,
            admitted: true,
            held_after: true,
            mode: "UNRESTRICTED",
        },
        Promotion {
            case: "a registered member of the channel",
            moderator: registered(&emulator, "user", 3),
            seed: Seed::Member,
            forget: false,
            repeat: false,
            admitted: true,
            held_after: true,
            mode: "RESTRICTED",
        },
        Promotion {
            case: "a member whose registration was deleted",
            moderator: registered(&emulator, "user", 4),
            seed: Seed::Member,
            forget: true,
            repeat: false,
            admitted: false,
            held_after: false,
            mode: "UNRESTRICTED",
        },
        Promotion {
            case: "an identity nothing registered, asked for twice",
            moderator: unregistered("user", 5),
            seed: Seed::Nothing,
            forget: false,
            repeat: true,
            admitted: false,
            held_after: false,
            mode: "RESTRICTED",
        },
        Promotion {
            // The moderator record was written while the identity existed, so the channel
            // keeps it; what the deleted registration decides is the WRITE, and the repeat
            // of the promotion is a write.
            case: "a moderator whose registration was deleted",
            moderator: registered(&emulator, "user", 6),
            seed: Seed::Moderator,
            forget: true,
            repeat: false,
            admitted: false,
            held_after: true,
            mode: "RESTRICTED",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let channel_arn = emulator
            .channel(
                &format!("promote-{index}"),
                &format!("promote-token-{index}"),
                row.mode,
                "PRIVATE",
            )
            .await;

        match row.seed {
            Seed::Nothing => {}
            Seed::Member => {
                let seeded = add_member(&emulator, &channel_arn, &row.moderator).await;
                assert_eq!(
                    seeded.status, 201,
                    "case {case:?}: seeding the membership must answer 201, got {} {:?}",
                    seeded.status, seeded.body
                );
            }
            Seed::Moderator => {
                let seeded = promote(&emulator, CREATOR, &channel_arn, &row.moderator).await;
                assert_eq!(
                    seeded.status, 201,
                    "case {case:?}: seeding the moderator must answer 201, got {} {:?}",
                    seeded.status, seeded.body
                );
            }
        }
        if row.forget {
            // The identity existed and was deleted, which leaves nothing to resolve it by —
            // the same answer as one that never existed.
            emulator.forget_identity(&row.moderator);
        }
        if row.repeat {
            // A repeat earns the same refusal: nothing about the first call changes what the
            // second one is answered.
            let first = promote(&emulator, CREATOR, &channel_arn, &row.moderator).await;
            assert_eq!(
                first.status, 403,
                "case {case:?}: the first promotion must be refused too, got {} {:?}",
                first.status, first.body
            );
        }

        let reply = promote(&emulator, CREATOR, &channel_arn, &row.moderator).await;
        if row.admitted {
            assert_eq!(
                reply.status, 201,
                "case {case:?}: CreateChannelModerator must answer 201, got {} {:?}",
                reply.status, reply.body
            );
            let reported = reply.body["ChannelModerator"]["Arn"].as_str();
            assert_eq!(
                reported,
                Some(row.moderator.as_str()),
                "case {case:?}: expected the promoted ARN reported, got {reported:?}"
            );
        } else {
            let actual = (reply.status, reply.error_code(), reply.error_message());
            let expected = (403, "ForbiddenException", INVALID_APP_INSTANCE_USER_ARN);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (status, code, message) = {expected:?}, got {actual:?}"
            );
        }

        // The moderator SET is what every later read of the channel's moderation pages, and
        // what every moderator-only action is decided against.
        let listed = listed_moderators(&emulator, CREATOR, &channel_arn, case).await;
        let holds = listed.contains(&row.moderator);
        assert_eq!(
            holds, row.held_after,
            "case {case:?}: expected the moderator set to hold the ARN = {}, got {holds} \
             (moderator listing {listed:?})",
            row.held_after
        );

        let described = describe_moderator(&emulator, &channel_arn, &row.moderator).await;
        if row.held_after {
            assert_eq!(
                described.status, 200,
                "case {case:?}: DescribeChannelModerator must answer 200, got {} {:?}",
                described.status, described.body
            );
            let reported = described.body["ChannelModerator"]["Moderator"]["Arn"].as_str();
            assert_eq!(
                reported,
                Some(row.moderator.as_str()),
                "case {case:?}: expected the record read back for the ARN, got {reported:?}"
            );
        } else {
            let actual = (
                described.status,
                described.error_code(),
                described.error_message(),
            );
            let expected = (404, "NotFoundException", NOT_A_MODERATOR);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected DescribeChannelModerator to report the absence as \
                 {expected:?}, got {actual:?}"
            );

            // And the capability follows the record: a moderator-only action asked for as
            // the refused ARN is still refused, so the write granted nothing.
            let update = emulator
                .call(
                    &row.moderator,
                    "PUT",
                    &format!("/channels/{}", encode(&channel_arn)),
                    Some(&json!({ "Name": "hijacked", "Mode": "UNRESTRICTED" })),
                )
                .await;
            let actual = (update.status, update.error_code(), update.error_message());
            let expected = (403, "ForbiddenException", INSUFFICIENT_ACCESS);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected UpdateChannel as the refused ARN to stay refused \
                 with {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE: the `ModeratorArns` a `CreateChannel` SEEDS pass the same registration gate, so a
/// create naming one that names no identity is refused with the modelled 403 and mints NO
/// channel at all — while a create whose every entry is registered is served and the seeded
/// moderators read back.
///
/// The rows span how many entries the create seeds, where in `ModeratorArns` the refused one
/// sits (alone, first, middle, last), a create in which EVERY entry is refused, both identity
/// kinds, and the served control.
#[tokio::test]
async fn a_create_refuses_a_seeded_moderator_no_identity_was_registered_for() {
    let emulator = Emulator::new();

    // (case, the `ModeratorArns` in request order, whether the create is refused)
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        (
            "one unregistered moderator alone",
            vec![unregistered("user", 10)],
            true,
        ),
        (
            "the unregistered moderator first",
            vec![
                unregistered("user", 11),
                registered(&emulator, "user", 11),
                registered(&emulator, "user", 12),
            ],
            true,
        ),
        (
            "the unregistered moderator in the middle",
            vec![
                registered(&emulator, "user", 13),
                unregistered("bot", 12),
                registered(&emulator, "user", 14),
            ],
            true,
        ),
        (
            "the unregistered moderator last",
            vec![registered(&emulator, "user", 15), unregistered("user", 13)],
            true,
        ),
        (
            "every seeded moderator unregistered",
            vec![unregistered("user", 14), unregistered("bot", 15)],
            true,
        ),
        (
            "every seeded moderator registered",
            vec![
                registered(&emulator, "user", 16),
                registered(&emulator, "bot", 17),
            ],
            false,
        ),
    ];

    for (index, (case, moderators, refused)) in rows.iter().enumerate() {
        let channel_id = format!("seeded-moderators-{index}");
        let expected_arn = format!("{APP_INSTANCE}/channel/{channel_id}");
        let reply = emulator
            .call(
                CREATOR,
                "POST",
                "/channels",
                Some(&json!({
                    "AppInstanceArn": APP_INSTANCE,
                    "Name": channel_id,
                    "ChannelId": channel_id,
                    "ClientRequestToken": format!("seeded-moderators-token-{index}"),
                    "Mode": "RESTRICTED",
                    "Privacy": "PRIVATE",
                    "ModeratorArns": moderators,
                })),
            )
            .await;

        if *refused {
            let actual = (reply.status, reply.error_code(), reply.error_message());
            let expected = (403, "ForbiddenException", INVALID_APP_INSTANCE_USER_ARN);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (status, code, message) = {expected:?}, got {actual:?}"
            );

            // Nothing was minted: the ARN the create would have taken resolves to no channel,
            // which this service answers as access it will not grant.
            let described = emulator
                .call(
                    CREATOR,
                    "GET",
                    &format!("/channels/{}", encode(&expected_arn)),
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
        } else {
            assert_eq!(
                reply.status, 201,
                "case {case:?}: CreateChannel must answer 201, got {} {:?}",
                reply.status, reply.body
            );
            // Read as a seeded moderator: the create named its moderators, so the set it
            // minted is exactly those entries.
            let reader = moderators.first().map_or(CREATOR, String::as_str);
            let listed = listed_moderators(&emulator, reader, &expected_arn, case).await;
            let mut expected: Vec<String> = moderators.clone();
            expected.sort();
            assert_eq!(
                listed, expected,
                "case {case:?}: expected exactly the seeded moderators, got {listed:?}"
            );
        }
    }
}

/// RULE: `CreateChannelBan` passes the same registration gate, so a `MemberArn` that names no
/// app instance identity is refused with the modelled 403 and no ban is written — while the
/// ban of a REGISTERED identity is served and pages in `ListChannelBans`.
///
/// The rows span both identity kinds, an identity whose registration was deleted, an identity
/// that is a MEMBER of the channel, and both `ChannelMode` values.
#[tokio::test]
async fn the_ban_refuses_a_member_no_identity_was_registered_for() {
    let emulator = Emulator::new();

    // (case, the member, whether it is a member of the channel first, whether its
    // registration is deleted before the ban, whether the ban is written, the channel mode)
    let rows: Vec<(&str, String, bool, bool, bool, &str)> = vec![
        (
            "an AppInstanceUser nothing registered",
            unregistered("user", 20),
            false,
            false,
            false,
            "RESTRICTED",
        ),
        (
            "an AppInstanceBot nothing registered",
            unregistered("bot", 21),
            false,
            false,
            false,
            "UNRESTRICTED",
        ),
        (
            "a registered AppInstanceUser",
            registered(&emulator, "user", 20),
            false,
            false,
            true,
            "RESTRICTED",
        ),
        (
            "a registered member of the channel",
            registered(&emulator, "user", 21),
            true,
            false,
            true,
            "UNRESTRICTED",
        ),
        (
            "a member whose registration was deleted",
            registered(&emulator, "user", 22),
            true,
            true,
            false,
            "RESTRICTED",
        ),
    ];

    for (index, (case, member, member_first, forget, written, mode)) in rows.iter().enumerate() {
        let channel_arn = emulator
            .channel(
                &format!("ban-{index}"),
                &format!("ban-token-{index}"),
                mode,
                "PRIVATE",
            )
            .await;
        if *member_first {
            let seeded = add_member(&emulator, &channel_arn, member).await;
            assert_eq!(
                seeded.status, 201,
                "case {case:?}: seeding the membership must answer 201, got {} {:?}",
                seeded.status, seeded.body
            );
        }
        if *forget {
            emulator.forget_identity(member);
        }

        let reply = ban(&emulator, CREATOR, &channel_arn, member).await;
        if *written {
            assert_eq!(
                reply.status, 201,
                "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
                reply.status, reply.body
            );
        } else {
            let actual = (reply.status, reply.error_code(), reply.error_message());
            let expected = (403, "ForbiddenException", INVALID_APP_INSTANCE_USER_ARN);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (status, code, message) = {expected:?}, got {actual:?}"
            );
        }

        let listed = listed_bans(&emulator, &channel_arn, case).await;
        let holds = listed.contains(member);
        assert_eq!(
            holds, *written,
            "case {case:?}: expected the ban set to hold the ARN = {written}, got {holds} \
             (ban listing {listed:?})"
        );
    }
}
