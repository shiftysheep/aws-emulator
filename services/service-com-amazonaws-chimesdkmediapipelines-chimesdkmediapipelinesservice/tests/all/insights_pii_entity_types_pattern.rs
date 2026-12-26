// SPDX-License-Identifier: CC0-1.0

//! Which FORM of the PII-entity-type expression a `@pattern` refusal of this service
//! quotes, at every member targeting the shape that declares it, end to end over HTTP.
//!
//! The wire harness is the stream-pool suite's ([`crate::kinesis_video_stream_pool_lifecycle`]):
//! one `MultiServiceRouter` with this service mounted on one shared engine, so every
//! assertion here is about the emulator's HTTP behaviour rather than an internal helper.
//!
//! The RULE pinned here, one level above the recorded case (one member, one operation):
//!
//! > A `@pattern` clause quotes the expression the SERVICE PUBLISHES for the violated
//! > member's shape, which is reference data about that shape and not the modelled
//! > expression re-serialized. The PII-entity-type grammar of this model is published
//! > without the anchor that CLOSES it, so every member targeting the shape declaring it
//! > quotes that form — in whichever operation and inside whichever element the value
//! > arrived — and the form changes nothing about WHICH values are refused, the check being
//! > the model's expression as written.
//!
//! The table spans what the rule generalises over: the OPERATION the value arrived on
//! (the create and the update of a configuration), the MEMBER it sat at (both transcription
//! processor configurations of this model), the POSITION of the element inside `Elements`
//! (so the member path a clause states is the request's own), the FORM of the rejected value
//! (which character outside the class, and where in the value it sits) and, in the other
//! direction, values the expression admits — at both published `@length` bounds included.

use serde_json::{json, Value};

use crate::kinesis_video_stream_pool_lifecycle::{encode_label, Emulator, Response, ACCOUNT, REGION};

/// The expression the PII entity type shape declares. Source:
/// `smithy_query(query="shape",shape="PiiEntityTypes")` — `@length` 1..300 and
/// `@pattern "^[A-Z_, ]+$"`.
const DECLARED: &str = "^[A-Z_, ]+$";

/// The form this service publishes that expression in: the model's text less the anchor
/// that CLOSES it, its opening anchor kept.
const PUBLISHED: &str = "^[A-Z_, ]+";

/// The published `@length` bounds of that shape, from the same query.
const LENGTH: (usize, usize) = (1, 300);

/// The wire error code the REQUEST BOUNDARY refuses a value outside a modelled constraint
/// with, ahead of any handler of this service.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The collection route the configuration operations hang off, from
/// `smithy_query(query="digest")`: `POST /media-insights-pipeline-configurations` and
/// `PUT …/{Identifier}`.
const CONFIGURATIONS: &str = "/media-insights-pipeline-configurations";

/// A `ResourceAccessRoleArn` satisfying the modelled `Arn` shape.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/media-insights-access";

/// One processor member of this model whose `PiiEntityTypes` targets the shape above
/// (`smithy_query(query="shape",
/// shape="AmazonTranscribeProcessorConfiguration,AmazonTranscribeCallAnalyticsProcessorConfiguration")`),
/// with the element `Type` it belongs to and the lowerCamel configuration segment a clause
/// names it by.
struct Processor {
    /// The element `Type` the configuration hangs off.
    element_type: &'static str,
    /// The element member the configuration arrives at, as the request spells it.
    configuration: &'static str,
    /// That member's lowerCamel wire name, as a clause's member path states it.
    wire: &'static str,
}

/// Both transcription processors of this model, each carrying a `PiiEntityTypes` member of
/// the one shape.
const PROCESSORS: &[Processor] = &[
    Processor {
        element_type: "AmazonTranscribeProcessor",
        configuration: "AmazonTranscribeProcessorConfiguration",
        wire: "amazonTranscribeProcessorConfiguration",
    },
    Processor {
        element_type: "AmazonTranscribeCallAnalyticsProcessor",
        configuration: "AmazonTranscribeCallAnalyticsProcessorConfiguration",
        wire: "amazonTranscribeCallAnalyticsProcessorConfiguration",
    },
];

/// Values the declared expression EXCLUDES, differing along the character that puts them
/// outside its class and where in the value that character sits. Each is within the shape's
/// `@length` bounds, so the refusal carries the `@pattern` clause alone.
const REJECTED: &[&str] = &[
    "name,email",
    "ssn,pin,email",
    "NAME,email",
    "NAME,EMAIL1",
    "NAME;EMAIL",
    "NAME.EMAIL",
    "name",
    "NAME-EMAIL",
    "NÄME",
    "ALL!",
];

/// Values the declared expression ADMITS, spanning the character classes it names
/// (upper-case letters, the underscore, the comma and the space) and both `@length` bounds.
/// Source for the entity types themselves: the `PiiEntityTypes` member doc — `ADDRESS`,
/// `BANK_ACCOUNT_NUMBER`, `EMAIL`, `NAME`, `PHONE`, `PIN`, `SSN`, `ALL`.
fn admitted() -> Vec<String> {
    let (min, max) = LENGTH;
    vec![
        "A".repeat(min),
        "ALL".to_string(),
        "NAME,EMAIL".to_string(),
        "NAME, EMAIL, BANK_ACCOUNT_NUMBER".to_string(),
        // The longest value the shape allows, built out of the class the expression names.
        format!("{},ALL", "A".repeat(max - 4)),
    ]
}

/// An element list carrying `processor` at position `position`, padded in front with
/// data-stream sinks so the member path a clause states names that position — and carrying
/// the sink the processor has to deliver to, which the element rules require.
fn elements(processor: &Processor, position: usize, pii_entity_types: &str) -> Value {
    let mut list: Vec<Value> = (0..position).map(sink_element).collect();
    // `LanguageCode` is @required on the call-analytics configuration and optional on the
    // other, so it is named on both alike.
    let configuration = json!({
        "LanguageCode": "en-US",
        // The member doc requires an identification or redaction type beside the entity
        // types; the identification one is named here for every row alike.
        "ContentIdentificationType": "PII",
        "PiiEntityTypes": pii_entity_types,
    });
    let mut element = ::serde_json::Map::new();
    element.insert("Type".to_string(), json!(processor.element_type));
    element.insert(processor.configuration.to_string(), configuration);
    list.push(Value::Object(element));
    list.push(sink_element(position + 1));
    Value::Array(list)
}

/// One data-stream sink element; `index` only keeps the ARNs distinct.
fn sink_element(index: usize) -> Value {
    json!({
        "Type": "KinesisDataStreamSink",
        "KinesisDataStreamSinkConfiguration": {
            "InsightsTarget": format!("arn:aws:kinesis:{REGION}:{ACCOUNT}:stream/insights-{index}"),
        },
    })
}

/// The create body for a configuration named `name` whose element at `position` carries
/// `pii_entity_types`.
fn create_body(name: &str, processor: &Processor, position: usize, pii_entity_types: &str) -> Value {
    json!({
        "MediaInsightsPipelineConfigurationName": name,
        "ResourceAccessRoleArn": ROLE_ARN,
        "Elements": elements(processor, position, pii_entity_types),
    })
}

/// The update body for the same element list — the update declares the same two members.
fn update_body(processor: &Processor, position: usize, pii_entity_types: &str) -> Value {
    json!({
        "ResourceAccessRoleArn": ROLE_ARN,
        "Elements": elements(processor, position, pii_entity_types),
    })
}

/// AWS's envelope over the one clause of a single-violation refusal.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a `@pattern` violation is stated with: the submitted value, the member's wire
/// path and the expression the service publishes for its shape.
fn pattern_clause(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {pattern}"
    )
}

/// The `message` of an error answer, whichever casing the layer that produced it spells.
fn message_of(response: &Response) -> String {
    response
        .body
        .pointer("/message")
        .or_else(|| response.body.pointer("/Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The member path a clause states for the entity types of the element at `position`.
fn member_path(processor: &Processor, position: usize) -> String {
    format!(
        "elements.{}.member.{}.piiEntityTypes",
        position + 1,
        processor.wire
    )
}

/// RULE: every value outside the declared expression is refused — on the create and on the
/// update alike, at both processor members and whatever position the element sits at — with
/// the form published for that shape, under AWS's envelope, with the value and the member
/// path taken from the request.
#[tokio::test]
async fn pii_entity_types_outside_the_class_quote_the_published_form() {
    let emulator = Emulator::new();
    // One stored configuration the update rows are applied to, carrying no entity types.
    let stored = "pii-entity-types-update-target";
    let created = emulator
        .call(
            "POST",
            CONFIGURATIONS,
            Some(json!({
                "MediaInsightsPipelineConfigurationName": stored,
                "ResourceAccessRoleArn": ROLE_ARN,
                "Elements": [
                    {
                        "Type": "AmazonTranscribeProcessor",
                        "AmazonTranscribeProcessorConfiguration": { "LanguageCode": "en-US" },
                    },
                    sink_element(0),
                ],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case setup: expected the configuration to be created, got {} with {:?}",
        created.status, created.body
    );

    for processor in PROCESSORS {
        for (position, rejected) in (0..3).cycle().zip(REJECTED.iter()) {
            let expected = envelope(&pattern_clause(
                rejected,
                &member_path(processor, position),
                PUBLISHED,
            ));
            for operation in ["CreateMediaInsightsPipelineConfiguration", "UpdateMediaInsightsPipelineConfiguration"] {
                let case = format!(
                    "{operation} / {} / element {position} / {rejected}",
                    processor.configuration
                );
                let refused = if operation.starts_with("Create") {
                    emulator
                        .call(
                            "POST",
                            CONFIGURATIONS,
                            Some(create_body(
                                "pii-entity-types-refused",
                                processor,
                                position,
                                rejected,
                            )),
                        )
                        .await
                } else {
                    emulator
                        .call(
                            "PUT",
                            &format!("{CONFIGURATIONS}/{}", encode_label(stored)),
                            Some(update_body(processor, position, rejected)),
                        )
                        .await
                };
                assert_eq!(
                    refused.status, 400,
                    "case {case:?}: expected 400, got {} with {:?}",
                    refused.status, refused.body
                );
                assert_eq!(
                    refused.error_code(),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: expected the boundary's error code, got {:?}",
                    refused.body
                );
                let message = message_of(&refused);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
            }
        }
    }
}

/// RULE (what the form is NOT): the published form is not the declared expression
/// re-serialized — it keeps the anchor that OPENS the model's text and drops the one that
/// CLOSES it, and it drops nothing else of that text.
#[tokio::test]
async fn the_published_pii_form_drops_only_the_closing_anchor() {
    let emulator = Emulator::new();
    for processor in PROCESSORS {
        let case = format!("{} / the quoted form", processor.configuration);
        let refused = emulator
            .call(
                "POST",
                CONFIGURATIONS,
                Some(create_body("pii-quoted-form", processor, 0, "name,email")),
            )
            .await;
        let message = message_of(&refused);
        let quoted = message
            .rsplit("regular expression pattern: ")
            .next()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            quoted, PUBLISHED,
            "case {case:?}: expected {PUBLISHED:?}, got {quoted:?}"
        );
        assert!(
            quoted.starts_with('^'),
            "case {case:?}: the form published here keeps the model's opening anchor, got \
             {quoted:?}"
        );
        assert!(
            !quoted.ends_with('$'),
            "case {case:?}: the anchor that closes the declared text must not be quoted, got \
             {quoted:?}"
        );
        assert_eq!(
            DECLARED.strip_suffix('$'),
            Some(quoted.as_str()),
            "case {case:?}: a published form only drops anchors of the declared text \
             {DECLARED:?}, got {quoted:?}"
        );
    }
}

/// RULE (the other half): the published form changes only what a refusal QUOTES, never which
/// values are refused — every value the declared expression admits is served at both
/// processor members, its `@length` bounds included.
#[tokio::test]
async fn which_pii_entity_types_are_refused_is_still_the_declared_expression() {
    let emulator = Emulator::new();
    for processor in PROCESSORS {
        for (index, value) in admitted().into_iter().enumerate() {
            let case = format!(
                "{} / {} characters admitted",
                processor.configuration,
                value.len()
            );
            let name = format!("pii-admitted-{}-{index}", processor.element_type);
            let served = emulator
                .call(
                    "POST",
                    CONFIGURATIONS,
                    Some(create_body(&name, processor, 0, &value)),
                )
                .await;
            assert_eq!(
                served.status, 201,
                "case {case:?}: a value the declared expression admits must be served, got {} \
                 with {:?}",
                served.status, served.body
            );
            // And the stored configuration reports it back unchanged, so what was admitted is
            // what a later read renders.
            let read = emulator
                .call(
                    "GET",
                    &format!("{CONFIGURATIONS}/{}", encode_label(&name)),
                    None,
                )
                .await;
            let reported = read
                .body
                .pointer(&format!(
                    "/MediaInsightsPipelineConfiguration/Elements/0/{}/PiiEntityTypes",
                    processor.configuration
                ))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                reported, value,
                "case {case:?}: expected the stored entity types to be reported, got \
                 {reported:?} in {:?}",
                read.body
            );
        }
    }
}
