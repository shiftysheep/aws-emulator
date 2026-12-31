// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ModifyVpcEndpointServicePermissions` and the read that reports what it
//! wrote, `DescribeVpcEndpointServicePermissions`, driven over `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a modify GRANTS and REVOKES one permission per principal and permission
//! type on one endpoint service of the account — "you can add or remove permissions for service
//! consumers … to connect to your endpoint service" — minting a permission id for every grant,
//! deriving the principal's type from the form of the principal itself, and leaving everything
//! else about the service, its connections and its other permissions exactly as it stands. A
//! request whose principal names nobody, whose permission type is not one the service can grant,
//! or whose service the account does not offer is refused with the EC2 code for its cause and
//! grants nothing.
//!
//! Each table row is a distinct input along what that rule generalises over: the form of the
//! principal (every member of the `PrincipalType` catalog, in two partitions), how many
//! principals one call names, which permission type they are granted under, which kind of load
//! balancer the service stands behind, and how many permissions a page holds.

use std::time::Instant;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INVALID_PARAMETER,
    INVALID_VPC_ENDPOINT_SERVICE_ID_MALFORMED, INVALID_VPC_ENDPOINT_SERVICE_ID_NOT_FOUND,
    PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT, PERMISSION_TYPE_VPC_ENDPOINT,
    PRINCIPAL_TYPE_ACCOUNT, PRINCIPAL_TYPE_ALL, PRINCIPAL_TYPE_ORGANIZATION_UNIT,
    PRINCIPAL_TYPE_ROLE, PRINCIPAL_TYPE_SERVICE, PRINCIPAL_TYPE_USER,
    VPC_ENDPOINT_SERVICE_PERMISSION_ID_PREFIX, VPC_ENDPOINT_STATE_AVAILABLE,
    VPC_ENDPOINT_STATE_PENDING_ACCEPTANCE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message, filters};
use super::wire::{Param, child_text, document, param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// An account other than the emulator's own, as a service consumer: the consumers of a service
/// are other accounts than the one offering it.
const CONSUMER_ACCOUNT: &str = "210987654321";

/// A second consumer account, so a row can differ in WHICH account it names.
const OTHER_CONSUMER_ACCOUNT: &str = "432109876543";

/// The code EC2 answers a request whose member value it cannot honour with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The code EC2 answers a request that left out a member it had to carry with.
const MISSING_PARAMETER: &str = "MissingParameter";

/// The HTTP status EC2 answers `DryRunOperation` with: the request was refused because a
/// precondition the CALLER set holds, not because it was malformed.
const DRY_RUN_STATUS: u16 = 412;

/// The code EC2 answers an authorized `DryRun` with.
const DRY_RUN_OPERATION: &str = "DryRunOperation";

/// The emulator the tests drive, with the engine beside it: one assertion asks the store itself
/// whether a deleted service left its permissions behind, which no operation reports.
fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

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

/// The ARN of the load balancer `name` of `kind` (`net` for a Network Load Balancer, `gwy` for a
/// Gateway Load Balancer), as a request that puts a service behind one carries it. A load
/// balancer is a resource of another service, so this is only ever a well-formed ARN here.
fn load_balancer_arn(kind: &str, name: &str) -> String {
    format!(
        "arn:aws:elasticloadbalancing:{REGION}:{account}:loadbalancer/{kind}/{name}/0123456789abcdef",
        account = engine::emulator_account_id(),
    )
}

/// Configure one endpoint service of the account behind a load balancer of `kind`, and answer its
/// `ServiceId`.
async fn configure_service(
    case: &str,
    router: &MultiServiceRouter,
    kind: &str,
    name: &str,
    acceptance_required: bool,
) -> String {
    let member = match kind {
        "gwy" => "GatewayLoadBalancerArn.1",
        _ => "NetworkLoadBalancerArn.1",
    };
    let body = ok(
        case,
        router,
        "CreateVpcEndpointServiceConfiguration",
        &[
            param(member, &load_balancer_arn(kind, name)),
            param("AcceptanceRequired", &acceptance_required.to_string()),
        ],
    )
    .await;
    element(&body, "serviceId")
        .unwrap_or_else(|| panic!("case {case:?}: a create reports the service it made: {body}"))
}

/// One permission as a reply or a read reports it.
#[derive(Clone, Debug, Eq, PartialEq)]
struct PermissionView {
    principal: String,
    principal_type: String,
    permission_type: String,
    service_id: String,
    service_permission_id: String,
}

/// Every permission reported anywhere in `body`, in the order it reported them.
///
/// Read through the XML parser rather than by string surgery, so each permission's own members
/// are read off the element that carries them: both the reply's `addedPrincipalSet` and the
/// read's `allowedPrincipals` report items of the same shape, the item being the only element
/// that carries a `principal` child.
fn reported(case: &str, body: &str) -> Vec<PermissionView> {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "principal").is_some())
        .map(|node| PermissionView {
            principal: child_text(node, "principal").unwrap_or_default(),
            principal_type: child_text(node, "principalType").unwrap_or_default(),
            permission_type: child_text(node, "permissionType").unwrap_or_default(),
            service_id: child_text(node, "serviceId").unwrap_or_default(),
            service_permission_id: child_text(node, "servicePermissionId").unwrap_or_default(),
        })
        .collect()
}

/// One `ModifyVpcEndpointServicePermissions` call: `added` granted and `removed` revoked under
/// `permission_type`, where it is given.
fn modify_params(
    service_id: &str,
    added: &[&str],
    removed: &[&str],
    permission_type: Option<&str>,
) -> Vec<Param> {
    let mut params = vec![param("ServiceId", service_id)];
    for (position, principal) in added.iter().enumerate() {
        params.push(param(
            &format!("AddAllowedPrincipals.{}", position + 1),
            principal,
        ));
    }
    for (position, principal) in removed.iter().enumerate() {
        params.push(param(
            &format!("RemoveAllowedPrincipals.{}", position + 1),
            principal,
        ));
    }
    if let Some(permission_type) = permission_type {
        params.push(param("PermissionType", permission_type));
    }
    params
}

/// Grant `added` and revoke `removed` on `service_id`, asserting the call succeeded, and answer
/// the permissions the reply reported as added.
async fn modify(
    case: &str,
    router: &MultiServiceRouter,
    service_id: &str,
    added: &[&str],
    removed: &[&str],
    permission_type: Option<&str>,
) -> Vec<PermissionView> {
    let body = ok(
        case,
        router,
        "ModifyVpcEndpointServicePermissions",
        &modify_params(service_id, added, removed, permission_type),
    )
    .await;
    assert_eq!(
        element(&body, "return").as_deref(),
        Some("true"),
        "case {case:?}: expected the modify to answer true, got {body}"
    );
    reported(case, &body)
}

/// Every permission `DescribeVpcEndpointServicePermissions` reports for `service_id`, with no
/// filter and no page size.
async fn described(case: &str, router: &MultiServiceRouter, service_id: &str) -> Vec<PermissionView> {
    let body = ok(
        case,
        router,
        "DescribeVpcEndpointServicePermissions",
        &[param("ServiceId", service_id)],
    )
    .await;
    reported(case, &body)
}

/// One row of the principal table: a consumer principal and the type its form names.
struct PrincipalCase {
    case: &'static str,
    principal: String,
    principal_type: &'static str,
}

/// The rows: every member of the `PrincipalType` catalog
/// (`smithy_query(query="shape",shape="PrincipalType")`), in the ARN forms a consumer is named
/// by — including one in a partition other than `aws`, which is not what decides the type.
fn principal_cases() -> Vec<PrincipalCase> {
    vec![
        PrincipalCase {
            case: "every principal",
            principal: "*".to_string(),
            principal_type: PRINCIPAL_TYPE_ALL,
        },
        PrincipalCase {
            case: "an account's root user",
            principal: format!("arn:aws:iam::{CONSUMER_ACCOUNT}:root"),
            principal_type: PRINCIPAL_TYPE_ACCOUNT,
        },
        PrincipalCase {
            case: "another account's root user, in another partition",
            principal: format!("arn:aws-us-gov:iam::{OTHER_CONSUMER_ACCOUNT}:root"),
            principal_type: PRINCIPAL_TYPE_ACCOUNT,
        },
        PrincipalCase {
            case: "an IAM user",
            principal: format!("arn:aws:iam::{CONSUMER_ACCOUNT}:user/analyst"),
            principal_type: PRINCIPAL_TYPE_USER,
        },
        PrincipalCase {
            case: "an IAM role",
            principal: format!("arn:aws:iam::{CONSUMER_ACCOUNT}:role/consumer-role"),
            principal_type: PRINCIPAL_TYPE_ROLE,
        },
        PrincipalCase {
            case: "an organization",
            principal: format!("arn:aws:organizations::{CONSUMER_ACCOUNT}:organization/o-a1b2c3d4e5"),
            principal_type: PRINCIPAL_TYPE_ORGANIZATION_UNIT,
        },
        PrincipalCase {
            case: "an organizational unit",
            principal: format!(
                "arn:aws:organizations::{CONSUMER_ACCOUNT}:ou/o-a1b2c3d4e5/ou-a1b2-12345678"
            ),
            principal_type: PRINCIPAL_TYPE_ORGANIZATION_UNIT,
        },
        PrincipalCase {
            case: "a service principal",
            principal: "vpc-lattice.amazonaws.com".to_string(),
            principal_type: PRINCIPAL_TYPE_SERVICE,
        },
    ]
}

/// RULE: a grant stores one permission per principal, carrying the type that principal's own form
/// names and an id minted for the grant, and the read reports exactly the set the grants left
/// behind — a repeat of a grant keeping the id it was given, and a revoke taking that one
/// permission away and nothing beside it.
#[tokio::test]
async fn granting_and_revoking_permissions_is_reported_by_the_read() {
    let case = "the permissions of one service";
    let (router, _engine) = emulator();
    let service_id = configure_service(case, &router, "net", "payments", true).await;
    // A second service of the same account: nothing granted on one service may show up on
    // another's permissions.
    let untouched = configure_service("the untouched service", &router, "net", "ledger", true).await;

    let rows = principal_cases();
    let principals: Vec<&str> = rows.iter().map(|row| row.principal.as_str()).collect();

    // One call naming every principal: "the permission type applies to all principals in
    // AddAllowedPrincipals", and a request that named no type grants the documented default.
    let added = modify(case, &router, &service_id, &principals, &[], None).await;
    assert_eq!(
        added.len(),
        rows.len(),
        "case {case:?}: expected one added principal per named principal, got {added:?}"
    );
    for row in &rows {
        let case = row.case;
        let reply = added
            .iter()
            .find(|permission| permission.principal == row.principal)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {principal:?} must be reported as added, got {added:?}",
                    principal = row.principal
                )
            });
        assert_eq!(
            reply.principal_type, row.principal_type,
            "case {case:?}: expected {principal:?} to be a {expected:?}, got {actual:?}",
            principal = row.principal,
            expected = row.principal_type,
            actual = reply.principal_type
        );
        assert_eq!(
            reply.permission_type, PERMISSION_TYPE_VPC_ENDPOINT,
            "case {case:?}: expected the default permission type for {principal:?}, got {actual:?}",
            principal = row.principal,
            actual = reply.permission_type
        );
        assert_eq!(
            reply.service_id, service_id,
            "case {case:?}: expected the permission of {principal:?} to name {service_id:?}, got \
             {actual:?}",
            principal = row.principal,
            actual = reply.service_id
        );
        assert!(
            reply
                .service_permission_id
                .starts_with(&format!("{VPC_ENDPOINT_SERVICE_PERMISSION_ID_PREFIX}-")),
            "case {case:?}: expected a minted permission id for {principal:?}, got {actual:?}",
            principal = row.principal,
            actual = reply.service_permission_id
        );
    }

    // The read reports what the grant stored, id and all.
    let held = described(case, &router, &service_id).await;
    assert_eq!(
        held, added,
        "case {case:?}: expected the read to report the permissions the grant stored, got {held:?}"
    );
    assert!(
        described("the untouched service", &router, &untouched)
            .await
            .is_empty(),
        "case {case:?}: a service nobody was granted a permission on must report none"
    );

    // A repeat of the grant is the same grant: the permission keeps the id it was minted with and
    // the service holds no second copy of it.
    let repeated = modify(case, &router, &service_id, &principals, &[], None).await;
    assert_eq!(
        repeated, added,
        "case {case:?}: expected a repeated grant to report the permissions already held, got \
         {repeated:?}"
    );
    let after_repeat = described(case, &router, &service_id).await;
    assert_eq!(
        after_repeat, held,
        "case {case:?}: a repeated grant must store nothing further, got {after_repeat:?}"
    );

    // A revoke takes the named permissions away and nothing beside them.
    let revoked: Vec<&str> = vec![principals[0], principals[3]];
    let reply = modify(case, &router, &service_id, &[], &revoked, None).await;
    assert!(
        reply.is_empty(),
        "case {case:?}: a call that grants nothing reports no added principal, got {reply:?}"
    );
    let remaining = described(case, &router, &service_id).await;
    let expected: Vec<PermissionView> = held
        .iter()
        .filter(|permission| !revoked.contains(&permission.principal.as_str()))
        .cloned()
        .collect();
    assert_eq!(
        remaining, expected,
        "case {case:?}: expected only the revoked permissions to go, got {remaining:?}"
    );

    // Revoking a permission the service does not hold takes nothing away.
    modify(case, &router, &service_id, &[], &revoked, None).await;
    let unchanged = described(case, &router, &service_id).await;
    assert_eq!(
        unchanged, expected,
        "case {case:?}: revoking what is not held must change nothing, got {unchanged:?}"
    );
}

/// RULE: the permission type a grant names is part of the permission, so one principal may hold
/// one permission per type — and `transit-gateway-attachment`, which "is supported only for
/// Gateway Load Balancer endpoint services", is granted on a service behind one.
#[tokio::test]
async fn a_permission_is_held_per_principal_and_permission_type() {
    let case = "a service behind a Gateway Load Balancer";
    let (router, _engine) = emulator();
    let service_id = configure_service(case, &router, "gwy", "inspection", true).await;
    let account = format!("arn:aws:iam::{CONSUMER_ACCOUNT}:root");

    let attachment = modify(
        case,
        &router,
        &service_id,
        &[account.as_str()],
        &[],
        Some(PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT),
    )
    .await;
    assert_eq!(
        attachment.len(),
        1,
        "case {case:?}: expected the one named account to be granted, got {attachment:?}"
    );
    assert_eq!(
        attachment[0].permission_type, PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT,
        "case {case:?}: expected the permission type the request named, got {attachment:?}"
    );

    // The same principal under the other type is another permission, with an id of its own.
    let endpoint = modify(
        case,
        &router,
        &service_id,
        &[account.as_str()],
        &[],
        Some(PERMISSION_TYPE_VPC_ENDPOINT),
    )
    .await;
    assert_ne!(
        endpoint[0].service_permission_id, attachment[0].service_permission_id,
        "case {case:?}: each permission type is its own grant, got {endpoint:?} beside \
         {attachment:?}"
    );
    let held = described(case, &router, &service_id).await;
    assert_eq!(
        held.len(),
        2,
        "case {case:?}: expected one permission per type, got {held:?}"
    );

    // And a revoke under one type leaves the other standing: the type is part of what is revoked.
    modify(
        case,
        &router,
        &service_id,
        &[],
        &[account.as_str()],
        Some(PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT),
    )
    .await;
    let remaining = described(case, &router, &service_id).await;
    assert_eq!(
        remaining, endpoint,
        "case {case:?}: revoking one type must leave the other, got {remaining:?}"
    );
}

/// RULE: the read reports the permissions of ONE service, narrowed by the filters it documents and
/// cut into `MaxResults`-sized pages, with a token only while a permission follows the page.
#[tokio::test]
async fn the_read_filters_and_pages_over_the_permissions_of_one_service() {
    let case = "paging the permissions of one service";
    let (router, _engine) = emulator();
    let service_id = configure_service(case, &router, "net", "paged", true).await;
    let rows = principal_cases();
    let principals: Vec<&str> = rows.iter().map(|row| row.principal.as_str()).collect();
    let held = modify(case, &router, &service_id, &principals, &[], None).await;

    // "This value can be between 5 and 1,000" (`MaxResults`): the smallest page this read serves,
    // which the eight permissions above fill twice over.
    let page_size = 5;
    let mut walked: Vec<PermissionView> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut params = vec![
            param("ServiceId", &service_id),
            param("MaxResults", &page_size.to_string()),
        ];
        if let Some(token) = token.as_deref() {
            params.push(param("NextToken", token));
        }
        let body = ok(
            case,
            &router,
            "DescribeVpcEndpointServicePermissions",
            &params,
        )
        .await;
        let page = reported(case, &body);
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page must hold at most {page_size} permissions, got {page:?}"
        );
        walked.extend(page);
        pages += 1;
        assert!(
            pages <= held.len(),
            "case {case:?}: the walk must end, got {walked:?}"
        );
        match element(&body, "nextToken") {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    assert_eq!(
        walked, held,
        "case {case:?}: expected the walk to report every permission once, got {walked:?}"
    );
    assert!(
        pages > 1,
        "case {case:?}: expected the page size to cut the set into pages, got {pages}"
    );

    // Each documented filter selects on the member it names, and the filters are joined with AND.
    let selected = |body: &str| -> Vec<String> {
        reported(case, body)
            .into_iter()
            .map(|permission| permission.principal)
            .collect()
    };
    let by_principal = ok(
        case,
        &router,
        "DescribeVpcEndpointServicePermissions",
        &[
            vec![param("ServiceId", &service_id)],
            filters(&[("principal", &[principals[4]])]),
        ]
        .concat(),
    )
    .await;
    assert_eq!(
        selected(&by_principal),
        vec![principals[4].to_string()],
        "case {case:?}: expected the principal filter to select one permission, got {by_principal}"
    );
    let by_type = ok(
        case,
        &router,
        "DescribeVpcEndpointServicePermissions",
        &[
            vec![param("ServiceId", &service_id)],
            filters(&[("principal-type", &[PRINCIPAL_TYPE_ORGANIZATION_UNIT])]),
        ]
        .concat(),
    )
    .await;
    let organizations: Vec<String> = rows
        .iter()
        .filter(|row| row.principal_type == PRINCIPAL_TYPE_ORGANIZATION_UNIT)
        .map(|row| row.principal.clone())
        .collect();
    assert_eq!(
        selected(&by_type),
        organizations,
        "case {case:?}: expected the principal-type filter to select the organization-shaped \
         principals, got {by_type}"
    );

    // A filter this read does not document is refused rather than read as "no results".
    let (status, body) = call(
        &router,
        "DescribeVpcEndpointServicePermissions",
        &[
            vec![param("ServiceId", &service_id)],
            filters(&[("principal-arn", &[principals[1]])]),
        ]
        .concat(),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: an undocumented filter must be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
    );
}

/// RULE: a request the service cannot carry out is refused with the EC2 code for its cause and
/// grants and revokes nothing.
#[tokio::test]
async fn a_modify_the_service_cannot_carry_out_is_refused() {
    let (router, _engine) = emulator();
    let case = "the service the refusals are measured against";
    let interface = configure_service(case, &router, "net", "interface", true).await;
    let gateway = configure_service(case, &router, "gwy", "gateway", true).await;
    let account = format!("arn:aws:iam::{CONSUMER_ACCOUNT}:root");
    let held = modify(case, &router, &interface, &[account.as_str()], &[], None).await;

    // (case, params, expected code, expected message)
    let rows: Vec<(&str, Vec<Param>, &str, String)> = vec![
        (
            "a value that is no service id at all",
            modify_params("my-endpoint-service", &[account.as_str()], &[], None),
            INVALID_VPC_ENDPOINT_SERVICE_ID_MALFORMED,
            String::new(),
        ),
        (
            "an id naming no service of the account",
            modify_params("vpce-svc-0123456789abcdef0", &[account.as_str()], &[], None),
            INVALID_VPC_ENDPOINT_SERVICE_ID_NOT_FOUND,
            String::new(),
        ),
        (
            "a principal that is no principal at all",
            modify_params(&interface, &["consumer"], &[], None),
            INVALID_PARAMETER_VALUE,
            "Value (consumer) for parameter addAllowedPrincipals is invalid. This is not the ARN \
             of a principal."
                .to_string(),
        ),
        (
            "an IAM ARN carrying a path component",
            modify_params(
                &interface,
                &[&format!("arn:aws:iam::{CONSUMER_ACCOUNT}:role/team/consumer")],
                &[],
                None,
            ),
            INVALID_PARAMETER_VALUE,
            String::new(),
        ),
        (
            "a principal to revoke that is no principal at all",
            modify_params(&interface, &[], &["consumer"], None),
            INVALID_PARAMETER_VALUE,
            String::new(),
        ),
        (
            // The model declares `PermissionType` as an enum, so a value outside its catalog is
            // refused by the request walk ahead of the handler — which is the refusal this row
            // pins, the handler's own catalog check standing behind it.
            "a permission type outside the catalog",
            modify_params(
                &interface,
                &[account.as_str()],
                &[],
                Some("transit-gateway-peering"),
            ),
            "InvalidParameterValue",
            String::new(),
        ),
        (
            "neither a grant nor a revoke",
            modify_params(&interface, &[], &[], None),
            MISSING_PARAMETER,
            "The request must specify either AddAllowedPrincipals or RemoveAllowedPrincipals"
                .to_string(),
        ),
        (
            "a transit gateway attachment permission on a service behind a Network Load Balancer",
            modify_params(
                &interface,
                &[account.as_str()],
                &[],
                Some(PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT),
            ),
            INVALID_PARAMETER,
            format!(
                "PermissionType {PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT} is only supported \
                 for Gateway Load Balancer endpoint services"
            ),
        ),
        (
            "a transit gateway attachment permission granted to every principal",
            modify_params(
                &gateway,
                &["*"],
                &[],
                Some(PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT),
            ),
            INVALID_PARAMETER,
            format!(
                "PermissionType {PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT} can only be granted \
                 to Amazon Web Services accounts"
            ),
        ),
        (
            "a transit gateway attachment permission granted to an IAM role",
            modify_params(
                &gateway,
                &[&format!("arn:aws:iam::{CONSUMER_ACCOUNT}:role/consumer-role")],
                &[],
                Some(PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT),
            ),
            INVALID_PARAMETER,
            String::new(),
        ),
    ];

    for (case, params, expected_code, expected_message) in rows {
        let (status, body) = call(&router, "ModifyVpcEndpointServicePermissions", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {body}"
        );
        if !expected_message.is_empty() {
            assert_eq!(
                error_message(&body),
                expected_message,
                "case {case:?}: expected the sentence EC2 words for this cause, got {body}"
            );
        }
        let after = described(case, &router, &interface).await;
        assert_eq!(
            after, held,
            "case {case:?}: a refused request must change nothing, got {after:?}"
        );
        assert!(
            described(case, &router, &gateway).await.is_empty(),
            "case {case:?}: a refused request must grant nothing on the other service either"
        );
    }
}

/// RULE: an authorized `DryRun` reports that the request would have succeeded and writes nothing.
#[tokio::test]
async fn a_dry_run_grants_nothing() {
    let case = "a dry run that would have granted a permission";
    let (router, _engine) = emulator();
    let service_id = configure_service(case, &router, "net", "dry-run", true).await;
    let account = format!("arn:aws:iam::{CONSUMER_ACCOUNT}:root");

    let mut params = modify_params(&service_id, &[account.as_str()], &[], None);
    params.push(param("DryRun", "true"));
    let (status, body) = call(&router, "ModifyVpcEndpointServicePermissions", &params).await;
    assert_eq!(
        status, DRY_RUN_STATUS,
        "case {case:?}: expected HTTP {DRY_RUN_STATUS} from an authorized dry run, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        DRY_RUN_OPERATION,
        "case {case:?}: expected {DRY_RUN_OPERATION}, got {body}"
    );
    assert!(
        described(case, &router, &service_id).await.is_empty(),
        "case {case:?}: a dry run must grant nothing"
    );

    // The real call then grants it, so the dry run refused nothing it could not have done.
    let granted = modify(case, &router, &service_id, &[account.as_str()], &[], None).await;
    assert_eq!(
        granted.len(),
        1,
        "case {case:?}: expected the real call to grant the permission, got {granted:?}"
    );
}

/// RULE: revoking a permission takes the permission away and nothing else — an endpoint the
/// consumer already created under it stays connected to the service, in the state the owner's
/// acceptance left it in.
#[tokio::test]
async fn revoking_a_permission_leaves_an_accepted_connection_standing() {
    let case = "a connection accepted before the permission was revoked";
    let (router, _engine) = emulator();

    let vpc_id = {
        let body = ok(case, &router, "CreateVpc", &[param("CidrBlock", "10.0.0.0/16")]).await;
        element(&body, "vpcId").unwrap_or_default()
    };
    let subnet_id = {
        let body = ok(
            case,
            &router,
            "CreateSubnet",
            &[param("VpcId", &vpc_id), param("CidrBlock", "10.0.1.0/24")],
        )
        .await;
        element(&body, "subnetId").unwrap_or_default()
    };
    let service = ok(
        case,
        &router,
        "CreateVpcEndpointServiceConfiguration",
        &[
            param("NetworkLoadBalancerArn.1", &load_balancer_arn("net", "gated")),
            param("AcceptanceRequired", "true"),
        ],
    )
    .await;
    let service_id = element(&service, "serviceId").unwrap_or_default();
    let service_name = element(&service, "serviceName").unwrap_or_default();

    // The consumer is permitted, then creates its endpoint and the owner accepts the connection.
    let account = format!("arn:aws:iam::{CONSUMER_ACCOUNT}:root");
    let granted = modify(case, &router, &service_id, &[account.as_str()], &[], None).await;
    let endpoint_id = {
        let body = ok(
            case,
            &router,
            "CreateVpcEndpoint",
            &[
                param("VpcId", &vpc_id),
                param("VpcEndpointType", "Interface"),
                param("ServiceName", &service_name),
                param("SubnetId.1", &subnet_id),
            ],
        )
        .await;
        element(&body, "vpcEndpointId").unwrap_or_default()
    };
    let pending = connection_state(case, &router, &service_id, &endpoint_id).await;
    assert_eq!(
        pending.as_deref(),
        Some(VPC_ENDPOINT_STATE_PENDING_ACCEPTANCE),
        "case {case:?}: expected the owner to have a connection to answer, got {pending:?}"
    );
    ok(
        case,
        &router,
        "AcceptVpcEndpointConnections",
        &[
            param("ServiceId", &service_id),
            param("VpcEndpointId.1", &endpoint_id),
        ],
    )
    .await;
    poll_until_connection_state(
        case,
        &router,
        &service_id,
        &endpoint_id,
        VPC_ENDPOINT_STATE_AVAILABLE,
    )
    .await;

    // The permission goes; the connection the consumer already holds does not.
    modify(case, &router, &service_id, &[], &[account.as_str()], None).await;
    assert!(
        described(case, &router, &service_id).await.is_empty(),
        "case {case:?}: the revoked permission must be gone"
    );
    let after = connection_state(case, &router, &service_id, &endpoint_id).await;
    assert_eq!(
        after.as_deref(),
        Some(VPC_ENDPOINT_STATE_AVAILABLE),
        "case {case:?}: revoking a permission must leave the accepted connection standing, got \
         {after:?}"
    );
    assert_eq!(
        granted.len(),
        1,
        "case {case:?}: the consumer held exactly one permission, got {granted:?}"
    );
}

/// RULE: the permissions granted on a service are permissions to connect to THAT service, so they
/// go with it when its configuration is deleted.
#[tokio::test]
async fn deleting_the_service_takes_its_permissions_with_it() {
    let case = "a deleted service configuration";
    let (router, engine) = emulator();
    let service_id = configure_service(case, &router, "net", "deleted", true).await;
    let account = format!("arn:aws:iam::{CONSUMER_ACCOUNT}:root");
    modify(case, &router, &service_id, &[account.as_str()], &[], None).await;

    ok(
        case,
        &router,
        "DeleteVpcEndpointServiceConfigurations",
        &[param("ServiceId.1", &service_id)],
    )
    .await;

    // Asked of the store because no operation reports a permission on a service that is gone: the
    // read of it is refused, the service no longer being one of the account's.
    assert!(
        !engine
            .state::<Ec2State>()
            .lock()
            .vpc_endpoint_service_permissions
            .contains_key(&service_id),
        "case {case:?}: the permissions of {service_id:?} must go with the service"
    );
    let (status, body) = call(
        &router,
        "DescribeVpcEndpointServicePermissions",
        &[param("ServiceId", &service_id)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a read of a deleted service is refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_VPC_ENDPOINT_SERVICE_ID_NOT_FOUND,
        "case {case:?}: expected {INVALID_VPC_ENDPOINT_SERVICE_ID_NOT_FOUND}, got {body}"
    );
}

/// The state the connection of `endpoint_id` to `service_id` is in, or `None` when the service
/// holds no connection for it.
async fn connection_state(
    case: &str,
    router: &MultiServiceRouter,
    service_id: &str,
    endpoint_id: &str,
) -> Option<String> {
    let body = ok(
        case,
        router,
        "DescribeVpcEndpointConnections",
        &filters(&[("service-id", &[service_id])]),
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element())
        .find(|node| child_text(*node, "vpcEndpointId").as_deref() == Some(endpoint_id))
        .and_then(|node| child_text(node, "vpcEndpointState"))
}

/// Look again until the connection of `endpoint_id` reports `wanted`, or a generous deadline
/// passes — the wait a client makes on a state the clock owes, never a sleep for a fixed span.
async fn poll_until_connection_state(
    case: &str,
    router: &MultiServiceRouter,
    service_id: &str,
    endpoint_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + ec2::state::TRANSITION_DELAY * 40;
    loop {
        let held = connection_state(case, router, service_id, endpoint_id).await;
        if held.as_deref() == Some(wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the connection of {endpoint_id} must reach {wanted:?}, got {held:?}"
        );
        tokio::time::sleep(ec2::state::TRANSITION_DELAY / 20).await;
    }
}
