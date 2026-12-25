// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `schemaType` a dataset READ projects.
//!
//! The rule under test: `schemaType` is the schema the EXAMPLES a read is reporting are
//! under — every example of a dataset is validated against it before it is stored — so a
//! read of a version that holds examples carries the schema type the create declared, and a
//! read of a version that holds none carries no `schemaType` at all. The member is optional
//! on the response (`smithy_query operation=GetDataset`), so its absence is a modelled
//! answer rather than a missing value, and the question is asked of the version the request
//! RESOLVED to: the DRAFT working copy, or one published version.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what a create or a mutation writes is what the next read reports.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The region the tests sign for.
const REGION: &str = "us-west-2";

/// How long a poll waits for a transition the clock owes before giving up. Generous: it
/// bounds a transition the emulator makes in seconds, so a loaded host still passes.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks. Short enough that the loop is cheap, and never
/// asserted on: every test waits for the CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses a dataset leaves on its own (`smithy_query shape=DatasetStatus`).
const TRANSIENT_STATUSES: [&str; 3] = ["CREATING", "UPDATING", "DELETING"];

/// `DatasetSchemaType`'s WHOLE value set, from `smithy_query shape=DatasetSchemaType`: the
/// rule holds for every schema a dataset can declare, not for the one a report cited.
const SCHEMA_TYPES: [&str; 3] = [
    "AGENTCORE_EVALUATION_PREDEFINED_V1",
    "AGENTCORE_EVALUATION_SIMULATED_V1",
    "THIRD_PARTY_EVALUATION_V1",
];

/// This emulator: the control plane over one shared engine, which an inline dataset source
/// needs nothing beside.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator, so the suite exercises routing and the
        // handlers rather than this process's SigV4 keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// One `restJson1` request to the control plane, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261029/{REGION}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization)
            .header("host", "bedrock-agentcore-control.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    /// `CreateDataset`: `POST /datasets`.
    async fn create_dataset(&self, body: &Value) -> Answer {
        self.call("POST", "/datasets", Some(body)).await
    }

    /// `GetDataset`: `GET /datasets/{datasetId}`, optionally naming one version.
    async fn get_dataset(&self, dataset_id: &str, version: Option<&str>) -> Answer {
        let uri = match version {
            None => format!("/datasets/{dataset_id}"),
            Some(version) => format!("/datasets/{dataset_id}?datasetVersion={version}"),
        };
        self.call("GET", &uri, None).await
    }

    /// `CreateDatasetVersion`: `POST /datasets/{datasetId}/versions`.
    async fn publish_version(&self, dataset_id: &str) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/versions"),
            Some(&json!({})),
        )
        .await
    }

    /// `ListDatasetExamples`: `POST /datasets/{datasetId}/examples/list`.
    async fn list_examples(&self, dataset_id: &str) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/list"),
            Some(&json!({})),
        )
        .await
    }

    /// `DeleteDatasetExamples`: `POST /datasets/{datasetId}/examples/delete`.
    async fn delete_examples(&self, dataset_id: &str, example_ids: &[String]) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/delete"),
            Some(&json!({"exampleIds": example_ids})),
        )
        .await
    }

    /// Create the dataset `body` describes and wait for the clock to settle it, answering
    /// its `datasetId`.
    async fn settled_dataset(&self, case: &str, body: &Value) -> String {
        let created = self.create_dataset(body).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateDataset, got {} and body {}",
            created.status, created.body
        );
        let dataset_id = created.text("datasetId");
        self.poll_until_settled(case, &dataset_id).await;
        dataset_id
    }

    /// Look at the dataset until it reports a status the clock has SETTLED it in, and
    /// answer that read. Waits for the CONDITION: it polls until the status holds or
    /// [`POLL_DEADLINE`] passes, so it never depends on how fast the host runs.
    async fn poll_until_settled(&self, case: &str, dataset_id: &str) -> Answer {
        let started = Instant::now();
        loop {
            let read = self.get_dataset(dataset_id, None).await;
            if !TRANSIENT_STATUSES.contains(&read.text("status").as_str()) {
                return read;
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: dataset {dataset_id} never settled, last read was status {:?} \
                 and body {}",
                read.text("status"),
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// One answer from the emulator: its status and its JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self { status, body }
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The member as the body carries it, so an OMITTED optional member is told apart from
    /// one carrying a value.
    fn member(&self, member: &str) -> Value {
        self.body.get(member).cloned().unwrap_or(Value::Null)
    }

    /// The `exampleId` of every example a listing page reports, in page order.
    fn listed_example_ids(&self) -> Vec<String> {
        self.body
            .get("examples")
            .and_then(Value::as_array)
            .map(|examples| {
                examples
                    .iter()
                    .filter_map(|example| {
                        example.get("exampleId").and_then(Value::as_str).map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A `source` carrying `count` inline examples, each carrying every field the AgentCore and
/// third-party evaluation schemas require of one
/// (`crate::state::required_example_fields`: `scenario_id`, `turns`, `input`), so one
/// source serves every schema type in [`SCHEMA_TYPES`].
fn inline_source(count: usize) -> Value {
    let examples: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "scenario_id": format!("s{index}"),
                "turns": [{"user": format!("turn {index}")}],
                "input": format!("input {index}"),
            })
        })
        .collect();
    json!({"inlineExamples": {"examples": examples}})
}

/// One dataset a read is taken of: what it was created with, and the `schemaType` the read
/// of its working copy owes.
struct ProjectionRow {
    case: &'static str,
    name: &'static str,
    /// The `schemaType` the create declares, or none at all.
    schema_type: Option<&'static str>,
    /// How many examples its inline source yields into the working copy.
    examples: usize,
    /// The `schemaType` a read of the working copy reports, `Value::Null` for a read that
    /// reports no such member.
    reported: Value,
}

/// A read reports the schema type of the examples it is reporting: the declared one for a
/// version that holds examples, and none for a version that holds none.
///
/// The rows differ along what the rule generalises over: every value `DatasetSchemaType`
/// declares, a create that declares none at all, and how many examples the working copy
/// holds — none, one, and several.
#[tokio::test]
async fn a_read_reports_the_schema_type_of_the_examples_it_reports() {
    let emulator = Emulator::new();

    let mut rows: Vec<ProjectionRow> = vec![
        ProjectionRow {
            case: "a schema type and no example at all",
            name: "empty_predefined_set",
            schema_type: Some(SCHEMA_TYPES[0]),
            examples: 0,
            reported: Value::Null,
        },
        ProjectionRow {
            case: "examples and no schema type",
            name: "schemaless_set",
            schema_type: None,
            examples: 2,
            reported: Value::Null,
        },
        ProjectionRow {
            case: "neither a schema type nor an example",
            name: "bare_set",
            schema_type: None,
            examples: 0,
            reported: Value::Null,
        },
    ];
    // Every schema type the model declares, on a working copy that holds examples: the one
    // the create declared is what the read reports, whichever schema it is.
    for (index, schema_type) in SCHEMA_TYPES.iter().enumerate() {
        rows.push(ProjectionRow {
            case: "a schema type and the examples it describes",
            name: match index {
                0 => "filled_predefined_set",
                1 => "filled_simulated_set",
                _ => "filled_third_party_set",
            },
            schema_type: Some(schema_type),
            // One example, then several: a single example is enough to make the schema the
            // content is under reportable.
            examples: index + 1,
            reported: json!(schema_type),
        });
    }

    // Every row's dataset is created first, so the spans the clock owes them run side by
    // side rather than one row at a time.
    let mut datasets: Vec<(&ProjectionRow, String)> = Vec::new();
    for row in &rows {
        let mut body = json!({"datasetName": row.name});
        if let Some(schema_type) = row.schema_type {
            body["schemaType"] = json!(schema_type);
        }
        if row.examples > 0 {
            body["source"] = inline_source(row.examples);
        }
        let created = emulator.create_dataset(&body).await;
        assert_eq!(
            created.status, 202,
            "case {:?}: expected HTTP 202 from CreateDataset, got {} and body {}",
            row.case, created.status, created.body
        );
        datasets.push((row, created.text("datasetId")));
    }

    for (row, dataset_id) in &datasets {
        let case = row.case;
        let read = emulator.poll_until_settled(case, dataset_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetDataset, got {} and body {}",
            read.status, read.body
        );
        assert_eq!(
            read.member("schemaType"),
            row.reported,
            "case {case:?}: expected schemaType {}, got {} and body {}",
            row.reported,
            read.member("schemaType"),
            read.body
        );
        // The counts the read reports are what the rule is read against, so the row's own
        // example count is asserted beside it.
        assert_eq!(
            read.member("exampleCount"),
            json!(row.examples),
            "case {case:?}: expected exampleCount {}, got {} and body {}",
            row.examples,
            read.member("exampleCount"),
            read.body
        );
    }
}

/// The question is asked of the version the read RESOLVED to: a published version that
/// froze examples keeps reporting their schema type after the working copy has lost every
/// example of its own, and a version published from an empty working copy reports none.
#[tokio::test]
async fn each_version_reports_the_schema_type_of_its_own_examples() {
    let emulator = Emulator::new();
    let case = "a published version outliving the draft's examples";

    let dataset_id = emulator
        .settled_dataset(
            case,
            &json!({
                "datasetName": "frozen_schema_set",
                "schemaType": SCHEMA_TYPES[1],
                "source": inline_source(2),
            }),
        )
        .await;

    // Version 1 freezes the two examples the working copy holds.
    let published = emulator.publish_version(&dataset_id).await;
    assert_eq!(
        published.status, 202,
        "case {case:?}: expected HTTP 202 from CreateDatasetVersion, got {} and body {}",
        published.status, published.body
    );
    emulator.poll_until_settled(case, &dataset_id).await;

    // Every example leaves the working copy, which touches no published version.
    let listed = emulator.list_examples(&dataset_id).await;
    let example_ids = listed.listed_example_ids();
    assert_eq!(
        example_ids.len(),
        2,
        "case {case:?}: expected the two examples the create stored, got {example_ids:?} and \
         body {}",
        listed.body
    );
    let emptied = emulator.delete_examples(&dataset_id, &example_ids).await;
    assert_eq!(
        emptied.status, 202,
        "case {case:?}: expected HTTP 202 from DeleteDatasetExamples, got {} and body {}",
        emptied.status, emptied.body
    );
    emulator.poll_until_settled(case, &dataset_id).await;

    let draft = emulator.get_dataset(&dataset_id, Some("DRAFT")).await;
    assert_eq!(
        (draft.member("exampleCount"), draft.member("schemaType")),
        (json!(0), Value::Null),
        "case {case:?}: a working copy holding no example reports no schemaType, got body {}",
        draft.body
    );

    let snapshot = emulator.get_dataset(&dataset_id, Some("1")).await;
    assert_eq!(
        (
            snapshot.member("exampleCount"),
            snapshot.member("schemaType")
        ),
        (json!(2), json!(SCHEMA_TYPES[1])),
        "case {case:?}: the published version reports the schema of the examples it froze, \
         got body {}",
        snapshot.body
    );

    // A version published from the EMPTIED working copy freezes no example, so a read of
    // it reports no schema type either — the same rule, read off a different version.
    let case = "a version published from an empty working copy";
    let second = emulator.publish_version(&dataset_id).await;
    assert_eq!(
        second.text("datasetVersion"),
        "2",
        "case {case:?}: expected the next version number, got {:?} and body {}",
        second.text("datasetVersion"),
        second.body
    );
    emulator.poll_until_settled(case, &dataset_id).await;
    let empty_snapshot = emulator.get_dataset(&dataset_id, Some("2")).await;
    assert_eq!(
        (
            empty_snapshot.member("exampleCount"),
            empty_snapshot.member("schemaType")
        ),
        (json!(0), Value::Null),
        "case {case:?}: a version holding no example reports no schemaType, got body {}",
        empty_snapshot.body
    );
}
