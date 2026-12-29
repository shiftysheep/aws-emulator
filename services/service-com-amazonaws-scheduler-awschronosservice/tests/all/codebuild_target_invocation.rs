// SPDX-License-Identifier: CC0-1.0

//! A schedule whose target is AWS CodeBuild's `StartBuild` starts the build: end to end
//! over the wire through the real `MultiServiceRouter`, with CodeBuild, Amazon SQS and IAM
//! mounted beside EventBridge Scheduler on ONE engine — so the occurrence is asserted where
//! a client observes it, in the builds CodeBuild holds afterwards and in the message the
//! schedule's dead-letter queue holds.
//!
//! RULE: at each occurrence EventBridge Scheduler acts as `Target.RoleArn` and makes the call
//! its `Target.Arn` names, with `Target.Input` ("the text, or well-formed JSON, passed to the
//! target") as that call's own request. A target names the call in one of two ways
//! ("EventBridge Scheduler supports templated target that invoke common API operations, as
//! well as universal targets that you can customize to invoke over 6,000 API operations
//! across more than 270 services", `Target`):
//!
//! * a TEMPLATED target, whose ARN names the RESOURCE the call acts on — AWS CodeBuild
//!   `StartBuild` is one of them, named by a build project's own ARN — so the project is the
//!   one the ARN names and the payload carries the settings that build overrides;
//! * a UNIVERSAL target, `arn:<partition>:scheduler:::aws-sdk:<service>:<operation>`, whose
//!   ARN names the CALL and whose `Input` IS the operation's request, keyed as an AWS SDK
//!   request document keys that operation's members.
//!
//! Either way the effect a client observes is the one that call has, read through AWS
//! CodeBuild's own API: the project gains a build that runs to completion, carrying the
//! overrides the payload forwarded.
//!
//! RULE: acting as `Target.RoleArn` is not only a permission the invocation is judged against —
//! the call is MADE as a session of that role, so the invoked service resolves that session as
//! its caller. A build is therefore recorded under it: `Build$initiator` is "the entity that
//! started the build", which for such a call is `<role name>/<session name>` and so names the
//! schedule's own execution role in its first segment.
//!
//! RULE: a call the execution role's permissions WITHHOLD is never made, and a request the
//! invoked operation REFUSES has no effect at all; either way the failed invocation reaches
//! the queue `Target.DeadLetterConfig.Arn` names, carrying the request the attempt made and
//! the code the answering service names that failure by.
//!
//! The rows span the class rather than one recorded case: they differ along WHICH of the two
//! forms the target is written in, how the call names the project (by its name and by the
//! project's own ARN — the member targets `NonEmptyString`, so either is a value it takes),
//! the SPELLING the payload keys members under (the invoked model's own lowerCamelCase and
//! the PascalCase an AWS SDK request document keys them by, nested members included), and why
//! an invocation fails (the operation refusing a project the account never created, and the
//! role holding the action on ANOTHER project only).
//!
//! Nothing here waits for a fixed span: each wait watches for the CONDITION it expects until
//! a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dead_letter_delivery::{body_document, messages_once};
use crate::schedule_invocation::{
    at_expression_body, given_execution_role_granting, given_queue, scheduler, seconds_from_now,
    POLL_INTERVAL, REGION,
};
use crate::wire_harness::account_id;

/// How long a wait watches for the condition it expects. Every schedule below states its one
/// occurrence [`OCCURRENCE_IN`] seconds ahead, so this is room for the clock's tick, the call
/// and the build's own settling rather than a latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// How far ahead of the clock every schedule below states its one occurrence.
const OCCURRENCE_IN: u64 = 6;

/// The universal form of the call, written the way the AWS SDK integration family names an
/// operation — the SDK SERVICE ID and that SDK's own operation name in lowerCamelCase.
const UNIVERSAL_TARGET: &str = "arn:aws:scheduler:::aws-sdk:codebuild:startBuild";

/// The IAM action that operation publishes, which is what an execution role making the call
/// has to be allowed ("Actions defined by AWS CodeBuild", IAM Service Authorization
/// Reference: the build start publishes its permission under its own name).
const START_BUILD: &str = "codebuild:StartBuild";

/// The IAM action the delivery of a dead-letter message is authorized by — the
/// `sqs:SendMessage` AWS documents for a schedule's dead-letter queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The code CodeBuild answers a build start naming a project the account does not hold with —
/// the `ResourceNotFoundException` its model declares for that operation.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The code reported for a call the execution role's own policies withhold: that operation
/// models no access error of its own, so the refusal is AWS's authorization layer's, under
/// the AWS-common code.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The role a project RUNS AS, which CodeBuild must be able to assume before it stores a
/// project at all — a role of this account whose trust policy admits that service.
const BUILD_SERVICE_ROLE: &str = "codebuild-scheduled-build-service-role";

/// A project the account never created, which the rows naming one carry.
const ABSENT_PROJECT: &str = "never-created-scheduled-project";

/// The environment variable each delivered row's payload overrides, and the value the project
/// itself was created with — so what the occurrence forwarded is told from what the project
/// holds.
const OVERRIDDEN_VARIABLE: &str = "STAGE";
const PROJECT_VALUE: &str = "from-the-project";

/// The emulator: EventBridge Scheduler, the service its target's call is made to, the queue
/// service a dead-letter message is delivered through, and IAM, on ONE engine — the shape
/// `core/router/src/lib.rs` mounts them in.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_scheduler_awschronosservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// One AWS CodeBuild call (`awsJson1_1`, `CodeBuild_20161006.<Operation>`), as its status and
/// the parsed body.
async fn codebuild(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("codebuild.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CodeBuild_20161006.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/codebuild/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The role a project runs as: a role of this account whose trust policy admits CodeBuild,
/// which is what that service asks IAM for before it stores a project.
async fn given_build_service_role(router: &MultiServiceRouter) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "codebuild.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = crate::schedule_invocation::iam(
        router,
        "CreateRole",
        &[
            ("RoleName", BUILD_SERVICE_ROLE),
            ("AssumeRolePolicyDocument", &trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole for the build's service role answered {status} {created}"
    );
    format!("arn:aws:iam::{}:role/{BUILD_SERVICE_ROLE}", account_id())
}

/// A build project of this account, created through CodeBuild's own API: one environment
/// variable of its own, and a buildspec whose commands state no time at all, so the build an
/// occurrence starts reaches its outcome without the suite waiting on a clock.
async fn given_project(router: &MultiServiceRouter, case: &str, name: &str, role: &str) -> String {
    let (status, created) = codebuild(
        router,
        "CreateProject",
        &json!({
            "name": name,
            "source": { "type": "NO_SOURCE", "buildspec": "version: 0.2" },
            "artifacts": { "type": "NO_ARTIFACTS" },
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "environmentVariables": [
                    { "name": OVERRIDDEN_VARIABLE, "value": PROJECT_VALUE },
                ],
            },
            "serviceRole": role,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateProject answered {status} {created}"
    );
    created["project"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no project.arn in {created}"))
        .to_string()
}

/// One build CodeBuild holds, as its own reader reports it.
#[derive(Debug)]
struct HeldBuild {
    /// The build's own id, which names the project it belongs to.
    id: String,
    /// The value its environment carries for [`OVERRIDDEN_VARIABLE`].
    overridden: String,
    /// Whether the build has finished.
    complete: bool,
    /// WHO it reports as the entity that started it (`Build$initiator`).
    initiator: String,
}

/// Every build CodeBuild holds for the project `name`, as its own reader reports them.
async fn builds_of(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<HeldBuild> {
    let (status, listed) = codebuild(
        router,
        "ListBuildsForProject",
        &json!({ "projectName": name }),
    )
    .await;
    // A project the account does not hold holds no build at all: this service's listing
    // refuses such a request with the not-found error its model declares, which is the same
    // answer to "which builds does it hold" as an empty listing.
    if status == 400 && listed["__type"].as_str() == Some(NOT_FOUND_CODE) {
        return Vec::new();
    }
    assert_eq!(
        status, 200,
        "case {case:?}: ListBuildsForProject answered {status} {listed}"
    );
    let ids: Vec<String> = listed["ids"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    if ids.is_empty() {
        return Vec::new();
    }
    let (status, read) = codebuild(router, "BatchGetBuilds", &json!({ "ids": ids })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: BatchGetBuilds answered {status} {read}"
    );
    read["builds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|build| {
            let stated = build["environment"]["environmentVariables"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .find(|variable| variable["name"].as_str() == Some(OVERRIDDEN_VARIABLE))
                .and_then(|variable| variable["value"].as_str().map(str::to_string))
                .unwrap_or_default();
            HeldBuild {
                id: build["id"].as_str().unwrap_or_default().to_string(),
                overridden: stated,
                complete: build["buildComplete"].as_bool().unwrap_or_default(),
                initiator: build["initiator"].as_str().unwrap_or_default().to_string(),
            }
        })
        .collect()
}

/// A schedule called `name` whose one occurrence is [`OCCURRENCE_IN`] seconds ahead, pointed
/// at `target` with `input` as the payload it hands it and `dead_letter` as the queue a failed
/// occurrence is reported to.
async fn given_schedule(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    target: &str,
    role: &str,
    input: &str,
    dead_letter: &str,
) {
    let (status, created) = scheduler(
        router,
        "POST",
        &format!("/schedules/{name}"),
        Some(json!({
            "ScheduleExpression":
                format!("at({})", at_expression_body(seconds_from_now(OCCURRENCE_IN))),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": "ENABLED",
            "Target": {
                "Arn": target,
                "RoleArn": role,
                "Input": input,
                // A refusal of the request itself is the occurrence's last attempt whatever
                // the policy admits; the policy is stated all the same, so the report is of an
                // occurrence that retried nothing.
                "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 300 },
                "DeadLetterConfig": { "Arn": dead_letter },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule answered {status} {created}"
    );
}

/// WHICH of the two forms a row's `Target.Arn` is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The templated target: the ARN is the build PROJECT's own, and the payload carries the
    /// settings the build overrides.
    Templated,
    /// The universal target: the ARN names the call, and the payload IS the whole request.
    Universal,
}

/// How a row's request names the project the build start acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    /// The project's own name, which is what the store is keyed by. A universal target's
    /// request carries it; a templated target's ARN cannot be a bare name.
    ByName,
    /// The project's ARN, which the member takes as well: it targets `NonEmptyString`, so the
    /// model constrains nothing about its form.
    ByArn,
    /// A project of this account that was never created, named the way the row beside it names
    /// its own.
    AbsentByArn,
}

/// How a row's payload SPELLS the invoked operation's members. Both reach the operation under
/// the model's own names, so a row of each pins that the spelling is settled where the request
/// is built rather than by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// The model's own lowerCamelCase (`projectName`).
    Model,
    /// The PascalCase an AWS SDK request document keys a member by (`ProjectName`), nested
    /// members included.
    Document,
}

/// What a row's execution role holds besides the dead-letter write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The build start, on the project the row's own request names.
    TheCall,
    /// The build start, but on ANOTHER project of the same account and Region.
    TheCallElsewhere,
}

/// One row of the table.
struct Row {
    case: &'static str,
    form: Form,
    names: Names,
    spelling: Spelling,
    held: Held,
}

const ROWS: &[Row] = &[
    Row {
        case: "a universal target naming the project by name, in the model's own spelling",
        form: Form::Universal,
        names: Names::ByName,
        spelling: Spelling::Model,
        held: Held::TheCall,
    },
    Row {
        case: "a universal target naming the project by ARN, keyed as a request document",
        form: Form::Universal,
        names: Names::ByArn,
        spelling: Spelling::Document,
        held: Held::TheCall,
    },
    Row {
        case: "a universal target naming a project ARN the account never created",
        form: Form::Universal,
        names: Names::AbsentByArn,
        spelling: Spelling::Model,
        held: Held::TheCall,
    },
    Row {
        case: "a universal target whose role holds the build start on another project only",
        form: Form::Universal,
        names: Names::ByName,
        spelling: Spelling::Document,
        held: Held::TheCallElsewhere,
    },
    Row {
        case: "a templated target, the project's own ARN, overriding in the model's spelling",
        form: Form::Templated,
        names: Names::ByArn,
        spelling: Spelling::Model,
        held: Held::TheCall,
    },
    Row {
        case: "a templated target naming a project ARN the account never created",
        form: Form::Templated,
        names: Names::AbsentByArn,
        spelling: Spelling::Model,
        held: Held::TheCall,
    },
    Row {
        case: "a templated target whose role holds the build start on another project only",
        form: Form::Templated,
        names: Names::ByArn,
        spelling: Spelling::Model,
        held: Held::TheCallElsewhere,
    },
];

impl Row {
    /// Whether this row's occurrence can succeed at all: its role allows the call and the
    /// project it names is one the account holds.
    fn delivers(&self) -> bool {
        self.held == Held::TheCall && self.names != Names::AbsentByArn
    }

    /// The code the dead-letter message of a row that cannot succeed carries.
    fn failure_code(&self) -> &'static str {
        match self.held {
            Held::TheCallElsewhere => ACCESS_DENIED_CODE,
            Held::TheCall => NOT_FOUND_CODE,
        }
    }

    /// The members this row's payload states for the build start, under the spelling it keys
    /// them by: the one environment variable the build overrides.
    fn overrides(&self, index: usize) -> Map<String, Value> {
        let written = match self.spelling {
            Spelling::Model => json!({
                "environmentVariablesOverride": [
                    { "name": OVERRIDDEN_VARIABLE, "value": overridden(index) },
                ],
            }),
            Spelling::Document => json!({
                "EnvironmentVariablesOverride": [
                    { "Name": OVERRIDDEN_VARIABLE, "Value": overridden(index) },
                ],
            }),
        };
        written.as_object().cloned().unwrap_or_default()
    }
}

/// The value a row's occurrence overrides [`OVERRIDDEN_VARIABLE`] with, derived from the row's
/// index so one row's value is never another's.
fn overridden(index: usize) -> String {
    format!("from-the-schedule-{index}")
}

/// What one prepared row carries into the assertions.
struct Prepared {
    row: &'static Row,
    index: usize,
    project: String,
    schedule: String,
    target: String,
    /// The NAME of the execution role this row's schedule is invoked under, which is what a
    /// build started by that invocation reports the first segment of its initiator as.
    role_name: String,
    /// The request the failed invocation of this row is reported as: for a universal target
    /// its `Input`, which IS the request, and for a templated one the request built from the
    /// project its ARN names and the overrides the payload states.
    expected_request: Value,
}

/// Every row: the occurrence makes the `StartBuild` call its target names, so CodeBuild holds
/// a build of the project that call acts on, carrying the override the payload forwarded — and
/// a row whose call cannot succeed leaves CodeBuild untouched, its failed invocation reaching
/// the schedule's dead-letter queue under the code the answering service names that failure by.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scheduled_codebuild_target_starts_the_build_it_names() {
    let emulator = emulator();
    let service_role = given_build_service_role(&emulator).await;
    let (queue_url, queue_arn) =
        given_queue(&emulator, "the scheduled CodeBuild table", "codebuild-dlq").await;
    // Another project of the same account and Region, for the rows whose grant is scoped to a
    // resource their own call does not act on.
    let other_project = given_project(
        &emulator,
        "the scheduled CodeBuild table",
        "scheduled-other-project",
        &service_role,
    )
    .await;
    let absent_arn = format!(
        "arn:aws:codebuild:{REGION}:{}:project/{ABSENT_PROJECT}",
        account_id()
    );

    let mut prepared: Vec<Prepared> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let project = format!("scheduled-build-project-{index}");
        let project_arn = given_project(&emulator, case, &project, &service_role).await;
        // The project the call acts on is the resource `codebuild:StartBuild` is taken on, so
        // a role granted the action on it may make the call; a row naming a project the
        // account never created is granted the action on that ARN, so only the invoked
        // operation can answer for it.
        let acted_on = match row.names {
            Names::AbsentByArn => absent_arn.clone(),
            Names::ByArn | Names::ByName => project_arn.clone(),
        };
        let granted_on = match row.held {
            Held::TheCallElsewhere => other_project.clone(),
            Held::TheCall => acted_on,
        };
        let role_name = format!("scheduled-codebuild-role-{index}");
        let role = given_execution_role_granting(
            &emulator,
            case,
            &role_name,
            &[
                (SEND_MESSAGE, queue_arn.as_str()),
                (START_BUILD, granted_on.as_str()),
            ],
        )
        .await;
        let named = match row.names {
            Names::ByName => project.clone(),
            Names::ByArn => project_arn.clone(),
            Names::AbsentByArn => absent_arn.clone(),
        };
        let mut overrides = row.overrides(index);
        let (target, input, expected_request) = match row.form {
            // The universal target's `Input` IS the request: it names the project itself,
            // keyed under the spelling the row writes.
            Form::Universal => {
                let project_member = match row.spelling {
                    Spelling::Model => "projectName",
                    Spelling::Document => "ProjectName",
                };
                overrides.insert(project_member.to_string(), json!(named));
                let input = Value::Object(overrides).to_string();
                let request: Value = serde_json::from_str(&input).expect("the Input is JSON");
                (UNIVERSAL_TARGET.to_string(), input, request)
            }
            // The templated target's ARN names the project, so the payload carries the
            // overrides alone and the request made is those overrides beside that project.
            Form::Templated => {
                let input = Value::Object(overrides.clone()).to_string();
                overrides.insert("projectName".to_string(), json!(named));
                (named.clone(), input, Value::Object(overrides))
            }
        };
        let schedule = format!("scheduled-codebuild-{index}");
        given_schedule(
            &emulator,
            case,
            &schedule,
            &target,
            &role,
            &input,
            &queue_arn,
        )
        .await;
        prepared.push(Prepared {
            row,
            index,
            project,
            schedule,
            target,
            role_name,
            expected_request,
        });
    }

    let delivered: Vec<&Prepared> = prepared
        .iter()
        .filter(|state| state.row.delivers())
        .collect();
    let failing = prepared.len() - delivered.len();

    // Wait for the CONDITION each row expects: one finished build per delivered row. Nothing
    // is asserted about how long the occurrence took.
    let began = Instant::now();
    loop {
        let mut started = 0;
        for state in &delivered {
            let held = builds_of(&emulator, state.row.case, &state.project).await;
            if held.iter().any(|build| build.complete) {
                started += 1;
            }
        }
        if started == delivered.len() {
            break;
        }
        assert!(
            began.elapsed() < PATIENCE,
            "expected a finished build for every row that can succeed, got {started} of {}",
            delivered.len()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // Each delivered row's project holds exactly the one build its occurrence started, under
    // the override the payload carried — the project's own value for every variable the
    // request did not name.
    for state in &delivered {
        let case = state.row.case;
        let held = builds_of(&emulator, case, &state.project).await;
        let expected = overridden(state.index);
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected the occurrence to start exactly one build, got {held:?}"
        );
        let build = &held[0];
        assert!(
            build.id.starts_with(&format!("{}:", state.project)),
            "case {case:?}: expected a build of this row's own project, got {:?}",
            build.id
        );
        assert_eq!(
            build.overridden, expected,
            "case {case:?}: expected the build to carry the forwarded override {expected:?}, got \
             {:?}",
            build.overridden
        );
        assert!(
            build.complete,
            "case {case:?}: expected the started build to have run to completion, got {held:?}"
        );
        // WHO started it: the invocation was made as a session of the schedule's execution
        // role, so the build names that session — the role's own name, then the session's.
        let named: Vec<&str> = build.initiator.split('/').collect();
        assert_eq!(
            named.first().copied(),
            Some(state.role_name.as_str()),
            "case {case:?}: expected the build to be started by a session of the schedule's \
             execution role {:?}, got the initiator {:?}",
            state.role_name,
            build.initiator
        );
        assert!(
            named.len() == 2 && named.iter().all(|segment| !segment.is_empty()),
            "case {case:?}: expected the initiator to name the role and the session it was \
             assumed under, got {:?}",
            build.initiator
        );
    }

    // One failed invocation per row that cannot succeed, each carrying the request the attempt
    // made, the target it was for, and the code the answering service names that failure by.
    let failures = messages_once(&emulator, &queue_url, failing, PATIENCE).await;
    assert_eq!(
        failures.len(),
        failing,
        "expected one failed invocation per row that cannot succeed, got {failures:?}"
    );
    for state in prepared.iter().filter(|state| !state.row.delivers()) {
        let case = state.row.case;
        let schedule_arn = format!(
            "arn:aws:scheduler:{REGION}:{}:schedule/default/{}",
            account_id(),
            state.schedule
        );
        let reported = failures
            .iter()
            .find(|message| {
                message["MessageAttributes"]["SCHEDULE_ARN"]["StringValue"].as_str()
                    == Some(schedule_arn.as_str())
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a failed invocation of {schedule_arn}, got \
                     {failures:?}"
                )
            });
        let attribute = |name: &str| {
            reported["MessageAttributes"][name]["StringValue"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(
            (
                attribute("TARGET_ARN").as_str(),
                attribute("ERROR_CODE").as_str()
            ),
            (state.target.as_str(), state.row.failure_code()),
            "case {case:?}: expected the target reported under the code the answering service \
             names, got {reported}"
        );
        assert_eq!(
            body_document(reported),
            state.expected_request,
            "case {case:?}: expected the dead-lettered request {}, got {reported}",
            state.expected_request
        );
        // Nothing the call would have acted on changed: it was never made, or it was refused.
        for project in [state.project.as_str(), ABSENT_PROJECT] {
            let held = builds_of(&emulator, case, project).await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected the failed invocation to start no build of {project:?}, \
                 got {held:?}"
            );
        }
    }
}
