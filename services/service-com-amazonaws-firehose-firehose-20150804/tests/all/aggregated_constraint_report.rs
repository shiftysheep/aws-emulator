// SPDX-License-Identifier: CC0-1.0

//! One report over EVERY constraint a request broke, including the ones this service judges
//! itself, end to end over the `awsJson1_1` wire through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: a request-constraint refusal states one clause per constraint the
//! request broke. Three of this model's expressions are written with a clause the request
//! boundary's linear-time engine cannot decide — the look-ahead of `HttpEndpointName` /
//! `HttpEndpointAttributeName` and of `TagKey`, and the bounded repetition of `BucketARN`
//! (`smithy_query(query="shape", shape="HttpEndpointName,TagKey,BucketARN")`) — so the
//! handlers judge those values themselves; a request that breaks SEVERAL of them is answered
//! the single report the boundary would have worded for them, counted (`<n> validation errors
//! detected: `) and joined (`; `) like any other, rather than the first check's report hiding
//! every violation behind it.
//!
//! The clauses are stated in the order the input shape declares the members they sit at,
//! which is the order the boundary's own walk reports violations in and what a refusal keeps
//! among the clauses of one constraint class.
//!
//! The rows span the class rather than one case: they differ along the NUMBER of constraints
//! one request breaks (one, two, three), along WHICH checks they come from (a blank endpoint
//! name, a blank common-attribute name, a bucket named by a value of another shape, a tag key
//! outside the character class), along the DEPTH the offending member sits at (a nested
//! structure, a list element, a structure nested twice), along the NUMBER of violations one
//! check reports (one, two) and along the OPERATION (`CreateDeliveryStream` and
//! `UpdateDestination`, whose own input shape declares the same two kinds of member). The
//! controls pin what aggregation must leave alone: a single-clause refusal, and a request
//! that breaks none of them, which is created and described as before.
//!
//! The harness (`Emulator`, `error_message`, …) is the lifecycle suite's.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    error_code, error_message, Emulator, BUCKET_ARN, ROLE_ARN,
};

/// The error code every input-constraint refusal of this service answers under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression `HttpEndpointName` and `HttpEndpointAttributeName` declare, as a clause
/// REPORTS it (`smithy_query(query="shape",
/// shape="HttpEndpointName,HttpEndpointAttributeName")`: `@pattern ^(?!\s*$).+$`): an
/// expression carrying a look-ahead keeps the anchoring the model spells, except the end
/// anchor standing behind an unbounded run of any character, which that run already reaches.
const NON_BLANK_REPORTED: &str = r"^(?!\s*$).+";

/// The expression `BucketARN` declares, as a clause REPORTS it
/// (`smithy_query(query="shape", shape="BucketARN")`: `@pattern
/// ^arn:.*:s3:::[\w\.\-]{1,255}$`): anchored at both ends, so the anchors are dropped.
const BUCKET_ARN_REPORTED: &str = r"arn:.*:s3:::[\w\.\-]{1,255}";

/// A value that is no Amazon S3 bucket ARN at all — a bare bucket name, which is what a
/// caller reaches for when the member asks for an ARN.
const BUCKET_NAME_NOT_AN_ARN: &str = "demo-bucket";

/// The URL every row's endpoint is called at, which satisfies `HttpEndpointUrl`.
const ENDPOINT_URL: &str = "https://example.com/firehose";

/// A value whose every character is white space: inside the character class the expression's
/// tail admits and outside the clause its look-ahead states.
const BLANK: &str = "   ";

/// The requirement sentence a `@pattern` states, over the expression as a clause reports it.
fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// One clause of a refusal: the member path and the requirement it broke, stated the way this
/// service states one — with nothing of the value that was rejected.
fn clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The AWS envelope over the clauses of one refusal, counting them the way it states them.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!("{count} validation errors detected: {}", clauses.join("; ")),
    }
}

/// An HTTP endpoint destination configuration: the endpoint `name`, the bucket its
/// `S3Configuration` delivers through, and one common attribute per element of
/// `attribute_names`.
fn http_destination(name: &str, bucket_arn: &str, attribute_names: &[&str]) -> Value {
    let mut configuration = json!({
        "EndpointConfiguration": { "Url": ENDPOINT_URL, "Name": name },
        "S3Configuration": { "RoleARN": ROLE_ARN, "BucketARN": bucket_arn, "Prefix": "raw/" },
    });
    if !attribute_names.is_empty() {
        let attributes: Vec<Value> = attribute_names
            .iter()
            .map(|attribute_name| json!({ "AttributeName": attribute_name, "AttributeValue": "v" }))
            .collect();
        configuration["RequestConfiguration"] = json!({ "CommonAttributes": attributes });
    }
    configuration
}

/// One request that breaks the constraints this service judges itself, and the clauses its
/// refusal states IN ORDER.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// `(member path, requirement sentence)` per clause, in the order the refusal states
    /// them.
    clauses: Vec<(String, String)>,
}

/// The rows: every combination of checks, depths and counts this rule spans.
fn rows() -> Vec<Row> {
    let endpoint_name = "httpEndpointDestinationConfiguration.endpointConfiguration.name";
    let endpoint_bucket = "httpEndpointDestinationConfiguration.s3Configuration.bucketARN";
    let attribute = |position: usize| {
        format!(
            "httpEndpointDestinationConfiguration.requestConfiguration.commonAttributes.\
             {position}.member.attributeName"
        )
    };
    vec![
        Row {
            // A CONTROL: one constraint broken, so there is nothing to aggregate and the
            // envelope counts the clause in the singular.
            case: "only a blank endpoint name",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "aggregate-blank-name",
                "HttpEndpointDestinationConfiguration": http_destination(BLANK, BUCKET_ARN, &[]),
            }),
            clauses: vec![(endpoint_name.to_string(), must_match(NON_BLANK_REPORTED))],
        },
        Row {
            // The other CONTROL: the other check, alone.
            case: "only a bucket named by a value of another shape",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "aggregate-bad-bucket",
                "HttpEndpointDestinationConfiguration": http_destination(
                    "example",
                    BUCKET_NAME_NOT_AN_ARN,
                    &[],
                ),
            }),
            clauses: vec![(
                endpoint_bucket.to_string(),
                must_match(BUCKET_ARN_REPORTED),
            )],
        },
        Row {
            // Two checks at once: both clauses are stated, the endpoint's ahead of the
            // bucket's because the destination shape declares `EndpointConfiguration` ahead
            // of `S3Configuration`.
            case: "a blank endpoint name and a bucket of another shape",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "aggregate-name-and-bucket",
                "HttpEndpointDestinationConfiguration": http_destination(
                    BLANK,
                    BUCKET_NAME_NOT_AN_ARN,
                    &[],
                ),
            }),
            clauses: vec![
                (endpoint_name.to_string(), must_match(NON_BLANK_REPORTED)),
                (endpoint_bucket.to_string(), must_match(BUCKET_ARN_REPORTED)),
            ],
        },
        Row {
            // Three violations across two checks and three depths, one of them a list
            // element: the attribute sits behind the endpoint name and ahead of the bucket,
            // as the destination shape declares the members.
            case: "a blank endpoint name, a blank attribute name and a bucket of another shape",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "aggregate-three-faults",
                "HttpEndpointDestinationConfiguration": http_destination(
                    BLANK,
                    BUCKET_NAME_NOT_AN_ARN,
                    &[BLANK],
                ),
            }),
            clauses: vec![
                (endpoint_name.to_string(), must_match(NON_BLANK_REPORTED)),
                (attribute(1), must_match(NON_BLANK_REPORTED)),
                (endpoint_bucket.to_string(), must_match(BUCKET_ARN_REPORTED)),
            ],
        },
        Row {
            // SEVERAL violations of ONE check beside another check's: each attribute is
            // named at its own position, in the order the list carries them.
            case: "two blank attribute names and a bucket of another shape",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "aggregate-two-attributes",
                "HttpEndpointDestinationConfiguration": http_destination(
                    "example",
                    BUCKET_NAME_NOT_AN_ARN,
                    &[BLANK, "\t"],
                ),
            }),
            clauses: vec![
                (attribute(1), must_match(NON_BLANK_REPORTED)),
                (attribute(2), must_match(NON_BLANK_REPORTED)),
                (endpoint_bucket.to_string(), must_match(BUCKET_ARN_REPORTED)),
            ],
        },
        Row {
            // Another OPERATION, whose input declares the same two kinds of member under its
            // own destination update: the report is the same one. The stream it names does
            // not exist, because a request-shape refusal is answered before anything is
            // looked up.
            case: "an update with a blank endpoint name and a bucket of another shape",
            operation: "UpdateDestination",
            request: json!({
                "DeliveryStreamName": "aggregate-no-such-stream",
                "CurrentDeliveryStreamVersionId": "1",
                "DestinationId": "destinationId-000000000001",
                "HttpEndpointDestinationUpdate": {
                    "EndpointConfiguration": { "Url": ENDPOINT_URL, "Name": BLANK },
                    "S3Update": { "BucketARN": BUCKET_NAME_NOT_AN_ARN },
                },
            }),
            clauses: vec![
                (
                    "httpEndpointDestinationUpdate.endpointConfiguration.name".to_string(),
                    must_match(NON_BLANK_REPORTED),
                ),
                (
                    "httpEndpointDestinationUpdate.s3Update.bucketARN".to_string(),
                    must_match(BUCKET_ARN_REPORTED),
                ),
            ],
        },
    ]
}

#[tokio::test]
async fn one_report_states_every_constraint_the_request_broke() {
    let emulator = Emulator::new();

    for row in rows() {
        let (status, refused) = emulator.call(row.operation, row.request.clone()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} {refused:?}",
            row.case
        );
        let code = error_code(&refused);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {code:?}",
            row.case
        );
        let clauses: Vec<String> = row
            .clauses
            .iter()
            .map(|(path, requirement)| clause(path, requirement))
            .collect();
        let expected = envelope(&clauses);
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_request_breaking_none_of_them_is_served_and_a_refused_one_writes_nothing() {
    let emulator = Emulator::new();

    // The control the gate must leave alone: every value inside the expressions its member
    // declares, so the create is served.
    let (status, created) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": "aggregate-well-formed",
                "HttpEndpointDestinationConfiguration": http_destination(
                    "example",
                    BUCKET_ARN,
                    &["env"],
                ),
            }),
        )
        .await;
    assert_eq!(status, 200, "the well-formed create: got {created:?}");

    // And a create the aggregated report refuses leaves nothing behind: the name it asked
    // for resolves no stream afterwards.
    let stream = "aggregate-refused-writes-nothing";
    let (status, refused) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "HttpEndpointDestinationConfiguration": http_destination(
                    BLANK,
                    BUCKET_NAME_NOT_AN_ARN,
                    &[BLANK],
                ),
            }),
        )
        .await;
    assert_eq!(status, 400, "the refused create: got {refused:?}");

    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        status, 400,
        "a refused create holds no stream: got {status} {described:?}"
    );
    let code = error_code(&described);
    assert_eq!(
        code, "ResourceNotFoundException",
        "a refused create holds no stream: got {described:?}"
    );
}

#[tokio::test]
async fn the_clauses_follow_the_order_the_input_shape_declares_their_members() {
    let emulator = Emulator::new();

    // `CreateDeliveryStream` declares its tag set BETWEEN its destination configurations
    // (`smithy_query(query="operation", operation="CreateDeliveryStream")`): ahead of the
    // Apache Iceberg destination and behind the HTTP endpoint one. So the same two faults —
    // a tag key outside the character class its shape admits, and a bucket named by a value
    // of another shape — are stated in the opposite order under the two destinations.
    //
    // Only the ORDER of the clauses is this test's subject, so each is found by the member
    // path it names rather than by its whole sentence: what each clause SAYS is the subject
    // of the rows above and of `refusal_clause_order`.
    let tag_key = "'tags.1.member.key'";
    let tags = json!([{ "Key": "bad key!", "Value": "v" }]);

    // (case, the destination member, the configuration, the bucket's member path, whether
    //  the model declares that destination behind the tag set)
    let cases: Vec<(&str, &str, Value, &str, bool)> = vec![
        (
            "an HTTP endpoint destination, which the model declares ahead of the tag set",
            "HttpEndpointDestinationConfiguration",
            http_destination("example", BUCKET_NAME_NOT_AN_ARN, &[]),
            "'httpEndpointDestinationConfiguration.s3Configuration.bucketARN'",
            false,
        ),
        (
            "an Apache Iceberg destination, which the model declares behind it",
            "IcebergDestinationConfiguration",
            json!({
                "RoleARN": ROLE_ARN,
                "CatalogConfiguration": {
                    "CatalogARN": "arn:aws:glue:us-west-2:000000000000:catalog",
                },
                "S3Configuration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_NAME_NOT_AN_ARN,
                },
            }),
            "'icebergDestinationConfiguration.s3Configuration.bucketARN'",
            true,
        ),
    ];

    for (case, member, configuration, bucket_path, declared_after_tags) in cases {
        let mut request = json!({
            "DeliveryStreamName": "aggregate-declaration-order",
            "Tags": tags.clone(),
        });
        request[member] = configuration;

        let (status, refused) = emulator.call("CreateDeliveryStream", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused:?}"
        );
        let actual = error_message(&refused);
        assert!(
            actual.starts_with("2 validation errors detected: "),
            "case {case:?}: both violations are stated in one report, got {actual:?}"
        );
        let (Some(tag_at), Some(bucket_at)) = (actual.find(tag_key), actual.find(bucket_path))
        else {
            panic!("case {case:?}: both clauses are stated, got {actual:?}");
        };
        assert_eq!(
            bucket_at < tag_at,
            !declared_after_tags,
            "case {case:?}: the clause about the member declared first is stated first, got \
             {actual:?}"
        );
    }
}
