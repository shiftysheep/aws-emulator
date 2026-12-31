// SPDX-License-Identifier: CC0-1.0

//! Two rules of `BatchWriteRecord` about the ENTRIES a batch carries: which store an entry
//! may be written to, and which record each entry writes.
//!
//! * "A list of stores to which you're adding the record. By default, Feature Store adds the
//!   record to all of the stores that you're using for the FeatureGroup"
//!   (`BatchWriteRecordEntry$TargetStores`) — a store the entry's feature group was not
//!   created with is not a store its record can be added to, so such an entry is refused as
//!   exactly ONE `Errors` row (`ErrorCode` `ValidationError`, the entry echoed as sent) while
//!   its siblings are written, the call itself answering HTTP 200 and reporting nothing in
//!   `UnprocessedEntries` — the entry is not retryable.
//! * Each entry "specifies the FeatureGroup, the record data" and is a full over-write of the
//!   record its identifier names, so two entries writing ONE record identifier to ONE feature
//!   group state two records for one row: the whole batch is refused (HTTP 400,
//!   `ValidationError`) and no entry of it is written.
//!
//! The rows span what each rule generalises over: which store the group was created with and
//! which the entry asks for, where the offending entry sits in the batch, how many entries
//! are sound beside it, which spelling names the group (the bare name and the ARN, which are
//! one group), and — for the duplicate rule — how many entries repeat an identifier and
//! whether their event times differ.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol, the modelled constraint validation — so what is asserted is the wire behaviour a
//! client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use service_common::feature_store_offline_store::OfflineStoreDelivery;
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// A feature group created with an `OnlineStore` and no `OfflineStore`.
const ONLINE_ONLY: &str = "onlineonly";

/// A feature group created with BOTH stores, so an entry naming either is writable.
const BOTH_STORES: &str = "bothstores";

/// A feature group created with an `OfflineStore` and no `OnlineStore`.
const OFFLINE_ONLY: &str = "offlineonly";

/// The two key feature names every group this suite creates fixes.
const IDENTIFIER_FEATURE: &str = "customer_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// An event time well in the future, so no record this suite writes has expired by the time
/// it is read back.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";

/// The prefix of every feature-group ARN this emulator mints: the account id
/// (`engine::EMULATOR_ACCOUNT_ID`) and the Region the suite's requests are signed for.
const ARN_PREFIX: &str = "arn:aws:sagemaker:us-east-1:000000000000:feature-group/";

/// [`ONLINE_ONLY`] in the other spelling the modelled `FeatureGroupNameOrArn` admits.
const ARN_SPELLED_ONLINE_ONLY: &str =
    "arn:aws:sagemaker:us-east-1:000000000000:feature-group/onlineonly";

/// A booted emulator holding this service only, with the three feature groups created.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let emulator = Self { router };
        for (name, online, offline) in [
            (ONLINE_ONLY, true, false),
            (BOTH_STORES, true, true),
            (OFFLINE_ONLY, false, true),
        ] {
            engine
                .state::<FeatureGroupDirectory>()
                .lock()
                .register(FeatureGroupRecord {
                    name: name.to_owned(),
                    arn: format!("{ARN_PREFIX}{name}"),
                    record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                    event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                    // No `FeatureDefinitions`: the rules this suite asserts hold whatever
                    // schema a group declares, so a posted record is held against the two
                    // feature names above alone.
                    feature_definitions: Vec::new(),
                    online_store_enabled: online,
                    offline_store: offline.then(|| OfflineStoreDelivery {
                        resolved_output_s3_uri: format!("s3://features/offline/{name}"),
                        role_arn: "arn:aws:iam::000000000000:role/featurestore".to_owned(),
                    }),
                    default_ttl_seconds: None,
                    creation_failed: false,
                });
        }
        emulator
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        // The SigV4 credential scope is how the router picks the claiming service: the 4th
        // field is this service's signing name.
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .body(
                body.map(|value| bytes::Bytes::from(value.to_string()))
                    .unwrap_or_default(),
            )
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    async fn batch_write_record(&self, body: Value) -> (u16, Value) {
        self.send("POST", "/BatchWriteRecord", Some(body)).await
    }

    /// Whether the OnlineStore of `group` holds a record under `identifier`.
    async fn holds(&self, group: &str, identifier: &str) -> bool {
        let (status, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{group}?RecordIdentifierValueAsString={identifier}"),
                None,
            )
            .await;
        status == 200 && body.get("Record").and_then(Value::as_array).is_some()
    }

    /// The value the OnlineStore of `group` holds for `feature` of `identifier`.
    async fn held_value(&self, group: &str, identifier: &str, feature: &str) -> Option<String> {
        let (_, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{group}?RecordIdentifierValueAsString={identifier}"),
                None,
            )
            .await;
        body.get("Record")
            .and_then(Value::as_array)
            .and_then(|features| {
                features
                    .iter()
                    .find(|held| held["FeatureName"] == json!(feature))
                    .and_then(|held| held["ValueAsString"].as_str())
                    .map(str::to_owned)
            })
    }
}

/// One `BatchWriteRecordEntry` for `group`, writing `identifier` with `payload`, naming
/// `stores` where the row names any.
fn entry(group: &str, identifier: &str, payload: &str, stores: Option<&[&str]>) -> Value {
    let mut entry = json!({
        "FeatureGroupName": group,
        "Record": [
            { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": identifier },
            { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": EVENT_TIME },
            { "FeatureName": "feature_a", "ValueAsString": payload }
        ]
    });
    if let Some(stores) = stores {
        entry["TargetStores"] = json!(stores);
    }
    entry
}

/// The `(ErrorCode, ErrorMessage)` pairs an answer reports in `Errors`.
fn errors(body: &Value) -> Vec<(String, String)> {
    body.get("Errors")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    (
                        row["ErrorCode"].as_str().unwrap_or_default().to_owned(),
                        row["ErrorMessage"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The error body's message: the modelled `ValidationError$Message` a handler answers with,
/// or the `message` the framework's own refusal channel writes.
fn message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The error body's wire code, or the empty string for a success.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .or_else(|| body.get("code"))
        .and_then(Value::as_str)
        .map(|code| code.rsplit('#').next().unwrap_or(code).to_owned())
        .unwrap_or_default()
}

/// The message this data plane refuses an entry naming a store its group does not have with.
fn not_enabled(stores: &[&str]) -> String {
    format!(
        "Validation Error: Provided TargetStores: [{}] aren't enabled.",
        stores.join(", ")
    )
}

/// One row of the target-store table.
struct StoreCase {
    what: &'static str,
    /// The group the offending entry names, and the stores it asks for.
    group: &'static str,
    stores: &'static [&'static str],
    /// Whether that entry is refused at all.
    refused: bool,
}

/// RULE: an entry whose `TargetStores` name a store its feature group was not created with
/// is refused as that ONE entry's `Errors` row, its siblings written and the call answering
/// 200; an entry naming only stores the group HAS is written.
#[tokio::test]
async fn an_entry_naming_a_store_the_group_lacks_is_refused_on_its_own() {
    let rows = [
        StoreCase {
            what: "the OfflineStore on an online-only group (the recorded case)",
            group: ONLINE_ONLY,
            stores: &["OfflineStore"],
            refused: true,
        },
        StoreCase {
            what: "both stores on an online-only group",
            group: ONLINE_ONLY,
            stores: &["OnlineStore", "OfflineStore"],
            refused: true,
        },
        StoreCase {
            what: "the OnlineStore on an offline-only group",
            group: OFFLINE_ONLY,
            stores: &["OnlineStore"],
            refused: true,
        },
        StoreCase {
            what: "the OnlineStore on an online-only group",
            group: ONLINE_ONLY,
            stores: &["OnlineStore"],
            refused: false,
        },
        StoreCase {
            what: "the OfflineStore on a group created with both",
            group: BOTH_STORES,
            stores: &["OfflineStore"],
            refused: false,
        },
        StoreCase {
            what: "both stores on a group created with both",
            group: BOTH_STORES,
            stores: &["OnlineStore", "OfflineStore"],
            refused: false,
        },
        StoreCase {
            what: "the OfflineStore on an offline-only group",
            group: OFFLINE_ONLY,
            stores: &["OfflineStore"],
            refused: false,
        },
    ];

    for StoreCase {
        what,
        group,
        stores,
        refused,
    } in rows
    {
        let emulator = Emulator::new();
        // The offending entry travels SECOND, between two sound siblings, so the answer
        // shows that only its own row is reported and the others are written.
        let (status, answered) = emulator
            .batch_write_record(json!({ "Entries": [
                entry(ONLINE_ONLY, "sibling-before", "kept", Some(&["OnlineStore"])),
                entry(group, "targeted", "written", Some(stores)),
                entry(ONLINE_ONLY, "sibling-after", "kept", None),
            ] }))
            .await;
        assert_eq!(
            status, 200,
            "case {what:?}: expected HTTP 200, got {status} with {answered:?}"
        );
        let expected: Vec<(String, String)> = if refused {
            vec![("ValidationError".to_owned(), not_enabled(stores))]
        } else {
            Vec::new()
        };
        assert_eq!(
            errors(&answered),
            expected,
            "case {what:?}: expected {expected:?} in Errors, got {answered:?}"
        );
        assert_eq!(
            answered["UnprocessedEntries"],
            json!([]),
            "case {what:?}: expected no unprocessed entry — a refused entry is not retryable \
             — got {answered:?}"
        );
        if refused {
            // The refused entry carries the entry as it was SENT, so a client can tell which
            // of up to 25 entries was rejected.
            let reported = answered["Errors"][0]["Entry"].clone();
            assert_eq!(
                reported,
                entry(group, "targeted", "written", Some(stores)),
                "case {what:?}: expected the refused entry echoed as sent, got {reported:?}"
            );
        }
        // Whatever the entry asked for, its SIBLINGS are written.
        for sibling in ["sibling-before", "sibling-after"] {
            assert!(
                emulator.holds(ONLINE_ONLY, sibling).await,
                "case {what:?}: expected the sibling {sibling:?} to be written"
            );
        }
        // A refused entry is written NOWHERE; an accepted one reaches the OnlineStore only
        // where it named that store and the group has one.
        let online = !refused
            && stores.contains(&"OnlineStore")
            && (group == ONLINE_ONLY || group == BOTH_STORES);
        assert_eq!(
            emulator.holds(group, "targeted").await,
            online,
            "case {what:?}: expected the OnlineStore of {group:?} to hold the targeted record: \
             {online}"
        );
    }
}

/// RULE: a batch that writes ONE record identifier to ONE feature group twice is refused
/// whole with HTTP 400 `ValidationError`, and no entry of it is written.
#[tokio::test]
async fn a_batch_repeating_one_identifier_in_one_group_is_refused_whole() {
    // (case, the entries the batch carries, the identifier and the group its refusal names)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "two entries for one identifier (the recorded case)",
            json!([
                entry(ONLINE_ONLY, "meter-a", "first", None),
                entry(ONLINE_ONLY, "meter-b", "other", None),
                entry(ONLINE_ONLY, "meter-a", "second", None),
            ]),
            "meter-a",
            ONLINE_ONLY,
        ),
        (
            "the repeat in the FIRST two entries",
            json!([
                entry(ONLINE_ONLY, "meter-a", "first", None),
                entry(ONLINE_ONLY, "meter-a", "second", None),
            ]),
            "meter-a",
            ONLINE_ONLY,
        ),
        (
            "three entries for one identifier",
            json!([
                entry(ONLINE_ONLY, "meter-a", "first", None),
                entry(ONLINE_ONLY, "meter-a", "second", None),
                entry(ONLINE_ONLY, "meter-a", "third", None),
            ]),
            "meter-a",
            ONLINE_ONLY,
        ),
        (
            "the repeating group named by its ARN",
            json!([
                entry(ONLINE_ONLY, "meter-a", "first", None),
                entry(
                    &format!("{ARN_PREFIX}{ONLINE_ONLY}"),
                    "meter-a",
                    "second",
                    None
                ),
            ]),
            "meter-a",
            // One group, two spellings: the repeat is found because the two entries resolve
            // to the same feature group, and the clause names it as the REPEATING entry
            // spelled it — the request's own text.
            ARN_SPELLED_ONLINE_ONLY,
        ),
        (
            "a repeat in a group that has both stores",
            json!([
                entry(BOTH_STORES, "meter-a", "first", None),
                entry(BOTH_STORES, "meter-a", "second", None),
            ]),
            "meter-a",
            BOTH_STORES,
        ),
    ];

    for (case, entries, identifier, group) in rows {
        let emulator = Emulator::new();
        let (status, answered) = emulator
            .batch_write_record(json!({ "Entries": entries }))
            .await;
        let expected = format!(
            "Validation Error: Duplicate record identifier '{identifier}' found in feature \
             group '{group}'. Each record within a feature group must have a unique record \
             identifier."
        );
        assert_eq!(
            (status, error_code(&answered).as_str(), message(&answered)),
            (400, "ValidationError", expected.clone()),
            "case {case:?}: expected HTTP 400 ValidationError stating {expected:?}, got \
             {status} with {answered:?}"
        );
        // No entry of a refused batch is written — not even the one that repeats nothing.
        for (group, identifier) in [
            (ONLINE_ONLY, "meter-a"),
            (ONLINE_ONLY, "meter-b"),
            (BOTH_STORES, "meter-a"),
        ] {
            assert!(
                !emulator.holds(group, identifier).await,
                "case {case:?}: expected no entry of the refused batch to be written, but \
                 {group:?} holds {identifier:?}"
            );
        }
    }
}

/// One row of the table that spans what a batch of distinct rows writes: the case, the
/// entries it carries, and the `(group, identifier, payload)` triples the OnlineStore must
/// then hold.
type WrittenCase<'r> = (&'r str, Value, Vec<(&'r str, &'r str, &'r str)>);

/// RULE: the duplicate is a repeat of one identifier IN ONE GROUP — the same identifier in
/// two different groups is two different records, and two identifiers in one group are two
/// rows, so both batches are written.
#[tokio::test]
async fn one_identifier_in_two_groups_and_two_identifiers_in_one_are_written() {
    // (case, the entries the batch carries, the records it must leave)
    let rows: Vec<WrittenCase<'_>> = vec![
        (
            "one identifier written to two groups",
            json!([
                entry(ONLINE_ONLY, "meter-a", "online", None),
                entry(BOTH_STORES, "meter-a", "both", None),
            ]),
            vec![
                (ONLINE_ONLY, "meter-a", "online"),
                (BOTH_STORES, "meter-a", "both"),
            ],
        ),
        (
            "two identifiers written to one group",
            json!([
                entry(ONLINE_ONLY, "meter-a", "first", None),
                entry(ONLINE_ONLY, "meter-b", "second", None),
            ]),
            vec![
                (ONLINE_ONLY, "meter-a", "first"),
                (ONLINE_ONLY, "meter-b", "second"),
            ],
        ),
    ];

    for (case, entries, written) in rows {
        let emulator = Emulator::new();
        let (status, answered) = emulator
            .batch_write_record(json!({ "Entries": entries }))
            .await;
        assert_eq!(
            (status, errors(&answered)),
            (200, Vec::new()),
            "case {case:?}: expected HTTP 200 with no reported failure, got {status} with \
             {answered:?}"
        );
        for (group, identifier, payload) in written {
            let held = emulator.held_value(group, identifier, "feature_a").await;
            assert_eq!(
                held.as_deref(),
                Some(payload),
                "case {case:?}: expected {group:?}/{identifier:?} to hold {payload:?}, got \
                 {held:?}"
            );
        }
    }
}
