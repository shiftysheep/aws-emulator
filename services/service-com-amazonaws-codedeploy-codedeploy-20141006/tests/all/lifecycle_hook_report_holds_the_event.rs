// SPDX-License-Identifier: CC0-1.0

//! That a deployment HOLDS its lifecycle event hook open until the result is REPORTED.
//!
//! The result of a hook is the report made through `PutLifecycleEventHookExecutionStatus`
//! under the execution id the lifecycle event carried — "Sets the result of a Lambda
//! validation function"
//! (`smithy_query(query="doc",shape="PutLifecycleEventHookExecutionStatus")`) — and that
//! report is a call of its own, which the validation function may make at any point of its
//! run and which whatever the function handed the event's pair on to may make after it. So
//! the RULE under test is that a run which ENDED is not itself a result: the deployment
//! keeps waiting, the hook's FIRST report is accepted and echoes the execution id, and only
//! a SECOND report for that finished execution is refused.
//!
//! Nothing here synthesises a result: the validation function is created through AWS
//! Lambda's own front door and invoked by CodeDeploy over the same wire a client's own
//! invoke crosses; the function returns WITHOUT reporting, exactly as a function that hands
//! the deployment id and the execution id to something else does, and the report is then
//! made through this service's own front door.

use std::io::Write;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, poll_deployment_until, Emulator};

/// The service role the deployment group here is created with.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The collection a function is created in, and under which its versions and aliases bind.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The alias the deployment of this suite moves.
const ALIAS: &str = "live";

/// How long a case waits for a transition the clocks of this emulator owe: the hook's
/// dispatch, and the deployment's own outcome once the hook has reported. No case here
/// measures how FAST anything is, so the budget is deliberately generous — a loaded host
/// runs a Python handler no faster than it runs everything else on it.
const HOOKED_DEADLINE: Duration = Duration::from_secs(60);

/// How often those waits look again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A .zip deployment package holding `source` as the handler's module, written in memory
/// the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Create the function `name` running `source`, and bring the activation Lambda's own clock
/// owes it forward so no case here waits for that window.
async fn given_function(emulator: &Emulator, case: &str, name: &str, source: &str) {
    emulator
        .lambda_ok(
            case,
            "POST",
            FUNCTIONS_URI,
            json!({
                "FunctionName": name,
                "Role": format!("arn:aws:iam::{}:role/handler", engine::emulator_account_id()),
                "Runtime": "python3.12",
                "Handler": "lambda_function.lambda_handler",
                "Timeout": 20,
                "Code": {
                    "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
                },
            }),
            201,
        )
        .await;
    let state = emulator
        .engine
        .state::<service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState>();
    let past = std::time::SystemTime::now() - Duration::from_secs(1);
    for function in state.lock().functions.values_mut() {
        function.active_due = past;
    }
}

/// Publish two versions of `name`, so the versions an AppSpec may target exist, and create
/// the alias [`ALIAS`] invoking version 1.
async fn given_versions_and_alias(emulator: &Emulator, case: &str, name: &str) {
    for version in 1..=2 {
        // Each version past the first follows a change to the FUNCTION: "Lambda doesn't publish
        // a version if the function's configuration and code haven't changed since the last
        // version", and a description the publish request states is not such a change.
        if version > 1 {
            emulator
                .lambda_describe_function(case, name, &format!("snapshot {version}"))
                .await;
        }
        emulator
            .lambda_ok(
                case,
                "POST",
                &format!("{FUNCTIONS_URI}/{name}/versions"),
                json!({"Description": format!("snapshot {version}")}),
                201,
            )
            .await;
    }
    emulator
        .lambda_ok(
            case,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/aliases"),
            json!({"Name": ALIAS, "FunctionVersion": "1"}),
            201,
        )
        .await;
}

/// A Lambda application with one deployment group on it.
async fn given_lambda_group(emulator: &Emulator, application: &str) -> String {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Lambda"}),
        )
        .await;
    let group = format!("{application}-dg");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "deploymentConfigName": "CodeDeployDefault.LambdaAllAtOnce",
                "serviceRoleArn": SERVICE_ROLE,
            }),
        )
        .await;
    group
}

/// The AppSpec of a Lambda deployment shifting `function`'s alias from version 1 to version
/// 2, declaring `hook` as the validation function of its `BeforeAllowTraffic` event — as the
/// AWS CodeDeploy User Guide writes one.
fn app_spec(function: &str, hook: &str) -> String {
    format!(
        "version: 0.0\n\
         Resources:\n\
         \x20 - {function}:\n\
         \x20     Type: AWS::Lambda::Function\n\
         \x20     Properties:\n\
         \x20       Name: {function}\n\
         \x20       Alias: {ALIAS}\n\
         \x20       CurrentVersion: \"1\"\n\
         \x20       TargetVersion: \"2\"\n\
         Hooks:\n\
         \x20 - BeforeAllowTraffic: \"{hook}\"\n"
    )
}

/// Create a deployment of `content` as an `appSpecContent` revision, answering its minted
/// id.
async fn deploy(emulator: &Emulator, application: &str, group: &str, content: &str) -> String {
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": {
                    "revisionType": "AppSpecContent",
                    "appSpecContent": {"content": content},
                },
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The execution id CodeDeploy ISSUED for the hook of `deployment_id`, waited for rather
/// than guessed: the id is minted when the hook is dispatched, which the deployment clock
/// owes once the deployment has started.
///
/// It is read where this service holds it, because the id a client reads is the one the
/// lifecycle event hands its validation function and nothing of this fixture's function
/// passes it on.
async fn issued_execution_id(emulator: &Emulator, case: &str, deployment_id: &str) -> String {
    let deadline_at = Instant::now() + HOOKED_DEADLINE;
    loop {
        let issued = {
            let state = emulator
                .engine
                .state::<service_com_amazonaws_codedeploy_codedeploy_20141006::state::ComAmazonawsCodedeployCodedeploy20141006State>();
            let store = state.lock();
            store
                .deployments
                .get(deployment_id)
                .and_then(|deployment| {
                    deployment
                        .hook_executions
                        .first()
                        .and_then(|hook| hook.lifecycle_event_hook_execution_id.clone())
                })
        };
        if let Some(issued) = issued {
            return issued;
        }
        assert!(
            Instant::now() < deadline_at,
            "case {case:?}: expected the hook of {deployment_id} to be dispatched within \
             {HOOKED_DEADLINE:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Report `status` for hook execution `execution_id` of `deployment_id`.
async fn report(
    emulator: &Emulator,
    deployment_id: &str,
    execution_id: &str,
    status: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PutLifecycleEventHookExecutionStatus",
            json!({
                "deploymentId": deployment_id,
                "lifecycleEventHookExecutionId": execution_id,
                "status": status,
            }),
        )
        .await
}

/// The version the alias of `function` invokes.
async fn alias_version(emulator: &Emulator, case: &str, function: &str) -> String {
    emulator
        .lambda_ok(
            case,
            "GET",
            &format!("{FUNCTIONS_URI}/{function}/aliases/{ALIAS}"),
            Value::Null,
            200,
        )
        .await["FunctionVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The application the validation function of this suite CREATES as the last thing it
/// does, so the end of its run is observable through an API a client reads rather than
/// through a span of time: the test waits for this application to exist before reporting,
/// which is what makes the case about a run that has ENDED.
const RUN_MARKER_APPLICATION: &str = "hook-returned";

/// The source of a validation function that reports NOTHING for the lifecycle event it is
/// invoked for — the position a function that hands the deployment id and the execution id
/// on to something else leaves its event in — and creates [`RUN_MARKER_APPLICATION`] as its
/// last statement, so a caller can tell that the run is over.
fn silent_validation_function() -> String {
    format!(
        "import boto3\n\
         \n\
         \n\
         def lambda_handler(event, context):\n\
         \x20   boto3.client(\"codedeploy\").create_application(\n\
         \x20       applicationName=\"{RUN_MARKER_APPLICATION}\",\n\
         \x20       computePlatform=\"Lambda\",\n\
         \x20   )\n\
         \x20   return {{\"reported\": None}}\n"
    )
}

/// Wait until the validation function's run is OVER, which it reports by creating
/// [`RUN_MARKER_APPLICATION`] as its last statement; see [`silent_validation_function`].
async fn given_the_run_is_over(emulator: &Emulator, case: &str) {
    let deadline_at = Instant::now() + HOOKED_DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "GetApplication",
                json!({"applicationName": RUN_MARKER_APPLICATION}),
            )
            .await;
        if status == 200 {
            return;
        }
        assert!(
            Instant::now() < deadline_at,
            "case {case:?}: expected the validation function's run to be over within \
             {HOOKED_DEADLINE:?}, last read {status} {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a validation function that RETURNS without reporting has not answered its lifecycle
/// event — the deployment holds the event open for the report — so the hook's FIRST report
/// under the issued execution id is accepted and echoes that id, the deployment then
/// completes with the reported result, and only a SECOND report for that finished execution
/// is refused `LifecycleEventAlreadyCompletedException` naming the state the deployment is
/// in.
#[tokio::test]
async fn a_hook_event_is_held_open_until_its_result_is_reported() {
    // Rows differ along the result the hook reports, which is what the lifecycle event
    // completes with: the one that fails the deployment and holds the traffic, and the one
    // that lets it go on and move the alias.
    let rows: &[(&str, &str, &str, &str)] = &[
        ("a reported failure", "Failed", "Failed", "1"),
        ("a reported success", "Succeeded", "Succeeded", "2"),
    ];

    for (case, reported, outcome, alias) in rows {
        let emulator = Emulator::with_lambda();
        let application = "held-hook";
        let group = given_lambda_group(&emulator, application).await;
        given_function(
            &emulator,
            case,
            "handler",
            "def lambda_handler(event, context):\n    return event\n",
        )
        .await;
        given_versions_and_alias(&emulator, case, "handler").await;
        // The validation function RETURNS without reporting: the result is reported below,
        // under the execution id the lifecycle event carried.
        given_function(&emulator, case, "silent", &silent_validation_function()).await;

        let deployment_id = deploy(
            &emulator,
            application,
            &group,
            &app_spec("handler", "silent"),
        )
        .await;
        let execution_id = issued_execution_id(&emulator, case, &deployment_id).await;
        // The run is OVER before the report is made, so the case is about a lifecycle event
        // whose function has already returned.
        given_the_run_is_over(&emulator, case).await;

        // The FIRST report of the issued execution is accepted and echoes its id, however
        // long the function's own run took: the event was waiting for exactly this.
        let (status, body) = report(&emulator, &deployment_id, &execution_id, reported).await;
        assert_eq!(
            (status, body["lifecycleEventHookExecutionId"].as_str()),
            (200, Some(execution_id.as_str())),
            "case {case:?}: expected the hook's first report to be served, got {status} {body:?}"
        );

        let info = poll_deployment_until(
            &emulator,
            &deployment_id,
            case,
            HOOKED_DEADLINE,
            |info| info["status"].as_str() == Some(outcome),
        )
        .await;
        if *outcome == "Failed" {
            assert_eq!(
                info["errorInformation"]["code"].as_str(),
                Some("HOOK_EXECUTION_FAILURE"),
                "case {case:?}: expected the hook-execution failure, got {info:?}"
            );
        } else {
            assert!(
                info["errorInformation"].is_null(),
                "case {case:?}: expected no error information, got {info:?}"
            );
        }
        let moved = alias_version(&emulator, case, "handler").await;
        assert_eq!(
            moved, *alias,
            "case {case:?}: expected the alias to invoke version {alias}, got {moved}"
        );

        // And the SECOND report of that same execution is refused, naming the state the
        // deployment is in.
        let (status, body) = report(&emulator, &deployment_id, &execution_id, reported).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "LifecycleEventAlreadyCompletedException"),
            "case {case:?}: expected the second report to be refused, got {status} {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(
                format!(
                    "The deployment {deployment_id} is already in state {}",
                    outcome.to_uppercase()
                )
                .as_str()
            ),
            "case {case:?}: expected the sentence naming the deployment's state, got {body:?}"
        );
    }
}
