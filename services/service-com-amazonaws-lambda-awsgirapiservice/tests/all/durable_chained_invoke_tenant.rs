// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OPTIONS one CHAINED INVOCATION of a durable execution is made
//! with: the tenant the invoking handler names for it, the client context it hands over, and
//! the constraints the model declares for those options.
//!
//! RULE 1: the options a durable handler names for a chained invocation are the options the
//! `Invoke` that operation issues is made with — `ChainedInvokeOptions$TenantId` is the
//! `Invoke$TenantId` the target function is invoked under and `$ClientContext` the
//! `Invoke$ClientContext` it is handed — so the invoked function observes them and the
//! function's own tenancy configuration is judged against the tenant the operation NAMED. An
//! invocation that names no tenant is made under the tenant of the execution that took it, so
//! a handler that names none is unchanged; and because the named tenant is the one the target
//! sees, both halves of the tenancy requirement apply to it: a target configured for tenant
//! isolation invoked for no tenant, and a target configured for no tenancy invoked for one,
//! are refused with Lambda's own sentence for each direction, which fails the operation.
//!
//! RULE 2: every constraint the model declares for a member of `ChainedInvokeOptions` is
//! judged against the value a checkpoint carried before anything is applied — so a value
//! outside one is refused `400 ValidationException` naming that member's own path under the
//! update that carried it, and the refused update leaves the execution's history exactly as it
//! was.
//!
//! The rows differ along what each rule generalises over: for rule 1, HOW the handler names the
//! tenant (on the invocation's configuration, beside the call itself), WHICH characters the
//! tenant id carries, which option is named at all, and how the target's tenancy configuration
//! stands to the tenant named; for rule 2, WHICH member of the options carries the offending
//! value, which constraint it breaks, and where in the list of updates the offending update
//! sits.
//!
//! Every row drives real HTTP requests through the router and RUNS handlers: what the invoked
//! function observed is read off its own answer, and what the operation recorded is read off
//! `GetDurableExecutionHistory`.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{checkpoint, current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ROLE,
};

/// Where `Invoke` is bound (`POST /2015-03-31/functions/{FunctionName}/invocations`).
const INVOCATIONS_URI: &str = "/2015-03-31/functions";

/// The response header `Invoke$DurableExecutionArn` is bound to.
const DURABLE_EXECUTION_ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The runtime every function here runs, and the entry its package writes the source at.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` the caller runs under, in seconds: far above what one
/// of these runs takes, so no row's outcome is decided by how fast this host happens to run,
/// and inside the span one invocation of a function may run — a version whose execution may
/// outlast that span takes asynchronous invocations only, and the caller here is invoked
/// synchronously.
const EXECUTION_TIMEOUT: i64 = 900;

/// The function `Timeout`, in seconds: generous, for the same reason.
const FUNCTION_TIMEOUT: i64 = 120;

/// The only `TenantIsolationMode` the model declares
/// (`smithy_query(query="shape",shape="TenantIsolationMode")`).
const PER_TENANT: &str = "PER_TENANT";

/// Lambda's own sentence for an invocation of a tenant-isolated function that names no tenant,
/// and the one for an invocation that names a tenant of a function configured for no tenancy.
const ABSENT_TENANT_ID: &str = "The invoked function is enabled with tenancy configuration. \
     Add a valid tenant ID in your request and try again.";
/// See [`ABSENT_TENANT_ID`].
const UNEXPECTED_TENANT_ID: &str = "The invoked function is not enabled with tenancy \
     configuration. Remove the tenant ID from your request and try again.";

/// The error class the durable SDK raises an operation whose work did not answer as.
const CHAIN_ERROR_TYPE: &str = "CallableRuntimeError";

/// The model's `EventType` values this suite asserts on (`smithy_query(query="shape",
/// shape="EventType")`).
const EVENT_CHAINED_INVOKE_STARTED: &str = "ChainedInvokeStarted";
const EVENT_CHAINED_INVOKE_SUCCEEDED: &str = "ChainedInvokeSucceeded";
const EVENT_CHAINED_INVOKE_FAILED: &str = "ChainedInvokeFailed";
const EVENT_EXECUTION_STARTED: &str = "ExecutionStarted";

/// The functions this suite invokes: the durable CALLER, the target configured for no tenancy
/// and the target configured for tenant isolation.
const CALLER: &str = "chain-options-caller";
const PLAIN_TARGET: &str = "chain-options-target";
const TENANTED_TARGET: &str = "chain-options-tenanted";

/// The durable function whose checkpoints the constraint rows are sent against: nothing
/// invokes it, so it needs no runnable handler.
const CHECKPOINTED: &str = "chain-options-checkpoints";

/// The CALLER: it takes ONE chained invocation of the target the event names, naming for it
/// whatever options the event asks it to name — on the invocation's own configuration, or
/// beside the call itself — and reports what came back, or the error the operation raised.
/// Nothing is composed: the report is the invoked function's own answer.
const CALLER_SOURCE: &str = r#"
from aws_durable_execution_sdk_python import durable_execution
from aws_durable_execution_sdk_python.config import InvokeConfig


@durable_execution
def lambda_handler(event, context):
    how = event.get("how")
    try:
        if how == "config":
            answered = context.invoke(
                event["target"],
                {},
                config=InvokeConfig(
                    tenant_id=event.get("tenant"),
                    client_context=event.get("client_context"),
                ),
            )
        elif how == "beside":
            answered = context.invoke(event["target"], {}, tenant_id=event["tenant"])
        else:
            answered = context.invoke(event["target"], {})
    except Exception as error:
        return {"chained": {"error": type(error).__name__, "message": str(error)}}
    return {"chained": answered}
"#;

/// The TARGET: it reports the tenant its own invocation was made under and the client context
/// it was handed, which is what proves the options the operation named reached the `Invoke`.
const TARGET_SOURCE: &str = r#"
def lambda_handler(event, context):
    return {
        "tenant": context.tenant_id,
        "custom": getattr(context.client_context, "custom", None),
    }
"#;

/// The body of one answer as text, for a failure message.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// Create the function `name` running `source`, durable when `timeout` names an
/// `ExecutionTimeout` and tenant-isolated when `tenancy` asks for it.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: Option<&str>,
    durable: bool,
    tenancy: bool,
) {
    let code = match source {
        Some(source) => zip_file(&crate::synchronous_invoke_run::package(source)),
        // A function nothing invokes needs no runnable handler: its executions are started
        // through the state the `Invoke` handler registers one in.
        None => zip_file(&package_bytes(64)),
    };
    let mut request = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": RUNTIME,
        "Handler": HANDLER,
        "Timeout": FUNCTION_TIMEOUT,
        "MemorySize": 512,
        "Code": { "ZipFile": code },
    });
    if durable {
        request["DurableConfig"] = json!({ "ExecutionTimeout": EXECUTION_TIMEOUT });
    }
    if tenancy {
        request["TenancyConfig"] = json!({ "TenantIsolationMode": PER_TENANT });
    }
    let created = create_function(router, &request).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        text(&created)
    );
    make_activation_due(engine);
}

/// One synchronous `Invoke` of the caller carrying `event`.
async fn invoke_caller(router: &MultiServiceRouter, event: &Value) -> Answer {
    send(
        router,
        "POST",
        &format!("{INVOCATIONS_URI}/{CALLER}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the test event must serialize"),
        &[],
    )
    .await
}

/// `GetDurableExecutionHistory` on the execution `arn` addresses. The label is not greedy, so
/// the ARN's slashes travel percent-encoded exactly as an SDK encodes them.
async fn history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// Every event of a history answer, in the order it took them.
fn events(answer: &Answer) -> Vec<Value> {
    answer.json()["Events"].as_array().cloned().unwrap_or_default()
}

/// The `EventType` of every event of `recorded`.
fn event_types(recorded: &[Value]) -> Vec<String> {
    recorded
        .iter()
        .filter_map(|event| event["EventType"].as_str().map(str::to_string))
        .collect()
}

/// The one event of `recorded` whose `EventType` is `event_type`, and `None` for a history
/// carrying none.
fn event_of(recorded: &[Value], event_type: &str) -> Option<Value> {
    recorded
        .iter()
        .find(|event| event["EventType"].as_str() == Some(event_type))
        .cloned()
}

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| text(answer))
}

/// How the handler names the tenant of the chained invocation it takes.
#[derive(Clone, Copy)]
enum Named {
    /// On the invocation's own configuration (`InvokeConfig(tenant_id=…)`).
    OnTheConfiguration,
    /// Beside the call itself (`context.invoke(…, tenant_id=…)`).
    BesideTheCall,
    /// Not at all, so the invocation is made under the tenant of the execution that took it —
    /// which, for an execution started for no tenant, is none.
    NotAtAll,
}

impl Named {
    /// The `how` the caller's event carries for this way of naming it.
    fn how(self) -> &'static str {
        match self {
            Self::OnTheConfiguration => "config",
            Self::BesideTheCall => "beside",
            Self::NotAtAll => "nowhere",
        }
    }
}

/// One row of rule 1: the options the handler names, the target it names them for, and what
/// the chained invocation must come to.
struct OptionRow {
    case: &'static str,
    /// How the tenant is named, and the tenant id itself where one is named.
    named: Named,
    tenant: Option<&'static str>,
    /// The client context the handler names, as the base64 document that member carries.
    client_context: Option<Value>,
    /// Whether the target of this row is the tenant-isolated one.
    isolated: bool,
    /// What the chained invocation must come to: the answer the invoked function gave, or the
    /// sentence the service refused the invocation with.
    answered: Option<Value>,
    refused: Option<&'static str>,
}

/// The tenant ids the rows name: one plain, and one carrying a character from every run of the
/// class the model declares for the member (`smithy_query(query="shape", shape="TenantId")`:
/// `@pattern "^[a-zA-Z0-9\\._:\\/=+\\-@ ]+$"`).
const PLAIN_TENANT: &str = "tenant.blue";
/// See [`PLAIN_TENANT`].
const SPANNING_TENANT: &str = "tenant_b.lue:1/2=3+4-5@6 7";

/// The custom members the client-context row hands over, which the target reports back.
fn custom_members() -> Value {
    json!({ "order": "o-1", "attempt": 2 })
}

/// The rows of rule 1.
fn option_rows() -> Vec<OptionRow> {
    vec![
        OptionRow {
            case: "a tenant named on the invocation's configuration, for an isolated target",
            named: Named::OnTheConfiguration,
            tenant: Some(PLAIN_TENANT),
            client_context: None,
            isolated: true,
            answered: Some(json!({ "tenant": PLAIN_TENANT, "custom": null })),
            refused: None,
        },
        OptionRow {
            case: "a tenant named beside the call, carrying the whole character class",
            named: Named::BesideTheCall,
            tenant: Some(SPANNING_TENANT),
            client_context: None,
            isolated: true,
            answered: Some(json!({ "tenant": SPANNING_TENANT, "custom": null })),
            refused: None,
        },
        OptionRow {
            case: "no tenant named, for a target configured for no tenancy",
            named: Named::NotAtAll,
            tenant: None,
            client_context: None,
            isolated: false,
            answered: Some(json!({ "tenant": null, "custom": null })),
            refused: None,
        },
        OptionRow {
            case: "a client context named on the invocation's configuration",
            named: Named::OnTheConfiguration,
            tenant: None,
            client_context: Some(custom_members()),
            isolated: false,
            answered: Some(json!({ "tenant": null, "custom": custom_members() })),
            refused: None,
        },
        OptionRow {
            case: "a tenant named for a target configured for no tenancy",
            named: Named::OnTheConfiguration,
            tenant: Some(PLAIN_TENANT),
            client_context: None,
            isolated: false,
            answered: None,
            refused: Some(UNEXPECTED_TENANT_ID),
        },
        OptionRow {
            case: "no tenant named, for a target configured for tenant isolation",
            named: Named::NotAtAll,
            tenant: None,
            client_context: None,
            isolated: true,
            answered: None,
            refused: Some(ABSENT_TENANT_ID),
        },
    ]
}

/// The base64 a client context document travels as (`Invoke$ClientContext` is
/// "base64-encoded data about the invoking […] function to pass to the invoked function").
fn encoded(document: &Value) -> String {
    base64::engine::general_purpose::STANDARD.encode(
        serde_json::to_vec(&json!({ "custom": document })).expect("the document serializes"),
    )
}

/// RULE 1: see the module header — the options a chained invocation NAMES are the ones the
/// `Invoke` it issues is made with, so the invoked function observes them and the target's own
/// tenancy configuration is judged against the tenant the operation named.
#[tokio::test]
async fn a_chained_invocation_is_made_with_the_options_the_operation_names() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, &engine, CALLER, Some(CALLER_SOURCE), true, false).await;
    given_function(
        &router,
        &engine,
        PLAIN_TARGET,
        Some(TARGET_SOURCE),
        false,
        false,
    )
    .await;
    given_function(
        &router,
        &engine,
        TENANTED_TARGET,
        Some(TARGET_SOURCE),
        false,
        true,
    )
    .await;

    for row in option_rows() {
        let case = row.case;
        let target = if row.isolated {
            TENANTED_TARGET
        } else {
            PLAIN_TARGET
        };
        let mut event = json!({ "target": target, "how": row.named.how() });
        if let Some(tenant) = row.tenant {
            event["tenant"] = json!(tenant);
        }
        if let Some(document) = row.client_context.as_ref() {
            event["client_context"] = json!(encoded(document));
        }
        let answered = invoke_caller(&router, &event).await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the caller's own invocation must be served, got {} {}",
            answered.status,
            text(&answered)
        );

        // What the chained invocation came to IN THE CALLER: the answer the invoked function
        // gave — which reports the options it was invoked with — or the service's own refusal.
        let chained = answered.json()["chained"].clone();
        let expected = match (row.answered.as_ref(), row.refused) {
            (Some(answer), _) => answer.clone(),
            (None, Some(sentence)) => {
                json!({ "error": CHAIN_ERROR_TYPE, "message": sentence })
            }
            (None, None) => unreachable!("every row states one outcome"),
        };
        assert_eq!(
            chained, expected,
            "case {case:?}: expected the chained invocation to come to {expected}, got {}",
            text(&answered)
        );

        // …and the operation's own history: exactly one start event, carrying the tenant the
        // operation named, then the event its outcome is.
        let arn = answered
            .header(DURABLE_EXECUTION_ARN_HEADER)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the caller's invocation must answer its execution handle, \
                     got {}",
                    text(&answered)
                )
            });
        let recorded = history(&router, &arn).await;
        assert_eq!(
            recorded.status,
            200,
            "case {case:?}: the caller's history must be served, got {} {}",
            recorded.status,
            text(&recorded)
        );
        let recorded = events(&recorded);
        let types = event_types(&recorded);
        let started: Vec<&String> = types
            .iter()
            .filter(|held| *held == EVENT_CHAINED_INVOKE_STARTED)
            .collect();
        assert_eq!(
            started.len(),
            1,
            "case {case:?}: expected exactly one {EVENT_CHAINED_INVOKE_STARTED} event, history \
             was {types:?}"
        );
        let start = event_of(&recorded, EVENT_CHAINED_INVOKE_STARTED)
            .unwrap_or_else(|| panic!("case {case:?}: the start event, history was {types:?}"));
        assert_eq!(
            start["ChainedInvokeStartedDetails"]["TenantId"].as_str(),
            row.tenant,
            "case {case:?}: the start event reports the tenant the operation named, got {start}"
        );
        let outcome = if row.refused.is_some() {
            EVENT_CHAINED_INVOKE_FAILED
        } else {
            EVENT_CHAINED_INVOKE_SUCCEEDED
        };
        assert!(
            types.iter().any(|held| held == outcome),
            "case {case:?}: expected a {outcome} event, history was {types:?}"
        );
    }
}

/// One row of rule 2: the updates the checkpoint carries, and the clause the offending value
/// earns.
struct ConstraintRow {
    case: &'static str,
    updates: Value,
    /// The member path the clause is stated at, as a violation path spells it.
    path: &'static str,
    /// The value the clause quotes.
    quoted: String,
    /// The requirement the value broke, as the framework words it.
    requirement: String,
}

/// The `@length` maxima and the `@pattern`s the model declares for the members of
/// `ChainedInvokeOptions` (`smithy_query(query="shape", shape="ChainedInvokeOptions")`):
/// `FunctionName` is `@length(min: 1, max: 256)` over the namespaced-function-name grammar,
/// `TenantId` is `@length(min: 1, max: 256)` over the tenant-id character class,
/// `ClientContext` is `@length(min: 0, max: 3583)` and `XAmznTraceId` `@length(min: 0, max:
/// 8192)`.
const FUNCTION_NAME_MAX: usize = 256;
/// See [`FUNCTION_NAME_MAX`].
const TENANT_ID_MAX: usize = 256;
/// See [`FUNCTION_NAME_MAX`].
const CLIENT_CONTEXT_MAX: usize = 3_583;
/// See [`FUNCTION_NAME_MAX`].
const TRACE_ID_MAX: usize = 8_192;

/// The expression a clause quotes for the tenant id, and the one it quotes for the function
/// name: each the model's own text with the whole-value `^`/`$` pair dropped, which is how this
/// service publishes a `@pattern` (`service_common::validation::unanchored`).
const TENANT_ID_PATTERN: &str = r"[a-zA-Z0-9\._:\/=+\-@ ]+";
/// See [`TENANT_ID_PATTERN`].
const FUNCTION_NAME_PATTERN: &str = r"(arn:(aws[a-zA-Z-]*)?:lambda:)?((eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:)?(\d{12}:)?(function:)?([a-zA-Z0-9-_\.]+)(:(\$LATEST(\.PUBLISHED)?|[a-zA-Z0-9-_]+))?";

/// A tenant id carrying a character the class admits in no position, and a function name the
/// grammar admits in none.
const OUT_OF_CLASS_TENANT: &str = "tenant#blue";
/// See [`OUT_OF_CLASS_TENANT`].
const OUT_OF_GRAMMAR_FUNCTION: &str = "chain target!";

/// `Member must have length less than or equal to <bound>`, the framework's own wording, and
/// the pattern requirement beside it.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// See [`at_most`].
fn matching(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The rows of rule 2: each member outside the form the model declares for it, plus an
/// offending update carried after a well-formed one so the clause names the position it really
/// sits at.
fn constraint_rows() -> Vec<ConstraintRow> {
    let over_tenant = "t".repeat(TENANT_ID_MAX + 1);
    let over_function = "f".repeat(FUNCTION_NAME_MAX + 1);
    let over_context = "c".repeat(CLIENT_CONTEXT_MAX + 1);
    let over_trace = "x".repeat(TRACE_ID_MAX + 1);
    let update = |options: Value| json!([{
        "Id": "probe-op",
        "Type": "CHAINED_INVOKE",
        "Action": "START",
        "ChainedInvokeOptions": options,
    }]);
    vec![
        ConstraintRow {
            case: "a tenant id carrying a character outside its class",
            updates: update(json!({
                "FunctionName": PLAIN_TARGET, "TenantId": OUT_OF_CLASS_TENANT,
            })),
            path: "updates.1.member.chainedInvokeOptions.tenantId",
            quoted: OUT_OF_CLASS_TENANT.to_string(),
            requirement: matching(TENANT_ID_PATTERN),
        },
        ConstraintRow {
            case: "a tenant id one character past its maximum",
            updates: update(json!({
                "FunctionName": PLAIN_TARGET, "TenantId": over_tenant,
            })),
            path: "updates.1.member.chainedInvokeOptions.tenantId",
            quoted: over_tenant.clone(),
            requirement: at_most(TENANT_ID_MAX),
        },
        ConstraintRow {
            case: "a function name the grammar admits in no position",
            updates: update(json!({ "FunctionName": OUT_OF_GRAMMAR_FUNCTION })),
            path: "updates.1.member.chainedInvokeOptions.functionName",
            quoted: OUT_OF_GRAMMAR_FUNCTION.to_string(),
            requirement: matching(FUNCTION_NAME_PATTERN),
        },
        ConstraintRow {
            case: "a function name one character past its maximum",
            updates: update(json!({ "FunctionName": over_function })),
            path: "updates.1.member.chainedInvokeOptions.functionName",
            quoted: over_function,
            requirement: at_most(FUNCTION_NAME_MAX),
        },
        ConstraintRow {
            case: "a client context one character past its maximum",
            updates: update(json!({
                "FunctionName": PLAIN_TARGET, "ClientContext": over_context,
            })),
            path: "updates.1.member.chainedInvokeOptions.clientContext",
            quoted: over_context,
            requirement: at_most(CLIENT_CONTEXT_MAX),
        },
        ConstraintRow {
            case: "a trace header one character past its maximum",
            updates: update(json!({
                "FunctionName": PLAIN_TARGET, "XAmznTraceId": over_trace,
            })),
            path: "updates.1.member.chainedInvokeOptions.xAmznTraceId",
            quoted: over_trace,
            requirement: at_most(TRACE_ID_MAX),
        },
        ConstraintRow {
            case: "an offending update carried after a well-formed one",
            updates: json!([
                {
                    "Id": "probe-op",
                    "Type": "CHAINED_INVOKE",
                    "Action": "START",
                    "ChainedInvokeOptions": {
                        "FunctionName": PLAIN_TARGET, "TenantId": PLAIN_TENANT,
                    },
                },
                {
                    "Id": "probe-op-2",
                    "Type": "CHAINED_INVOKE",
                    "Action": "START",
                    "ChainedInvokeOptions": {
                        "FunctionName": PLAIN_TARGET, "TenantId": OUT_OF_CLASS_TENANT,
                    },
                },
            ]),
            path: "updates.2.member.chainedInvokeOptions.tenantId",
            quoted: OUT_OF_CLASS_TENANT.to_string(),
            requirement: matching(TENANT_ID_PATTERN),
        },
    ]
}

/// RULE 2: see the module header — a `ChainedInvokeOptions` value outside the form the model
/// declares for its member is refused before the checkpoint is applied to anything, and the
/// refused update leaves no history event behind.
#[tokio::test]
async fn an_option_of_a_chained_invocation_outside_its_declared_form_is_refused() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, &engine, CHECKPOINTED, None, true, false).await;

    for (index, row) in constraint_rows().iter().enumerate() {
        let case = row.case;
        let name = format!("options-{index}");
        let arn = start_execution(&engine, CHECKPOINTED, &name, b"{}");
        let carried = current_token(&engine, CHECKPOINTED, &name)
            .unwrap_or_else(|| panic!("case {case:?}: a running execution holds a token"));
        let answered = checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": carried, "Updates": row.updates }),
        )
        .await;
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.quoted, row.path, row.requirement
        );
        assert_eq!(
            (answered.status, message(&answered)),
            (400, expected.clone()),
            "case {case:?}: expected the boundary's own clause {expected:?}, got {} {}",
            answered.status,
            text(&answered)
        );
        assert!(
            answered.error_code().contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            answered.error_code()
        );
        // Nothing of a refused checkpoint is applied: the history is still the one event the
        // start wrote, so the refused update left no event for its operation id.
        let after = event_types(&events(&history(&router, &arn).await));
        assert_eq!(
            after,
            vec![EVENT_EXECUTION_STARTED.to_string()],
            "case {case:?}: no update of a refused checkpoint may be applied, got {after:?}"
        );
    }

    // …and a checkpoint whose options are all inside their declared form is applied, so what is
    // refused above is the value outside the form and not the member.
    let name = "options-well-formed";
    let arn = start_execution(&engine, CHECKPOINTED, name, b"{}");
    let carried = current_token(&engine, CHECKPOINTED, name).expect("a token");
    let answered = checkpoint(
        &router,
        &arn,
        &json!({
            "CheckpointToken": carried,
            "Updates": [{
                "Id": "probe-op",
                "Type": "CHAINED_INVOKE",
                "Action": "START",
                "ChainedInvokeOptions": {
                    "FunctionName": PLAIN_TARGET,
                    "TenantId": SPANNING_TENANT,
                    "ClientContext": "c".repeat(CLIENT_CONTEXT_MAX),
                    "XAmznTraceId": "x".repeat(TRACE_ID_MAX),
                },
            }],
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"every option inside its declared form\": expected the checkpoint to be applied, \
         got {} {}",
        answered.status,
        text(&answered)
    );
    let after = event_types(&events(&history(&router, &arn).await));
    assert_eq!(
        after,
        vec![
            EVENT_EXECUTION_STARTED.to_string(),
            EVENT_CHAINED_INVOKE_STARTED.to_string(),
        ],
        "case \"every option inside its declared form\": expected the update to be recorded, got \
         {after:?}"
    );
}
