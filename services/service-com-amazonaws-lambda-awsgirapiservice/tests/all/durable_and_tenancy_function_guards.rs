// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two things DURABILITY fixes about a function, and for the scope
//! of the TENANCY requirement an invocation is held to.
//!
//! RULE 1: a function is durable, or it is not, from the moment it exists — everything an
//! invocation of a durable function does is recorded against an execution of its own — so
//! `UpdateFunctionConfiguration` may CHANGE the durable configuration of a function that has
//! one and may not give one to a function created with none: such a request is refused
//! `InvalidParameterValueException` (HTTP 400) with the function left exactly as it stands, so
//! the follow-on `GetFunctionConfiguration` reports no `DurableConfig` and a function that is
//! not being updated at all.
//!
//! RULE 2: `DestinationConfig` is "a destination for events after they have been sent to a
//! function for processing" — the record Lambda writes once an ASYNCHRONOUS invocation has
//! finished — and a durable function reports what its work came to through its execution
//! instead, so a write on the asynchronous-invocation configuration that NAMES a destination
//! for such a function is refused `InvalidParameterValueException` (HTTP 400) with nothing
//! stored, and the read of that configuration is the `ResourceNotFoundException` (HTTP 404) a
//! qualifier holding none always answers.
//!
//! RULE 3: both halves of the tenancy requirement — an invocation of a tenant-isolated
//! function has to name its tenant, and an invocation of a function configured for no tenancy
//! may name none — are about WHICH EXECUTION ENVIRONMENT serves the invocation, so a call
//! that is served in none is held to neither: the dry run, which "validate[s] parameter
//! values and verif[ies] that the user or role has permission to invoke the function" and
//! runs nothing, is answered with its documented 204 and an empty body whatever tenant it
//! names. WHICH of these refusals names the class of its fault in the body is recorded per
//! refusal: the asynchronous leg of the surplus-tenant direction names it and the synchronous
//! leg carries its message alone, while the absent-tenant direction names it.
//!
//! Every row drives real HTTP requests through the production `MultiServiceRouter` and reads
//! the result back through the operation that reports it, so a refusal that was answered
//! while the state was changed anyway — and a value that was echoed but never stored — fails
//! here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::{Duration, Instant};

use crate::event_invoke_config::{config_uri, configured_arn};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    send, zip_file, Answer, ROLE,
};

/// The wire error code of the modelled 400
/// (`smithy_query(query="shape",shape="InvalidParameterValueException")`: `httpError 400`).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The wire error code of the modelled 404
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError 404`).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// AWS's own sentence for an update that would make a plain function durable. Fixed text,
/// with no variable part and no terminating period.
const DURABILITY_IS_CREATE_TIME: &str = "You cannot add a durable configuration to a function \
     that was originally created with no durable configuration";

/// AWS's own sentence for an asynchronous-invocation destination on a durable function. Fixed
/// text as well.
const NO_DURABLE_DESTINATION: &str =
    "You cannot add a destination configuration for a durable function.";

/// The sentence the surplus-tenant direction of the tenancy requirement is refused with.
const UNEXPECTED_TENANT_ID: &str = "The invoked function is not enabled with tenancy \
     configuration. Remove the tenant ID from your request and try again.";

/// The sentence the absent-tenant direction is refused with.
const ABSENT_TENANT_ID: &str = "The invoked function is enabled with tenancy configuration. \
     Add a valid tenant ID in your request and try again.";

/// The class a refusal of this service names in its body's `Type` member, where it names one.
const USER_FAULT: &str = "User";

/// The only `TenantIsolationMode` the model declares
/// (`smithy_query(query="shape",shape="TenantIsolationMode")`).
const PER_TENANT: &str = "PER_TENANT";

/// The header `TenantId` is bound to (`@httpHeader X-Amz-Tenant-Id`).
const TENANT_HEADER: &str = "x-amz-tenant-id";

/// The header `InvocationType` is bound to (`@httpHeader X-Amz-Invocation-Type`), and the two
/// values a row below names beside the modelled default
/// (`smithy_query(query="shape",shape="InvocationType")`: `Event`, `RequestResponse`,
/// `DryRun`).
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";
/// See [`INVOCATION_TYPE_HEADER`].
const ASYNCHRONOUS: &str = "Event";
/// See [`INVOCATION_TYPE_HEADER`].
const DRY_RUN: &str = "DryRun";

/// The status a dry run answers: "For the `DryRun` invocation type, this status code is 204"
/// (`InvocationResponse$StatusCode`).
const DRY_RUN_STATUS: u16 = 204;

/// How long a read may be looked at again before the clock is declared broken, and how long
/// to wait between looks. Generous: nothing here depends on how fast the host runs, only on a
/// transition the clock already owes being observed at all.
const SETTLE_BUDGET: Duration = Duration::from_secs(30);
/// See [`SETTLE_BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_default()
}

/// `GetFunctionConfiguration` on the unpublished version of `name`.
async fn get_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// `UpdateFunctionConfiguration` on the unpublished version of `name`.
async fn update_configuration(
    router: &MultiServiceRouter,
    name: &str,
    body: &Value,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("/2015-03-31/functions/{name}/configuration"),
        body,
    )
    .await
}

/// Create the function `name`, durable when `durable_config` names a configuration, and wait
/// until the clock has settled it: `Active`, with no update still in flight.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    durable_config: Option<Value>,
    tenancy_mode: Option<&str>,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(durable_config) = durable_config {
        body["DurableConfig"] = durable_config;
    }
    if let Some(mode) = tenancy_mode {
        body["TenancyConfig"] = json!({ "TenantIsolationMode": mode });
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected 201 from CreateFunction for {name:?}, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
    await_settled(router, case, name).await;
}

/// Look at the function's configuration until the clock's transitions have been materialised
/// — `Active`, with no update in flight — or the budget runs out.
async fn await_settled(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = get_configuration(router, name).await;
        let settled = read.string("State").as_deref() == Some("Active")
            && read.string("LastUpdateStatus").as_deref() != Some("InProgress");
        if settled {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function {name:?} never settled: {}",
            String::from_utf8_lossy(&read.body)
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every durable configuration a row drives the update with: the member combinations the
/// shape admits (`smithy_query(query="shape",shape="DurableConfig")` — `KMSKeyArn`,
/// `RetentionPeriodInDays` `@range(min: 1, max: 90)`, `ExecutionTimeout`
/// `@range(min: 1, max: 31622400)`), each inside its published range, plus each published
/// bound of both ranges.
fn requested_durable_configs() -> Vec<(&'static str, Value)> {
    vec![
        ("no member at all", json!({})),
        ("a retention period alone", json!({ "RetentionPeriodInDays": 1 })),
        ("an execution timeout alone", json!({ "ExecutionTimeout": 300 })),
        (
            "both members at the bottom of their ranges",
            json!({ "RetentionPeriodInDays": 1, "ExecutionTimeout": 1 }),
        ),
        (
            "both members at the top of their ranges",
            json!({ "RetentionPeriodInDays": 90, "ExecutionTimeout": 31_622_400 }),
        ),
    ]
}

/// RULE 1: an update may change the durable configuration of a function that has one and may
/// never give one to a function created without one, which the follow-on read confirms.
///
/// The rows differ along what the rule generalises over: which members the request's
/// `DurableConfig` carries, each inside its published range and at each published bound.
#[tokio::test]
async fn a_durable_configuration_cannot_be_added_to_a_function_created_without_one() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let plain = "durability-plain-fn";
    let durable = "durability-durable-fn";
    given_function(&router, &engine, "the plain function", plain, None, None).await;
    given_function(
        &router,
        &engine,
        "the durable function",
        durable,
        Some(json!({ "RetentionPeriodInDays": 1 })),
        None,
    )
    .await;

    for (case, durable_config) in requested_durable_configs() {
        // The function created with NO durable configuration refuses every one of them.
        let refused =
            update_configuration(&router, plain, &json!({ "DurableConfig": durable_config }))
                .await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400 from UpdateFunctionConfiguration, got {} {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {}",
            refused.error_code()
        );
        assert_eq!(
            message(&refused),
            DURABILITY_IS_CREATE_TIME,
            "case {case:?}: expected AWS's own sentence, got {:?}",
            message(&refused)
        );
        assert_eq!(
            refused.json().get("Type").and_then(Value::as_str),
            Some(USER_FAULT),
            "case {case:?}: expected the refusal to name its fault class, got {}",
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            refused.header("x-amzn-errortype").is_some(),
            "case {case:?}: expected the error type header, got {:?}",
            refused.headers
        );

        // Nothing was applied: the function holds no durable configuration, and it is not
        // being updated at all — so a client that waits for the update to settle before
        // invoking is not left waiting for one that never began.
        let read = get_configuration(&router, plain).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected the configuration read to be served, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let body = read.json();
        assert_eq!(
            body.get("DurableConfig"),
            None,
            "case {case:?}: expected no DurableConfig at all, got {body}"
        );
        assert_eq!(
            body.get("LastUpdateStatus").and_then(Value::as_str),
            Some("Successful"),
            "case {case:?}: expected a settled LastUpdateStatus, got {body}"
        );
        for member in ["LastUpdateStatusReason", "LastUpdateStatusReasonCode"] {
            assert_eq!(
                body.get(member),
                None,
                "case {case:?}: expected no {member} on a settled function, got {body}"
            );
        }

        // And the same request on a function that HAS a durable configuration is served: the
        // rule is about adding one, not about naming the member.
        let served = update_configuration(
            &router,
            durable,
            &json!({ "DurableConfig": durable_config }),
        )
        .await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected a durable function's own update to be served, got {} {}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        assert!(
            served.json().get("DurableConfig").is_some(),
            "case {case:?}: expected the durable configuration to be reported, got {}",
            String::from_utf8_lossy(&served.body)
        );
        // "During this time, you can't modify the function": the next row's update is made
        // after this one has settled.
        make_update_due(&engine);
        await_settled(&router, case, durable).await;
    }

    // An update that states something else entirely is served on the plain function, so the
    // refusal above is the durable member's and not the operation's.
    let described =
        update_configuration(&router, plain, &json!({ "Description": "still plain" })).await;
    assert_eq!(
        described.status,
        200,
        "expected an update stating no DurableConfig to be served, got {} {}",
        described.status,
        String::from_utf8_lossy(&described.body)
    );
}

/// A standard Amazon SQS queue, as `FunctionEventInvokeConfig$DestinationConfig` enumerates
/// the kinds an invocation record is delivered to ("Queue - The ARN of a standard SQS queue.
/// Topic - The ARN of a standard SNS topic. Event Bus - The ARN of an Amazon EventBridge
/// event bus").
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:durable-records";
/// See [`QUEUE`].
const TOPIC: &str = "arn:aws:sns:us-east-1:000000000000:durable-records";
/// See [`QUEUE`].
const BUS: &str = "arn:aws:events:us-east-1:000000000000:event-bus/durable-records";

/// One pair of destinations a row drives the event-invoke write with: each slot alone and
/// both together, over the kinds the member enumerates.
struct Destinations {
    case: &'static str,
    on_success: Option<&'static str>,
    on_failure: Option<&'static str>,
}

impl Destinations {
    /// The `DestinationConfig` a request states to ask for exactly this pair, with a slot it
    /// names no destination for left out of the request altogether.
    fn stated(&self) -> Value {
        let mut config = json!({});
        if let Some(destination) = self.on_success {
            config["OnSuccess"] = json!({ "Destination": destination });
        }
        if let Some(destination) = self.on_failure {
            config["OnFailure"] = json!({ "Destination": destination });
        }
        config
    }
}

/// The table of destination pairs, one row per way the rule can be exercised.
fn requested_destination_configs() -> Vec<Destinations> {
    vec![
        Destinations {
            case: "an on-success destination alone",
            on_success: Some(TOPIC),
            on_failure: None,
        },
        Destinations {
            case: "an on-failure destination alone",
            on_success: None,
            on_failure: Some(QUEUE),
        },
        Destinations {
            case: "both slots at once",
            on_success: Some(BUS),
            on_failure: Some(QUEUE),
        },
    ]
}

/// The destinations `answer` reports, slot by slot: both slots are reported whether or not
/// they carry a destination, so a slot holding none reads as `None` rather than as a missing
/// member.
fn reported_destinations(answer: &Answer) -> (Option<String>, Option<String>) {
    let body = answer.json();
    let read = |slot: &str| {
        body.pointer(&format!("/DestinationConfig/{slot}/Destination"))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    (read("OnSuccess"), read("OnFailure"))
}

/// RULE 2: a write on an asynchronous-invocation configuration that names a destination is
/// refused for a durable function, with nothing stored, so the read of that configuration is
/// the not-found a qualifier holding none answers — while a write that names no destination,
/// and the same write on a function that is not durable, are served.
///
/// The rows differ along what the rule generalises over: which slot the request names, which
/// kind of destination it names, whether it names one at all, and which of the two writes on
/// the resource carries it.
#[tokio::test]
async fn a_durable_function_takes_no_asynchronous_invocation_destination() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let durable = "destination-durable-fn";
    let plain = "destination-plain-fn";
    given_function(
        &router,
        &engine,
        "the durable function",
        durable,
        Some(json!({ "RetentionPeriodInDays": 1 })),
        None,
    )
    .await;
    given_function(&router, &engine, "the plain function", plain, None, None).await;

    for row in requested_destination_configs() {
        let case = row.case;
        let body = json!({ "DestinationConfig": row.stated() });
        let refused = json_call(&router, "PUT", &config_uri(durable, None), &body).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400 from PutFunctionEventInvokeConfig, got {} {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {}",
            refused.error_code()
        );
        assert_eq!(
            message(&refused),
            NO_DURABLE_DESTINATION,
            "case {case:?}: expected AWS's own sentence, got {:?}",
            message(&refused)
        );

        // Nothing was stored, so the read is the not-found a qualifier holding no
        // configuration answers, naming the ARN the request addressed.
        let read = json_call(&router, "GET", &config_uri(durable, None), &Value::Null).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: expected HTTP 404 from GetFunctionEventInvokeConfig, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.error_code(),
            NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND}, got {}",
            read.error_code()
        );
        let expected = format!(
            "The function {} doesn't have an EventInvokeConfig",
            configured_arn(durable, None)
        );
        assert_eq!(
            message(&read),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&read)
        );

        // The same configuration on a function that is not durable is served and readable.
        let served = json_call(&router, "PUT", &config_uri(plain, None), &body).await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected the put on a plain function to be served, got {} {}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        let served_read =
            json_call(&router, "GET", &config_uri(plain, None), &Value::Null).await;
        assert_eq!(
            served_read.status,
            200,
            "case {case:?}: expected the read on a plain function to be served, got {} {}",
            served_read.status,
            String::from_utf8_lossy(&served_read.body)
        );
        let (on_success, on_failure) = reported_destinations(&served_read);
        assert_eq!(
            (on_success.as_deref(), on_failure.as_deref()),
            (row.on_success, row.on_failure),
            "case {case:?}: expected the stored destinations {:?}, got {:?}",
            (row.on_success, row.on_failure),
            (on_success.as_deref(), on_failure.as_deref())
        );
    }

    // A write that names NO destination asks for no destination configuration, so a durable
    // function takes it: the refusal is the destination's and not the resource's.
    let settings = json!({ "MaximumRetryAttempts": 1 });
    let accepted = json_call(&router, "PUT", &config_uri(durable, None), &settings).await;
    assert_eq!(
        accepted.status,
        200,
        "expected a durable function to take a configuration naming no destination, got {} {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );

    // And the UPDATE on the resource carries the same rule, so neither write leaves a
    // destination behind for a read to report.
    let updated = json_call(
        &router,
        "POST",
        &config_uri(durable, None),
        &json!({ "DestinationConfig": { "OnFailure": { "Destination": QUEUE } } }),
    )
    .await;
    assert_eq!(
        updated.status,
        400,
        "expected HTTP 400 from UpdateFunctionEventInvokeConfig, got {} {}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );
    assert_eq!(
        message(&updated),
        NO_DURABLE_DESTINATION,
        "expected AWS's own sentence from the update, got {:?}",
        message(&updated)
    );
    let held = json_call(&router, "GET", &config_uri(durable, None), &Value::Null).await;
    assert_eq!(
        held.status,
        200,
        "expected the stored configuration to still be readable, got {} {}",
        held.status,
        String::from_utf8_lossy(&held.body)
    );
    assert_eq!(
        reported_destinations(&held),
        (None, None),
        "expected no destination to have been stored, got {}",
        String::from_utf8_lossy(&held.body)
    );
}

/// One invocation: the function it addresses, what it carries, and what it must be answered.
struct InvokeRow {
    case: &'static str,
    /// `true` for the function configured for per-tenant isolation.
    isolated: bool,
    /// The `TenantId` the call names, if any.
    tenant: Option<&'static str>,
    /// The `InvocationType` the call names, and `None` for the modelled default.
    invocation_type: Option<&'static str>,
    /// The sentence the call is refused with, and `None` for one that is served.
    refused_with: Option<&'static str>,
    /// The class the refusal's body names in its `Type` member, where it names one.
    names_class: Option<&'static str>,
}

/// RULE 3: the tenancy requirement is asked of the invocations that are SERVED IN an
/// execution environment, in both directions, and of no call that is served in none — and
/// each refusal carries the class of its fault exactly where that is recorded.
///
/// The rows differ along what the rule generalises over: whether the function carries a
/// tenancy configuration, whether the call names a tenant, and what the call asked the
/// invocation to be — the default, the asynchronous invocation, and the dry run that enters
/// no environment at all.
#[tokio::test]
async fn the_tenancy_requirement_is_asked_only_of_an_invocation_served_in_an_environment() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let isolated = "tenancy-isolated-fn";
    let plain = "tenancy-plain-fn";
    given_function(
        &router,
        &engine,
        "the isolated function",
        isolated,
        None,
        Some(PER_TENANT),
    )
    .await;
    given_function(&router, &engine, "the plain function", plain, None, None).await;

    let rows = vec![
        InvokeRow {
            case: "a function configured for no tenancy, invoked with a tenant",
            isolated: false,
            tenant: Some("tenant-a"),
            invocation_type: None,
            refused_with: Some(UNEXPECTED_TENANT_ID),
            names_class: None,
        },
        InvokeRow {
            // Which leg of the invocation names the CLASS of its fault is recorded per leg:
            // the asynchronous one, whose request is taken by the queueing front door, names
            // it, and the synchronous one carries its message alone.
            case: "the same function invoked asynchronously with a tenant",
            isolated: false,
            tenant: Some("tenant-a"),
            invocation_type: Some(ASYNCHRONOUS),
            refused_with: Some(UNEXPECTED_TENANT_ID),
            names_class: Some(USER_FAULT),
        },
        InvokeRow {
            case: "the same function VALIDATED with a tenant, entering no environment",
            isolated: false,
            tenant: Some("tenant-a"),
            invocation_type: Some(DRY_RUN),
            refused_with: None,
            names_class: None,
        },
        InvokeRow {
            case: "the same function validated with no tenant",
            isolated: false,
            tenant: None,
            invocation_type: Some(DRY_RUN),
            refused_with: None,
            names_class: None,
        },
        InvokeRow {
            case: "an isolated function invoked with no tenant",
            isolated: true,
            tenant: None,
            invocation_type: None,
            refused_with: Some(ABSENT_TENANT_ID),
            names_class: Some(USER_FAULT),
        },
        InvokeRow {
            case: "an isolated function validated with no tenant",
            isolated: true,
            tenant: None,
            invocation_type: Some(DRY_RUN),
            refused_with: None,
            names_class: None,
        },
        InvokeRow {
            case: "an isolated function validated with a tenant",
            isolated: true,
            tenant: Some("tenant-a"),
            invocation_type: Some(DRY_RUN),
            refused_with: None,
            names_class: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let function = if row.isolated { isolated } else { plain };
        let mut headers: Vec<(&str, String)> = Vec::new();
        if let Some(tenant) = row.tenant {
            headers.push((TENANT_HEADER, tenant.to_string()));
        }
        if let Some(invocation_type) = row.invocation_type {
            headers.push((INVOCATION_TYPE_HEADER, invocation_type.to_string()));
        }
        let answer = send(
            &router,
            "POST",
            &format!("/2015-03-31/functions/{function}/invocations"),
            "application/json",
            b"{}".to_vec(),
            &headers,
        )
        .await;

        let Some(expected) = row.refused_with else {
            // Nothing ran, so the documented status for a call that runs nothing is the whole
            // answer: 204 with an empty body.
            assert_eq!(
                answer.status,
                DRY_RUN_STATUS,
                "case {case:?}: expected HTTP {DRY_RUN_STATUS}, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert!(
                answer.body.is_empty(),
                "case {case:?}: expected an empty body, got {:?}",
                String::from_utf8_lossy(&answer.body)
            );
            continue;
        };

        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {}",
            answer.error_code()
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&answer)
        );
        assert_eq!(
            answer.json().get("Type").and_then(Value::as_str),
            row.names_class,
            "case {case:?}: expected the Type member {:?}, got {}",
            row.names_class,
            String::from_utf8_lossy(&answer.body)
        );
    }
}
