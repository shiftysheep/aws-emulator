// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH participants a `CreateChannel` mints.
//!
//! RULE under test: the participant sets a `CreateChannel` mints are the ones the request
//! NAMES — `MemberArns` is the channel's membership set and `ModeratorArns` its moderator
//! set, each a SET, so an ARN named twice is one record — and the creating
//! `x-amz-chime-bearer` is written only into a set the request leaves unnamed, so a caller
//! that names neither list still holds both records in the channel it made while one that
//! names them holds only what it named itself into. A bearer the request names in neither set
//! therefore holds no role on the channel it created, and a PRIVATE channel refuses it every
//! read the role carries, with the modelled `ForbiddenException` (HTTP 403).
//!
//! Every case drives real HTTP through the production router — restJson1 in, restJson1 out —
//! and reads both sets back through the listings that page them, so a create that wrote a
//! record no reader reports, or reported one it never wrote, cannot pass. The sets are read
//! as an ADMINISTRATOR of the channel's app instance, a role that comes from the app instance
//! rather than from the channel, so what a row reads back never depends on the very
//! participant records it is checking.
//!
//! The rows span what the rule generalises over: which lists the create names (neither, each
//! on its own, both), how many entries each names (one, several, the modelled maximum), the
//! same ARN named twice in one list, and the bearer named inside each list.

use serde_json::json;

// ONE bearer-aware harness, ONE percent-encoder and ONE numbered identity per test binary:
// this suite drives the siblings' helpers rather than copying any of them.
use crate::channel_membership::{
    listed_members, listed_moderators, Emulator, INSUFFICIENT_ACCESS, APP_INSTANCE, CREATOR,
};
use crate::channel_messaging::encode;
use crate::channel_moderation_authority::member;

/// The administrator every row reads the two sets as: an identity promoted over
/// [`APP_INSTANCE`], whose authority comes from the app instance rather than from the channel.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/frank";

/// `ChannelModeratorArns`' modelled maximum — the largest number of moderators one create can
/// name (`smithy_query(query="shape", shape="ChannelModeratorArns")`: `length 1..10`).
const MAX_SEEDED_MODERATORS: u32 = 10;

/// One row: the participant lists a create names, and the sets it owes afterwards.
struct Seeded {
    case: &'static str,
    /// The `MemberArns` the create names; `None` leaves the member out of the request, which
    /// is what an unnamed set is (the member is modelled `@length(min: 1)`).
    members: Option<Vec<String>>,
    /// The `ModeratorArns` the create names, left out for the same reason.
    moderators: Option<Vec<String>>,
    /// The membership set the channel owes, in any order.
    expected_members: Vec<String>,
    /// The moderator set the channel owes, in any order.
    expected_moderators: Vec<String>,
}

/// The ARNs `arns` names, sorted, so a case compares SETS rather than one listing order.
fn as_set(arns: &[String]) -> Vec<String> {
    let mut set = arns.to_vec();
    set.sort();
    set.dedup();
    set
}

#[tokio::test]
async fn a_create_mints_the_participant_sets_the_request_names() {
    let emulator = Emulator::new();
    emulator.publish_identity(ADMIN);
    emulator.record_administrator(APP_INSTANCE, ADMIN);

    // The modelled maximum number of moderators, which the create that names them all owes
    // back exactly.
    let every_moderator: Vec<String> = (0..MAX_SEEDED_MODERATORS).map(member).collect();

    let rows: Vec<Seeded> = vec![
        Seeded {
            case: "neither list named",
            members: None,
            moderators: None,
            expected_members: vec![CREATOR.to_string()],
            expected_moderators: vec![CREATOR.to_string()],
        },
        Seeded {
            case: "members named, moderators unnamed",
            members: Some(vec![member(20), member(21)]),
            moderators: None,
            expected_members: vec![member(20), member(21)],
            expected_moderators: vec![CREATOR.to_string()],
        },
        Seeded {
            case: "moderators named, members unnamed",
            members: None,
            moderators: Some(vec![member(22)]),
            expected_members: vec![CREATOR.to_string()],
            expected_moderators: vec![member(22)],
        },
        Seeded {
            case: "both lists named",
            members: Some(vec![member(23)]),
            moderators: Some(vec![member(24), member(25)]),
            expected_members: vec![member(23)],
            expected_moderators: vec![member(24), member(25)],
        },
        Seeded {
            case: "the bearer named among the moderators",
            members: Some(vec![member(26)]),
            moderators: Some(vec![CREATOR.to_string(), member(27)]),
            expected_members: vec![member(26)],
            expected_moderators: vec![CREATOR.to_string(), member(27)],
        },
        Seeded {
            case: "the bearer named among the members",
            members: Some(vec![CREATOR.to_string(), member(28)]),
            moderators: Some(vec![member(29)]),
            expected_members: vec![CREATOR.to_string(), member(28)],
            expected_moderators: vec![member(29)],
        },
        Seeded {
            case: "the same moderator named twice",
            members: Some(vec![member(30)]),
            moderators: Some(vec![member(31), member(31)]),
            expected_members: vec![member(30)],
            expected_moderators: vec![member(31)],
        },
        Seeded {
            case: "as many moderators as the model admits",
            members: Some(vec![member(32)]),
            moderators: Some(every_moderator.clone()),
            expected_members: vec![member(32)],
            expected_moderators: every_moderator,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let channel_id = format!("participant-sets-{index}");
        let channel_arn = format!("{APP_INSTANCE}/channel/{channel_id}");
        let mut body = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": channel_id,
            "ChannelId": channel_id,
            "ClientRequestToken": format!("{channel_id}-token"),
            "Mode": "RESTRICTED",
            "Privacy": "PRIVATE",
        });
        if let Some(members) = &row.members {
            body["MemberArns"] = json!(members);
        }
        if let Some(moderators) = &row.moderators {
            body["ModeratorArns"] = json!(moderators);
        }
        let created = emulator.call(CREATOR, "POST", "/channels", Some(&body)).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateChannel must answer 201, got {} {:?}",
            created.status, created.body
        );

        let moderators = emulator.list_moderators(ADMIN, &channel_arn).await;
        assert_eq!(
            moderators.status, 200,
            "case {case:?}: ListChannelModerators must answer 200, got {} {:?}",
            moderators.status, moderators.body
        );
        let listed = listed_moderators(&moderators);
        let expected = as_set(&row.expected_moderators);
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the moderator set {expected:?}, got {listed:?}"
        );

        let memberships = emulator.list_memberships(ADMIN, &channel_arn, None).await;
        assert_eq!(
            memberships.status, 200,
            "case {case:?}: ListChannelMemberships must answer 200, got {} {:?}",
            memberships.status, memberships.body
        );
        let roster = listed_members(&memberships);
        let expected = as_set(&row.expected_members);
        assert_eq!(
            roster, expected,
            "case {case:?}: expected the membership set {expected:?}, got {roster:?}"
        );

        // A create that names NEITHER list leaves the bearer both records, so it reads the
        // channel's own sets; what a bearer named in neither set of a create that DID name
        // them earns is asked once below.
        if row.members.is_none() && row.moderators.is_none() {
            let own = emulator.list_moderators(CREATOR, &channel_arn).await;
            assert_eq!(
                own.status, 200,
                "case {case:?}: a creator that named no participants must still read the \
                 channel, got {} {:?}",
                own.status, own.body
            );
        }
    }

    // The consequence the rule carries, asked once of a channel whose create named both
    // lists and the bearer in neither: every read of the PRIVATE channel the creator has no
    // role for is refused, and the identities it DID name are served.
    let channel_id = "participant-sets-refused";
    let channel_arn = format!("{APP_INSTANCE}/channel/{channel_id}");
    let moderator = member(40);
    let plain = member(41);
    let created = emulator
        .call(
            CREATOR,
            "POST",
            "/channels",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": channel_id,
                "ChannelId": channel_id,
                "ClientRequestToken": format!("{channel_id}-token"),
                "Mode": "RESTRICTED",
                "Privacy": "PRIVATE",
                "MemberArns": [plain],
                "ModeratorArns": [moderator],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "seeding the refused-creator channel: CreateChannel must answer 201, got {} {:?}",
        created.status, created.body
    );
    for (case, bearer, status) in [
        ("the moderator it named", moderator.as_str(), 200),
        ("the member it named", plain.as_str(), 200),
        ("the creator it named in neither list", CREATOR, 403),
    ] {
        let reply = emulator
            .call(
                bearer,
                "GET",
                &format!("/channels/{}/moderators", encode(&channel_arn)),
                None,
            )
            .await;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected ListChannelModerators to answer {status}, got {} {:?}",
            reply.status, reply.body
        );
        if status == 403 {
            let actual = (reply.error_code(), reply.error_message());
            let expected = ("ForbiddenException", INSUFFICIENT_ACCESS);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (code, message) = {expected:?}, got {actual:?}"
            );
        }
    }
}
