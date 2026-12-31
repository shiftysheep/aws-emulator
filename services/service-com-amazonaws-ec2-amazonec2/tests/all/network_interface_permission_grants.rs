// SPDX-License-Identifier: CC0-1.0

//! What `CreateNetworkInterfacePermission` answers, end to end over the wire the service
//! actually speaks: `ec2Query`, an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=CreateNetworkInterfacePermission`, answered with XML (README.md /
//! OPERATIONS.md "Wire protocol"). ec2Query is selected by the `ec2` signing name in the
//! request's SigV4 credential scope, so every call here carries one.
//!
//! The rules under test:
//!
//! 1. a grant over a network interface the account holds and manages is RECORDED and answered
//!    HTTP 200 with the permission it minted — "grants an Amazon Web Services-authorized
//!    account permission to attach the specified network interface to an instance in their
//!    account" (`CreateNetworkInterfacePermission`) — carrying the interface, the grantee
//!    account and the permission type the request named, a server-assigned
//!    `NetworkInterfacePermissionId` and `permissionState.state` `GRANTED`;
//! 2. the grant is the account's afterwards: `DescribeNetworkInterfacePermissions` reports the
//!    same record the create answered, and `DeleteNetworkInterfacePermission` revokes it — while
//!    a `DryRun` of a grant that would have succeeded answers `DryRunOperation` and records
//!    nothing, because the flag asks whether the caller may make the request;
//! 3. what is wrong with the REQUEST is answered first and records nothing: a request that does
//!    not name exactly one readable grantee is refused for that (`MissingParameter`,
//!    `InvalidParameterCombination`, `UnsupportedOperation`, `InvalidParameterValue`), so is a
//!    permission type outside the published catalog, and so is an interface the account cannot
//!    name — something that is not an interface id
//!    (`InvalidNetworkInterfaceId.Malformed`), a well-formed id the account holds no interface
//!    for (`InvalidNetworkInterfaceID.NotFound`), and an interface another Amazon Web Services
//!    service manages, which is not the account's to share;
//! 4. and the grantee has to be an account that may RECEIVE such a grant — the operation
//!    "grants an Amazon Web Services-AUTHORIZED account permission" — so an account outside
//!    that set is refused `OperationNotPermitted` naming it, with nothing recorded, while the
//!    interface the grant is over is resolved first.
//!
//! Each table row is a distinct input along what the rules generalise over — which published
//! permission type, which interface, which grantee account and in which form, which interface
//! id, and whether the request is a dry run — so no row is the specification. The interfaces
//! are created through the API and every grant asserted here is one this operation made, read
//! back through the describe both operations share.

use ec2::ops::types::INTERFACE_PERMISSION_TYPE_VALUES;
use ec2::state::{
    AWS_ACCOUNT_ID_DIGITS, ComAmazonawsEc2Amazonec2State as Ec2State, DRY_RUN_OPERATION,
    DRY_RUN_OPERATION_MESSAGE, DRY_RUN_OPERATION_STATUS, INVALID_NETWORK_INTERFACE_ID_MALFORMED,
    INVALID_NETWORK_INTERFACE_ID_NOT_FOUND, INVALID_PARAMETER_COMBINATION, INVALID_PARAMETER_VALUE,
    MISSING_PARAMETER, NETWORK_INTERFACE_PERMISSION_ID_PREFIX,
    NETWORK_INTERFACE_PERMISSION_STATE_GRANTED, UNSUPPORTED_OPERATION,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message, filters, indexed};
use super::wire::{Param, child, child_text, document, is_long_id, param};

/// The Region every call here is signed for: the account's default VPC and its default
/// subnets are seeded for the emulator's default Region, and the interfaces these grants are
/// over are created in one of them.
const REGION: &str = "us-east-1";

/// EC2's code for an action the resource or the caller's standing forbids.
const OPERATION_NOT_PERMITTED: &str = "OperationNotPermitted";

/// The code the request-boundary validator refuses a member whose value is outside its
/// modelled catalog with — `Permission` targets the `InterfacePermissionType` enum, so a word
/// the catalog does not hold never reaches the handler at all.
const BOUNDARY_VALIDATION_ERROR: &str = "InvalidParameterValue";

/// One row of a table that expects a refusal: `(case, the parameters, the error code)`.
type RefusalRow = (&'static str, Vec<Param>, &'static str);

/// The one account this emulator serves, which is therefore the account a grant to "another"
/// account is distinguished from. Read from the emulator rather than written as a literal, so
/// the test asks about what the service itself serves.
fn served_account() -> &'static str {
    ::engine::emulator_account_id()
}

fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One `CreateNetworkInterfacePermission` call carrying `params`.
async fn grant(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "CreateNetworkInterfacePermission", params).await
}

/// One `DescribeNetworkInterfacePermissions` call carrying `params`.
async fn describe(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "DescribeNetworkInterfacePermissions", params).await
}

/// One `DeleteNetworkInterfacePermission` call over `permission_id`.
async fn revoke(router: &MultiServiceRouter, permission_id: &str) -> (u16, String) {
    super::ec2_query::call(
        router,
        REGION,
        "DeleteNetworkInterfacePermission",
        &[param("NetworkInterfacePermissionId", permission_id)],
    )
    .await
}

/// The permission ids the describe reports for the whole account, in id order.
async fn described_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = describe(router, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the describe, got {status} with body {body}"
    );
    let mut ids = elements(&body, "networkInterfacePermissionId");
    ids.sort();
    ids
}

/// One network interface permission as a response reports it: every member of the modelled
/// `NetworkInterfacePermission`, read off the element that carries them rather than by a
/// body-wide search, so a nested `state` is never confused with another member's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedPermission {
    network_interface_permission_id: Option<String>,
    network_interface_id: Option<String>,
    aws_account_id: Option<String>,
    aws_service: Option<String>,
    permission: Option<String>,
    state: Option<String>,
}

/// The permission the element `node` describes.
fn reported(node: roxmltree::Node<'_, '_>) -> ReportedPermission {
    ReportedPermission {
        network_interface_permission_id: child_text(node, "networkInterfacePermissionId"),
        network_interface_id: child_text(node, "networkInterfaceId"),
        aws_account_id: child_text(node, "awsAccountId"),
        aws_service: child_text(node, "awsService"),
        permission: child_text(node, "permission"),
        state: child(node, "permissionState").and_then(|state| child_text(state, "state")),
    }
}

/// The permission a `CreateNetworkInterfacePermission` answer carries, under the member the
/// model names (`CreateNetworkInterfacePermissionResult$InterfacePermission`, xmlName
/// `interfacePermission`).
fn granted(case: &str, body: &str) -> ReportedPermission {
    let parsed = document(case, body);
    let node = child(parsed.root_element(), "interfacePermission").unwrap_or_else(|| {
        panic!("case {case:?}: the answer must carry <interfacePermission>, got {body}")
    });
    reported(node)
}

/// The permission `permission_id` as `DescribeNetworkInterfacePermissions` reports it, or
/// `None` when it reports no such permission.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    permission_id: &str,
) -> Option<ReportedPermission> {
    let (status, body) = describe(
        router,
        &indexed("NetworkInterfacePermissionId", &[permission_id]),
    )
    .await;
    if status != 200 {
        return None;
    }
    let parsed = document(case, &body);
    let item = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "networkInterfacePermissionId").is_some())?;
    Some(reported(item))
}

/// The first default subnet of the account's default VPC — a subnet the store really holds,
/// so an interface created into it is one the service itself minted.
fn default_subnet(engine: &engine::InMemoryEngine) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    let vpc_id = store
        .default_vpc_id(REGION)
        .expect("a fresh account has its default VPC");
    store
        .subnets
        .iter()
        .find(|(_, subnet)| subnet.vpc_id.as_deref() == Some(vpc_id.as_str()))
        .map(|(subnet_id, _)| subnet_id.clone())
        .expect("the default VPC comes with its default subnets")
}

/// Create one network interface through the API and answer the id it was given.
async fn create_interface(
    router: &MultiServiceRouter,
    subnet_id: &str,
    description: &str,
) -> String {
    let (status, body) = super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkInterface",
        &[
            param("SubnetId", subnet_id),
            param("Description", description),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateNetworkInterface must succeed, got {status} with body {body}"
    );
    element(&body, "networkInterfaceId").unwrap_or_default()
}

/// The store's permissions as a string, for the "nothing was recorded" assertions: a refused
/// call must leave every grant exactly as it found it.
fn snapshot(engine: &engine::InMemoryEngine) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    format!("{:?}", store.network_interface_permissions)
}

// ---------------------------------------------------------------------------
// Rules 1 and 2: the grant is recorded, answered, reported and revocable
// ---------------------------------------------------------------------------

/// What one row of the grant table asks for: a published permission type over one of the
/// interfaces the account created, to one grantee account.
struct GrantCase {
    case: &'static str,
    /// Which of the created interfaces the grant is over.
    interface: usize,
    /// The Amazon Web Services account id the request asks to share the interface with.
    grantee: String,
    /// One member of the `InterfacePermissionType` enum
    /// (`INTERFACE_PERMISSION_TYPE_VALUES`, the whole published catalog).
    permission: &'static str,
}

/// Every well-formed grant is recorded and answered with the permission it minted: the rows
/// differ along which published type is granted and which interface it is over, and each answer
/// is read back through the describe.
#[tokio::test]
async fn a_well_formed_grant_is_recorded_and_answered_with_the_permission_it_mints() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interfaces = [
        create_interface(&router, &subnet_id, "offered").await,
        create_interface(&router, &subnet_id, "also offered").await,
    ];

    let cases = [
        GrantCase {
            case: "the first published type over the first interface",
            interface: 0,
            grantee: served_account().to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[0],
        },
        GrantCase {
            case: "the second published type over the first interface",
            interface: 0,
            grantee: served_account().to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[1],
        },
        GrantCase {
            case: "the second published type over the second interface",
            interface: 1,
            grantee: served_account().to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[1],
        },
        GrantCase {
            case: "the first published type over the second interface",
            interface: 1,
            grantee: served_account().to_string(),
            permission: INTERFACE_PERMISSION_TYPE_VALUES[0],
        },
    ];

    let mut minted: Vec<String> = Vec::new();
    for case in &cases {
        let label = case.case;
        let interface_id = interfaces[case.interface].as_str();
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", interface_id),
                param("AwsAccountId", &case.grantee),
                param("Permission", case.permission),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status} with body {body}"
        );
        let answered = granted(label, &body);
        assert_eq!(
            answered.network_interface_id.as_deref(),
            Some(interface_id),
            "case {label:?}: the grant must be over the interface the request named, got \
             {answered:?}"
        );
        assert_eq!(
            answered.aws_account_id.as_deref(),
            Some(case.grantee.as_str()),
            "case {label:?}: the grant must name the account the request asked to grant to, \
             got {answered:?}"
        );
        assert_eq!(
            answered.permission.as_deref(),
            Some(case.permission),
            "case {label:?}: the grant must carry the permission type the request named, got \
             {answered:?}"
        );
        assert_eq!(
            answered.state.as_deref(),
            Some(NETWORK_INTERFACE_PERMISSION_STATE_GRANTED),
            "case {label:?}: a recorded grant is in force at once, got {answered:?}"
        );
        assert_eq!(
            answered.aws_service, None,
            "case {label:?}: a grant to an account carries no service grantee, got {answered:?}"
        );
        let id = answered
            .network_interface_permission_id
            .clone()
            .unwrap_or_default();
        assert!(
            is_long_id(NETWORK_INTERFACE_PERMISSION_ID_PREFIX, &id),
            "case {label:?}: the id must be one the service minted \
             ({NETWORK_INTERFACE_PERMISSION_ID_PREFIX}-<17 hex digits>), got {id:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {label:?}: every grant gets its own id, got {id:?} twice"
        );

        // The grant is the account's afterwards: the describe reports exactly the record the
        // create answered, so the two cannot report one permission differently.
        let read_back = described(&router, label, &id).await;
        assert_eq!(
            read_back.as_ref(),
            Some(&answered),
            "case {label:?}: the describe must report the grant the create answered, got \
             {read_back:?}"
        );
        minted.push(id);
    }

    let mut expected = minted.clone();
    expected.sort();
    assert_eq!(
        described_ids(&router, "after every grant").await,
        expected,
        "the account holds exactly the grants these calls made"
    );
}

/// A grant and its revoke: the permission the create recorded is reported by the describe, and
/// gone from it once `DeleteNetworkInterfacePermission` has revoked it — the whole trajectory a
/// client that shares an interface runs, over each published permission type.
#[tokio::test]
async fn a_recorded_grant_can_be_revoked_and_is_gone_afterwards() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interface_id = create_interface(&router, &subnet_id, "shared and taken back").await;

    for permission in INTERFACE_PERMISSION_TYPE_VALUES {
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", served_account()),
                param("Permission", permission),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {permission:?}: expected HTTP 200 from the grant, got {status} with body {body}"
        );
        let id = granted(permission, &body)
            .network_interface_permission_id
            .unwrap_or_default();
        assert!(
            described_ids(&router, permission).await.contains(&id),
            "case {permission:?}: the describe must report the grant that was just made"
        );

        let (status, body) = revoke(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {permission:?}: expected HTTP 200 from the revoke, got {status} with body \
             {body}"
        );
        assert_eq!(
            element(&body, "return").as_deref(),
            Some("true"),
            "case {permission:?}: the revoke reports what it did, got {body}"
        );
        assert!(
            !described_ids(&router, permission).await.contains(&id),
            "case {permission:?}: the revoked grant must be gone from the describe"
        );
    }
}

/// A `DryRun` of a grant that WOULD have succeeded is answered `DryRunOperation` and records
/// nothing: the flag asks whether the caller may make the request, and the request is not made.
#[tokio::test]
async fn a_dry_run_of_a_grant_that_would_succeed_records_nothing() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interfaces = [
        create_interface(&router, &subnet_id, "probed").await,
        create_interface(&router, &subnet_id, "also probed").await,
    ];

    let before = snapshot(&engine);
    for (index, permission) in INTERFACE_PERMISSION_TYPE_VALUES.iter().enumerate() {
        let interface_id = interfaces[index % interfaces.len()].as_str();
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", interface_id),
                param("AwsAccountId", served_account()),
                param("Permission", permission),
                param("DryRun", "true"),
            ],
        )
        .await;
        assert_eq!(
            status, DRY_RUN_OPERATION_STATUS,
            "case {permission:?}: expected HTTP {DRY_RUN_OPERATION_STATUS}, got {status} with \
             body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, DRY_RUN_OPERATION,
            "case {permission:?}: expected {DRY_RUN_OPERATION}, got {code} with message {:?}",
            error_message(&body)
        );
        let message = error_message(&body);
        assert_eq!(
            message, DRY_RUN_OPERATION_MESSAGE,
            "case {permission:?}: expected the dry-run sentence, got {message:?}"
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {permission:?}: a dry run must record nothing"
        );
    }
    assert!(
        described_ids(&router, "after every dry run").await.is_empty(),
        "no probe recorded a grant"
    );
}

// ---------------------------------------------------------------------------
// Rule 3: what is wrong with the request is answered first
// ---------------------------------------------------------------------------

/// A request that does not name exactly one readable grantee, a permission type outside the
/// published catalog, and an interface the request cannot name, are each refused with the code
/// that says WHICH of them it was, and none of them records anything.
///
/// The rows differ along every form the three can take: an account that is not an account id
/// in three different ways, no grantee at all, two grantees, a service grantee, a permission
/// type that is not one of the published words and one in the wrong case (refused at the
/// request boundary, since the member targets a modelled enum), no permission type at all, an
/// interface id of another shape and a well-formed id the account holds no interface for.
#[tokio::test]
async fn a_request_the_service_cannot_accept_is_refused_and_records_nothing() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interface_id = create_interface(&router, &subnet_id, "not shareable like that").await;

    // A grant the account DOES hold, made through the API, so every row below is asserted
    // against a populated store rather than an empty one.
    let (status, body) = grant(
        &router,
        &[
            param("NetworkInterfaceId", &interface_id),
            param("AwsAccountId", served_account()),
            param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the grant the refusals are asserted against must succeed, got {status}: {body}"
    );
    let held = granted("the grant the account holds", &body)
        .network_interface_permission_id
        .unwrap_or_default();

    // A well-formed interface id of the long form (17 hexadecimal digits) the account holds
    // no interface for.
    const UNHELD_INTERFACE: &str = "eni-000000000000000ff";

    let rows: Vec<RefusalRow> = vec![
        (
            "an account id too short to be one",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", "12345"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "an account id of the right length that is not digits",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", "abcdefghijkl"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "an account id one digit too long",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", "0000000000000"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "no grantee at all",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            MISSING_PARAMETER,
        ),
        (
            "both grantees",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", served_account()),
                param("AwsService", "elasticloadbalancing.amazonaws.com"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_PARAMETER_COMBINATION,
        ),
        (
            "a service grantee, which the model documents as not supported",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsService", "elasticloadbalancing.amazonaws.com"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            UNSUPPORTED_OPERATION,
        ),
        (
            "no permission type at all",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", served_account()),
            ],
            MISSING_PARAMETER,
        ),
        (
            "something that is not a published permission type",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", served_account()),
                param("Permission", "ATTACH-ANYTHING"),
            ],
            BOUNDARY_VALIDATION_ERROR,
        ),
        (
            "a published permission type in the wrong case",
            vec![
                param("NetworkInterfaceId", &interface_id),
                param("AwsAccountId", served_account()),
                param(
                    "Permission",
                    &INTERFACE_PERMISSION_TYPE_VALUES[0].to_lowercase(),
                ),
            ],
            BOUNDARY_VALIDATION_ERROR,
        ),
        (
            "something that is not an interface id at all",
            vec![
                param("NetworkInterfaceId", "not-an-interface"),
                param("AwsAccountId", served_account()),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_NETWORK_INTERFACE_ID_MALFORMED,
        ),
        (
            "an interface id the account holds no interface for",
            vec![
                param("NetworkInterfaceId", UNHELD_INTERFACE),
                param("AwsAccountId", served_account()),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
            INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
        ),
        (
            "an interface id the account holds none of, in a dry run",
            vec![
                param("NetworkInterfaceId", UNHELD_INTERFACE),
                param("AwsAccountId", served_account()),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[1]),
                param("DryRun", "true"),
            ],
            INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
        ),
    ];

    let before = snapshot(&engine);
    for (case, params, expected_code) in rows {
        let (status, body) = grant(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, expected_code,
            "case {case:?}: expected {expected_code}, got {code} with message {:?}",
            error_message(&body)
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {case:?}: a refusal has to say what was refused, got {body}"
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {case:?}: a refused grant must record nothing"
        );
    }
    assert_eq!(
        described_ids(&router, "after every refusal").await,
        vec![held],
        "the refusals must have left the grant the account holds exactly as it was"
    );
}

/// RULE: a network interface permission is recorded only for a grantee account that may RECEIVE
/// one — "grants an Amazon Web Services-authorized account permission to attach the specified
/// network interface to an instance in their account" — so a grant to an account outside that
/// set is refused `OperationNotPermitted` (HTTP 400) with the sentence naming that account, and
/// records nothing: the describe reports no grant over the interface afterwards.
///
/// The rows differ along what the rule generalises over: WHICH account id the grant is to (one
/// of the documentation's own example accounts, an account one digit from the one this emulator
/// serves, and the two ends of the published 12-digit range) and which published permission type
/// is asked for — every one of them an account id the request-shape rules admit, so what is
/// refused is the grantee itself.
#[tokio::test]
async fn a_grant_to_an_account_that_may_not_receive_one_is_refused_and_records_nothing() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let interface_id = create_interface(&router, &subnet_id, "not shareable with them").await;

    // An account one digit away from the one the emulator serves, so "another account" is a row
    // of the rule rather than one literal.
    let neighbouring_account = {
        let mut digits: Vec<char> = served_account().chars().collect();
        let last = digits.len() - 1;
        digits[last] = if digits[last] == '9' { '8' } else { '9' };
        digits.into_iter().collect::<String>()
    };
    let grantees = [
        ("an account id of the documented example form", "111122223333".to_string()),
        ("another account of that form", "444455556666".to_string()),
        ("an account one digit from the served one", neighbouring_account),
        (
            "the lowest account id of the published width other than the served one",
            format!("{}1", "0".repeat(AWS_ACCOUNT_ID_DIGITS - 1)),
        ),
        ("the highest account id of the published width", "9".repeat(AWS_ACCOUNT_ID_DIGITS)),
    ];

    let before = snapshot(&engine);
    for (grantee_case, grantee) in &grantees {
        for permission in INTERFACE_PERMISSION_TYPE_VALUES {
            let case = format!("{grantee_case}, {permission}");
            let (status, body) = grant(
                &router,
                &[
                    param("NetworkInterfaceId", &interface_id),
                    param("AwsAccountId", grantee),
                    param("Permission", permission),
                ],
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, OPERATION_NOT_PERMITTED,
                "case {case:?}: expected {OPERATION_NOT_PERMITTED}, got {code} with message {:?}",
                error_message(&body)
            );
            let message = error_message(&body);
            assert_eq!(
                message,
                format!("The account {grantee} is not permitted to receive cross account permissions."),
                "case {case:?}: the refusal must name the account it refused, got {message:?}"
            );
            assert_eq!(
                snapshot(&engine),
                before,
                "case {case:?}: a refused grant must record nothing"
            );
        }
    }
    assert!(
        described_ids(&router, "after every refused grantee").await.is_empty(),
        "no refused grant left a permission behind"
    );

    // The INTERFACE is resolved first: a grant to the same account over an id the account holds
    // no interface for is refused for that id rather than for the grantee, so the two refusals
    // say what each is about.
    let (status, body) = grant(
        &router,
        &[
            param("NetworkInterfaceId", "eni-00000000000000000"),
            param("AwsAccountId", &grantees[0].1),
            param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "an absent interface is refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
        "the interface the grant is over is resolved before the grantee, got {body}"
    );

    // And the account this emulator SERVES is granted over the same interface, so the refusals
    // above are about the grantee rather than about every grant alike.
    let (status, body) = grant(
        &router,
        &[
            param("NetworkInterfaceId", &interface_id),
            param("AwsAccountId", served_account()),
            param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a grant to the account this emulator serves is recorded, got {status}: {body}"
    );
    let minted = granted("the grant that is served", &body)
        .network_interface_permission_id
        .unwrap_or_default();
    assert_eq!(
        described_ids(&router, "after the served grant").await,
        vec![minted],
        "the account holds exactly the grant that was served"
    );
}

/// The refusal an unresolvable interface id earns NAMES that id: the sentence is the one EC2
/// words an absent interface with, over the id the REQUEST sent.
#[tokio::test]
async fn an_absent_interface_is_named_in_the_refusal_it_earns() {
    let (router, engine) = emulator();
    let _ = default_subnet(&engine);
    for requested in ["eni-000000000000000ff", "eni-0000000a"] {
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", requested),
                param("AwsAccountId", "111122223333"),
                param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {requested:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
            "case {requested:?}: expected {INVALID_NETWORK_INTERFACE_ID_NOT_FOUND}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The interface ID '{requested}' does not exist"),
            "case {requested:?}: the refusal must name the id the request sent, got {body}"
        );
    }
}

/// An interface another Amazon Web Services service created and manages for one of its own
/// resources — an interface VPC endpoint's — is not the account's to share, so a grant over it
/// is refused about THE INTERFACE, while a grant over an interface the account created itself,
/// in the same store, is recorded: the refusal is about that interface rather than about every
/// grant alike.
#[tokio::test]
async fn a_grant_over_an_interface_another_service_manages_is_refused_for_the_interface() {
    let (router, engine) = emulator();
    let subnet_id = default_subnet(&engine);
    let own_interface = create_interface(&router, &subnet_id, "the account's own").await;

    // The endpoint whose interfaces the service manages, created through the API.
    let (status, body) = super::ec2_query::call(
        &router,
        REGION,
        "CreateVpcEndpoint",
        &[
            param("VpcEndpointType", "Interface"),
            param("ServiceName", &format!("com.amazonaws.{REGION}.sts")),
            param("VpcId", &vpc_of(&engine, &subnet_id)),
            param("SubnetId.1", &subnet_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateVpcEndpoint must succeed, got {status} with body {body}"
    );

    // The managed interface is found the way a client finds one: the describe's own
    // `requester-managed` filter.
    let (status, body) = super::ec2_query::call(
        &router,
        REGION,
        "DescribeNetworkInterfaces",
        &filters(&[("requester-managed", &["true"])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeNetworkInterfaces must report the managed interfaces, got {status}: {body}"
    );
    let managed = elements(&body, "networkInterfaceId");
    let managed_interface = managed
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("an interface endpoint is served by a managed interface: {body}"));

    let before = snapshot(&engine);
    for permission in INTERFACE_PERMISSION_TYPE_VALUES {
        let (status, body) = grant(
            &router,
            &[
                param("NetworkInterfaceId", &managed_interface),
                param("AwsAccountId", served_account()),
                param("Permission", permission),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {permission:?}: expected HTTP 400 for a managed interface, got {status} \
             with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, OPERATION_NOT_PERMITTED,
            "case {permission:?}: expected {OPERATION_NOT_PERMITTED}, got {code} with message \
             {:?}",
            error_message(&body)
        );
        let message = error_message(&body);
        assert!(
            message.contains(&managed_interface),
            "case {permission:?}: the refusal must be about the interface it names, got \
             {message:?}"
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {permission:?}: a refused grant must record nothing"
        );
    }

    // The interface the account created itself, in the same store, is GRANTED instead — so the
    // refusal above is about the interface rather than about every grant alike.
    let (status, body) = grant(
        &router,
        &[
            param("NetworkInterfaceId", &own_interface),
            param("AwsAccountId", served_account()),
            param("Permission", INTERFACE_PERMISSION_TYPE_VALUES[0]),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a grant over the account's own interface is recorded, got {status}: {body}"
    );
    let answered = granted("the account's own interface", &body);
    assert_eq!(
        answered.network_interface_id.as_deref(),
        Some(own_interface.as_str()),
        "the grant must be over the account's own interface, got {answered:?}"
    );
    assert_eq!(
        described_ids(&router, "the grants the account holds").await,
        vec![
            answered
                .network_interface_permission_id
                .clone()
                .unwrap_or_default()
        ],
        "the account holds exactly the one grant this suite made"
    );
}

/// The VPC the subnet `subnet_id` sits in, read from the store the service itself holds.
fn vpc_of(engine: &engine::InMemoryEngine, subnet_id: &str) -> String {
    let state = engine.state::<Ec2State>();
    let store = state.lock();
    store
        .subnets
        .get(subnet_id)
        .and_then(|subnet| subnet.vpc_id.clone())
        .expect("a seeded default subnet sits in the default VPC")
}

/// The account id length the service reads an `AwsAccountId` by
/// (`AWS_ACCOUNT_ID_DIGITS`), asserted here so the table's "too short", "too long" and
/// range-end rows are rows of the published rule rather than of a number written twice.
#[test]
fn the_account_id_length_the_rows_are_built_from_is_the_services_own() {
    assert_eq!(
        AWS_ACCOUNT_ID_DIGITS,
        served_account().len(),
        "the served account is an account id of the length the service reads one by"
    );
}
