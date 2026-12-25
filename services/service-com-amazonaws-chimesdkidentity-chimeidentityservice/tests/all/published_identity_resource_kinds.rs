// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES about the resource KINDS it owns, as the family member serving
//! a tagging call reads it.
//!
//! The RULE pinned here: the member that owns a resource kind publishes, from the create that
//! mints one, that resource's ARN as a LIVE resource of its kind in the family's shared
//! ARN-keyed directory, together with the way it words the refusal for an ARN of that kind
//! naming none of the resources it holds. The family's three generic tagging routes
//! (`GET /tags?arn=…`, `POST /tags?operation=tag-resource`,
//! `POST /tags?operation=untag-resource`) are bound by five of its members and served by
//! whichever member a request reached, and that member cannot read this service's store: the
//! publication is the only record that tells it an ARN of one of these kinds names nothing —
//! so without it, an ARN this service refuses is taken at its word by a sibling and a resource
//! nothing ever created is reported as a live, untagged one. One ARN has to earn ONE verdict
//! whichever member serves the call.
//!
//! The assertions are made on both sides of that one verdict for the same ARN: the directory
//! record a SIBLING reads, and the answer this service's own three tagging routes give over
//! HTTP.
//!
//! The table spans what the rule generalises over: which of this service's three kinds the ARN
//! names (the `AppInstance`, the `AppInstanceUser` and the `AppInstanceBot` under it), how it
//! fails to name a live one (an id nothing ever minted, a live resource's id under another
//! Region or account, the other id separator, a kind segment carrying no id), and the kinds
//! this service does NOT own — a sibling member's child under the same app instance and a path
//! deeper than any resource of the family — which stay taken at their word because publishing
//! one member's kind may not answer for another's.

use serde_json::{json, Value};
use service_common::chime_tags::{ChimeTagDirectory, WithdrawnClass};

use crate::app_instance_bots::bot;
use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The `Code` this service answers a tagging call naming an ARN it holds no resource under
/// with, which a client branches on.
pub(crate) const NOT_FOUND_CODE: &str = "NotFound";

/// The sentence that refusal carries for `resource_arn`, which NAMES the resource the call
/// addressed — so what the publication speaks for is a refusal per ARN, not one sentence.
/// `pub(crate)` so the suite beside this one that pins the MOUNT-time half of the same
/// publication reads this one sentence rather than carrying a copy of it.
pub(crate) fn absent_resource_message(resource_arn: &str) -> String {
    format!("resource {resource_arn} does not exist")
}

/// What a SIBLING member serving a tagging call reads out of the family's shared directory
/// for one ARN: the OWNER's class, `Code` and sentence, or `None` when no owner says the ARN
/// names nothing.
pub(crate) type PublishedRefusal = Option<(WithdrawnClass, String, String)>;

/// What a SIBLING member serving a tagging call for `resource_arn` reads out of the family's
/// shared directory: the owner's refusal, or `None` when no owner says the ARN names nothing.
pub(crate) fn published_refusal(emulator: &Emulator, resource_arn: &str) -> PublishedRefusal {
    emulator
        .engine()
        .state::<ChimeTagDirectory>()
        .lock()
        .withdrawn_refusal(resource_arn)
        .map(|withdrawal| (withdrawal.class, withdrawal.code, withdrawal.message))
}

/// What each of this service's own three tagging routes answers for `resource_arn`, as
/// `(route, status, body)`.
async fn tagging_routes(emulator: &Emulator, resource_arn: &str) -> Vec<(&'static str, u16, Value)> {
    let routes: Vec<(&'static str, &'static str, String, Option<Value>)> = vec![
        (
            "ListTagsForResource",
            "GET",
            format!("/tags?arn={}", uri_encode(resource_arn)),
            None,
        ),
        (
            "TagResource",
            "POST",
            "/tags?operation=tag-resource".to_string(),
            Some(json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        ),
        (
            "UntagResource",
            "POST",
            "/tags?operation=untag-resource".to_string(),
            Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
        ),
    ];
    let mut answers = Vec::with_capacity(routes.len());
    for (route, method, path, body) in routes {
        let (status, parsed) = emulator.call(method, &path, body).await;
        answers.push((route, status, parsed));
    }
    answers
}

/// Assert that `resource_arn` earns this service's refusal on BOTH sides of the one verdict:
/// the record a sibling reads from the shared directory, and this service's own tagging
/// routes.
pub(crate) async fn assert_refused_everywhere(emulator: &Emulator, case: &str, resource_arn: &str) {
    let expected = absent_resource_message(resource_arn);
    assert_eq!(
        published_refusal(emulator, resource_arn),
        Some((
            WithdrawnClass::InvalidRequest,
            NOT_FOUND_CODE.to_string(),
            expected.clone(),
        )),
        "case {case:?} ({resource_arn}): a sibling serving the tagging call reads no refusal \
         for an ARN of a kind this service owns that names none of its resources, so it would \
         report a resource nothing holds as a live, untagged one; got {:?}",
        published_refusal(emulator, resource_arn)
    );
    for (route, status, body) in tagging_routes(emulator, resource_arn).await {
        assert_eq!(
            (status, body["Code"].as_str(), body["Message"].as_str()),
            (400, Some(NOT_FOUND_CODE), Some(expected.as_str())),
            "case {case:?} ({route} on {resource_arn}): expected this service's own refusal to \
             be the one it published, got {status} {body:?}"
        );
    }
}

/// Assert that `resource_arn` names a resource no owner contradicts: the directory carries no
/// refusal for it, and this service serves every tagging route for it.
pub(crate) async fn assert_served_and_unrefused(
    emulator: &Emulator,
    case: &str,
    resource_arn: &str,
) {
    assert_eq!(
        published_refusal(emulator, resource_arn),
        None,
        "case {case:?} ({resource_arn}): expected no owner to refuse an ARN that names a live \
         resource, got {:?}",
        published_refusal(emulator, resource_arn)
    );
    for (route, status, body) in tagging_routes(emulator, resource_arn).await {
        assert!(
            status < 300,
            "case {case:?} ({route} on {resource_arn}): expected it served, got {status} {body:?}"
        );
    }
}

#[tokio::test]
async fn an_arn_of_a_kind_this_service_owns_that_names_nothing_earns_its_refusal_from_the_directory()
{
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("published-kinds", "tok-published-kinds")
        .await;
    let user = emulator
        .user(&instance, "alice", "tok-published-kinds-u")
        .await;
    let held_bot = bot(&emulator, &instance, "tok-published-kinds-b", "greeter").await;

    // The live resources' OWN ARNs are published as live, so neither a sibling nor this
    // service refuses them: every refusal below is about the ARN and not about the kind being
    // published at all.
    for (case, arn) in [
        ("the live app instance", instance.as_str()),
        ("the live AppInstanceUser", user.as_str()),
        ("the live AppInstanceBot", held_bot.as_str()),
    ] {
        assert_served_and_unrefused(&emulator, case, arn).await;
    }

    // The app-instance ARN space this emulator mints in: the live instance's ARN without its
    // id segment, so a row can spell another id, another Region and another account in it.
    let (space, minted_id) = instance
        .rsplit_once('/')
        .expect("an app instance ARN carries its id under the app-instance type");
    let family = space
        .strip_suffix("app-instance")
        .expect("the app-instance resource type ends the space prefix");

    for (case, absent) in [
        (
            "an app instance id nothing ever minted",
            format!("{space}/00000000-0000-4000-8000-000000000000"),
        ),
        (
            "the live app instance's id under another Region",
            format!("arn:aws:chime:ap-northeast-1:000000000000:app-instance/{minted_id}"),
        ),
        (
            "the live app instance's id under another account",
            format!("arn:aws:chime:us-east-1:111122223333:app-instance/{minted_id}"),
        ),
        (
            "the live app instance's id after the colon separator",
            format!("{space}:{minted_id}"),
        ),
        (
            "the app-instance type with no id segment at all",
            space.to_string(),
        ),
        (
            "a user of the live app instance that nothing minted",
            format!("{instance}/user/bob"),
        ),
        (
            "the user segment of the live app instance with no id",
            format!("{instance}/user"),
        ),
        (
            "a bot of the live app instance that nothing minted",
            format!("{instance}/bot/00000000-0000-4000-8000-000000000000"),
        ),
        (
            "a user under an app instance that never existed",
            format!("{space}/00000000-0000-4000-8000-000000000000/user/alice"),
        ),
    ] {
        assert_refused_everywhere(&emulator, case, &absent).await;
    }

    // Publishing THIS service's kinds answers for those kinds only: a sibling member's child
    // hangs off the same app instance under a segment of its own, and a path deeper than any
    // resource of the family is of a kind nobody publishes — so neither reads as a resource
    // this service says is absent, and the member that owns one answers for it.
    for (case, other) in [
        (
            "a sibling member's channel under the live app instance",
            format!("{instance}/channel/c1"),
        ),
        (
            "a sibling member's channel flow under the live app instance",
            format!("{instance}/channel-flow/f1"),
        ),
        (
            "another family member's resource type",
            format!("{family}meeting/m1"),
        ),
        (
            "a path deeper than a live AppInstanceUser",
            format!("{user}/endpoint/e1"),
        ),
    ] {
        assert_eq!(
            published_refusal(&emulator, &other),
            None,
            "case {case:?} ({other}): expected a kind this service does not own to carry no \
             refusal of this service's, got {:?}",
            published_refusal(&emulator, &other)
        );
    }

    // And the two halves of the publication agree: a resource that DID exist earns the same one
    // verdict once it is deleted, because the delete withdraws its ARN and releases it from the
    // live set its create published it in.
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-users/{}", uri_encode(&user)),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "expected DeleteAppInstanceUser to answer 204, got {status} {body:?}"
    );
    assert_refused_everywhere(&emulator, "a user that was deleted", &user).await;
}
