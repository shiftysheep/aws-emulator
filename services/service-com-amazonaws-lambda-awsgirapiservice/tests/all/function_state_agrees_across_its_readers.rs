// SPDX-License-Identifier: CC0-1.0

//! One `State` per function, whichever read reports it.
//!
//! RULE: a function's lifecycle state is a property of the STORED record, and its move out of
//! `Pending` is owed by the CLOCK alone — so `GetFunction` and `GetFunctionConfiguration`,
//! which answer the same `FunctionConfiguration` shape, report the same `State`, `StateReason`
//! and `StateReasonCode` for the same function at the same instant, and neither read is what
//! moves the function on: a function only ever read through one of them reports the settled
//! state as soon as the close is due, and reads of the other agree with it straight away.
//!
//! What grounds it: `State` is "The current state of the function" and `GetFunction` and
//! `GetFunctionConfiguration` return the function's configuration
//! (`smithy_query(query="operation", operation="GetFunction,GetFunctionConfiguration")`),
//! which is why a client may wait for a function with either read — the SDK's
//! `function_active_v2` waiter polls one of them and a `GetFunctionConfiguration` loop the
//! other.
//!
//! The rows differ along what the rule generalises over: the runtime, the instruction set
//! architecture, which published layer versions the function mounts (none, the Cloud
//! Extensions runtime layer AWS publishes, its 64-bit Arm build), whether the function carries
//! an environment, tags and a non-default `Timeout`/`MemorySize`, and WHICH of the two reads
//! the client makes first — including a function whose only reader is
//! `GetFunctionConfiguration`.
//!
//! Nothing here sleeps and nothing here is timed: the window is held open, and its close made
//! due, by moving the stored due instant, so a read inside the window can never be a read that
//! arrived late ([`super::function_activation_window`] pins the close itself).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    published_layer, ComAmazonawsLambdaAwsgirapiserviceState, ARM64_ARCHITECTURE,
    CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER, CLOUD_EXTENSIONS_RUNTIME_LAYER, DEFAULT_ARCHITECTURE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, zip_file, Answer, REGION, ROLE,
};

/// Where `CreateFunction`, `GetFunction` and `GetFunctionConfiguration` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The `State` values the window's two ends carry, from the model's `State` enum
/// (`smithy_query(query="shape", shape="State")`).
const STATE_PENDING: &str = "Pending";
/// See [`STATE_PENDING`].
const STATE_ACTIVE: &str = "Active";

/// The `StateReasonCode` and `StateReason` a function being provisioned carries.
const REASON_CODE_CREATING: &str = "Creating";
/// See [`REASON_CODE_CREATING`].
const REASON_CREATING: &str = "The function is being created.";

/// How far the stored due instant is moved to hold the provisioning window open, and how far
/// back to make its close due. Both are far outside any span this suite's own calls take, so
/// neither half depends on how fast the host runs.
const SHIFT: Duration = Duration::from_secs(3600);

/// Which read a row's client makes FIRST, so neither read can be the one that moves the
/// function on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum First {
    /// `GetFunction`, which is what the SDK's `function_active_v2` waiter polls.
    Function,
    /// `GetFunctionConfiguration`, which is what a documented create-then-poll loop reads.
    Configuration,
}

/// One shape of .zip-package function the rule covers.
struct Row {
    case: &'static str,
    runtime: &'static str,
    architecture: &'static str,
    /// The bare names of the layer versions AWS publishes that the function mounts.
    layers: &'static [&'static str],
    /// How many bytes its deployment package carries.
    package: usize,
    /// Whether it also carries an environment, tags and a `Timeout`/`MemorySize` of its own.
    configured: bool,
    first: First,
}

/// Every shape of function the rule covers.
const ROWS: &[Row] = &[
    Row {
        case: "a bare zip read through the configuration first",
        runtime: "python3.13",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[],
        package: 64,
        configured: false,
        first: First::Configuration,
    },
    Row {
        case: "a configured relay on the cloud extensions runtime layer",
        runtime: "python3.13",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[CLOUD_EXTENSIONS_RUNTIME_LAYER],
        package: 1024,
        configured: true,
        first: First::Configuration,
    },
    Row {
        case: "the same relay read through GetFunction first",
        runtime: "python3.13",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[CLOUD_EXTENSIONS_RUNTIME_LAYER],
        package: 1024,
        configured: true,
        first: First::Function,
    },
    Row {
        case: "the arm64 build of the runtime layer",
        runtime: "python3.12",
        architecture: ARM64_ARCHITECTURE,
        layers: &[CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER],
        package: 64,
        configured: true,
        first: First::Function,
    },
    Row {
        case: "a node runtime with a larger package",
        runtime: "nodejs20.x",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[],
        package: 65_536,
        configured: false,
        first: First::Configuration,
    },
];

impl Row {
    /// The `CreateFunction` body for the function `name` of this row.
    fn body(&self, name: &str) -> Value {
        let mut body = json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": self.runtime,
            "Handler": "relay.handler",
            "Architectures": [self.architecture],
            "Code": { "ZipFile": zip_file(&package_bytes(self.package)) },
        });
        if !self.layers.is_empty() {
            body["Layers"] = Value::Array(
                self.layers
                    .iter()
                    .map(|layer| Value::String(published_layer_arn(layer)))
                    .collect(),
            );
        }
        if self.configured {
            body["Timeout"] = json!(120);
            body["MemorySize"] = json!(256);
            body["Environment"] = json!({ "Variables": { "RELAY_PROFILE": "probe" } });
            body["Tags"] = json!({ "suite": "state-across-readers" });
        }
        body
    }
}

/// The ARN of the version AWS publishes of the layer `name`, read out of this crate's own
/// catalog of published layers rather than spelled here.
fn published_layer_arn(name: &str) -> String {
    let published = published_layer(name)
        .unwrap_or_else(|| panic!("expected {name:?} to be a layer this endpoint publishes"));
    published.version_arn(REGION)
}

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// `GetFunctionConfiguration` on a function's unpublished configuration.
async fn read_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// `GetFunction` on the same function, whose `Configuration` member carries the very same
/// `FunctionConfiguration` shape.
async fn read_function(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await
}

/// The three lifecycle members of a `FunctionConfiguration` document, as one tuple.
fn lifecycle_of(configuration: &Value) -> (Option<String>, Option<String>, Option<String>) {
    let member = |name: &str| {
        configuration
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    (
        member("State"),
        member("StateReason"),
        member("StateReasonCode"),
    )
}

/// What `GetFunctionConfiguration` reported.
fn configuration_lifecycle(answer: &Answer) -> (Option<String>, Option<String>, Option<String>) {
    lifecycle_of(&answer.json())
}

/// What `GetFunction` reported, which is the same shape nested under `Configuration`.
fn function_lifecycle(answer: &Answer) -> (Option<String>, Option<String>, Option<String>) {
    lifecycle_of(&answer.json()["Configuration"])
}

/// What a function being provisioned reports.
fn provisioning() -> (Option<String>, Option<String>, Option<String>) {
    (
        Some(STATE_PENDING.to_string()),
        Some(REASON_CREATING.to_string()),
        Some(REASON_CODE_CREATING.to_string()),
    )
}

/// What a function whose provisioning is over reports: the settled state and no reason.
fn settled() -> (Option<String>, Option<String>, Option<String>) {
    (Some(STATE_ACTIVE.to_string()), None, None)
}

/// Move the stored due instant of the function `name` by [`SHIFT`], forward when `ahead` and
/// back otherwise: the window is held open, or its close made due, without waiting for either.
fn move_activation(engine: &Arc<engine::InMemoryEngine>, name: &str, ahead: bool) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let function = store
        .functions
        .get_mut(name)
        .unwrap_or_else(|| panic!("expected the store to hold the function {name:?}"));
    let now = SystemTime::now();
    function.active_due = if ahead { now + SHIFT } else { now - SHIFT };
}

/// Create the function `name` for `row`, which must be accepted.
async fn given_created(router: &MultiServiceRouter, row: &Row, name: &str) -> Answer {
    let created = create_function(router, &row.body(name)).await;
    assert_eq!(
        created.status,
        201,
        "case {:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        row.case,
        created.status,
        text(&created)
    );
    created
}

/// RULE: both reads report the same lifecycle for the same function at the same instant —
/// inside the provisioning window and once its close is due — and whichever read a client makes
/// FIRST, the other agrees with it, because the state is the stored record's and the move out
/// of `Pending` is the clock's.
#[tokio::test]
async fn both_reads_report_one_state_for_one_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("state-across-readers-{index}");
        given_created(&router, row, &name).await;

        // Inside the window, held open by the stored instant: both reads report the function
        // being provisioned, in the same words.
        move_activation(&engine, &name, true);
        let (open_first, open_second) = match row.first {
            First::Configuration => (
                configuration_lifecycle(&read_configuration(&router, &name).await),
                function_lifecycle(&read_function(&router, &name).await),
            ),
            First::Function => (
                function_lifecycle(&read_function(&router, &name).await),
                configuration_lifecycle(&read_configuration(&router, &name).await),
            ),
        };
        assert_eq!(
            open_first,
            provisioning(),
            "case {case:?}: the {:?} read inside the window must report the function being \
             provisioned, got {open_first:?}",
            row.first
        );
        assert_eq!(
            open_second, open_first,
            "case {case:?}: both reads must report one lifecycle inside the window, got \
             {open_second:?} beside {open_first:?}"
        );

        // The close falls due, and the read the client is ALREADY making reports it: the other
        // read is not what moves the function on, and never ran before this one.
        move_activation(&engine, &name, false);
        let (settled_first, settled_second) = match row.first {
            First::Configuration => (
                configuration_lifecycle(&read_configuration(&router, &name).await),
                function_lifecycle(&read_function(&router, &name).await),
            ),
            First::Function => (
                function_lifecycle(&read_function(&router, &name).await),
                configuration_lifecycle(&read_configuration(&router, &name).await),
            ),
        };
        assert_eq!(
            settled_first,
            settled(),
            "case {case:?}: the {:?} read must report a settled function as soon as the close \
             is due, got {settled_first:?}",
            row.first
        );
        assert_eq!(
            settled_second, settled_first,
            "case {case:?}: both reads must report one lifecycle once the close is due, got \
             {settled_second:?} beside {settled_first:?}"
        );
    }
}

/// RULE: a function NOTHING has ever read through `GetFunction` settles just the same — the
/// move out of `Pending` is owed by the clock, so a client that only ever polls
/// `GetFunctionConfiguration` is answered the settled state, and a `GetFunction` read made
/// afterwards reports what that client was already told.
#[tokio::test]
async fn a_function_only_ever_read_through_its_configuration_settles() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("configuration-only-reader-{index}");
        let created = given_created(&router, row, &name).await;
        assert_eq!(
            configuration_lifecycle(&created),
            provisioning(),
            "case {case:?}: expected the create to answer a function being provisioned, got {}",
            text(&created)
        );

        // Reads inside the window, all of them of the configuration alone.
        move_activation(&engine, &name, true);
        for read_number in 1..=3 {
            let read = read_configuration(&router, &name).await;
            assert_eq!(
                configuration_lifecycle(&read),
                provisioning(),
                "case {case:?}: read {read_number} inside the window must report the function \
                 being provisioned, got {}",
                text(&read)
            );
        }

        // ... and the very next one, once the close is due, reports the settled function.
        move_activation(&engine, &name, false);
        let settled_read = read_configuration(&router, &name).await;
        assert_eq!(
            configuration_lifecycle(&settled_read),
            settled(),
            "case {case:?}: expected the configuration read to report a settled function, got {}",
            text(&settled_read)
        );
        let through_get_function = read_function(&router, &name).await;
        assert_eq!(
            function_lifecycle(&through_get_function),
            settled(),
            "case {case:?}: expected GetFunction to agree with what the client was already \
             told, got {}",
            text(&through_get_function)
        );
    }
}
