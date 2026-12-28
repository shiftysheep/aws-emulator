// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `AssociateNetworkingFlexCostAllocationPolicy`, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! 1. The call is a BATCH over network resources. It answers 200 and STORES one association per
//!    resource the policy can take, reporting each with the id the store minted, the policy, the
//!    resource, the owning account, the mode the resource was named in and the instant it is
//!    expected to apply to traffic. The rows differ along what that generalises over: which
//!    network resource type the policy applies to, how many resources one call names, whether
//!    each is named directly or through a scope, which scope type defines it, and the EC2 id form
//!    (short and long) the resource carries.
//! 2. A resource the policy CANNOT take is reported as a batch ITEM rather than refusing the
//!    call: an id that is no resource of the policy's own type, a scope resource that is not this
//!    account's, and a resource that already answers to a policy — "a network resource can have
//!    only one active association, across all policies", which is also the round trip proving
//!    what the first call stored.
//! 3. A request a rule refuses answers EC2's own code and sentence and stores NOTHING: a value
//!    that is no policy id, an id the account holds no policy for, a request naming no resource
//!    at all, more resources than one call may name, a list past its own published count, a
//!    policy already holding every association it may hold, and a repeat of one `ClientToken`
//!    with a different request. `DryRun` is answered ahead of all of them.

use std::time::SystemTime;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, DRY_RUN_OPERATION, DRY_RUN_OPERATION_STATUS,
    FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT, FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE,
    FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE,
    FLEX_COST_ALLOCATION_FAILURE_RESOURCE_ALREADY_ASSOCIATED,
    FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX, IDEMPOTENT_PARAMETER_MISMATCH,
    INVALID_FLEX_COST_ALLOCATION_POLICY_ID_MALFORMED,
    INVALID_FLEX_COST_ALLOCATION_POLICY_ID_NOT_FOUND, INVALID_PARAMETER_COMBINATION,
    INVALID_PARAMETER_VALUE, MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES,
    MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS, MISSING_PARAMETER, RESOURCE_LIMIT_EXCEEDED,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{as_timestamp, error_code, error_message, indexed};
use super::wire::{Param, child, child_text, document, is_hex_id, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The number of hexadecimal digits an association id carries, from
/// `FlexCostAllocationPolicyAssociationId`'s own pattern `^fcapassoc-[a-f0-9]{17}$`
/// (`smithy_query(query="shape",shape="FlexCostAllocationPolicyAssociationId")`).
const ASSOCIATION_ID_DIGITS: usize = 17;

/// One `AssociateNetworkingFlexCostAllocationPolicy` call, as its HTTP status and XML body.
async fn associate(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(
        router,
        REGION,
        "AssociateNetworkingFlexCostAllocationPolicy",
        params,
    )
    .await
}

/// The policy document a policy of `network_resource_type` takes: the request member it arrives
/// under, one reporting granularity and one cost dimension that resource type publishes
/// (`CreateNetworkingFlexCostAllocationPolicyRequest$NetworkResourceType`).
fn policy_document(network_resource_type: &str) -> Vec<Param> {
    let (member, granularity) = match network_resource_type {
        "natgw" => ("NatFcaPolicyDocument", "vpc"),
        "ec2" => ("InstanceFcaPolicyDocument", "eni"),
        _ => ("PcxFcaPolicyDocument", "peering-id"),
    };
    vec![
        param(&format!("{member}.ReportingGranularity.1"), granularity),
        param(&format!("{member}.Dimensions.1"), "data-transfer"),
    ]
}

/// One policy of the account applying to `network_resource_type`, as its `FcaPolicyId`: created
/// through the operation that mints one rather than written into the store.
async fn create_policy(router: &MultiServiceRouter, network_resource_type: &str) -> String {
    let params: Vec<Param> = [param("NetworkResourceType", network_resource_type)]
        .into_iter()
        .chain(policy_document(network_resource_type))
        .collect();
    let (status, body) = super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateNetworkingFlexCostAllocationPolicy must succeed, got {status} with body {body}"
    );
    super::ec2_query::element(&body, "fcaPolicyId").unwrap_or_else(|| {
        panic!("CreateNetworkingFlexCostAllocationPolicy must answer the policy id: {body}")
    })
}

/// One association a response reports, as the members on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    fca_policy_association_id: String,
    fca_policy_id: String,
    network_resource_id: String,
    owner_account: String,
    association_mode: String,
}

/// Every association a response reports, in the order it reported them.
fn reported_associations(case: &str, body: &str) -> Vec<Reported> {
    let parsed = document(case, body);
    let root = parsed.root_element();
    assert!(
        child(root, "fcaPolicyAssociations").is_some(),
        "case {case:?}: the answer must report <fcaPolicyAssociations>, got {body}"
    );
    set_items(root, "fcaPolicyAssociations")
        .into_iter()
        .map(|item| {
            let associated_at = child_text(item, "associatedAt")
                .and_then(|at| as_timestamp(&at))
                .unwrap_or_else(|| panic!("case {case:?}: no readable <associatedAt> in {body}"));
            let effective_at = child_text(item, "expectedEffectiveAt")
                .and_then(|at| as_timestamp(&at))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no readable <expectedEffectiveAt> in {body}")
                });
            assert!(
                effective_at >= associated_at,
                "case {case:?}: an association cannot be expected to apply before it was made, \
                 got made {associated_at} and effective {effective_at}"
            );
            Reported {
                fca_policy_association_id: child_text(item, "fcaPolicyAssociationId")
                    .unwrap_or_default(),
                fca_policy_id: child_text(item, "fcaPolicyId").unwrap_or_default(),
                network_resource_id: child_text(item, "networkResourceId").unwrap_or_default(),
                owner_account: child_text(item, "ownerAccount").unwrap_or_default(),
                association_mode: child_text(item, "associationMode").unwrap_or_default(),
            }
        })
        .collect()
}

/// The `(resourceId, failureCode, failureReason)` of every reported batch item, in order.
fn reported_failures(case: &str, body: &str) -> Vec<(String, String, String)> {
    let parsed = document(case, body);
    let root = parsed.root_element();
    assert!(
        child(root, "fcaPolicyAssociationFailures").is_some(),
        "case {case:?}: the answer must report <fcaPolicyAssociationFailures>, got {body}"
    );
    set_items(root, "fcaPolicyAssociationFailures")
        .into_iter()
        .map(|item| {
            (
                child_text(item, "resourceId").unwrap_or_default(),
                child_text(item, "failureCode").unwrap_or_default(),
                child_text(item, "failureReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// Every `(associationId, policyId, networkResourceId, associationMode)` the store holds, in its
/// own order — what a call must have written, read back off the slice every operation of this
/// feature shares.
fn held_associations(engine: &engine::InMemoryEngine) -> Vec<(String, String, String, String)> {
    engine
        .state::<Ec2State>()
        .lock()
        .flex_cost_allocation_policy_associations
        .iter()
        .map(|(id, association)| {
            (
                id.clone(),
                association.fca_policy_id.clone().unwrap_or_default(),
                association.network_resource_id.clone().unwrap_or_default(),
                association.association_mode.clone().unwrap_or_default(),
            )
        })
        .collect()
}

/// One resource a row's request names: directly, or through the scope it defines.
#[derive(Debug, Clone, Copy)]
struct Resource {
    id: &'static str,
    /// The scope type this resource defines, or `None` for one named directly.
    scope_type: Option<&'static str>,
}

/// A resource named directly by its own id.
const fn direct(id: &'static str) -> Resource {
    Resource {
        id,
        scope_type: None,
    }
}

/// A resource that defines a scope of the named type.
const fn scoped(scope_type: &'static str, id: &'static str) -> Resource {
    Resource {
        id,
        scope_type: Some(scope_type),
    }
}

/// One row of the association table: the policy to create and the resources to associate with it.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    network_resource_type: &'static str,
    resources: &'static [Resource],
}

/// The form fields `resources` arrive as: the ids named directly under the list member, and the
/// ones defining a scope under the scope's own `ResourceType` and `ResourceIds`.
fn resource_params(resources: &[Resource]) -> Vec<Param> {
    let direct: Vec<&str> = resources
        .iter()
        .filter(|resource| resource.scope_type.is_none())
        .map(|resource| resource.id)
        .collect();
    let mut params = indexed("NetworkResourceIds", &direct);
    let scoped: Vec<&str> = resources
        .iter()
        .filter(|resource| resource.scope_type.is_some())
        .map(|resource| resource.id)
        .collect();
    if let Some(scope_type) = resources
        .iter()
        .find_map(|resource| resource.scope_type)
    {
        params.push(param("NetworkResourceScope.ResourceType", scope_type));
        params.extend(indexed("NetworkResourceScope.ResourceIds", &scoped));
    }
    params
}

/// A NAT gateway id in the long EC2 id form, and an instance id in the short one: the rows below
/// span both forms `prefixed_id_is_well_formed` reads, which is the form EC2 issues an id of any
/// of these kinds in.
const NAT_GATEWAY: &str = "nat-0a1b2c3d4e5f60718";
const ANOTHER_NAT_GATEWAY: &str = "nat-00112233445566778";

/// The association table: every row stores one association per resource it names.
const ROWS: &[Row] = &[
    Row {
        case: "a NAT gateway policy and one gateway named directly",
        network_resource_type: "natgw",
        resources: &[direct(NAT_GATEWAY)],
    },
    Row {
        case: "an instance policy and two instances, one short id and one long",
        network_resource_type: "ec2",
        resources: &[direct("i-0a1b2c3d"), direct("i-0123456789abcdef0")],
    },
    Row {
        case: "a peering policy and three peering connections",
        network_resource_type: "pcx",
        resources: &[
            direct("pcx-0a1b2c3d"),
            direct("pcx-0a1b2c3d4e5f60718"),
            direct("pcx-00000000000000001"),
        ],
    },
    Row {
        case: "a NAT gateway policy scoped to two Amazon VPCs",
        network_resource_type: "natgw",
        resources: &[
            scoped("vpc", "vpc-0a1b2c3d"),
            scoped("vpc", "vpc-0a1b2c3d4e5f60718"),
        ],
    },
    Row {
        case: "an instance policy scoped to a subnet",
        network_resource_type: "ec2",
        resources: &[scoped("subnet", "subnet-0a1b2c3d4e5f60718")],
    },
    Row {
        case: "a NAT gateway policy named directly and scoped to this account at once",
        network_resource_type: "natgw",
        resources: &[
            direct(NAT_GATEWAY),
            direct(ANOTHER_NAT_GATEWAY),
            scoped("account", ACCOUNT),
        ],
    },
];

/// This account's own id, which is the only one an `account` scope may name.
const ACCOUNT: &str = "000000000000";

/// RULE 1 — every resource the policy can take is associated, reported from the store, and
/// RULE 2's round trip: a second call naming the same resources reports each as already
/// associated and stores nothing more.
#[tokio::test]
async fn every_named_resource_is_associated_and_read_back() {
    assert_eq!(
        ACCOUNT,
        engine::emulator_account_id(),
        "the account an `account` scope may name is the one this emulator answers for"
    );

    for row in ROWS {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let fca_policy_id = create_policy(&router, row.network_resource_type).await;

        let params: Vec<Param> = [param("FcaPolicyId", &fca_policy_id)]
            .into_iter()
            .chain(resource_params(row.resources))
            .collect();
        let (status, body) = associate(&router, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );

        let reported = reported_associations(case, &body);
        assert_eq!(
            reported.len(),
            row.resources.len(),
            "case {case:?}: expected one association per resource, got {reported:?}"
        );
        for (association, resource) in reported.iter().zip(row.resources) {
            assert!(
                is_hex_id(
                    FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX,
                    &association.fca_policy_association_id,
                    ASSOCIATION_ID_DIGITS
                ),
                "case {case:?}: expected an id of the form \
                 {FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX}- and \
                 {ASSOCIATION_ID_DIGITS} hexadecimal digits, got {:?}",
                association.fca_policy_association_id
            );
            let expected_mode = match resource.scope_type {
                None => FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
                Some(_) => FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE,
            };
            assert_eq!(
                (
                    association.fca_policy_id.as_str(),
                    association.network_resource_id.as_str(),
                    association.owner_account.as_str(),
                    association.association_mode.as_str()
                ),
                (
                    fca_policy_id.as_str(),
                    resource.id,
                    ACCOUNT,
                    expected_mode
                ),
                "case {case:?}: expected the association of {:?} to {fca_policy_id:?}, got \
                 {association:?}",
                resource.id
            );
        }
        assert!(
            reported_failures(case, &body).is_empty(),
            "case {case:?}: every resource could be taken, so nothing may be reported as a \
             failure: {body}"
        );

        // What the call STORED is what it reported: the slice every operation of this feature
        // reads holds exactly these associations.
        let mut expected: Vec<(String, String, String, String)> = reported
            .iter()
            .map(|association| {
                (
                    association.fca_policy_association_id.clone(),
                    association.fca_policy_id.clone(),
                    association.network_resource_id.clone(),
                    association.association_mode.clone(),
                )
            })
            .collect();
        expected.sort();
        let mut held = held_associations(&engine);
        held.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: the store must hold exactly the associations the call reported"
        );

        // RULE 2 — the round trip: the resources now answer to a policy, so a second call naming
        // them reports each as already associated and adds nothing.
        let (status, body) = associate(&router, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a repeat is answered rather than refused, got {status} with body \
             {body}"
        );
        assert!(
            reported_associations(case, &body).is_empty(),
            "case {case:?}: a repeat associates nothing, got {body}"
        );
        let repeated = reported_failures(case, &body);
        let expected_failures: Vec<(String, String, String)> = row
            .resources
            .iter()
            .map(|resource| {
                (
                    resource.id.to_string(),
                    FLEX_COST_ALLOCATION_FAILURE_RESOURCE_ALREADY_ASSOCIATED.to_string(),
                    format!(
                        "The resource {} already has an active association with policy \
                         {fca_policy_id}.",
                        resource.id
                    ),
                )
            })
            .collect();
        assert_eq!(
            repeated, expected_failures,
            "case {case:?}: every resource must be reported as already associated"
        );
        let mut still_held = held_associations(&engine);
        still_held.sort();
        assert_eq!(
            still_held, expected,
            "case {case:?}: a repeat must store nothing more"
        );
    }
}

/// RULE 2 — a resource the policy cannot take is reported as a batch item, and the resources
/// beside it in the same call are associated all the same.
#[tokio::test]
async fn a_resource_the_policy_cannot_take_is_reported_as_an_item() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router, "natgw").await;
    let case = "one gateway beside an instance id, a value that is no id at all and another \
                account's scope";

    let params: Vec<Param> = [
        param("FcaPolicyId", &fca_policy_id),
        param("NetworkResourceIds.1", NAT_GATEWAY),
        // An id of another resource type: "the resource type doesn't match the policy".
        param("NetworkResourceIds.2", "i-0123456789abcdef0"),
        // A value outside the EC2 id form altogether: "the resource ID is malformed".
        param("NetworkResourceIds.3", "not-a-resource"),
        // "The scope is an account other than yours."
        param("NetworkResourceScope.ResourceType", "account"),
        param("NetworkResourceScope.ResourceIds.1", "123456789012"),
    ]
    .into_iter()
    .collect();
    let (status, body) = associate(&router, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a batch item is not a refusal, got {status} with body {body}"
    );

    let reported = reported_associations(case, &body);
    assert_eq!(
        reported
            .iter()
            .map(|association| association.network_resource_id.as_str())
            .collect::<Vec<_>>(),
        vec![NAT_GATEWAY],
        "case {case:?}: only the resource the policy applies to is associated, got {reported:?}"
    );

    let failures = reported_failures(case, &body);
    assert_eq!(
        failures
            .iter()
            .map(|(resource_id, code, _reason)| (resource_id.as_str(), code.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("i-0123456789abcdef0", FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE),
            ("not-a-resource", FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE),
            ("123456789012", FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE),
        ],
        "case {case:?}: every resource the policy cannot take carries the invalid-resource code, \
         got {failures:?}"
    );
    for (resource_id, _code, reason) in &failures {
        assert!(
            reason.contains(resource_id),
            "case {case:?}: the reason must name the resource it is about, got {reason:?}"
        );
    }

    let held = held_associations(&engine);
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: only the one resource that was taken is stored, got {held:?}"
    );
}

/// RULE 3 — a `ClientToken` makes the call idempotent: the same token answers the associations it
/// first made and stores nothing more, and the same token with a DIFFERENT request is refused.
#[tokio::test]
async fn a_client_token_replays_the_associations_it_made() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router, "natgw").await;
    let other_policy_id = create_policy(&router, "natgw").await;
    let token = "one-association-request";

    let params: Vec<Param> = vec![
        param("FcaPolicyId", &fca_policy_id),
        param("NetworkResourceIds.1", NAT_GATEWAY),
        param("ClientToken", token),
    ];
    let (status, body) = associate(&router, &params).await;
    assert_eq!(status, 200, "the first call must succeed, got body {body}");
    let first = reported_associations("the first call", &body);

    let (status, body) = associate(&router, &params).await;
    assert_eq!(status, 200, "a replay must succeed, got body {body}");
    assert_eq!(
        reported_associations("the replay", &body),
        first,
        "a replayed token must answer the associations it first made: {body}"
    );
    assert!(
        reported_failures("the replay", &body).is_empty(),
        "every association the token made was stored, so a replay reports no failure: {body}"
    );
    assert_eq!(
        held_associations(&engine).len(),
        1,
        "a replay must store nothing more"
    );

    // The same token for a DIFFERENT request names associations the caller did not ask for —
    // another policy, and a wider or a narrower set of resources than the one it was given with.
    let different_requests: Vec<(&str, Vec<Param>)> = vec![
        (
            "another policy under the same token",
            vec![
                param("FcaPolicyId", &other_policy_id),
                param("NetworkResourceIds.1", ANOTHER_NAT_GATEWAY),
                param("ClientToken", token),
            ],
        ),
        (
            "a wider set of resources under the same token",
            vec![
                param("FcaPolicyId", &fca_policy_id),
                param("NetworkResourceIds.1", NAT_GATEWAY),
                param("NetworkResourceIds.2", ANOTHER_NAT_GATEWAY),
                param("ClientToken", token),
            ],
        ),
        (
            "a narrower set of resources under the same token",
            vec![
                param("FcaPolicyId", &fca_policy_id),
                param("NetworkResourceIds.1", ANOTHER_NAT_GATEWAY),
                param("ClientToken", token),
            ],
        ),
        (
            "the same resource named another way under the same token",
            vec![
                param("FcaPolicyId", &fca_policy_id),
                param("NetworkResourceScope.ResourceType", "vpc"),
                param("NetworkResourceScope.ResourceIds.1", NAT_GATEWAY),
                param("ClientToken", token),
            ],
        ),
    ];
    for (case, params) in different_requests {
        let (status, body) = associate(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token replayed with another request is refused, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            IDEMPOTENT_PARAMETER_MISMATCH,
            "case {case:?}: expected the idempotency refusal, got {body}"
        );
        assert_eq!(
            held_associations(&engine).len(),
            1,
            "case {case:?}: a refused replay must store nothing"
        );
    }

    // A different token is a different request, so it associates the resource it names.
    let second_token: Vec<Param> = vec![
        param("FcaPolicyId", &fca_policy_id),
        param("NetworkResourceIds.1", ANOTHER_NAT_GATEWAY),
        param("ClientToken", "another-association-request"),
    ];
    let (status, body) = associate(&router, &second_token).await;
    assert_eq!(status, 200, "a fresh token must be served, got body {body}");
    assert_eq!(
        held_associations(&engine).len(),
        2,
        "a fresh token stores the association it made: {body}"
    );
}

/// One refusal row: the request, the code EC2 answers it with, and the sentence it carries.
struct Refusal {
    case: &'static str,
    params: Vec<Param>,
    code: &'static str,
    says: String,
}

/// RULE 3 — every request a rule refuses answers EC2's own code and sentence, and stores nothing.
#[tokio::test]
async fn a_request_a_rule_refuses_stores_nothing() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router, "natgw").await;

    // The id space: a value outside the form `FlexCostAllocationPolicyId`'s own pattern
    // publishes (`^fcap-[a-f0-9]{17}$`) is no id this account was ever issued, whatever makes it
    // so — too few digits, too many, a digit outside lowercase hexadecimal, or another kind's
    // prefix.
    let mut rows: Vec<Refusal> = [
        "fcap-0a1b2c3d4e5f6071",
        "fcap-0a1b2c3d4e5f607180",
        "fcap-0A1B2C3D4E5F60718",
        "fcap-0a1b2c3d4e5f6071g",
        "nat-0a1b2c3d4e5f60718",
    ]
    .into_iter()
    .map(|fca_policy_id| Refusal {
        case: "a value that is no flex cost allocation policy id",
        params: vec![
            param("FcaPolicyId", fca_policy_id),
            param("NetworkResourceIds.1", NAT_GATEWAY),
        ],
        code: INVALID_FLEX_COST_ALLOCATION_POLICY_ID_MALFORMED,
        says: format!("Invalid flex-cost-allocation-policy id: {fca_policy_id}"),
    })
    .collect();

    let absent = format!("fcap-{}", "0".repeat(17));
    rows.push(Refusal {
        case: "an id the account holds no policy for",
        params: vec![
            param("FcaPolicyId", &absent),
            param("NetworkResourceIds.1", NAT_GATEWAY),
        ],
        code: INVALID_FLEX_COST_ALLOCATION_POLICY_ID_NOT_FOUND,
        says: format!("The flex-cost-allocation-policy ID '{absent}' does not exist"),
    });
    rows.push(Refusal {
        case: "a request naming no resource at all",
        params: vec![param("FcaPolicyId", &fca_policy_id)],
        code: MISSING_PARAMETER,
        says: "Either NetworkResourceIds or NetworkResourceScope must be specified".to_string(),
    });

    // One resource past the most a single call may name, split across the two members so each
    // list stays inside its own `@length`: the resources they name TOGETHER are too many.
    let mut too_many: Vec<Param> = vec![param("FcaPolicyId", &fca_policy_id)];
    let gateways: Vec<String> = (1..=MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES)
        .map(|ordinal| format!("nat-{ordinal:017x}"))
        .collect();
    too_many.extend(indexed(
        "NetworkResourceIds",
        &gateways.iter().map(String::as_str).collect::<Vec<_>>(),
    ));
    too_many.push(param("NetworkResourceScope.ResourceType", "vpc"));
    too_many.push(param(
        "NetworkResourceScope.ResourceIds.1",
        "vpc-0a1b2c3d4e5f60718",
    ));
    rows.push(Refusal {
        case: "one resource past the most a single call may name",
        params: too_many,
        code: INVALID_PARAMETER_COMBINATION,
        says: format!(
            "The request names {} distinct network resources, above the maximum of \
             {MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES} a single request can associate",
            MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES + 1
        ),
    });

    // One entry past the count the member's own `@length` publishes, which EC2 states as the
    // size the request sent beside the maximum.
    let past_the_list: Vec<String> = (1..=MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES + 1)
        .map(|ordinal| format!("nat-{ordinal:017x}"))
        .collect();
    let mut over_long: Vec<Param> = vec![param("FcaPolicyId", &fca_policy_id)];
    over_long.extend(indexed(
        "NetworkResourceIds",
        &past_the_list.iter().map(String::as_str).collect::<Vec<_>>(),
    ));
    rows.push(Refusal {
        case: "a resource list past its own published count",
        params: over_long,
        code: INVALID_PARAMETER_VALUE,
        says: format!(
            "Value (list size {} exceeds maximum of \
             {MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES}) for parameter NetworkResourceIds \
             is invalid.",
            MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES + 1
        ),
    });

    // The same bound on the list NESTED in the scope member: EC2 names the member at fault on its
    // own, not the path from the request's root to it.
    let past_the_scope: Vec<String> = (1..=MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES + 1)
        .map(|ordinal| format!("vpc-{ordinal:017x}"))
        .collect();
    let mut over_long_scope: Vec<Param> = vec![
        param("FcaPolicyId", &fca_policy_id),
        param("NetworkResourceScope.ResourceType", "vpc"),
    ];
    over_long_scope.extend(indexed(
        "NetworkResourceScope.ResourceIds",
        &past_the_scope.iter().map(String::as_str).collect::<Vec<_>>(),
    ));
    rows.push(Refusal {
        case: "a scope resource list past its own published count",
        params: over_long_scope,
        code: INVALID_PARAMETER_VALUE,
        says: format!(
            "Value (list size {} exceeds maximum of \
             {MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES}) for parameter ResourceIds is \
             invalid.",
            MAX_FLEX_COST_ALLOCATION_ASSOCIATION_RESOURCES + 1
        ),
    });

    let held_before = held_associations(&engine);
    for row in rows {
        let case = row.case;
        let (status, body) = associate(&router, &row.params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {case:?}: expected the code {:?}, got {code:?} from {body}",
            row.code
        );
        let message = error_message(&body);
        assert!(
            message.contains(&row.says),
            "case {case:?}: expected a message carrying {:?}, got {message:?}",
            row.says
        );
        assert_eq!(
            held_associations(&engine),
            held_before,
            "case {case:?}: a refused request must store nothing"
        );
    }
}

/// RULE 3 — a policy already holding every association it may hold cannot take another: the
/// ceiling is a fact of the policy, so it refuses the call rather than being reported per
/// resource.
#[tokio::test]
async fn a_policy_at_its_association_ceiling_takes_no_more() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router, "natgw").await;

    // Seeded through the store's own writer, the one every operation of this feature shares, so
    // the ceiling is asked of the associations a reader of the store reports.
    {
        let state = engine.state::<Ec2State>();
        let mut store = state.lock();
        for ordinal in 1..=MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS {
            store.insert_flex_cost_allocation_policy_association(
                &fca_policy_id,
                &format!("nat-{ordinal:017x}"),
                FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
                SystemTime::now(),
            );
        }
    }
    let held_before = held_associations(&engine);
    assert_eq!(
        held_before.len(),
        MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS,
        "the policy must start at its ceiling"
    );

    let case = "one association past the policy's ceiling";
    let params: Vec<Param> = vec![
        param("FcaPolicyId", &fca_policy_id),
        param("NetworkResourceIds.1", NAT_GATEWAY),
    ];
    let (status, body) = associate(&router, &params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        RESOURCE_LIMIT_EXCEEDED,
        "case {case:?}: expected the ceiling's own code, got {body}"
    );
    let message = error_message(&body);
    assert!(
        message.contains(&format!(
            "Flex cost allocation policy {fca_policy_id} holds \
             {MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS} of at most \
             {MAX_FLEX_COST_ALLOCATION_POLICY_ASSOCIATIONS} active associations"
        )),
        "case {case:?}: the refusal must state the policy and its ceiling, got {message:?}"
    );
    assert_eq!(
        held_associations(&engine),
        held_before,
        "case {case:?}: a refused request must store nothing"
    );

    // A resource that is already associated is not a new association, so the same call under the
    // ceiling is answered rather than refused: the ceiling counts what WOULD be stored.
    let (status, body) = associate(
        &router,
        &[
            param("FcaPolicyId", &fca_policy_id),
            param("NetworkResourceIds.1", "nat-00000000000000001"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a resource the policy already holds adds nothing, so the ceiling does not refuse it: \
         {status} with body {body}"
    );
}

/// RULE 3 — `DryRun` is answered ahead of the request's own parameters: a dry run naming a policy
/// the account does not hold, and one naming no resource at all, both carry the flag's verdict,
/// and nothing is stored.
#[tokio::test]
async fn dry_run_is_answered_ahead_of_the_parameters() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router, "natgw").await;

    let rows: Vec<(&str, Vec<Param>)> = vec![
        (
            "a dry run of a request that would have worked",
            vec![
                param("FcaPolicyId", &fca_policy_id),
                param("NetworkResourceIds.1", NAT_GATEWAY),
                param("DryRun", "true"),
            ],
        ),
        (
            "a dry run naming a policy the account does not hold",
            vec![
                param("FcaPolicyId", &format!("fcap-{}", "0".repeat(17))),
                param("NetworkResourceIds.1", NAT_GATEWAY),
                param("DryRun", "true"),
            ],
        ),
        (
            "a dry run naming no resource at all",
            vec![
                param("FcaPolicyId", &fca_policy_id),
                param("DryRun", "true"),
            ],
        ),
    ];

    for (case, params) in rows {
        let (status, body) = associate(&router, &params).await;
        assert_eq!(
            status, DRY_RUN_OPERATION_STATUS,
            "case {case:?}: expected HTTP {DRY_RUN_OPERATION_STATUS}, got {status} with body \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            DRY_RUN_OPERATION,
            "case {case:?}: expected the dry-run verdict, got {body}"
        );
    }

    assert!(
        held_associations(&engine).is_empty(),
        "a dry run must store nothing whichever answer it draws"
    );
}
