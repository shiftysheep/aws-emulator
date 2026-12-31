// SPDX-License-Identifier: CC0-1.0

//! THE RULE: EC2 resolves the resource a request NAMES — the form of its id, then whether the
//! account holds anything under it — BEFORE it answers for the request's own parameter values.
//! So a request that both names a resource that does not exist and breaks one of the rules the
//! MODEL declares is refused with that resource's own `Invalid<Kind>ID.NotFound`, naming the id
//! as the request sent it, rather than with the parameter constraint.
//!
//! Driven over the wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded`
//! POST answered with XML).
//!
//! Why the order matters to a client: `NotFound` is the signal a reconciler branches on to
//! decide whether a resource has to be created, re-resolved or waited for. Told instead that
//! one of its parameters is invalid, it fixes a parameter that was never wrong and retries the
//! same absent id forever — and, the id never being echoed, its operator cannot even tell which
//! id was stale.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH RULE the request breaks — a value outside a declared enum catalog on a top-level
//!   member and on a member of a NESTED structure, a list LONGER than its `@length` publishes, a
//!   `@required` member the request left out, and a page size outside its member's `@range`;
//! * WHICH RESOURCE the request names — an instance, a batch of instances, a transit gateway, a
//!   transit gateway attachment, a transit gateway route table and an IPAM pool, each refused
//!   with its own code and its own sentence;
//! * WHICH OPERATION carries it: two creates, a modification, two batches and two reads.
//!
//! And the counter-test holds the rest of the behaviour in place: with a resource the account
//! REALLY holds, every one of those requests is refused for the rule it breaks, in the code the
//! request boundary answers for that rule — so what the rows above reorder is the resolution and
//! not the rule.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The status every refusal here carries: a fault of the request.
const REFUSAL: u16 = 400;

/// The code the request boundary answers for a value outside the CATALOG a member declares,
/// which is what the rows below show the resource resolution standing in front of: EC2's own
/// code for a parameter carrying a value the service cannot use.
const BOUNDARY_VALIDATION_ERROR: &str = "InvalidParameterValue";

/// The code it answers for a LIST longer than the `@length` its member declares, which this
/// service states no wording of its own for.
const BOUNDARY_LIST_BOUND: &str = "ValidationError";

/// The code it answers for a `@required` member the request left out, as this service words one.
const BOUNDARY_MISSING_MEMBER: &str = "MissingParameter";

/// The code this service answers for a page size below the range its member publishes.
const BOUNDARY_INVALID_MAX_RESULTS: &str = "InvalidMaxResults";

/// An instance id of the long form EC2 issues that this account holds no instance under.
const ABSENT_INSTANCE: &str = "i-0abcdef0123456789";

/// Another one, for the row that writes a batch's entries out of order.
const SECOND_ABSENT_INSTANCE: &str = "i-0123456789abcdefa";

/// A transit gateway id of that form this account holds no gateway under.
const ABSENT_TRANSIT_GATEWAY: &str = "tgw-0fedcba987654321f";

/// A transit gateway attachment id of that form this account holds no attachment under.
const ABSENT_ATTACHMENT: &str = "tgw-attach-0fedcba987654321f";

/// A transit gateway route table id of that form this account holds no table under.
const ABSENT_ROUTE_TABLE: &str = "tgw-rtb-0abcdef0123456789";

/// An IPAM pool id of that form this account holds no pool under.
const ABSENT_IPAM_POOL: &str = "ipam-pool-0abcdef0123456789";

/// How many entries the standby-detection batches take at most: the `@length` of
/// `InstanceIdUpdateStringList`
/// (`smithy_query(query="operation",operation="DisableInstanceSqlHaStandbyDetections")`).
const SQL_HA_BATCH_LIMIT: usize = 30;

/// The AMI id the one launch here names. `RunInstances` only has to accept the id; which image
/// an instance ran from has no bearing on any resolution.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// Which resource a request names, and so which resolution answers for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resource {
    /// An instance, named one at a time or as a batch.
    Instance,
    /// A transit gateway.
    TransitGateway,
    /// A transit gateway attachment.
    Attachment,
    /// A transit gateway route table.
    RouteTable,
    /// An IPAM pool.
    IpamPool,
}

/// One request: the operation, the fields it carries, the resource it names, and the code the
/// request BOUNDARY answers it once that resource resolves.
struct Row {
    /// What makes this row a different input.
    case: &'static str,
    /// The operation the request names.
    action: &'static str,
    /// The fields the request carries beside `Action`, built around the id the row names.
    params: Vec<(String, String)>,
    /// The resource the request names.
    resource: Resource,
    /// The `<Code>` the boundary answers for the rule this row breaks, which is what the
    /// request earns once the resource it names resolves.
    boundary_code: &'static str,
}

/// A `(name, value)` form field.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

/// The entries a batch request carries, all naming `instance_id`, one past the published bound.
fn one_past_the_batch_limit(instance_id: &str) -> Vec<(String, String)> {
    (1..=SQL_HA_BATCH_LIMIT + 1)
        .map(|index| p(&format!("InstanceId.{index}"), instance_id))
        .collect()
}

/// Every request of the table, naming `instance`, `transit_gateway`, `attachment`,
/// `route_table` and `ipam_pool` — whether those resolve is what the two tests differ in.
fn rows(
    instance: &str,
    transit_gateway: &str,
    attachment: &str,
    route_table: &str,
    ipam_pool: &str,
) -> Vec<Row> {
    vec![
        Row {
            case: "a SIP modification task with a setting outside its nested catalog",
            action: "CreateMacSystemIntegrityProtectionModificationTask",
            params: vec![
                p("InstanceId", instance),
                p("MacSystemIntegrityProtectionStatus", "disabled"),
                // A member of the NESTED configuration structure, outside the
                // `MacSystemIntegrityProtectionSettingStatus` catalog, which
                // `smithy_query(query="shape",shape="MacSystemIntegrityProtectionSettingStatus")`
                // publishes as `enabled` and `disabled`.
                p(
                    "MacSystemIntegrityProtectionConfiguration.DebuggingRestrictions",
                    "partial",
                ),
            ],
            resource: Resource::Instance,
            boundary_code: BOUNDARY_VALIDATION_ERROR,
        },
        Row {
            case: "a CPU options modification with a nested-virtualization value outside its \
                   catalog",
            action: "ModifyInstanceCpuOptions",
            params: vec![
                p("InstanceId", instance),
                // `NestedVirtualizationSpecification` publishes `enabled` and `disabled`.
                p("NestedVirtualization", "on"),
            ],
            resource: Resource::Instance,
            boundary_code: BOUNDARY_VALIDATION_ERROR,
        },
        Row {
            case: "a standby-detection disable one entry past the published list bound",
            action: "DisableInstanceSqlHaStandbyDetections",
            params: one_past_the_batch_limit(instance),
            resource: Resource::Instance,
            boundary_code: BOUNDARY_LIST_BOUND,
        },
        Row {
            case: "a standby-detection enable one entry past the published list bound",
            action: "EnableInstanceSqlHaStandbyDetections",
            params: one_past_the_batch_limit(instance),
            resource: Resource::Instance,
            boundary_code: BOUNDARY_LIST_BOUND,
        },
        Row {
            case: "a VPN concentrator create with a type outside its catalog",
            action: "CreateVpnConcentrator",
            params: vec![
                p("TransitGatewayId", transit_gateway),
                // `VpnConcentratorType` publishes `ipsec.1` alone.
                p("Type", "ipsec.2"),
            ],
            resource: Resource::TransitGateway,
            boundary_code: BOUNDARY_VALIDATION_ERROR,
        },
        Row {
            case: "a VPN concentrator create naming no type at all",
            action: "CreateVpnConcentrator",
            // `Type` is `@required`, so this request is one the boundary refuses for the
            // member it left out.
            params: vec![p("TransitGatewayId", transit_gateway)],
            resource: Resource::TransitGateway,
            boundary_code: BOUNDARY_MISSING_MEMBER,
        },
        Row {
            case: "a NAT configuration modification with a system-route value outside its catalog",
            action: "ModifyTransitGatewayAttachmentNatConfiguration",
            params: vec![
                p("TransitGatewayAttachmentId", attachment),
                // `TransitGatewayAttachmentNatSystemRouteSupportValue` publishes `enable` and
                // `disable`.
                p("NatSystemRouteSupport", "enabled"),
            ],
            resource: Resource::Attachment,
            boundary_code: BOUNDARY_VALIDATION_ERROR,
        },
        Row {
            case: "a route search with no filter at all",
            action: "SearchTransitGatewayRoutes",
            // `Filters` is `@required` on this operation.
            params: vec![p("TransitGatewayRouteTableId", route_table)],
            resource: Resource::RouteTable,
            boundary_code: BOUNDARY_MISSING_MEMBER,
        },
        Row {
            case: "an allocations read with a page size below the published floor",
            action: "GetIpamPoolAllocations",
            // `GetIpamPoolAllocationsMaxResults` publishes the range 1000..100000.
            params: vec![p("IpamPoolId", ipam_pool), p("MaxResults", "5")],
            resource: Resource::IpamPool,
            boundary_code: BOUNDARY_INVALID_MAX_RESULTS,
        },
    ]
}

/// The `(code, sentence)` the resolution of `resource` answers when the id the row named
/// resolves to nothing: each resource kind's own refusal, spelled here independently of the
/// service so the suite pins the WIRE text.
fn unresolved_refusal(resource: Resource) -> (&'static str, String) {
    match resource {
        Resource::Instance => (
            "InvalidInstanceID.NotFound",
            format!("The instance ID '{ABSENT_INSTANCE}' does not exist"),
        ),
        Resource::TransitGateway => (
            "InvalidTransitGatewayID.NotFound",
            format!("The transit-gateway ID '{ABSENT_TRANSIT_GATEWAY}' does not exist"),
        ),
        Resource::Attachment => (
            "InvalidTransitGatewayAttachmentID.NotFound",
            format!("The transit-gateway-attachment ID '{ABSENT_ATTACHMENT}' does not exist"),
        ),
        Resource::RouteTable => (
            ec2::state::INVALID_ROUTE_TABLE_ID_NOT_FOUND,
            format!(
                "Transit Gateway Route Table {ABSENT_ROUTE_TABLE} was deleted or does not exist."
            ),
        ),
        Resource::IpamPool => (
            "InvalidIpamPoolId.NotFound",
            format!("The ipam-pool ID '{ABSENT_IPAM_POOL}' does not exist"),
        ),
    }
}

/// RULE: the resource the request names is resolved first, so every one of these requests is
/// refused with that resource's own `NotFound` rather than with the rule it also breaks.
#[tokio::test]
async fn the_resource_a_request_names_is_resolved_before_the_rules_the_model_declares() {
    let (router, _engine) = emulator();

    for row in rows(
        ABSENT_INSTANCE,
        ABSENT_TRANSIT_GATEWAY,
        ABSENT_ATTACHMENT,
        ABSENT_ROUTE_TABLE,
        ABSENT_IPAM_POOL,
    ) {
        let (code, message) = unresolved_refusal(row.resource);
        let (status, body) = call(&router, REGION, row.action, &row.params).await;
        assert_eq!(
            status, REFUSAL,
            "case {:?}: expected HTTP {REFUSAL}, got {status} with body {body}",
            row.case
        );
        let actual = error_code(&body);
        assert_eq!(
            actual, code,
            "case {:?}: expected the code {code:?}, got {actual:?} in {body}",
            row.case
        );
        let actual = error_message(&body);
        assert_eq!(
            actual, message,
            "case {:?}: expected {message:?}, got {actual:?}",
            row.case
        );
    }
}

/// RULE, over the ORDER a batch writes its entries in: a flattened list is read by ASCENDING
/// INDEX whatever order the form fields sit in, and one resource gets one answer however many
/// times the request names it — so the refusal names the first id of the LIST rather than the
/// first field of the request, which is the id the operation's own handler would name.
#[tokio::test]
async fn a_batch_is_resolved_in_the_order_its_list_states_the_entries() {
    let case = "a batch whose second entry is written first";
    let (router, _engine) = emulator();

    // The second entry first, the first entry after it, and the rest repeats of the first — one
    // entry past the published bound, so this is a request the boundary refuses for the list.
    let mut params = vec![
        p("InstanceId.2", SECOND_ABSENT_INSTANCE),
        p("InstanceId.1", ABSENT_INSTANCE),
    ];
    for index in 3..=SQL_HA_BATCH_LIMIT + 1 {
        params.push(p(&format!("InstanceId.{index}"), ABSENT_INSTANCE));
    }

    let (status, body) = call(
        &router,
        REGION,
        "DisableInstanceSqlHaStandbyDetections",
        &params,
    )
    .await;
    assert_eq!(
        status, REFUSAL,
        "case {case:?}: expected HTTP {REFUSAL}, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "InvalidInstanceID.NotFound",
        "case {case:?}: expected InvalidInstanceID.NotFound, got {code:?} in {body}"
    );
    let message = error_message(&body);
    let expected = format!("The instance ID '{ABSENT_INSTANCE}' does not exist");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// RULE, the other half: once the resource RESOLVES there is nothing to report about it, so the
/// very same requests are refused for the rule they break, in the code the request boundary
/// answers for it and in a sentence that names no resource at all.
#[tokio::test]
async fn a_resource_that_resolves_leaves_the_rule_the_request_breaks_to_answer() {
    let (router, _engine) = emulator();
    let instance = launched_instance(&router).await;
    let transit_gateway = transit_gateway(&router).await;
    let attachment = concentrator_attachment(&router, &transit_gateway).await;
    let route_table = route_table(&router).await;
    let ipam_pool = ipam_pool(&router).await;

    for row in rows(
        &instance,
        &transit_gateway,
        &attachment,
        &route_table,
        &ipam_pool,
    ) {
        let (status, body) = call(&router, REGION, row.action, &row.params).await;
        assert_eq!(
            status, REFUSAL,
            "case {:?}: expected HTTP {REFUSAL}, got {status} with body {body}",
            row.case
        );
        let actual = error_code(&body);
        assert_eq!(
            actual, row.boundary_code,
            "case {:?}: expected the code {:?}, got {actual:?} in {body}",
            row.case, row.boundary_code
        );
        // The sentence is about the RULE rather than about any resource: whichever rule the row
        // breaks, the refusal reports no resource that is not there.
        let message = error_message(&body);
        assert!(
            !message.contains("does not exist") && !message.contains("was deleted"),
            "case {:?}: expected the rule's own sentence, got {message:?}",
            row.case
        );
    }
}

/// One instance of the account, which every instance row of the counter-test names.
async fn launched_instance(router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", IMAGE_ID),
            p("InstanceType", mac_instance_type()),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "RunInstances must succeed, got {status} with body {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("the launch must report the instance it minted: {body}"))
}

/// A Mac instance type, read off the modelled `InstanceType` catalog rather than written here:
/// the SIP modification task is only created for "an Amazon EC2 Mac instance", so the one launch
/// of this suite is of a type that could carry one.
fn mac_instance_type() -> &'static str {
    ec2::state::offered_instance_types()
        .iter()
        .copied()
        .find(|instance_type| {
            ec2::state::is_mac_instance_family(ec2::state::instance_family_of(instance_type))
        })
        .expect("the model must declare a Mac instance type")
}

/// A transit gateway of the account.
async fn transit_gateway(router: &MultiServiceRouter) -> String {
    let (status, body) = call(router, REGION, "CreateTransitGateway", &[]).await;
    assert_eq!(
        status, 200,
        "CreateTransitGateway must succeed, got {status} with body {body}"
    );
    element(&body, "transitGatewayId")
        .unwrap_or_else(|| panic!("the create must report the gateway it minted: {body}"))
}

/// The default association route table a transit gateway create owes its gateway ("we create a
/// default transit gateway route table and use it as the default association route table" —
/// `CreateTransitGateway`).
async fn route_table(router: &MultiServiceRouter) -> String {
    let (status, body) = call(router, REGION, "CreateTransitGateway", &[]).await;
    assert_eq!(
        status, 200,
        "CreateTransitGateway must succeed, got {status} with body {body}"
    );
    element(&body, "associationDefaultRouteTableId")
        .unwrap_or_else(|| panic!("a gateway created with the documented defaults has one: {body}"))
}

/// A transit gateway attachment of the account: the one a VPN concentrator is reached through.
async fn concentrator_attachment(router: &MultiServiceRouter, transit_gateway: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateVpnConcentrator",
        &[p("TransitGatewayId", transit_gateway), p("Type", "ipsec.1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateVpnConcentrator must succeed, got {status} with body {body}"
    );
    element(&body, "transitGatewayAttachmentId")
        .unwrap_or_else(|| panic!("the create must report the attachment it minted: {body}"))
}

/// An IPAM pool of the account, in the private scope its IPAM create owes it.
async fn ipam_pool(router: &MultiServiceRouter) -> String {
    let (status, body) = call(router, REGION, "CreateIpam", &[]).await;
    assert_eq!(
        status, 200,
        "CreateIpam must succeed, got {status} with body {body}"
    );
    let scope_id = element(&body, "privateDefaultScopeId")
        .unwrap_or_else(|| panic!("the create must report a private scope: {body}"));
    let (status, body) = call(
        router,
        REGION,
        "CreateIpamPool",
        &[p("IpamScopeId", &scope_id), p("AddressFamily", "ipv4")],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateIpamPool must succeed, got {status} with body {body}"
    );
    element(&body, "ipamPoolId")
        .unwrap_or_else(|| panic!("the create must report the pool it minted: {body}"))
}
