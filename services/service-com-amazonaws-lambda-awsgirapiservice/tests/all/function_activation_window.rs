// SPDX-License-Identifier: CC0-1.0

//! The PROVISIONING WINDOW a created function reports `State` `Pending` for, and what closes
//! it.
//!
//! RULE: creating a function opens ONE provisioning window whose close is owed by the CLOCK
//! and by nothing else, and that window is the same for every .zip-package function whose
//! package Lambda already holds and whose layer versions all resolve — "When you create a
//! function, Lambda provisions an instance of the function and its supporting resources. If
//! your function connects to a VPC, this process can take a minute or so. During this time,
//! you can't invoke or modify the function. The State, StateReason, and StateReasonCode fields
//! in the response from GetFunctionConfiguration indicate when the function is ready to
//! invoke" (`smithy_query(query="operation", operation="CreateFunction")`). So the create
//! answers `Pending` naming the creation as the reason, every read inside the window answers
//! that same thing however often it is made, and once the close has fallen due every read
//! answers `Active` with no reason at all and the `LastUpdateStatus` that "is first set to
//! Successful after function creation completes" — whatever the request carried. Neither the
//! layer versions a function mounts (the runtime layers AWS itself publishes included), nor its
//! runtime, nor its architecture, nor the size of its package, nor its environment holds a
//! function in `Pending`, and no number of reads is needed to move it on.
//!
//! The rows differ along what the rule generalises over: how many layer versions the function
//! mounts and which (none, the Cloud Extensions runtime layer AWS publishes, that layer beside
//! the Parameters and Secrets extension's, the 64-bit Arm build of it), the instruction set
//! architecture, the runtime (a Python one and a Node one), the size of the deployment package
//! and whether the function carries an environment and a non-default `Timeout`/`MemorySize`.
//!
//! Nothing here sleeps and nothing here is timed: the settle is waited for by looking at the
//! CONDITION again until it holds, and the half that asserts the window is still OPEN moves
//! the stored due instant instead of racing the clock — a read inside a window held open by
//! that instant can never be a read that arrived late.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    published_layer, ComAmazonawsLambdaAwsgirapiserviceState, ARM64_ARCHITECTURE,
    CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER, CLOUD_EXTENSIONS_RUNTIME_LAYER, DEFAULT_ARCHITECTURE,
    PARAMETERS_AND_SECRETS_EXTENSION_LAYER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, zip_file, Answer, REGION, ROLE,
};

/// Where `CreateFunction` and the configuration read are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The `State` values of the window's two ends, from the model's `State` enum
/// (`smithy_query(query="shape", shape="State")`: `Pending | Active | Inactive | Failed |
/// Deactivating | Deactivated | ActiveNonInvocable | Deleting`).
const STATE_PENDING: &str = "Pending";
/// See [`STATE_PENDING`].
const STATE_ACTIVE: &str = "Active";

/// The `StateReasonCode` a function carries while it is being provisioned, from the model's
/// `StateReasonCode` enum, and the sentence beside it.
const REASON_CODE_CREATING: &str = "Creating";
/// See [`REASON_CODE_CREATING`].
const REASON_CREATING: &str = "The function is being created.";

/// The `LastUpdateStatus` creation completing sets: "This is first set to Successful after
/// function creation completes" (`smithy_query(query="doc", shape="FunctionConfiguration",
/// member="LastUpdateStatus")`).
const LAST_UPDATE_SUCCESSFUL: &str = "Successful";

/// How long this suite looks for the settle again, and how long the looking goes on. Generous
/// on purpose: what is waited for is the CONDITION — the state the clock owes, re-read until it
/// holds — so a loaded host only takes more turns of the loop.
const LOOK: Duration = Duration::from_millis(20);
/// See [`LOOK`].
const SETTLED_BY: Duration = Duration::from_secs(60);

/// How far into the future a function's stored due instant is moved to hold its provisioning
/// window OPEN for the reads that must find it open, and how far into the past it is moved to
/// make the close due. Both are far outside any span this suite's own calls take, so neither
/// half depends on how fast the host runs.
const HELD_OPEN: Duration = Duration::from_secs(3600);

/// One shape of .zip-package function the rule covers.
struct Row {
    /// What the failure messages name this row by, and the function name it creates.
    case: &'static str,
    /// The `Runtime` the function is created with.
    runtime: &'static str,
    /// The `Architectures` it declares.
    architecture: &'static str,
    /// The bare names of the layer versions AWS publishes that it mounts, resolved to this
    /// endpoint's own ARNs below — a layer version ARN is what the member takes.
    layers: &'static [&'static str],
    /// How many bytes its deployment package carries.
    package: usize,
    /// Whether it also states an environment, a `Timeout` and a `MemorySize` of its own.
    configured: bool,
}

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
        }
        body
    }
}

/// The ARN of the version AWS publishes of the layer `name`, as a function's `Layers` takes it:
/// read out of this crate's own catalog of published layers rather than spelled here, so the
/// suite mounts the very version the endpoint serves.
fn published_layer_arn(name: &str) -> String {
    let published = published_layer(name)
        .unwrap_or_else(|| panic!("expected {name:?} to be a layer this endpoint publishes"));
    published.version_arn(REGION)
}

/// Every shape of function the rule covers.
const ROWS: &[Row] = &[
    Row {
        case: "a bare zip with no layer",
        runtime: "python3.13",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[],
        package: 64,
        configured: false,
    },
    Row {
        case: "the cloud extensions runtime layer on a configured relay",
        runtime: "python3.13",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[CLOUD_EXTENSIONS_RUNTIME_LAYER],
        package: 1024,
        configured: true,
    },
    Row {
        case: "two published layers at once",
        runtime: "python3.12",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[
            CLOUD_EXTENSIONS_RUNTIME_LAYER,
            PARAMETERS_AND_SECRETS_EXTENSION_LAYER,
        ],
        package: 4096,
        configured: false,
    },
    Row {
        case: "the arm64 build of the runtime layer",
        runtime: "python3.13",
        architecture: ARM64_ARCHITECTURE,
        layers: &[CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER],
        package: 64,
        configured: true,
    },
    Row {
        case: "a node runtime with a larger package",
        runtime: "nodejs20.x",
        architecture: DEFAULT_ARCHITECTURE,
        layers: &[],
        package: 65_536,
        configured: false,
    },
];

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// `GetFunctionConfiguration` on a function's unpublished configuration — the read the model
/// points a client at for these three members.
async fn read_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// The three members the window is reported through, as one tuple.
fn lifecycle(answer: &Answer) -> (Option<String>, Option<String>, Option<String>) {
    (
        answer.string("State"),
        answer.string("StateReason"),
        answer.string("StateReasonCode"),
    )
}

/// What a function being provisioned reports.
fn provisioning() -> (Option<String>, Option<String>, Option<String>) {
    (
        Some(STATE_PENDING.to_string()),
        Some(REASON_CREATING.to_string()),
        Some(REASON_CODE_CREATING.to_string()),
    )
}

/// What a function whose provisioning is over reports: the settled state and NO reason, because
/// there is no longer anything in flight to report.
fn settled() -> (Option<String>, Option<String>, Option<String>) {
    (Some(STATE_ACTIVE.to_string()), None, None)
}

/// Create the function `name` for `row`, which must be accepted, and answer what the create
/// reported.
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

/// Move the stored due instant of the function `name` by `shift`, forward when `ahead` and back
/// otherwise: the window is held open, or its close is made due, without waiting for either.
fn move_activation(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    shift: Duration,
    ahead: bool,
) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let function = store
        .functions
        .get_mut(name)
        .unwrap_or_else(|| panic!("expected the store to hold the function {name:?}"));
    let now = SystemTime::now();
    function.active_due = if ahead { now + shift } else { now - shift };
}

/// RULE: a .zip-package function whose package and layer versions Lambda already holds settles
/// out of `Pending` into `Active` ON ITS OWN, for every shape of such a function — so a client
/// that creates one and reads its configuration until it is ready to invoke is answered
/// `Active` with no reason beside it and the status creation completing sets.
#[tokio::test]
async fn every_zip_package_function_settles_out_of_pending_on_its_own() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("activation-window-settles-{index}");
        let created = given_created(&router, row, &name).await;
        // The create's own answer states the window is open, with the creation as its reason.
        assert_eq!(
            lifecycle(&created),
            provisioning(),
            "case {:?}: expected the create to answer a function being provisioned, got {}",
            row.case,
            text(&created)
        );
        assert_eq!(
            created.string("LastUpdateStatus"),
            None,
            "case {:?}: expected no LastUpdateStatus while the function is being created, got {}",
            row.case,
            text(&created)
        );

        // ... and the close comes on its own: the condition is looked for again until it holds,
        // with nothing of this suite driving it.
        let deadline = Instant::now() + SETTLED_BY;
        let mut read = read_configuration(&router, &name).await;
        while read.string("State").as_deref() != Some(STATE_ACTIVE) {
            assert_eq!(
                lifecycle(&read),
                provisioning(),
                "case {:?}: expected a function inside its provisioning window to report being \
                 provisioned, got {}",
                row.case,
                text(&read)
            );
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the function to settle out of {STATE_PENDING}, got {}",
                row.case,
                text(&read)
            );
            tokio::time::sleep(LOOK).await;
            read = read_configuration(&router, &name).await;
        }
        assert_eq!(
            read.status,
            200,
            "case {:?}: expected 200 from the settled read, got {} {}",
            row.case,
            read.status,
            text(&read)
        );
        assert_eq!(
            lifecycle(&read),
            settled(),
            "case {:?}: expected a settled function to report no reason at all, got {}",
            row.case,
            text(&read)
        );
        assert_eq!(
            read.string("LastUpdateStatus").as_deref(),
            Some(LAST_UPDATE_SUCCESSFUL),
            "case {:?}: expected the status creation completing sets, got {}",
            row.case,
            text(&read)
        );

        // And it STAYS settled: the window closed once, not once per read.
        let again = read_configuration(&router, &name).await;
        assert_eq!(
            lifecycle(&again),
            settled(),
            "case {:?}: expected the settled function to stay settled, got {}",
            row.case,
            text(&again)
        );
    }
}

/// RULE: the window is closed by the CLOCK and by no read — a function whose close is not due
/// reports being provisioned however often it is read, and the same function reports `Active`
/// as soon as that instant has passed, with no call of any kind in between.
#[tokio::test]
async fn the_provisioning_window_is_closed_by_the_clock_and_by_no_read() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("activation-window-clock-{index}");
        given_created(&router, row, &name).await;

        // The window is held open by the stored instant, so these reads are inside it whatever
        // the host was doing while they were made.
        move_activation(&engine, &name, HELD_OPEN, true);
        for read_number in 1..=3 {
            let read = read_configuration(&router, &name).await;
            assert_eq!(
                lifecycle(&read),
                provisioning(),
                "case {:?}: read {read_number} inside the window must report the function being \
                 provisioned, got {}",
                row.case,
                text(&read)
            );
        }

        // The close falls due, and the very next read reports it — no second read, and nothing
        // else asked of the service, is needed to move the function on.
        move_activation(&engine, &name, HELD_OPEN, false);
        let read = read_configuration(&router, &name).await;
        assert_eq!(
            lifecycle(&read),
            settled(),
            "case {:?}: expected the read after the close fell due to report a settled \
             function, got {}",
            row.case,
            text(&read)
        );
        assert_eq!(
            read.string("LastUpdateStatus").as_deref(),
            Some(LAST_UPDATE_SUCCESSFUL),
            "case {:?}: expected the status creation completing sets, got {}",
            row.case,
            text(&read)
        );
    }
}
