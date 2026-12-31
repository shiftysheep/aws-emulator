// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TARGET a tenant-isolated function may be of.
//!
//! The rule under test: `TenancyConfig` selects a "tenant isolation mode [that] allows for
//! invocation to be sent to a corresponding execution environment dedicated to a specific
//! tenant ID", so every invocation of such a function belongs to one tenant — and an event
//! source mapping is "a Lambda resource that reads from an event source and invokes a Lambda
//! function" with the records it read, naming no tenant at all. Such a function is therefore a
//! target no delivery could reach: `CreateEventSourceMapping` naming it, and
//! `UpdateEventSourceMapping` retargeting an existing mapping onto it, are both refused with
//! the modelled `InvalidParameterValueException` (HTTP 400) carrying the one sentence AWS words
//! a feature such a function cannot have with, and no mapping is created or
//! moved. A function configured for no tenancy is the target of both, exactly as before.
//!
//! The rows differ along what the rule generalises over: WHICH event source the mapping reads
//! (a queue, a stream), whether the mapping is created enabled or disabled, and whether the
//! target is tenant-isolated at all — and, for the retarget, that the mapping is left pointed
//! at the function it already had.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where `CreateEventSourceMapping`, `ListEventSourceMappings` and
/// `UpdateEventSourceMapping` are bound.
const MAPPINGS_URI: &str = "/2015-03-31/event-source-mappings";

/// The modelled error class the rule refuses a request with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The `TenantIsolationMode` the model declares (`smithy_query(query="shape",
/// shape="TenantIsolationMode")`), which dedicates each execution environment to one tenant.
const PER_TENANT: &str = "PER_TENANT";

/// The sentence both refusals carry: fixed text with no part taken from the request or from the
/// function, because what rules the mapping out is the tenancy configuration being in force at
/// all rather than any value either of them carries.
const TENANCY_REFUSAL: &str =
    "Event source is not supported for functions enabled with tenancy configuration.";

/// The tenant-isolated function every row addresses, and the function configured for no
/// tenancy that stands beside it as the control.
const ISOLATED: &str = "tenant-isolated-target";
const PLAIN: &str = "untenanted-target";
/// The second untenanted function a retarget control moves a mapping onto.
const ELSEWHERE: &str = "untenanted-elsewhere";

/// Create `name`, isolated per tenant when `isolated` says so, and bring it to `Active`.
async fn create_target(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    isolated: bool,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if isolated {
        body["TenancyConfig"] = json!({ "TenantIsolationMode": PER_TENANT });
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `CreateEventSourceMapping` of `source` onto `function`.
async fn create_mapping(
    router: &MultiServiceRouter,
    function: &str,
    source: &str,
    enabled: bool,
    starting_position: Option<&str>,
) -> Answer {
    let mut body = json!({
        "FunctionName": function,
        "EventSourceArn": source,
        "Enabled": enabled,
    });
    if let Some(position) = starting_position {
        body["StartingPosition"] = json!(position);
    }
    json_call(router, "POST", MAPPINGS_URI, &body).await
}

/// `UpdateEventSourceMapping` of the mapping `uuid`, retargeting it onto `function`.
async fn retarget_mapping(
    router: &MultiServiceRouter,
    uuid: &str,
    function: &str,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &json!({ "FunctionName": function }),
    )
    .await
}

/// `GetEventSourceMapping` of the mapping `uuid`.
async fn get_mapping(router: &MultiServiceRouter, uuid: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &Value::Null,
    )
    .await
}

/// The mappings `function` is the target of, as `ListEventSourceMappings` reports them.
async fn mappings_of(router: &MultiServiceRouter, function: &str) -> Vec<Value> {
    let answer = json_call(
        router,
        "GET",
        &format!("{MAPPINGS_URI}?FunctionName={function}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "the listing of {function:?} must answer 200, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("EventSourceMappings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The refusal sentence an answer carries, under either spelling this model's error shapes give
/// the member.
fn message(answer: &Answer) -> Option<String> {
    let body = answer.json();
    ["message", "Message"]
        .into_iter()
        .find_map(|member| body.get(member).and_then(Value::as_str))
        .map(str::to_string)
}

/// How long a test gives the clock to settle a mapping it created before it writes to it:
/// generous, because what it waits for is a CONDITION the clock owes and not a span.
const SETTLE_BUDGET: Duration = Duration::from_secs(30);

/// How long the loop below waits between looks.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The states a mapping settles into once the clock has made its create due
/// (`smithy_query(query="shape",shape="EventSourceMappingConfiguration",member="State")`).
const SETTLED_STATES: &[&str] = &["Enabled", "Disabled"];

/// Wait until the mapping `uuid` names has settled out of the transient state its create left
/// it in, so a write to it is not refused as a write to a mapping still in use.
async fn await_settled_mapping(router: &MultiServiceRouter, case: &str, uuid: &str) {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = get_mapping(router, uuid).await;
        if read
            .string("State")
            .is_some_and(|state| SETTLED_STATES.contains(&state.as_str()))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the mapping must settle into one of {SETTLED_STATES:?}, got {}",
            String::from_utf8_lossy(&read.body)
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row: the event source a mapping would read, and what a create of it needs beside the
/// source.
struct Source {
    case: &'static str,
    arn: &'static str,
    /// The `StartingPosition` a shard source requires and a queue takes none of.
    starting_position: Option<&'static str>,
    /// Whether the create asks for an enabled mapping.
    enabled: bool,
}

/// The sources the rows drive: a queue, a stream, and the same queue created disabled — the
/// kinds the `EventSourceArn` member enumerates that this rule does not distinguish between.
fn sources() -> Vec<Source> {
    vec![
        Source {
            case: "a queue",
            arn: "arn:aws:sqs:us-east-1:000000000000:tenancy-intake",
            starting_position: None,
            enabled: true,
        },
        Source {
            case: "a queue, created disabled",
            arn: "arn:aws:sqs:us-east-1:000000000000:tenancy-standby",
            starting_position: None,
            enabled: false,
        },
        Source {
            case: "a stream",
            arn: "arn:aws:kinesis:us-east-1:000000000000:stream/tenancy-records",
            starting_position: Some("LATEST"),
            enabled: true,
        },
    ]
}

#[tokio::test]
async fn an_event_source_mapping_is_not_created_onto_a_tenant_isolated_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_target(&router, &engine, ISOLATED, true).await;
    create_target(&router, &engine, PLAIN, false).await;

    for source in sources() {
        let refused = create_mapping(
            &router,
            ISOLATED,
            source.arn,
            source.enabled,
            source.starting_position,
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_PARAMETER.to_string()),
            "case {:?}: expected 400 {INVALID_PARAMETER}, got {} {}",
            source.case,
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            message(&refused).as_deref(),
            Some(TENANCY_REFUSAL),
            "case {:?}: expected the refusal {TENANCY_REFUSAL:?}, got {}",
            source.case,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            mappings_of(&router, ISOLATED).await.is_empty(),
            "case {:?}: a refused create leaves no mapping against the function, got {:?}",
            source.case,
            mappings_of(&router, ISOLATED).await
        );

        // The CONTROL: the same create onto a function configured for no tenancy is served.
        let served = create_mapping(
            &router,
            PLAIN,
            source.arn,
            source.enabled,
            source.starting_position,
        )
        .await;
        assert_eq!(
            served.status,
            202,
            "case {:?}: the same mapping onto an untenanted function is created, got {} {}",
            source.case,
            served.status,
            String::from_utf8_lossy(&served.body)
        );
    }

    let held = mappings_of(&router, PLAIN).await;
    assert_eq!(
        held.len(),
        sources().len(),
        "the untenanted function must hold one mapping per source, got {held:?}"
    );
}

#[tokio::test]
async fn an_event_source_mapping_is_not_retargeted_onto_a_tenant_isolated_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_target(&router, &engine, ISOLATED, true).await;
    create_target(&router, &engine, PLAIN, false).await;
    // The control's target: another function configured for no tenancy, so what a refused
    // retarget is refused for is the tenancy and not the retarget itself.
    create_target(&router, &engine, ELSEWHERE, false).await;

    for source in sources() {
        let created = create_mapping(
            &router,
            PLAIN,
            source.arn,
            source.enabled,
            source.starting_position,
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {:?}: the mapping under test must be created, got {} {}",
            source.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let uuid = created.string("UUID").unwrap_or_else(|| {
            panic!(
                "case {:?}: a created mapping must report its UUID, got {}",
                source.case,
                String::from_utf8_lossy(&created.body)
            )
        });
        // A mapping is written to only once the clock has settled the create: a write to one
        // still being stood up is refused as the write to a mapping in use that it is, which is
        // a rule of its own.
        await_settled_mapping(&router, source.case, &uuid).await;

        let refused = retarget_mapping(&router, &uuid, ISOLATED).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_PARAMETER.to_string()),
            "case {:?}: expected 400 {INVALID_PARAMETER}, got {} {}",
            source.case,
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            message(&refused).as_deref(),
            Some(TENANCY_REFUSAL),
            "case {:?}: expected the refusal {TENANCY_REFUSAL:?}, got {}",
            source.case,
            String::from_utf8_lossy(&refused.body)
        );

        // The mapping is left exactly where it stands: it still invokes the function it was
        // created against, and the isolated function is the target of nothing.
        let held = get_mapping(&router, &uuid).await;
        assert_eq!(
            held.string("FunctionArn")
                .map(|arn| arn.ends_with(&format!(":function:{PLAIN}"))),
            Some(true),
            "case {:?}: a refused retarget leaves the mapping's own target, got {}",
            source.case,
            String::from_utf8_lossy(&held.body)
        );
        assert!(
            mappings_of(&router, ISOLATED).await.is_empty(),
            "case {:?}: the isolated function is the target of nothing, got {:?}",
            source.case,
            mappings_of(&router, ISOLATED).await
        );

        // The CONTROL: a retarget onto another function configured for no tenancy is served,
        // so what the rule refuses is the tenancy and not the retarget itself.
        let moved = retarget_mapping(&router, &uuid, ELSEWHERE).await;
        assert_eq!(
            moved.status,
            202,
            "case {:?}: a retarget onto an untenanted function is served, got {} {}",
            source.case,
            moved.status,
            String::from_utf8_lossy(&moved.body)
        );
    }
}
