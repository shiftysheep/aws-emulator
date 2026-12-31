// SPDX-License-Identifier: CC0-1.0

//! WHAT `organizationRoleName` DOES to a workspace record, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: `organizationRoleName` is "The name of an IAM role that already
//! exists to use with Organizations to access Amazon Web Services data sources and
//! notification channels in other accounts in an organization"
//! (`smithy_query(query="doc",shape="CreateWorkspaceRequest",member="organizationRoleName")`),
//! a member constrained only by its own `@length(min: 1, max: 2048)`. `UpdateWorkspaceRequest`'s
//! copy of it adds "This can only be used with a workspace that has the `permissionType` set to
//! `CUSTOMER_MANAGED`" — but the recorded behaviour is that the service does not REFUSE such a
//! write: an update stores the name on a SERVICE_MANAGED workspace, `DescribeWorkspace` reports
//! it back, the permissionType and the accountAccessType are unchanged, and the name survives a
//! later switch to CUSTOMER_MANAGED. The sentence says what the role is FOR rather than what the
//! endpoint rejects, and refusing the write would make the state AWS reaches unreachable here.
//!
//! So EVERY writer of a workspace record simply STORES the value it is given, whatever
//! `permissionType` and `accountAccessType` that record carries, a read reports it back, neither
//! of those two members is moved by writing it, and the member survives every later write that
//! does not replace it.
//!
//! The tables span what the rule generalises over: WHICH writer is called (the create that
//! mints the record and the update that patches one), the permission type the record carries
//! when the member is written (both values of `PermissionType`), the account access type
//! (both values of `AccountAccessType`, with the organizational units the second needs), the
//! value the member carries (a plain role name and both published bounds of
//! `OrganizationRoleName`'s own `@length`), the other members the request carries, and —
//! over SEQUENCES of calls — where the stored value came from and what a later write does to
//! it.
//!
//! It is a CHILD module of `workspace_refusal_messages` rather than a suite of its own
//! because it shares that suite's `emulator`, `call` and `Answer`, so an answer is read the
//! same way here as there.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{
    active_workspace, at, call, create, describe, emulator, update, workspace_of, ACTIVE,
    CLOCK_DEADLINE, CREATED_ROLE, CUSTOMER_MANAGED, ORGANIZATION_ROLE, POLL_INTERVAL,
    SERVICE_MANAGED, UPDATED_ROLE,
};

/// The member under test, as the wire spells it.
const MEMBER: &str = "organizationRoleName";

/// `OrganizationRoleName` is `@length(min: 1, max: 2048)` with no pattern
/// (`smithy_query(query="shape",shape="OrganizationRoleName")`), so the shortest and the
/// longest value the member admits are both role names the writers must store like any
/// other.
const SHORTEST_ROLE: &str = "r";
const LONGEST_ROLE_LENGTH: usize = 2048;

/// An organizational unit id, for the creates whose `accountAccessType` is `ORGANIZATION`:
/// `OrganizationalUnitList` holds plain strings.
const ORGANIZATIONAL_UNIT: &str = "ou-1234-abcdefgh";

/// The status an accepted write to a workspace answers (`CreateWorkspace` and
/// `UpdateWorkspace` are both `202`).
const ACCEPTED_STATUS: u16 = 202;

fn longest_role() -> String {
    "r".repeat(LONGEST_ROLE_LENGTH)
}

/// How many workspaces the account holds, read through `ListWorkspaces` — the store itself.
async fn workspace_count(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "GET", "/workspaces", None).await;
    assert_eq!(
        listed.status, 200,
        "the listing must answer HTTP 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["workspaces"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// Look again until the workspace reports `ACTIVE`, so the NEXT call of a sequence is not
/// answered as the conflict an in-flight change is. The loop waits for the CONDITION a read
/// reports, never for a span of time.
async fn settle(router: &MultiServiceRouter, id: &str, case: &str) {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = describe(router, id).await;
        if described.body["workspace"]["status"].as_str() == Some(ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the workspace never reached {ACTIVE}, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One create under test: the request, the role name a read must report afterwards, and the
/// permission type and account access type the record must still carry.
struct CreateCase {
    case: &'static str,
    request: Value,
    reported_role_name: Option<String>,
    reported_permission_type: &'static str,
    reported_account_access_type: &'static str,
}

/// The creates the rule has to hold over. They span the permission type the minted record
/// carries, the account access type (with the units `ORGANIZATION` needs), both published
/// bounds of the member's own `@length`, and the other members a create may carry beside it.
fn creates() -> Vec<CreateCase> {
    vec![
        CreateCase {
            case: "the smallest create the model admits, carrying the member",
            request: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
        },
        CreateCase {
            case: "a customer-managed workspace carrying the member",
            request: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
            reported_permission_type: CUSTOMER_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
        },
        CreateCase {
            case: "organization account access with the organizational units that type needs",
            request: json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "ORGANIZATION",
        },
        CreateCase {
            case: "beside members no rule mentions: a name, a description and tags",
            request: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceName": "service-managed-with-organization-role",
                "workspaceDescription": "the member is stored whatever else is sent",
                "tags": {"team": "observability"},
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
        },
        CreateCase {
            case: "the shortest role name the member admits",
            request: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "organizationRoleName": SHORTEST_ROLE,
            }),
            reported_role_name: Some(SHORTEST_ROLE.to_string()),
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
        },
        CreateCase {
            case: "the longest role name the member admits",
            request: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "organizationRoleName": longest_role(),
            }),
            reported_role_name: Some(longest_role()),
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
        },
        CreateCase {
            case: "a create that carries no member at all",
            request: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            reported_role_name: None,
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
        },
    ]
}

/// THE RULE on the create: the member is stored whatever permission type and account access
/// type the minted record carries, `DescribeWorkspace` reports it, and neither of those two
/// members is moved by it.
#[tokio::test]
async fn create_workspace_stores_organization_role_name_on_any_workspace() {
    let router = emulator();
    for row in creates() {
        let CreateCase {
            case,
            request,
            reported_role_name,
            reported_permission_type,
            reported_account_access_type,
        } = row;
        let held_before = workspace_count(&router).await;

        let created = create(&router, request).await;
        assert_eq!(
            created.status, ACCEPTED_STATUS,
            "case {case:?}: expected HTTP {ACCEPTED_STATUS}, got {} with {:?}",
            created.status, created.body
        );
        let id = workspace_of(&created)["id"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the create must answer a workspace id, got {:?}",
                    created.body
                )
            })
            .to_string();
        let held_after = workspace_count(&router).await;
        assert_eq!(
            held_after,
            held_before + 1,
            "case {case:?}: the accepted create must mint one workspace, the account went \
             from {held_before} to {held_after}"
        );

        // Read the record back through the implemented reader: what the create stored is
        // what a later caller sees.
        let described = workspace_of(&describe(&router, &id).await);
        let expected = reported_role_name.map(Value::from).unwrap_or(Value::Null);
        assert_eq!(
            at(&described, "/organizationRoleName"),
            expected,
            "case {case:?}: expected {MEMBER} {expected:?}, got {:?}",
            at(&described, "/organizationRoleName")
        );
        assert_eq!(
            at(&described, "/permissionType"),
            json!(reported_permission_type),
            "case {case:?}: expected permissionType {reported_permission_type}, got {:?}",
            at(&described, "/permissionType")
        );
        assert_eq!(
            at(&described, "/accountAccessType"),
            json!(reported_account_access_type),
            "case {case:?}: expected accountAccessType {reported_account_access_type}, got \
             {:?}",
            at(&described, "/accountAccessType")
        );
    }
}

/// One sequence of calls to the writers of a workspace record: the create it starts from,
/// the updates sent in order with the status the rule gives each, and what
/// `DescribeWorkspace` must report once the whole sequence has run.
struct Sequence {
    case: &'static str,
    created_with: Value,
    updates: Vec<(Value, u16)>,
    reported_permission_type: &'static str,
    reported_account_access_type: &'static str,
    reported_role_name: Option<String>,
}

/// The sequences the rule has to hold over. They span WHICH call writes the member (the
/// create, one update, a later one that replaces it), the permission type the record carries
/// when it is written and what a later switch of that type does to the stored name, the
/// account access type, both published bounds of the member's own `@length`, how many calls
/// the sequence makes, and the other members the requests carry.
fn sequences_of_calls() -> Vec<Sequence> {
    vec![
        Sequence {
            case: "the member is set on a service-managed workspace, the documented order \
                   before a permission switch",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![(
                json!({"organizationRoleName": ORGANIZATION_ROLE}),
                ACCEPTED_STATUS,
            )],
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
        },
        Sequence {
            case: "the member set on a service-managed workspace survives the later switch \
                   to customer managed",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![
                (
                    json!({"organizationRoleName": ORGANIZATION_ROLE}),
                    ACCEPTED_STATUS,
                ),
                (
                    json!({
                        "permissionType": CUSTOMER_MANAGED,
                        "workspaceRoleArn": CREATED_ROLE,
                    }),
                    ACCEPTED_STATUS,
                ),
            ],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
        },
        Sequence {
            case: "the member and the permission switch in ONE request",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![(
                json!({
                    "permissionType": CUSTOMER_MANAGED,
                    "workspaceRoleArn": CREATED_ROLE,
                    "organizationRoleName": SHORTEST_ROLE,
                }),
                ACCEPTED_STATUS,
            )],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
            reported_role_name: Some(SHORTEST_ROLE.to_string()),
        },
        Sequence {
            case: "a stored member is replaced by a later update, and the longest value the \
                   member admits is stored like any other",
            created_with: json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            updates: vec![
                (json!({"organizationRoleName": longest_role()}), ACCEPTED_STATUS),
                (
                    json!({
                        "workspaceRoleArn": UPDATED_ROLE,
                        "workspaceName": "customer-managed-by-the-api",
                    }),
                    ACCEPTED_STATUS,
                ),
            ],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_account_access_type: "ORGANIZATION",
            reported_role_name: Some(longest_role()),
        },
        Sequence {
            case: "a record no call ever carries the member on reports none",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![
                (
                    json!({"workspaceDescription": "the member is never carried"}),
                    ACCEPTED_STATUS,
                ),
                (json!({"permissionType": SERVICE_MANAGED}), ACCEPTED_STATUS),
            ],
            reported_permission_type: SERVICE_MANAGED,
            reported_account_access_type: "CURRENT_ACCOUNT",
            reported_role_name: None,
        },
    ]
}

/// THE RULE over a SEQUENCE of calls: the member is written wherever a request carries it,
/// it survives every later write that does not replace it, and no write of it moves the
/// permission type or the account access type — so the state AWS reaches is reachable here
/// by the same calls.
#[tokio::test]
async fn any_sequence_of_calls_keeps_the_stored_organization_role_name() {
    let router = emulator();
    for sequence in sequences_of_calls() {
        let Sequence {
            case,
            created_with,
            updates,
            reported_permission_type,
            reported_account_access_type,
            reported_role_name,
        } = sequence;

        let id = active_workspace(&router, created_with).await;

        for (index, (patch, status)) in updates.into_iter().enumerate() {
            let stage = format!("at update {}", index + 1);
            let answered = update(&router, &id, patch).await;
            assert_eq!(
                answered.status, status,
                "case {case:?} {stage}: expected HTTP {status}, got {} with {:?}",
                answered.status, answered.body
            );
            settle(&router, &id, case).await;
        }

        let described = workspace_of(&describe(&router, &id).await);
        assert_eq!(
            at(&described, "/permissionType"),
            json!(reported_permission_type),
            "case {case:?}: expected permissionType {reported_permission_type}, got {:?}",
            at(&described, "/permissionType")
        );
        assert_eq!(
            at(&described, "/accountAccessType"),
            json!(reported_account_access_type),
            "case {case:?}: expected accountAccessType {reported_account_access_type}, got \
             {:?}",
            at(&described, "/accountAccessType")
        );
        let reported = at(&described, "/organizationRoleName");
        let expected = reported_role_name.map(Value::from).unwrap_or(Value::Null);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {MEMBER} {expected:?}, got {reported:?}"
        );
    }
}
