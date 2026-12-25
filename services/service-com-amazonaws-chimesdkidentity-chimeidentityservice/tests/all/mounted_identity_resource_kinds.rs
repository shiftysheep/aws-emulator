// SPDX-License-Identifier: CC0-1.0

//! What this service states about the resource KINDS it mints as it is MOUNTED — the half of
//! the owner-side protocol of the Amazon Chime family's shared, ARN-keyed tag directory that a
//! create cannot state.
//!
//! The RULE pinned here: which resource kinds a family member mints is a fact about the MEMBER
//! and not about what a caller has done with it, so the member states its kinds in the family's
//! shared directory as it is mounted, together with the refusal it serves for an ARN of such a
//! kind it holds no resource under. The family's three generic tagging routes
//! (`GET /tags?arn=…`, `POST /tags?operation=tag-resource`,
//! `POST /tags?operation=untag-resource`) are bound identically by five of its members and
//! served by whichever member a request addressed, and that member cannot read this service's
//! store: the statement of a kind is the only record that lets it answer an ARN of that kind
//! before any resource of it exists. Without it a client that created nothing — and a client
//! that created a resource of one kind but none of another — has an ARN nothing was ever
//! created at reported back by a sibling as a live, untagged resource, while this service's own
//! endpoint refuses the very same ARN.
//!
//! So an ARN of one of this service's kinds earns ONE verdict from the FIRST call onwards,
//! whichever member serves it, and that verdict does not depend on whether a create has
//! happened. The assertions are made on both sides of it for the same ARN, exactly as the
//! create-time half's suite makes them ([`crate::published_identity_resource_kinds`], whose
//! helpers these cases read rather than carrying a copy): the record a SIBLING reads out of the
//! shared directory, and the answer this service's own three tagging routes give over HTTP.
//!
//! The rows span what the rule generalises over: which of this service's three kinds the ARN
//! names (the `AppInstance` and the `AppInstanceUser` and `AppInstanceBot` under it), how it
//! fails to name a live resource (an id nothing ever minted, another Region, another account,
//! another partition, the other id separator, a kind segment carrying no id), whether any
//! resource of that kind — or of a sibling kind of the same service — exists yet, and the kinds
//! this service does NOT mint, which stay taken at their word because stating one member's
//! kinds may not answer for another's.

use crate::app_instance_bots::bot;
use crate::app_instance_lifecycle::Emulator;
use crate::published_identity_resource_kinds::{
    absent_resource_message, assert_refused_everywhere, assert_served_and_unrefused,
    published_refusal, PublishedRefusal, NOT_FOUND_CODE,
};
use service_common::chime_tags::WithdrawnClass;

/// The app-instance ARN space this emulator mints in, as a never-created ARN is spelled in it:
/// the partition, the `chime` ARN namespace, the Region and the account the emulator's own
/// minted ARNs carry.
const SPACE: &str = "arn:aws:chime:us-west-2:000000000000:app-instance";

/// An app instance id in the form a create mints, which no create in these cases ever ran.
const ABSENT_INSTANCE_ID: &str = "11111111-2222-4333-8444-555555555555";

/// One ARN of a kind this service mints that names none of its resources, and the case that
/// says how it fails to.
fn absent_arns_of_every_kind() -> Vec<(&'static str, String)> {
    vec![
        // The `AppInstance` kind itself.
        (
            "an app instance id nothing ever minted",
            format!("{SPACE}/{ABSENT_INSTANCE_ID}"),
        ),
        (
            "an app instance id under another Region",
            format!("arn:aws:chime:ap-northeast-1:000000000000:app-instance/{ABSENT_INSTANCE_ID}"),
        ),
        (
            "an app instance id under another account",
            format!("arn:aws:chime:us-west-2:111122223333:app-instance/{ABSENT_INSTANCE_ID}"),
        ),
        (
            "an app instance id under another partition",
            format!("arn:aws-cn:chime:cn-north-1:000000000000:app-instance/{ABSENT_INSTANCE_ID}"),
        ),
        (
            "an app instance id after the colon separator",
            format!("{SPACE}:{ABSENT_INSTANCE_ID}"),
        ),
        (
            "the app-instance type with no id segment at all",
            SPACE.to_string(),
        ),
        // The `AppInstanceUser` kind under it.
        (
            "a user of an app instance nothing ever minted",
            format!("{SPACE}/{ABSENT_INSTANCE_ID}/user/alice"),
        ),
        (
            "the user segment with no id",
            format!("{SPACE}/{ABSENT_INSTANCE_ID}/user"),
        ),
        // The `AppInstanceBot` kind under it.
        (
            "a bot of an app instance nothing ever minted",
            format!("{SPACE}/{ABSENT_INSTANCE_ID}/bot/{ABSENT_INSTANCE_ID}"),
        ),
        (
            "the bot segment with no id",
            format!("{SPACE}/{ABSENT_INSTANCE_ID}/bot"),
        ),
    ]
}

/// The kinds this service does NOT mint, as ARNs spelled under the same app instance and in
/// the same family: a sibling member's children of an app instance, another member's resource
/// type, and a path deeper than any resource of this service.
fn arns_of_kinds_this_service_does_not_mint(instance_space: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "a sibling member's channel under an app instance",
            format!("{instance_space}/channel/c1"),
        ),
        (
            "a sibling member's channel flow under an app instance",
            format!("{instance_space}/channel-flow/f1"),
        ),
        (
            "another family member's resource type",
            "arn:aws:chime:us-west-2:000000000000:meeting/m1".to_string(),
        ),
        (
            "a path deeper than an AppInstanceUser",
            format!("{instance_space}/user/alice/endpoint/e1"),
        ),
    ]
}

/// RULE: before anything at all is created, an ARN of EVERY kind this service mints already
/// earns this service's own refusal from the shared directory a sibling reads and from this
/// service's own routes — the kinds are stated as the service is mounted, not by the first
/// create — while an ARN of a kind this service does not mint stays taken at its word.
#[tokio::test]
async fn an_arn_of_every_kind_this_service_mints_is_refused_before_anything_is_created() {
    let emulator = Emulator::new();

    for (case, absent) in absent_arns_of_every_kind() {
        assert_refused_everywhere(&emulator, case, &absent).await;
    }

    for (case, other) in
        arns_of_kinds_this_service_does_not_mint(&format!("{SPACE}/{ABSENT_INSTANCE_ID}"))
    {
        assert_eq!(
            published_refusal(&emulator, &other),
            None,
            "case {case:?} ({other}): expected a kind this service does not mint to carry no \
             refusal of this service's, got {:?}",
            published_refusal(&emulator, &other)
        );
    }
}

/// RULE (the same one, per KIND): each kind is stated on its own, so an emulator that holds a
/// resource of one kind answers for an absent ARN of the others too — and the verdict an absent
/// ARN earns does not change when a create of its own kind finally runs.
#[tokio::test]
async fn every_kind_answers_for_its_absent_arns_whatever_has_been_created() {
    let emulator = Emulator::new();

    // The verdict each absent ARN earns with NOTHING created, read off the record a sibling
    // serving the tagging call reads.
    let before: Vec<(&'static str, String, PublishedRefusal)> = absent_arns_of_every_kind()
        .into_iter()
        .map(|(case, arn)| {
            let refusal = published_refusal(&emulator, &arn);
            (case, arn, refusal)
        })
        .collect();

    // One `AppInstance` and nothing else: no user and no bot of it exists.
    let instance = emulator
        .app_instance("mounted-kinds", "tok-mounted-kinds")
        .await;
    assert_served_and_unrefused(&emulator, "the live app instance", &instance).await;

    // The kinds an instance OWNS are stated per kind, so an identity nothing registered is
    // refused under a live instance just as it is under one that never existed.
    for (case, absent) in [
        (
            "a user of the live app instance that nothing registered",
            format!("{instance}/user/nobody"),
        ),
        (
            "a bot of the live app instance that nothing registered",
            format!("{instance}/bot/nobody"),
        ),
    ] {
        assert_refused_everywhere(&emulator, case, &absent).await;
    }

    // A create of one kind states nothing new about the kinds: every ARN above earns the very
    // same verdict it earned before anything existed.
    for (case, arn, refusal) in &before {
        assert_eq!(
            published_refusal(&emulator, arn),
            refusal.clone(),
            "case {case:?} ({arn}): expected the verdict an absent ARN earns not to depend on \
             whether a create has run, got {:?} after the create and {refusal:?} before it",
            published_refusal(&emulator, arn)
        );
        assert_eq!(
            refusal.clone(),
            Some((
                WithdrawnClass::InvalidRequest,
                NOT_FOUND_CODE.to_string(),
                absent_resource_message(arn),
            )),
            "case {case:?} ({arn}): expected this service's own refusal to be the one it \
             published before any create, got {refusal:?}"
        );
    }

    // And the other two kinds go on answering once a resource of each exists: the statement is
    // about the kind, the live set is about the ARN.
    let user = emulator
        .user(&instance, "alice", "tok-mounted-kinds-u")
        .await;
    let held_bot = bot(&emulator, &instance, "tok-mounted-kinds-b", "greeter").await;
    for (case, live) in [
        ("the live AppInstanceUser", user.as_str()),
        ("the live AppInstanceBot", held_bot.as_str()),
    ] {
        assert_served_and_unrefused(&emulator, case, live).await;
    }
    for (case, absent) in [
        (
            "another user of the instance that holds one",
            format!("{instance}/user/bob"),
        ),
        (
            "another bot of the instance that holds one",
            format!("{instance}/bot/{ABSENT_INSTANCE_ID}"),
        ),
    ] {
        assert_refused_everywhere(&emulator, case, &absent).await;
    }
}
