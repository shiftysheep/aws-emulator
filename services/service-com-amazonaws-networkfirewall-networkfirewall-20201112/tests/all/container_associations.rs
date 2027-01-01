// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the container association: the
//! `CreateContainerAssociation`, `DescribeContainerAssociation`,
//! `UpdateContainerAssociation`, `DeleteContainerAssociation` and
//! `ListContainerAssociations` operations.
//!
//! Every test drives the service the way a client does, through the shared
//! [`Harness`] in `crate::harness`: an awsJson1_0 `POST /` with
//! `X-Amz-Target: NetworkFirewall_20201112.<OperationName>`, so what is asserted
//! is the WIRE behaviour and not a handler's return value.
//!
//! The tests are tables: each row is one input in the class the rule covers, and
//! every assertion names its row and the actual value. Every wait is a poll loop
//! on the CONDITION with a generous deadline, never a fixed sleep.

use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{
    error_code, error_message, is_uuid_form, string_at, with_tag_list, Harness, ACCOUNT,
    NOT_FOUND_MESSAGE, REGION,
};

/// The error code every bad-request refusal of these operations carries.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The error code a miss carries.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code the in-use refusal of a delete carries.
const INVALID_OPERATION: &str = "InvalidOperationException";

/// The error code a stale `UpdateToken` is refused with.
const INVALID_TOKEN: &str = "InvalidTokenException";

/// A `ContainerAssociationStatus` member: the status a new association starts in
/// ("for a new container association, the status is CREATING").
const CREATING: &str = "CREATING";

/// A `ContainerAssociationStatus` member: the terminal status the clock owes a
/// written association.
const ACTIVE: &str = "ACTIVE";

/// A `ContainerAssociationStatus` member: what an update leaves the association
/// in while the change propagates.
const UPDATING: &str = "UPDATING";

/// A `ContainerAssociationStatus` member: what a delete reports ("the resource
/// transitions to a DELETING state").
const DELETING: &str = "DELETING";

/// How long a poll for a transition the clock owes waits before giving up.
///
/// Generous: the move it waits for falls due a few seconds after the call that
/// starts it, so this is a backstop for a transition that is never coming, never
/// a budget a healthy run spends.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The ARN a container association of `name` carries in the region these tests
/// sign for: its own `container-association` resource type.
fn association_arn(name: &str) -> String {
    format!("arn:aws:network-firewall:{REGION}:{ACCOUNT}:container-association/{name}")
}

/// An Amazon ECS cluster ARN, as `ContainerMonitoringConfiguration$ClusterArn`
/// names one.
fn ecs_cluster(name: &str) -> String {
    format!("arn:aws:ecs:{REGION}:{ACCOUNT}:cluster/{name}")
}

/// An Amazon EKS cluster ARN, as `ContainerMonitoringConfiguration$ClusterArn`
/// names one.
fn eks_cluster(name: &str) -> String {
    format!("arn:aws:eks:{REGION}:{ACCOUNT}:cluster/{name}")
}

/// One container association create request, named for the class of association
/// it stands for.
struct AssociationCase {
    label: &'static str,
    name: &'static str,
    request: Value,
}

/// The associations the round-trip rule is asserted over: they vary along what
/// that rule generalises over — the container type, how many clusters one
/// association monitors, whether the containers are narrowed by plain attribute
/// filters, by filter groups whose predicates are negated, or by nothing at all,
/// and whether the request carries a description and tags.
fn association_cases() -> Vec<AssociationCase> {
    vec![
        AssociationCase {
            label: "ECS, one cluster narrowed by two attribute filters",
            name: "ecs-filtered",
            request: json!({
                "ContainerAssociationName": "ecs-filtered",
                "Type": "ECS",
                "Description": "the payment services",
                "ContainerMonitoringConfigurations": [{
                    "ClusterArn": ecs_cluster("payments"),
                    "AttributeFilters": [
                        { "Key": "service", "Value": "checkout" },
                        { "Key": "environment", "Value": "production" },
                    ],
                }],
                "Tags": [{ "Key": "team", "Value": "network" }],
            }),
        },
        AssociationCase {
            label: "ECS, two clusters, one of them unnarrowed",
            name: "ecs-two-clusters",
            request: json!({
                "ContainerAssociationName": "ecs-two-clusters",
                "Type": "ECS",
                "ContainerMonitoringConfigurations": [
                    {
                        "ClusterArn": ecs_cluster("front"),
                        "AttributeFilters": [{ "Key": "tier", "Value": "web" }],
                    },
                    { "ClusterArn": ecs_cluster("back") },
                ],
            }),
        },
        AssociationCase {
            label: "EKS, filter groups with a negated predicate",
            name: "eks-grouped",
            request: json!({
                "ContainerAssociationName": "eks-grouped",
                "Type": "EKS",
                "Description": "",
                "ContainerMonitoringConfigurations": [{
                    "ClusterArn": eks_cluster("analytics"),
                    "AttributeFilterGroups": [
                        { "AttributeFilters": [
                            { "Key": "app", "Value": "ingest" },
                            { "Key": "canary", "Value": "true", "Negated": true },
                        ]},
                        { "AttributeFilters": [{ "Key": "app", "Value": "query" }] },
                    ],
                }],
                "Tags": [
                    { "Key": "team", "Value": "data" },
                    { "Key": "cost-centre", "Value": "" },
                ],
            }),
        },
        AssociationCase {
            label: "EKS, nothing narrowing the containers at all",
            name: "eks-plain",
            request: json!({
                "ContainerAssociationName": "eks-plain",
                "Type": "EKS",
                "ContainerMonitoringConfigurations": [{ "ClusterArn": eks_cluster("plain") }],
            }),
        },
    ]
}

/// Look again at the association `name` until it reports `ACTIVE`, or the
/// generous [`POLL_DEADLINE`] passes; answers the response it last read.
///
/// The move out of a transient status falls due at an instant the clock owes, so
/// the test waits for the CONDITION rather than for a span.
async fn settled(harness: &Harness, case: &str, name: &str) -> Value {
    let deadline = tokio::time::Instant::now() + POLL_DEADLINE;
    loop {
        let described = harness
            .ok(
                "DescribeContainerAssociation",
                &json!({ "ContainerAssociationName": name }),
            )
            .await;
        if described["Status"] == json!(ACTIVE) {
            return described;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: expected {name} to reach {ACTIVE}, last saw {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a created container association is persisted under its own name and ARN,
/// and every member a later read reports is the one the create stored — the
/// container type, every monitoring configuration with its filters as submitted,
/// the description, the tags and a token that marks the state it is in.
///
/// The rows span the class: both container types, one and several monitored
/// clusters, every way the model offers of narrowing which containers are
/// tracked, and requests with and without the optional description and tags.
#[tokio::test]
async fn a_created_container_association_reads_back_exactly_as_it_was_created() {
    let harness = Harness::new();
    for case in association_cases() {
        let created = harness
            .ok("CreateContainerAssociation", &case.request)
            .await;

        assert_eq!(
            created["ContainerAssociationName"],
            json!(case.name),
            "case {}: expected the name the request gave, got {created:?}",
            case.label
        );
        assert_eq!(
            created["ContainerAssociationArn"],
            json!(association_arn(case.name)),
            "case {}: expected the association's own ARN, got {created:?}",
            case.label
        );
        assert_eq!(
            created["Type"], case.request["Type"],
            "case {}: expected the container type the request gave, got {created:?}",
            case.label
        );
        assert_eq!(
            created["ContainerMonitoringConfigurations"],
            case.request["ContainerMonitoringConfigurations"],
            "case {}: expected the configurations the request gave, got {created:?}",
            case.label
        );
        assert_eq!(
            created["Description"],
            case.request
                .get("Description")
                .cloned()
                .unwrap_or(Value::Null),
            "case {}: expected the description the request gave, got {created:?}",
            case.label
        );
        assert_eq!(
            created["Tags"],
            case.request.get("Tags").cloned().unwrap_or(Value::Null),
            "case {}: expected the tags the request gave, got {created:?}",
            case.label
        );
        assert_eq!(
            created["Status"],
            json!(CREATING),
            "case {}: expected a new association to start {CREATING}, got {created:?}",
            case.label
        );
        let token = string_at(&created, &["UpdateToken"]);
        assert!(
            is_uuid_form(token),
            "case {}: expected a token of the modelled form, got {token:?}",
            case.label
        );

        // The read projects the stored record: every member the create reported,
        // with the tag collection as a list and the two members only a read
        // carries.
        let described = settled(&harness, case.label, case.name).await;
        let mut expected = with_tag_list(&created);
        expected["Status"] = json!(ACTIVE);
        for member in [
            "ContainerAssociationName",
            "ContainerAssociationArn",
            "Type",
            "ContainerMonitoringConfigurations",
            "Description",
            "Tags",
            "Status",
            "UpdateToken",
        ] {
            assert_eq!(
                described[member], expected[member],
                "case {}: expected {member} read back as stored, got {described:?}",
                case.label
            );
        }
        assert_eq!(
            described["ResolvedCidrCount"],
            json!(0),
            "case {}: expected no resolved container addresses, got {described:?}",
            case.label
        );
        assert!(
            described["LastUpdatedTime"].is_number(),
            "case {}: expected the instant of the last write, got {described:?}",
            case.label
        );

        // The ARN identifies the same association as the name, and so does the
        // pair together.
        let by_arn = harness
            .ok(
                "DescribeContainerAssociation",
                &json!({ "ContainerAssociationArn": association_arn(case.name) }),
            )
            .await;
        assert_eq!(
            by_arn, described,
            "case {}: expected the ARN to identify the same association, got {by_arn:?}",
            case.label
        );
    }
}

/// RULE: an update replaces the monitoring configurations of the association it
/// names, re-mints its token, leaves it in a transient status until the clock
/// owes it `ACTIVE` again, and changes an optional member only when the request
/// carries one; a token the association issued and has since superseded is
/// refused as a state that changed, and one it never issued as a bad value.
///
/// The rows span the class: filters replaced, a monitored cluster added, a
/// cluster dropped, and a description and tags replaced.
#[tokio::test]
async fn an_update_replaces_the_monitoring_configurations_it_carries() {
    // (case, the members the update carries beside the identity and the token)
    let rows: Vec<(&str, Value)> = vec![
        (
            "the attribute filters replaced",
            json!({
                "ContainerMonitoringConfigurations": [{
                    "ClusterArn": ecs_cluster("payments"),
                    "AttributeFilters": [{ "Key": "service", "Value": "refunds" }],
                }],
            }),
        ),
        (
            "a second cluster added",
            json!({
                "ContainerMonitoringConfigurations": [
                    { "ClusterArn": ecs_cluster("payments") },
                    {
                        "ClusterArn": ecs_cluster("ledger"),
                        "AttributeFilterGroups": [{ "AttributeFilters": [
                            { "Key": "service", "Value": "ledger" },
                        ]}],
                    },
                ],
            }),
        ),
        (
            "back to one unnarrowed cluster, with a new description",
            json!({
                "Description": "just the ledger",
                "ContainerMonitoringConfigurations": [{ "ClusterArn": ecs_cluster("ledger") }],
            }),
        ),
        (
            "the tags replaced",
            json!({
                "Tags": [{ "Key": "team", "Value": "platform" }],
                "ContainerMonitoringConfigurations": [{ "ClusterArn": ecs_cluster("ledger") }],
            }),
        ),
    ];

    let harness = Harness::new();
    let name = "ecs-updated";
    let created = harness
        .ok(
            "CreateContainerAssociation",
            &json!({
                "ContainerAssociationName": name,
                "Type": "ECS",
                "Description": "the payment services",
                "ContainerMonitoringConfigurations": [{
                    "ClusterArn": ecs_cluster("payments"),
                    "AttributeFilters": [{ "Key": "service", "Value": "checkout" }],
                }],
                "Tags": [{ "Key": "team", "Value": "network" }],
            }),
        )
        .await;
    let mut description = created["Description"].clone();
    let mut tags = created["Tags"].clone();

    for (case, change) in rows {
        let described = settled(&harness, case, name).await;
        let token = string_at(&described, &["UpdateToken"]).to_string();

        let mut request = json!({
            "ContainerAssociationName": name,
            "Type": "ECS",
            "UpdateToken": token,
        });
        for (member, value) in change.as_object().expect("the change is an object") {
            request[member] = value.clone();
        }
        if let Some(changed) = change.get("Description") {
            description = changed.clone();
        }
        if let Some(changed) = change.get("Tags") {
            tags = changed.clone();
        }

        let updated = harness.ok("UpdateContainerAssociation", &request).await;
        assert_eq!(
            updated["ContainerMonitoringConfigurations"],
            change["ContainerMonitoringConfigurations"],
            "case {case:?}: expected the configurations the update carried, got {updated:?}"
        );
        assert_eq!(
            updated["Description"], description,
            "case {case:?}: expected the description the last write left, got {updated:?}"
        );
        assert_eq!(
            updated["Tags"], tags,
            "case {case:?}: expected the tags the last write left, got {updated:?}"
        );
        assert_eq!(
            updated["Status"],
            json!(UPDATING),
            "case {case:?}: expected the association {UPDATING}, got {updated:?}"
        );
        assert_eq!(
            updated["Type"],
            json!("ECS"),
            "case {case:?}: expected the container type unchanged, got {updated:?}"
        );
        let minted = string_at(&updated, &["UpdateToken"]).to_string();
        assert!(
            is_uuid_form(&minted) && minted != token,
            "case {case:?}: expected a freshly minted token, got {minted:?} against {token:?}"
        );

        // The read reports what the update stored, once the move the clock owes
        // it lands.
        let described = settled(&harness, case, name).await;
        assert_eq!(
            described["ContainerMonitoringConfigurations"],
            change["ContainerMonitoringConfigurations"],
            "case {case:?}: expected the replaced configurations read back, got {described:?}"
        );
        assert_eq!(
            described["Description"], description,
            "case {case:?}: expected the description read back, got {described:?}"
        );
        assert_eq!(
            described["Tags"], tags,
            "case {case:?}: expected the tags read back, got {described:?}"
        );

        // The token the update minted is the one the next update has to hold: a
        // token this association issued earlier marks a state it has moved on
        // from, and one it never issued marks no state of it at all.
        for (breach, presented, code) in [
            ("a token the association superseded", token.clone(), INVALID_TOKEN),
            (
                "a token the association never issued",
                "99999999-9999-9999-9999-999999999999".to_string(),
                INVALID_REQUEST,
            ),
        ] {
            let refused = harness
                .call(
                    "UpdateContainerAssociation",
                    &json!({
                        "ContainerAssociationName": name,
                        "Type": "ECS",
                        "UpdateToken": presented,
                        "ContainerMonitoringConfigurations": [
                            { "ClusterArn": ecs_cluster("payments") },
                        ],
                    }),
                )
                .await;
            assert_eq!(
                (refused.0, error_code(&refused.1).as_str()),
                (400, code),
                "case {case:?} with {breach:?}: expected {code}, got {refused:?}"
            );
            assert_eq!(
                error_message(&refused.1),
                "Update token isn't valid.",
                "case {case:?} with {breach:?}: expected the bad-token wording, got {refused:?}"
            );
        }
    }
}

/// RULE: the container type of an association is fixed at creation, so an update
/// naming another type is refused and changes nothing.
#[tokio::test]
async fn the_container_type_cannot_be_changed_after_creation() {
    // (case, the created type, the type the update names)
    let rows: [(&str, &str, &str); 2] = [
        ("an ECS association asked to monitor EKS", "ECS", "EKS"),
        ("an EKS association asked to monitor ECS", "EKS", "ECS"),
    ];

    let harness = Harness::new();
    for (case, created_type, other_type) in rows {
        let name = format!("fixed-type-{created_type}");
        let cluster = if created_type == "ECS" {
            ecs_cluster("fixed")
        } else {
            eks_cluster("fixed")
        };
        let created = harness
            .ok(
                "CreateContainerAssociation",
                &json!({
                    "ContainerAssociationName": name,
                    "Type": created_type,
                    "ContainerMonitoringConfigurations": [{ "ClusterArn": cluster }],
                }),
            )
            .await;
        let token = string_at(&created, &["UpdateToken"]).to_string();

        let other_cluster = if other_type == "ECS" {
            ecs_cluster("other")
        } else {
            eks_cluster("other")
        };
        let (status, body) = harness
            .call(
                "UpdateContainerAssociation",
                &json!({
                    "ContainerAssociationName": name,
                    "Type": other_type,
                    "UpdateToken": token,
                    "ContainerMonitoringConfigurations": [{ "ClusterArn": other_cluster }],
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_REQUEST),
            "case {case:?}: expected the type change refused, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            "Type can't be changed after the container association is created",
            "case {case:?}: expected the fixed-type wording, got {body:?}"
        );

        let described = settled(&harness, case, &name).await;
        assert_eq!(
            described["Type"],
            json!(created_type),
            "case {case:?}: expected the stored type untouched, got {described:?}"
        );
    }
}

/// RULE: a monitoring configuration names a cluster of the service the
/// association's container type names, so a configuration naming a cluster of
/// the other kind is a bad request on the create and on the update alike.
///
/// The rows span the class: both types with the other service's cluster, a
/// cluster ARN of a service that holds no containers at all, and — the row that
/// must be SERVED — the matching cluster.
#[tokio::test]
async fn a_monitored_cluster_belongs_to_the_service_the_type_names() {
    // (case, the container type, the cluster ARN, whether it is served)
    let rows: Vec<(&str, &str, String, bool)> = vec![
        ("ECS with an ECS cluster", "ECS", ecs_cluster("matching"), true),
        ("EKS with an EKS cluster", "EKS", eks_cluster("matching"), true),
        ("ECS with an EKS cluster", "ECS", eks_cluster("other"), false),
        ("EKS with an ECS cluster", "EKS", ecs_cluster("other"), false),
        (
            "a cluster ARN of a service that holds no containers",
            "ECS",
            format!("arn:aws:redshift:{REGION}:{ACCOUNT}:cluster/warehouse"),
            false,
        ),
    ];

    let harness = Harness::new();
    for (index, (case, monitoring_type, cluster_arn, served)) in rows.into_iter().enumerate() {
        let name = format!("cluster-kind-{index}");
        let (status, body) = harness
            .call(
                "CreateContainerAssociation",
                &json!({
                    "ContainerAssociationName": name,
                    "Type": monitoring_type,
                    "ContainerMonitoringConfigurations": [{ "ClusterArn": cluster_arn }],
                }),
            )
            .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the association created, got {status} {body:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_REQUEST),
            "case {case:?}: expected the cluster refused, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            format!(
                "ContainerMonitoringConfiguration.ClusterArn must name an {monitoring_type} \
                 cluster for a container association of type {monitoring_type}."
            ),
            "case {case:?}: expected the cluster-kind wording, got {body:?}"
        );
        // Nothing was stored for the refused request.
        let (missing, read) = harness
            .call(
                "DescribeContainerAssociation",
                &json!({ "ContainerAssociationName": name }),
            )
            .await;
        assert_eq!(
            (missing, error_code(&read).as_str()),
            (400, NOT_FOUND),
            "case {case:?}: expected a refused create to store nothing, got {missing} {read:?}"
        );
    }
}

/// RULE: a delete removes the association it names — the response reports its
/// identity with the `DELETING` status, and nothing resolves it afterwards —
/// while an association a rule group still references is kept instead.
#[tokio::test]
async fn a_delete_removes_the_association_unless_a_rule_group_references_it() {
    let harness = Harness::new();
    // (case, how the delete identifies the association it removes)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "by name",
            "removed-by-name",
            json!({ "ContainerAssociationName": "removed-by-name" }),
        ),
        (
            "by ARN",
            "removed-by-arn",
            json!({ "ContainerAssociationArn": association_arn("removed-by-arn") }),
        ),
        (
            "by both",
            "removed-by-both",
            json!({
                "ContainerAssociationName": "removed-by-both",
                "ContainerAssociationArn": association_arn("removed-by-both"),
            }),
        ),
    ];

    for (case, name, identity) in rows {
        harness
            .ok(
                "CreateContainerAssociation",
                &json!({
                    "ContainerAssociationName": name,
                    "Type": "ECS",
                    "ContainerMonitoringConfigurations": [{ "ClusterArn": ecs_cluster(name) }],
                    "Tags": [{ "Key": "team", "Value": "network" }],
                }),
            )
            .await;

        let deleted = harness.ok("DeleteContainerAssociation", &identity).await;
        assert_eq!(
            deleted,
            json!({
                "ContainerAssociationName": name,
                "ContainerAssociationArn": association_arn(name),
                "Status": DELETING,
            }),
            "case {case:?}: expected the removed association reported {DELETING}, got {deleted:?}"
        );

        for (reader, request) in [
            ("DescribeContainerAssociation", identity.clone()),
            ("DeleteContainerAssociation", identity.clone()),
        ] {
            let (status, body) = harness.call(reader, &request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, NOT_FOUND),
                "case {case:?}: expected {reader} to find nothing, got {status} {body:?}"
            );
            assert_eq!(
                error_message(&body),
                NOT_FOUND_MESSAGE,
                "case {case:?}: expected the service's miss wording, got {body:?}"
            );
        }

        let listed = harness.ok("ListContainerAssociations", &json!({})).await;
        let names: Vec<&str> = listed["ContainerAssociations"]
            .as_array()
            .expect("the listing reports a list")
            .iter()
            .map(|entry| entry["Name"].as_str().unwrap_or_default())
            .collect();
        assert!(
            !names.contains(&name),
            "case {case:?}: expected {name} gone from the listing, got {names:?}"
        );
    }

    // An association a rule group references is in use: the delete is refused and
    // the association stays resolvable.
    let referenced = "referenced-by-a-rule-group";
    harness
        .ok(
            "CreateContainerAssociation",
            &json!({
                "ContainerAssociationName": referenced,
                "Type": "EKS",
                "ContainerMonitoringConfigurations": [{ "ClusterArn": eks_cluster("referenced") }],
            }),
        )
        .await;
    harness
        .ok(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": "references-the-association",
                "Type": "STATEFUL",
                "Capacity": 100,
                "RuleGroup": {
                    "ReferenceSets": { "IPSetReferences": {
                        "containers": { "ReferenceArn": association_arn(referenced) },
                    }},
                    "RulesSource": { "RulesString": "pass ip any any -> any any (sid:1;)" },
                },
            }),
        )
        .await;
    let (status, body) = harness
        .call(
            "DeleteContainerAssociation",
            &json!({ "ContainerAssociationName": referenced }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_OPERATION),
        "expected a referenced association kept, got {status} {body:?}"
    );
    assert_eq!(
        error_message(&body),
        "Unable to delete the object because it is still in use",
        "expected the in-use wording, got {body:?}"
    );
    let still_there = settled(&harness, "a referenced association", referenced).await;
    assert_eq!(
        still_there["ContainerAssociationArn"],
        json!(association_arn(referenced)),
        "expected the referenced association still resolvable, got {still_there:?}"
    );
}

/// RULE: the listing reports every stored association, name-ordered, in pages of
/// the size the request asks for, resuming exactly after the entry its cursor
/// names.
///
/// The rows span the page sizes a caller can ask for against a fixed collection:
/// one entry at a time, a size that divides the collection, a size that does
/// not, the whole collection at once, and no size at all.
#[tokio::test]
async fn the_listing_pages_every_stored_association_in_name_order() {
    let harness = Harness::new();
    // Created out of order, so name order cannot come from insertion order.
    let names = ["delta", "alpha", "charlie", "bravo", "echo", "foxtrot"];
    for name in names {
        harness
            .ok(
                "CreateContainerAssociation",
                &json!({
                    "ContainerAssociationName": name,
                    "Type": "ECS",
                    "ContainerMonitoringConfigurations": [{ "ClusterArn": ecs_cluster(name) }],
                }),
            )
            .await;
    }
    let mut ordered: Vec<&str> = names.to_vec();
    ordered.sort_unstable();

    for max_results in [Some(1), Some(2), Some(4), Some(6), None] {
        let case = format!("MaxResults {max_results:?}");
        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let mut request = json!({});
            if let Some(limit) = max_results {
                request["MaxResults"] = json!(limit);
            }
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let listed = harness.ok("ListContainerAssociations", &request).await;
            let page = listed["ContainerAssociations"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {listed:?}"))
                .clone();
            assert!(
                max_results.is_none_or(|limit| i64::try_from(page.len()).unwrap_or(i64::MAX)
                    <= i64::from(limit)),
                "case {case:?}: expected at most {max_results:?} entries, got {page:?}"
            );
            for entry in page {
                let name = entry["Name"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a name in {entry:?}"))
                    .to_string();
                assert_eq!(
                    entry["Arn"],
                    json!(association_arn(&name)),
                    "case {case:?}: expected the association's own ARN, got {entry:?}"
                );
                seen.push(name);
            }
            next_token = listed["NextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, ordered,
            "case {case:?}: expected every association once in name order, got {seen:?}"
        );
    }

    // A cursor this listing never minted is a bad request, not an empty page.
    let (status, body) = harness
        .call(
            "ListContainerAssociations",
            &json!({ "NextToken": "bm90LWEtY3Vyc29y" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_REQUEST),
        "expected an unissued cursor refused, got {status} {body:?}"
    );
}

/// RULE: a request that does not identify a stored container association is
/// refused for the reason it fails on — a reference that names no resource of
/// this service is a bad request, and a well-formed reference that resolves to
/// nothing stored is a miss.
///
/// The rows span the class: no identifier at all, a value that is no ARN, an ARN
/// of another service, an ARN of another resource kind of this service, a name
/// and an ARN naming two different associations, a name nothing is stored under,
/// and a name already taken.
#[tokio::test]
async fn a_request_that_identifies_no_association_is_refused_for_what_it_fails_on() {
    let harness = Harness::new();
    let stored = "stored-association";
    harness
        .ok(
            "CreateContainerAssociation",
            &json!({
                "ContainerAssociationName": stored,
                "Type": "ECS",
                "ContainerMonitoringConfigurations": [{ "ClusterArn": ecs_cluster("stored") }],
            }),
        )
        .await;

    // (case, the identity the read carries, the code, the message)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "no identifier at all",
            json!({}),
            INVALID_REQUEST,
            "At least one of ContainerAssociationName or ContainerAssociationArn must be set"
                .to_string(),
        ),
        (
            "a value that is no ARN",
            json!({ "ContainerAssociationArn": "arn:aws:not-an-arn" }),
            INVALID_REQUEST,
            "Resource ARN has an invalid format.".to_string(),
        ),
        (
            "an ARN of another service",
            json!({ "ContainerAssociationArn": ecs_cluster("stored") }),
            INVALID_REQUEST,
            "Resource Type and Arn(Type in Arn) do not match".to_string(),
        ),
        (
            "an ARN of another resource kind of this service",
            json!({
                "ContainerAssociationArn":
                    format!("arn:aws:network-firewall:{REGION}:{ACCOUNT}:firewall/{stored}"),
            }),
            INVALID_REQUEST,
            "Resource Type and Arn(Type in Arn) do not match".to_string(),
        ),
        (
            "a name and an ARN naming two different associations",
            json!({
                "ContainerAssociationName": stored,
                "ContainerAssociationArn": association_arn("another-association"),
            }),
            INVALID_REQUEST,
            "Name and Arn(Name in Arn) do not match".to_string(),
        ),
        (
            "a name nothing is stored under",
            json!({ "ContainerAssociationName": "never-created" }),
            NOT_FOUND,
            NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "an ARN nothing is stored under",
            json!({ "ContainerAssociationArn": association_arn("never-created") }),
            NOT_FOUND,
            NOT_FOUND_MESSAGE.to_string(),
        ),
    ];

    for (case, identity, code, message) in rows {
        let (status, body) = harness
            .call("DescribeContainerAssociation", &identity)
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected {code}, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            message,
            "case {case:?}: expected the refusal's own wording, got {body:?}"
        );
    }

    // A name already taken is a bad request, and the stored association is left
    // as it was.
    let (status, body) = harness
        .call(
            "CreateContainerAssociation",
            &json!({
                "ContainerAssociationName": stored,
                "Type": "EKS",
                "ContainerMonitoringConfigurations": [{ "ClusterArn": eks_cluster("other") }],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_REQUEST),
        "expected a taken name refused, got {status} {body:?}"
    );
    assert_eq!(
        error_message(&body),
        "A resource with the specified name already exists",
        "expected the already-exists wording, got {body:?}"
    );
    let described = settled(&harness, "a taken name", stored).await;
    assert_eq!(
        described["Type"],
        json!("ECS"),
        "expected the stored association untouched, got {described:?}"
    );
}
