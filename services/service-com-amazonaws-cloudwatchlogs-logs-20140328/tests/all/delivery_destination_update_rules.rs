// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `PutDeliveryDestination` will not do: the parameters it refuses
//! outright, and the ones it refuses for a delivery destination the account ALREADY holds.
//!
//! The rules under test:
//!
//! * a `roleArn` is "supported only for X-Ray trace delivery destinations", so a put naming
//!   one for any other kind is refused `ValidationException`;
//! * an `outputFormat` is "The format for the logs that this delivery destination will
//!   receive", which a TRACE destination does not receive, so a put naming one for an X-Ray
//!   destination is refused and stores nothing;
//! * `tags` is "An optional list of key-value pairs to associate with the resource", said as
//!   the resource is created, so a put that would UPDATE a destination the account holds is
//!   refused `ConflictException` when it carries tags;
//! * and the `outputFormat` of a destination the account holds cannot be changed by a later
//!   put, which is refused `ValidationException`.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response a handler does not actually compute cannot pass.
//!
//! The tables span what the rules generalise over: every `DeliveryDestinationType` the model
//! declares, several of the output formats it declares, and a re-put that changes the tag set,
//! the format, both, or neither. What a put STORES, and what the reads of a destination report,
//! are `tests/all/delivery_destinations.rs`.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operations under test.
const PUT: &str = "PutDeliveryDestination";
const GET: &str = "GetDeliveryDestination";

/// The error codes the rules name, as the model declares them for this operation.
const VALIDATION: &str = "ValidationException";
const CONFLICT: &str = "ConflictException";

/// The trace destination type, as the model's `DeliveryDestinationType` enum spells it.
/// Source: `smithy_query(query="shape", shape="DeliveryDestinationType")` — the enum's four
/// values are `S3`, `CWL`, `FH` and `XRAY`.
const XRAY: &str = "XRAY";

/// Three of the formats the model's `OutputFormat` enum declares. Source:
/// `smithy_query(query="shape", shape="OutputFormat")` — the enum's five values are `json`,
/// `plain`, `w3c`, `raw` and `parquet`.
const FORMATS: [&str; 3] = ["json", "plain", "parquet"];

/// The fixed sentences each refusal carries.
const ROLE_ARN_UNSUPPORTED: &str = "roleArn is only supported for XRAY delivery destinations.";
const XRAY_TAKES_NO_FORMAT: &str = "XRay delivery destination does not support any output format.";
const TAGS_ON_UPDATE: &str =
    "Tags can only be provided when a resource is being created, not updated.";
const OUTPUT_FORMAT_ON_UPDATE: &str = "Update to existing Delivery Destination with new Output \
     Format is not allowed. Please create a new Delivery Destination instead.";

/// A resource ARN of each vendor a delivery destination can represent, with the
/// `DeliveryDestinationType` the resource puts the destination in. The type is a property of
/// the RESOURCE: `deliveryDestinationType` "Displays whether this delivery destination is
/// CloudWatch Logs, Amazon S3, Firehose, or X-Ray".
fn configured_vendors() -> Vec<(&'static str, String)> {
    vec![
        (
            "CWL",
            "arn:aws:logs:eu-west-2:000000000000:log-group:/delivery/destination".to_string(),
        ),
        (
            "FH",
            "arn:aws:firehose:eu-west-2:000000000000:deliverystream/vended".to_string(),
        ),
        ("S3", "arn:aws:s3:::vended-logs".to_string()),
    ]
}

/// A body that puts the destination `name` for the resource `arn`.
fn for_resource(name: &str, arn: &str) -> Value {
    json!({
        "name": name,
        "deliveryDestinationConfiguration": {"destinationResourceArn": arn},
    })
}

/// The stored destination `name`, or `None` when the account holds none under that name.
async fn stored(logs: &Logs, name: &str) -> Option<Value> {
    let (status, parsed) = logs.call(GET, &json!({"name": name})).await;
    (status == 200)
        .then(|| parsed.get("deliveryDestination").cloned())
        .flatten()
}

/// A `roleArn` is refused for every kind of delivery destination but the trace one, with the
/// one sentence the service states for it.
#[tokio::test]
async fn a_role_arn_is_only_taken_by_a_trace_destination() {
    const ROLE: &str = "arn:aws:iam::000000000000:role/CWLogsDelivery";

    let logs = Logs::new();
    for (destination_type, arn) in configured_vendors() {
        let name = format!("role-{}", destination_type.to_lowercase());
        let mut body = for_resource(&name, &arn);
        body["roleArn"] = json!(ROLE);
        let (code, message) = logs.refusal(PUT, &body).await;
        assert_eq!(
            code, VALIDATION,
            "case {destination_type}: a roleArn is only for the trace destination, got {code}: {message}"
        );
        assert_eq!(
            message, ROLE_ARN_UNSUPPORTED,
            "case {destination_type}: expected the roleArn sentence, got {message}"
        );
        assert!(
            stored(&logs, &name).await.is_none(),
            "case {destination_type}: a refused put stores nothing"
        );
    }

    // The trace destination takes it, which is what makes the refusals above about the kind of
    // destination rather than about the member.
    let answer = logs
        .ok(
            PUT,
            &json!({"name": "role-xray", "deliveryDestinationType": XRAY, "roleArn": ROLE}),
        )
        .await;
    assert_eq!(
        answer["deliveryDestination"]["roleArn"].as_str(),
        Some(ROLE),
        "case XRAY: the trace destination is created with the role, got {answer}"
    );
}

/// A trace delivery destination receives traces rather than logs, so a put naming any
/// `outputFormat` for one is refused and stores nothing.
#[tokio::test]
async fn a_trace_destination_takes_no_output_format() {
    let logs = Logs::new();
    for format in FORMATS {
        let name = format!("xray-{format}");
        let (code, message) = logs
            .refusal(
                PUT,
                &json!({
                    "name": name,
                    "deliveryDestinationType": XRAY,
                    "outputFormat": format,
                }),
            )
            .await;
        assert_eq!(
            code, VALIDATION,
            "case {format}: a trace destination takes no output format, got {code}: {message}"
        );
        assert_eq!(
            message, XRAY_TAKES_NO_FORMAT,
            "case {format}: expected the output-format sentence, got {message}"
        );
        assert!(
            stored(&logs, &name).await.is_none(),
            "case {format}: a refused put stores nothing"
        );
    }

    // The same put without a format creates the destination, so what the rows above refuse is
    // the format and not the request's other members.
    let created = logs
        .ok(PUT, &json!({"name": "xray-plain-create", "deliveryDestinationType": XRAY}))
        .await;
    assert_eq!(
        created["deliveryDestination"]["deliveryDestinationType"].as_str(),
        Some(XRAY),
        "case no-format: the trace destination is created, got {created}"
    );
}

/// What a re-put changes about the destination it names.
#[derive(Debug, Clone, Copy)]
enum Change {
    /// A tag set, which only a create may carry.
    Tags,
    /// Another of the formats the model declares.
    OtherFormat,
    /// Both at once, where the tag set is what the refusal is about.
    TagsAndOtherFormat,
    /// The format the destination already has, which changes nothing.
    SameFormat,
    /// Nothing at all.
    Nothing,
}

/// One row of the update table: the case, what the re-put changes, and the
/// `(code, message)` it is refused with — `None` for a re-put the service accepts.
type UpdateRow = (
    &'static str,
    Change,
    Option<(&'static str, &'static str)>,
);

/// A put that would UPDATE a destination the account holds may carry neither a tag set nor a
/// different output format, and a refused re-put leaves the stored destination as it was.
#[tokio::test]
async fn an_update_may_change_neither_the_tags_nor_the_output_format() {
    // Each row: the case, what the re-put changes, and the refusal it is answered with —
    // `None` for a re-put the service accepts.
    let rows: Vec<UpdateRow> = vec![
        ("tags", Change::Tags, Some((CONFLICT, TAGS_ON_UPDATE))),
        (
            "another-output-format",
            Change::OtherFormat,
            Some((VALIDATION, OUTPUT_FORMAT_ON_UPDATE)),
        ),
        (
            "tags-and-another-output-format",
            Change::TagsAndOtherFormat,
            Some((CONFLICT, TAGS_ON_UPDATE)),
        ),
        ("the-same-output-format", Change::SameFormat, None),
        ("nothing", Change::Nothing, None),
    ];

    for (destination_type, arn) in configured_vendors() {
        for (case, change, refusal) in &rows {
            // One account per row, so what it holds afterwards is attributable to that row.
            let logs = Logs::new();
            let name = format!("{}-{case}", destination_type.to_lowercase());
            let created = {
                let mut body = for_resource(&name, &arn);
                body["outputFormat"] = json!(FORMATS[0]);
                body["tags"] = json!({"team": "observability"});
                logs.ok(PUT, &body).await
            };
            assert_eq!(
                created["deliveryDestination"]["outputFormat"].as_str(),
                Some(FORMATS[0]),
                "case {destination_type}/{case}: the create stores the format it named, got {created}"
            );

            let mut again = for_resource(&name, &arn);
            match change {
                Change::Tags => {
                    again["outputFormat"] = json!(FORMATS[0]);
                    again["tags"] = json!({"team": "platform"});
                }
                Change::OtherFormat => again["outputFormat"] = json!(FORMATS[1]),
                Change::TagsAndOtherFormat => {
                    again["outputFormat"] = json!(FORMATS[1]);
                    again["tags"] = json!({"team": "platform"});
                }
                Change::SameFormat => again["outputFormat"] = json!(FORMATS[0]),
                Change::Nothing => {}
            }

            match refusal {
                Some((code, sentence)) => {
                    let (answered, message) = logs.refusal(PUT, &again).await;
                    assert_eq!(
                        answered, *code,
                        "case {destination_type}/{case}: expected {code}, got {answered}: {message}"
                    );
                    assert_eq!(
                        message, *sentence,
                        "case {destination_type}/{case}: expected the stated sentence, got {message}"
                    );
                }
                None => {
                    logs.ok(PUT, &again).await;
                }
            }

            // A refused re-put wrote nothing, so the destination still reports the format it
            // was created with. An ACCEPTED re-put overwrote the parameters with what it
            // named — "all the current delivery destination parameters are overwritten with
            // the new parameter values that you specify" — so one that named the same format
            // keeps it and one that named none leaves the destination with none.
            let held = stored(&logs, &name)
                .await
                .unwrap_or_else(|| panic!("case {destination_type}/{case}: the destination is held"));
            let expected_format = match change {
                Change::Nothing => None,
                _ => Some(FORMATS[0]),
            };
            assert_eq!(
                held["outputFormat"].as_str(),
                expected_format,
                "case {destination_type}/{case}: expected {expected_format:?}, got {held}"
            );
        }
    }
}
