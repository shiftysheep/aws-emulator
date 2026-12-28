// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the parallel data lifecycle: `CreateParallelData`,
//! `GetParallelData`, `ListParallelData` and `DeleteParallelData`.
//!
//! Every case drives the production `MultiServiceRouter` with TWO services on
//! ONE shared engine — this service (`awsJson1_1`, `POST /` with
//! `X-Amz-Target`) and Amazon S3, where the input file the declaration names
//! lives — so what is asserted is what a signing AWS client would see: routing,
//! constraint validation, the handler, the in-process cross-service read and
//! serialization.
//!
//! The rules under test:
//!
//! * a created resource's languages, record counts and imported character count
//!   are read off the INPUT FILE: the first column is the source language and
//!   the rest are the target languages, a usable row is one imported record and
//!   a row the service cannot use is one skipped record;
//! * the status is the one the clock owes the resource — `CREATING` as the
//!   create answers, `ACTIVE` once the import span has passed — and a read
//!   reports it rather than moving it on early;
//! * a round trip holds: what a create stored is what `GetParallelData` and
//!   `ListParallelData` report, and a delete takes it away, after which a read
//!   answers `ResourceNotFoundException`;
//! * an `S3Uri` the object store serves nothing at is refused with
//!   `InvalidRequestException` before any resource exists.
//!
//! The suite is a TABLE whose rows vary what those rules generalise over: the
//! format of the file (`CSV`, `TSV`, `TMX`), how many languages it declares,
//! how many rows it holds, and whether any of those rows is one the service
//! cannot use.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix this service's operations are named under
/// (OPERATIONS.md, "Wire protocol").
const TARGET_PREFIX: &str = "AWSShineFrontendService_20170701";

/// The Region every request is signed for.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`engine::mock_account_id`).
const ACCOUNT: &str = "000000000000";

/// The bucket the input files are uploaded to. Its name satisfies `S3Uri`'s
/// modelled pattern.
const BUCKET: &str = "translate-parallel-data-input";

/// How long a case waits for a resource to reach [`STATUS_ACTIVE`] before
/// calling it stuck. Far above the emulator's own import span, so a loaded or
/// slow machine does not fail the suite.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(40);

/// How long one look at the resource waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The status this service answers a resource-not-found refusal with: the 400 of a client
/// error, as its own API reference publishes it for that class, rather than the 404 the
/// modelled shape's `@httpError` declares — the one rule every operation of this service that
/// reports a resource absent follows (`crate::state::wire_refusals`).
const NOT_FOUND_STATUS: u16 = 400;

/// One emulator: this service and Amazon S3 on ONE shared engine, which is what
/// the assembled router does.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this
        // suite is about behaviour, so it signs with a fixed scope and verifies
        // nothing.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(::service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let payload = Bytes::from(serde_json::to_vec(body).expect("the request body serializes"));
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("authorization", authorization("translate"))
            .header("host", format!("translate.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn call_ok(&self, operation: &str, body: &Value, case: &str) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {parsed}"
        );
        parsed
    }

    /// One path-style request to the emulator's S3 front door.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> u16 {
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization("s3"))
            .body(Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        self.router.dispatch(request).await.status().as_u16()
    }

    async fn create_bucket(&self) {
        let status = self.s3("PUT", &format!("/{BUCKET}"), &[]).await;
        assert!(
            status == 200 || status == 409,
            "CreateBucket {BUCKET}: expected 200 or 409, got {status}"
        );
    }

    async fn upload(&self, key: &str, body: &[u8]) {
        let status = self.s3("PUT", &format!("/{BUCKET}/{key}"), body).await;
        assert_eq!(status, 200, "PutObject {key}: expected 200, got {status}");
    }

    /// `GetParallelData`'s properties for `name`, once the resource reports
    /// [`STATUS_ACTIVE`].
    ///
    /// Waits for the CONDITION rather than for a time: the import span is the
    /// emulator's own and a loaded host may take longer to get through it.
    async fn active_properties(&self, name: &str, case: &str) -> Value {
        let deadline = Instant::now() + ACTIVE_DEADLINE;
        loop {
            let answered = self
                .call_ok("GetParallelData", &json!({ "Name": name }), case)
                .await;
            let status = string_at(&answered, "/ParallelDataProperties/Status");
            if status == super::STATUS_ACTIVE {
                return answered;
            }
            assert_eq!(
                status,
                super::STATUS_CREATING,
                "case {case:?}: expected the resource to be CREATING or ACTIVE, got {answered}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the resource never reached {}: {answered}",
                super::STATUS_ACTIVE
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A SigV4 `Authorization` header for `signing_name` in [`REGION`]. It is what
/// the router routes on, and what the handlers read the ARN Region from.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0000"
    )
}

/// The error code `awsJson1_1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn message(body: &Value) -> String {
    for member in ["message", "Message"] {
        if let Some(text) = body.get(member).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

fn string_at(body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn number_at(body: &Value, pointer: &str) -> i64 {
    body.pointer(pointer).and_then(Value::as_i64).unwrap_or(-1)
}

fn strings_at(body: &Value, pointer: &str) -> Vec<String> {
    body.pointer(pointer)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the table: an input file, and what the resource built from it
/// reports.
struct Row {
    case: &'static str,
    name: &'static str,
    key: &'static str,
    format: &'static str,
    file: &'static str,
    source_language: &'static str,
    target_languages: &'static [&'static str],
    imported_records: i64,
    skipped_records: i64,
    /// How many UTF-8 characters the examples the import accepted carry, which
    /// is what `ImportedDataSize` counts.
    imported_characters: i64,
}

fn rows() -> Vec<Row> {
    vec![
        // The smallest useful file: one source language, one target language,
        // two examples.
        Row {
            case: "a CSV file with two languages and two examples",
            name: "pd-csv-pair",
            key: "parallel-data/pair.csv",
            format: "CSV",
            file: "en,es\nconference room,sala de reuniones\ngood morning,buenos dias\n",
            source_language: "en",
            target_languages: &["es"],
            imported_records: 2,
            skipped_records: 0,
            // "conference room" + "sala de reuniones" + "good morning" +
            // "buenos dias".
            imported_characters: 15 + 17 + 12 + 11,
        },
        // A TAB-separated file declaring THREE languages, so the target list has
        // more than one entry.
        Row {
            case: "a TSV file with three languages and one example",
            name: "pd-tsv-triple",
            key: "parallel-data/triple.tsv",
            format: "TSV",
            file: "en\tes\tfr\nhello\thola\tbonjour\n",
            source_language: "en",
            target_languages: &["es", "fr"],
            imported_records: 1,
            skipped_records: 0,
            imported_characters: 5 + 4 + 7,
        },
        // The XML spelling of the same thing: `<header srclang>` names the
        // source language and each `<tuv xml:lang><seg>` one language's text.
        Row {
            case: "a TMX document with two languages and one translation unit",
            name: "pd-tmx-unit",
            key: "parallel-data/unit.tmx",
            format: "TMX",
            file: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tmx version=\"1.4\">\n  \
                   <header srclang=\"en\"/>\n  <body>\n    <tu>\n      \
                   <tuv xml:lang=\"en\"><seg>welcome</seg></tuv>\n      \
                   <tuv xml:lang=\"de\"><seg>willkommen</seg></tuv>\n    </tu>\n  \
                   </body>\n</tmx>\n",
            source_language: "en",
            target_languages: &["de"],
            imported_records: 1,
            skipped_records: 0,
            imported_characters: 7 + 10,
        },
        // A file holding a row the service cannot use: one cell is empty, so
        // the row states no translation and is counted as SKIPPED rather than
        // failing the whole import.
        Row {
            case: "a CSV file whose second example states only one language",
            name: "pd-csv-skipped",
            key: "parallel-data/skipped.csv",
            format: "CSV",
            file: "en,es\nthank you,gracias\nfarewell,\n",
            source_language: "en",
            target_languages: &["es"],
            imported_records: 1,
            skipped_records: 1,
            imported_characters: 9 + 7,
        },
    ]
}

/// What a create stores is what every read of the resource reports: the
/// languages, the counts and the configuration are read off the input file, and
/// the resource is listed under its own name until a delete takes it away.
#[tokio::test(flavor = "current_thread")]
async fn a_created_resource_reports_what_its_input_file_declared() {
    let harness = Harness::new();
    harness.create_bucket().await;

    for row in rows() {
        let case = row.case;
        harness.upload(row.key, row.file.as_bytes()).await;
        let s3_uri = format!("s3://{BUCKET}/{}", row.key);

        let created = harness
            .call_ok(
                "CreateParallelData",
                &json!({
                    "Name": row.name,
                    "Description": "declared by a test",
                    "ClientToken": format!("token-{}", row.name),
                    "ParallelDataConfig": {"S3Uri": s3_uri, "Format": row.format},
                    "Tags": [{"Key": "owner", "Value": "suite"}],
                }),
                case,
            )
            .await;
        assert_eq!(
            string_at(&created, "/Name"),
            row.name,
            "case {case:?}: expected the create to answer the declared name, got {created}"
        );
        assert_eq!(
            string_at(&created, "/Status"),
            super::STATUS_CREATING,
            "case {case:?}: expected the create to answer the resource CREATING, got {created}"
        );

        let read = harness.active_properties(row.name, case).await;
        let expected_arn = format!("arn:aws:translate:{REGION}:{ACCOUNT}:parallel-data/{}", row.name);
        for (pointer, expected) in [
            ("/ParallelDataProperties/Name", row.name.to_string()),
            ("/ParallelDataProperties/Arn", expected_arn.clone()),
            (
                "/ParallelDataProperties/Description",
                "declared by a test".to_string(),
            ),
            (
                "/ParallelDataProperties/SourceLanguageCode",
                row.source_language.to_string(),
            ),
            (
                "/ParallelDataProperties/ParallelDataConfig/S3Uri",
                format!("s3://{BUCKET}/{}", row.key),
            ),
            (
                "/ParallelDataProperties/ParallelDataConfig/Format",
                row.format.to_string(),
            ),
        ] {
            let actual = string_at(&read, pointer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} to be {expected:?}, got {actual:?}"
            );
        }
        let targets = strings_at(&read, "/ParallelDataProperties/TargetLanguageCodes");
        assert_eq!(
            targets, row.target_languages,
            "case {case:?}: expected the target languages {:?}, got {targets:?}",
            row.target_languages
        );
        for (pointer, expected) in [
            (
                "/ParallelDataProperties/ImportedRecordCount",
                row.imported_records,
            ),
            (
                "/ParallelDataProperties/SkippedRecordCount",
                row.skipped_records,
            ),
            ("/ParallelDataProperties/FailedRecordCount", 0),
            (
                "/ParallelDataProperties/ImportedDataSize",
                row.imported_characters,
            ),
        ] {
            let actual = number_at(&read, pointer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} to be {expected}, got {actual}"
            );
        }

        // The input file's location is announced as an address on the endpoint
        // this emulator was reached on, naming the caller's own object.
        let location = string_at(&read, "/DataLocation/Location");
        assert!(
            location.contains(&format!("/{BUCKET}/{}", row.key)),
            "case {case:?}: expected the data location to name the declared object, got \
             {location:?}"
        );
        assert_eq!(
            string_at(&read, "/DataLocation/RepositoryType"),
            "S3",
            "case {case:?}: expected the data location to name the object store, got {read}"
        );

        // An auxiliary report exists exactly for an import that had something to
        // report — a file holding a row the service could not use.
        let auxiliary = read.pointer("/AuxiliaryDataLocation").is_some();
        assert_eq!(
            auxiliary,
            row.skipped_records > 0,
            "case {case:?}: expected an auxiliary location only where rows were skipped, got \
             {read}"
        );

        let listed = harness
            .call_ok("ListParallelData", &json!({}), case)
            .await;
        let names: Vec<String> = listed
            .pointer("/ParallelDataPropertiesList")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| string_at(entry, "/Name"))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            names.iter().any(|name| name == row.name),
            "case {case:?}: expected the listing to carry {:?}, got {names:?}",
            row.name
        );

        let deleted = harness
            .call_ok("DeleteParallelData", &json!({ "Name": row.name }), case)
            .await;
        assert_eq!(
            string_at(&deleted, "/Status"),
            super::STATUS_DELETING,
            "case {case:?}: expected the delete to answer the resource DELETING, got {deleted}"
        );

        let (status, absent) = harness
            .call("GetParallelData", &json!({ "Name": row.name }))
            .await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected a deleted resource to read as absent, got {status} {absent}"
        );
        assert_eq!(
            error_code(&absent),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {absent}"
        );
        assert_eq!(
            message(&absent),
            "INVALID_REQUEST: Parallel Data does not exist.",
            "case {case:?}: expected the absent-resource sentence, got {absent}"
        );
    }
}

/// An `S3Uri` this account's object store serves nothing at is refused by the
/// create itself, and no resource is left behind for it.
///
/// The rows differ along WHY nothing is served there: the bucket does not
/// exist, or it exists and holds no such key.
#[tokio::test(flavor = "current_thread")]
async fn an_input_file_that_is_not_there_is_refused() {
    let harness = Harness::new();
    harness.create_bucket().await;

    for (case, name, s3_uri) in [
        (
            "a key the bucket does not hold",
            "pd-missing-key",
            format!("s3://{BUCKET}/parallel-data/absent.csv"),
        ),
        (
            "a bucket that does not exist",
            "pd-missing-bucket",
            "s3://translate-parallel-data-nowhere/input.csv".to_string(),
        ),
    ] {
        let (status, refused) = harness
            .call(
                "CreateParallelData",
                &json!({
                    "Name": name,
                    "ClientToken": format!("token-{name}"),
                    "ParallelDataConfig": {"S3Uri": s3_uri, "Format": "CSV"},
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused with 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidRequestException",
            "case {case:?}: expected InvalidRequestException, got {refused}"
        );
        assert_eq!(
            message(&refused),
            "INPUT_BUCKET_NOT_FOUND: The provided input S3 bucket does not exist.",
            "case {case:?}: expected the input-bucket sentence, got {refused}"
        );

        let (read_status, absent) = harness
            .call("GetParallelData", &json!({ "Name": name }))
            .await;
        assert_eq!(
            read_status, NOT_FOUND_STATUS,
            "case {case:?}: expected no resource to have been created, got {read_status} {absent}"
        );
    }
}

/// The ARN a resource carries is built from the Region and the name alone, so
/// two reads of one resource name one ARN and two names never collide.
#[test]
fn the_arn_names_the_region_and_the_resource() {
    for (case, region, name) in [
        ("the default Region", "us-east-1", "examples"),
        ("another Region", "eu-west-3", "examples"),
        ("another name in one Region", "us-east-1", "other-examples"),
    ] {
        let actual = super::parallel_data_arn(region, name);
        let expected = format!("arn:aws:translate:{region}:{ACCOUNT}:parallel-data/{name}");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
