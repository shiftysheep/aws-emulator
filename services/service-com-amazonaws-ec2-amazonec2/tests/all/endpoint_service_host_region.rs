// SPDX-License-Identifier: CC0-1.0

//! The Region a VPC endpoint service is HOSTED in, among the Regions it is offered from, driven
//! over `ec2Query` (README.md / OPERATIONS.md "Wire protocol") and read back through
//! `DescribeVpcEndpointServiceConfigurations`.
//!
//! The rule under test: **a service configuration is always offered from the Region it is hosted
//! in — that Region is among its `SupportedRegions` from the create on, whether or not the request
//! named it — and a modify that would take it away is refused with EC2's `InvalidParameterValue`,
//! leaving every Region the service was offered from exactly as it was.**
//!
//! The grounds. "The Regions from which service consumers can access the service"
//! (`smithy_query(query="doc",shape="CreateVpcEndpointServiceConfigurationRequest",member="SupportedRegions")`)
//! is what the member holds, and a service is reached in the Region its load balancers are in:
//! that Region is where an endpoint to it is created, which is why
//! `ServiceConfiguration$RemoteAccessEnabled` is "whether consumers can access the service from a
//! Region OTHER than the Region where the service is hosted" — a distinction that presupposes the
//! host Region is one of them. The model states no dependency between the host Region and the
//! `AddSupportedRegions`/`RemoveSupportedRegions` lists, so the handler is the only gate.
//!
//! The rows differ along what the rule generalises over: whether the create names further Regions
//! at all, whether it names the host Region itself (which is already there, so it is held once),
//! how many Regions it names, and whether a later removal names the host Region alone, beside
//! another Region, or only Regions that are not the host's — which is applied.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, indexed};
use super::wire::{child_text, document, param, Param};

/// The Region every call here is signed for, which is therefore the Region every service
/// configured here is HOSTED in.
const REGION: &str = "eu-central-1";

/// EC2's code for a parameter the service cannot use.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The ARN of the Network Load Balancer `name` — a resource of another service, so only ever a
/// well-formed ARN here.
fn network_load_balancer_arn(name: &str) -> String {
    format!(
        "arn:aws:elasticloadbalancing:{REGION}:{account}:loadbalancer/net/{name}/0123456789abcdef",
        account = engine::emulator_account_id(),
    )
}

/// Configure one endpoint service offered from `regions` beside the Region hosting it, and answer
/// the `ServiceId` the create minted.
async fn create_service(case: &str, router: &MultiServiceRouter, regions: &[&str]) -> String {
    let arn = network_load_balancer_arn("host-region");
    let mut params = vec![
        param("NetworkLoadBalancerArn.1", &arn),
        param("AcceptanceRequired", "true"),
    ];
    params.extend(indexed("SupportedRegion", regions));
    let body = ok(
        case,
        router,
        "CreateVpcEndpointServiceConfiguration",
        &params,
    )
    .await;
    element(&body, "serviceId").unwrap_or_else(|| panic!("case {case:?}: no <serviceId> in {body}"))
}

/// The Regions the described configuration reports, in the order it reports them.
async fn offered_from(case: &str, router: &MultiServiceRouter, service_id: &str) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeVpcEndpointServiceConfigurations",
        &[param("ServiceId.1", service_id)],
    )
    .await;
    let parsed = document(case, &body);
    let Some(set) = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "supportedRegionSet")
    else {
        return Vec::new();
    };
    set.children()
        .filter(|item| item.is_element())
        .filter_map(|item| child_text(item, "region"))
        .collect()
}

/// One row: the Regions the create names beside the host's, and the Regions the configuration
/// must then be offered from.
struct Row {
    case: &'static str,
    created_with: &'static [&'static str],
    offered_from: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a create naming no Region at all",
        created_with: &[],
        offered_from: &[REGION],
    },
    Row {
        case: "a create naming the Region hosting the service",
        created_with: &[REGION],
        offered_from: &[REGION],
    },
    Row {
        case: "a create naming one other Region",
        created_with: &["us-east-1"],
        offered_from: &[REGION, "us-east-1"],
    },
    Row {
        case: "a create naming the host Region beside two others",
        created_with: &["us-east-1", REGION, "ap-southeast-2"],
        offered_from: &[REGION, "us-east-1", "ap-southeast-2"],
    },
];

/// RULE: a new service configuration is offered from the Region hosting it and from every further
/// Region the create named, each named once.
#[tokio::test]
async fn a_new_service_is_offered_from_the_region_hosting_it() {
    for row in ROWS {
        let case = row.case;
        let router = super::ec2_query::emulator().0;
        let service_id = create_service(case, &router, row.created_with).await;
        let offered = offered_from(case, &router, &service_id).await;
        assert_eq!(
            offered,
            row.offered_from
                .iter()
                .map(|region| (*region).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the host Region beside the Regions the create named, got \
             {offered:?}"
        );
        // "Indicates whether consumers can access the service from a Region other than the Region
        // where the service is hosted": the host Region alone is no such Region.
        let body = ok(
            case,
            &router,
            "DescribeVpcEndpointServiceConfigurations",
            &[param("ServiceId.1", &service_id)],
        )
        .await;
        let reaches_further = row
            .created_with
            .iter()
            .any(|region| *region != REGION)
            .to_string();
        assert_eq!(
            element(&body, "remoteAccessEnabled").as_deref(),
            Some(reaches_further.as_str()),
            "case {case:?}: remote access is enabled exactly when another Region is offered, got \
             {body}"
        );
    }
}

/// One removal: what it takes away, and whether the service may be left without it.
struct RemovalRow {
    case: &'static str,
    /// The Regions the create names beside the host's.
    created_with: &'static [&'static str],
    /// The Regions `RemoveSupportedRegions` names.
    remove: &'static [&'static str],
    /// The Regions the configuration must be offered from afterwards — unchanged for a removal
    /// that is refused.
    offered_from: &'static [&'static str],
    /// Whether the removal is applied, as opposed to refused.
    applied: bool,
}

const REMOVAL_ROWS: &[RemovalRow] = &[
    RemovalRow {
        case: "the host Region removed on its own",
        created_with: &[],
        remove: &[REGION],
        offered_from: &[REGION],
        applied: false,
    },
    RemovalRow {
        case: "the host Region removed beside a Region the service is offered from",
        created_with: &["us-east-1"],
        remove: &["us-east-1", REGION],
        offered_from: &[REGION, "us-east-1"],
        applied: false,
    },
    RemovalRow {
        case: "the host Region removed beside a Region the service is not offered from",
        created_with: &[],
        remove: &[REGION, "us-east-1"],
        offered_from: &[REGION],
        applied: false,
    },
    // A removal that leaves the host Region standing is applied, host Region and all.
    RemovalRow {
        case: "one Region beside the host's removed",
        created_with: &["us-east-1", "ap-southeast-2"],
        remove: &["us-east-1"],
        offered_from: &[REGION, "ap-southeast-2"],
        applied: true,
    },
    RemovalRow {
        case: "every Region beside the host's removed",
        created_with: &["us-east-1", "ap-southeast-2"],
        remove: &["us-east-1", "ap-southeast-2"],
        offered_from: &[REGION],
        applied: true,
    },
];

/// RULE: a modify may not take the host Region away, and a refused modify changes no Region at
/// all.
#[tokio::test]
async fn the_region_hosting_a_service_cannot_be_removed_from_it() {
    for row in REMOVAL_ROWS {
        let case = row.case;
        let router = super::ec2_query::emulator().0;
        let service_id = create_service(case, &router, row.created_with).await;

        let mut params = vec![param("ServiceId", &service_id)];
        params.extend(indexed("RemoveSupportedRegion", row.remove));
        let (status, body) = call(&router, "ModifyVpcEndpointServiceConfiguration", &params).await;
        if row.applied {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the removal to be served, got {status} with body {body}"
            );
        } else {
            assert_eq!(
                (status, super::ec2_query::error_code(&body).as_str()),
                (400, INVALID_PARAMETER),
                "case {case:?}: expected 400 {INVALID_PARAMETER}, got {status} with body {body}"
            );
            assert!(
                body.contains(REGION),
                "case {case:?}: expected the refusal to name the Region hosting the service, got \
                 {body}"
            );
        }
        let offered = offered_from(case, &router, &service_id).await;
        assert_eq!(
            offered,
            row.offered_from
                .iter()
                .map(|region| (*region).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the service offered from {:?} afterwards, got {offered:?}",
            row.offered_from
        );
    }
}
