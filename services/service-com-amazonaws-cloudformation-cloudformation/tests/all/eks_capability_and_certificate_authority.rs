// SPDX-License-Identifier: CC0-1.0

//! The two Amazon EKS types a stack declares ON a cluster beside its add-ons and node groups
//! — an `AWS::EKS::Capability` and an `AWS::EKS::CertificateAuthority` — read back through
//! AMAZON EKS's own wire, and the pre-deployment validation an `AWS::EKS::Cluster`
//! declaration is held to.
//!
//! RULE: CloudFormation deploys every resource type its resource specification publishes, and
//! the `Template format error: Unrecognized resource types: [<types>]` refusal is reserved for
//! a type that does not exist — so a template declaring a published type is accepted, its
//! resource is created through the owning service's own API, its creation is held open until
//! that service reports the resource settled, and what the stack publishes for it is what that
//! service answered.
//!
//! RULE: a declaration is validated against its resource type's schema before anything is
//! provisioned, so a member the schema states no property for and a value outside an `enum` the
//! schema states both fail the operation before any resource is created — which, for a CHANGE
//! SET, settles the plan `FAILED` with a `StatusReason` naming the validations that failed and
//! leaves it unavailable for execution.
//!
//! RULE: a property a type's schema marks create-only cannot take a new value while the
//! resource goes on existing, so a revision that restates one plans a REPLACEMENT rather than
//! a modification.
//!
//! The rows differ along what each rule generalises over: which of the two new types the
//! template declares and which KIND of capability (one that takes no configuration at all, one
//! whose configuration nests a member); which kind of member a cluster declaration carries (a
//! member no resource type publishes, one of the owning API that is not a property of the
//! type, a value outside an `enum` the schema states, and the control that carries only
//! members the schema states); and which cluster property a revision restates (a create-only
//! one and an updatable one). Every expected value is computed from what the row declares or
//! from what Amazon EKS answered.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs`
//! builds — the CloudFormation calls over its awsQuery wire, the Amazon EKS calls over that
//! service's own `restJson1` wire — so what is asserted is what a client that deploys the
//! template and then calls Amazon EKS observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::create_change_set;
use crate::eks_cluster_workload_provisioning::{eks, network_resources, subnet_refs};
use crate::harness::{
    call, create_stack, member, refusal, router, settled_stack, settled_stack_status,
    stack_event_reasons, xml_blocks, xml_text, REGION,
};
use crate::s3_staged_deploy_in_the_callers_region::change_set_once_created;
use crate::stack_lifecycle::{acknowledging_iam, output_value};

/// The two resource types under test, as a template declares them.
const CAPABILITY: &str = "AWS::EKS::Capability";
const CERTIFICATE_AUTHORITY: &str = "AWS::EKS::CertificateAuthority";

/// The `AWS::EKS::Cluster` the change-set cases are about.
const CLUSTER: &str = "AWS::EKS::Cluster";

/// The `StackStatus` a completed create reports, and the one a create a pre-deployment
/// validation refused settles at once CloudFormation has rolled it back.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `CapabilityStatus` a running capability is in, and the
/// `CertificateAuthorityDistributionStatus` an appended authority's trust has reached every
/// managed component in.
const CAPABILITY_ACTIVE: &str = "ACTIVE";
const CA_DISTRIBUTION_COMPLETE: &str = "COMPLETE";

/// The one `CapabilityDeletePropagationPolicy` Amazon EKS publishes, which is what every
/// declaration below states.
const RETAIN: &str = "RETAIN";

/// The logical ids the templates below declare their resources under.
const ROLE_ID: &str = "CapabilityRole";
const CLUSTER_ID: &str = "Cluster";
const RESOURCE_ID: &str = "Child";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's contract, and the `ChangeSetStatus` a plan it failed settles in with the
/// `ExecutionStatus` that says nothing may execute it.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";
const FAILED: &str = "FAILED";
const UNAVAILABLE: &str = "UNAVAILABLE";

/// The service principal an Amazon EKS control-plane and capability role is assumed by:
/// "this role must have a trust policy that allows the EKS service principal to assume it"
/// (`CreateCapabilityRequest$roleArn`) — for every action of the assume, since the plane
/// that runs a capability assumes the role WITH the session tags it attaches.
fn eks_trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "eks.amazonaws.com" },
            "Action": ["sts:AssumeRole", "sts:TagSession"]
        }]
    })
}

/// The host stack every row's child hangs off: the network, the role both the control plane
/// and the capabilities run as, and the cluster itself, publishing the name and the role ARN
/// the per-row stacks below name.
fn host_template() -> String {
    let mut resources = network_resources(2);
    resources.insert(
        ROLE_ID.to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": { "AssumeRolePolicyDocument": eks_trust_policy() }
        }),
    );
    resources.insert(
        CLUSTER_ID.to_string(),
        json!({
            "Type": CLUSTER,
            "Properties": {
                "RoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                "ResourcesVpcConfig": { "SubnetIds": subnet_refs(2) }
            }
        }),
    );
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {
            "ClusterName": { "Value": { "Ref": CLUSTER_ID } },
            "RoleArn": { "Value": { "Fn::GetAtt": [ROLE_ID, "Arn"] } }
        }
    })
    .to_string()
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the COMPLETED
/// stack, quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    settled_stack(case, router, REGION, stack_name).await
}

/// Deploy the host stack and answer the cluster name and the role ARN it published.
async fn deploy_host(router: &MultiServiceRouter, stack_name: &str) -> (String, String) {
    let case = "the host cluster";
    let body = deployed(router, case, stack_name, &host_template()).await;
    let cluster_name = output_value(&body, "ClusterName")
        .unwrap_or_else(|| panic!("setup: no ClusterName output in {body}"));
    let role_arn = output_value(&body, "RoleArn")
        .unwrap_or_else(|| panic!("setup: no RoleArn output in {body}"));
    (cluster_name, role_arn)
}

/// The `Configuration` a capability row declares: the document the template states, the
/// member Amazon EKS reports it back under, and the value that member must carry.
type DeclaredConfiguration = (fn() -> Value, &'static str, fn() -> Value);

/// One capability row: which kind the template declares, and what its declaration states
/// beside the cluster and the role.
struct CapabilityRow {
    case: &'static str,
    stack: &'static str,
    /// The capability's own name, which the declaration states.
    name: &'static str,
    /// The `CapabilityType` the declaration asks for — a member of that model's own enum.
    capability_type: &'static str,
    /// The `Configuration` the declaration states, if any, and the member Amazon EKS reports
    /// it back under with the value it must carry.
    configuration: Option<DeclaredConfiguration>,
    /// The tags the declaration asks for.
    tags: &'static [(&'static str, &'static str)],
}

/// Two of the three kinds of capability Amazon EKS publishes: the Kube Resource Orchestrator,
/// whose kind takes no configuration members at all, and the Amazon Web Services Controllers
/// for Kubernetes, whose `Ack` configuration nests one. (Source for the kinds and for the
/// configuration members: that service's own `CapabilityType` and `AckConfigRequest`.)
const CAPABILITY_ROWS: &[CapabilityRow] = &[
    CapabilityRow {
        case: "a KRO capability with no configuration and no tags",
        stack: "eks-capability-kro",
        name: "kro-orchestrator",
        capability_type: "KRO",
        configuration: None,
        tags: &[],
    },
    CapabilityRow {
        case: "an ACK capability whose configuration nests a member, with two tags",
        stack: "eks-capability-ack",
        name: "ack_controllers-1",
        capability_type: "ACK",
        configuration: Some((
            || json!({ "Ack": { "EnableCrossNamespace": true } }),
            "ack",
            || json!({ "enableCrossNamespace": true }),
        )),
        tags: &[("team", "platform"), ("env", "test")],
    },
];

/// The template one capability row deploys: the capability alone, on the cluster the host
/// stack created, publishing what `Ref` returns, the ARN and the status Amazon EKS reports.
fn capability_template(row: &CapabilityRow, cluster_name: &str, role_arn: &str) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert("ClusterName".to_string(), json!(cluster_name));
    properties.insert("CapabilityName".to_string(), json!(row.name));
    properties.insert("Type".to_string(), json!(row.capability_type));
    properties.insert("RoleArn".to_string(), json!(role_arn));
    properties.insert("DeletePropagationPolicy".to_string(), json!(RETAIN));
    if let Some((declared, _, _)) = row.configuration {
        properties.insert("Configuration".to_string(), declared());
    }
    if !row.tags.is_empty() {
        properties.insert(
            "Tags".to_string(),
            Value::Array(
                row.tags
                    .iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            ),
        );
    }
    json!({
        "Resources": {
            RESOURCE_ID: { "Type": CAPABILITY, "Properties": Value::Object(properties) }
        },
        "Outputs": {
            "ChildRef": { "Value": { "Ref": RESOURCE_ID } },
            "ChildArn": { "Value": { "Fn::GetAtt": [RESOURCE_ID, "Arn"] } },
            "ChildStatus": { "Value": { "Fn::GetAtt": [RESOURCE_ID, "Status"] } }
        }
    })
    .to_string()
}

/// Amazon EKS's own read of one capability of one cluster.
async fn describe_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    capability: &str,
) -> (u16, Value) {
    eks(
        router,
        "GET",
        &format!("/clusters/{cluster}/capabilities/{capability}"),
        None,
    )
    .await
}

/// The ARNs `ListCapabilities` reports for one cluster.
async fn listed_capability_arns(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let (_, body) = eks(
        router,
        "GET",
        &format!("/clusters/{cluster}/capabilities"),
        None,
    )
    .await;
    body["capabilities"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["arn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// RULE: a published resource type is provisioned through the owning service's own API, and
// what the stack publishes for it is what that service answered.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_stack_creates_the_eks_capability_its_template_declares() {
    let router = router();
    let (cluster_name, role_arn) = deploy_host(&router, "eks-capability-host").await;

    for row in CAPABILITY_ROWS {
        let case = row.case;
        let body = deployed(
            &router,
            case,
            row.stack,
            &capability_template(row, &cluster_name, &role_arn),
        )
        .await;

        // The capability is readable through the Amazon EKS API itself, independently of the
        // stack, with every value the declaration asked for.
        let (status, read) = describe_capability(&router, &cluster_name, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the declared capability to be readable, got {status} with \
             body {read}"
        );
        let capability = &read["capability"];
        assert_eq!(
            capability["status"],
            json!(CAPABILITY_ACTIVE),
            "case {case:?}: expected the capability {CAPABILITY_ACTIVE} once the stack \
             completed, got {read}"
        );
        assert_eq!(
            capability["type"],
            json!(row.capability_type),
            "case {case:?}: expected the declared capability type, got {read}"
        );
        assert_eq!(
            capability["roleArn"],
            json!(role_arn),
            "case {case:?}: expected the declared role, got {read}"
        );
        assert_eq!(
            capability["deletePropagationPolicy"],
            json!(RETAIN),
            "case {case:?}: expected the declared delete propagation policy, got {read}"
        );
        if let Some((_, member, expected)) = row.configuration {
            assert_eq!(
                capability["configuration"][member],
                expected(),
                "case {case:?}: expected the declared configuration under {member:?}, got {read}"
            );
        }
        for (key, value) in row.tags {
            assert_eq!(
                capability["tags"][*key],
                json!(value),
                "case {case:?}: expected the declared tag {key:?}, got {read}"
            );
        }

        // What the stack publishes for the resource: "Ref returns the capability ARN", the
        // `Arn` attribute is that same ARN, and the status is the one Amazon EKS reports now
        // that it has brought the capability up — not the one the create answered.
        let arn = capability["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: Amazon EKS reported no arn in {read}"));
        assert_eq!(
            output_value(&body, "ChildRef").as_deref(),
            Some(arn),
            "case {case:?}: expected Ref to report the ARN Amazon EKS minted, got {body}"
        );
        assert_eq!(
            output_value(&body, "ChildArn").as_deref(),
            Some(arn),
            "case {case:?}: expected the Arn attribute to report that same ARN, got {body}"
        );
        assert_eq!(
            output_value(&body, "ChildStatus").as_deref(),
            Some(CAPABILITY_ACTIVE),
            "case {case:?}: expected the Status attribute to report what Amazon EKS reports, \
             got {body}"
        );

        // ...and that service lists the capability on the cluster it was created on.
        let listed = listed_capability_arns(&router, &cluster_name).await;
        assert!(
            listed.iter().any(|listed| listed == arn),
            "case {case:?}: expected {arn:?} among the capabilities Amazon EKS lists, got \
             {listed:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the same, for the cluster certificate authority a stack appends — whose identity is
// the id Amazon EKS mints rather than anything the declaration states.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_stack_appends_the_eks_certificate_authority_its_template_declares() {
    let case = "a successor certificate authority on the cluster the stack declares";
    let router = router();
    let (cluster_name, _role_arn) = deploy_host(&router, "eks-ca-host").await;

    let template = json!({
        "Resources": {
            RESOURCE_ID: {
                "Type": CERTIFICATE_AUTHORITY,
                "Properties": { "ClusterName": cluster_name }
            }
        },
        "Outputs": { "ChildRef": { "Value": { "Ref": RESOURCE_ID } } }
    })
    .to_string();
    let body = deployed(&router, case, "eks-ca-stack", &template).await;

    // What the stack publishes is the identity Amazon EKS minted, which no naming rule could
    // have computed: the id every later call on the authority takes.
    let id = output_value(&body, "ChildRef")
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no ChildRef in {body}"));

    let (status, read) = eks(
        &router,
        "GET",
        &format!("/clusters/{cluster_name}/certificate-authorities/{id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the appended authority to be readable, got {status} with body \
         {read}"
    );
    let authority = &read["certificateAuthority"];
    assert_eq!(
        authority["id"],
        json!(id),
        "case {case:?}: expected the authority the stack published, got {read}"
    );
    assert_eq!(
        authority["distributionStatus"],
        json!(CA_DISTRIBUTION_COMPLETE),
        "case {case:?}: expected the trust distributed once the stack completed, got {read}"
    );
    assert_eq!(
        authority["createdBy"],
        json!("CUSTOMER"),
        "case {case:?}: expected an authority this account appended, got {read}"
    );

    // ...and that service lists it on the cluster, beside the one it provisioned itself.
    let (_, listed) = eks(
        &router,
        "GET",
        &format!("/clusters/{cluster_name}/certificate-authorities"),
        None,
    )
    .await;
    let ids: Vec<String> = listed["certificateAuthorities"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        ids.contains(&id),
        "case {case:?}: expected {id:?} among the authorities Amazon EKS lists, got {ids:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: the unrecognized-types refusal is reserved for a type that does not exist, so a
// misspelling of either new type earns it while the types themselves do not.
// ---------------------------------------------------------------------------

/// The refusal a template declaring a type CloudFormation does not know earns: HTTP 400 with
/// the wire code `ValidationError` and the fixed text around the comma-joined type names.
const UNRECOGNIZED_CODE: &str = "ValidationError";
fn unrecognized_message(spelled: &str) -> String {
    format!("Template format error: Unrecognized resource types: [{spelled}]")
}

#[tokio::test]
async fn a_type_under_the_eks_namespace_that_does_not_exist_is_still_refused() {
    // (case, the type a template declares, the refusal it earns — `None` for a type
    // CloudFormation publishes).
    let rows: &[(&str, &str, bool)] = &[
        ("the capability type itself", CAPABILITY, false),
        (
            "the certificate authority type itself",
            CERTIFICATE_AUTHORITY,
            false,
        ),
        (
            "a capability type spelled in the plural",
            "AWS::EKS::Capabilities",
            true,
        ),
        (
            "a certificate authority type under a namespace that publishes none",
            "AWS::EKS::CertificateAuthorityActivation",
            true,
        ),
    ];
    for (index, (case, resource_type, refused)) in rows.iter().enumerate() {
        let router = router();
        let stack = format!("eks-unrecognized-{index}");
        let template = json!({
            "Resources": {
                RESOURCE_ID: {
                    "Type": resource_type,
                    "Properties": { "ClusterName": "a-cluster-no-stack-creates" }
                }
            }
        })
        .to_string();
        let (status, body) = create_stack(&router, &stack, &template, &[]).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the submit refused, got {status} with body {body}"
            );
            let (code, message) = refusal(&body);
            assert_eq!(
                (code.as_str(), message.as_str()),
                (UNRECOGNIZED_CODE, unrecognized_message(resource_type).as_str()),
                "case {case:?}: expected the unrecognized-types refusal, got {body}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a published type to be accepted, got {status} with \
                 body {body}"
            );
            assert!(
                !body.contains("Unrecognized resource types"),
                "case {case:?}: a published type must never earn that refusal, got {body}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: a change set is validated against each declared resource's type schema while it is
// created, so a cluster declaration carrying a member the schema states no property for — or a
// value outside an `enum` it states — settles the plan FAILED and unavailable for execution.
// ---------------------------------------------------------------------------

/// The validation result a change-set row must report: the `ValidationStatusReason` and the
/// `ValidationPath` it is applied at.
type ExpectedValidation = (fn() -> String, &'static str);

/// One change-set row: the property document a resource declaration carries, and the
/// validation result the plan must report — `None` for a declaration the stage passes.
struct ValidationRow {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    properties: fn() -> Value,
    /// The `(ValidationStatusReason, ValidationPath)` the plan must carry.
    failure: Option<ExpectedValidation>,
}

/// How the stage words a member the schema states no property for, and a value outside an
/// `enum` it states (the schema validator's own sentence).
fn unsupported_property(property: &str) -> String {
    format!("Unsupported property [{property}]")
}
fn not_a_valid_enum_value(value: &str, values: &str) -> String {
    format!("{value} is not a valid enum value. Supported values: [{values}]")
}

fn validation_rows() -> Vec<ValidationRow> {
    vec![
        ValidationRow {
            case: "a cluster carrying a member no resource type publishes",
            stack: "eks-changeset-unknown-member",
            resource_type: CLUSTER,
            properties: || json!({ "RoleArn": "arn:aws:iam::000000000000:role/r",
                                   "ReplicaCount": 3 }),
            failure: Some((
                || unsupported_property("ReplicaCount"),
                "/Resources/Child/Properties/ReplicaCount",
            )),
        },
        ValidationRow {
            case: "a cluster carrying a member of the owning API rather than of the type",
            stack: "eks-changeset-api-member",
            resource_type: CLUSTER,
            properties: || json!({ "RoleArn": "arn:aws:iam::000000000000:role/r",
                                   "ClientRequestToken": "a-token" }),
            failure: Some((
                || unsupported_property("ClientRequestToken"),
                "/Resources/Child/Properties/ClientRequestToken",
            )),
        },
        ValidationRow {
            case: "a capability asking for a delete propagation policy the enum does not state",
            stack: "eks-changeset-off-enum",
            resource_type: CAPABILITY,
            properties: || json!({ "ClusterName": "a-cluster", "CapabilityName": "kro",
                                   "Type": "KRO",
                                   "RoleArn": "arn:aws:iam::000000000000:role/r",
                                   "DeletePropagationPolicy": "DELETE" }),
            failure: Some((
                || not_a_valid_enum_value("DELETE", RETAIN),
                "/Resources/Child/Properties/DeletePropagationPolicy",
            )),
        },
        ValidationRow {
            case: "a cluster carrying only members its schema states",
            stack: "eks-changeset-control",
            resource_type: CLUSTER,
            properties: || json!({ "RoleArn": "arn:aws:iam::000000000000:role/r",
                                   "DeletionProtection": true,
                                   "Arn": "arn:aws:eks:us-east-1:000000000000:cluster/c" }),
            failure: None,
        },
    ]
}

#[tokio::test]
async fn a_change_set_over_a_declaration_the_type_schema_refuses_settles_failed() {
    for row in validation_rows() {
        let case = row.case;
        let router = router();
        let template = json!({
            "Resources": {
                RESOURCE_ID: { "Type": row.resource_type, "Properties": (row.properties)() }
            }
        })
        .to_string();
        let (status, body) = create_change_set(
            &router,
            row.stack,
            "plan",
            &[
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &template),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with body \
             {body}"
        );
        let change_set_id = xml_text(&body, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: the create published no Id in {body}"));
        let settled = change_set_once_created(case, &router, REGION, &change_set_id).await;
        let reported = xml_text(&settled, "Status").unwrap_or_default();

        match row.failure {
            Some((reason, path)) => {
                // The plan is FAILED and nothing may execute it.
                assert_eq!(
                    reported, FAILED,
                    "case {case:?}: expected the plan to settle {FAILED}, got {settled}"
                );
                assert_eq!(
                    xml_text(&settled, "ExecutionStatus").unwrap_or_default(),
                    UNAVAILABLE,
                    "case {case:?}: expected the plan unavailable for execution, got {settled}"
                );
                let status_reason = xml_text(&settled, "StatusReason").unwrap_or_default();
                assert!(
                    !status_reason.is_empty(),
                    "case {case:?}: expected a StatusReason naming the failed validations, got \
                     {settled}"
                );

                // ...and the detail of WHICH validation failed, on the resource it failed on.
                let (code, events) = call(
                    &router,
                    "DescribeEvents",
                    &[member("ChangeSetName", &change_set_id)],
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: the plan's events must be readable, got {code} {events}"
                );
                let results: Vec<Vec<String>> = xml_blocks(&events, "member")
                    .iter()
                    .filter(|event| xml_text(event, "ValidationName").is_some())
                    .map(|event| {
                        [
                            "LogicalResourceId",
                            "ValidationName",
                            "ValidationStatus",
                            "ValidationStatusReason",
                            "ValidationPath",
                        ]
                        .iter()
                        .map(|field| xml_text(event, field).unwrap_or_default())
                        .collect()
                    })
                    .collect();
                assert_eq!(
                    results,
                    vec![vec![
                        RESOURCE_ID.to_string(),
                        PROPERTY_VALIDATION.to_string(),
                        FAILED.to_string(),
                        reason(),
                        path.to_string(),
                    ]],
                    "case {case:?}: expected the validation result for the member judged, got \
                     {events}"
                );
            }
            None => assert_ne!(
                reported, FAILED,
                "case {case:?}: a declaration the stage passes must not fail the plan, got \
                 {settled}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: a property the schema marks create-only cannot take a new value while the resource
// goes on existing, so a revision that restates one plans a REPLACEMENT.
// ---------------------------------------------------------------------------

/// One revision row: the cluster property a second revision states, and whether restating it
/// replaces the cluster.
struct RevisionRow {
    case: &'static str,
    change_set: &'static str,
    /// The property the revision adds to the cluster's declaration, and its value.
    property: &'static str,
    value: fn() -> Value,
    /// Whether CloudFormation plans a replacement for it.
    replaces: bool,
}

/// Source for each row: the "Update requires" the resource and property types reference
/// publishes for the property, which is the type's own create-only set
/// (`EncryptionConfig` is `Replacement`, `Logging` is `No interruption`).
const REVISION_ROWS: &[RevisionRow] = &[
    RevisionRow {
        case: "adding the envelope encryption of the cluster's secrets",
        change_set: "plan-encryption",
        property: "EncryptionConfig",
        value: || {
            json!([{
                "Resources": ["secrets"],
                "Provider": { "KeyArn": "arn:aws:kms:us-east-1:000000000000:key/k" }
            }])
        },
        replaces: true,
    },
    RevisionRow {
        case: "adding the control plane logging the cluster exports",
        change_set: "plan-logging",
        property: "Logging",
        value: || json!({ "ClusterLogging": { "EnabledTypes": [{ "Type": "api" }] } }),
        replaces: false,
    },
];

#[tokio::test]
async fn a_change_set_restating_a_create_only_cluster_property_plans_a_replacement() {
    let router = router();
    let stack = "eks-cluster-replacement";
    deploy_host(&router, stack).await;

    for row in REVISION_ROWS {
        let case = row.case;
        // The host template with the row's property added to the cluster's declaration.
        let mut template: Value =
            serde_json::from_str(&host_template()).expect("the host template is JSON");
        template["Resources"][CLUSTER_ID]["Properties"][row.property] = (row.value)();
        let (status, body) = create_change_set(
            &router,
            stack,
            row.change_set,
            &acknowledging_iam(&[member("TemplateBody", &template.to_string())]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with body \
             {body}"
        );
        let change_set_id = xml_text(&body, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: the create published no Id in {body}"));
        let settled = change_set_once_created(case, &router, REGION, &change_set_id).await;

        // The change the plan reports for the cluster: a modification either way, replacing it
        // only where the property it restates is one the cluster cannot take a new value for.
        let change = xml_blocks(&settled, "member")
            .into_iter()
            .find(|block| xml_text(block, "LogicalResourceId").as_deref() == Some(CLUSTER_ID))
            .unwrap_or_else(|| panic!("case {case:?}: no change for the cluster in {settled}"));
        assert_eq!(
            (
                xml_text(&change, "Action").unwrap_or_default(),
                xml_text(&change, "Replacement").unwrap_or_default()
            ),
            (
                "Modify".to_string(),
                if row.replaces { "True" } else { "False" }.to_string()
            ),
            "case {case:?}: expected the planned action and replacement, got {settled}"
        );
    }
}
