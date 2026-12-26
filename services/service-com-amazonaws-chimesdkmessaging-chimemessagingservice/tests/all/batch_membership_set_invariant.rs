// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE invariant of the membership adds — the batch
//! (`BatchCreateChannelMembership`) and the single-member one
//! (`CreateChannelMembership`), which reach the same membership write: a channel's
//! membership set holds at most one membership per member, and an accepted add states what
//! that membership is.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly, and every answer is computed from the one persisted channel store: what the
//! batch add wrote is what `ListChannelMemberships` and `DescribeChannelMembership` report
//! afterwards.
//!
//! The sibling suite `batch_channel_membership.rs` pins what a batch writes for members the
//! channel does not hold yet, and what it reports for members it refuses. This one pins what
//! a batch does with a member the channel ALREADY holds — one membership, re-stated by the
//! add, and an answer that agrees with the reads — over a table spanning how that
//! earlier membership was written (the single-member add, an earlier batch), the
//! `ChannelMembershipType` it was written with, the type the second batch asks for, who
//! issues it, both `ChannelMode` values, and where in the list the member the channel holds
//! sits.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::ComAmazonawsChimesdkmessagingChimemessagingserviceState;

use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR, MEMBER};
use crate::channel_messaging::encode;

/// The instant a case places a stored membership's own last-update at before the add that
/// re-states it, so the assertion that the add MOVED that stamp cannot be satisfied by a
/// handler that leaves it where it was. No operation of the API writes the stamp directly and
/// a test must not wait for a clock, so seeding it is what tells a write that stamped the
/// membership from one that did not.
const SEEDED_LAST_UPDATE_MILLIS: i64 = 1_700_000_000_000;

/// Place the stored membership of `member` on `channel` at [`SEEDED_LAST_UPDATE_MILLIS`] —
/// the store the service would hold had that membership last been written then.
fn seed_membership_last_update(emulator: &Emulator, case: &str, channel: &str, member: &str) {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let mut store = store.lock();
    let record = store
        .channels
        .get_mut(channel)
        .unwrap_or_else(|| panic!("case {case:?}: the channel under test must be stored"))
        .membership_mut(member)
        .unwrap_or_else(|| panic!("case {case:?}: the membership under test must be stored"));
    record.last_updated_millis = SEEDED_LAST_UPDATE_MILLIS;
}

/// The ARN of the `AppInstanceUser` numbered `index`, so each row of a table names its own
/// member and no row can be satisfied by another row's write.
fn rejoining_member(index: usize) -> String {
    format!("{APP_INSTANCE}/user/rejoin{index}")
}

/// Add `who` to `channel` through the SINGLE-member add, the other writer of the same
/// membership set. `who` is registered in the family's shared identity directory first,
/// because a channel member has to BE an app instance identity.
async fn add_member(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    who: &str,
    membership_type: &str,
) -> Reply {
    emulator.publish_identity(who);
    emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/memberships", encode(channel)),
            Some(&json!({ "MemberArn": who, "Type": membership_type })),
        )
        .await
}

/// `BatchCreateChannelMembership` on `channel` as `bearer`, naming `members` and asking for
/// `membership_type` only when the case names one.
async fn batch(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    members: &[String],
    membership_type: Option<&str>,
) -> Reply {
    for member_arn in members {
        emulator.publish_identity(member_arn);
    }
    let mut body = json!({ "MemberArns": members });
    if let Some(membership_type) = membership_type {
        body["Type"] = json!(membership_type);
    }
    emulator
        .call(
            bearer,
            "POST",
            &format!(
                "/channels/{}/memberships?operation=batch-create",
                encode(channel)
            ),
            Some(&body),
        )
        .await
}

/// The ONE membership record `DescribeChannelMembership` reports for `who`.
async fn membership(emulator: &Emulator, channel: &str, who: &str, case: &str) -> Value {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/memberships/{}",
                encode(channel),
                encode(who)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: DescribeChannelMembership for {who:?} must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMembership"].clone()
}

/// The member ARNs `ListChannelMemberships` reports for `membership_type`, in the order the
/// listing pages them, so a case can count how many entries one member has.
async fn listed_members(
    emulator: &Emulator,
    channel: &str,
    membership_type: &str,
    case: &str,
) -> Vec<String> {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/memberships?type={membership_type}",
                encode(channel)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelMemberships must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMemberships"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ListChannelMemberships must carry ChannelMemberships, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|summary| {
            summary["Member"]["Arn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every summary carries Member.Arn, got {summary:?}")
                })
                .to_string()
        })
        .collect()
}

/// The `Members` ARNs the batch reported, in the order it reported them.
fn reported_members(reply: &Reply, case: &str) -> Vec<String> {
    reply.body["BatchChannelMemberships"]["Members"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the answer must carry BatchChannelMemberships.Members, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|identity| {
            identity["Arn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every member carries Arn, got {identity:?}")
                })
                .to_string()
        })
        .collect()
}

/// One row of [`a_member_the_channel_already_holds_keeps_the_membership_it_has`]'s table.
struct Row {
    case: &'static str,
    /// The channel's `ChannelMode`, which decides whether a plain member may add members.
    mode: &'static str,
    /// The `ChannelMembershipType` the earlier membership was written with.
    existing_type: &'static str,
    /// Whether the earlier membership was written by a BATCH add rather than by the
    /// single-member add — both reach the one membership write.
    seeded_by_batch: bool,
    /// The caller that wrote the earlier membership, which is that membership's `InvitedBy`.
    seed_bearer: &'static str,
    /// The caller that issues the second batch, the one that names the member again.
    second_bearer: &'static str,
    /// The `Type` the second batch asks for, `None` for the omitted member.
    requested_type: Option<&'static str>,
    /// How many members the channel does NOT hold yet the second batch names beside it.
    new_members: usize,
    /// Where in that second request's `MemberArns` the member the channel already holds
    /// sits.
    position: usize,
}

/// RULE: a channel's membership set holds at most ONE membership per member, and an accepted
/// add STATES that membership: a batch that names a member the channel already holds leaves
/// it with a single entry whose `Type` and `InvitedBy` are the ones this call named — what
/// the call's own answer reports and what `DescribeChannelMembership` and the
/// `ListChannelMemberships` type views report from then on — while the membership keeps what
/// belongs to the member rather than to the add, the instant it was created.
///
/// The rows span how the earlier membership was written (the single-member add, an earlier
/// batch), the `ChannelMembershipType` it carries, the type the second batch asks for (both
/// modelled values and the omitted member), the caller that issues it (a moderator, a plain
/// member), both `ChannelMode` values, and where in the list the member the channel already
/// holds sits (alone, first, middle, last).
#[tokio::test]
async fn a_member_the_channel_already_holds_keeps_one_membership_stating_this_add() {
    let emulator = Emulator::new();

    let rows = [
        Row {
            case: "a DEFAULT member named again on its own, by a plain member",
            mode: "UNRESTRICTED",
            existing_type: "DEFAULT",
            seeded_by_batch: false,
            seed_bearer: CREATOR,
            second_bearer: MEMBER,
            requested_type: None,
            new_members: 0,
            position: 0,
        },
        Row {
            case: "a HIDDEN member named first, beside two new members",
            mode: "RESTRICTED",
            existing_type: "HIDDEN",
            seeded_by_batch: false,
            seed_bearer: CREATOR,
            second_bearer: CREATOR,
            requested_type: Some("DEFAULT"),
            new_members: 2,
            position: 0,
        },
        Row {
            case: "a DEFAULT member named last, while the batch asks for HIDDEN",
            mode: "RESTRICTED",
            existing_type: "DEFAULT",
            seeded_by_batch: false,
            seed_bearer: CREATOR,
            second_bearer: CREATOR,
            requested_type: Some("HIDDEN"),
            new_members: 1,
            position: 1,
        },
        Row {
            case: "a member an earlier batch wrote, named in the middle",
            mode: "UNRESTRICTED",
            existing_type: "DEFAULT",
            seeded_by_batch: true,
            seed_bearer: MEMBER,
            second_bearer: CREATOR,
            requested_type: Some("DEFAULT"),
            new_members: 2,
            position: 1,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let channel_arn = emulator
            .channel(
                &format!("rejoin-{index}"),
                &format!("rejoin-token-{index}"),
                row.mode,
                "PUBLIC",
            )
            .await;
        // The plain member every row gives the channel, so a row whose caller is one has a
        // membership to call with.
        let seeded = add_member(&emulator, CREATOR, &channel_arn, MEMBER, "DEFAULT").await;
        assert_eq!(
            seeded.status, 201,
            "case {case:?}: seeding the plain member must answer 201, got {} {:?}",
            seeded.status, seeded.body
        );

        // The membership the channel already holds, written either way.
        let held = rejoining_member(index * 10);
        let seeded = if row.seeded_by_batch {
            batch(
                &emulator,
                row.seed_bearer,
                &channel_arn,
                std::slice::from_ref(&held),
                Some(row.existing_type),
            )
            .await
        } else {
            add_member(
                &emulator,
                row.seed_bearer,
                &channel_arn,
                &held,
                row.existing_type,
            )
            .await
        };
        assert_eq!(
            seeded.status,
            if row.seeded_by_batch { 200 } else { 201 },
            "case {case:?}: seeding the membership the channel holds must succeed, got {} {:?}",
            seeded.status,
            seeded.body
        );
        let before = membership(&emulator, &channel_arn, &held, case).await;
        // The stored membership's own last-update is placed in the past, so the assertion
        // below that the add MOVED it cannot be satisfied by a write that left it alone: a
        // membership starts with its creation instant in both stamps.
        seed_membership_last_update(&emulator, case, &channel_arn, &held);

        // The second batch names the member the channel holds at the row's position, among
        // members it does not hold yet.
        let mut members: Vec<String> = (0..row.new_members)
            .map(|slot| rejoining_member(index * 10 + 1 + slot))
            .collect();
        members.insert(row.position, held.clone());
        let reply = batch(
            &emulator,
            row.second_bearer,
            &channel_arn,
            &members,
            row.requested_type,
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: BatchCreateChannelMembership must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        // The batch answers for every member it names, and a member the channel already
        // holds is not a refusal: it is a member of the channel when the call returns, the
        // same answer the single-member add gives for a member it already holds.
        let requested_type = row.requested_type.unwrap_or("DEFAULT");
        let actual = reported_members(&reply, case);
        assert_eq!(
            actual, members,
            "case {case:?}: expected the members reported to be {members:?}, got {actual:?}"
        );
        let actual = &reply.body["Errors"];
        assert_eq!(
            actual,
            &json!([]),
            "case {case:?}: expected no refused member, got {actual:?}"
        );

        // The answer states the membership, not the request: the type and the inviter it
        // reports for the batch are the ones the memberships it wrote now carry.
        let batch_memberships = &reply.body["BatchChannelMemberships"];
        let actual = (
            batch_memberships["Type"].as_str().unwrap_or_default(),
            batch_memberships["InvitedBy"]["Arn"]
                .as_str()
                .unwrap_or_default(),
        );
        assert_eq!(
            actual,
            (requested_type, row.second_bearer),
            "case {case:?}: expected the answer to report the type and inviter the batch \
             wrote, got {actual:?} ({batch_memberships:?})"
        );

        // The membership the channel already held is the ONE record this add re-stated: the
        // type and the inviter the call named, read back through the per-membership read.
        let after = membership(&emulator, &channel_arn, &held, case).await;
        let actual = (
            after["Type"].as_str().unwrap_or_default(),
            after["InvitedBy"]["Arn"].as_str().unwrap_or_default(),
        );
        assert_eq!(
            actual,
            (requested_type, row.second_bearer),
            "case {case:?}: expected the held membership to state this add's type and \
             inviter, got {actual:?} ({after:?})"
        );
        // What belongs to the member rather than to the add: the instant the membership was
        // created, which no later add moves. The membership carries both timestamps to begin
        // with, so comparing them cannot be satisfied by two absent values.
        for field in ["CreatedTimestamp", "LastUpdatedTimestamp"] {
            assert!(
                before[field].is_number() && after[field].is_number(),
                "case {case:?}: expected the held membership to carry {field}, got {:?} then \
                 {:?}",
                before,
                after
            );
        }
        assert_eq!(
            after["CreatedTimestamp"], before["CreatedTimestamp"],
            "case {case:?}: expected CreatedTimestamp unchanged at {:?}, got {:?}",
            before["CreatedTimestamp"], after["CreatedTimestamp"]
        );
        // And what belongs to the ADD: the membership was last written by this call, so its
        // last-update moved off the instant seeded above.
        let (updated, seeded_instant) = (
            after["LastUpdatedTimestamp"].as_f64().unwrap_or_default(),
            // The wire carries the stamp as epoch SECONDS with a fractional part, which is how
            // the service renders the milliseconds it stores.
            SEEDED_LAST_UPDATE_MILLIS as f64 / 1000.0,
        );
        assert!(
            updated > seeded_instant,
            "case {case:?}: expected the add to move the membership's last update off \
             {seeded_instant}, got {updated}"
        );

        // ONE membership per member: the held member has exactly one entry, in the view of
        // the type this add stated, and none in the other view — whichever type it was
        // written with before.
        let other_type = if requested_type == "DEFAULT" {
            "HIDDEN"
        } else {
            "DEFAULT"
        };
        let stated = listed_members(&emulator, &channel_arn, requested_type, case).await;
        let actual = stated.iter().filter(|member| **member == held).count();
        assert_eq!(
            actual, 1,
            "case {case:?}: expected exactly one {requested_type} entry for {held:?}, got \
             {actual} in {stated:?}"
        );
        let listed = listed_members(&emulator, &channel_arn, other_type, case).await;
        let actual = listed.iter().filter(|member| **member == held).count();
        assert_eq!(
            actual, 0,
            "case {case:?}: expected no {other_type} entry for {held:?}, got {actual} in \
             {listed:?}"
        );

        // The call still did its other work: every member the channel did not hold is a
        // member now, under the type the call asked for.
        for added in members.iter().filter(|member| **member != held) {
            assert!(
                stated.contains(added),
                "case {case:?}: expected {added:?} in the {requested_type} view, got {stated:?}"
            );
        }
    }
}

/// RULE: the SINGLE-member add states the membership the same way, because both adds reach
/// the one membership write: a member the channel already holds keeps its one membership and
/// that membership carries the `Type` and the inviter the accepted add named, so the type
/// view that lists the member is the one this add asked for and the other view lists it not
/// at all.
///
/// The rows span every pair of `ChannelMembershipType` the model declares
/// (`smithy_query(query="shape", shape="ChannelMembershipType")`: `DEFAULT`, `HIDDEN`) — the
/// type the channel already held crossed with the type the second add asks for — and both
/// writers of the earlier membership (the single-member add, a batch).
#[tokio::test]
async fn the_single_member_add_states_the_membership_of_a_member_the_channel_already_holds() {
    let emulator = Emulator::new();

    // Every ordered pair of the two modelled types, so a row that re-states the type the
    // membership already carried is tested beside one that changes it.
    let rows = [
        ("DEFAULT then HIDDEN", "DEFAULT", "HIDDEN", false),
        ("HIDDEN then DEFAULT", "HIDDEN", "DEFAULT", false),
        ("DEFAULT then DEFAULT", "DEFAULT", "DEFAULT", true),
        ("HIDDEN then HIDDEN", "HIDDEN", "HIDDEN", true),
    ];

    for (index, (case, existing_type, requested_type, seeded_by_batch)) in rows.iter().enumerate()
    {
        let channel_arn = emulator
            .channel(
                &format!("restate-{index}"),
                &format!("restate-token-{index}"),
                "RESTRICTED",
                "PRIVATE",
            )
            .await;
        let held = rejoining_member(500 + index);
        let seeded = if *seeded_by_batch {
            batch(
                &emulator,
                CREATOR,
                &channel_arn,
                std::slice::from_ref(&held),
                Some(existing_type),
            )
            .await
        } else {
            add_member(&emulator, CREATOR, &channel_arn, &held, existing_type).await
        };
        assert_eq!(
            seeded.status,
            if *seeded_by_batch { 200 } else { 201 },
            "case {case:?}: seeding the membership the channel holds must succeed, got {} {:?}",
            seeded.status,
            seeded.body
        );
        let before = membership(&emulator, &channel_arn, &held, case).await;
        // Placed in the past, so the assertion that this add moved the stamp cannot pass
        // against a write that left it alone.
        seed_membership_last_update(&emulator, case, &channel_arn, &held);

        let again = add_member(&emulator, CREATOR, &channel_arn, &held, requested_type).await;
        assert_eq!(
            again.status, 201,
            "case {case:?}: CreateChannelMembership for a member the channel holds must \
             answer 201, got {} {:?}",
            again.status, again.body
        );

        let after = membership(&emulator, &channel_arn, &held, case).await;
        let actual = after["Type"].as_str().unwrap_or_default();
        assert_eq!(
            actual, *requested_type,
            "case {case:?}: expected the membership to state {requested_type}, got {actual:?} \
             ({after:?})"
        );
        assert_eq!(
            after["CreatedTimestamp"], before["CreatedTimestamp"],
            "case {case:?}: expected CreatedTimestamp unchanged at {:?}, got {:?}",
            before["CreatedTimestamp"], after["CreatedTimestamp"]
        );
        let updated = after["LastUpdatedTimestamp"].as_f64().unwrap_or_default();
        let seeded_instant = SEEDED_LAST_UPDATE_MILLIS as f64 / 1000.0;
        assert!(
            updated > seeded_instant,
            "case {case:?}: expected the add to move the membership's last update off \
             {seeded_instant}, got {updated}"
        );

        // One entry, in the view of the type the add stated and in no other.
        let other_type = if *requested_type == "DEFAULT" {
            "HIDDEN"
        } else {
            "DEFAULT"
        };
        let listed = listed_members(&emulator, &channel_arn, requested_type, case).await;
        let actual = listed.iter().filter(|member| **member == held).count();
        assert_eq!(
            actual, 1,
            "case {case:?}: expected exactly one {requested_type} entry for {held:?}, got \
             {actual} in {listed:?}"
        );
        let listed = listed_members(&emulator, &channel_arn, other_type, case).await;
        let actual = listed.iter().filter(|member| **member == held).count();
        assert_eq!(
            actual, 0,
            "case {case:?}: expected no {other_type} entry for {held:?}, got {actual} in \
             {listed:?}"
        );
    }
}
