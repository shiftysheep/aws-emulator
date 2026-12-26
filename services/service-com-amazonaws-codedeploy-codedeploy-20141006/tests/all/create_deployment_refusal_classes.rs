// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal `CreateDeployment` answers a request it will not serve with, driven
//! over the wire.
//!
//! Two rules, both about the error document rather than the status:
//!
//! RULE 1 (a value outside an enumerated member's value set): such a value is
//! refused 400 with the modelled error of that member's own domain, worded with the
//! sentence that error owns — the submitted value, then fixed text naming the
//! member's type and the options the service accepts — and never with the boundary
//! validator's clause about a member path and the model's value set. The member here
//! is `fileExistsBehavior`, whose domain error is
//! `InvalidFileExistsBehaviorException`.
//!
//! RULE 2 (what is judged first): a verdict on the deployment the REQUEST DESCRIBES
//! is reached before a verdict on the deployment group's capacity to run another
//! deployment right now. A restart deployment deploys the revision the group last
//! deployed successfully, so a group that has deployed nothing successfully holds no
//! revision for it to restart and the call is refused with
//! `RevisionDoesNotExistException` — even while a deployment of that group is still
//! in flight, which is what `DeploymentLimitExceededException` is about.
//!
//! Every case goes through the same front door a client uses — the shared
//! [`Emulator`] harness in `codedeploy_lifecycle` — so the awsJson1_1 envelope, the
//! boundary validator and this service's refusal wording are all exercised.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, error_sentence, s3_revision, terminal_deployment, Emulator,
};

/// The service role every deployment group here is created with.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The predefined deployment configuration that takes ONE instance out of service at
/// a time, so a deployment of several instances works through them in waves and is
/// held open while this suite asks what a second call to the group answers.
const ONE_AT_A_TIME: &str = "CodeDeployDefault.OneAtATime";

/// Create an application on the EC2/on-premises platform with one deployment group
/// on it, selecting the instances tagged `Fleet=<application>`.
async fn given_group(emulator: &Emulator, application: &str, group: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": SERVICE_ROLE,
                "deploymentConfigName": ONE_AT_A_TIME,
                "onPremisesInstanceTagFilters": [
                    {"Key": "Fleet", "Value": application, "Type": "KEY_AND_VALUE"},
                ],
            }),
        )
        .await;
}

/// Register `instance` and tag it into `application`'s fleet, so the group above
/// resolves it as a target.
async fn given_on_premises_instance(emulator: &Emulator, application: &str, instance: &str) {
    emulator
        .ok(
            "RegisterOnPremisesInstance",
            json!({
                "instanceName": instance,
                "iamUserArn": format!(
                    "arn:aws:iam::{}:user/{instance}",
                    engine::emulator_account_id()
                ),
            }),
        )
        .await;
    emulator
        .ok(
            "AddTagsToOnPremisesInstances",
            json!({
                "instanceNames": [instance],
                "tags": [{"Key": "Fleet", "Value": application, "Type": "KEY_AND_VALUE"}],
            }),
        )
        .await;
}

/// The options a deployment may state for a file already in its target location, as
/// the model declares them
/// (`smithy_query(query="shape",shape="FileExistsBehavior")`: DISALLOW | OVERWRITE |
/// RETAIN).
const FILE_EXISTS_BEHAVIORS: &[&str] = &["DISALLOW", "OVERWRITE", "RETAIN"];

/// The sentence CodeDeploy refuses the stated `value` with: the value leads it, and
/// the rest is fixed text naming the member's type and the options in the service's
/// own prose order. Built here from the row's own value rather than copied from a
/// recording.
fn expected_sentence(value: &str) -> String {
    format!(
        "{value} is not a valid FileExistsBehavior option. Valid options include OVERWRITE, \
         RETAIN, and DISALLOW."
    )
}

/// RULE 1: a `fileExistsBehavior` outside its value set is refused with
/// `InvalidFileExistsBehaviorException` and that error's own sentence.
///
/// Rows differ along the FORM of the value the request stated: an option name the
/// service does not have at all, one it does have in another case, one carrying a
/// separator, and the empty string — the class the rule generalises over. None of
/// them is one of the modelled options, which the row below the table pins.
#[tokio::test]
async fn a_file_exists_behavior_outside_its_set_states_its_own_errors_sentence() {
    let emulator = Emulator::new();
    let application = "file-exists-refusals";
    let group = format!("{application}-dg");
    given_group(&emulator, application, &group).await;

    let rows: &[(&str, &str)] = &[
        ("an option the service does not have at all", "REPLACE"),
        ("an option the service has, in the wrong case", "overwrite"),
        ("an option named with a separator", "OVER_WRITE"),
        ("an option stated as nothing at all", ""),
    ];

    for (case, value) in rows {
        assert!(
            !FILE_EXISTS_BEHAVIORS.contains(value),
            "case {case:?}: the row must state a value outside the modelled set, got {value:?}"
        );
        let (status, body) = emulator
            .call(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": s3_revision("artifacts", "app.zip"),
                    "fileExistsBehavior": value,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidFileExistsBehaviorException"),
            "case {case:?}: expected 400 InvalidFileExistsBehaviorException, got {status} with \
             {body:?}"
        );
        let expected = expected_sentence(value);
        let actual = error_sentence(&body, case);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("constraint")
                && !actual.contains("enum value set")
                && !actual.contains("'fileExistsBehavior'"),
            "case {case:?}: expected the error's own sentence rather than the boundary \
             validator's clause, got {actual:?}"
        );
        assert!(
            body["deploymentId"].is_null(),
            "case {case:?}: a refused deployment must not be created, got {body:?}"
        );
    }
}

/// RULE 1, the other side of it: every option the model DOES declare is served, and
/// the deployment reads back under the option it was created with — so the rule
/// above cannot be satisfied by refusing the member outright.
///
/// Rows are the modelled value set itself, each deployed to a deployment group of
/// its own so no row waits on another's deployment.
#[tokio::test]
async fn every_modelled_file_exists_behavior_is_served_and_reads_back() {
    let emulator = Emulator::new();
    let application = "file-exists-served";
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;

    for behavior in FILE_EXISTS_BEHAVIORS {
        let group = format!("{application}-{}", behavior.to_lowercase());
        emulator
            .ok(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "serviceRoleArn": SERVICE_ROLE,
                }),
            )
            .await;
        let (status, body) = emulator
            .call(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": s3_revision("artifacts", "app.zip"),
                    "fileExistsBehavior": behavior,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {behavior:?}: expected the deployment to be created, got {status} with {body:?}"
        );
        let deployment_id = body["deploymentId"].as_str().unwrap_or_default().to_string();
        let info = emulator
            .ok("GetDeployment", json!({"deploymentId": deployment_id}))
            .await["deploymentInfo"]
            .clone();
        assert_eq!(
            info["fileExistsBehavior"].as_str(),
            Some(*behavior),
            "case {behavior:?}: expected the deployment to read back under it, got {info:?}"
        );
    }
}

/// `RevisionDoesNotExistException` (HTTP 400): the sentence a restart of a deployment
/// group holding no target revision is refused with. Fixed text in full — no name, id
/// or value of the request or of the store stands in it.
const RESTART_WITHOUT_TARGET_REVISION: &str =
    "No target revision associated with the deployment group, so there is no revision to \
     restart. A restart requires a previous successful deployment.";

/// RULE 2: the revision a restart has no source for is answered before the
/// deployment group's own active deployment, and the concurrency refusal still
/// stands for a restart that DOES have one.
///
/// The rows walk the states the rule generalises over: a group that has never been
/// deployed to, a group whose only deployment is still in flight (nothing has
/// succeeded yet), a group whose deployment has succeeded and is free, and that same
/// group while the restart it then served is in flight.
#[tokio::test]
async fn a_restart_without_a_revision_is_refused_before_the_groups_active_deployment() {
    let emulator = Emulator::new();
    let application = "restart-precedence";
    let group = format!("{application}-dg");
    given_group(&emulator, application, &group).await;
    // Two targets under a one-at-a-time configuration: the deployments below are
    // worked through in waves, so the group is still busy when the next row asks.
    for instance in ["restart-precedence-one", "restart-precedence-two"] {
        given_on_premises_instance(&emulator, application, instance).await;
    }
    let restart = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "deploymentMode": "RESTART",
    });

    // A group nothing has ever been deployed to has nothing to restart.
    let case = "a group that has never been deployed to";
    let (status, body) = emulator.call("CreateDeployment", restart.clone()).await;
    assert_refused_for_the_missing_revision(status, &body, case);

    // And neither has one whose only deployment has not succeeded YET: the group is
    // busy, but what the request describes is a restart of a revision that does not
    // exist, so that is what it is told.
    let standard = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": s3_revision("artifacts", "app.zip"),
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let case = "a group whose only deployment is still in flight";
    let (status, body) = emulator.call("CreateDeployment", restart.clone()).await;
    assert_refused_for_the_missing_revision(status, &body, case);
    assert!(
        !body["message"]
            .as_str()
            .unwrap_or_default()
            .contains(standard.as_str()),
        "case {case:?}: expected no deployment of the group to be named, got {body:?}"
    );

    // Once that deployment has succeeded the group HAS a revision to restart, so the
    // restart is served and runs that revision.
    let settled = terminal_deployment(&emulator, &standard, "the standard deployment").await;
    assert_eq!(
        settled["status"].as_str(),
        Some("Succeeded"),
        "case \"the standard deployment\": expected it to succeed, got {settled:?}"
    );
    let case = "a free group whose deployment succeeded";
    let (status, body) = emulator.call("CreateDeployment", restart.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the restart to be created, got {status} with {body:?}"
    );
    let restarted = body["deploymentId"].as_str().unwrap_or_default().to_string();
    let info = emulator
        .ok("GetDeployment", json!({"deploymentId": restarted}))
        .await["deploymentInfo"]
        .clone();
    assert_eq!(
        (info["deploymentMode"].as_str(), &info["revision"]),
        (Some("RESTART"), &s3_revision("artifacts", "app.zip")),
        "case {case:?}: expected the group's last successful revision, got {info:?}"
    );

    // And with a revision to restart, the group's own capacity is what a further
    // restart is refused for: the concurrency verdict was not replaced, only
    // ordered after the one about the request.
    let case = "a busy group that does have a revision to restart";
    let (status, body) = emulator.call("CreateDeployment", restart).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "DeploymentLimitExceededException"),
        "case {case:?}: expected 400 DeploymentLimitExceededException, got {status} with {body:?}"
    );
}

/// Assert that a refused `CreateDeployment` was refused for the revision the restart
/// has no source for, with CodeDeploy's own sentence and nothing created.
fn assert_refused_for_the_missing_revision(status: u16, body: &Value, case: &str) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, "RevisionDoesNotExistException"),
        "case {case:?}: expected 400 RevisionDoesNotExistException, got {status} with {body:?}"
    );
    let actual = error_sentence(body, case);
    assert_eq!(
        actual, RESTART_WITHOUT_TARGET_REVISION,
        "case {case:?}: expected {RESTART_WITHOUT_TARGET_REVISION:?}, got {actual:?}"
    );
    assert!(
        body["deploymentId"].is_null(),
        "case {case:?}: a refused deployment must not be created, got {body:?}"
    );
}
