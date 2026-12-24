// SPDX-License-Identifier: CC0-1.0

//! The REPLACEMENT an update must ATTEMPT, end to end over the awsQuery wire with IAM Access
//! Analyzer mounted beside CloudFormation.
//!
//! RULE under test: **an update that requires replacing a resource creates the new physical
//! resource, and CloudFormation decides nothing about the identity that create will carry — so
//! where the identity the replacement would be created under is one the resource it replaces
//! still holds, the create is MADE and the service that arbitrates that namespace is what
//! refuses it.** The resource then reports its own `UPDATE_IN_PROGRESS` and `UPDATE_FAILED`
//! pair, the failure carrying the provider's answer in the envelope CloudFormation quotes one
//! in — the message in quotes, the token of the resource request, and the `HandlerErrorCode`
//! class the provider filed it under, which for an identity already held is `AlreadyExists` —
//! and the rollback then reports the resource back the way it was and the replacement it was
//! creating disposed of. Nothing of the resource in force is touched by any of it.
//!
//! The one update CloudFormation refuses AHEAD of the deployment is the one whose replacement
//! would have to be created under the very identifier the live resource is known by — a
//! resource whose physical id IS the name its template states — which is the refusal
//! `custom_named_replacement.rs` pins; a resource identified by an ARN, or by any other value
//! the name is only embedded in, is not in that position and its replacement is attempted.
//!
//! The rows differ along what the rule generalises over: whether the identity the replacement
//! needs is TAKEN by the resource it replaces (the kind of a named analyzer changed, which no
//! call of that service restates), FREE because the same update renames the resource, or MOVED
//! because the update re-points a child resource at another parent — and, with them, which
//! resource of that service the declaration is and which property makes the replacement
//! necessary.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::access_analyzer_resource_types::{access_analyzer, get_analyzer};
use crate::harness::{
    call, create_stack, member, router, settled_stack_status, stack_event_reasons, xml_blocks,
    xml_text, REGION,
};
use crate::stack_lifecycle::form_encode;

/// The two resource types the rows declare.
const ANALYZER: &str = "AWS::AccessAnalyzer::Analyzer";
const ARCHIVE_RULE: &str = "AWS::AccessAnalyzer::ArchiveRule";

/// The logical id every row acts on.
const LOGICAL_ID: &str = "Pinned";

/// The kinds of analyzer the rows declare. "You can create only one analyzer per account per
/// Region" counts over analyzers of ONE kind, so a row that replaces an `ACCOUNT` analyzer with
/// an `ACCOUNT_UNUSED_ACCESS` one under another name asks for a resource the account can hold
/// beside it (`smithy_query(query="operation", operation="CreateAnalyzer",
/// model_path="services/service-com-amazonaws-accessanalyzer-accessanalyzer/smithy-model/\
/// com-amazonaws-accessanalyzer-accessanalyzer.json")`).
const ACCOUNT: &str = "ACCOUNT";
const ACCOUNT_UNUSED_ACCESS: &str = "ACCOUNT_UNUSED_ACCESS";

/// The envelope CloudFormation quotes a resource provider's answer in: the opener, and the two
/// fixed parts of the suffix that carry the request token and the class.
const ENVELOPE_OPENS: &str = "Resource handler returned message: \"";
const TOKEN_OPENS: &str = "\" (RequestToken: ";
const CLASS_OPENS: &str = ", HandlerErrorCode: ";

/// The `HandlerErrorCode` class a provider files an identity its owning service already holds
/// under, which is what a client branches on to see a name to change rather than a conflict that
/// clears on its own.
const ALREADY_EXISTS: &str = "AlreadyExists";

/// What a row expects of the update.
#[derive(Debug, PartialEq, Eq)]
enum Expected {
    /// The replacement is attempted and the owning service refuses the identity it would be
    /// created under: the resource fails with the provider's already-exists answer and the
    /// stack rolls back.
    RefusedByTheOwningService,
    /// The replacement has an identity of its own, so it is carried out.
    CarriedOut,
}

/// One row: the template the stack is created from, the one the update submits, and what the
/// update comes to.
struct Row {
    case: &'static str,
    stack: &'static str,
    created: fn() -> String,
    updated: fn() -> String,
    expected: Expected,
}

/// A template declaring one analyzer under `name`, of `kind`.
fn analyzer_template(name: &str, kind: &str) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": ANALYZER,
                "Properties": {
                    "AnalyzerName": name,
                    "Type": kind,
                    "Tags": [{"Key": "sim2real-note", "Value": "one"}],
                },
            },
        },
        "Outputs": {"AnalyzerRef": {"Value": {"Ref": LOGICAL_ID}}},
    })
    .to_string()
}

/// A template declaring two analyzers — one of each kind, which one account and Region may hold
/// together — and one archive rule on the analyzer `on` names.
fn rule_template(on: &str) -> String {
    json!({
        "Resources": {
            "First": {
                "Type": ANALYZER,
                "Properties": {"AnalyzerName": "cfn-aa-replace-first", "Type": ACCOUNT},
            },
            "Second": {
                "Type": ANALYZER,
                "Properties": {
                    "AnalyzerName": "cfn-aa-replace-second",
                    "Type": ACCOUNT_UNUSED_ACCESS,
                },
            },
            LOGICAL_ID: {
                "Type": ARCHIVE_RULE,
                "Properties": {
                    "AnalyzerName": on,
                    "RuleName": "ArchiveFindings",
                    "Filter": [{"Property": "isPublic", "Eq": ["false"]}],
                },
            },
        },
    })
    .to_string()
}

/// The name the analyzer of the first two rows is created under, and the name the renaming row
/// moves it to.
const PINNED_NAME: &str = "cfn-aa-replace-pinned";
const RENAMED_NAME: &str = "cfn-aa-replace-renamed";

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The reported case: the kind of an analyzer the template NAMES, changed. No call
            // of that service restates an analyzer's kind, so the update replaces the resource
            // — under the one name the declaration leaves it, which the analyzer that exists
            // still holds.
            case: "a named analyzer whose kind the update changes",
            stack: "cfn-aa-replace-pinned-kind",
            created: || analyzer_template(PINNED_NAME, ACCOUNT),
            updated: || analyzer_template(PINNED_NAME, ACCOUNT_UNUSED_ACCESS),
            expected: Expected::RefusedByTheOwningService,
        },
        Row {
            // The same change with the resource RENAMED: the replacement has a name — and so an
            // ARN — of its own, so the create is one that service carries out.
            case: "a named analyzer the same update renames",
            stack: "cfn-aa-replace-renamed-kind",
            created: || analyzer_template(PINNED_NAME, ACCOUNT),
            updated: || analyzer_template(RENAMED_NAME, ACCOUNT_UNUSED_ACCESS),
            expected: Expected::CarriedOut,
        },
        Row {
            // A CHILD resource re-pointed at another parent: an archive rule belongs to the
            // analyzer it was created on, so the move replaces the rule — and the replacement
            // is created under that other analyzer, where its own identity is free.
            case: "an archive rule the update moves to another analyzer",
            stack: "cfn-aa-replace-moved-rule",
            created: || rule_template("cfn-aa-replace-first"),
            updated: || rule_template("cfn-aa-replace-second"),
            expected: Expected::CarriedOut,
        },
    ]
}

/// `UpdateStack` with a template body, asserted to be ACCEPTED: the verdict is reached on the
/// stack's own timeline, so a refused update is answered 200 all the same.
async fn update_stack(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) {
    let (code, answered) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {code} {answered}"
    );
}

/// Every `(ResourceStatus, ResourceStatusReason)` the stack's events carry for `logical_id`
/// SINCE THE UPDATE BEGAN, oldest first: `DescribeStackEvents` reports them newest first, and
/// what precedes the resource's `CREATE_COMPLETE` is its creation.
async fn rows_since_the_update(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackEvents({stack}) to answer 200, got {code} {body}"
    );
    let mut recorded: Vec<(String, String)> = xml_blocks(&body, "member")
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|entry| {
            (
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect();
    recorded.reverse();
    let created = recorded
        .iter()
        .position(|(status, _)| status == "CREATE_COMPLETE");
    match created {
        Some(at) => recorded.split_off(at + 1),
        None => recorded,
    }
}

/// The analyzer IAM Access Analyzer holds under `name`, or `None` where it holds none.
async fn analyzer_in_force(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let (code, answered) = get_analyzer(router, name).await;
    if code != 200 {
        return None;
    }
    answered.get("analyzer").cloned()
}

/// Deploy `template` as `stack` and assert the create completed.
async fn deployed(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) {
    let (code, body) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with {:?}",
        stack_event_reasons(router, REGION, stack).await
    );
}

#[tokio::test]
async fn a_replacement_under_an_identity_in_force_is_attempted_and_the_service_refuses_it() {
    for row in rows() {
        // One router per row: the account holds a single analyzer of each kind, so each row
        // deploys into a store of its own.
        let router = router();
        let case = row.case;
        deployed(&router, case, row.stack, &(row.created)()).await;

        let before = analyzer_in_force(&router, PINNED_NAME).await;
        update_stack(&router, case, row.stack, &(row.updated)()).await;
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        let recorded = rows_since_the_update(&router, case, row.stack, LOGICAL_ID).await;
        let statuses: Vec<&str> = recorded
            .iter()
            .map(|(status, _)| status.as_str())
            .collect();

        match row.expected {
            Expected::RefusedByTheOwningService => {
                assert_eq!(
                    reached, "UPDATE_ROLLBACK_COMPLETE",
                    "case {case:?}: expected the failed replacement to roll the stack back, got \
                     {reached} with rows {recorded:?}"
                );
                // The whole transition sequence the replacement went through: the resource's
                // own update opened, the create the owning service refused, and the rollback
                // reporting the resource back and the replacement disposed of.
                assert_eq!(
                    statuses,
                    vec![
                        "UPDATE_IN_PROGRESS",
                        "UPDATE_FAILED",
                        "UPDATE_COMPLETE",
                        "DELETE_COMPLETE",
                    ],
                    "case {case:?}: expected the replacement's own transitions, got {recorded:?}"
                );
                let reason = recorded
                    .iter()
                    .find(|(status, _)| status == "UPDATE_FAILED")
                    .map(|(_, reason)| reason.clone())
                    .unwrap_or_default();
                let class = handler_error_class(&reason).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the failure to carry the provider envelope, got \
                         {reason:?}"
                    )
                });
                assert_eq!(
                    class, ALREADY_EXISTS,
                    "case {case:?}: expected the identity already held to be filed under \
                     {ALREADY_EXISTS}, got {class:?} in {reason:?}"
                );
                // Nothing was asked of that service about the resource in force, so the
                // analyzer is the one the stack created: same ARN, same instant, same kind.
                let after = analyzer_in_force(&router, PINNED_NAME).await;
                assert_eq!(
                    after, before,
                    "case {case:?}: expected the analyzer in force to be untouched, got {after:?}"
                );
                let kind = after
                    .as_ref()
                    .and_then(|analyzer| analyzer.get("type"))
                    .and_then(Value::as_str);
                assert_eq!(
                    kind,
                    Some(ACCOUNT),
                    "case {case:?}: expected the analyzer to keep the kind it was created as, \
                     got {after:?}"
                );
            }
            Expected::CarriedOut => {
                assert_eq!(
                    reached, "UPDATE_COMPLETE",
                    "case {case:?}: expected the replacement to be carried out, got {reached} \
                     with rows {recorded:?}"
                );
                assert!(
                    !statuses.contains(&"UPDATE_FAILED"),
                    "case {case:?}: expected no failed transition, got {recorded:?}"
                );
            }
        }
    }
}

/// The `HandlerErrorCode` class a reason reports, or `None` where it carries no provider
/// envelope at all: the opener, the message in quotes, the token of the resource request, and
/// the class.
fn handler_error_class(reason: &str) -> Option<&str> {
    let quoted = reason.strip_prefix(ENVELOPE_OPENS)?;
    let (_, after) = quoted.split_once(TOKEN_OPENS)?;
    let (token, class) = after.split_once(CLASS_OPENS)?;
    assert!(
        !token.is_empty() && token.chars().all(|at| at.is_ascii_hexdigit() || at == '-'),
        "expected the resource request's own token, got {token:?} in {reason:?}"
    );
    class.strip_suffix(')')
}

/// The replacement CARRIED OUT is the resource the stack then has: the renamed analyzer exists
/// in that service under the kind the update declared, which is what a replacement reported
/// complete has to mean.
#[tokio::test]
async fn the_replacement_that_is_carried_out_is_the_analyzer_that_service_then_holds() {
    let router = router();
    let case = "a named analyzer the update renames and re-kinds";
    let stack = "cfn-aa-replace-round-trip";

    deployed(&router, case, stack, &analyzer_template(PINNED_NAME, ACCOUNT)).await;
    update_stack(
        &router,
        case,
        stack,
        &analyzer_template(RENAMED_NAME, ACCOUNT_UNUSED_ACCESS),
    )
    .await;
    let reached = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the replacement to complete, got {reached} with {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );

    let replacement = analyzer_in_force(&router, RENAMED_NAME).await.unwrap_or_else(|| {
        panic!("case {case:?}: expected the replacement to exist in IAM Access Analyzer")
    });
    assert_eq!(
        replacement.get("type").and_then(Value::as_str),
        Some(ACCOUNT_UNUSED_ACCESS),
        "case {case:?}: expected the replacement to carry the declared kind, got {replacement}"
    );
    // ...and the stack publishes that resource's own identity, which is the ARN built around
    // the name the replacement was created under.
    let (code, body) = call(
        &router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", LOGICAL_ID),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource to answer 200, got {code} {body}"
    );
    let reported = xml_text(&body, "PhysicalResourceId").unwrap_or_default();
    assert!(
        reported.ends_with(&format!("analyzer/{RENAMED_NAME}")),
        "case {case:?}: expected the stack to report the replacement's identity, got {reported:?}"
    );
    // The call that reads the analyzer by name is the one a client makes, so the identity the
    // stack reports resolves in that service.
    let (code, answered) = access_analyzer(
        &router,
        "GET",
        &format!("/analyzer/{}", form_encode(RENAMED_NAME)),
        None,
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the replacement to be readable by name, got {code} {answered}"
    );
}
