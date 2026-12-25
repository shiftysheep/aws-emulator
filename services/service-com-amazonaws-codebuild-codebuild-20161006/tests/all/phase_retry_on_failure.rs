// SPDX-License-Identifier: CC0-1.0

//! What a phase's `on-failure` RETRY directive does to a FAILING phase, and what a value the
//! buildspec's own `env` block declares as a reference is looked up under.
//!
//! RULE under test, two halves of one run:
//!
//! * a phase whose `on-failure` declares a retry is RE-RUN after a failing attempt, up to the
//!   count written after the directive (`RETRY-<n>`) and once for a bare `RETRY`, so a phase
//!   declaring two re-runs may run three times; the attempts run in the same build
//!   environment, so each one sees what the ones before it left, the attempts stop at the
//!   first that succeeds, and a phase an attempt succeeded is a phase that SUCCEEDED. A value
//!   naming no directive — an unrecognised word, or a count outside the accepted range — runs
//!   the phase exactly once, as a phase declaring no `on-failure` is run.
//! * a value the buildspec's `env` block declares as a reference to another service's store
//!   may itself name one of the build's environment variables (`$NAME`, `${NAME}`), which
//!   CodeBuild substitutes before the reference is resolved; a name the build holds nothing
//!   for substitutes nothing.
//!
//! Three services have to agree for that to hold — Secrets Manager holds the value the
//! buildspec references, IAM the role whose documents permit the read, CodeBuild runs the
//! build — so this suite mounts them on ONE engine, with CloudWatch Logs beside them because
//! every build's output is delivered there, the way the assembled emulator does. How many
//! times the phase RAN is read back off `exportedEnvironmentVariables`, the one channel the
//! buildspec itself asks for: each attempt appends a mark to a file of the build environment,
//! and the phase after them exports how many marks the file holds.
//!
//! The rows differ along what the rules generalise over: the directive and the count it
//! writes, which phase declares it, how many attempts the target needs, and — for the second
//! half — how the reference spells its variable and whether the build holds a value for it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::{codebuild, json_call, project_body, role_stating, LOG_ACTIONS};

/// Secrets Manager's `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const SECRETS_TARGET: &str = "secretsmanager";

/// The reads a build's service role needs here: the secret retrieval AWS documents for a
/// reference of that type, beside the log delivery every build makes.
const SECRET_ACTION: &str = "secretsmanager:GetSecretValue";

/// The JSON key of the secret the buildspec's reference selects, whose value is how many
/// attempts of the phase the build's own command is satisfied by.
const TARGET_KEY: &str = "needed";

/// The variable the project's environment publishes the secret under, which the buildspec's
/// own reference names rather than writing the secret itself.
const SECRET_VARIABLE: &str = "RETRY_SECRET";

/// The variable the buildspec exports, carrying how many times the retried phase ran.
const RUNS: &str = "RUNS";

/// The version id `CreateSecret` mints the first version under
/// (`CreateSecret$ClientRequestToken`), which Secrets Manager requires of a caller that is not
/// an SDK minting one for it. One per secret written here.
const SECRET_VERSION_TOKEN: &str = "0a1b2c3d-4e5f-4a7b-8c9d-0e1f2a3b4c5d";

/// How long a wait for a build to settle may take before the suite calls it stalled. Generous
/// on purpose: the wait ends on the CONDITION, and the deadline is only there so a build that
/// never settles fails the test instead of hanging it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the wait below leaves before it looks again.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// One emulator carrying IAM, Secrets Manager, CloudWatch Logs and CodeBuild over ONE shared
/// engine: the read the build's specification makes is dispatched back into this same
/// emulator, so what it substitutes is what this suite wrote.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// Write the secret `name` holding the target `attempts`, and answer the ARN Secrets Manager
/// minted it under.
async fn create_secret(router: &MultiServiceRouter, name: &str, attempts: u32) -> String {
    let (status, written) = json_call(
        router,
        "secretsmanager",
        SECRETS_TARGET,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": json!({TARGET_KEY: attempts.to_string()}).to_string(),
            "ClientRequestToken": SECRET_VERSION_TOKEN,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSecret({name:?}) must succeed, got {status} with {written}"
    );
    written["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateSecret({name:?}) must report an ARN, got {written}"))
        .to_string()
}

/// The buildspec a case runs: `phase` carries the counting command and the `on-failure`
/// `directive` when one is declared, the `post_build` phase after it exports how many marks
/// the attempts left, and the target the command compares against is read from the secret the
/// `reference` names.
fn buildspec(phase: &str, directive: Option<&str>, reference: &str) -> String {
    let mut spec = format!(
        "version: 0.2\nenv:\n  secrets-manager:\n    TARGET: \"{reference}\"\n  \
         exported-variables:\n    - {RUNS}\nphases:\n  {phase}:\n"
    );
    if let Some(directive) = directive {
        spec.push_str(&format!("    on-failure: {directive}\n"));
    }
    spec.push_str(
        "    commands:\n      - printf r >> /tmp/phase-runs; seen=$(cat /tmp/phase-runs); \
         test \"${#seen}\" = \"$TARGET\"\n",
    );
    spec.push_str(
        "  post_build:\n    commands:\n      - seen=$(cat /tmp/phase-runs); \
         export RUNS=\"runs-${#seen}\"\n",
    );
    spec
}

/// Create the role every build below runs as, carrying the log delivery and the secret read.
async fn build_role(router: &MultiServiceRouter, name: &str) -> String {
    role_stating(
        router,
        name,
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": [SECRET_ACTION], "Resource": "*"},
        ]),
    )
    .await
}

/// Start a build of `project` and look again until it has settled, answering the record
/// `BatchGetBuilds` reports for it.
async fn settled_build(router: &MultiServiceRouter, case: &str, project: &str) -> Value {
    let started = codebuild(router, case, "StartBuild", &json!({"projectName": project})).await;
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start must report a build id, got {started}"))
        .to_string();
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codebuild(router, case, "BatchGetBuilds", &json!({"ids": [id.clone()]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            return build;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the build {id} must settle, last read {build}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The `phaseStatus` the build reports for each `phaseType`, by that type.
fn phase_statuses(build: &Value) -> BTreeMap<String, String> {
    build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|phase| {
            Some((
                phase["phaseType"].as_str()?.to_string(),
                phase["phaseStatus"].as_str().unwrap_or("none").to_string(),
            ))
        })
        .collect()
}

/// The variables a build reports as exported, by name.
fn exported(build: &Value) -> BTreeMap<String, String> {
    build["exportedEnvironmentVariables"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|variable| {
            Some((
                variable["name"].as_str()?.to_string(),
                variable["value"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// One row of the retry table: the case, the buildspec key of the phase that declares the
/// directive, the `on-failure` value it declares, how many attempts the phase's own command is
/// satisfied by, and what the build must then come to — its `buildStatus`, that phase's
/// `phaseStatus` and how many times the phase RAN.
struct Row {
    case: &'static str,
    phase: &'static str,
    phase_type: &'static str,
    directive: Option<&'static str>,
    target: u32,
    status: &'static str,
    phase_status: &'static str,
    runs: u32,
}

/// RULE: a phase whose `on-failure` declares a retry is re-run after a failing attempt, up to
/// the count the directive declares, and a value naming no directive runs the phase once.
#[tokio::test]
async fn a_retry_directive_re_runs_the_failing_phase_up_to_the_count_it_declares() {
    let rows: Vec<Row> = vec![
        Row {
            case: "two re-runs, and the third attempt meets the target",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY-2"),
            target: 3,
            status: "SUCCEEDED",
            phase_status: "SUCCEEDED",
            runs: 3,
        },
        Row {
            case: "two re-runs, and the target needs one attempt more than they allow",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY-2"),
            target: 4,
            status: "FAILED",
            phase_status: "FAILED",
            runs: 3,
        },
        Row {
            case: "a bare retry re-runs the phase once",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY"),
            target: 2,
            status: "SUCCEEDED",
            phase_status: "SUCCEEDED",
            runs: 2,
        },
        Row {
            case: "a bare retry is that one re-run and no more",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY"),
            target: 3,
            status: "FAILED",
            phase_status: "FAILED",
            runs: 2,
        },
        Row {
            case: "the first attempt meets the target, so no re-run is spent",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY-99"),
            target: 1,
            status: "SUCCEEDED",
            phase_status: "SUCCEEDED",
            runs: 1,
        },
        Row {
            case: "the largest accepted count, spent over several attempts",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY-99"),
            target: 5,
            status: "SUCCEEDED",
            phase_status: "SUCCEEDED",
            runs: 5,
        },
        Row {
            case: "an unrecognised value runs the phase once, like no value",
            phase: "build",
            phase_type: "BUILD",
            directive: Some("RETRY_TWICE"),
            target: 2,
            status: "FAILED",
            phase_status: "FAILED",
            runs: 1,
        },
        Row {
            case: "no on-failure at all runs the phase once",
            phase: "build",
            phase_type: "BUILD",
            directive: None,
            target: 2,
            status: "FAILED",
            phase_status: "FAILED",
            runs: 1,
        },
        Row {
            case: "a retry declared on a phase that PREPARES the build",
            phase: "pre_build",
            phase_type: "PRE_BUILD",
            directive: Some("RETRY-2"),
            target: 3,
            status: "SUCCEEDED",
            phase_status: "SUCCEEDED",
            runs: 3,
        },
        Row {
            case: "a retry declared on the install phase",
            phase: "install",
            phase_type: "INSTALL",
            directive: Some("RETRY-1"),
            target: 2,
            status: "SUCCEEDED",
            phase_status: "SUCCEEDED",
            runs: 2,
        },
    ];

    let router = emulator();
    let role = build_role(&router, "codebuild-phase-retry-role").await;
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let project = format!("codebuild-phase-retry-{index}");
        let secret = create_secret(&router, &format!("{project}/target"), row.target).await;
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(
                    row.phase,
                    row.directive,
                    &format!("${SECRET_VARIABLE}:{TARGET_KEY}"),
                ),
                json!({"environment": {
                    "type": "LINUX_CONTAINER",
                    "image": "aws/codebuild/standard:7.0",
                    "computeType": "BUILD_GENERAL1_SMALL",
                    "environmentVariables": [
                        {"name": SECRET_VARIABLE, "value": secret, "type": "PLAINTEXT"},
                    ],
                }}),
            ),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        let statuses = phase_statuses(&build);
        assert_eq!(
            build["buildStatus"].as_str(),
            Some(row.status),
            "case {case:?}: expected the build {}, got {build}",
            row.status
        );
        assert_eq!(
            statuses.get(row.phase_type).map(String::as_str),
            Some(row.phase_status),
            "case {case:?}: expected the {} phase {}, got {statuses:?}",
            row.phase_type,
            row.phase_status
        );
        let reported = exported(&build);
        assert_eq!(
            reported.get(RUNS).map(String::as_str),
            Some(format!("runs-{}", row.runs).as_str()),
            "case {case:?}: expected the phase to have run {} time(s), got {reported:?}",
            row.runs
        );
    }
}

/// RULE: a retry count outside the accepted range is no count a retry directive may write, so
/// the specification declaring one makes no build: the phase that reads it reports the count,
/// the phase that declared it and the counts a retry takes, and no phase of the buildspec runs
/// — while the same phase declaring the largest accepted count runs and the build succeeds.
///
/// The rows differ along what the rule generalises over: the count declared, on each side of
/// each published bound.
#[tokio::test]
async fn a_retry_count_outside_the_accepted_range_makes_no_build() {
    // The counts a retry directive takes, from the recorded boundary (99 accepted, 100 out of
    // range) and from a retry re-running the phase at least once.
    // (case, the `on-failure` value, whether the specification makes a build)
    let rows: [(&str, &str, bool); 5] = [
        ("the smallest accepted count", "RETRY-1", true),
        ("one below the smallest accepted count", "RETRY-0", false),
        ("the largest accepted count", "RETRY-99", true),
        ("one past the largest accepted count", "RETRY-100", false),
        ("a count far past the range", "RETRY-4096", false),
    ];

    let router = emulator();
    let role = build_role(&router, "codebuild-retry-range-role").await;
    for (index, (case, directive, makes_a_build)) in rows.into_iter().enumerate() {
        let project = format!("codebuild-retry-range-{index}");
        // The target is met by the FIRST attempt, so a specification that makes a build
        // succeeds whatever its count allows, and only a refused one fails.
        let secret = create_secret(&router, &format!("{project}/target"), 1).await;
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(
                    "build",
                    Some(directive),
                    &format!("${SECRET_VARIABLE}:{TARGET_KEY}"),
                ),
                json!({"environment": {
                    "type": "LINUX_CONTAINER",
                    "image": "aws/codebuild/standard:7.0",
                    "computeType": "BUILD_GENERAL1_SMALL",
                    "environmentVariables": [
                        {"name": SECRET_VARIABLE, "value": secret, "type": "PLAINTEXT"},
                    ],
                }}),
            ),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        let statuses = phase_statuses(&build);
        if makes_a_build {
            assert_eq!(
                build["buildStatus"].as_str(),
                Some("SUCCEEDED"),
                "case {case:?}: expected {directive} to make a build, got {build}"
            );
            assert_eq!(
                statuses.get("BUILD").map(String::as_str),
                Some("SUCCEEDED"),
                "case {case:?}: expected the build phase to have run, got {statuses:?}"
            );
            continue;
        }
        assert_eq!(
            build["buildStatus"].as_str(),
            Some("FAILED"),
            "case {case:?}: expected {directive} to make no build, got {build}"
        );
        assert!(
            !statuses.contains_key("BUILD"),
            "case {case:?}: expected no phase of the buildspec to have run, got {statuses:?}"
        );
        let read = build["phases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|phase| phase["phaseType"] == json!("DOWNLOAD_SOURCE"))
            .unwrap_or(Value::Null);
        assert_eq!(
            read["phaseStatus"].as_str(),
            Some("FAILED"),
            "case {case:?}: expected the phase that reads the specification to fail, got {read}"
        );
        let context = read["contexts"][0].clone();
        let said = context["message"].as_str().unwrap_or_default().to_string();
        let count = directive.trim_start_matches("RETRY-");
        assert_eq!(
            context["statusCode"].as_str(),
            Some("YAML_FILE_ERROR"),
            "case {case:?}: expected the buildspec classification, got {context}"
        );
        let names_the_refusal = said.contains(count)
            && said.contains("build")
            && said.contains('1')
            && said.contains("99");
        assert!(
            names_the_refusal,
            "case {case:?}: expected the refusal to name the count {count}, the phase and the \
             accepted counts, got {said:?}"
        );
    }
}

/// RULE: a value the buildspec declares as a reference to another service's store may name one
/// of the build's environment variables, substituted before the reference is resolved — and a
/// name the build holds nothing for substitutes nothing, leaving a reference that names no
/// secret, which the phase that prepares the build reports.
#[tokio::test]
async fn a_buildspec_reference_names_the_builds_own_environment_variables() {
    // (case, how the reference is written, whether the variable carries the secret's ARN
    // rather than its name, and whether the build must then run its phases)
    let rows: [(&str, &str, bool, bool); 5] = [
        (
            "a bare variable carrying the secret's ARN",
            "$RETRY_SECRET:needed",
            true,
            true,
        ),
        (
            "a braced variable carrying the secret's ARN",
            "${RETRY_SECRET}:needed",
            true,
            true,
        ),
        (
            "a variable carrying the secret's NAME",
            "$RETRY_SECRET:needed",
            false,
            true,
        ),
        (
            "a variable written inside a longer value",
            "${RETRY_SECRET}:${TARGET_MEMBER}",
            false,
            true,
        ),
        (
            "a variable the build holds nothing for",
            "$NOT_A_BUILD_VARIABLE:needed",
            true,
            false,
        ),
    ];

    let router = emulator();
    let role = build_role(&router, "codebuild-spec-reference-role").await;
    for (index, (case, reference, by_arn, runs)) in rows.into_iter().enumerate() {
        let project = format!("codebuild-spec-reference-{index}");
        let name = format!("{project}/target");
        let arn = create_secret(&router, &name, 1).await;
        let published = if by_arn { arn } else { name };
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec("build", Some("RETRY-2"), reference),
                json!({"environment": {
                    "type": "LINUX_CONTAINER",
                    "image": "aws/codebuild/standard:7.0",
                    "computeType": "BUILD_GENERAL1_SMALL",
                    "environmentVariables": [
                        {"name": SECRET_VARIABLE, "value": published, "type": "PLAINTEXT"},
                        {"name": "TARGET_MEMBER", "value": TARGET_KEY, "type": "PLAINTEXT"},
                    ],
                }}),
            ),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        let statuses = phase_statuses(&build);
        if runs {
            // The target the secret holds is met by the first attempt, so a build that
            // resolved the reference succeeds and one that did not never ran the phase.
            assert_eq!(
                build["buildStatus"].as_str(),
                Some("SUCCEEDED"),
                "case {case:?}: expected the reference to resolve into the build, got {build}"
            );
            assert_eq!(
                statuses.get("BUILD").map(String::as_str),
                Some("SUCCEEDED"),
                "case {case:?}: expected the build phase to have run, got {statuses:?}"
            );
        } else {
            assert_eq!(
                build["buildStatus"].as_str(),
                Some("FAILED"),
                "case {case:?}: expected the build to fail, got {build}"
            );
            assert_eq!(
                statuses.get("DOWNLOAD_SOURCE").map(String::as_str),
                Some("FAILED"),
                "case {case:?}: expected the phase that reads the specification to report the \
                 reference, got {statuses:?}"
            );
            assert!(
                !statuses.contains_key("BUILD"),
                "case {case:?}: expected no build phase at all, got {statuses:?}"
            );
        }
    }
}
