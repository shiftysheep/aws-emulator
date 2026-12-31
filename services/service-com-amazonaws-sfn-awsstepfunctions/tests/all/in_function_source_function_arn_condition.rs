// SPDX-License-Identifier: CC0-1.0

//! What a call this service is made by a RUNNING LAMBDA FUNCTION carries BESIDE its own
//! members: the ARN of the function whose code made it, which is what a statement of a shared
//! execution role narrows a grant to one function by.
//!
//! Driven over each service's own wire protocol through the production `MultiServiceRouter`
//! with Step Functions, Lambda, IAM and STS mounted on ONE engine — the shape
//! `core/router/src/lib.rs` mounts them in — so the role a decision reads the documents of is
//! the role IAM's own handlers wrote, the session a handler's call is signed as is the one
//! Lambda ran it under, and the executions it starts are the ones this suite reads back
//! through this service's own API.
//!
//! RULE: Lambda puts the invoked function's UNQUALIFIED ARN
//! (`arn:<partition>:lambda:<region>:<account>:function:<name>`) into the request context of
//! every AWS API call made with that function's execution-role credentials — never the version
//! or alias ARN, whichever qualifier the invoke named — so a `Condition` over
//! `lambda:SourceFunctionArn` is decided on that value: the statement admits exactly the calls
//! the functions it names make, refuses every other function sharing the same role, and is
//! refused for a caller that is no function's run at all, which carries no value for the key.
//! A refusal is this service's own: HTTP 400 `AccessDeniedException`, worded as IAM words a
//! request no identity-based policy allows, with nothing started.
//!
//! The key is this service-under-test's business only as a VALUE it decides under: the key
//! itself is Lambda's, declared by that service's model (`aws.iam#defineConditionKeys`), and
//! "Lambda adds the `lambda:SourceFunctionArn` key to the request context of all AWS API calls
//! made by your function's code" (Lambda Developer Guide, *Using the SourceFunctionArn
//! condition key*), which is the documented way to stop one function from using a shared
//! execution role to reach another function's resources.
//!
//! What the neighbours pin and this one does not repeat: `in_function_identity_authorization`
//! drives the same gate over the ACTION and the RESOURCE a function's call is judged by, with
//! no condition in play; `identity_policy_authorization` drives it for a session a client
//! assumed itself. What only this suite reaches is the CONDITION KEY the credential fixes.
//!
//! The rows differ along what the rule generalises over: WHICH function makes the call (the one
//! the statement names, a sibling sharing its role), WHICH spelling the statement names (the
//! function's unqualified ARN, its alias ARN, a version ARN, another function's ARN, a wildcard
//! over the account's functions), WHICH operator compares it (`ArnEquals`, `ArnLike`,
//! `StringEquals`, the negated `ArnNotEquals`) and HOW the function was invoked (on the
//! function itself, through an alias of a published version). Every row asserts both halves:
//! what the handler reports of its call, and what THIS SERVICE holds afterwards — so a refusal
//! that still started an execution, and an admission that answered without starting one, both
//! fail here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::execution_data_encryption::{form_encode, xml_element};
use crate::lambda_task_control_flow::package;
use crate::state_machine_lifecycle::{error_code, string, ACCOUNT, REGION};

/// How Step Functions' requests are addressed on the wire: its signing name and `X-Amz-Target`
/// prefix (`smithy_query(query="service_info")`).
const SIGNING_NAME: &str = "states";
/// See [`SIGNING_NAME`].
const TARGET_PREFIX: &str = "AWSStepFunctions";

/// The API versions the IAM and STS setup calls are made at.
const IAM_VERSION: &str = "2010-05-08";
const STS_VERSION: &str = "2011-06-15";

/// Where Lambda binds the operations this suite drives
/// (`POST /2015-03-31/functions`, and `{FunctionName}/versions`, `/aliases`, `/invocations`,
/// `/configuration` under it).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The access-key id standing for the account's own published credential, which no identity
/// policy governs: the setup and every independent reading below is made with it.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The `State` a function reports once it can be invoked (`FunctionConfiguration$State`).
const FUNCTION_ACTIVE: &str = "Active";

/// The runtime the probe handler is written for, and the handler the package exports.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";

/// The name of the one inline policy the shared execution role carries, which each row
/// replaces.
const POLICY_NAME: &str = "inline";

/// The service principals the two roles here trust: a Lambda execution role is handed to
/// Lambda, and a state machine's role to Step Functions.
const LAMBDA_SERVICE_PRINCIPAL: &str = "lambda.amazonaws.com";
const SFN_SERVICE_PRINCIPAL: &str = "states.amazonaws.com";

/// The code and status this service refuses a call the documents in force do not allow with:
/// the AWS-common `AccessDeniedException`, at the client-error status this `awsJson1_0`
/// endpoint answers every refusal of a caller under.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u64 = 400;

/// The modelled refusal a read of an execution that was never created answers
/// (`DescribeExecution`'s `ExecutionDoesNotExist`), which is how a refused start is shown to
/// have started nothing.
const EXECUTION_DOES_NOT_EXIST: &str = "ExecutionDoesNotExist";

/// The action the conditioned statement grants, and the unconditioned one the probe phase
/// needs: an action of this service is its operation's own name under the service's namespace.
const START_ACTION: &str = "states:StartExecution";
const DESCRIBE_MACHINE_ACTION: &str = "states:DescribeStateMachine";

/// A one-state machine whose run ends by itself, so an admitted start has a real execution to
/// read back.
const PASS_DEFINITION: &str =
    r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// How long a poll below waits for work the clock owes — a created function reaching `Active` —
/// and how long it waits between two looks. Generous: nothing here measures how fast the host
/// is, so the deadline is only a backstop against a condition that never holds at all.
const PATIENCE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The handler every probe runs: it first reads the state machine with the SDK its runtime
/// supplies — the UNCONDITIONED grant, which isolates condition-key evaluation from policy
/// attachment and propagation — and then starts one execution of it, reporting either the
/// execution it started or the refusal this service answered, its code, its sentence and the
/// HTTP status it came back on.
const PROBE_HANDLER: &str = r#"
import boto3
from botocore.exceptions import ClientError


def handler(event, context):
    client = boto3.client("stepfunctions")
    report = {}
    try:
        client.describe_state_machine(stateMachineArn=event["machine"])
        report["probe"] = "described"
    except ClientError as refused:
        report["probe"] = refused.response["Error"]["Code"]
        return report
    try:
        answered = client.start_execution(
            stateMachineArn=event["machine"], name=event["run"]
        )
        report["started"] = True
        report["execution"] = answered["executionArn"]
    except ClientError as refused:
        report["started"] = False
        report["code"] = refused.response["Error"]["Code"]
        report["message"] = refused.response["Error"]["Message"]
        report["status"] = refused.response["ResponseMetadata"]["HTTPStatusCode"]
    return report
"#;

/// Step Functions, Lambda, IAM and STS over ONE engine: a handler's own SDK call is dispatched
/// back into this same router, so the decision taken on it reads the documents IAM holds and
/// the executions it starts are the ones this suite reads.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing: the `Authorization` header carries only the credential
        // scope, which is where a service reads the caller's access key id from.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// A SigV4 `Authorization` header whose credential scope names `service` and presents
    /// `access_key_id`, which is what routes the request and what a service reads the caller
    /// from.
    fn authorization(access_key_id: &str, service: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{service}/\
             aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
        )
    }

    /// One Step Functions call (`awsJson1_0`) signed with `access_key_id`, as its status and
    /// parsed body.
    async fn sfn_as(&self, access_key_id: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{SIGNING_NAME}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                Self::authorization(access_key_id, SIGNING_NAME),
            )
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The same as the ACCOUNT, where the call must be served: the setup, and every independent
    /// reading a row checks its own effect with.
    async fn sfn(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.sfn_as(ACCOUNT_KEY, operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} as the account must answer 200, got {status} with \
             {parsed}"
        );
        parsed
    }

    /// One `awsQuery` call to IAM or STS as the account, requiring a 200.
    async fn query(
        &self,
        case: &str,
        signing_name: &str,
        version: &str,
        action: &str,
        params: &[(&str, String)],
    ) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                Self::authorization(ACCOUNT_KEY, signing_name),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: {action} must answer 200, got {status} with {text}"
        );
        text
    }

    /// Create one role trusted by the service principal `principal`, and answer the ARN IAM
    /// minted for it — read out of IAM's own answer, because the role is that service's
    /// resource.
    async fn service_role(&self, case: &str, name: &str, principal: &str) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": principal },
                "Action": "sts:AssumeRole",
            }],
        });
        let created = self
            .query(
                case,
                "iam",
                IAM_VERSION,
                "CreateRole",
                &[
                    ("RoleName", name.to_string()),
                    ("AssumeRolePolicyDocument", trust.to_string()),
                ],
            )
            .await;
        xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole answers the Arn, got {created}"))
    }

    /// Put `document` in force as the one inline policy of the role `role`.
    async fn put_role_policy(&self, case: &str, role: &str, document: &str) {
        self.query(
            case,
            "iam",
            IAM_VERSION,
            "PutRolePolicy",
            &[
                ("RoleName", role.to_string()),
                ("PolicyName", POLICY_NAME.to_string()),
                ("PolicyDocument", document.to_string()),
            ],
        )
        .await;
    }

    /// A session of the role `role` a CLIENT assumed itself, through STS: the access key id it
    /// presents and the session ARN a refusal must blame it by. Such a caller is no function's
    /// run, so its calls carry no source function at all.
    async fn assumed_session(&self, case: &str, role: &str) -> (String, String) {
        let assumed = self
            .query(
                case,
                "sts",
                STS_VERSION,
                "AssumeRole",
                &[
                    ("RoleArn", format!("arn:aws:iam::{ACCOUNT}:role/{role}")),
                    ("RoleSessionName", "client".to_string()),
                ],
            )
            .await;
        let key = xml_element(&assumed, "AccessKeyId").unwrap_or_else(|| {
            panic!("case {case:?}: AssumeRole answers an AccessKeyId, got {assumed}")
        });
        let arn = xml_element(&assumed, "Arn").unwrap_or_else(|| {
            panic!("case {case:?}: AssumeRole answers the session Arn, got {assumed}")
        });
        (key, arn)
    }

    /// One `restJson1` call to Lambda as the account, as its status, its headers and its parsed
    /// body.
    async fn lambda(&self, method: &str, uri: &str, body: &Value) -> (u16, http::HeaderMap, Value) {
        let payload = if body.is_null() {
            Vec::new()
        } else {
            body.to_string().into_bytes()
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("lambda.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", Self::authorization(ACCOUNT_KEY, "lambda"))
            .body(Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
        };
        (parts.status.as_u16(), parts.headers, parsed)
    }

    /// Create the probe function `name` running as `role_arn`, and wait until Lambda reports it
    /// `Active`, which is the state an invocation needs.
    async fn given_function(&self, case: &str, name: &str, role_arn: &str) {
        let (status, _, created) = self
            .lambda(
                "POST",
                FUNCTIONS_URI,
                &json!({
                    "FunctionName": name,
                    "Role": role_arn,
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Code": { "ZipFile": package(PROBE_HANDLER) },
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateFunction({name:?}) must answer 201, got {status} with {created}"
        );
        let began = Instant::now();
        loop {
            let (status, _, configuration) = self
                .lambda(
                    "GET",
                    &format!("{FUNCTIONS_URI}/{name}/configuration"),
                    &Value::Null,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetFunctionConfiguration({name:?}) must resolve it, got {status} \
                 with {configuration}"
            );
            if configuration.get("State").and_then(Value::as_str) == Some(FUNCTION_ACTIVE) {
                return;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {case:?}: {name:?} must reach {FUNCTION_ACTIVE} within {PATIENCE:?}, last \
                 saw {configuration}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Publish a version of `name` and point the alias `alias` at it, so the function can be
    /// invoked through a qualifier. Answers the version the alias routes to.
    async fn given_alias(&self, case: &str, name: &str, alias: &str) -> String {
        let (status, _, published) = self
            .lambda(
                "POST",
                &format!("{FUNCTIONS_URI}/{name}/versions"),
                &json!({}),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: PublishVersion({name:?}) must answer 201, got {status} with \
             {published}"
        );
        let version = published
            .get("Version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (status, _, created) = self
            .lambda(
                "POST",
                &format!("{FUNCTIONS_URI}/{name}/aliases"),
                &json!({ "Name": alias, "FunctionVersion": version }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateAlias({alias:?}) must answer 201, got {status} with {created}"
        );
        version
    }

    /// Invoke `function` — through `qualifier` when the row names one — on `event`, and answer
    /// the document its handler returned, requiring the run to have completed: every refusal
    /// here is one the handler catches, so a function error means it got no answer to report.
    async fn invoke(
        &self,
        case: &str,
        function: &str,
        qualifier: Option<&str>,
        event: &Value,
    ) -> Value {
        let uri = match qualifier {
            Some(qualifier) => {
                format!("{FUNCTIONS_URI}/{function}/invocations?Qualifier={qualifier}")
            }
            None => format!("{FUNCTIONS_URI}/{function}/invocations"),
        };
        let (status, headers, payload) = self.lambda("POST", &uri, event).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the invocation must be served, got {status} with {payload}"
        );
        let faulted = headers
            .get("x-amz-function-error")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        assert_eq!(
            faulted, None,
            "case {case:?}: the handler must run to completion, got {faulted:?} with {payload}"
        );
        payload
    }

    /// Create a state machine of `name` and answer its ARN.
    async fn given_machine(&self, case: &str, name: &str, role_arn: &str) -> String {
        let created = self
            .sfn(
                case,
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": PASS_DEFINITION,
                    "roleArn": role_arn,
                }),
            )
            .await;
        string(&created, "stateMachineArn")
    }

    /// The status this service reports for `execution`, or `None` where it holds no such
    /// execution at all — which is how a refused start is shown to have started nothing.
    async fn execution_status(&self, case: &str, execution: &str) -> Option<String> {
        let (status, answered) = self
            .sfn_as(
                ACCOUNT_KEY,
                "DescribeExecution",
                &json!({ "executionArn": execution }),
            )
            .await;
        if status == 200 {
            return Some(string(&answered, "status"));
        }
        let code = error_code(&answered);
        assert_eq!(
            code, EXECUTION_DOES_NOT_EXIST,
            "case {case:?}: expected {execution} to be held or absent, got {status} with \
             {answered}"
        );
        None
    }
}

/// The unqualified ARN of a function of this account in this Region: the value the condition
/// key carries for a call that function's code makes.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// The ARN of one named execution of `machine` — what an admitted start answers with.
fn execution_arn(machine: &str, run: &str) -> String {
    format!("arn:aws:states:{REGION}:{ACCOUNT}:execution:{machine}:{run}")
}

/// The session a function's own call is signed as: a session of the role it runs as, named
/// after the function (`arn:aws:sts::<account>:assumed-role/<role>/<function>`).
fn session_arn(role: &str, function: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{function}")
}

/// The sentence this service refuses a call nothing in force allows with. Written out here
/// rather than built from the service's own helper, so the wording has something to be wrong
/// about.
fn refusal_message(session: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {session} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The statement every execution role carries whatever else it is granted: the log actions a
/// function writes its own log stream with, which grant nothing of this service.
fn log_statement() -> Value {
    json!({
        "Effect": "Allow",
        "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
        "Resource": "*",
    })
}

/// The document every row puts in force on the SHARED execution role: the log baseline, an
/// UNCONDITIONED grant of the machine read the probe phase makes, and the grant of the start
/// narrowed by `condition`.
///
/// The unconditioned statement is what isolates condition-key evaluation from everything else:
/// a row whose probe phase fails has a policy that never took effect at all, which is a
/// different defect.
fn document(machine: &str, condition: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            log_statement(),
            {
                "Effect": "Allow",
                "Action": DESCRIBE_MACHINE_ACTION,
                "Resource": machine,
            },
            {
                "Effect": "Allow",
                "Action": START_ACTION,
                "Resource": machine,
                "Condition": condition,
            },
        ],
    })
    .to_string()
}

/// One row: which spelling the statement's `Condition` compares the key against, which function
/// makes the call, how that function was invoked, and whether the start is admitted.
struct Row {
    case: &'static str,
    /// The `Condition` element, built from the function ARNs the suite minted.
    condition: fn(&Arns) -> Value,
    /// The function whose handler makes the call.
    function: Function,
    /// The alias the invoke reaches it through, when the row names one.
    qualifier: Option<&'static str>,
    /// Whether the documents in force then allow the start.
    admitted: bool,
}

/// WHICH function a row invokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Function {
    /// The function the statement names.
    Named,
    /// Another function on the SAME execution role, which the statement does not name.
    Sibling,
}

/// The ARNs a row's condition is written over: the two functions', and the alias and version
/// spellings of the named one.
struct Arns {
    named: String,
    sibling: String,
    alias: String,
    version: String,
}

/// The name of each resource this suite mints.
const SHARED_ROLE: &str = "shared-execution-role";
const MACHINE_ROLE: &str = "machine-role";
const MACHINE: &str = "gated";
const NAMED_FUNCTION: &str = "named-caller";
const SIBLING_FUNCTION: &str = "sibling-caller";
const ALIAS: &str = "live";

impl Function {
    /// The function's own name, which is both the name Lambda holds it under and the name its
    /// execution-role session is opened under.
    fn name(self) -> &'static str {
        match self {
            Self::Named => NAMED_FUNCTION,
            Self::Sibling => SIBLING_FUNCTION,
        }
    }
}

/// RULE: a grant conditioned on `lambda:SourceFunctionArn` is decided against the UNQUALIFIED
/// ARN of the function whose code made the call — so it admits that function however it was
/// invoked, and refuses every other caller.
#[tokio::test(flavor = "current_thread")]
async fn a_grant_conditioned_on_the_source_function_arn_admits_exactly_the_function_it_names() {
    let emulator = Emulator::new();
    let case = "setup";
    let execution_role = emulator
        .service_role(case, SHARED_ROLE, LAMBDA_SERVICE_PRINCIPAL)
        .await;
    let machine_role = emulator
        .service_role(case, MACHINE_ROLE, SFN_SERVICE_PRINCIPAL)
        .await;
    let machine = emulator.given_machine(case, MACHINE, &machine_role).await;
    emulator
        .given_function(case, NAMED_FUNCTION, &execution_role)
        .await;
    emulator
        .given_function(case, SIBLING_FUNCTION, &execution_role)
        .await;
    let version = emulator.given_alias(case, NAMED_FUNCTION, ALIAS).await;
    let named = function_arn(NAMED_FUNCTION);
    let arns = Arns {
        alias: format!("{named}:{ALIAS}"),
        version: format!("{named}:{version}"),
        named,
        sibling: function_arn(SIBLING_FUNCTION),
    };

    // (case, the Condition the statement carries, who calls, the qualifier it is invoked
    // through, whether the start is admitted)
    let rows: [Row; 9] = [
        Row {
            case: "ArnEquals on the calling function's own ARN",
            condition: |arns| json!({ "ArnEquals": { KEY: &arns.named } }),
            function: Function::Named,
            qualifier: None,
            admitted: true,
        },
        Row {
            case: "the same grant, reached through the function's alias",
            condition: |arns| json!({ "ArnEquals": { KEY: &arns.named } }),
            function: Function::Named,
            qualifier: Some(ALIAS),
            admitted: true,
        },
        Row {
            case: "a sibling function sharing the same execution role",
            condition: |arns| json!({ "ArnEquals": { KEY: &arns.named } }),
            function: Function::Sibling,
            qualifier: None,
            admitted: false,
        },
        Row {
            case: "ArnEquals on the ALIAS ARN of the calling function",
            condition: |arns| json!({ "ArnEquals": { KEY: &arns.alias } }),
            function: Function::Named,
            qualifier: Some(ALIAS),
            admitted: false,
        },
        Row {
            case: "ArnEquals on a VERSION ARN of the calling function",
            condition: |arns| json!({ "ArnEquals": { KEY: &arns.version } }),
            function: Function::Named,
            qualifier: Some(ALIAS),
            admitted: false,
        },
        Row {
            case: "ArnEquals on another function's ARN",
            condition: |arns| json!({ "ArnEquals": { KEY: &arns.sibling } }),
            function: Function::Named,
            qualifier: None,
            admitted: false,
        },
        Row {
            case: "ArnLike over every function of the account",
            condition: |_| {
                json!({ "ArnLike": { KEY: format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:*") } })
            },
            function: Function::Sibling,
            qualifier: None,
            admitted: true,
        },
        Row {
            case: "StringEquals on the calling function's own ARN",
            condition: |arns| json!({ "StringEquals": { KEY: &arns.named } }),
            function: Function::Named,
            qualifier: None,
            admitted: true,
        },
        Row {
            case: "ArnNotEquals on the calling function's own ARN",
            condition: |arns| json!({ "ArnNotEquals": { KEY: &arns.named } }),
            function: Function::Named,
            qualifier: None,
            admitted: false,
        },
    ];

    for (position, row) in rows.iter().enumerate() {
        let case = row.case;
        emulator
            .put_role_policy(case, SHARED_ROLE, &document(&machine, (row.condition)(&arns)))
            .await;
        let run = format!("run-{position}");
        let reported = emulator
            .invoke(
                case,
                row.function.name(),
                row.qualifier,
                &json!({ "machine": &machine, "run": &run }),
            )
            .await;
        // The unconditioned statement of the same document took effect, whatever the
        // conditioned one decided: a row whose probe phase failed would be about policy
        // attachment rather than about the condition key.
        assert_eq!(
            reported.get("probe").and_then(Value::as_str),
            Some("described"),
            "case {case:?}: the unconditioned grant must serve the probe read, got {reported}"
        );
        let expected_execution = execution_arn(MACHINE, &run);
        if row.admitted {
            assert_eq!(
                reported.get("started").and_then(Value::as_bool),
                Some(true),
                "case {case:?}: the function the condition admits must start the execution, got \
                 {reported}"
            );
            assert_eq!(
                reported.get("execution").and_then(Value::as_str),
                Some(expected_execution.as_str()),
                "case {case:?}: expected the start to answer {expected_execution:?}, got \
                 {reported}"
            );
            // ... and this service really holds it: an admission that answered without
            // starting anything fails here.
            let held = emulator.execution_status(case, &expected_execution).await;
            assert!(
                held.is_some(),
                "case {case:?}: expected {expected_execution:?} to be held, got {held:?}"
            );
            continue;
        }
        assert_eq!(
            json!({
                "started": reported.get("started"),
                "code": reported.get("code"),
                "status": reported.get("status"),
            }),
            json!({
                "started": false,
                "code": ACCESS_DENIED,
                "status": ACCESS_DENIED_STATUS,
            }),
            "case {case:?}: expected this service's own refusal, got {reported}"
        );
        let stated = reported
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        crate::refusal_points_at_its_authorization_detail::assert_states_the_decision_alone(
            case,
            stated,
            &refusal_message(
                &session_arn(SHARED_ROLE, row.function.name()),
                START_ACTION,
                &machine,
            ),
        );
        // ... and nothing was started: a refusal that still started an execution fails here.
        let held = emulator.execution_status(case, &expected_execution).await;
        assert_eq!(
            held, None,
            "case {case:?}: expected {expected_execution:?} never to be started, got {held:?}"
        );
    }
}

/// The condition key every row above is written over, which is Lambda's own
/// (`aws.iam#defineConditionKeys` of that service's model).
const KEY: &str = "lambda:SourceFunctionArn";

/// RULE: a caller that is NO function's run carries no value for the key, so a statement
/// conditioned on it grants such a caller nothing — the fail-closed reading, which is what
/// keeps the grant narrowed to the functions it names rather than to the role.
///
/// The session here is one a CLIENT assumed itself through STS, on the very role the functions
/// run as: the documents in force are the same ones, so what differs is only whether the call
/// came from a function.
#[tokio::test(flavor = "current_thread")]
async fn a_caller_that_is_no_functions_run_carries_no_source_function() {
    let emulator = Emulator::new();
    let case = "a session a client assumed itself";
    // The role trusts both principals, so one role can be both a function's execution role and
    // a role a client assumes directly.
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {
                "Service": LAMBDA_SERVICE_PRINCIPAL,
                "AWS": format!("arn:aws:iam::{ACCOUNT}:root"),
            },
            "Action": "sts:AssumeRole",
        }],
    });
    emulator
        .query(
            case,
            "iam",
            IAM_VERSION,
            "CreateRole",
            &[
                ("RoleName", SHARED_ROLE.to_string()),
                ("AssumeRolePolicyDocument", trust.to_string()),
            ],
        )
        .await;
    let machine_role = emulator
        .service_role(case, MACHINE_ROLE, SFN_SERVICE_PRINCIPAL)
        .await;
    let machine = emulator.given_machine(case, MACHINE, &machine_role).await;
    emulator
        .put_role_policy(
            case,
            SHARED_ROLE,
            &document(
                &machine,
                json!({ "ArnEquals": { KEY: function_arn(NAMED_FUNCTION) } }),
            ),
        )
        .await;
    let (session_key, session) = emulator.assumed_session(case, SHARED_ROLE).await;

    // The unconditioned grant of the same document serves this caller, which is what shows the
    // documents are in force on it at all.
    let (status, described) = emulator
        .sfn_as(
            &session_key,
            "DescribeStateMachine",
            &json!({ "stateMachineArn": &machine }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the unconditioned grant must serve the read, got {status} with {described}"
    );

    let run = "client-run";
    let (status, refused) = emulator
        .sfn_as(
            &session_key,
            "StartExecution",
            &json!({ "stateMachineArn": &machine, "name": run }),
        )
        .await;
    assert_eq!(
        u64::from(status),
        ACCESS_DENIED_STATUS,
        "case {case:?}: expected the conditioned grant to cover nothing, got {status} with \
         {refused}"
    );
    assert_eq!(
        error_code(&refused),
        ACCESS_DENIED,
        "case {case:?}: expected {ACCESS_DENIED}, got {refused}"
    );
    crate::refusal_points_at_its_authorization_detail::assert_states_the_decision_alone(
        case,
        // The authorization class is the framework's own, which carries its sentence under
        // the capitalised member rather than the `message` the modelled errors declare.
        &string(&refused, "Message"),
        &refusal_message(&session, START_ACTION, &machine),
    );
    let held = emulator
        .execution_status(case, &execution_arn(MACHINE, run))
        .await;
    assert_eq!(
        held, None,
        "case {case:?}: expected nothing to be started, got {held:?}"
    );
}
