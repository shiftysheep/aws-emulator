// SPDX-License-Identifier: CC0-1.0

//! A modelled `@pattern` is a WHOLE-VALUE match, over the real `awsJson1_1` wire.
//!
//! The rule under test: a value satisfies its member's `@pattern` only when the WHOLE value
//! matches the expression, and in that match a dot stands for any character of ONE line — so
//! a value carrying a line terminator does not satisfy an expression whose dot-run would have
//! to cover it, and the request is refused at the input-constraint boundary with HTTP 400
//! `ValidationException` naming the dotted member path the value was submitted at and the
//! expression the model spells, BEFORE any rule of the service's own is read.
//!
//! Every custom Amazon S3 object-key prefix is constrained by exactly such an expression:
//! `Prefix` and `ErrorOutputPrefix` (`smithy_query(query="shape",
//! shape="Prefix,ErrorOutputPrefix")`) are `@length(0..1024)` with `@pattern ".*"`, an
//! unanchored run of any character. The rows below therefore span
//!
//! * the line terminators a dot does not reach — the line feed, the carriage return, the
//!   next-line control and the Unicode line and paragraph separators — and where in the value
//!   one sits;
//! * every member of the request that targets one of those two shapes: a plain or extended
//!   Amazon S3 destination's own pair, the `S3Configuration` every other destination kind
//!   delivers or backs up through, an extended destination's `S3BackupConfiguration`, and the
//!   per-table error output prefix an Apache Iceberg destination's tables report their own
//!   failures under;
//! * both paths that write a destination configuration, `CreateDeliveryStream` and
//!   `UpdateDestination`;
//! * and the values the expression DOES admit — tabs, Unicode, the expression language's own
//!   `!{namespace:value}` syntax, a value at the length ceiling — which are stored and read
//!   back unchanged.
//!
//! The harness (`Emulator`, `s3_configuration`, `error_code`, `error_message`, the ARNs) is
//! the lifecycle suite's, and the clause wording is the `refusal_messages` suite's, so every
//! request here goes through the same real router and one constraint is stated in one
//! sentence.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN,
};
use crate::refusal_messages::{must_match, value_at};

/// The expression both prefix shapes carry, as the model spells it and as a refusal quotes
/// it: a run of any character, anchored at neither end.
const DOT_RUN: &str = ".*";

/// The code a request refused at the input-constraint boundary is answered under.
const REQUEST_SHAPE_CODE: &str = "ValidationException";

/// The characters a dot does not match, so a whole-value match of a dot-run reaches none of
/// them: the line feed, the carriage return, the next-line control, and the Unicode line and
/// paragraph separators. Each row is `(what it is, the character)`.
const LINE_TERMINATORS: [(&str, char); 5] = [
    ("a line feed", '\n'),
    ("a carriage return", '\r'),
    ("the next-line control", '\u{0085}'),
    ("the Unicode line separator", '\u{2028}'),
    ("the Unicode paragraph separator", '\u{2029}'),
];

/// A prefix carrying `terminator`, with the terminator in the middle of the value — where a
/// copy-pasted multi-line prefix carries one.
fn broken_prefix(terminator: char) -> String {
    format!("backup/{terminator}records/")
}

/// One member of the request that takes a custom object-key prefix: the destination it
/// travels under, a configuration carrying `prefix` at that member, and the dotted path a
/// refusal names it at.
struct Position {
    /// What this row is, for the assertion message.
    case: &'static str,
    /// The `CreateDeliveryStream` member the destination is declared under.
    member: &'static str,
    /// The destination configuration, with the prefix under test placed at the member this
    /// row is about and every member the shape REQUIRES supplied, so the refusal states this
    /// one clause and no absent-member clause beside it.
    config: fn(&str) -> Value,
    /// The dotted member path the refusal names, in the lower-camel spelling the wire gives
    /// a member.
    path: &'static str,
}

/// An Amazon S3 location carrying its two required members and `prefix` at `member`.
fn location(member: &str, prefix: &str) -> Value {
    let mut config = json!({ "RoleARN": ROLE_ARN, "BucketARN": BUCKET_ARN });
    config[member] = json!(prefix);
    config
}

/// Every member of a create that takes one of the two prefix shapes.
fn positions() -> Vec<Position> {
    vec![
        Position {
            case: "the deprecated Amazon S3 destination's own Prefix",
            member: "S3DestinationConfiguration",
            config: |prefix| location("Prefix", prefix),
            path: "s3DestinationConfiguration.prefix",
        },
        Position {
            case: "the deprecated Amazon S3 destination's ErrorOutputPrefix",
            member: "S3DestinationConfiguration",
            config: |prefix| location("ErrorOutputPrefix", prefix),
            path: "s3DestinationConfiguration.errorOutputPrefix",
        },
        Position {
            case: "the extended Amazon S3 destination's own Prefix",
            member: "ExtendedS3DestinationConfiguration",
            config: |prefix| location("Prefix", prefix),
            path: "extendedS3DestinationConfiguration.prefix",
        },
        Position {
            case: "the extended destination's record backup location",
            member: "ExtendedS3DestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "S3BackupMode": "Enabled",
                    "S3BackupConfiguration": location("ErrorOutputPrefix", prefix),
                })
            },
            path: "extendedS3DestinationConfiguration.s3BackupConfiguration.errorOutputPrefix",
        },
        // The nested location every destination kind that is not Amazon S3 stages its
        // records through. The Amazon OpenSearch Service row deliberately addresses NO
        // domain, so it also asserts that the boundary answers ahead of the destination's
        // own addressing requirement.
        Position {
            case: "the Amazon OpenSearch Service destination's staging location, with the \
                   domain addressed by neither member",
            member: "AmazonopensearchserviceDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "IndexName": "readings",
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "amazonopensearchserviceDestinationConfiguration.s3Configuration.prefix",
        },
        Position {
            case: "the Amazon OpenSearch Service destination's staging location, with the \
                   domain addressed",
            member: "AmazonopensearchserviceDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "IndexName": "readings",
                    "DomainARN": DOMAIN_ARN,
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "amazonopensearchserviceDestinationConfiguration.s3Configuration.prefix",
        },
        Position {
            case: "the Elasticsearch destination's staging location",
            member: "ElasticsearchDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "IndexName": "readings",
                    "DomainARN": DOMAIN_ARN,
                    "S3Configuration": location("ErrorOutputPrefix", prefix),
                })
            },
            path: "elasticsearchDestinationConfiguration.s3Configuration.errorOutputPrefix",
        },
        Position {
            case: "the Splunk destination's staging location",
            member: "SplunkDestinationConfiguration",
            config: |prefix| {
                json!({
                    "HECEndpoint": "https://splunk.example.com:8088",
                    "HECEndpointType": "Raw",
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "splunkDestinationConfiguration.s3Configuration.prefix",
        },
        Position {
            case: "the HTTP endpoint destination's staging location",
            member: "HttpEndpointDestinationConfiguration",
            config: |prefix| {
                json!({
                    "EndpointConfiguration": { "Url": "https://example.com/firehose" },
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "httpEndpointDestinationConfiguration.s3Configuration.prefix",
        },
        Position {
            case: "the Serverless offering's staging location",
            member: "AmazonOpenSearchServerlessDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "IndexName": "readings",
                    "CollectionEndpoint": "https://collection.example.com",
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "amazonOpenSearchServerlessDestinationConfiguration.s3Configuration.prefix",
        },
        Position {
            case: "the Amazon Redshift destination's staging location",
            member: "RedshiftDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "ClusterJDBCURL": "jdbc:redshift://example-cluster.abc123.us-west-2.\
                                       redshift.amazonaws.com:5439/dev",
                    "CopyCommand": { "DataTableName": "readings" },
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "redshiftDestinationConfiguration.s3Configuration.prefix",
        },
        Position {
            case: "the Apache Iceberg destination's staging location",
            member: "IcebergDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "CatalogConfiguration": { "CatalogARN": CATALOG_ARN },
                    "S3Configuration": location("Prefix", prefix),
                })
            },
            path: "icebergDestinationConfiguration.s3Configuration.prefix",
        },
        // A destination table's own error output prefix is an element of a LIST, so the path
        // the refusal names carries that element's position.
        Position {
            case: "an Apache Iceberg destination table's own error output prefix",
            member: "IcebergDestinationConfiguration",
            config: |prefix| {
                json!({
                    "RoleARN": ROLE_ARN,
                    "CatalogConfiguration": { "CatalogARN": CATALOG_ARN },
                    "S3Configuration": s3_configuration(),
                    "DestinationTableConfigurationList": [{
                        "DestinationTableName": "readings",
                        "DestinationDatabaseName": "lake",
                        "S3ErrorOutputPrefix": prefix,
                    }],
                })
            },
            path: "icebergDestinationConfiguration.destinationTableConfigurationList.1.member.\
                   s3ErrorOutputPrefix",
        },
    ]
}

/// A domain ARN satisfying the modelled `DomainARN` pattern of both search destination kinds.
const DOMAIN_ARN: &str = "arn:aws:es:us-west-2:000000000000:domain/readings-domain";

/// A Data Catalog ARN satisfying `GlueDataCatalogARN`'s modelled pattern.
const CATALOG_ARN: &str = "arn:aws:glue:us-west-2:000000000000:catalog";

/// RULE: see the module docs — a custom Amazon S3 object-key prefix carrying a line
/// terminator does not satisfy the dot-run its member is constrained by, so the create is
/// refused at the input-constraint boundary with the clause naming that member's own dotted
/// path and the modelled expression, whichever member of whichever destination carried it.
///
/// One row per member of the request that takes a prefix, each carrying a different line
/// terminator — the kinds are walked in turn, so the rule is asserted over both dimensions
/// without multiplying them out; that every kind is refused at ONE member is
/// [`every_line_terminator_is_outside_the_dot_run`].
#[tokio::test]
async fn a_prefix_carrying_a_line_terminator_satisfies_no_dot_run() {
    let emulator = Emulator::new();
    for (ordinal, position) in positions().into_iter().enumerate() {
        let (what, terminator) = LINE_TERMINATORS[ordinal % LINE_TERMINATORS.len()];
        let case = format!("{} carrying {what}", position.case);
        let stream = format!("whole-value-{ordinal}");
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[position.member] = (position.config)(&broken_prefix(terminator));
        let (status, refused) = emulator.call("CreateDeliveryStream", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the create must be refused, got {status} {refused:?}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, REQUEST_SHAPE_CODE,
            "case {case:?}: expected {REQUEST_SHAPE_CODE}, got {code:?} in {refused:?}"
        );
        let message = error_message(&refused);
        let expected = value_at(position.path, &must_match(DOT_RUN));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // A refused create registers nothing: the request never reached the handler that
        // would have written the stream.
        let (status, described) = emulator
            .call(
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": &stream }),
            )
            .await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused create must register nothing, got {described:?}"
        );
    }
}

/// RULE, over the other dimension: EVERY line terminator is outside the run a dot describes,
/// so each of the five is refused the same clause at the same member.
#[tokio::test]
async fn every_line_terminator_is_outside_the_dot_run() {
    let emulator = Emulator::new();
    for (what, terminator) in LINE_TERMINATORS {
        let stream = format!("terminator-{}", terminator as u32);
        let (status, refused) = emulator
            .call(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": &stream,
                    "S3DestinationConfiguration": location(
                        "Prefix",
                        &broken_prefix(terminator),
                    ),
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {what:?}: the create must be refused, got {status} {refused:?}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, REQUEST_SHAPE_CODE,
            "case {what:?}: expected {REQUEST_SHAPE_CODE}, got {code:?} in {refused:?}"
        );
        let message = error_message(&refused);
        let expected = value_at("s3DestinationConfiguration.prefix", &must_match(DOT_RUN));
        assert_eq!(
            message, expected,
            "case {what:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Where in the value the terminator sits changes nothing: the match is over the WHOLE value,
/// so a terminator at either end is as unreachable as one in the middle — and a value that is
/// nothing BUT a terminator is refused too, short as it is.
#[tokio::test]
async fn the_whole_value_is_matched_wherever_the_terminator_sits() {
    let emulator = Emulator::new();
    for (ordinal, (case, prefix)) in [
        ("a terminator opening the value", "\nbackup/".to_string()),
        ("a terminator closing the value", "backup/\n".to_string()),
        ("a terminator in the middle", "backup/\nrecords/".to_string()),
        ("a value that is nothing but a terminator", "\n".to_string()),
        (
            "several terminators of different kinds",
            "a\rb\u{2028}c\u{0085}d".to_string(),
        ),
        (
            "a terminator at the length ceiling",
            format!("{}\n", "a".repeat(1_023)),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let stream = format!("whole-value-position-{ordinal}");
        let (status, refused) = emulator
            .call(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": &stream,
                    "S3DestinationConfiguration": location("Prefix", &prefix),
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the create must be refused, got {status} {refused:?}"
        );
        let message = error_message(&refused);
        let expected = value_at("s3DestinationConfiguration.prefix", &must_match(DOT_RUN));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE, the admitting half: a prefix of any other characters IS a run of any character, so
/// it is admitted, stored, and read back unchanged through the describe.
///
/// The rows span what the expression leaves free: white space that is not a line terminator,
/// Unicode outside the Latin alphabet, the `!{namespace:value}` syntax a custom prefix is
/// written in, the empty value its `@length` floor admits, and a value at the ceiling.
#[tokio::test]
async fn a_prefix_of_any_other_characters_is_admitted_and_read_back() {
    let emulator = Emulator::new();
    for (ordinal, (case, prefix, error_output_prefix)) in [
        ("a plain prefix", "raw/".to_string(), "errors/".to_string()),
        (
            "a prefix carrying a tab, which ends no line",
            "raw/\tstaged/".to_string(),
            "errors/".to_string(),
        ),
        (
            "a prefix written in another script",
            "生データ/".to_string(),
            "エラー/".to_string(),
        ),
        (
            "a prefix written in the expression language",
            "raw/!{timestamp:yyyy/MM/dd}/".to_string(),
            "errors/!{firehose:error-output-type}/".to_string(),
        ),
        (
            "the empty value the length floor admits",
            String::new(),
            String::new(),
        ),
        (
            "a prefix at the length ceiling",
            "a".repeat(1_024),
            "b".repeat(1_024),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let stream = format!("admitted-prefix-{ordinal}");
        let (status, created) = emulator
            .call(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": &stream,
                    "S3DestinationConfiguration": {
                        "RoleARN": ROLE_ARN,
                        "BucketARN": BUCKET_ARN,
                        "Prefix": &prefix,
                        "ErrorOutputPrefix": &error_output_prefix,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {status} {created:?}"
        );
        let (status, described) = emulator
            .call(
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": &stream }),
            )
            .await;
        assert_eq!(status, 200, "case {case:?}: the describe got {described:?}");
        let location = described["DeliveryStreamDescription"]["Destinations"][0]
            ["S3DestinationDescription"]
            .clone();
        assert_eq!(
            location["Prefix"],
            json!(&prefix),
            "case {case:?}: expected the prefix to read back unchanged, got {location:?}"
        );
        assert_eq!(
            location["ErrorOutputPrefix"],
            json!(&error_output_prefix),
            "case {case:?}: expected the error output prefix to read back unchanged, got \
             {location:?}"
        );
    }
}

/// RULE: the same constraint on the UPDATE path, which carries the same prefix shapes under
/// its own members — and it is applied before the update's own rules, so a stream whose
/// destination the update would have moved keeps the configuration it had.
#[tokio::test]
async fn an_update_naming_such_a_prefix_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let stream = "updated-prefix";
    let (status, created) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "S3DestinationConfiguration": s3_configuration(),
            }),
        )
        .await;
    assert_eq!(status, 200, "the create got {created:?}");
    // A destination is updated on an ACTIVE stream, so the case waits for the status the
    // clock owes a created one before it updates.
    emulator.await_active(stream).await;
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "the describe got {described:?}");
    let description = described["DeliveryStreamDescription"].clone();
    let version = description["VersionId"].as_str().unwrap_or_default();
    let destination_id = description["Destinations"][0]["DestinationId"]
        .as_str()
        .unwrap_or_default();
    let held = description["Destinations"][0]["S3DestinationDescription"]["Prefix"].clone();

    for (case, member, update, path) in [
        (
            "the deprecated Amazon S3 destination's update",
            "S3DestinationUpdate",
            json!({ "Prefix": broken_prefix('\n') }),
            "s3DestinationUpdate.prefix",
        ),
        (
            "the extended Amazon S3 destination's update",
            "ExtendedS3DestinationUpdate",
            json!({ "ErrorOutputPrefix": broken_prefix('\u{2029}') }),
            "extendedS3DestinationUpdate.errorOutputPrefix",
        ),
        (
            "the record backup location of an extended update",
            "ExtendedS3DestinationUpdate",
            json!({ "S3BackupUpdate": { "Prefix": broken_prefix('\r') } }),
            "extendedS3DestinationUpdate.s3BackupUpdate.prefix",
        ),
    ] {
        let mut request = json!({
            "DeliveryStreamName": stream,
            "CurrentDeliveryStreamVersionId": version,
            "DestinationId": destination_id,
        });
        request[member] = update;
        let (status, refused) = emulator.call("UpdateDestination", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must be refused, got {status} {refused:?}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, REQUEST_SHAPE_CODE,
            "case {case:?}: expected {REQUEST_SHAPE_CODE}, got {code:?} in {refused:?}"
        );
        let message = error_message(&refused);
        let expected = value_at(path, &must_match(DOT_RUN));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The refused updates moved nothing: the stream still delivers under the prefix it was
    // created with, at the version it was created at.
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "the describe got {described:?}");
    let description = described["DeliveryStreamDescription"].clone();
    assert_eq!(
        description["Destinations"][0]["S3DestinationDescription"]["Prefix"], held,
        "a refused update changes no prefix, got {description:?}"
    );
    assert_eq!(
        description["VersionId"],
        json!(version),
        "a refused update moves no version, got {description:?}"
    );
}
