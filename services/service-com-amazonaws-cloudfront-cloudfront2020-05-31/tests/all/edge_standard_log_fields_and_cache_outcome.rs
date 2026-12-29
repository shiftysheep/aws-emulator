// SPDX-License-Identifier: CC0-1.0

//! STANDARD LOGGING (the distribution's own `Logging` configuration): the FIELD SET one
//! delivered access-log file names, and the CACHE OUTCOME each of its records reports.
//!
//! RULE: every record of a standard access-log file states the published legacy field set in
//! the published order, and the three result-type fields of a record report how the edge
//! classified the answer it served that request — an answer the edge cache held is a hit, one
//! an origin produced for this request is a miss, and one no object came out of is an error —
//! while a distribution whose `Logging` is not enabled delivers no file at all.
//!
//! What this suite adds beside [`crate::edge_standard_logging_to_s3`], which states that a
//! served request leaves a file in the configured bucket under the configured prefix and that
//! the record carries that request's own method, path, status and cookies: that suite reads a
//! handful of field NAMES out of the header and drives every row under a cache policy that
//! caches nothing, so it says nothing about the field set as a whole or about a request the
//! edge cache answers. Here the header is held to the published list — every name, in order —
//! and the rows are driven under the managed cache policy whose behaviour HOLDS what it is
//! allowed to cache, so the same object read twice is a miss and then a hit, with a
//! logging-disabled twin distribution driven over the same objects as the control.
//!
//! The rows differ along what the rule generalises over: which distribution serves the request
//! (the one that logs and the twin that does not), which object is asked for, whether the edge
//! cache already holds the answer, and whether an object came out of it at all.

use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

use crate::distribution_lifecycle::{awaited_deployment, call, API_VERSION};
use crate::edge_origin_response_headers::{CACHING_OPTIMIZED, HIT, MISS};
use crate::edge_signed_access::view;
use crate::standard_logging_bucket::{Emulator, Ownership, REGION};

/// The bucket the origin objects live in, and the two objects the viewers ask for.
const ORIGIN_BUCKET: &str = "cf-field-set-origin";
/// See [`ORIGIN_BUCKET`].
const FIRST_KEY: &str = "first.html";
/// See [`ORIGIN_BUCKET`].
const SECOND_KEY: &str = "second.html";
/// A key the origin bucket does NOT hold, so the answer the edge serves for it is one no
/// object came out of.
const ABSENT_KEY: &str = "missing.html";

/// The bucket both distributions name, and the prefix each of them names in it: the one that
/// logs delivers under [`LOGGED_PREFIX`], and the twin that does not names [`SILENT_PREFIX`],
/// which must stay empty.
const LOG_BUCKET: &str = "cf-field-set-logs";
/// See [`LOG_BUCKET`].
const LOGGED_PREFIX: &str = "cf-std/";
/// See [`LOG_BUCKET`].
const SILENT_PREFIX: &str = "cf-off/";

/// The fields a standard access-log file names, in the order it names them.
///
/// The CloudFront developer guide's standard log file fields, read in that order by every
/// consumer of such a file. Written out here rather than imported, because what is under test
/// is that the SERVICE states this list: a test reading the service's own constant would hold
/// nothing.
const PUBLISHED_FIELDS: [&str; 33] = [
    "date",
    "time",
    "x-edge-location",
    "sc-bytes",
    "c-ip",
    "cs-method",
    "cs(Host)",
    "cs-uri-stem",
    "sc-status",
    "cs(Referer)",
    "cs(User-Agent)",
    "cs-uri-query",
    "cs(Cookie)",
    "x-edge-result-type",
    "x-edge-request-id",
    "x-host-header",
    "cs-protocol",
    "cs-bytes",
    "time-taken",
    "x-forwarded-for",
    "ssl-protocol",
    "ssl-cipher",
    "x-edge-response-result-type",
    "cs-protocol-version",
    "fle-status",
    "fle-encrypted-fields",
    "c-port",
    "time-to-first-byte",
    "x-edge-detailed-result-type",
    "sc-content-type",
    "sc-content-len",
    "sc-range-start",
    "sc-range-end",
];

/// The field a record reports the edge's classification of the answer in, and the one that
/// reports the same classification as the response was returned to the viewer under.
const RESULT_TYPE_FIELD: &str = "x-edge-result-type";
/// See [`RESULT_TYPE_FIELD`].
const RESPONSE_RESULT_TYPE_FIELD: &str = "x-edge-response-result-type";

/// The DETAILED classification, which "contains the same value as `x-edge-result-type`, except
/// [for] an error" — so it is held to the classification for every row but the error one, where
/// it is held only to naming a type of error at all.
const DETAILED_RESULT_TYPE_FIELD: &str = "x-edge-detailed-result-type";

/// The classification an answer no object came out of carries.
const ERROR_RESULT_TYPE: &str = "Error";

/// The two header lines of the file format, and the delimiters its two halves use.
const VERSION_LINE: &str = "#Version: 1.0";
const FIELDS_PREFIX: &str = "#Fields: ";
const FIELD_DELIMITER: char = '\t';
const FIELD_NAME_DELIMITER: char = ' ';

/// The placeholder a record carries for a field this request has no value for.
const NO_VALUE: &str = "-";

/// How long the suite waits for the files of the served requests to appear in the bucket, and
/// how often it looks. The wait is on the CONDITION — the objects the bucket holds — with a
/// deadline far past the work one delivery is, so this bound only decides when a delivery that
/// never happens is reported as a failure.
const POLL_EVERY: Duration = Duration::from_millis(25);
const DELIVERED_WITHIN: Duration = Duration::from_secs(60);

/// One request this suite drives through one of the two distributions, and what the edge and
/// the delivered log must say about it.
struct Probe {
    case: &'static str,
    /// Whether the request goes through the distribution whose `Logging` is enabled.
    logged: bool,
    /// The object the viewer asks for.
    key: &'static str,
    /// The status the edge answers the viewer.
    status: u16,
    /// `X-Cache`: who produced the answer, as the edge reports it to the viewer.
    x_cache: &'static str,
    /// What the record of this request states for [`RESULT_TYPE_FIELD`], or `None` where the
    /// distribution serving it delivers no record at all.
    result_type: Option<&'static str>,
}

/// The rows, in the order they are driven: the silent twin is read FIRST, so the files the
/// logging distribution delivers afterwards are evidence that the twin's prefix had every
/// chance to receive one and received none.
fn probes() -> Vec<Probe> {
    vec![
        Probe {
            case: "the silent twin's first read of an object",
            logged: false,
            key: FIRST_KEY,
            status: 200,
            x_cache: MISS,
            result_type: None,
        },
        Probe {
            case: "the silent twin's second read of the same object",
            logged: false,
            key: FIRST_KEY,
            status: 200,
            x_cache: HIT,
            result_type: None,
        },
        Probe {
            case: "the first read of an object the origin holds",
            logged: true,
            key: FIRST_KEY,
            status: 200,
            x_cache: MISS,
            result_type: Some("Miss"),
        },
        Probe {
            case: "the immediately following read of that same object",
            logged: true,
            key: FIRST_KEY,
            status: 200,
            x_cache: HIT,
            result_type: Some("Hit"),
        },
        Probe {
            case: "the first read of another object",
            logged: true,
            key: SECOND_KEY,
            status: 200,
            x_cache: MISS,
            result_type: Some("Miss"),
        },
        Probe {
            case: "that other object again",
            logged: true,
            key: SECOND_KEY,
            status: 200,
            x_cache: HIT,
            result_type: Some("Hit"),
        },
        Probe {
            case: "a key the origin does not hold",
            logged: true,
            key: ABSENT_KEY,
            status: 404,
            x_cache: MISS,
            result_type: Some(ERROR_RESULT_TYPE),
        },
    ]
}

/// The `DistributionConfig` of one of the two distributions: the origin bucket as an Amazon S3
/// origin, the managed cache policy whose behaviour holds what it may cache, and the `Logging`
/// element this distribution runs under, in the order `DistributionConfig` declares its
/// members.
fn config(reference: &str, enabled: bool, prefix: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin><Id>origin-bucket</Id>\
         <DomainName>{ORIGIN_BUCKET}.s3.{REGION}.amazonaws.com</DomainName>\
         <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>origin-bucket</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId></DefaultCacheBehavior>\
         <Comment>standard logging field set</Comment>\
         <Logging><Enabled>{enabled}</Enabled><IncludeCookies>false</IncludeCookies>\
         <Bucket>{LOG_BUCKET}.s3.amazonaws.com</Bucket><Prefix>{prefix}</Prefix></Logging>\
         <Enabled>true</Enabled></DistributionConfig>"
    )
}

/// `CreateDistribution` with `config`, answering `(Id, DomainName)`.
async fn created(emulator: &Emulator, case: &str, config: &str) -> (String, String) {
    let answered = call(
        &emulator.router,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(config),
        None,
    )
    .await;
    assert_eq!(
        answered.status, 201,
        "case {case:?}: CreateDistribution answered {}: {}",
        answered.status, answered.raw
    );
    let read = |member: &str| {
        answered
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case:?}: the created distribution reports no {member}"))
            .to_string()
    };
    (read("Id"), read("DomainName"))
}

/// The keys the log bucket holds under `prefix`.
async fn listed(emulator: &Emulator, prefix: &str) -> Vec<String> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(LOG_BUCKET)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("listing {LOG_BUCKET} under {prefix:?} must succeed: {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key())
        .map(str::to_string)
        .collect()
}

/// The keys under `prefix` once there are at least `expected` of them, or as many as there
/// ever were within [`DELIVERED_WITHIN`].
///
/// The wait is on the CONDITION the listing reports, never on a span of the host's clock: a
/// delivery that has happened is one the listing shows.
async fn delivered(emulator: &Emulator, prefix: &str, expected: usize) -> Vec<String> {
    let polls = DELIVERED_WITHIN.as_millis() / POLL_EVERY.as_millis().max(1);
    let mut keys = listed(emulator, prefix).await;
    for _ in 0..polls {
        if keys.len() >= expected {
            break;
        }
        ::tokio::time::sleep(POLL_EVERY).await;
        keys = listed(emulator, prefix).await;
    }
    keys
}

/// The ONE record of the file at `key`, read by field name: the object is gunzipped, its two
/// header lines are held to the format's own — the version, and the published field set in the
/// published order — and the record's values are paired with those names.
async fn record_of(emulator: &Emulator, key: &str) -> BTreeMap<String, String> {
    let object = emulator
        .s3()
        .get_object()
        .bucket(LOG_BUCKET)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| panic!("reading {LOG_BUCKET}/{key} must succeed: {error:?}"));
    let bytes = object
        .body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("reading {key} must stream: {error:?}"))
        .into_bytes();
    let mut text = String::new();
    ::flate2::read::GzDecoder::new(bytes.as_ref())
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("case {key}: the file must be a gzip stream, got {error}"));
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some(VERSION_LINE),
        "case {key}: the file must state the format version first, got {text:?}"
    );
    let header = lines.next().unwrap_or_default();
    assert!(
        header.starts_with(FIELDS_PREFIX),
        "case {key}: the second line must name the fields, got {header:?}"
    );
    let fields: Vec<&str> = header
        .strip_prefix(FIELDS_PREFIX)
        .unwrap_or(header)
        .split(FIELD_NAME_DELIMITER)
        .collect();
    assert_eq!(
        fields,
        PUBLISHED_FIELDS.to_vec(),
        "case {key}: expected the published fields in the published order, got {fields:?}"
    );
    let values: Vec<&str> = lines
        .next()
        .unwrap_or_default()
        .split(FIELD_DELIMITER)
        .collect();
    assert_eq!(
        values.len(),
        fields.len(),
        "case {key}: expected one value per field, got {values:?} for {fields:?}"
    );
    fields
        .into_iter()
        .zip(values)
        .map(|(field, value)| (field.to_string(), value.to_string()))
        .collect()
}

/// Stand up the origin: two objects every viewer may read, so each row's answer comes from the
/// origin itself or from the edge cache that held it, and the LOG is what the row is about.
async fn staged_origin(emulator: &Emulator) {
    emulator
        .bucket(ORIGIN_BUCKET, Ownership::BucketOwnerPreferred)
        .await;
    for (key, body) in [
        (FIRST_KEY, "<html>the first object</html>"),
        (SECOND_KEY, "<html>the second object</html>"),
    ] {
        emulator
            .s3()
            .put_object()
            .bucket(ORIGIN_BUCKET)
            .key(key)
            .content_type("text/html")
            .body(::aws_sdk_s3::primitives::ByteStream::from(
                body.as_bytes().to_vec(),
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("putting {key} must succeed: {error:?}"));
    }
    emulator
        .s3()
        .put_public_access_block()
        .bucket(ORIGIN_BUCKET)
        .public_access_block_configuration(
            ::aws_sdk_s3::types::PublicAccessBlockConfiguration::builder()
                .block_public_acls(false)
                .ignore_public_acls(false)
                .block_public_policy(false)
                .restrict_public_buckets(false)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("the origin's public access settings must be stored: {error:?}")
        });
    emulator
        .s3()
        .put_bucket_policy()
        .bucket(ORIGIN_BUCKET)
        .policy(format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":\"*\",\"Action\":\"s3:GetObject\",\
             \"Resource\":\"arn:aws:s3:::{ORIGIN_BUCKET}/*\"}}]}}"
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the origin's policy must be stored: {error:?}"));
}

/// The whole rule, over the table.
#[tokio::test]
async fn a_delivered_log_file_names_the_published_fields_and_reports_the_cache_outcome() {
    let emulator = Emulator::new();
    staged_origin(&emulator).await;
    // The log bucket, with ACLs enabled: a configuration naming a bucket whose ACLs are
    // disabled is refused at the create, which `standard_logging_bucket` pins.
    emulator
        .bucket(LOG_BUCKET, Ownership::BucketOwnerPreferred)
        .await;

    // Both distributions are created before either is awaited, so the propagation the clock
    // owes each of them runs alongside the other's.
    let (logging_id, logging_domain) = created(
        &emulator,
        "the distribution that logs",
        &config("field-set-logging-on", true, LOGGED_PREFIX),
    )
    .await;
    let (silent_id, silent_domain) = created(
        &emulator,
        "the silent twin",
        &config("field-set-logging-off", false, SILENT_PREFIX),
    )
    .await;
    awaited_deployment(&emulator.router, "the distribution that logs", &logging_id).await;
    awaited_deployment(&emulator.router, "the silent twin", &silent_id).await;

    // What the edge answers each row's viewer, and what the records of the rows that are
    // logged must then say.
    let mut expected: Vec<(String, String)> = Vec::new();
    for probe in probes() {
        let case = probe.case;
        let domain = if probe.logged {
            &logging_domain
        } else {
            &silent_domain
        };
        let answered = view(&emulator.router, domain, &format!("/{}", probe.key), &[]).await;
        assert_eq!(
            answered.status, probe.status,
            "case {case:?}: expected the viewer to be answered {}, got {} with {:?}",
            probe.status, answered.status, answered.body
        );
        assert_eq!(
            answered.x_cache, probe.x_cache,
            "case {case:?}: expected X-Cache {:?}, got {:?}",
            probe.x_cache, answered.x_cache
        );
        if let Some(result_type) = probe.result_type {
            expected.push((format!("/{}", probe.key), result_type.to_string()));
        }
    }
    expected.sort();

    // One file per request the logging distribution served, each under the prefix its
    // configuration named and named for that distribution.
    let keys = delivered(&emulator, LOGGED_PREFIX, expected.len()).await;
    assert_eq!(
        keys.len(),
        expected.len(),
        "case the logging distribution: expected {} delivered file(s), got {keys:?}",
        expected.len()
    );
    let mut reported: Vec<(String, String)> = Vec::new();
    for key in &keys {
        let name = key.rsplit('/').next().unwrap_or_default().to_string();
        assert!(
            name.starts_with(&format!("{logging_id}.")) && name.ends_with(".gz"),
            "case {key:?}: expected a file named for the distribution that delivered it, got \
             {name:?}"
        );
        let record = record_of(&emulator, key).await;
        let read = |field: &str| record.get(field).cloned().unwrap_or_default();
        let classification = read(RESULT_TYPE_FIELD);
        assert_eq!(
            read(RESPONSE_RESULT_TYPE_FIELD),
            classification,
            "case {key:?}: expected {RESPONSE_RESULT_TYPE_FIELD} to report the classification the \
             viewer was answered under, {classification:?}, got {:?}",
            read(RESPONSE_RESULT_TYPE_FIELD)
        );
        let detailed = read(DETAILED_RESULT_TYPE_FIELD);
        if classification == ERROR_RESULT_TYPE {
            assert!(
                !detailed.is_empty() && detailed != NO_VALUE,
                "case {key:?}: expected {DETAILED_RESULT_TYPE_FIELD} to name a type of error, got \
                 {detailed:?}"
            );
        } else {
            assert_eq!(
                detailed, classification,
                "case {key:?}: expected {DETAILED_RESULT_TYPE_FIELD} to restate the \
                 classification {classification:?}, got {detailed:?}"
            );
        }
        reported.push((read("cs-uri-stem"), classification));
    }
    reported.sort();
    assert_eq!(
        reported, expected,
        "case the logging distribution: expected one record per served request, each reporting \
         how the edge classified its answer, got {reported:?}"
    );

    // And the twin that enables no logging delivered nothing under its own prefix, although
    // its edge served the same objects and its configuration named the same bucket.
    let silent = listed(&emulator, SILENT_PREFIX).await;
    assert!(
        silent.is_empty(),
        "case the silent twin: expected no delivered file under {SILENT_PREFIX:?}, got {silent:?}"
    );
}
