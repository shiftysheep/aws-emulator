// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ENVIRONMENT ROLE an environment of a domain is given.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. WHICH status an environment settles in is decided by the environment role it holds: an
//!    environment acts on the account it is placed in through that role, so one holding none
//!    settles `DISABLED` and one holding a role settles `ACTIVE`. An environment is provisioned
//!    WITHOUT a role, so it settles `DISABLED`, `AssociateEnvironmentRole` is the transition
//!    that takes it to `ACTIVE`, and `DisassociateEnvironmentRole` is the one that puts it back.
//! 2. An environment is provisioned WITHOUT an environment role and is given one afterwards:
//!    the role `AssociateEnvironmentRole` supplies becomes part of the stored environment, and
//!    because that CHANGES the environment it is deployed the same asynchronous way the
//!    creation was — the settled environment leaves the status it settled in for `UPDATING`
//!    under an UPDATE deployment of its own, and the clock owes it its settled status again,
//!    which a read materialises without anybody having written anything.
//! 3. The call carries the role it records, so giving an environment the role it ALREADY
//!    holds asks for what is stored, and taking away a role it does NOT hold asks for what is
//!    stored too: nothing is written, no second deployment is started and the environment stays
//!    exactly where it was — while any other role is a change and is deployed as one.
//! 4. The environment is resolved against the store: a domain this store serves none of is
//!    denied before anything is looked up, and an environment the domain does not hold is
//!    reported as the miss it is — including one that belongs to another domain.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use service_com_amazonaws_datazone_datazone::state::{
    not_permitted_message, ENVIRONMENT_STATUS_ACTIVE, ENVIRONMENT_STATUS_CREATING,
    ENVIRONMENT_STATUS_DISABLED, ENVIRONMENT_STATUS_UPDATING,
};

/// A GENEROUS deadline for a transition the clock owes an environment: far longer than the
/// service's own span, so a loaded host still reaches it. The wait is for the CONDITION; this
/// only bounds how long it is looked for.
const DEPLOYMENT_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The operation these cases drive, as the model names it — the name every denial of a
/// domain-scoped call carries.
const OPERATION: &str = "AssociateEnvironmentRole";

/// `value` as ONE path segment: a role ARN carries the `:` and `/` characters a segment of
/// the `.../roles/{environmentRoleArn}` URI cannot hold literally, so a client sends it
/// percent-encoded, exactly as it sends any other label value that needs escaping.
fn encoded(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// Give the environment `environment` of `domain` the environment role `role_arn`.
async fn associate_role(dz: &Emulator, domain: &str, environment: &str, role_arn: &str) -> Answer {
    dz.call(
        "PUT",
        &format!(
            "/v2/domains/{domain}/environments/{environment}/roles/{}",
            encoded(role_arn)
        ),
        None,
    )
    .await
}

/// Take the environment role `role_arn` away from the environment `environment` of `domain`.
async fn disassociate_role(
    dz: &Emulator,
    domain: &str,
    environment: &str,
    role_arn: &str,
) -> Answer {
    dz.call(
        "DELETE",
        &format!(
            "/v2/domains/{domain}/environments/{environment}/roles/{}",
            encoded(role_arn)
        ),
        None,
    )
    .await
}

/// Read one environment back.
async fn read_environment(dz: &Emulator, domain: &str, environment: &str) -> Answer {
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/environments/{environment}"),
        None,
    )
    .await
}

/// Look again until `GetEnvironment` reports `environment` in `status`, or a generous
/// deadline passes. Waits for the CONDITION the clock owes, never for a fixed time.
async fn await_environment_status(
    dz: &Emulator,
    domain: &str,
    environment: &str,
    status: &str,
) -> Answer {
    let started = Instant::now();
    loop {
        let answer = read_environment(dz, domain, environment).await;
        if answer.status == 200 && answer.s("status") == status {
            return answer;
        }
        assert!(
            started.elapsed() < DEPLOYMENT_DEADLINE,
            "environment {environment:?} never reached {status:?}: last answer {} {:?}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The blueprints Amazon DataZone registers with every domain, as the service reports them.
async fn managed_blueprints(dz: &Emulator, domain: &str) -> Vec<Value> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/environment-blueprints"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the blueprints of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("a domain holds managed blueprints, got {:?}", listed.body))
}

/// One domain holding one settled environment, as every case here needs: the domain, and the
/// id of an environment of it that has finished being provisioned — which, holding no
/// environment role yet, has settled `DISABLED`.
async fn settled_environment(dz: &Emulator, label: &str) -> (String, String) {
    let domain = dz.available_domain(label).await;
    let project = dz.project(&domain, "role owning project").await;
    let catalog = managed_blueprints(dz, &domain).await;
    let blueprint = catalog[0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a managed blueprint carries an id, got {:?}", catalog[0]))
        .to_string();
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/environments"),
            Some(json!({
                "name": "role bearing environment",
                "projectIdentifier": project,
                "environmentBlueprintIdentifier": blueprint,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the environment: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");
    await_environment_status(dz, &domain, &id, ENVIRONMENT_STATUS_DISABLED).await;
    (domain, id)
}

/// The `lastDeployment` members a report of an environment carries, as a case asserts on them.
fn deployment(reported: &Value) -> (String, String, Option<bool>) {
    let last = &reported["lastDeployment"];
    (
        last["deploymentId"].as_str().unwrap_or_default().to_string(),
        last["deploymentType"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        last["isDeploymentComplete"].as_bool(),
    )
}

#[tokio::test]
async fn an_associated_environment_role_is_deployed_onto_the_environment_and_read_back() {
    let dz = Emulator::new();
    let (domain, environment) = settled_environment(&dz, "environment-roles").await;

    // One row per FORM of role ARN a client hands this call, so the rule holds for the value
    // it is given rather than for one shape of value: a role of this account, a role under the
    // service-role path this emulator's own domain roles use, and a role of another account.
    // The forms are the ones `RoleArn`'s modelled pattern admits (smithy_query shape="RoleArn":
    // `^arn:aws[^:]*:iam::\d{12}:(role|role/service-role)/[\w+=,.@-]*$`); consecutive rows
    // name DIFFERENT roles, so each one is a change of the environment and the last row proves
    // a role REPLACES the one before it.
    let account = ::engine::emulator_account_id().to_string();
    let roles = vec![
        (
            "a role of this account",
            format!("arn:aws:iam::{account}:role/DataZoneEnvironmentRole"),
        ),
        (
            "a role under the service-role path",
            format!("arn:aws:iam::{account}:role/service-role/AmazonDataZoneEnvironment"),
        ),
        (
            "a role of another account",
            "arn:aws:iam::123456789012:role/their-environment-role".to_string(),
        ),
    ];

    let created_report = read_environment(&dz, &domain, &environment).await;
    let mut previous_deployment = deployment(&created_report.body).0;
    for (label, role_arn) in &roles {
        let settled_before = read_environment(&dz, &domain, &environment).await;
        let associated = associate_role(&dz, &domain, &environment, role_arn).await;
        assert_eq!(
            associated.status, 200,
            "case {label:?}: associating {role_arn:?}: expected 200, got {} {:?}",
            associated.status, associated.body
        );

        // The change is DEPLOYED: the environment has left its settled status for an UPDATE
        // deployment of its own, which is not the deployment it was reported with before.
        let updating = read_environment(&dz, &domain, &environment).await;
        assert_eq!(
            updating.s("status"),
            ENVIRONMENT_STATUS_UPDATING,
            "case {label:?}: expected the environment under deployment, got {:?}",
            updating.body
        );
        let (deployment_id, deployment_type, complete) = deployment(&updating.body);
        assert_eq!(
            (deployment_type.as_str(), complete),
            ("UPDATE", Some(false)),
            "case {label:?}: expected an UPDATE deployment in progress, got {:?}",
            updating.body["lastDeployment"]
        );
        assert_ne!(
            deployment_id, previous_deployment,
            "case {label:?}: expected a deployment of its own, got the earlier {deployment_id:?}"
        );

        // And the clock owes the environment its settled status back, with that same
        // deployment complete — materialised by a read, with nothing written for it.
        let settled = await_environment_status(
            &dz,
            &domain,
            &environment,
            ENVIRONMENT_STATUS_ACTIVE,
        )
        .await;
        assert_eq!(
            deployment(&settled.body),
            (deployment_id.clone(), "UPDATE".to_string(), Some(true)),
            "case {label:?}: expected the UPDATE deployment to have landed, got {:?}",
            settled.body["lastDeployment"]
        );
        // Giving the environment a role CHANGED it, while its creation instant stays put.
        assert_eq!(
            settled.body.get("createdAt"),
            settled_before.body.get("createdAt"),
            "case {label:?}: expected the creation instant to stay put, got {:?}",
            settled.body.get("createdAt")
        );
        assert_ne!(
            settled.body.get("updatedAt"),
            settled_before.body.get("updatedAt"),
            "case {label:?}: expected the association reported as the last update, got {:?}",
            settled.body.get("updatedAt")
        );
        previous_deployment = deployment_id;
    }
}

#[tokio::test]
async fn the_role_an_environment_already_holds_is_recorded_once() {
    let dz = Emulator::new();
    let (domain, environment) = settled_environment(&dz, "environment-role-repeats").await;
    let role_arn = format!(
        "arn:aws:iam::{}:role/DataZoneEnvironmentRole",
        ::engine::emulator_account_id()
    );

    let first = associate_role(&dz, &domain, &environment, &role_arn).await;
    assert_eq!(
        first.status, 200,
        "the first association: expected 200, got {} {:?}",
        first.status, first.body
    );
    let settled =
        await_environment_status(&dz, &domain, &environment, ENVIRONMENT_STATUS_ACTIVE).await;

    // Every later call naming the SAME role asks for what the environment already holds, so it
    // is answered without writing anything: the environment stays settled, under the one
    // deployment the first call started, and its last update does not move.
    for attempt in 1..=2 {
        let again = associate_role(&dz, &domain, &environment, &role_arn).await;
        assert_eq!(
            again.status, 200,
            "attempt {attempt}: repeating the association: expected 200, got {} {:?}",
            again.status, again.body
        );
        let reported = read_environment(&dz, &domain, &environment).await;
        assert_eq!(
            reported.body, settled.body,
            "attempt {attempt}: expected the environment left exactly as it was, got {:?}",
            reported.body
        );
    }
}

#[tokio::test]
async fn an_environment_a_role_cannot_be_given_to_is_the_miss_or_the_denial_it_is() {
    let dz = Emulator::new();
    let (domain, environment) = settled_environment(&dz, "environment-role-refusals").await;
    // A second domain holding no environment at all, so an environment of the FIRST domain is
    // addressed in a domain that really exists and really does not hold it.
    let other_domain = dz.available_domain("environment-role-other").await;
    let role_arn = format!(
        "arn:aws:iam::{}:role/DataZoneEnvironmentRole",
        ::engine::emulator_account_id()
    );

    // One row per way the pair the request addresses fails to name an environment this caller
    // may be given a role on: the domain is one the store serves none of (`DomainId`'s own
    // pattern, so the request is well formed), the environment is one the domain does not
    // hold, and the environment belongs to ANOTHER domain of the same store.
    let cases: Vec<(&str, String, String, u16, &str, String)> = vec![
        (
            "a domain this store serves none of",
            "dzd_0123456789abcdef".to_string(),
            environment.clone(),
            403,
            "AccessDeniedException",
            not_permitted_message(OPERATION),
        ),
        (
            "an environment the domain does not hold",
            domain.clone(),
            "no-such-environment".to_string(),
            404,
            "ResourceNotFoundException",
            "Environment not found".to_string(),
        ),
        (
            "an environment of another domain",
            other_domain.clone(),
            environment.clone(),
            404,
            "ResourceNotFoundException",
            "Environment not found".to_string(),
        ),
    ];

    for (label, addressed_domain, addressed_environment, status, code, message) in &cases {
        let refused = associate_role(&dz, addressed_domain, addressed_environment, &role_arn).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (*status, *code),
            "case {label:?}: expected {status} {code}, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.s("message"),
            *message,
            "case {label:?}: expected the message {message:?}, got {:?}",
            refused.body
        );
    }

    // And nothing was written by any of them: the environment is still the settled one it was,
    // holding no role no call gave it — so it is still settled on the status a role-less
    // environment earns.
    let reported = read_environment(&dz, &domain, &environment).await;
    assert_eq!(
        (reported.status, reported.s("status")),
        (200, ENVIRONMENT_STATUS_DISABLED.to_string()),
        "expected the environment untouched by the refusals, got {} {:?}",
        reported.status,
        reported.body
    );
    assert_eq!(
        deployment(&reported.body).1,
        "CREATE",
        "expected the environment still under its own creation, got {:?}",
        reported.body["lastDeployment"]
    );
}

/// One environment this suite takes through the whole role lifecycle: how it was created, and
/// the environment role it is given once it has settled.
struct Lifecycle {
    label: &'static str,
    /// The members the create carries beside the name and the project, so the rule is asserted
    /// for an environment made from a blueprint directly, one made from an environment profile,
    /// and one the request places in another account.
    members: Value,
    /// The role the case associates and then disassociates.
    role_arn: String,
}

#[tokio::test]
async fn the_environment_role_an_environment_holds_decides_the_status_it_settles_in() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-role-lifecycle").await;
    let project = dz.project(&domain, "lifecycle project").await;
    let catalog = managed_blueprints(&dz, &domain).await;
    let blueprint = catalog[0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a managed blueprint carries an id, got {:?}", catalog[0]))
        .to_string();
    let profile_answer = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/environment-profiles"),
            Some(json!({
                "name": "lifecycle profile",
                "projectIdentifier": project,
                "environmentBlueprintIdentifier": blueprint,
            })),
        )
        .await;
    assert_eq!(
        profile_answer.status, 201,
        "creating the environment profile: expected 201, got {} {:?}",
        profile_answer.status, profile_answer.body
    );
    let profile = profile_answer.s("id");

    // One row per way an environment comes about, each given a role ARN of a DIFFERENT form —
    // the forms `RoleArn`'s modelled pattern admits (smithy_query shape="RoleArn":
    // `^arn:aws[^:]*:iam::\d{12}:(role|role/service-role)/[\w+=,.@-]*$`) — so the status the
    // environment settles in follows from the role it holds and from nothing about how it was
    // made or which role it was handed.
    let account = ::engine::emulator_account_id().to_string();
    let cases = vec![
        Lifecycle {
            label: "made from a blueprint directly",
            members: json!({ "environmentBlueprintIdentifier": blueprint }),
            role_arn: format!("arn:aws:iam::{account}:role/DataZoneEnvironmentRole"),
        },
        Lifecycle {
            label: "made from an environment profile",
            members: json!({ "environmentProfileIdentifier": profile }),
            role_arn: format!(
                "arn:aws:iam::{account}:role/service-role/AmazonDataZoneEnvironment"
            ),
        },
        Lifecycle {
            label: "placed in another account by the request",
            members: json!({
                "environmentBlueprintIdentifier": blueprint,
                "environmentAccountIdentifier": "123456789012",
                "environmentAccountRegion": "eu-central-1",
            }),
            role_arn: "arn:aws:iam::123456789012:role/their-environment-role".to_string(),
        },
    ];

    for case in &cases {
        let mut body = json!({
            "name": case.label,
            "projectIdentifier": project,
        });
        for (member, value) in case.members.as_object().into_iter().flatten() {
            body[member.as_str()] = value.clone();
        }
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/environments"),
                Some(body),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the environment: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        assert_eq!(
            created.s("status"),
            ENVIRONMENT_STATUS_CREATING,
            "case {:?}: expected the accepted status, got {:?}",
            case.label,
            created.body
        );
        let environment = created.s("id");

        // The create supplies no environment role, so the status the clock settles the
        // environment in is the one an environment holding none earns: it is not usable, and
        // the deployment that provisioned it has still finished.
        let disabled =
            await_environment_status(&dz, &domain, &environment, ENVIRONMENT_STATUS_DISABLED).await;
        let (create_deployment, deployment_type, complete) = deployment(&disabled.body);
        assert_eq!(
            (deployment_type.as_str(), complete),
            ("CREATE", Some(true)),
            "case {:?}: expected the create's own deployment landed, got {:?}",
            case.label,
            disabled.body["lastDeployment"]
        );

        // Taking away a role the environment does not hold asks for the record as it already
        // stands, so it writes nothing: the environment is reported exactly as it was.
        let unheld = disassociate_role(
            &dz,
            &domain,
            &environment,
            &format!("arn:aws:iam::{account}:role/a-role-it-never-held"),
        )
        .await;
        assert_eq!(
            unheld.status, 200,
            "case {:?}: disassociating a role it does not hold: expected 200, got {} {:?}",
            case.label, unheld.status, unheld.body
        );
        let untouched = read_environment(&dz, &domain, &environment).await;
        assert_eq!(
            untouched.body, disabled.body,
            "case {:?}: expected the environment left exactly as it was, got {:?}",
            case.label, untouched.body
        );

        // Associating a role is what takes the environment into service: the change is
        // deployed, and the environment settles ACTIVE because it now holds one.
        let associated = associate_role(&dz, &domain, &environment, &case.role_arn).await;
        assert_eq!(
            associated.status, 200,
            "case {:?}: associating {:?}: expected 200, got {} {:?}",
            case.label, case.role_arn, associated.status, associated.body
        );
        let updating = read_environment(&dz, &domain, &environment).await;
        assert_eq!(
            updating.s("status"),
            ENVIRONMENT_STATUS_UPDATING,
            "case {:?}: expected the environment under deployment, got {:?}",
            case.label,
            updating.body
        );
        let (associating_deployment, deployment_type, complete) = deployment(&updating.body);
        assert_eq!(
            (deployment_type.as_str(), complete),
            ("UPDATE", Some(false)),
            "case {:?}: expected an UPDATE deployment in progress, got {:?}",
            case.label,
            updating.body["lastDeployment"]
        );
        assert_ne!(
            associating_deployment, create_deployment,
            "case {:?}: expected a deployment of its own, got the create's {create_deployment:?}",
            case.label
        );
        let active =
            await_environment_status(&dz, &domain, &environment, ENVIRONMENT_STATUS_ACTIVE).await;
        assert_eq!(
            deployment(&active.body),
            (associating_deployment, "UPDATE".to_string(), Some(true)),
            "case {:?}: expected the UPDATE deployment to have landed, got {:?}",
            case.label,
            active.body["lastDeployment"]
        );

        // And taking that role away again puts the environment back where it started: it holds
        // no role to act through, so it settles DISABLED once that change has been deployed.
        let removed = disassociate_role(&dz, &domain, &environment, &case.role_arn).await;
        assert_eq!(
            removed.status, 200,
            "case {:?}: disassociating {:?}: expected 200, got {} {:?}",
            case.label, case.role_arn, removed.status, removed.body
        );
        let removing = read_environment(&dz, &domain, &environment).await;
        assert_eq!(
            removing.s("status"),
            ENVIRONMENT_STATUS_UPDATING,
            "case {:?}: expected the removal under deployment, got {:?}",
            case.label,
            removing.body
        );
        let settled =
            await_environment_status(&dz, &domain, &environment, ENVIRONMENT_STATUS_DISABLED).await;
        assert_eq!(
            deployment(&settled.body).2,
            Some(true),
            "case {:?}: expected the removal's deployment to have landed, got {:?}",
            case.label,
            settled.body["lastDeployment"]
        );
        // The environment is the one it always was: only its status and its deployment moved.
        assert_eq!(
            settled.body.get("createdAt"),
            created.body.get("createdAt"),
            "case {:?}: expected the creation instant to stay put, got {:?}",
            case.label,
            settled.body.get("createdAt")
        );
    }
}
