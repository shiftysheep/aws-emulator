// SPDX-License-Identifier: CC0-1.0

//! The destination probe a `PutSubscriptionFilter` makes runs on an UPDATE of a filter the log
//! group already holds, end to end on the router this target assembles for the fan-out
//! ([`crate::subscription_fan_out::Emulator::with_iam`]: CloudWatch Logs beside Kinesis, IAM and
//! CloudWatch on one engine), so the policy set read is the one IAM holds and the stream the record
//! is written to is the one Kinesis holds.
//!
//! RULE: every put validates the wiring it configures by writing one test record to the destination
//! under the role the configuration names, judged against the documents in FORCE AT THAT PUT, and a
//! put whose write nothing in force allows is refused with `InvalidParameterException` at HTTP 400
//! and stores nothing at all — so a filter the group already holds keeps the configuration its last
//! served put gave it, and the destination receives no record for the refused one.
//!
//! The rows differ along what the rule generalises over, how the grant that served the first put
//! stopped being in force: replaced by a document covering another action of the destination's own
//! service, replaced by one that denies the write outright, and deleted so the role's policy set is
//! empty again. Each row's refusal carries the answer the destination's service gave the write — the
//! explicit deny where a statement said no, and IAM's default deny wherever the role's
//! identity-based policies cover the write nowhere, whether it still states some or holds none at
//! all. Each row then has
//! the grant restored, which serves the identical put and applies the update, so the reading taken
//! before the refusal is not a reading that could never move.
//!
//! The wordings and the delivery action are
//! `crate::subscription_filter_delivery_test_sentence`'s, which grades WHICH configurations the
//! rule serves and refuses on a filter the group does not yet hold; this suite grades what a refused
//! put leaves behind when the group holds one already.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::statement;
use crate::delivery_role_trust_spellings::trust;
use crate::harness::error_code;
use crate::subscription_filter_delivery_test_sentence::{
    authorization_message, no_identity_policy_allows, role_arn, DELIVERY_ACTION, EXPLICIT_DENY,
    INVALID_PARAMETER, SERVICE_PRINCIPAL,
};
use crate::subscription_fan_out::{stream_arn, Emulator, LOGS_TARGET_PREFIX};

/// The filter every row configures, by the same name throughout: "If you are updating an existing
/// filter, you must specify the correct name in filterName" (`PutSubscriptionFilter$filterName`),
/// so a second put under it is an update of the one the group holds.
const FILTER: &str = "to-the-stream";

/// The pattern the first, served put configures, and the one every later put carries — the member
/// an applied update is read back by.
const FIRST_PATTERN: &str = "";
const UPDATED_PATTERN: &str = "ERROR";

/// The name of the inline document the row's grant lives in, so replacing it is one call and the
/// policy set is what the row says it is.
const GRANT_DOCUMENT: &str = "delivery";

/// An action of the destination's own service OTHER than the write a delivery makes: a document
/// granting it is in force and still covers the write nowhere. Source: the Kinesis model's own
/// operation name under that service's IAM namespace.
const UNRELATED_ACTION: &str = "kinesis:DescribeStream";

/// How the row's role stops allowing the write once the first put has been served, and the reason
/// clause the destination's service then closes its authorization answer with.
enum Revocation {
    /// The grant document is REPLACED by one covering another action of that service, so the set in
    /// force covers the write nowhere: IAM's default deny.
    ReplacedByAnotherAction,
    /// It is replaced by one that DENIES the write, which refuses it whatever else is in force.
    ReplacedByADeny,
    /// It is DELETED, leaving the policy set empty — a set holding no policy that allows the write,
    /// which is IAM's default deny just as a document covering it nowhere is.
    Deleted,
}

/// One row: what the role varies, named in every assertion it makes.
struct Row {
    case: &'static str,
    /// The row's own suffix, from which its stream, role and log group are named.
    name: &'static str,
    revocation: Revocation,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the grant replaced by a document covering another action on the stream",
            name: "another-action",
            revocation: Revocation::ReplacedByAnotherAction,
        },
        Row {
            case: "the grant replaced by a document denying the write outright",
            name: "denied",
            revocation: Revocation::ReplacedByADeny,
        },
        Row {
            case: "the grant deleted, leaving the role's policy set empty",
            name: "deleted",
            revocation: Revocation::Deleted,
        },
    ]
}

/// The whole message the row's refusal carries.
fn expected_message(row: &Row, role: &str, stream: &str) -> String {
    match row.revocation {
        Revocation::ReplacedByAnotherAction => {
            authorization_message(role, stream, &no_identity_policy_allows())
        }
        Revocation::ReplacedByADeny => authorization_message(role, stream, EXPLICIT_DENY),
        Revocation::Deleted => authorization_message(role, stream, &no_identity_policy_allows()),
    }
}

/// RULE: the probe is made by EVERY put against what is in force at that put, and a put nothing
/// allows the write for stores nothing — so an update refused this way leaves the filter the group
/// already holds exactly as its last served put configured it, and writes no record to the
/// destination; restoring the grant serves the identical put and applies the update.
#[tokio::test]
async fn a_refused_update_leaves_the_stored_filter_and_the_destination_untouched() {
    let aws = Emulator::with_iam();
    let table = rows();

    // Every stream is created up front, so the status each one is owed is owed to all of them at
    // once rather than one span after another; each is then waited for where it is used.
    for row in &table {
        aws.create_stream(row.case, &stream_name(row.name)).await;
    }

    for row in &table {
        let case = row.case;
        let stream = stream_name(row.name);
        let role = role_name(row.name);
        let group = group_name(row.name);
        aws.await_active_stream(case, &stream).await;

        // The role: trusted by this service, so it can be taken on at all, and holding exactly one
        // document — the grant that lets the delivery write to the row's own destination stream.
        aws.iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(
                        "Allow",
                        "sts:AssumeRole",
                        &format!("\"{SERVICE_PRINCIPAL}\""),
                        "",
                    ),
                ),
            ],
        )
        .await;
        grant(&aws, case, &role, "Allow", DELIVERY_ACTION, &stream).await;
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;

        // The first put, which the grant in force serves: the group holds the filter afterwards and
        // the destination holds the one record the probe wrote.
        aws.logs(
            case,
            "PutSubscriptionFilter",
            &put_body(&group, FIRST_PATTERN, &stream, &role),
        )
        .await;
        let configured = sole_filter(&aws, case, &group).await;
        assert_eq!(
            configured["filterPattern"].as_str(),
            Some(FIRST_PATTERN),
            "case {case:?}: the served put configures the pattern it carried, got {configured}"
        );
        let checks = aws.health_checks(case, &stream).await;
        assert_eq!(
            checks.len(),
            1,
            "case {case:?}: the served put writes one record to the destination, got {checks:?}"
        );

        // The grant stops being in force, the way the row names.
        match row.revocation {
            Revocation::ReplacedByAnotherAction => {
                grant(&aws, case, &role, "Allow", UNRELATED_ACTION, &stream).await;
            }
            Revocation::ReplacedByADeny => {
                grant(&aws, case, &role, "Deny", DELIVERY_ACTION, &stream).await;
            }
            Revocation::Deleted => {
                aws.iam(
                    case,
                    "DeleteRolePolicy",
                    &[
                        ("RoleName", role.clone()),
                        ("PolicyName", GRANT_DOCUMENT.to_string()),
                    ],
                )
                .await;
            }
        }

        // The identical put, carrying a changed pattern, is now refused with the answer that judged
        // the write — the destination service's authorization answer where a document in force did,
        // and this service's own fixed text where the role states no permissions at all.
        let expected = expected_message(row, &role, &stream);
        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &put_body(&group, UPDATED_PATTERN, &stream, &role),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                answered["message"].as_str().unwrap_or_default(),
            ),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected 400 ({INVALID_PARAMETER}, {expected:?}), got {status} \
             {answered}"
        );
        // Nothing of the refused put is stored: the filter the group holds is the one the served
        // put configured, member for member, so neither its pattern nor anything else moved.
        let after = sole_filter(&aws, case, &group).await;
        assert_eq!(
            after, configured,
            "case {case:?}: a refused update leaves the stored filter as it was, got {after}"
        );
        // And nothing of it reached the destination: the probe's record is the only one the stream
        // holds, as the service that owns the stream reports it.
        let after_checks = aws.health_checks(case, &stream).await;
        assert_eq!(
            after_checks.len(),
            1,
            "case {case:?}: a refused update writes no record to the destination, got \
             {after_checks:?}"
        );

        // The grant comes back and the identical put is served again, which is what makes the
        // reading above a reading that CAN move: the update is applied and the destination takes a
        // second record.
        grant(&aws, case, &role, "Allow", DELIVERY_ACTION, &stream).await;
        aws.logs(
            case,
            "PutSubscriptionFilter",
            &put_body(&group, UPDATED_PATTERN, &stream, &role),
        )
        .await;
        let updated = sole_filter(&aws, case, &group).await;
        assert_eq!(
            updated["filterPattern"].as_str(),
            Some(UPDATED_PATTERN),
            "case {case:?}: the served update applies the pattern it carried, got {updated}"
        );
        let served_checks = aws.health_checks(case, &stream).await;
        assert_eq!(
            served_checks.len(),
            2,
            "case {case:?}: the served update writes a record of its own, got {served_checks:?}"
        );
    }
}

/// The put every step of a row makes: the same group, filter, destination and role, differing only
/// in the pattern it configures.
fn put_body(group: &str, pattern: &str, stream: &str, role: &str) -> Value {
    json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": pattern,
        "destinationArn": stream_arn(stream),
        "roleArn": role_arn(role),
    })
}

/// Put the role's one inline document, stating `effect` for `action` on the row's destination
/// stream. Written under the same name every time, so what is in force afterwards is this document
/// and nothing else.
async fn grant(aws: &Emulator, case: &str, role: &str, effect: &str, action: &str, stream: &str) {
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", GRANT_DOCUMENT.to_string()),
            ("PolicyDocument", statement(effect, action, &stream_arn(stream))),
        ],
    )
    .await;
}

/// The one subscription filter the group holds, as the service reports it.
async fn sole_filter(aws: &Emulator, case: &str, group: &str) -> Value {
    let page = aws
        .logs(
            case,
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": group}),
        )
        .await;
    let filters = page["subscriptionFilters"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeSubscriptionFilters reports a list, got {page}")
        });
    assert_eq!(
        filters.len(),
        1,
        "case {case:?}: the group holds the one filter every put here names, got {filters:?}"
    );
    filters[0].clone()
}

/// The name of the row's destination stream.
fn stream_name(name: &str) -> String {
    format!("update-probe-{name}")
}

/// The name of the row's delivery role.
fn role_name(name: &str) -> String {
    format!("CWLtoKinesis-update-{name}")
}

/// The name of the log group the row's filter is configured on.
fn group_name(name: &str) -> String {
    format!("/aws/emulator/update-probe-{name}")
}
