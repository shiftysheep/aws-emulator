// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the `IncludedData` projection `DescribeHubContent` answers
//! with: what a metadata-only read of one stored content version reports, and what it
//! withholds.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! crate-shared harness from [`crate::inference_deployment_lifecycle`]. Every hub and every
//! content version here is created by `CreateHub` and `ImportHubContent` — nothing is
//! seeded.
//!
//! THE RULE UNDER TEST: `IncludedData` selects which of a stored hub content a read
//! reports. `AllData` — and a request naming no value, since "if you don't specify a value,
//! SageMaker returns AllData" — answers with the content as stored. `MetadataOnly` answers
//! with "a `HubContentDocument` that holds only the document fields that a customer managed
//! key doesn't protect, and no `HubContentMarkdown`. For hub content encrypted with a
//! customer managed key, it also returns no `HubContentDependencies`. The response includes
//! every other member that `AllData` returns" (`DescribeHubContentRequest$IncludedData`),
//! and those kept fields are, per `DescribeHubContentResponse$HubContentDocument`,
//! `SubType`, `ArtifactType` and `Metadata` for `JsonDoc` content (never its `JsonContent`)
//! and at most the top-level `Metadata` for every other content type.
//!
//! The tables span what the rule generalises over: the `IncludedData` value (absent,
//! `AllData`, `MetadataOnly`), the `HubContentType` of the stored content, which of the
//! projected fields the document carries, and whether the hub encrypts its content under a
//! customer managed key.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::Emulator;

/// A deadline far longer than the span this state gives an import's `Importing` status, so
/// a loaded runner cannot fail the wait: nothing here asserts on how long the transition
/// took, only that the version reaches the status the clock owes it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll below waits before looking again. It bounds how often the condition is
/// re-read, not how long the test waits for it.
const POLL_EVERY: Duration = Duration::from_millis(20);

/// The schema version every import below declares, the one this service holds a document
/// validator for.
const SCHEMA_VERSION: &str = "1.0.0";

/// A document carrying every field the projection can keep, the inline content it must
/// never keep, and the dependency list a reader reports.
fn full_document() -> Value {
    json!({
        "SubType": "FrameworkModel",
        "ArtifactType": "Script",
        "Metadata": { "Author": "the-team", "License": "Apache-2.0" },
        "JsonContent": { "Secret": "only under the key" },
        "Containers": [{ "Image": "sagemaker-image:1" }],
        "Dependencies": [{
            "DependencyOriginPath": "s3://hub-source/script.py",
            "DependencyCopyPath": "code/script.py",
        }],
    })
}

/// Create `hub`, encrypting its content under `kms_key_id` when one is named.
async fn given_hub(emulator: &Emulator, hub: &str, kms_key_id: Option<&str>) {
    let mut request = json!({ "HubName": hub, "HubDescription": "a hub" });
    if let Some(key) = kms_key_id {
        request["SecurityConfig"] = json!({ "KmsKeyId": key });
    }
    emulator.ok("CreateHub", &request).await;
}

/// Import `name` into `hub` and wait for the `Available` status the clock owes the import.
async fn given_content(
    emulator: &Emulator,
    hub: &str,
    content_type: &str,
    name: &str,
    document: &Value,
    markdown: Option<&str>,
) {
    let mut request = json!({
        "HubName": hub,
        "HubContentName": name,
        "HubContentType": content_type,
        "DocumentSchemaVersion": SCHEMA_VERSION,
        "HubContentDocument": document.to_string(),
    });
    if let Some(markdown) = markdown {
        request["HubContentMarkdown"] = json!(markdown);
    }
    emulator.ok("ImportHubContent", &request).await;
    poll_until_available(emulator, hub, content_type, name).await;
}

/// A `DescribeHubContent` body, carrying `included_data` when the case names one.
fn describe_request(
    hub: &str,
    content_type: &str,
    name: &str,
    included_data: Option<&str>,
) -> Value {
    let mut body = json!({
        "HubName": hub,
        "HubContentType": content_type,
        "HubContentName": name,
    });
    if let Some(included) = included_data {
        body["IncludedData"] = json!(included);
    }
    body
}

/// Read the content again until it reports the `Available` status the clock owes the
/// import, or a generous deadline passes: the wait is on the CONDITION, never on a fixed
/// time.
async fn poll_until_available(emulator: &Emulator, hub: &str, content_type: &str, name: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(hub, content_type, name, None),
            )
            .await;
        let status = described
            .get("HubContentStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == "Available" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected {name} in {hub} to reach Available before the deadline, last reported \
             {status:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `HubContentDocument` of a response, parsed back from the JSON string it carries.
fn described_document(case: &str, described: &Value) -> Value {
    let text = described
        .get("HubContentDocument")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a HubContentDocument in {described}"));
    serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON document, got {text:?}"))
}

/// RULE: a metadata-only read keeps only the document fields a customer managed key does
/// not protect — `SubType`, `ArtifactType` and `Metadata` for `JsonDoc` content, at most
/// `Metadata` for every other type — and reports no markdown, while `AllData` and a request
/// naming no value both answer with the content as stored.
#[tokio::test]
async fn included_data_selects_which_of_a_hub_content_a_read_reports() {
    let hub = "projection-hub";
    let markdown = "# the content";
    let emulator = Emulator::new();
    given_hub(&emulator, hub, None).await;

    // (case, the content type, the fields a metadata-only read keeps of `full_document`)
    let rows: [(&str, &str, &[&str]); 4] = [
        (
            "JsonDoc content keeps its subtype, artifact type and metadata",
            "JsonDoc",
            &["SubType", "ArtifactType", "Metadata"],
        ),
        ("Model content keeps its metadata", "Model", &["Metadata"]),
        ("Notebook content keeps its metadata", "Notebook", &["Metadata"]),
        ("DataSet content keeps its metadata", "DataSet", &["Metadata"]),
    ];

    let document = full_document();
    for (case, content_type, kept) in rows {
        let name = format!("content-{}", content_type.to_lowercase());
        given_content(
            &emulator,
            hub,
            content_type,
            &name,
            &document,
            Some(markdown),
        )
        .await;

        // Absent and `AllData` both answer with the stored content, markdown included.
        for included in [None, Some("AllData")] {
            let described = emulator
                .ok(
                    "DescribeHubContent",
                    &describe_request(hub, content_type, &name, included),
                )
                .await;
            assert_eq!(
                described_document(case, &described),
                document,
                "case {case:?} with IncludedData {included:?}: expected the stored document, \
                 got {described}"
            );
            assert_eq!(
                described.get("HubContentMarkdown").and_then(Value::as_str),
                Some(markdown),
                "case {case:?} with IncludedData {included:?}: expected the stored markdown, \
                 got {described}"
            );
        }

        // `MetadataOnly` keeps exactly the fields the key does not protect, and no more.
        let described = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(hub, content_type, &name, Some("MetadataOnly")),
            )
            .await;
        let projected = described_document(case, &described);
        let expected: Value = Value::Object(
            kept.iter()
                .map(|field| ((*field).to_string(), document[*field].clone()))
                .collect(),
        );
        assert_eq!(
            projected, expected,
            "case {case:?}: expected the metadata-only document {expected}, got {described}"
        );
        assert!(
            described.get("HubContentMarkdown").is_none(),
            "case {case:?}: a metadata-only read reports no markdown, got {described}"
        );
        // Every other member `AllData` returns is still reported.
        for member in [
            "HubContentName",
            "HubContentArn",
            "HubContentVersion",
            "HubContentType",
            "DocumentSchemaVersion",
            "HubName",
            "HubArn",
            "HubContentStatus",
            "CreationTime",
        ] {
            assert!(
                described.get(member).is_some(),
                "case {case:?}: a metadata-only read still reports {member}, got {described}"
            );
        }
    }
}

/// RULE: a metadata-only read withholds the dependencies only for content a customer
/// managed key protects — the one case reading them would need the key — and the document
/// it answers with is the empty JSON object when the stored document carries none of the
/// fields the projection keeps.
#[tokio::test]
async fn a_metadata_only_read_withholds_dependencies_only_under_a_customer_key() {
    let emulator = Emulator::new();
    let declared = full_document()["Dependencies"].clone();

    // (case, the hub, the key its content is encrypted under, whether a metadata-only read
    // reports the dependencies the document declares)
    let rows: [(&str, &str, Option<&str>, bool); 2] = [
        (
            "a hub with no customer managed key",
            "plain-hub",
            None,
            true,
        ),
        (
            "a hub whose content a customer managed key protects",
            "encrypted-hub",
            Some("alias/hub-content"),
            false,
        ),
    ];

    for (case, hub, key, reports_dependencies) in rows {
        given_hub(&emulator, hub, key).await;
        given_content(
            &emulator,
            hub,
            "Model",
            "with-dependencies",
            &full_document(),
            None,
        )
        .await;

        // `AllData` reports them either way: the projection is what withholds them, not the
        // key.
        let all = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(hub, "Model", "with-dependencies", Some("AllData")),
            )
            .await;
        assert_eq!(
            all.get("HubContentDependencies"),
            Some(&declared),
            "case {case:?}: AllData reports the declared dependencies, got {all}"
        );

        let metadata_only = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(hub, "Model", "with-dependencies", Some("MetadataOnly")),
            )
            .await;
        let reported = metadata_only.get("HubContentDependencies");
        if reports_dependencies {
            assert_eq!(
                reported,
                Some(&declared),
                "case {case:?}: expected the declared dependencies, got {metadata_only}"
            );
        } else {
            assert!(
                reported.is_none(),
                "case {case:?}: expected no dependencies under a customer managed key, got \
                 {metadata_only}"
            );
        }

        // A document carrying none of the kept fields projects to the empty JSON object.
        let bare = json!({ "Containers": [{ "Image": "sagemaker-image:1" }] });
        given_content(&emulator, hub, "Model", "bare", &bare, None).await;
        let described = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(hub, "Model", "bare", Some("MetadataOnly")),
            )
            .await;
        assert_eq!(
            described_document(case, &described),
            json!({}),
            "case {case:?}: expected the empty document, got {described}"
        );
        // The stored document is untouched by the projected read: a later `AllData` read
        // still answers with all of it.
        let after = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(hub, "Model", "bare", Some("AllData")),
            )
            .await;
        assert_eq!(
            described_document(case, &after),
            bare,
            "case {case:?}: a metadata-only read must not change what is stored, got {after}"
        );
    }
}
