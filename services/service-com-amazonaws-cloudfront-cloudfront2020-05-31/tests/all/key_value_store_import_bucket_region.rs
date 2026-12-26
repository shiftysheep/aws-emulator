// SPDX-License-Identifier: CC0-1.0

//! `CreateKeyValueStore` with an `ImportSource` whose bucket lives WHEREVER it was created —
//! on an emulator that VERIFIES request signatures, which is how it serves traffic.
//!
//! The rule under test: an `ImportSource$SourceARN` is an Amazon S3 OBJECT ARN
//! (`arn:aws:s3:::<bucket>/<key>`), whose Region field is empty, so the address states only a
//! bucket and a key — and the document it names is read wherever that bucket lives, never at a
//! Region the address does not carry.
//!
//! What this suite adds beside [`crate::key_value_store_import`], whose buckets all live in the
//! one Region its own client addresses, is the axis that suite cannot see. Amazon S3 serves a
//! bucket at the endpoint of the Region it LIVES in: a request whose SigV4 credential scope
//! names another Region is refused for its authorization header rather than answered about the
//! object — and the object store holds a request to that only when the key it was signed with
//! is one this process publishes, which is the key its own in-process calls carry once request
//! authentication is on. So on a verifying emulator an import read addressed to a Region
//! CloudFront picked establishes nothing about a bucket living anywhere else, and the create is
//! refused `InvalidArgument` for a document that is exactly the published import format. Every
//! call below therefore carries the signature that emulator's own key pair produces, and the
//! bucket's Region is the column that varies.
//!
//! The rows differ along what the rule generalises over: the Region the bucket was created in —
//! the partition's leader Region, where a bucket needs no location constraint at all, and three
//! Regions on three continents that each need one.
//!
//! The pairs are read back through the key value store DATA PLANE, the service that OWNS a
//! store's data, so what is asserted is what a client of that store is served.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::KVS_STATUS_READY;

use crate::distribution_lifecycle::{
    answered, Answer, API_VERSION, HOST, POLL_INTERVAL, READY_DEADLINE,
};
use crate::key_value_store_import::{request_xml, segment};

/// The Region every CloudFront call below is signed for. CloudFront is a global service, and
/// this is the Region its credential scope names.
const SIGNING_REGION: &str = "us-east-1";

/// The signing name of the CloudFront control plane, which the create is signed for.
const CONTROL_PLANE_SIGNING_NAME: &str = "cloudfront";

/// The signing name of the key value store data plane, which the reads below are signed for
/// (`smithy_query(query="service_info")` of that model reports it as both `sigv4Name` and
/// `endpointPrefix`).
const DATA_PLANE_SIGNING_NAME: &str = "cloudfront-keyvaluestore";

/// The `Host` a client of the key value store data plane addresses.
const DATA_PLANE_HOST: &str = "cloudfront-keyvaluestore.us-east-1.amazonaws.com";

// ---------------------------------------------------------------------------
// The emulator: CloudFront, the object store an import reads, and the data
// plane that serves the imported pairs — all verifying signatures
// ---------------------------------------------------------------------------

/// The three services over ONE shared engine, on a router that verifies every request's
/// signature, with a callback into the same router: the document the create reads is one this
/// suite really staged with `PutObject`, and the import hop CloudFront makes carries the key
/// pair this process publishes.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The one configuration in which Amazon S3 judges the credential scope of the import
        // hop at all: the hop then signs with the pair this process published, whose secret the
        // object store can read.
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_cloudfrontkeyvaluestore_cloudfrontkeyvaluestore::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// The Amazon S3 client addressed to `region`, built by the one shared constructor over the
    /// in-process callback, so this suite's writes land in the store the handler reads and are
    /// signed the way every in-process call is.
    fn s3_in(&self, region: &str) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, region)
    }

    /// Create `bucket` IN `region`: a bucket outside the partition's leader Region carries the
    /// location constraint that puts it there, exactly as a client creates one.
    async fn bucket_in(&self, bucket: &str, region: &str) {
        let mut create = self.s3_in(region).create_bucket().bucket(bucket);
        if region != SIGNING_REGION {
            create = create.create_bucket_configuration(
                aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(region))
                    .build(),
            );
        }
        create
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} in {region} must succeed: {error:?}"));
    }

    /// Put `body` at `key` of `bucket`, at the endpoint of the Region that bucket lives in.
    async fn stage(&self, region: &str, bucket: &str, key: &str, body: &str) {
        self.s3_in(region)
            .put_object()
            .bucket(bucket)
            .key(key)
            .content_type("application/json")
            .body(aws_sdk_s3::primitives::ByteStream::from(
                body.as_bytes().to_vec(),
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("staging {bucket}/{key} must succeed: {error:?}"));
    }

    /// One request through the router, SIGNED for `signing_name` the way an in-process call of
    /// this emulator is signed — which is what a verifying front door accepts.
    async fn signed(
        &self,
        signing_name: &str,
        host: &str,
        method: &str,
        uri: &str,
        body: Option<&str>,
    ) -> Answer {
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host);
        if body.is_some() {
            builder = builder.header("content-type", "application/xml");
        }
        let mut request = builder
            .body(body.unwrap_or_default().as_bytes().to_vec())
            .expect("the request is well formed");
        service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            signing_name,
            SIGNING_REGION,
            &self.callback,
        )
        .await
        .unwrap_or_else(|error| panic!("signing {method} {uri} must succeed: {error}"));
        let (parts, payload) = request.into_parts();
        let response = self
            .router
            .dispatch(::http::Request::from_parts(parts, Bytes::from(payload)))
            .await;
        answered(response)
    }

    /// `POST /2020-05-31/key-value-store` with the request document `body`.
    async fn create(&self, body: &str) -> Answer {
        self.signed(
            CONTROL_PLANE_SIGNING_NAME,
            HOST,
            "POST",
            &format!("/{API_VERSION}/key-value-store"),
            Some(body),
        )
        .await
    }

    /// `GET /2020-05-31/key-value-store/{Name}`.
    async fn describe(&self, name: &str) -> Answer {
        self.signed(
            CONTROL_PLANE_SIGNING_NAME,
            HOST,
            "GET",
            &format!("/{API_VERSION}/key-value-store/{name}"),
            None,
        )
        .await
    }

    /// One data-plane read, as the status and the JSON document it answered.
    async fn data_plane(&self, path: &str) -> (u16, serde_json::Value) {
        let answer = self
            .signed(DATA_PLANE_SIGNING_NAME, DATA_PLANE_HOST, "GET", path, None)
            .await;
        let body = serde_json::from_str(&answer.raw).unwrap_or(serde_json::Value::Null);
        (answer.status, body)
    }

    /// `ListKeys` over the store `kvs_arn`, as the pairs it reported.
    async fn list_keys(&self, case: &str, kvs_arn: &str) -> BTreeMap<String, String> {
        let (status, body) = self
            .data_plane(&format!("/key-value-stores/{}/keys", segment(kvs_arn)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListKeys must answer 200, got {status} {body}"
        );
        body["Items"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: ListKeys must answer Items, got {body}"))
            .iter()
            .map(|item| {
                (
                    item["Key"].as_str().unwrap_or_default().to_string(),
                    item["Value"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    /// `DescribeKeyValueStore`'s `ItemCount` for the store `kvs_arn`.
    async fn item_count(&self, case: &str, kvs_arn: &str) -> i64 {
        let (status, body) = self
            .data_plane(&format!("/key-value-stores/{}", segment(kvs_arn)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeKeyValueStore must answer 200, got {status} {body}"
        );
        body["ItemCount"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: DescribeKeyValueStore must report ItemCount, got {body}")
        })
    }

    /// Look again until the store `name` reports itself [`KVS_STATUS_READY`] — the status the
    /// CLOCK owes a store CloudFront has accepted — or the deadline passes, which fails the
    /// case. The CONDITION is what is waited for, never a span of the host's clock.
    async fn awaited_ready(&self, case: &str, name: &str) -> Answer {
        let deadline = Instant::now() + READY_DEADLINE;
        loop {
            let read = self.describe(name).await;
            if read.root().find_text("Status").unwrap_or_default() == KVS_STATUS_READY {
                return read;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the store never reached {KVS_STATUS_READY}, last answer {}",
                read.raw
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

// ---------------------------------------------------------------------------
// The rows: one bucket per Region, each holding its own document
// ---------------------------------------------------------------------------

/// One import under test: the Region the bucket lives in, and the pairs its document holds.
struct Row {
    case: &'static str,
    /// The Region the bucket is CREATED in — the only Region its endpoint serves it at.
    region: &'static str,
    bucket: &'static str,
    key: &'static str,
    /// The store name the create asks for (`KeyValueStoreName` admits `[a-zA-Z0-9-_]{1,64}`).
    name: &'static str,
    document: &'static str,
    pairs: &'static [(&'static str, &'static str)],
}

impl Row {
    /// The pairs the store must hold once the import has run.
    fn expected(&self) -> BTreeMap<String, String> {
        self.pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The `SourceARN` naming this row's document: an Amazon S3 object ARN, whose Region and
    /// account fields are empty, so it states nothing about where the bucket lives.
    fn source_arn(&self) -> String {
        format!("arn:aws:s3:::{}/{}", self.bucket, self.key)
    }
}

/// The rows. Each document holds its own pairs, so a store seeded from another row's bucket
/// would be visible in what it serves.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bucket in the partition's leader Region, created with no location constraint",
            region: "us-east-1",
            bucket: "cf-kvs-import-leader-region",
            key: "pairs/seed.json",
            name: "imported-from-the-leader-region",
            document: r#"{"data":[{"key":"greeting","value":"hello from the leader region"},
                                  {"key":"locale","value":"en-US"}]}"#,
            pairs: &[("greeting", "hello from the leader region"), ("locale", "en-US")],
        },
        Row {
            case: "a bucket on the Pacific coast",
            region: "us-west-2",
            bucket: "cf-kvs-import-us-west-2",
            key: "pairs/seed.json",
            name: "imported-from-us-west-2",
            document: r#"{"data":[{"key":"route-abc123","value":"/tenants/alpha"},
                                  {"key":"flag.beta","value":"on"},
                                  {"key":"greeting","value":"hello from the seed file"}]}"#,
            pairs: &[
                ("flag.beta", "on"),
                ("greeting", "hello from the seed file"),
                ("route-abc123", "/tenants/alpha"),
            ],
        },
        Row {
            case: "a bucket in Europe, whose document is the bare object of pairs",
            region: "eu-central-1",
            bucket: "cf-kvs-import-eu-central-1",
            key: "nested/prefix/flags.json",
            name: "imported_from-eu-central-1",
            document: r#"{"beta":"on","canary":"off"}"#,
            pairs: &[("beta", "on"), ("canary", "off")],
        },
        Row {
            case: "a bucket in the southern hemisphere, holding one pair outside ASCII",
            region: "ap-southeast-2",
            bucket: "cf-kvs-import-ap-southeast-2",
            key: "grüße.json",
            name: "imported-from-ap-southeast-2",
            document: r#"{"data":[{"key":"gruß","value":"schöne grüße"}]}"#,
            pairs: &[("gruß", "schöne grüße")],
        },
    ]
}

/// The `ARN` the create reported for the store it made, after asserting the answer is the
/// create's own 201.
fn created_arn(answer: &Answer, case: &str) -> String {
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected HTTP 201 from CreateKeyValueStore, got {} with {}",
        answer.status, answer.raw
    );
    answer
        .root()
        .find_text("ARN")
        .unwrap_or_else(|| panic!("case {case:?}: the create reported no ARN, got {}", answer.raw))
        .to_string()
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// RULE: the document an `ImportSource` names is read wherever its bucket lives — the address
/// states a bucket and a key and no Region at all — so a create naming it is accepted, the store
/// settles `READY`, and the data plane serves exactly that document's pairs.
#[tokio::test]
async fn an_import_reads_its_document_wherever_the_bucket_lives() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        emulator.bucket_in(row.bucket, row.region).await;
        emulator
            .stage(row.region, row.bucket, row.key, row.document)
            .await;

        let created = emulator
            .create(&request_xml(row.name, &row.source_arn()))
            .await;
        let arn = created_arn(&created, case);

        let read = emulator.awaited_ready(case, row.name).await;
        let reported = read.root().find_text("ARN").unwrap_or_default();
        assert_eq!(
            reported, arn,
            "case {case:?}: the describe must answer the ARN the create minted, got {}",
            read.raw
        );

        let expected = row.expected();
        let listed = emulator.list_keys(case, &arn).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected ListKeys to enumerate exactly the document's pairs, got \
             {listed:?}"
        );
        let counted = emulator.item_count(case, &arn).await;
        assert_eq!(
            counted,
            expected.len() as i64,
            "case {case:?}: expected the store to report {} pairs, got {counted}",
            expected.len()
        );
    }
}

/// RULE: "In your account, the key value store names must be unique" — so a second create for a
/// name that is taken is refused `EntityAlreadyExists` and the store holding that name keeps the
/// pairs its own import loaded, however the second import's bucket is addressed.
#[tokio::test]
async fn a_re_import_under_a_taken_name_keeps_the_stores_pairs() {
    let emulator = Emulator::new();
    let rows = rows();
    let first = &rows[1];
    let replacement = &rows[2];
    for row in [first, replacement] {
        emulator.bucket_in(row.bucket, row.region).await;
        emulator
            .stage(row.region, row.bucket, row.key, row.document)
            .await;
    }

    let created = emulator
        .create(&request_xml(first.name, &first.source_arn()))
        .await;
    let arn = created_arn(&created, first.case);

    let repeat = emulator
        .create(&request_xml(first.name, &replacement.source_arn()))
        .await;
    assert_eq!(
        repeat.status, 409,
        "case {:?}: expected HTTP 409 for a re-import under a taken name, got {} with {}",
        first.case, repeat.status, repeat.raw
    );
    assert_eq!(
        repeat.error_code(),
        "EntityAlreadyExists",
        "case {:?}: expected EntityAlreadyExists, got {}",
        first.case,
        repeat.raw
    );

    let listed = emulator.list_keys(first.case, &arn).await;
    assert_eq!(
        listed,
        first.expected(),
        "case {:?}: the refused re-import must leave the store's pairs alone, got {listed:?}",
        first.case
    );

    // The same document imported under a NEW name loads into that store, so the refusal above
    // was about the name rather than about a document that could not be read.
    let other = emulator
        .create(&request_xml(replacement.name, &replacement.source_arn()))
        .await;
    let other_arn = created_arn(&other, replacement.case);
    let listed = emulator.list_keys(replacement.case, &other_arn).await;
    assert_eq!(
        listed,
        replacement.expected(),
        "case {:?}: expected the replacement document's pairs, got {listed:?}",
        replacement.case
    );
}
