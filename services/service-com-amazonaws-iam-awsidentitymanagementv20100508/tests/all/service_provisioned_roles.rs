// SPDX-License-Identifier: CC0-1.0

//! WHEN the service-linked role a service provisions exists in an account, read end to end
//! over the awsQuery wire.
//!
//! RULE under test: a service-linked role is "predefined by the service" and controlled by
//! it rather than by the account, but it does not EXIST in an account until that service
//! provisions it there — through `CreateServiceLinkedRole`. Until then IAM holds no role
//! under the name AWS publishes for the service and `GetRole` on it answers
//! `NoSuchEntity` (HTTP 404) with the one sentence this service words a missing role with,
//! exactly as for a name no service publishes at all. Once the role is created it is
//! reported from the account's own record — at `/aws-service-role/<principal>/`, with the
//! ARN of that path and name, a trust policy whose one statement lets that principal
//! assume it, and the `CreateDate` of the call that created it — and once the account
//! gives it up, no read reports a role under that name again until one is created.
//!
//! The only roles an account starts out holding are the two AWS creates WITH the account
//! (`tests/all/account_creation_roles.rs`): every other row of the published catalog names
//! a role that must be created before anything reports it. A client's documented probe
//! ("has this service's role been provisioned yet?") therefore answers from state rather
//! than from a catalog, which is what lets a poll for either answer converge.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the
//! service principal and its label count, the shape of the published name (named for the
//! service, for a feature of it, or carrying a resource-type suffix), the case the request
//! spells the name in, whether any service publishes the name at all, and whether the role
//! has been created, deleted or created again. The awsQuery harness (router, call,
//! element) is the one `tests/all/user_lifecycle.rs` owns, so every suite in this crate
//! builds and reads a request the same way.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
    account_creation_role_names, PUBLISHED_SERVICE_LINKED_ROLE_NAMES,
};

use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// The default maximum session duration a role carries when nothing set one
/// (`CreateRole$MaxSessionDuration`'s documented default of one hour), as the
/// service reports it.
const DEFAULT_MAX_SESSION_DURATION: &str = "3600";

/// Catalog rows written out by hand — the service principal and the role name AWS
/// publishes for it — so this suite pins the catalog's CONTENT independently of the
/// table the service reads.
///
/// Source: the "Using service-linked roles for <service>" page of each service's own
/// user guide, the same documentation
/// `src/state/service_linked_role_catalog.rs`'s `PUBLISHED_SERVICE_LINKED_ROLE_NAMES`
/// cites. Rows span a name that is a feature of a service rather than the service itself
/// (AWS Backup Audit Manager's report runner, under the three-label principal
/// `reports.backup.amazonaws.com`), the plain service's own role, a name nothing like
/// the principal's first label, and one carrying the resource type it scales.
const PUBLISHED_ROWS: &[(&str, &str)] = &[
    ("reports.backup.amazonaws.com", "AWSServiceRoleForBackupReports"),
    ("backup.amazonaws.com", "AWSServiceRoleForBackup"),
    ("ops.apigateway.amazonaws.com", "AWSServiceRoleForAPIGateway"),
    (
        "ecs.application-autoscaling.amazonaws.com",
        "AWSServiceRoleForApplicationAutoScaling_ECSService",
    ),
    // A name whose capitalisation the principal does not carry: the principal is
    // `codestar-notifications`, the published role is AWSServiceRoleForCodeStarNotifications
    // ("Using service-linked roles for AWS CodeStar Notifications").
    (
        "codestar-notifications.amazonaws.com",
        "AWSServiceRoleForCodeStarNotifications",
    ),
];

/// The `Role` members a read reports, pulled off one response body.
#[derive(Debug, PartialEq, Eq)]
struct ReadRole {
    role_name: String,
    path: String,
    role_id: String,
    arn: String,
    create_date: String,
    max_session_duration: String,
    trust_policy: String,
}

/// Read the role one response body carries.
fn read_role(body: &str) -> ReadRole {
    ReadRole {
        role_name: element(body, "RoleName"),
        path: element(body, "Path"),
        role_id: element(body, "RoleId"),
        arn: element(body, "Arn"),
        create_date: element(body, "CreateDate"),
        max_session_duration: element(body, "MaxSessionDuration"),
        trust_policy: crate::user_lifecycle::document_element(body, "AssumeRolePolicyDocument"),
    }
}

/// Assert `GetRole` reports no role under `role_name`: 404 `NoSuchEntity` with the one
/// sentence this service words a missing role with, the requested name substituted.
async fn assert_not_found(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_name: &str,
) {
    let (status, body) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(status, 404, "case {case:?}: expected 404, got {status}: {body}");
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "case {case:?}: expected NoSuchEntity, got {:?}",
        error_code(&body)
    );
    let expected = format!("The role with name {role_name} cannot be found.");
    assert_eq!(
        element(&body, "Message"),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        element(&body, "Message")
    );
}

/// RULE: a role name AWS PUBLISHES for a service names a role only once that service has
/// provisioned it, so in an account where nothing has, `GetRole` on EVERY published name
/// answers `NoSuchEntity` — except the two roles AWS creates with the account itself,
/// which it holds from the start.
#[tokio::test]
async fn a_published_name_names_no_role_until_its_service_provisions_it() {
    let router = router();
    let held_from_the_start = account_creation_role_names();
    let mut refused = 0_usize;

    // Rows: every catalog entry, so the rule is asserted over the whole class of
    // published names rather than over the one a fixture happens to read.
    for (_, published_name) in PUBLISHED_SERVICE_LINKED_ROLE_NAMES {
        if held_from_the_start.contains(published_name) {
            // AWS creates this one WITH the account, so the account holds it already
            // (`tests/all/account_creation_roles.rs` owns that rule).
            let (status, body) = call(&router, "GetRole", &[("RoleName", published_name)]).await;
            assert_eq!(
                status, 200,
                "case {published_name:?}: expected the role AWS creates with the account to \
                 be reported, got {status}: {body}"
            );
            continue;
        }
        assert_not_found(&router, published_name, published_name).await;
        refused += 1;
    }

    assert_eq!(
        refused,
        PUBLISHED_SERVICE_LINKED_ROLE_NAMES.len() - held_from_the_start.len(),
        "expected every published name but the account-creation roles to be refused, got \
         {refused}"
    );
}

/// RULE: the create is what brings the role into existence, so the probe answers
/// `NoSuchEntity` before it, reports the role AFTER it — filed under
/// `/aws-service-role/<principal>/`, with the ARN of that path and name, the service's own
/// `MaxSessionDuration` default, a trust policy whose one statement lets that principal
/// assume it, and the `CreateDate` of the call that created it — and answers
/// `NoSuchEntity` again once the account gives the role up.
#[tokio::test]
async fn the_role_is_reported_between_its_create_and_its_deletion() {
    let mut rows_read = 0_usize;

    for (service_principal, published_name) in PUBLISHED_ROWS {
        // A router of its own per row, so one row's create never explains another's.
        let router = router();
        let case = *published_name;

        assert_not_found(&router, case, published_name).await;

        let (status, created) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", service_principal)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to succeed, got {status}: {created}"
        );

        // Read back twice, because a client POLLS for the role: the record is the same
        // every read, which is what makes the poll converge.
        let mut first: Option<ReadRole> = None;
        for attempt in 0..2 {
            let (status, body) = call(&router, "GetRole", &[("RoleName", published_name)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 on read {attempt}, got {status}: {body}"
            );
            let role = read_role(&body);
            match &first {
                None => first = Some(role),
                Some(expected) => assert_eq!(
                    &role, expected,
                    "case {case:?}: expected the same record every read, got {role:?}"
                ),
            }
        }
        let role = first.expect("the role was read at least once");

        assert_eq!(
            role.role_name, *published_name,
            "case {case:?}: expected the published role name, got {:?}",
            role.role_name
        );
        let expected_path = format!("/aws-service-role/{service_principal}/");
        assert_eq!(
            role.path, expected_path,
            "case {case:?}: expected the service-linked role path {expected_path:?}, got {:?}",
            role.path
        );
        let expected_arn = format!(
            "arn:aws:iam::{}:role{expected_path}{published_name}",
            account_id()
        );
        assert_eq!(
            role.arn, expected_arn,
            "case {case:?}: expected the ARN {expected_arn:?}, got {:?}",
            role.arn
        );
        assert_eq!(
            role.max_session_duration, DEFAULT_MAX_SESSION_DURATION,
            "case {case:?}: expected the default maximum session duration, got {:?}",
            role.max_session_duration
        );

        // `Role$RoleId` is `idType`: len 16..128, pattern ^[\w]+$
        // (`smithy_query(query="shape", shape="Role")`), and it identifies the role,
        // so no two roles share one.
        assert!(
            (16..=128).contains(&role.role_id.chars().count()),
            "case {case:?}: expected a RoleId of 16..128 characters, got {:?}",
            role.role_id
        );
        assert!(
            role.role_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "case {case:?}: expected a RoleId matching ^[\\w]+$, got {:?}",
            role.role_id
        );
        // An id identifies ONE role, so the created role's differs from those of the roles
        // the same account already holds.
        for held in account_creation_role_names() {
            let (status, body) = call(&router, "GetRole", &[("RoleName", held)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {held:?} to be reported, got {status}: {body}"
            );
            assert_ne!(
                element(&body, "RoleId"),
                role.role_id,
                "case {case:?}: expected a RoleId distinct from {held:?}'s, got the repeat {:?}",
                role.role_id
            );
        }

        // `Role$CreateDate` is a timestamp, rendered by awsQuery in date-time form. The
        // role was created by the call above, so the instant is that call's rather than
        // the fixed one a record nothing created would carry: a record standing in for a
        // role no service provisioned is exactly what this rule rules out.
        let create_date = aws_smithy_types::DateTime::from_str(
            &role.create_date,
            aws_smithy_types::date_time::Format::DateTime,
        )
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected an ISO-8601 CreateDate, got {:?}: {error}",
                role.create_date
            )
        });
        assert!(
            create_date.secs() > 0,
            "case {case:?}: expected the CreateDate of the call that created the role, got \
             {:?}",
            role.create_date
        );

        // The trust policy is the role's link to its service: the one statement that
        // lets THAT principal assume it.
        let document: serde_json::Value = serde_json::from_str(&role.trust_policy)
            .unwrap_or_else(|error| panic!("case {case:?}: {error} in {:?}", role.trust_policy));
        let statement = &document["Statement"][0];
        crate::service_linked_roles::assert_trusts_the_service(case, statement, service_principal);

        rows_read += 1;

        // And the account gives the role up: nothing reports one under that name again.
        let (status, body) = call(
            &router,
            "DeleteServiceLinkedRole",
            &[("RoleName", published_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the deletion to be submitted, got {status}: {body}"
        );
        assert_not_found(&router, case, published_name).await;
        assert_not_found(&router, case, published_name).await;
    }

    assert_eq!(
        rows_read,
        PUBLISHED_ROWS.len(),
        "expected every row to be read, got {rows_read}"
    );
}

/// RULE: the published role name belongs to the SERVICE, not to the spelling of a
/// request, so once the role exists every ASCII-case spelling of its name resolves the
/// same record — and before it exists, every spelling is refused alike.
#[tokio::test]
async fn the_name_resolves_the_same_record_however_it_is_spelled() {
    for (service_principal, published_name) in PUBLISHED_ROWS {
        let router = router();
        // Rows: the published spelling, lower case, upper case — IAM entity names
        // "are not distinguished by case" (`CreateRole$RoleName`) — and the
        // published spelling again, read after the others.
        let spellings = [
            (*published_name).to_string(),
            published_name.to_ascii_lowercase(),
            published_name.to_ascii_uppercase(),
            (*published_name).to_string(),
        ];
        for spelling in &spellings {
            assert_not_found(
                &router,
                &format!("{published_name} as {spelling}, before the create"),
                spelling,
            )
            .await;
        }

        let (status, body) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", service_principal)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {published_name:?}: the fixture create must succeed, got {status}: {body}"
        );

        let mut first: Option<ReadRole> = None;
        for spelling in &spellings {
            let case = format!("{published_name} as {spelling}");
            let (status, body) = call(&router, "GetRole", &[("RoleName", spelling.as_str())]).await;
            assert_eq!(status, 200, "case {case:?}: expected 200, got {status}: {body}");
            let role = read_role(&body);
            assert_eq!(
                role.role_name, *published_name,
                "case {case:?}: expected the role reported under its published name, got {:?}",
                role.role_name
            );
            assert_eq!(
                role.path,
                format!("/aws-service-role/{service_principal}/"),
                "case {case:?}: expected the principal's service-linked path, got {:?}",
                role.path
            );
            match &first {
                None => first = Some(role),
                Some(expected) => assert_eq!(
                    &role, expected,
                    "case {case:?}: expected the same record every read, got {role:?}"
                ),
            }
        }
    }
}

/// RULE: a read reports; it stores nothing — so probing for the roles no service has
/// provisioned leaves the account's own collection of roles exactly as it was, and
/// `ListRoles` still enumerates only the roles the ACCOUNT holds.
#[tokio::test]
async fn probing_for_a_role_leaves_the_accounts_own_roles_untouched() {
    let router = router();
    // The account that has created no role of its own still holds the roles AWS created
    // WITH it (`tests/all/account_creation_roles.rs`), and nothing below creates or
    // deletes one, so that is what every listing here must report.
    let held = crate::account_creation_roles::roles_in_account_order(&[]);

    let (status, body) = call(&router, "ListRoles", &[]).await;
    assert_eq!(status, 200, "expected ListRoles 200, got {status}: {body}");
    assert_eq!(
        elements(&body, "RoleName"),
        held,
        "expected the roles the account holds to be listed, got {:?}",
        elements(&body, "RoleName")
    );

    // Rows: every catalog row is probed, twice, so any write a read performed would
    // show up in the listing below.
    for (_, published_name) in PUBLISHED_SERVICE_LINKED_ROLE_NAMES {
        for _ in 0..2 {
            let (status, _) = call(&router, "GetRole", &[("RoleName", published_name)]).await;
            assert!(
                status == 200 || status == 404,
                "case {published_name:?}: expected the probe to be answered, got {status}"
            );
        }
    }

    let (status, body) = call(&router, "ListRoles", &[]).await;
    assert_eq!(status, 200, "expected ListRoles 200, got {status}: {body}");
    assert_eq!(
        elements(&body, "RoleName"),
        held,
        "a read stored a role: expected the account's roles to be untouched, got {:?}",
        elements(&body, "RoleName")
    );

    // And a create is what puts a role in the account's collection: every later read
    // reports that record, and the listing carries it beside the account-creation roles.
    for (service_principal, published_name) in PUBLISHED_ROWS {
        let router = crate::user_lifecycle::router();
        let (status, created) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", service_principal)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {published_name:?}: expected the create to succeed, got {status}: {created}"
        );
        let created_id = element(&created, "RoleId");
        let (status, fetched) = call(&router, "GetRole", &[("RoleName", published_name)]).await;
        assert_eq!(
            status, 200,
            "case {published_name:?}: expected GetRole 200, got {status}: {fetched}"
        );
        assert_eq!(
            element(&fetched, "RoleId"),
            created_id,
            "case {published_name:?}: expected the created record to be reported, got {:?}",
            element(&fetched, "RoleId")
        );
        let (status, listed) = call(&router, "ListRoles", &[]).await;
        assert_eq!(
            status, 200,
            "case {published_name:?}: expected ListRoles 200, got {status}: {listed}"
        );
        assert_eq!(
            elements(&listed, "RoleName"),
            crate::account_creation_roles::roles_in_account_order(&[published_name]),
            "case {published_name:?}: expected the created role beside the ones AWS created \
             with the account, got {:?}",
            elements(&listed, "RoleName")
        );
    }
}

/// RULE: `NoSuchEntity` (HTTP 404) is reserved for a name the account holds no role
/// under, so a name no service publishes is not found however much it looks like one
/// that is.
#[tokio::test]
async fn a_name_no_service_publishes_is_still_not_found() {
    let router = router();

    // Rows: near-misses of a published name (one character short, one character
    // long, the feature name split off), the name `CreateServiceLinkedRole` DERIVES
    // for a principal AWS publishes no name for, the bare prefix, a name of no
    // particular shape, and one at the longest length `roleNameType` admits (64).
    let longest = "r".repeat(64);
    let absent = [
        "AWSServiceRoleForBackupReport",
        "AWSServiceRoleForBackupReportss",
        "AWSServiceRoleForReports",
        // The name a mechanical transformation of `mediaconvert.amazonaws.com` produces:
        // AWS Elemental MediaConvert acts through a role the customer creates, so AWS
        // publishes no service-linked role name for it.
        "AWSServiceRoleForMediaconvert",
        "AWSServiceRoleFor",
        "nobody",
        longest.as_str(),
    ];
    for name in absent {
        assert_not_found(&router, name, name).await;
    }
}

/// RULE: the catalog of published names is AWS's, not this emulator's — each row
/// names the role that service's own documentation names — so the role that service
/// provisions is filed and read under exactly that name.
#[tokio::test]
async fn the_published_rows_name_the_roles_aws_documents() {
    for (service_principal, published_name) in PUBLISHED_ROWS {
        let router = router();
        assert!(
            PUBLISHED_SERVICE_LINKED_ROLE_NAMES
                .iter()
                .any(|(principal, name)| principal == service_principal && name == published_name),
            "case {published_name:?}: expected the catalog to carry the documented row for \
             {service_principal:?}"
        );
        let (status, created) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", service_principal)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {published_name:?}: expected the create to succeed, got {status}: {created}"
        );
        assert_eq!(
            element(&created, "RoleName"),
            *published_name,
            "case {published_name:?}: expected the create to file the role under the \
             documented name, got {:?}",
            element(&created, "RoleName")
        );
        let (status, body) = call(&router, "GetRole", &[("RoleName", published_name)]).await;
        assert_eq!(
            status, 200,
            "case {published_name:?}: expected 200, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Path"),
            format!("/aws-service-role/{service_principal}/"),
            "case {published_name:?}: expected the role to be linked to {service_principal:?}, \
             got {:?}",
            element(&body, "Path")
        );
    }
}
