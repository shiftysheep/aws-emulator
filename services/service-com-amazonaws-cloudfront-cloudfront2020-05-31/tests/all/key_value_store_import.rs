// SPDX-License-Identifier: CC0-1.0

//! `CreateKeyValueStore` with an `ImportSource`, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. Amazon S3 is MOUNTED beside CloudFront on the same engine, because the pairs
//! an imported store serves come from an object that store holds: the document the create
//! reads is one this suite really staged with `PutObject`. The key value store DATA PLANE is
//! mounted on it too, because that service is the one that OWNS a store's pairs — so what the
//! import loaded is read back through `GetKey` and `ListKeys`, the service's own reads, rather
//! than out of a record this suite inspected.
//!
//! The rules under test:
//!
//! 1. a create carrying an `ImportSource` loads every pair of the named JSON object into the
//!    new store, so a later `GetKey` over the store's ARN serves each of them, `ListKeys`
//!    enumerates exactly them, the store's own `DescribeKeyValueStore` counts exactly them —
//!    `ItemCount` the pairs and `TotalSizeInBytes` the BYTES of their keys and values — and a
//!    key the document does not hold is still not found;
//! 2. a store created from an import is a store like any other: it reports the identity the
//!    create minted, and the CLOCK — not a later call — owes it `READY`;
//! 3. a create whose import source could not be READ is refused and stores nothing, so no
//!    store ever reports an import that never happened;
//! 4. "In your account, the key value store names must be unique": a re-import under a name
//!    that is taken is refused with `EntityAlreadyExists` and the store holding that name
//!    keeps its own pairs — and the count, the byte size and the version token it answered for
//!    them — while the same document imported into a NEW name loads into that store.
//!
//! The table rows differ along everything these rules generalise over: which published form
//! the document is written in (the `data` list and the bare object of pairs), how many pairs
//! it holds, the content of those keys and values (text outside ASCII, characters JSON
//! escapes, the empty value), the shape of the object key the document is staged at, and —
//! for the refusals — which way the source cannot be read.

use std::collections::BTreeMap;
use std::time::Instant;

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    IMPORT_SOURCE_ABSENT_REASON, IMPORT_SOURCE_INVALID_REASON, KVS_STATUS_READY,
};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{
    call_from_host, Answer, API_VERSION, HOST, POLL_INTERVAL, READY_DEADLINE,
};
use crate::key_value_store_lifecycle::escape;

/// The Region the import documents below are staged in. An Amazon S3 object ARN carries no
/// Region field, so this is the Region of the hop that stages them, not of the ARN.
const REGION: &str = "us-east-1";

/// The bucket this suite stages its import documents in.
const IMPORT_BUCKET: &str = "cloudfront-kvs-import-sources";

/// The `Host` a client of the key value store DATA PLANE addresses, whose first label names
/// that service.
const DATA_PLANE_HOST: &str = "cloudfront-keyvaluestore.us-east-1.amazonaws.com";

// ---------------------------------------------------------------------------
// The emulator: CloudFront, the object store an import reads, and the data
// plane that serves the imported pairs
// ---------------------------------------------------------------------------

/// The three services over ONE shared engine, with a callback into the same router so this
/// suite stages documents through Amazon S3's own API — the very seam the handler reads them
/// over.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_cloudfrontkeyvaluestore_cloudfrontkeyvaluestore::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// The Amazon S3 client, built by the one shared constructor over the in-process
    /// callback, so this suite's writes land in the store the handler reads.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// Create [`IMPORT_BUCKET`], the bucket every staged document lives in.
    async fn import_bucket(&self) {
        self.s3()
            .create_bucket()
            .bucket(IMPORT_BUCKET)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {IMPORT_BUCKET} must succeed, got {error:?}"));
    }

    /// Put `body` at `key` of [`IMPORT_BUCKET`].
    async fn stage(&self, key: &str, body: &str) {
        self.s3()
            .put_object()
            .bucket(IMPORT_BUCKET)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from(
                body.as_bytes().to_vec(),
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("staging {key} must succeed, got {error:?}"));
    }

    /// `POST /2020-05-31/key-value-store` with the request document `body`.
    async fn create(&self, body: &str) -> Answer {
        call_from_host(
            &self.router,
            HOST,
            "POST",
            &format!("/{API_VERSION}/key-value-store"),
            Some(body),
            &[],
        )
        .await
    }

    /// `GET /2020-05-31/key-value-store/{Name}`.
    async fn describe(&self, name: &str) -> Answer {
        call_from_host(
            &self.router,
            HOST,
            "GET",
            &format!("/{API_VERSION}/key-value-store/{name}"),
            None,
            &[],
        )
        .await
    }

    /// One request to the key value store DATA PLANE, which speaks restJson1 on its own host.
    async fn data_plane(&self, method: &str, path: &str) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", DATA_PLANE_HOST)
            .body(bytes::Bytes::new())
            .expect("the data plane request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = String::from_utf8_lossy(response.body()).to_string();
        let body = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        (status, body)
    }

    /// `DescribeKeyValueStore` over the store `kvs_arn`: the status, the payload, and the
    /// `ETag` that service answers in the response HEADER the model binds it to
    /// (`smithy_query(query="operation",operation="DescribeKeyValueStore")` of the data
    /// plane's model: `ETag` is `@httpHeader("ETag")` and required).
    async fn describe_store(&self, kvs_arn: &str) -> (u16, serde_json::Value, String) {
        let request = http::Request::builder()
            .method("GET")
            .uri(format!("/key-value-stores/{}", segment(kvs_arn)))
            .header("host", DATA_PLANE_HOST)
            .body(bytes::Bytes::new())
            .expect("the data plane request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = String::from_utf8_lossy(response.body()).to_string();
        let body = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        (status, body, etag)
    }

    /// `GetKey` over the store `kvs_arn`.
    async fn get_key(&self, kvs_arn: &str, key: &str) -> (u16, serde_json::Value) {
        self.data_plane(
            "GET",
            &format!(
                "/key-value-stores/{}/keys/{}",
                segment(kvs_arn),
                segment(key)
            ),
        )
        .await
    }

    /// `ListKeys` over the store `kvs_arn`, as the pairs it reported.
    async fn list_keys(&self, kvs_arn: &str) -> BTreeMap<String, String> {
        let (status, body) = self
            .data_plane("GET", &format!("/key-value-stores/{}/keys", segment(kvs_arn)))
            .await;
        assert_eq!(status, 200, "ListKeys must answer 200, got {status} {body}");
        body["Items"]
            .as_array()
            .unwrap_or_else(|| panic!("ListKeys must answer Items, got {body}"))
            .iter()
            .map(|item| {
                (
                    item["Key"].as_str().unwrap_or_default().to_string(),
                    item["Value"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }
}

/// Percent-encode one URI path segment, exactly as an SDK sends a non-greedy `@httpLabel`: a
/// store ARN carries `:` and `/`, both of which must arrive escaped.
///
/// `pub(crate)` so the sibling suite that drives the same import on a VERIFYING emulator
/// ([`crate::key_value_store_import_bucket_region`]) addresses the data plane the same way.
///
/// The encoding is the `percent-encoding` crate's, over RFC 3986's unreserved set, so this
/// suite states WHICH characters survive and nothing about how one is escaped.
pub(crate) fn segment(raw: &str) -> String {
    /// RFC 3986's unreserved set: every other character of a path segment is escaped.
    const UNRESERVED: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');

    ::percent_encoding::utf8_percent_encode(raw, UNRESERVED).to_string()
}

// ---------------------------------------------------------------------------
// The import documents, and the requests that name them
// ---------------------------------------------------------------------------

/// The `CreateKeyValueStoreRequest` XML naming the import source at `bucket`/`key`.
///
/// `SourceType` is the one value `ImportSourceType` declares, and `SourceARN` is the Amazon S3
/// object ARN of the staged document — the form an import source's ARN takes, whose Region and
/// account fields are empty.
///
/// `pub(crate)` for the same reason [`segment`] is: one request document, written once.
pub(crate) fn request_xml(name: &str, source_arn: &str) -> String {
    format!(
        "<CreateKeyValueStoreRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{}</Name>\
         <ImportSource><SourceType>S3</SourceType><SourceARN>{}</SourceARN></ImportSource>\
         </CreateKeyValueStoreRequest>",
        escape(name),
        escape(source_arn)
    )
}

/// The ARN of the object `key` of [`IMPORT_BUCKET`], as an import source names it.
fn source_arn(key: &str) -> String {
    format!("arn:aws:s3:::{IMPORT_BUCKET}/{key}")
}

/// One import under test: the document staged, and the pairs the store must then hold.
struct Import {
    case: &'static str,
    /// The store name the create asks for.
    name: &'static str,
    /// The object key the document is staged at, under [`IMPORT_BUCKET`].
    key: &'static str,
    /// The document's bytes, as a client wrote them.
    document: &'static str,
    /// The pairs that document holds, as `(Key, Value)`.
    pairs: &'static [(&'static str, &'static str)],
}

impl Import {
    /// The pairs the store must hold, keyed as the data plane keys them.
    fn expected(&self) -> BTreeMap<String, String> {
        self.pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// `TotalSizeInBytes` the store must report once this document is loaded: the summed BYTE
    /// length of every imported key and value — bytes, not characters, which is what a row
    /// whose text lies outside ASCII distinguishes.
    fn expected_bytes(&self) -> i64 {
        self.pairs
            .iter()
            .map(|(key, value)| (key.len() + value.len()) as i64)
            .sum()
    }
}

/// The imports rules 1 and 2 are asserted over.
///
/// The rows differ along the document's form, its pair count, the content of its keys and
/// values, and the shape of the object key it is staged at.
fn import_table() -> Vec<Import> {
    vec![
        Import {
            case: "the published data list, three pairs, a prefixed object key",
            name: "edge-config",
            key: "pairs/seed.json",
            document: r#"{"data":[{"key":"greeting","value":"hello"},
                                  {"key":"farewell","value":"bye"},
                                  {"key":"locale","value":"en-GB"}]}"#,
            pairs: &[
                ("farewell", "bye"),
                ("greeting", "hello"),
                ("locale", "en-GB"),
            ],
        },
        Import {
            case: "the pairs as the document's own members, two of them",
            name: "edge_feature-flags",
            key: "flags.json",
            document: r#"{"beta":"on","canary":"off"}"#,
            pairs: &[("beta", "on"), ("canary", "off")],
        },
        Import {
            case: "one pair whose key and value lie outside ASCII",
            name: "edge-greetings",
            key: "nested/prefix/grüße.json",
            document: r#"{"data":[{"key":"gruß","value":"schöne grüße"}]}"#,
            pairs: &[("gruß", "schöne grüße")],
        },
        Import {
            case: "values carrying the characters JSON escapes, and an empty value",
            name: "edge-templates",
            key: "templates.json",
            document: r#"{"quoted":"a \"quoted\" value","lines":"first\nsecond","blank":""}"#,
            pairs: &[
                ("blank", ""),
                ("lines", "first\nsecond"),
                ("quoted", "a \"quoted\" value"),
            ],
        },
        Import {
            case: "a document holding no pair at all",
            name: "edge-empty",
            key: "empty.json",
            document: r#"{"data":[]}"#,
            pairs: &[],
        },
    ]
}

/// The `ARN` the create reported for the store it made, after asserting the answer is the
/// create's own 201.
fn created_arn(answer: &Answer, case: &str) -> String {
    assert_eq!(
        answer.status, 201,
        "case {case}: expected HTTP 201 from CreateKeyValueStore, got {} with {}",
        answer.status, answer.raw
    );
    answer
        .root()
        .find_text("ARN")
        .unwrap_or_else(|| panic!("case {case}: the create reported no ARN, got {}", answer.raw))
        .to_string()
}

/// Look again until the store `name` reports itself [`KVS_STATUS_READY`] — the status the
/// CLOCK owes a store CloudFront has accepted — or the deadline passes, which fails the case.
///
/// The CONDITION is what is waited for, never a span of the host's clock.
async fn awaited_ready(emulator: &Emulator, case: &str, name: &str) -> Answer {
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = emulator.describe(name).await;
        if read.root().find_text("Status").unwrap_or_default() == KVS_STATUS_READY {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the store never reached {KVS_STATUS_READY}, last answer {}",
            read.raw
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// RULES 1 and 2: a create carrying an import source loads every pair of the named document
/// into the new store — so `GetKey` serves each pair, `ListKeys` enumerates exactly them and a
/// key the document does not hold is not found — and the store itself reaches `READY`.
#[tokio::test]
async fn an_import_source_loads_every_pair_of_its_document_into_the_new_store() {
    let emulator = Emulator::new();
    emulator.import_bucket().await;
    for import in import_table() {
        let case = import.case;
        emulator.stage(import.key, import.document).await;
        let created = emulator
            .create(&request_xml(import.name, &source_arn(import.key)))
            .await;
        let arn = created_arn(&created, case);

        // RULE 2: the clock owes the store the terminal status; the create answered the
        // transient one.
        let read = awaited_ready(&emulator, case, import.name).await;
        let reported = read.root().find_text("ARN").unwrap_or_default();
        assert_eq!(
            reported, arn,
            "case {case}: the describe must answer the ARN the create minted, got {}",
            read.raw
        );

        // RULE 1: every pair of the document, read back through the service that owns the
        // store's data.
        let expected = import.expected();
        for (key, value) in &expected {
            let (status, body) = emulator.get_key(&arn, key).await;
            assert_eq!(
                status, 200,
                "case {case}: expected GetKey({key:?}) to answer 200, got {status} {body}"
            );
            let served = body["Value"].as_str().unwrap_or_default();
            assert_eq!(
                served, value,
                "case {case}: expected GetKey({key:?}) to serve {value:?}, got {served:?}"
            );
            let counted = body["ItemCount"].as_i64().unwrap_or_default();
            assert_eq!(
                counted,
                expected.len() as i64,
                "case {case}: expected the store to hold {} pairs, got {counted}",
                expected.len()
            );
        }

        let listed = emulator.list_keys(&arn).await;
        assert_eq!(
            listed, expected,
            "case {case}: expected ListKeys to enumerate exactly the document's pairs, got \
             {listed:?}"
        );

        // RULE 1, from the store's OWN describe: the store the import filled counts exactly the
        // document's pairs and their key and value bytes, under the ARN the create minted.
        let (status, described, etag) = emulator.describe_store(&arn).await;
        assert_eq!(
            status, 200,
            "case {case}: expected DescribeKeyValueStore to answer 200, got {status} {described}"
        );
        let counted = described["ItemCount"].as_i64().unwrap_or_default();
        assert_eq!(
            counted,
            expected.len() as i64,
            "case {case}: expected the store to report {} pairs, got {counted} in {described}",
            expected.len()
        );
        let sized = described["TotalSizeInBytes"].as_i64().unwrap_or_default();
        assert_eq!(
            sized,
            import.expected_bytes(),
            "case {case}: expected the store to report {} bytes of key and value data, got \
             {sized} in {described}",
            import.expected_bytes()
        );
        let reported_arn = described["KvsARN"].as_str().unwrap_or_default();
        assert_eq!(
            reported_arn, arn,
            "case {case}: expected the describe to answer the store's own ARN, got {described}"
        );
        assert!(
            described["Created"].is_number() || described["Created"].is_string(),
            "case {case}: expected the describe to answer when the store was created, got \
             {described}"
        );
        assert!(
            !etag.is_empty(),
            "case {case}: expected the describe to answer an ETag header, got {etag:?}"
        );

        // A key the document does not hold was not imported either.
        let (status, body) = emulator.get_key(&arn, "never-imported").await;
        assert_eq!(
            status, 404,
            "case {case}: expected a key the document does not hold to be not found, got \
             {status} {body}"
        );
    }
}

/// RULE 3: a create whose import source could not be READ is refused and stores nothing.
///
/// The rows span each way the source cannot be read: a value that is no Amazon S3 object ARN
/// at all, one naming a bucket with no key, a bucket the object store does not hold, an object
/// the bucket does not hold, and an object whose bytes are no import document.
#[tokio::test]
async fn an_import_source_that_cannot_be_read_creates_no_store() {
    let emulator = Emulator::new();
    emulator.import_bucket().await;
    emulator.stage("prose.json", "greeting=hello").await;
    emulator
        .stage("numbers.json", r#"{"data":[{"key":"count","value":7}]}"#)
        .await;
    emulator.stage("list.json", r#"[{"key":"a","value":"b"}]"#).await;

    // (case, the `SourceARN` the create names, the reason the refusal states)
    let rows: &[(&str, String, &str)] = &[
        (
            "a value that is no ARN at all",
            format!("s3://{IMPORT_BUCKET}/pairs/seed.json"),
            IMPORT_SOURCE_INVALID_REASON,
        ),
        (
            "an ARN of another service's resource",
            "arn:aws:cloudfront::000000000000:key-value-store/seed".to_string(),
            IMPORT_SOURCE_INVALID_REASON,
        ),
        (
            "an ARN naming a bucket and no key",
            format!("arn:aws:s3:::{IMPORT_BUCKET}"),
            IMPORT_SOURCE_INVALID_REASON,
        ),
        (
            "a bucket the object store does not hold",
            "arn:aws:s3:::cloudfront-kvs-absent-bucket/seed.json".to_string(),
            IMPORT_SOURCE_ABSENT_REASON,
        ),
        (
            "an object the bucket does not hold",
            source_arn("never-staged.json"),
            IMPORT_SOURCE_ABSENT_REASON,
        ),
        (
            "an object that is no JSON at all",
            source_arn("prose.json"),
            IMPORT_SOURCE_INVALID_REASON,
        ),
        (
            "a document whose value is no string",
            source_arn("numbers.json"),
            IMPORT_SOURCE_INVALID_REASON,
        ),
        (
            "a document that is a JSON list rather than an object",
            source_arn("list.json"),
            IMPORT_SOURCE_INVALID_REASON,
        ),
    ];

    for (index, (case, arn, reason)) in rows.iter().enumerate() {
        // The name is the row's ordinal rather than its prose: `KeyValueStoreName` admits
        // `[a-zA-Z0-9-_]{1,64}` only, so a refusal of the SOURCE is not confused with one of
        // the name.
        let name = format!("refused-source-{index}");
        let answer = emulator.create(&request_xml(&name, arn)).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "InvalidArgument",
            "case {case}: expected InvalidArgument, got {}",
            answer.raw
        );
        let stated = answer.root().find_text("Message").unwrap_or_default();
        assert!(
            stated.contains(reason),
            "case {case}: expected the message to state {reason:?}, got {stated:?}"
        );

        // The refused create stored nothing: the name it named still names no store, and the
        // ARN nothing minted serves no pair.
        let read = emulator.describe(&name).await;
        assert_eq!(
            read.status, 404,
            "case {case}: the refused create must store nothing, got {} with {}",
            read.status, read.raw
        );
    }
}

/// RULE 4: a name names at most one key value store, so a re-import under a name that is taken
/// is refused and the store holding it keeps the pairs its own import loaded — while the same
/// document imported into a NEW name loads into that store.
#[tokio::test]
async fn a_re_import_under_a_taken_name_is_refused_and_keeps_the_stores_pairs() {
    let emulator = Emulator::new();
    emulator.import_bucket().await;
    let first = Import {
        case: "the name is taken",
        name: "only-one",
        key: "first.json",
        document: r#"{"data":[{"key":"greeting","value":"hello"}]}"#,
        pairs: &[("greeting", "hello")],
    };
    // A second, DIFFERENT document, so a store whose pairs were replaced rather than a create
    // that was refused would be visible in what the store serves.
    let replacement = Import {
        case: "the replacement document",
        name: "another-one",
        key: "second.json",
        document: r#"{"data":[{"key":"greeting","value":"guten tag"},
                              {"key":"locale","value":"de-DE"}]}"#,
        pairs: &[("greeting", "guten tag"), ("locale", "de-DE")],
    };
    emulator.stage(first.key, first.document).await;
    emulator.stage(replacement.key, replacement.document).await;

    let created = emulator
        .create(&request_xml(first.name, &source_arn(first.key)))
        .await;
    let arn = created_arn(&created, first.case);

    // What the store reports BEFORE the refused re-import, so what it reports after is
    // compared against the store's own earlier answer rather than against a literal.
    let (status, before, etag_before) = emulator.describe_store(&arn).await;
    assert_eq!(
        status, 200,
        "case {}: expected DescribeKeyValueStore to answer 200, got {status} {before}",
        first.case
    );

    let repeat = emulator
        .create(&request_xml(first.name, &source_arn(replacement.key)))
        .await;
    assert_eq!(
        repeat.status, 409,
        "case {}: expected HTTP 409 for a re-import under a taken name, got {} with {}",
        first.case, repeat.status, repeat.raw
    );
    assert_eq!(
        repeat.error_code(),
        "EntityAlreadyExists",
        "case {}: expected EntityAlreadyExists, got {}",
        first.case,
        repeat.raw
    );

    // The store that holds the name keeps the pairs its own import loaded.
    let listed = emulator.list_keys(&arn).await;
    assert_eq!(
        listed,
        first.expected(),
        "case {}: the refused re-import must leave the store's pairs alone, got {listed:?}",
        first.case
    );

    // Nothing of the store moved: the refused create wrote no pair into it, so its own count,
    // its byte size and the version token a caller's `If-Match` is checked against are the ones
    // it answered before.
    let (status, after, etag_after) = emulator.describe_store(&arn).await;
    assert_eq!(
        status, 200,
        "case {}: expected DescribeKeyValueStore to answer 200, got {status} {after}",
        first.case
    );
    for member in ["ItemCount", "TotalSizeInBytes"] {
        assert_eq!(
            after[member], before[member],
            "case {}: the refused re-import must leave {member} alone, got {after} after {before}",
            first.case
        );
    }
    assert_eq!(
        etag_after, etag_before,
        "case {}: the refused re-import must leave the store's ETag alone, got {etag_after:?} \
         after {etag_before:?}",
        first.case
    );

    // The same document imported into a NEW name loads into that store, and into no other.
    let other = emulator
        .create(&request_xml(replacement.name, &source_arn(replacement.key)))
        .await;
    let other_arn = created_arn(&other, replacement.case);
    assert_ne!(
        other_arn, arn,
        "case {}: a second store must be minted its own ARN, got {other_arn}",
        replacement.case
    );
    let listed = emulator.list_keys(&other_arn).await;
    assert_eq!(
        listed,
        replacement.expected(),
        "case {}: expected the replacement document's pairs, got {listed:?}",
        replacement.case
    );
    let listed = emulator.list_keys(&arn).await;
    assert_eq!(
        listed,
        first.expected(),
        "case {}: the first store's pairs must be untouched, got {listed:?}",
        first.case
    );
}
