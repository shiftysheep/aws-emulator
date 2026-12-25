// SPDX-License-Identifier: CC0-1.0

//! The IN-PLACE example update driven by a GENERATED CLIENT of this service, over the
//! input surface that client builds for it.
//!
//! RULE: `UpdateDatasetExamples` takes the dataset it names in its URI and the `examples`
//! batch in its body — `datasetId` and `examples` are its required members and
//! `clientToken` its only other one (`smithy_query operation=UpdateDatasetExamples`) — so
//! a client that sends exactly those is SERVED: the batch is one commit, every id resolved
//! against the DRAFT working copy before anything is written, so a batch naming an id the
//! draft does not hold is refused whole with the modelled `ResourceNotFoundException` and
//! the working copy exactly as it was, and the same batch without that id is answered with
//! an `updatedCount` of the examples it carried.
//!
//! The wire suite `dataset_example_updates.rs` drives the same rule by hand-written request
//! lines; this one drives it through a real AWS SDK client of this service over the
//! emulator's own in-process front door, so the request the operation is asked with is the
//! one a client builds from the modelled input — a batch update a client cannot express, or
//! whose answer it cannot read, is exactly the defect this covers.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_sdk_bedrockagentcorecontrol::error::ProvideErrorMetadata;
use aws_sdk_bedrockagentcorecontrol::types::{DataSourceType, DatasetSchemaType, InlineExamplesSource};
use aws_sdk_bedrockagentcorecontrol::Client;
use aws_smithy_types::Document;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The region the client signs for.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before giving up. Generous: it bounds
/// a transition the emulator makes in seconds, so a loaded host still passes.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks. Never asserted on: the test waits for the
/// CONDITION, not for a time to pass.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses a dataset leaves on its own, in which "all writes are blocked"
/// (`smithy_query shape=DatasetStatus`).
const TRANSIENT_STATUSES: [&str; 2] = ["CREATING", "UPDATING"];

/// The working copy every in-place update is applied to (`smithy_query
/// shape=DatasetVersion`).
const DRAFT: &str = "DRAFT";

/// The member a listing carries an example's own id under, and the member an element of an
/// update names the example it is about by (`smithy_query doc
/// shape=UpdateDatasetExamplesRequest member=examples`).
const EXAMPLE_ID: &str = "exampleId";

/// The field the AgentCore evaluation schemas key an example by (`smithy_query
/// shape=DatasetSchemaType`).
const SCENARIO_ID: &str = "scenario_id";

/// A client of this service, pointed at the emulator in process.
fn client() -> Client {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));

    let config = aws_sdk_bedrockagentcorecontrol::Config::builder()
        .behavior_version(aws_sdk_bedrockagentcorecontrol::config::BehaviorVersion::latest())
        .region(aws_sdk_bedrockagentcorecontrol::config::Region::new(
            REGION.to_string(),
        ))
        .endpoint_url(format!(
            "https://bedrock-agentcore-control.{REGION}.amazonaws.com"
        ))
        .http_client(EmbeddedEmulator::from_router(router.clone()).http_client())
        .credentials_provider(
            EmbeddedEmulator::from_router(router.clone()).aws_credentials_provider(),
        )
        .retry_config(aws_sdk_bedrockagentcorecontrol::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_bedrockagentcorecontrol::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_bedrockagentcorecontrol::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            aws_sdk_bedrockagentcorecontrol::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Client::from_conf(config)
}

/// A JSON object as a free-form example document (`DatasetExampleList`'s member is a
/// document shape).
fn object(entries: Vec<(&str, Document)>) -> Document {
    let members: HashMap<String, Document> = entries
        .into_iter()
        .map(|(member, value)| (member.to_string(), value))
        .collect();
    Document::Object(members)
}

/// The turns written for one scenario, one `input` each.
fn turns(inputs: &[&str]) -> Document {
    Document::Array(
        inputs
            .iter()
            .map(|input| object(vec![("input", Document::String((*input).to_string()))]))
            .collect(),
    )
}

/// An example as a SOURCE carries it: the scenario it is, and its turns.
fn scenario(scenario_id: &str, inputs: &[&str]) -> Document {
    object(vec![
        (SCENARIO_ID, Document::String(scenario_id.to_string())),
        ("turns", turns(inputs)),
    ])
}

/// The same example as an UPDATE carries it: the id it names the stored example by, plus
/// the replacement fields.
fn replacement(example_id: &str, inputs: &[&str]) -> Document {
    object(vec![
        (EXAMPLE_ID, Document::String(example_id.to_string())),
        (SCENARIO_ID, Document::String(example_id.to_string())),
        ("turns", turns(inputs)),
    ])
}

/// One member of a document, when it is an object carrying it.
fn member<'a>(document: &'a Document, name: &str) -> Option<&'a Document> {
    match document {
        Document::Object(members) => members.get(name),
        _ => None,
    }
}

/// The string a document's member carries, for the ids and turn inputs the rows read back.
fn text(document: &Document, name: &str) -> String {
    match member(document, name) {
        Some(Document::String(value)) => value.clone(),
        _ => String::new(),
    }
}

/// One dataset the suite drives, created with the examples the rows then rewrite.
struct Dataset {
    client: Client,
    dataset_id: String,
}

impl Dataset {
    /// `CreateDataset` holding `examples` inline, which is the state every row starts from.
    async fn create(client: &Client, case: &str, name: &str, examples: Vec<Document>) -> Self {
        let created = client
            .create_dataset()
            .dataset_name(name)
            .schema_type(DatasetSchemaType::from(
                "AGENTCORE_EVALUATION_SIMULATED_V1",
            ))
            .source(DataSourceType::InlineExamples(
                InlineExamplesSource::builder()
                    .set_examples(Some(examples))
                    .build()
                    .expect("the inline source carries its examples"),
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the create is served, got {error:?}"));
        Self {
            client: client.clone(),
            dataset_id: created.dataset_id().to_string(),
        }
    }

    /// Look at the dataset until the clock has SETTLED it, and answer the read. Waits for
    /// the CONDITION rather than for a time to pass.
    async fn poll_until_settled(&self, case: &str) -> (String, i64) {
        let started = Instant::now();
        loop {
            let read = self
                .client
                .get_dataset()
                .dataset_id(&self.dataset_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the dataset read is served, got {error:?}")
                });
            let status = read.status().as_str().to_string();
            if !TRANSIENT_STATUSES.contains(&status.as_str()) {
                return (status, read.example_count());
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: dataset {} never settled, last status was {status:?}",
                self.dataset_id
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The examples the DRAFT working copy holds, in the order it reports them.
    async fn draft_examples(&self, case: &str) -> Vec<Document> {
        self.client
            .list_dataset_examples()
            .dataset_id(&self.dataset_id)
            .dataset_version(DRAFT)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the example listing is served, got {error:?}")
            })
            .examples()
            .to_vec()
    }

    /// The `(exampleId, turn inputs)` of every example of the working copy, which is what a
    /// refused batch must leave untouched.
    async fn draft_turns(&self, case: &str) -> Vec<(String, Vec<String>)> {
        self.draft_examples(case)
            .await
            .iter()
            .map(|example| {
                let inputs = match member(example, "turns") {
                    Some(Document::Array(turns)) => {
                        turns.iter().map(|turn| text(turn, "input")).collect()
                    }
                    _ => Vec::new(),
                };
                (text(example, EXAMPLE_ID), inputs)
            })
            .collect()
    }
}

/// One mixed batch: a batch whose unknown ids make the whole call a refusal, and the
/// corrected batch that follows it.
struct Row {
    case: &'static str,
    /// Must be a `DatasetName` (`^[a-zA-Z][a-zA-Z0-9_]{0,47}$`).
    name: &'static str,
    /// The scenarios the create ingests, which are the ids the draft then holds.
    held: Vec<&'static str>,
    /// The ids the refused batch names, in order — some of them unknown.
    batch: Vec<&'static str>,
    /// The ids of `batch` the draft does not hold, in the order the request carried them.
    unknown: Vec<&'static str>,
}

/// A batch naming an id the DRAFT does not hold is refused WHOLE, and the same batch
/// without that id is served — both over the input a generated client builds.
///
/// The rows differ along what the rule generalises over: how many examples the draft holds,
/// how large the batch is, where in it the unknown ids sit, and how many of them there are.
#[tokio::test]
async fn a_client_batch_naming_an_unheld_example_is_refused_whole_and_the_corrected_batch_is_served(
) {
    let client = client();

    let rows: [Row; 4] = [
        Row {
            case: "one held id and one the draft never held, the unknown one last",
            name: "client_update_tail",
            held: vec!["billing", "shipping"],
            batch: vec!["billing", "returns"],
            unknown: vec!["returns"],
        },
        Row {
            case: "the unknown id FIRST, before a held one",
            name: "client_update_head",
            held: vec!["billing", "shipping"],
            batch: vec!["returns", "shipping"],
            unknown: vec!["returns"],
        },
        Row {
            case: "two unknown ids around a held one, named in request order",
            name: "client_update_two_unknown",
            held: vec!["billing", "shipping", "refunds"],
            batch: vec!["returns", "billing", "warranty"],
            unknown: vec!["returns", "warranty"],
        },
        Row {
            case: "a single-example draft and a single-element batch naming another id",
            name: "client_update_single",
            held: vec!["billing"],
            batch: vec!["shipping"],
            unknown: vec!["shipping"],
        },
    ];

    // Every row's dataset is created first, so the span the clock owes each of them runs
    // beside the others rather than one row at a time.
    let mut datasets: Vec<Dataset> = Vec::new();
    for row in &rows {
        let examples = row
            .held
            .iter()
            .map(|scenario_id| scenario(scenario_id, &["the first wording"]))
            .collect();
        datasets.push(Dataset::create(&client, row.case, row.name, examples).await);
    }

    for (at, (row, dataset)) in rows.iter().zip(&datasets).enumerate() {
        let case = row.case;
        dataset.poll_until_settled(case).await;
        let before = dataset.draft_turns(case).await;

        // The mixed batch: refused whole, naming every id the caller has to correct.
        let mixed: Vec<Document> = row
            .batch
            .iter()
            .map(|example_id| replacement(example_id, &["the corrected wording"]))
            .collect();
        let refused = dataset
            .client
            .update_dataset_examples()
            .dataset_id(&dataset.dataset_id)
            .set_examples(Some(mixed))
            .send()
            .await
            .expect_err("a batch naming an example the draft does not hold is refused");
        let service_error = refused.into_service_error();
        assert!(
            service_error.is_resource_not_found_exception(),
            "case {case:?}: expected ResourceNotFoundException, got {service_error:?}"
        );
        let expected = format!(
            "The following example IDs were not found: {}",
            row.unknown.join(", ")
        );
        assert_eq!(
            service_error.message(),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal to state {expected:?}, got {:?}",
            service_error.message()
        );

        // Nothing of the refused batch was written: the working copy is what it was.
        let after = dataset.draft_turns(case).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused batch leaves the working copy byte for byte, expected \
             {before:?}, got {after:?}"
        );

        // The same batch with the unknown ids removed is served, and reports one update per
        // example it carried.
        let corrected_ids: Vec<&str> = row
            .batch
            .iter()
            .filter(|example_id| !row.unknown.contains(example_id))
            .copied()
            .collect();
        let corrected: Vec<Document> = corrected_ids
            .iter()
            .map(|example_id| replacement(example_id, &["the corrected wording"]))
            .collect();
        // `clientToken` is the operation's only other input member, so the corrected batch
        // carries one: a `ClientToken` (len 33..256, `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`).
        let client_token = format!("update-batch-token-{at}-0123456789abcdef");
        let served = dataset
            .client
            .update_dataset_examples()
            .dataset_id(&dataset.dataset_id)
            .set_examples(Some(corrected))
            .client_token(&client_token)
            .send()
            .await;
        if corrected_ids.is_empty() {
            // `examples` has a @length minimum of 1, so a batch of nothing is not a call a
            // client can make: the row whose every id was unknown stops here.
            assert!(
                served.is_err(),
                "case {case:?}: an empty batch is below the modelled minimum, got {served:?}"
            );
            continue;
        }
        let served = served
            .unwrap_or_else(|error| panic!("case {case:?}: the corrected batch is served, got {error:?}"));
        assert_eq!(
            served.updated_count(),
            i64::try_from(corrected_ids.len()).expect("the batch size fits a Long"),
            "case {case:?}: expected {} example(s) updated, got {}",
            corrected_ids.len(),
            served.updated_count()
        );
        assert_eq!(
            served.dataset_id(),
            dataset.dataset_id,
            "case {case:?}: the answer names the dataset it rewrote, got {}",
            served.dataset_id()
        );
        assert!(
            served.dataset_arn().ends_with(&format!(
                ":dataset/{}",
                dataset.dataset_id
            )),
            "case {case:?}: the answer carries the dataset's own ARN, got {}",
            served.dataset_arn()
        );

        // Read back through the listing: each named example carries the replacement turns,
        // every other one the wording the create gave it, and the working copy grew by none.
        let listed = dataset.draft_turns(case).await;
        for (example_id, inputs) in &listed {
            let expected_inputs: Vec<String> = if corrected_ids.contains(&example_id.as_str()) {
                vec!["the corrected wording".to_string()]
            } else {
                vec!["the first wording".to_string()]
            };
            assert_eq!(
                inputs, &expected_inputs,
                "case {case:?}: expected example {example_id:?} to carry {expected_inputs:?}, \
                 got {inputs:?}"
            );
        }
        let (status, example_count) = dataset.poll_until_settled(case).await;
        assert_eq!(
            status, "ACTIVE",
            "case {case:?}: the dataset settles ACTIVE after the update, got {status:?}"
        );
        assert_eq!(
            example_count,
            i64::try_from(row.held.len()).expect("the example count fits a Long"),
            "case {case:?}: an in-place update does not grow the working copy, got \
             {example_count}"
        );
    }
}
