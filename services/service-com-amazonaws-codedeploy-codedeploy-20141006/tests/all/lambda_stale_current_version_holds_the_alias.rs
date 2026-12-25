// SPDX-License-Identifier: CC0-1.0

//! What an Lambda deployment does when the alias its AppSpec describes has been MOVED since,
//! driven over the wire.
//!
//! RULE: an Lambda revision's AppSpec describes a move of one alias OFF the version it states
//! as `CurrentVersion` onto its `TargetVersion` — "the content includes a Lambda function name,
//! the alias for its original version, and the alias for its replacement version"
//! (`smithy_query(query="shape",shape="AppSpecContent")`) — so CodeDeploy moves the alias only
//! while it still invokes that original version. An alias something else has moved in the
//! meantime is no longer the alias that move was declared for: the deployment FAILS
//! (`smithy_query(query="shape",shape="DeploymentStatus")`) carrying the error information
//! CodeDeploy reports for a shift it could not carry out, and the alias keeps the version it
//! invokes and the routing it carries — nothing of the move the stale AppSpec asked for is
//! applied.
//!
//! The suite mounts AWS Lambda beside CodeDeploy on one engine and drives both through the
//! front doors a client uses: the function, its versions and its alias through Lambda's own
//! `restJson1` API, the deployment through CodeDeploy's awsJson envelope, and the outcome read
//! back with `GetAlias`. Nothing reaches into either store.

use crate::codedeploy_lifecycle::{terminal_deployment, Emulator};
use crate::lambda_traffic_shift::{
    alias_of, app_spec_revision, app_spec_yaml, deploy, given_alias, given_function,
    given_lambda_group,
};

/// The alias the first row, and the second test, move traffic on.
const ALIAS: &str = "live";

/// The `ErrorCode` a deployment whose AppSpec's Lambda deployment configuration cannot be
/// applied fails with (`smithy_query(query="shape",shape="ErrorCode")` carries it).
const INVALID_LAMBDA_CONFIGURATION: &str = "INVALID_LAMBDA_CONFIGURATION";

/// CodeDeploy's statement that the AppSpec file's Lambda deployment configuration is not one
/// the deployment can use — the fixed first half of every failure of that class, spelled out
/// here as a client matching on it reads it.
const INVALID_LAMBDA_CONFIGURATION_PREFIX: &str =
    "The deployment failed because the AppSpec file that specifies the AWS Lambda deployment \
     configuration is missing or has an invalid configuration.";

/// The clause CodeDeploy adds to that statement when the alias has been moved on since the
/// AppSpec was written: the second half of the sentence pair, fixed like the first and
/// naming no function, alias or version.
const STALE_CURRENT_VERSION_CLAUSE: &str =
    "The Lambda function alias version does not match the current version in AppSpec file.";

/// The whole message such a deployment fails with: the two fixed sentences, and nothing of
/// the request or of the alias's live state.
fn stale_current_version_message() -> String {
    format!("{INVALID_LAMBDA_CONFIGURATION_PREFIX} {STALE_CURRENT_VERSION_CLAUSE}")
}

/// RULE: see the module docs — a redeploy of an AppSpec whose `CurrentVersion` is no longer
/// the version the alias invokes fails, and the alias holds.
#[tokio::test]
async fn a_stale_current_version_fails_the_deployment_and_the_alias_holds() {
    // Rows differ along what the rule generalises over: which version the alias has been moved
    // to (the AppSpec's own target, a later version, and back to an earlier one), which version
    // the stale AppSpec states it was on, and which alias of which function carries it — the
    // message is the same fixed sentence pair in every row.
    struct Row {
        case: &'static str,
        /// The alias the AppSpec names, so the message is read for more than one of them.
        alias: &'static str,
        /// How many versions the function publishes.
        versions: usize,
        /// The version the alias invokes when the stale deployment is created.
        on_version: &'static str,
        /// The `CurrentVersion` that AppSpec states, which the alias is no longer on.
        stated_current: &'static str,
        /// Its `TargetVersion`.
        target: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "the alias already on the version the AppSpec targets",
            alias: ALIAS,
            versions: 2,
            on_version: "2",
            stated_current: "1",
            target: "2",
        },
        Row {
            case: "the alias moved past both versions the AppSpec names",
            alias: "blue",
            versions: 3,
            on_version: "3",
            stated_current: "1",
            target: "2",
        },
        Row {
            case: "the alias moved back to an earlier version",
            alias: "prod-traffic",
            versions: 3,
            on_version: "1",
            stated_current: "2",
            target: "3",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::with_lambda();
        let function = format!("stale-current-fn-{index}");
        let application = format!("stale-current-app-{index}");
        given_function(&emulator, &function, row.versions).await;
        // The alias is created where it IS now, which is what the stale AppSpec disagrees
        // with: a deployment that moved it there is the same fact about the alias.
        given_alias(&emulator, &function, row.alias, row.on_version, None).await;
        let group = given_lambda_group(&emulator, &application).await;

        let stale = deploy(
            &emulator,
            &application,
            &group,
            app_spec_revision(&app_spec_yaml(
                &function,
                row.alias,
                row.stated_current,
                row.target,
            )),
        )
        .await;
        let info = terminal_deployment(&emulator, &stale, row.case).await;
        assert_eq!(
            info["status"].as_str(),
            Some("Failed"),
            "case {:?}: expected the stale deployment to fail, got {info:?}",
            row.case
        );
        assert_eq!(
            (
                info["errorInformation"]["code"].as_str(),
                info["errorInformation"]["message"].as_str(),
            ),
            (
                Some(INVALID_LAMBDA_CONFIGURATION),
                Some(stale_current_version_message().as_str()),
            ),
            "case {:?}: expected the failure CodeDeploy reports for an AppSpec whose \
             configuration no longer describes the alias, got {:?}",
            row.case,
            info["errorInformation"]
        );
        // The message is the SAME sentence pair in every row: nothing of this row's
        // function, alias or versions appears in it.
        let message = info["errorInformation"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for leaked in [
            function.as_str(),
            row.alias,
            row.on_version,
            row.stated_current,
            row.target,
        ] {
            assert!(
                !message.contains(leaked),
                "case {:?}: expected no request or state value in the message, got {leaked:?} in \
                 {message:?}",
                row.case
            );
        }

        // And the alias holds: the version it invokes and the routing it carries are
        // untouched, so none of the traffic the stale AppSpec asked to move has moved.
        let held = alias_of(&emulator, &function, row.alias).await;
        assert_eq!(
            held["FunctionVersion"].as_str(),
            Some(row.on_version),
            "case {:?}: expected the alias to hold its version, got {held:?}",
            row.case
        );
        assert!(
            held["RoutingConfig"].is_null(),
            "case {:?}: expected no weighted routing to have been added, got {held:?}",
            row.case
        );
    }
}

/// RULE: the guard is about the version the alias is ON — an AppSpec whose `CurrentVersion` IS
/// that version is carried out in full, so the refusal above is the conflict and not the
/// redeploy.
#[tokio::test]
async fn an_appspec_naming_the_version_the_alias_is_on_moves_it() {
    let emulator = Emulator::with_lambda();
    // Rows differ along which version the alias is on and where the AppSpec moves it: the
    // first move of a freshly published alias, and a SECOND deployment whose AppSpec names
    // the version the first one left it on.
    let function = "matching-current-fn";
    let application = "matching-current-app";
    given_function(&emulator, function, 3).await;
    given_alias(&emulator, function, ALIAS, "1", None).await;
    let group = given_lambda_group(&emulator, application).await;

    for (case, current, target) in [
        ("the first move of the alias", "1", "2"),
        ("a redeploy from where the first move left it", "2", "3"),
    ] {
        let deployment = deploy(
            &emulator,
            application,
            &group,
            app_spec_revision(&app_spec_yaml(function, ALIAS, current, target)),
        )
        .await;
        let info = terminal_deployment(&emulator, &deployment, case).await;
        assert_eq!(
            info["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: expected the declared move to be carried out, got {info:?}"
        );
        let held = alias_of(&emulator, function, ALIAS).await;
        assert_eq!(
            held["FunctionVersion"].as_str(),
            Some(target),
            "case {case:?}: expected the alias on the target version, got {held:?}"
        );
    }
}
