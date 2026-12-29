// SPDX-License-Identifier: CC0-1.0

//! One subscription, whichever separator its ARN writes between the resource type and the
//! id.
//!
//! RULE: an ARN's resource field writes the resource type and the resource id with either
//! separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — so two spellings of one
//! subscription's ARN carry the same six fields, the same resource type and the same id and
//! therefore name ONE subscription. It is the reading the syntax gate admits a
//! `SubscriptionArn` on, so it is the reading every operation that RESOLVES one answers by:
//! a subscription this service holds is reported, changed, cancelled and removed under
//! either spelling, and the `clientToken` of a change addressed in one spelling stands for
//! the same request when the retry writes the other. The fold is about the separator and
//! nothing else — an ARN differing in a field a resource is actually named by (the id, the
//! account, the region, the partition, the resource type) still names another subscription,
//! absent from this account.
//!
//! The rows differ along what the rule generalises over: which operation resolves the
//! subscription (every implemented one that takes a `SubscriptionArn`, reporting and
//! mutating, including the two that need a subject of their own), which spelling the call
//! addresses it with, and which ARN field an absent subscription differs in.
//!
//! The HTTP harness, the body builders and the resource-ARN forms are the sibling suites',
//! and the table of ARN-taking operations is `subscription_refusal_surface`'s, so this suite
//! adds no second copy of any of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::SUBSCRIPTION_RESOURCE_TYPE;

use super::subscription_lifecycle::{create_body_naming, distribution, hosted_zone, web_acl};
use super::subscription_refusal_surface::{
    call_with_arn_under, ARN_OPERATIONS, SUBJECT_BOUND_ARN_OPERATIONS,
};
use super::subscription_wire_form::{call, create, router, Answer, CLOUDFRONT_FAMILY};

/// The account every emulated ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// `arn` with the OTHER separator between the resource type and the id: the service mints
/// `…:subscription:<id>`, so this is the `…:subscription/<id>` spelling of the same name.
fn respelt(arn: &str) -> String {
    let respelt = arn.replacen(
        &format!("{SUBSCRIPTION_RESOURCE_TYPE}:"),
        &format!("{SUBSCRIPTION_RESOURCE_TYPE}/"),
        1,
    );
    assert_ne!(
        respelt, arn,
        "the minted ARN {arn} must carry the resource separator this suite respells"
    );
    respelt
}

/// Which spelling a call addresses the subscription with.
#[derive(Clone, Copy)]
struct Spelling {
    label: &'static str,
    address: fn(&str) -> String,
}

/// Both spellings of one subscription ARN: the one the service minted, and the one the
/// caller may write it in instead.
const SPELLINGS: &[Spelling] = &[
    Spelling {
        label: "the minted ':' separator",
        address: |arn| arn.to_string(),
    },
    Spelling {
        label: "the '/' separator",
        address: respelt,
    },
];

/// The resources a subject of this suite covers: the pair the CloudFront family requires,
/// plus one optional resource the removal rows take off. Fixed, so two subjects created in
/// routers of their own are the same subscription in everything but the per-run parts of
/// their name.
fn subject_resources() -> Vec<String> {
    vec![
        distribution("E1SEPARATOR"),
        web_acl("aclseparator"),
        hosted_zone("Z1SEPARATOR"),
    ]
}

/// Create the subject every row shares, answering its ARN and the tag that names its
/// current version.
async fn subject(router: &MultiServiceRouter, approval: Option<&str>, case: &str) -> (String, String) {
    let created = create(
        router,
        create_body_naming(CLOUDFRONT_FAMILY, "PRO", &subject_resources(), approval),
    )
    .await;
    (created.string("arn"), created.require_etag(case))
}

/// The parts of an answer two routers must agree on: the status and the members the stored
/// record decides, leaving out the parts one RUN mints — the ARN itself, the instants, and
/// the reported `status` of a transition the clock is still owed, none of which two
/// subscriptions created at two instants share.
fn comparable(answer: &Answer) -> Value {
    json!({
        "httpStatus": answer.status,
        "planFamily": answer.body.get("planFamily"),
        "planTier": answer.body.get("planTier"),
        "usageLevel": answer.body.get("usageLevel"),
        "resourceArns": answer.body.get("resourceArns"),
        "scheduledChangeType": answer.body.pointer("/scheduledChange/changeType"),
    })
}

/// Assert `answer` reports the subscription `arn` names, whatever spelling the call used.
fn assert_reached(answer: &Answer, arn: &str, case: &str) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the call must reach the subscription, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code, None,
        "case {case:?}: a reached subscription is no refusal, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.opt_string("arn").as_deref(),
        Some(arn),
        "case {case:?}: the answer must report the subscription's own name, got {:?}",
        answer.body
    );
}

/// Every operation that resolves a subscription by ARN reaches the stored record under
/// either spelling, and answers the same thing either way.
#[tokio::test]
async fn every_operation_resolves_a_subscription_in_either_separator() {
    for operation in ARN_OPERATIONS {
        // Keyed by spelling: the two calls must answer the same thing.
        let mut answers: Vec<(&str, Value)> = Vec::new();
        for spelling in SPELLINGS {
            let case = format!("{}/{}", operation.name, spelling.label);
            // A router of its own per row: the subjects of two rows cover the same
            // resources, so they are independent accounts rather than one.
            let router = router();
            let (arn, etag) = subject(&router, operation.approval, &case).await;
            let address = (spelling.address)(&arn);

            let answered = call_with_arn_under(
                &router,
                operation,
                &address,
                operation.if_match.map(|_| etag.as_str()),
            )
            .await;
            assert_reached(&answered, &arn, &case);

            // The ROUND TRIP: the reader reports what the call left behind, and it does so
            // for the subscription the create minted.
            let fetched = call(&router, "GetSubscription", json!({"arn": address}), None).await;
            assert_reached(&fetched, &arn, &case);
            answers.push((spelling.label, comparable(&answered)));
        }

        let [(first, left), (second, right)] = &answers[..] else {
            panic!("case {:?}: both spellings must have been called", operation.name);
        };
        assert_eq!(
            left, right,
            "case {:?}: {first} and {second} must answer the same subscription, got {left:?} \
             against {right:?}",
            operation.name
        );
    }
}

/// The two operations that need a subject of their own — a pending change to cancel, a
/// removable resource to drop — resolve the subscription the same way.
#[tokio::test]
async fn the_subject_bound_operations_resolve_in_either_separator() {
    for operation in SUBJECT_BOUND_ARN_OPERATIONS {
        let mut answers: Vec<(&str, Value)> = Vec::new();
        for spelling in SPELLINGS {
            let case = format!("{}/{}", operation.name, spelling.label);
            let router = router();
            let (arn, etag) = subject(&router, operation.approval, &case).await;
            let address = (spelling.address)(&arn);

            // The subject each operation needs: a scheduled change for the one that cancels
            // one, and nothing further for the one that takes a resource off, which the
            // created set already carries.
            let etag = if operation.name == "CancelSubscriptionChange" {
                let scheduled = call(
                    &router,
                    "CancelSubscription",
                    json!({"arn": arn}),
                    Some(&etag),
                )
                .await;
                assert_reached(&scheduled, &arn, &case);
                assert_eq!(
                    scheduled.body["scheduledChange"]["changeType"],
                    json!("CANCELLATION"),
                    "case {case:?}: the subject must carry a pending change, got {:?}",
                    scheduled.body
                );
                scheduled.require_etag(&case)
            } else {
                etag
            };

            let answered =
                call_with_arn_under(&router, operation, &address, Some(etag.as_str())).await;
            assert_reached(&answered, &arn, &case);
            answers.push((spelling.label, comparable(&answered)));
        }

        let [(first, left), (second, right)] = &answers[..] else {
            panic!("case {:?}: both spellings must have been called", operation.name);
        };
        assert_eq!(
            left, right,
            "case {:?}: {first} and {second} must answer the same subscription, got {left:?} \
             against {right:?}",
            operation.name
        );
    }
}

/// A change addressed in one spelling and retried in the other is the SAME request: the
/// `clientToken` it carries answers it with what the first call produced, rather than
/// weighing it again against a record that call has already moved.
#[tokio::test]
async fn a_retry_in_the_other_separator_is_the_same_request() {
    let router = router();
    let case = "a cancellation retried in the other spelling";
    let (arn, etag) = subject(&router, Some("IMMEDIATE"), case).await;

    let body = json!({"arn": arn, "clientToken": "separator-retry-1"});
    let first = call(&router, "CancelSubscription", body, Some(&etag)).await;
    assert_reached(&first, &arn, case);

    // The same request, the ARN written the other way: the token stands for this request, so
    // the recorded answer is what it earns — not the stale-tag refusal a second weighing
    // would produce.
    let retried = call(
        &router,
        "CancelSubscription",
        json!({"arn": respelt(&arn), "clientToken": "separator-retry-1"}),
        Some(&etag),
    )
    .await;
    assert_reached(&retried, &arn, case);
    assert_eq!(
        comparable(&retried),
        comparable(&first),
        "case {case:?}: a retry must be answered with the first answer, got {:?}",
        retried.body
    );
    assert_eq!(
        retried.require_etag(case),
        first.require_etag(case),
        "case {case:?}: a retry writes nothing, so the version it reports is unchanged"
    );
}

/// The fold is about the separator alone: a `/`-spelled ARN differing in any field a
/// resource is named by is still a subscription this account does not hold, on the reporting
/// path and on a mutating one.
#[tokio::test]
async fn the_other_separator_does_not_fold_the_remaining_fields() {
    let router = router();
    let case = "the fields beside the separator";
    let (arn, etag) = subject(&router, Some("IMMEDIATE"), case).await;
    let id = arn
        .rsplit(':')
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: {arn} carries a subscription id"))
        .to_string();

    // (case, an ARN written with the '/' separator that names no subscription here)
    let absent: Vec<(&str, String)> = vec![
        (
            "another id",
            format!("arn:aws:pricingplanmanager::{ACCOUNT}:{SUBSCRIPTION_RESOURCE_TYPE}/sub_absent"),
        ),
        (
            "the stored id under another account",
            format!(
                "arn:aws:pricingplanmanager::111111111111:{SUBSCRIPTION_RESOURCE_TYPE}/{id}"
            ),
        ),
        (
            "the stored id in a populated region",
            format!(
                "arn:aws:pricingplanmanager:us-west-2:{ACCOUNT}:{SUBSCRIPTION_RESOURCE_TYPE}/{id}"
            ),
        ),
        (
            "the stored id in another partition",
            format!(
                "arn:aws-us-gov:pricingplanmanager::{ACCOUNT}:{SUBSCRIPTION_RESOURCE_TYPE}/{id}"
            ),
        ),
    ];

    for (label, address) in &absent {
        for operation in ARN_OPERATIONS {
            let case = format!("{}/{label}", operation.name);
            let refused = call_with_arn_under(
                &router,
                operation,
                address,
                operation.if_match.map(|_| etag.as_str()),
            )
            .await;
            assert_eq!(
                refused.status, 404,
                "case {case:?}: {address} names no subscription of this account, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?}: unexpected error code for {:?}",
                refused.body
            );
            assert_eq!(
                refused.message(&case),
                format!(
                    "Subscription not found: {address}. Verify the ARN is correct and the \
                     subscription exists in your account."
                ),
                "case {case:?}: unexpected message for {:?}",
                refused.body
            );
        }
    }

    // ...and the subscription itself is untouched by any of those calls: it still reports
    // the version the create handed out.
    let fetched = call(&router, "GetSubscription", json!({"arn": respelt(&arn)}), None).await;
    assert_reached(&fetched, &arn, case);
    assert_eq!(
        fetched.require_etag(case),
        etag,
        "case {case:?}: a refused call must not move the stored version"
    );
}
