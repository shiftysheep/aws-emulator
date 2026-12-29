// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation change set says about a change to an
//! `AWS::CertificateManager::AcmeEndpoint`, and what EXECUTING that plan does to the endpoint
//! Certificate Manager holds.
//!
//! RULE: **a property the resource type fixes when the resource is made is reported with
//! `Target.RequiresRecreation` `Always`, which makes the `Modify` carry `Replacement` `True`,
//! and executing that plan creates a NEW physical resource rather than changing the one the
//! stack has — so a create the owning service REFUSES fails the resource with that service's
//! own refusal quoted in its reason, rolls the stack back, and leaves the resource that was
//! there serving under the identifier it already had; every other property is reported `Never`
//! with `Replacement` `False` and reaches the resource in place.** Which properties a type
//! fixes at create time is published per type by its resource provider, and is not a function
//! of the owning service's call surface: this type fixes its `AuthorizationBehavior` and the
//! `CertificateTags` it stamps issued certificates with, even though Certificate Manager's own
//! `UpdateAcmeEndpoint` publishes a member for the first of them
//! (`smithy_query(operation="UpdateAcmeEndpoint")`); its `Contact` and its
//! `CertificateAuthority` are the two that travel to that call.
//!
//! Two services have to agree for any of it to hold — CloudFormation plans the change and
//! carries it out, and Certificate Manager is the only side that can say which endpoint really
//! exists, what configuration it carries and whether a create was refused — so the suite lives
//! here rather than in either crate, over ONE engine exactly as `core/router/src/lib.rs` mounts
//! them.
//!
//! The rows span what the rule generalises over: which property the revision edits (both of
//! the type's create-only ones and both of its updatable ones), and what the execution of a
//! planned replacement meets (a value the owning service accepts, which really replaces the
//! endpoint, and one it refuses, which rolls the stack back).
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for the CONDITION it is
//! waiting on.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML readers are written ONCE in this crate, and so is
// Certificate Manager's `awsJson1_1` wire caller.
use crate::elbv2_certificate_in_use_by_acm::acm;
use crate::query_wire::{blocks_of, elements, members_of};
// ...and the router these two services are mounted on, together with CloudFormation's own
// awsQuery caller and the wait a stack operation is polled with
// (`tests/all/cloudformation_acm_acme_estate.rs`): every copy of a caller carries another copy of
// the router's whole dispatch future into the one test binary this crate links.
use crate::cloudformation_acm_acme_estate::{build_router, cloudformation, settled_stack};

/// The Region every request here is signed for — the one the sibling suite's Certificate
/// Manager caller signs for, since that caller is this crate's one writer of that wire.
const REGION: &str = "us-west-2";

/// How long a poll loop waits for a change set's creation or a stack operation to settle.
/// Generous: what a case asserts is the CONDITION it waits for, never the time it took, so a
/// loaded host cannot fail one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The logical id every template below declares the endpoint under.
const ENDPOINT: &str = "Endpoint";

/// The one value `AcmeAuthorizationBehavior` admits
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#AcmeAuthorizationBehavior")`), which
/// is what every stack here is created with.
const AUTHORIZATION_BEHAVIOR: &str = "PRE_APPROVED";

/// A value OUTSIDE that enum, which is what the refused replacement's create carries.
const UNMODELLED_BEHAVIOR: &str = "ALL_AUTHORIZED";

/// The contact requirement every stack is created with, and the other value `AcmeContact`
/// admits (`smithy_query(query="shape", shape="com.amazonaws.acm#AcmeContact")`: REQUIRED |
/// NOT_REQUIRED).
const CONTACT: &str = "NOT_REQUIRED";
const OTHER_CONTACT: &str = "REQUIRED";

/// The key algorithm the declared certificate authority allows, and another the enum admits
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#PublicKeyAlgorithm")`: RSA_2048 |
/// EC_prime256v1 | EC_secp384r1).
const KEY_ALGORITHM: &str = "RSA_2048";
const OTHER_KEY_ALGORITHM: &str = "EC_prime256v1";

/// The value of the certificate tag every stack is created with, and the one an edit swaps in.
const CERTIFICATE_TAG_VALUE: &str = "the issuing endpoint";
const OTHER_CERTIFICATE_TAG_VALUE: &str = "the replacing endpoint";

/// The statuses a plan and a stack operation settle in, as the wire spells them.
const CHANGE_SET_CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const STACK_CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const STACK_UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const STACK_UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";

/// The status `CreateAcmeEndpoint` stores, which is what a settled endpoint reports.
const ENDPOINT_ACTIVE: &str = "ACTIVE";

/// The revision every row starts from: one ACME endpoint, declared with each property the type
/// publishes that `CreateAcmeEndpoint` carries a member for.
fn base_template() -> Value {
    json!({
        "Resources": {
            ENDPOINT: {
                "Type": "AWS::CertificateManager::AcmeEndpoint",
                "Properties": {
                    "AuthorizationBehavior": AUTHORIZATION_BEHAVIOR,
                    "Contact": CONTACT,
                    "CertificateAuthority": {
                        "PublicCertificateAuthority": {
                            "AllowedKeyAlgorithms": [KEY_ALGORITHM],
                        },
                    },
                    "CertificateTags": [
                        { "Key": "issued-through", "Value": CERTIFICATE_TAG_VALUE },
                    ],
                },
            },
        },
    })
}

/// The base revision with one property stated differently — which is how a row spells "the same
/// revision, with this edit".
fn edited_template(property: &str, value: Value) -> String {
    let mut template = base_template();
    template["Resources"][ENDPOINT]["Properties"][property] = value;
    template.to_string()
}

/// One planned change as `DescribeChangeSet` carries it, flattened to the fields a client
/// reviewing a plan reads.
#[derive(Debug, PartialEq, Eq)]
struct PlannedChange {
    action: String,
    logical_resource_id: String,
    replacement: Option<String>,
    /// The `(Target.Name, Target.RequiresRecreation)` pairs of the plan's `Details`, for the
    /// `Properties` targets — the per-property verdict the rule is about.
    property_targets: Vec<(String, String)>,
}

/// Every change a `DescribeChangeSet` answer reports, in logical-id order.
fn planned_changes(described: &str) -> Vec<PlannedChange> {
    let mut changes: Vec<PlannedChange> = blocks_of(described, "ResourceChange")
        .into_iter()
        .map(|change| PlannedChange {
            action: elements(change, "Action").into_iter().next().unwrap_or_default(),
            logical_resource_id: elements(change, "LogicalResourceId")
                .into_iter()
                .next()
                .unwrap_or_default(),
            replacement: elements(change, "Replacement").into_iter().next(),
            property_targets: blocks_of(change, "Details")
                .first()
                .map(|details| {
                    members_of(details)
                        .into_iter()
                        .filter_map(|detail| {
                            let attribute =
                                elements(detail, "Attribute").into_iter().next()?;
                            if attribute != "Properties" {
                                return None;
                            }
                            Some((
                                elements(detail, "Name").into_iter().next()?,
                                elements(detail, "RequiresRecreation")
                                    .into_iter()
                                    .next()?,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect();
    changes.sort_by(|left, right| left.logical_resource_id.cmp(&right.logical_resource_id));
    changes
}

/// Poll `DescribeChangeSet` the way a client's waiter does, and answer the ANSWER the plan
/// settled with.
async fn settled_change_set(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    change_set: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(
            router,
            REGION,
            "DescribeChangeSet",
            &[("ChangeSetName", change_set), ("StackName", stack)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {status} with {body}"
        );
        let reported = elements(&body, "Status").into_iter().next().unwrap_or_default();
        if reported == CHANGE_SET_CREATE_COMPLETE || reported == "FAILED" {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the change set {change_set:?} to settle, last saw \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `StackStatus` of a settled answer.
fn stack_status(settled: &str) -> String {
    elements(settled, "StackStatus")
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Create the stack `stack` from the base revision and wait for it to settle `CREATE_COMPLETE`.
async fn create_the_stack(router: &MultiServiceRouter, case: &str, stack: &str) {
    let template = base_template().to_string();
    let (status, body) = cloudformation(
        router,
        REGION,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} with {body}"
    );
    let settled = settled_stack(router, case, REGION, stack).await;
    assert_eq!(
        stack_status(&settled),
        STACK_CREATE_COMPLETE,
        "case {case:?}: the stack the plan is for must be created, got {settled}"
    );
}

/// Plan `template` over `stack` as an UPDATE change set and answer the described plan, once its
/// creation has settled.
async fn planned(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    change_set: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        REGION,
        "CreateChangeSet",
        &[
            ("StackName", stack),
            ("ChangeSetName", change_set),
            ("ChangeSetType", "UPDATE"),
            ("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateChangeSet must answer 200, got {status} with {body}"
    );
    let described = settled_change_set(router, case, stack, change_set).await;
    let reported = elements(&described, "Status")
        .into_iter()
        .next()
        .unwrap_or_default();
    assert_eq!(
        reported, CHANGE_SET_CREATE_COMPLETE,
        "case {case:?}: the plan must be offered for execution, got {described}"
    );
    described
}

/// Execute a change set and answer the stack's settled answer.
async fn executed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    change_set: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        REGION,
        "ExecuteChangeSet",
        &[("ChangeSetName", change_set), ("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ExecuteChangeSet must answer 200, got {status} with {body}"
    );
    settled_stack(router, case, REGION, stack).await
}

/// One stack resource as `DescribeStackResources` reports it: the physical resource the stack
/// publishes for the logical id, its status and the reason it carries.
async fn stack_resource(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> (String, String, String) {
    let (status, body) =
        cloudformation(router, REGION, "DescribeStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {status} with {body}"
    );
    let reported = members_of(&body)
        .into_iter()
        .find(|member| {
            elements(member, "LogicalResourceId")
                .into_iter()
                .next()
                .as_deref()
                == Some(logical_id)
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: no resource {logical_id:?} in {body}")
        });
    (
        elements(reported, "PhysicalResourceId")
            .into_iter()
            .next()
            .unwrap_or_default(),
        elements(reported, "ResourceStatus")
            .into_iter()
            .next()
            .unwrap_or_default(),
        elements(reported, "ResourceStatusReason")
            .into_iter()
            .next()
            .unwrap_or_default(),
    )
}

/// The endpoint record Certificate Manager holds for `arn`, or `None` where it holds none —
/// the only side that can say whether the endpoint the stack published really exists.
///
/// `None` is only ever the modelled `ResourceNotFoundException`: any other refusal is this
/// suite's own fault rather than the answer "there is no such endpoint", so it fails the case.
async fn held_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Option<Value> {
    let (status, parsed) = acm(
        router,
        "DescribeAcmeEndpoint",
        &json!({ "AcmeEndpointArn": arn }),
    )
    .await;
    if status == 200 {
        return Some(parsed["AcmeEndpoint"].clone());
    }
    let refusal = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        refusal.ends_with("ResourceNotFoundException"),
        "case {case:?}: DescribeAcmeEndpoint({arn}) must answer the endpoint or the modelled \
         ResourceNotFoundException, got {status} with {parsed}"
    );
    None
}

/// One row of the plan table: the property the revision states differently, the value it states
/// for it, and what the plan must say about the endpoint.
struct PlanCase {
    case: &'static str,
    stack: &'static str,
    property: &'static str,
    value: Value,
    replacement: &'static str,
    requires_recreation: &'static str,
}

fn plan_cases() -> Vec<PlanCase> {
    vec![
        // The recorded case: a property this type fixes when the endpoint is made, even though
        // the owning service's own update call publishes a member for it.
        PlanCase {
            case: "the authorization behavior, which the type fixes at create time",
            stack: "acme-plan-authorization-behavior",
            property: "AuthorizationBehavior",
            value: json!(UNMODELLED_BEHAVIOR),
            replacement: "True",
            requires_recreation: "Always",
        },
        // The type's OTHER create-only property, stated with a value the owning service
        // accepts.
        PlanCase {
            case: "the certificate tags, the type's other create-only property",
            stack: "acme-plan-certificate-tags",
            property: "CertificateTags",
            value: json!([{ "Key": "issued-through", "Value": OTHER_CERTIFICATE_TAG_VALUE }]),
            replacement: "True",
            requires_recreation: "Always",
        },
        // ...and the two that travel to `UpdateAcmeEndpoint`.
        PlanCase {
            case: "the contact requirement, which the update call applies in place",
            stack: "acme-plan-contact",
            property: "Contact",
            value: json!(OTHER_CONTACT),
            replacement: "False",
            requires_recreation: "Never",
        },
        PlanCase {
            case: "the certificate authority, which the update call applies in place",
            stack: "acme-plan-certificate-authority",
            property: "CertificateAuthority",
            value: json!({
                "PublicCertificateAuthority": { "AllowedKeyAlgorithms": [OTHER_KEY_ALGORITHM] },
            }),
            replacement: "False",
            requires_recreation: "Never",
        },
    ]
}

#[tokio::test]
async fn a_change_set_reports_what_each_changed_property_does_to_an_acme_endpoint() {
    let router = build_router();
    for row in plan_cases() {
        let case = row.case;
        create_the_stack(&router, case, row.stack).await;
        let described = planned(
            &router,
            case,
            row.stack,
            "acme-plan",
            &edited_template(row.property, row.value.clone()),
        )
        .await;
        let reported = planned_changes(&described);
        assert_eq!(
            reported,
            vec![PlannedChange {
                action: "Modify".to_string(),
                logical_resource_id: ENDPOINT.to_string(),
                replacement: Some(row.replacement.to_string()),
                property_targets: vec![(
                    row.property.to_string(),
                    row.requires_recreation.to_string(),
                )],
            }],
            "case {case:?}: expected the edit of {:?} to be planned {} / {}, got {described}",
            row.property,
            row.replacement,
            row.requires_recreation,
        );
    }
}

/// What EXECUTING a planned recreation does — the half of the rule no plan can show: the
/// endpoint is really replaced in the service that owns it.
#[tokio::test]
async fn executing_a_planned_recreation_replaces_the_endpoint() {
    let case = "a create-only property restated with a value the owning service accepts";
    let stack = "acme-execute-replacement";
    let router = build_router();
    create_the_stack(&router, case, stack).await;
    let (original, status, _) = stack_resource(&router, case, stack, ENDPOINT).await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {case:?}: the endpoint must be created, got {status}"
    );
    assert!(
        held_endpoint(&router, case, &original).await.is_some(),
        "case {case:?}: the endpoint the stack published ({original}) must exist in the \
         owning service"
    );

    let template = edited_template(
        "CertificateTags",
        json!([{ "Key": "issued-through", "Value": OTHER_CERTIFICATE_TAG_VALUE }]),
    );
    planned(&router, case, stack, "acme-recreate", &template).await;
    let settled = executed(&router, case, stack, "acme-recreate").await;
    assert_eq!(
        stack_status(&settled),
        STACK_UPDATE_COMPLETE,
        "case {case:?}: the executed replacement must complete, got {settled}"
    );

    let (replacement, status, reason) = stack_resource(&router, case, stack, ENDPOINT).await;
    assert_eq!(
        status, "UPDATE_COMPLETE",
        "case {case:?}: the replaced endpoint must be reported updated, got {status} {reason}"
    );
    assert_ne!(
        replacement, original,
        "case {case:?}: a recreation must publish a NEW physical resource, got {replacement}"
    );
    let held = held_endpoint(&router, case, &replacement)
        .await
        .unwrap_or_else(|| {
            panic!("case {case:?}: the replacement {replacement} must exist in the owning service")
        });
    // Read back through `DescribeAcmeEndpoint`, which serializes each certificate tag in
    // its wire form: the AWS JSON shape discriminator naming the structure, beside the
    // `Key` and `Value` the type's property carried.
    assert_eq!(
        held["CertificateTags"],
        json!([{
            "__type": "Tag",
            "Key": "issued-through",
            "Value": OTHER_CERTIFICATE_TAG_VALUE,
        }]),
        "case {case:?}: the replacement must carry the restated certificate tags, got {held}"
    );
    assert!(
        held_endpoint(&router, case, &original).await.is_none(),
        "case {case:?}: the endpoint the replacement superseded ({original}) must be gone"
    );
}

#[tokio::test]
async fn a_refused_recreation_rolls_back_and_leaves_the_endpoint_as_it_was() {
    let case = "an authorization behavior the owning service refuses";
    let stack = "acme-refused-replacement";
    let router = build_router();
    create_the_stack(&router, case, stack).await;
    let (original, _, _) = stack_resource(&router, case, stack, ENDPOINT).await;
    let before = held_endpoint(&router, case, &original)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the created endpoint {original} must exist"));

    let template = edited_template("AuthorizationBehavior", json!(UNMODELLED_BEHAVIOR));
    planned(&router, case, stack, "acme-refused", &template).await;
    let settled = executed(&router, case, stack, "acme-refused").await;
    assert_eq!(
        stack_status(&settled),
        STACK_UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: a replacement the owning service refuses must roll the stack back, got \
         {settled}"
    );

    // The resource's own reason quotes the refusal the owning service answered the create with:
    // the call that was refused, its status and that service's error code, under the class the
    // provider filed the refusal in.
    let (published, _, reason) = stack_resource(&router, case, stack, ENDPOINT).await;
    for fragment in [
        "Resource handler returned message:",
        // The create's own sentence, which names the value it refused...
        UNMODELLED_BEHAVIOR,
        // ...the SDK's diagnostic of the call it was refused on...
        "Operation: CreateAcmeEndpoint",
        "Status Code: 400",
        "Error Code: ValidationException",
        // ...and the class CloudFormation files a refused REQUEST under.
        "HandlerErrorCode: InvalidRequest",
    ] {
        assert!(
            reason.contains(fragment),
            "case {case:?}: the failed resource's reason must carry {fragment:?}, got {reason:?}"
        );
    }

    // ...and the endpoint that was there is untouched: the same identifier, still serving, with
    // the configuration and the published address it already had.
    assert_eq!(
        published, original,
        "case {case:?}: the rolled-back stack must publish the endpoint it already had, got \
         {published}"
    );
    let after = held_endpoint(&router, case, &original)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the endpoint {original} must still exist"));
    assert_eq!(
        (
            after["Status"].as_str(),
            after["AuthorizationBehavior"].as_str(),
            after["Contact"].as_str(),
            after["EndpointUrl"].as_str(),
        ),
        (
            Some(ENDPOINT_ACTIVE),
            Some(AUTHORIZATION_BEHAVIOR),
            Some(CONTACT),
            before["EndpointUrl"].as_str(),
        ),
        "case {case:?}: the endpoint must be as it was, got {after} against {before}"
    );
}
