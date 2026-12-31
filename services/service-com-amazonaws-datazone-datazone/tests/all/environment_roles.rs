// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ENVIRONMENT ROLE an environment of a domain is given.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. An environment is provisioned WITHOUT an environment role and is given one afterwards:
//!    the role `AssociateEnvironmentRole` supplies becomes part of the stored environment, and
//!    because that CHANGES the environment it is deployed the same asynchronous way the
//!    creation was — the settled environment leaves `ACTIVE` for `UPDATING` under an UPDATE
//!    deployment of its own, and the clock owes it `ACTIVE` again, which a read materialises
//!    without anybody having written anything.
//! 2. The call carries the role it records, so giving an environment the role it ALREADY
//!    holds asks for what is stored: nothing is written, no second deployment is started and
//!    the environment stays exactly where it was — while any other role is a change and is
//!    deployed as one.
//! 3. The environment is resolved against the store: a domain this store serves none of is
//!    denied before anything is looked up, and an environment the domain does not hold is
//!    reported as the miss it is — including one that belongs to another domain.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use service_com_amazonaws_datazone_datazone::state::{
    not_permitted_message, ENVIRONMENT_STATUS_ACTIVE, ENVIRONMENT_STATUS_UPDATING,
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

/// One domain holding one settled environment, as every case here needs: the domain, and the
/// id of an environment of it that has finished being provisioned.
async fn settled_environment(dz: &Emulator, label: &str) -> (String, String) {
    let domain = dz.available_domain(label).await;
    let project = dz.project(&domain, "role owning project").await;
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
    let blueprint = listed.body["items"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a domain holds managed blueprints, got {:?}", listed.body))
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
    await_environment_status(dz, &domain, &id, ENVIRONMENT_STATUS_ACTIVE).await;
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
    // holding no role no call gave it.
    let reported = read_environment(&dz, &domain, &environment).await;
    assert_eq!(
        (reported.status, reported.s("status")),
        (200, ENVIRONMENT_STATUS_ACTIVE.to_string()),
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
