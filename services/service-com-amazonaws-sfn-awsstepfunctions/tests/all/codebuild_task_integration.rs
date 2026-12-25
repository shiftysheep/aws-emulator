// SPDX-License-Identifier: CC0-1.0

//! A `Task` state's service integration with AWS CodeBuild, driven over every service's own
//! wire protocol through the production `MultiServiceRouter` with Step Functions, AWS
//! CodeBuild and IAM mounted on ONE engine — the shape `core/router/src/lib.rs` mounts them
//! in — so the build a task starts is the one CodeBuild's own handlers stored and the policies
//! the call is judged against are the documents IAM's own handlers wrote.
//!
//! The rule under test: a `Task` state whose `Resource` names a service integration — the
//! OPTIMIZED family's `arn:aws:states:::<namespace>:<action>` as much as the AWS SDK family's
//! `arn:aws:states:::aws-sdk:<sdk name>:<action>` — performs that service's own API operation
//! with the document the state's `Parameters` built AS the request, and puts that operation's
//! own response document in the state's result. So the lane ends in its `Pass` state, the
//! build is really started with the overrides the parameters forwarded, and a call the service
//! REFUSED is the task's own failure named `<the service as the integration's own client names
//! it>.<the exception that answer resolves to>` — which is the name a `Catch` matches — while a
//! call the execution role may not make is not made at all.
//!
//! The recorded workflows this suite's issue was filed about are rows of its tables: a build
//! start whose override reaches the build it starts, the same start through the AWS SDK form,
//! a start on a project nobody holds caught by its CodeBuild error name, a start whose role
//! withholds `codebuild:StartBuild`, a batch build start on a project with no batch
//! configuration, and a batched delete naming an id no build was ever started for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::execution_data_encryption::{form_encode, xml_element};
use crate::state_machine_lifecycle::{string, REGION};
use crate::task_execution_role::trust_document;

/// How Step Functions' own requests are addressed on the wire (service shape
/// `AWSStepFunctions`, `awsJson1_0`), and how AWS CodeBuild's are (`CodeBuild_20161006`,
/// `awsJson1_1`) — each service's own `service_info`.
const SFN_TARGET_PREFIX: &str = "AWSStepFunctions";
/// See [`SFN_TARGET_PREFIX`].
const CODEBUILD_TARGET_PREFIX: &str = "CodeBuild_20161006";

/// The access-key id every request below is signed with: the account's own published
/// credential, which no identity policy governs.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The project every build start below names, and the one created with a batch
/// configuration, which is what a batch build needs
/// (`Project$buildBatchConfig`, "defines the batch build options for the project").
const PROJECT: &str = "orders-build";
/// See [`PROJECT`].
const BATCH_PROJECT: &str = "orders-batch";
/// A project name nothing in this suite creates.
const ABSENT_PROJECT: &str = "never-created";

/// The role a project RUNS AS, which CodeBuild has to be able to assume, and the execution
/// role a state machine's tasks are performed as.
const SERVICE_ROLE: &str = "codebuild-service-role";

/// The environment variable a row forwards as an override, and the value it carries: what a
/// started build has to run with for the forwarding to have reached it.
const OVERRIDE_NAME: &str = "STAGE";
/// See [`OVERRIDE_NAME`].
const OVERRIDE_VALUE: &str = "beta";

/// How long a test waits for an execution to leave `RUNNING`, and how long it leaves before
/// looking again.
///
/// The wait ends on the CONDITION, so the deadline is only there to fail a test rather than
/// hang it: nothing here measures how fast the host runs.
const PATIENCE: Duration = Duration::from_secs(60);
/// See [`PATIENCE`].
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// What a lane's `Pass` state puts out, so a caught failure is told apart from one the
/// execution ended on.
const HANDLED: &str = "caught";

/// Step Functions, AWS CodeBuild and IAM over ONE engine.
struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One AWS JSON call to the service whose signing name is `signing_name`, under the target
    /// prefix and content type its own protocol carries.
    async fn json(
        &self,
        signing_name: &str,
        target_prefix: &str,
        version: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", format!("application/x-amz-json-{version}"))
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header("authorization", authorization)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One Step Functions call, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .json("states", SFN_TARGET_PREFIX, "1.0", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// One AWS CodeBuild call, requiring a 200.
    async fn codebuild(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .json("codebuild", CODEBUILD_TARGET_PREFIX, "1.1", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// One awsQuery call to IAM, signed with the same credential.
    async fn iam(&self, action: &str, params: &[(&str, String)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/iam/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "case {action:?}: expected 200 from IAM, got {status} with {text}"
        );
        text
    }

    /// An IAM role of `name` trusting `principal`, carrying `policy` where one is given, by
    /// its own ARN.
    async fn role(&self, name: &str, principal: Value, policy: Option<&Value>) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": principal,
                "Action": "sts:AssumeRole",
            }],
        });
        let created = self
            .iam(
                "CreateRole",
                &[
                    ("RoleName", name.to_string()),
                    ("AssumeRolePolicyDocument", trust.to_string()),
                ],
            )
            .await;
        let arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateRole answers the role Arn, got {created}"));
        if let Some(policy) = policy {
            self.iam(
                "PutRolePolicy",
                &[
                    ("RoleName", name.to_string()),
                    ("PolicyName", "inline".to_string()),
                    ("PolicyDocument", policy.to_string()),
                ],
            )
            .await;
        }
        arn
    }

    /// The role AWS CodeBuild runs a project's builds as, created through IAM's own
    /// `CreateRole` so the project's `serviceRole` is one that service could assume.
    async fn given_service_role(&self) -> String {
        self.role(
            SERVICE_ROLE,
            json!({ "Service": "codebuild.amazonaws.com" }),
            None,
        )
        .await
    }

    /// A project of `name`, created through AWS CodeBuild's own `CreateProject`, with
    /// `extra`'s members merged into the minimal valid request.
    async fn given_project(&self, name: &str, extra: Value, service_role: &str) {
        let mut body = json!({
            "name": name,
            "source": { "type": "NO_SOURCE", "buildspec": "version: 0.2" },
            "artifacts": { "type": "NO_ARTIFACTS" },
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": service_role,
        });
        if let (Value::Object(target), Value::Object(members)) = (&mut body, extra) {
            target.extend(members);
        }
        self.codebuild("CreateProject", &body).await;
    }

    /// Create a state machine of `name` under `role_arn` and return its ARN.
    async fn machine(&self, name: &str, definition: &Value, role_arn: &str) -> String {
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition.to_string(),
                    "roleArn": role_arn,
                }),
            )
            .await;
        string(&created, "stateMachineArn")
    }

    /// Start one execution of `machine_arn` and report it once it has left `RUNNING`.
    async fn ran(&self, machine_arn: &str, case: &str) -> Value {
        let started = self
            .sfn(
                "StartExecution",
                &json!({ "stateMachineArn": machine_arn, "name": "once" }),
            )
            .await;
        let execution_arn = string(&started, "executionArn");
        let began = Instant::now();
        loop {
            let described = self
                .sfn(
                    "DescribeExecution",
                    &json!({ "executionArn": execution_arn }),
                )
                .await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                return described;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {case:?}: expected a terminal status within {PATIENCE:?}, got {described}"
            );
            ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    }

    /// Create a one-`Task` machine for `resource` with `parameters`, run it, and report the
    /// terminal execution — the whole of what a row of the tables below does.
    async fn run(&self, name: &str, resource: &str, parameters: &Value, role_arn: &str) -> Value {
        let definition = one_task(resource, parameters, None);
        let machine = self.machine(name, &definition, role_arn).await;
        self.ran(&machine, name).await
    }

    /// The builds AWS CodeBuild itself holds for `project`, newest first, as its own
    /// `ListBuildsForProject` reports them.
    async fn builds_of(&self, project: &str) -> Vec<String> {
        let listed = self
            .codebuild("ListBuildsForProject", &json!({ "projectName": project }))
            .await;
        listed
            .get("ids")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One build AWS CodeBuild itself holds, as its own `BatchGetBuilds` reports it.
    async fn build(&self, id: &str) -> Value {
        let read = self
            .codebuild("BatchGetBuilds", &json!({ "ids": [id] }))
            .await;
        read["builds"][0].clone()
    }
}

/// A definition of one `Task` state calling `resource` with `parameters`, whose `Catch` —
/// where a row asks for one — lists `caught` and routes it to a `Pass` state.
fn one_task(resource: &str, parameters: &Value, caught: Option<&str>) -> Value {
    let mut state = json!({
        "Type": "Task",
        "Resource": resource,
        "Parameters": parameters,
        "End": true,
    });
    if let Some(named) = caught {
        state["Catch"] = json!([{
            "ErrorEquals": [named],
            "ResultPath": "$.err",
            "Next": "Handled",
        }]);
    }
    let mut states = json!({ "Work": state });
    if caught.is_some() {
        states["Handled"] = json!({
            "Type": "Pass",
            "Parameters": { "handled": HANDLED, "err.$": "$.err" },
            "End": true,
        });
    }
    json!({ "StartAt": "Work", "States": states })
}

/// A policy allowing every CodeBuild action of this account, which is what lets a task's call
/// be made at all.
fn allow_codebuild() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "codebuild:*",
            "Resource": "*",
        }],
    })
}

/// The result document a SUCCEEDED execution reports.
fn result(case: &str, described: &Value) -> Value {
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected SUCCEEDED, got {described}"
    );
    serde_json::from_str(&string(described, "output"))
        .unwrap_or_else(|why| panic!("case {case:?}: expected a JSON output, got {why}"))
}

/// The environment variables a build reports running with, as pairs of name and value.
fn environment_of(build: &Value) -> Vec<(String, String)> {
    build["environment"]["environmentVariables"]
        .as_array()
        .map(|carried| {
            carried
                .iter()
                .map(|variable| {
                    (
                        variable["name"].as_str().unwrap_or_default().to_string(),
                        variable["value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A syntactically valid build id (`<projectName>:<uuid>`) naming no build: the uuid is one
/// this service never mints, every build's being derived from its project, build number and
/// start instant.
fn unstarted_id(project: &str) -> String {
    format!("{project}:00000000-0000-8000-8000-000000000000")
}

/// The overrides a row forwards to the build it starts, written the way an integration's
/// parameters are.
fn forwarded_override() -> Value {
    json!([{ "Name": OVERRIDE_NAME, "Value": OVERRIDE_VALUE, "Type": "PLAINTEXT" }])
}

// ---------------------------------------------------------------------------
// The call is made, through either family, and its answer is the state's result
// ---------------------------------------------------------------------------

/// One row of the table: the call a `Task` state names and the member of that operation's own
/// output its result must carry.
struct Row {
    case: &'static str,
    machine: &'static str,
    resource: &'static str,
    parameters: Value,
    reports: &'static str,
    /// Whether the result carries the SDK response ENVELOPE, which is the OPTIMIZED family's
    /// alone: the AWS SDK family reports the operation's own members by themselves.
    envelope: bool,
}

/// RULE: a `Task` state's service integration performs the AWS CodeBuild operation its action
/// names, and the state's result is that operation's own response document.
///
/// The rows differ along what the rule generalises over: the integration FAMILY the `Resource`
/// names the call by, the ACTION it names (a build start, a batch build start, a batched
/// delete — none of which this emulator names in code), and what the request carries (a project
/// name, an override nested inside a list, a list of identifiers).
#[tokio::test]
async fn a_task_state_calls_the_codebuild_operation_its_resource_names() {
    let chain = Chain::new();
    let service_role = chain.given_service_role().await;
    let role = chain
        .role(
            "sfn-codebuild-caller",
            trust_document()["Statement"][0]["Principal"].clone(),
            Some(&allow_codebuild()),
        )
        .await;
    chain.given_project(PROJECT, json!({}), &service_role).await;
    chain
        .given_project(
            BATCH_PROJECT,
            json!({
                "buildBatchConfig": { "serviceRole": service_role, "timeoutInMins": 60 },
            }),
            &service_role,
        )
        .await;

    let rows = vec![
        Row {
            case: "the optimized build start, with an override forwarded to the build",
            machine: "starts-a-build",
            resource: "arn:aws:states:::codebuild:startBuild",
            parameters: json!({
                "ProjectName": PROJECT,
                "EnvironmentVariablesOverride": forwarded_override(),
            }),
            reports: "Build",
            envelope: true,
        },
        Row {
            case: "the same call named through the AWS SDK family",
            machine: "starts-a-build-by-sdk",
            resource: "arn:aws:states:::aws-sdk:codebuild:startBuild",
            parameters: json!({
                "ProjectName": PROJECT,
                "EnvironmentVariablesOverride": forwarded_override(),
            }),
            reports: "Build",
            envelope: false,
        },
        Row {
            case: "the optimized batch build start",
            machine: "starts-a-batch",
            resource: "arn:aws:states:::codebuild:startBuildBatch",
            parameters: json!({
                "ProjectName": BATCH_PROJECT,
                "EnvironmentVariablesOverride": forwarded_override(),
            }),
            reports: "BuildBatch",
            envelope: true,
        },
        Row {
            case: "the optimized batched delete of an id no build was started for",
            machine: "deletes-builds",
            resource: "arn:aws:states:::codebuild:batchDeleteBuilds",
            parameters: json!({ "Ids": [unstarted_id(PROJECT)] }),
            reports: "BuildsDeleted",
            envelope: true,
        },
    ];

    for row in rows {
        let Row {
            case,
            machine,
            resource,
            parameters,
            reports,
            envelope,
        } = row;
        let described = chain.run(machine, resource, &parameters, &role).await;
        let reported = result(case, &described);
        assert!(
            reported.get(reports).is_some(),
            "case {case:?}: expected the result to carry {reports:?}, got {reported}"
        );
        assert_eq!(
            reported.get("SdkHttpMetadata").is_some(),
            envelope,
            "case {case:?}: expected the SDK response envelope present={envelope}, got {reported}"
        );
    }

    // The far end: both starts are AWS CodeBuild's own stored builds, and each runs with the
    // override its task forwarded.
    let started = chain.builds_of(PROJECT).await;
    assert_eq!(
        started.len(),
        2,
        "case \"the builds the two starts left\": expected one build per start, got {started:?}"
    );
    for id in &started {
        let build = chain.build(id).await;
        assert_eq!(
            build["projectName"].as_str(),
            Some(PROJECT),
            "case {id:?}: expected a build of the project the task named, got {build}"
        );
        let carried = environment_of(&build);
        assert!(
            carried.contains(&(OVERRIDE_NAME.to_string(), OVERRIDE_VALUE.to_string())),
            "case {id:?}: expected the forwarded override to have reached the build, got \
             {carried:?}"
        );
    }
    let batches = chain
        .codebuild("ListBuildBatchesForProject", &json!({ "projectName": BATCH_PROJECT }))
        .await;
    assert_eq!(
        batches["ids"].as_array().map(Vec::len),
        Some(1),
        "case \"the batch the start left\": expected one batch build, got {batches}"
    );
}

/// RULE: the OPTIMIZED family's result is read in the integration's own convention at every
/// level of an answer whose members are the invoked operation's throughout — so a later state's
/// path addresses `Build.Id` and `Build.Environment.EnvironmentVariables[0].Name`.
#[tokio::test]
async fn the_optimized_result_is_read_in_the_integrations_own_convention() {
    let chain = Chain::new();
    let service_role = chain.given_service_role().await;
    let role = chain
        .role(
            "sfn-codebuild-reader",
            trust_document()["Statement"][0]["Principal"].clone(),
            Some(&allow_codebuild()),
        )
        .await;
    chain.given_project(PROJECT, json!({}), &service_role).await;

    let described = chain
        .run(
            "reads-the-result",
            "arn:aws:states:::codebuild:startBuild",
            &json!({
                "ProjectName": PROJECT,
                "EnvironmentVariablesOverride": forwarded_override(),
            }),
            &role,
        )
        .await;
    let reported = result("the optimized build start", &described);
    // (case, the path into the result, the value it must carry)
    let rows: [(&str, &str, Value); 4] = [
        (
            "the project the build is of",
            "/Build/ProjectName",
            json!(PROJECT),
        ),
        (
            "the status a started build reports",
            "/Build/BuildStatus",
            json!("IN_PROGRESS"),
        ),
        (
            "a member of a structure nested inside the answer",
            "/Build/Environment/Type",
            json!("LINUX_CONTAINER"),
        ),
        (
            "a member of a structure a LIST of the answer carries",
            "/Build/Environment/EnvironmentVariables/0/Name",
            json!(OVERRIDE_NAME),
        ),
    ];
    for (case, path, expected) in rows {
        assert_eq!(
            reported.pointer(path),
            Some(&expected),
            "case {case:?}: expected {expected} at {path}, got {reported}"
        );
    }
    // The build the result names is the one CodeBuild holds under that id.
    let id = reported
        .pointer("/Build/Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected the started build's id in {reported}"));
    assert_eq!(
        chain.build(id).await["id"].as_str(),
        Some(id),
        "case \"the build the result names\": expected CodeBuild to hold it"
    );
}

// ---------------------------------------------------------------------------
// What CodeBuild refused, and what the role withheld
// ---------------------------------------------------------------------------

/// One row: a call AWS CodeBuild refuses, and the error name the task reports it under.
struct Refusal {
    case: &'static str,
    machine: &'static str,
    resource: &'static str,
    parameters: Value,
    error: &'static str,
}

/// RULE: a call the invoked service REFUSED is the task's own failure, named for the service as
/// the integration's own client names it and for the exception class that answer resolves to —
/// the class of the error shape the service's model declares, whichever family named the call.
///
/// The rows differ along what the rule generalises over: which modelled error the service
/// answered (a project nobody holds, a batch build of a project with no batch configuration),
/// which operation answered it, and which family named the call.
#[tokio::test]
async fn a_refused_codebuild_call_fails_the_task_under_codebuilds_own_exception() {
    let chain = Chain::new();
    let service_role = chain.given_service_role().await;
    let role = chain
        .role(
            "sfn-codebuild-refused",
            trust_document()["Statement"][0]["Principal"].clone(),
            Some(&allow_codebuild()),
        )
        .await;
    // A project with NO `buildBatchConfig`, which is what a batch build of it is refused for.
    chain.given_project(PROJECT, json!({}), &service_role).await;

    let rows = vec![
        Refusal {
            case: "a build of a project nobody holds",
            machine: "builds-nothing",
            resource: "arn:aws:states:::codebuild:startBuild",
            parameters: json!({ "ProjectName": ABSENT_PROJECT }),
            error: "CodeBuild.ResourceNotFoundException",
        },
        Refusal {
            case: "the same refusal through the AWS SDK family",
            machine: "builds-nothing-by-sdk",
            resource: "arn:aws:states:::aws-sdk:codebuild:startBuild",
            parameters: json!({ "ProjectName": ABSENT_PROJECT }),
            error: "CodeBuild.ResourceNotFoundException",
        },
        Refusal {
            case: "a batch build of a project with no batch configuration",
            machine: "batches-nothing",
            resource: "arn:aws:states:::codebuild:startBuildBatch",
            parameters: json!({ "ProjectName": PROJECT }),
            error: "CodeBuild.InvalidInputException",
        },
    ];

    for row in rows {
        let Refusal {
            case,
            machine,
            resource,
            parameters,
            error,
        } = row;
        let described = chain.run(machine, resource, &parameters, &role).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: expected the refused call to fail the execution, got {described}"
        );
        assert_eq!(
            described.get("error").and_then(Value::as_str),
            Some(error),
            "case {case:?}: expected error {error:?}, got {described}"
        );
    }

    // Nothing was started by any of them: the project holds no build at all.
    let started = chain.builds_of(PROJECT).await;
    assert!(
        started.is_empty(),
        "case \"the refused calls\": expected no build to have been started, got {started:?}"
    );
}

/// RULE: `ErrorEquals` matches the relayed error name exactly, so a `Catch` listing the name
/// the integration raises takes the refusal over and the execution ends in the handler's `Pass`
/// state.
#[tokio::test]
async fn a_catch_on_the_integrations_error_name_routes_the_refusal() {
    let chain = Chain::new();
    let role = chain
        .role(
            "sfn-codebuild-catcher",
            trust_document()["Statement"][0]["Principal"].clone(),
            Some(&allow_codebuild()),
        )
        .await;

    // (case, the name the Catch lists, whether it takes the refusal over)
    let rows: [(&str, &str, bool); 3] = [
        (
            "the name the integration raises",
            "CodeBuild.ResourceNotFoundException",
            true,
        ),
        (
            "the wire code the answer named the class by",
            "ResourceNotFoundException",
            false,
        ),
        (
            "the service's base exception, which this refusal is not",
            "CodeBuild.AWSCodeBuildException",
            false,
        ),
    ];
    for (index, (case, named, catches)) in rows.into_iter().enumerate() {
        let definition = one_task(
            "arn:aws:states:::codebuild:startBuild",
            &json!({ "ProjectName": ABSENT_PROJECT }),
            Some(named),
        );
        let machine = chain
            .machine(&format!("catches-{index}"), &definition, &role)
            .await;
        let described = chain.ran(&machine, case).await;
        if catches {
            let output = result(case, &described);
            assert_eq!(
                output.get("handled").and_then(Value::as_str),
                Some(HANDLED),
                "case {case:?}: expected the handler state to have run, got {output}"
            );
            assert_eq!(
                output.pointer("/err/Error").and_then(Value::as_str),
                Some(named),
                "case {case:?}: expected the caught error to be {named:?}, got {output}"
            );
        } else {
            assert_eq!(
                (
                    described.get("status").and_then(Value::as_str),
                    described.get("error").and_then(Value::as_str),
                ),
                (Some("FAILED"), Some("CodeBuild.ResourceNotFoundException")),
                "case {case:?}: expected the catcher to match nothing, got {described}"
            );
        }
    }
}

/// RULE: the call is made AS the state machine's execution role, so a call the policies in
/// force on that role do not allow is NOT made: the task fails with the invoked service's own
/// access-denied refusal — under that service's base SDK exception, the operation modelling no
/// error of its own for one — and nothing is started.
#[tokio::test]
async fn a_withheld_grant_fails_the_task_and_starts_no_build() {
    let chain = Chain::new();
    let service_role = chain.given_service_role().await;
    chain.given_project(PROJECT, json!({}), &service_role).await;

    // A document that says nothing about this service's actions, so every call of them is
    // withheld.
    let withholding = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["logs:PutLogEvents"],
            "Resource": "*",
        }],
    });
    let principal = trust_document()["Statement"][0]["Principal"].clone();
    let withheld = chain
        .role("sfn-codebuild-withheld", principal.clone(), Some(&withholding))
        .await;
    let granted = chain
        .role("sfn-codebuild-granted", principal, Some(&allow_codebuild()))
        .await;

    let parameters = json!({ "ProjectName": PROJECT });
    let resource = "arn:aws:states:::codebuild:startBuild";

    let described = chain
        .run("withheld-start", resource, &parameters, &withheld)
        .await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("FAILED"),
        "case \"a role withholding the start\": expected the execution to fail, got {described}"
    );
    assert_eq!(
        described.get("error").and_then(Value::as_str),
        Some("CodeBuild.AWSCodeBuildException"),
        "case \"a role withholding the start\": expected the service's base exception, got \
         {described}"
    );
    let cause = string(&described, "cause");
    assert!(
        cause.contains("codebuild:StartBuild"),
        "case \"a role withholding the start\": expected the refusal to name the action, got \
         {cause:?}"
    );
    assert!(
        chain.builds_of(PROJECT).await.is_empty(),
        "case \"a role withholding the start\": expected no build to have been started"
    );

    // The positive control: the same task under a role that allows the call starts one.
    let described = chain
        .run("granted-start", resource, &parameters, &granted)
        .await;
    result("a role allowing the start", &described);
    assert_eq!(
        chain.builds_of(PROJECT).await.len(),
        1,
        "case \"a role allowing the start\": expected the build the task started"
    );
}
