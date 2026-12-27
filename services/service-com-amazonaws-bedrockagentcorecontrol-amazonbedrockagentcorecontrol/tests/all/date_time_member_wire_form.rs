// SPDX-License-Identifier: CC0-1.0

//! The wire form a timestamp member of this service takes, on the structures the
//! operations that SERVE one cannot reach.
//!
//! RULE. On restJson1 a member whose target carries `@timestampFormat("date-time")` is
//! serialized as an RFC 3339 / ISO-8601 UTC STRING, and a member targeting a plain
//! `smithy.api#Timestamp` keeps the protocol's own default, an epoch-seconds NUMBER. The
//! codec decides that per MEMBER, off the member schema it is handed
//! (`Schema::timestamp_format()`), so the form belongs to the shape rather than to the
//! operation reporting it: a listing's element, a read's envelope and a mutation's envelope
//! owe one and the same form, and a structure whose member schema reports no format goes
//! onto the wire as a bare number — not even the modelled JSON type.
//!
//! WHY THESE ROWS. `tests/all/list_projection_wire_form.rs` drives that rule end to end
//! over the operations this service answers today. The structures below are the rest of the
//! surface the rule reaches: each one's own operation still answers 501, so nothing can
//! drive it over HTTP, and its member schema is the whole of what decides the form the day a
//! handler lands. So the rows assert both halves directly — the schema the codec reads the
//! form off, and the bytes that codec then writes.
//!
//! The rows differ along what the rule generalises over: the shape a timestamp is reported
//! on (a page element, a read envelope, a mutation envelope), the member (`createdAt`,
//! `updatedAt`, `lastUpdatedAt`), whether the member is `@required` or optional, the
//! sub-second remainder the instant carries, and — the other half of the rule — a member the
//! model annotates no format for.

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::json::JsonCodec;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::Value;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    CodeInterpreterSummary, GetRegistryRecordOutput, MemorySummary, PaymentConnectorSummary,
    PaymentManagerSummary, RegistryRecordSummary, RegistrySummary,
    RotatePaymentConnectorCredentialsOutput, SubmitRegistryRecordForApprovalOutput,
    UpdateRegistryOutput, UpdateRegistryRecordOutput, UpdateRegistryRecordStatusOutput,
};

/// Every member of this service's structures whose target carries
/// `@timestampFormat("date-time")` and whose operation is not served yet.
///
/// Source: `smithy_query(query="shape",shape="RegistrySummary,RegistryRecordSummary,
/// GetRegistryRecordResponse,UpdateRegistryResponse,UpdateRegistryRecordResponse,
/// UpdateRegistryRecordStatusResponse,SubmitRegistryRecordForApprovalResponse,
/// CodeInterpreterSummary,PaymentManagerSummary,PaymentConnectorSummary")` and
/// `smithy_query(query="operation",operation="RotatePaymentConnectorCredentials")` — every
/// member of those shapes targeting `DateTimestamp`, which the model marks
/// `@timestampFormat("date-time")`.
fn date_time_members() -> Vec<(&'static str, &'static Schema)> {
    vec![
        ("RegistrySummary$createdAt", &RegistrySummary::M_CREATED_AT),
        ("RegistrySummary$updatedAt", &RegistrySummary::M_UPDATED_AT),
        (
            "RegistryRecordSummary$createdAt",
            &RegistryRecordSummary::M_CREATED_AT,
        ),
        (
            "RegistryRecordSummary$updatedAt",
            &RegistryRecordSummary::M_UPDATED_AT,
        ),
        (
            "GetRegistryRecordResponse$createdAt",
            &GetRegistryRecordOutput::M_CREATED_AT,
        ),
        (
            "GetRegistryRecordResponse$updatedAt",
            &GetRegistryRecordOutput::M_UPDATED_AT,
        ),
        (
            "UpdateRegistryResponse$createdAt",
            &UpdateRegistryOutput::M_CREATED_AT,
        ),
        (
            "UpdateRegistryResponse$updatedAt",
            &UpdateRegistryOutput::M_UPDATED_AT,
        ),
        (
            "UpdateRegistryRecordResponse$createdAt",
            &UpdateRegistryRecordOutput::M_CREATED_AT,
        ),
        (
            "UpdateRegistryRecordResponse$updatedAt",
            &UpdateRegistryRecordOutput::M_UPDATED_AT,
        ),
        (
            "UpdateRegistryRecordStatusResponse$updatedAt",
            &UpdateRegistryRecordStatusOutput::M_UPDATED_AT,
        ),
        (
            "SubmitRegistryRecordForApprovalResponse$updatedAt",
            &SubmitRegistryRecordForApprovalOutput::M_UPDATED_AT,
        ),
        (
            "CodeInterpreterSummary$createdAt",
            &CodeInterpreterSummary::M_CREATED_AT,
        ),
        (
            "CodeInterpreterSummary$lastUpdatedAt",
            &CodeInterpreterSummary::M_LAST_UPDATED_AT,
        ),
        (
            "PaymentManagerSummary$createdAt",
            &PaymentManagerSummary::M_CREATED_AT,
        ),
        (
            "PaymentManagerSummary$lastUpdatedAt",
            &PaymentManagerSummary::M_LAST_UPDATED_AT,
        ),
        (
            "PaymentConnectorSummary$lastUpdatedAt",
            &PaymentConnectorSummary::M_LAST_UPDATED_AT,
        ),
        (
            "RotatePaymentConnectorCredentialsResponse$lastUpdatedAt",
            &RotatePaymentConnectorCredentialsOutput::M_LAST_UPDATED_AT,
        ),
    ]
}

/// The structure as the restJson1 codec writes it: the same codec and the same entry point
/// the protocol's own response serializer uses, so the bytes are the ones a client would
/// read.
///
/// `pub(crate)` so the sibling suite carrying the rows this one does not
/// (`registry_and_payment_timestamp_wire_form`) renders through this one codec rather than
/// standing up a second one.
pub(crate) fn rendered(case: &str, schema: &Schema, value: &dyn SerializableStruct) -> Value {
    let mut serializer = JsonCodec::rest_json().create_serializer();
    serializer
        .write_struct(schema, value)
        .unwrap_or_else(|error| panic!("case {case:?}: the codec writes the structure ({error})"));
    let body = serializer.finish();
    serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the codec writes JSON, got {:?} ({error})",
            String::from_utf8_lossy(&body)
        )
    })
}

/// The member at `member` of `body`, or `Value::Null` when the body carries none.
pub(crate) fn at(body: &Value, member: &str) -> Value {
    body.get(member).cloned().unwrap_or(Value::Null)
}

/// Assert `value` is the RFC 3339 UTC rendering of `instant`: a JSON STRING, in UTC, that
/// parses back to the very instant it was written from.
pub(crate) fn assert_date_time(case: &str, member: &str, value: &Value, instant: DateTime) {
    assert!(
        !value.is_number(),
        "case {case:?}: {member} is a date-time member, which restJson1 renders as a string \
         and never as the protocol's default number, got {value}"
    );
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} is reported as a string, got {value}");
    });
    assert!(
        rendered.ends_with('Z'),
        "case {case:?}: {member} is reported in UTC, got {rendered:?}"
    );
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} parses as RFC 3339, got {rendered:?} ({error})")
    });
    assert_eq!(
        parsed, instant,
        "case {case:?}: {member} names the instant it was written from, got {rendered:?}"
    );
}

/// RULE, first half: the member schema the codec reads the wire form off carries the format
/// the model names for that member.
///
/// This is what fails if one of these structures goes back to the vendored codegen's
/// output, which drops the trait (see `src/ops/types/date_time_wire.rs`).
#[test]
fn every_date_time_member_schema_carries_the_format_the_model_names() {
    for (case, schema) in date_time_members() {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            matches!(format, Some(TimestampFormat::DateTime)),
            "case {case:?}: the member schema must carry @timestampFormat(date-time), got \
             {format:?}"
        );
    }
}

/// RULE, the other half: a member the model annotates no format for carries none, so it
/// keeps the protocol's default form. Nothing above put a format where the model names one
/// nowhere.
///
/// The rows are non-timestamp members of the shapes above. A member targeting the prelude
/// `smithy.api#Timestamp` is the other case this half covers — `MemorySummary`'s instants
/// carry no `@timestampFormat` (`smithy_query(query="shape",shape="MemorySummary")`) — and
/// it is checked on the BYTES below, since a schema the vendored derive emits keeps its
/// member constants to the crate.
#[test]
fn a_member_the_model_names_no_format_for_carries_none() {
    for (case, schema) in [
        ("RegistrySummary$status", &RegistrySummary::M_STATUS),
        ("RegistrySummary$registryArn", &RegistrySummary::M_REGISTRY_ARN),
        ("CodeInterpreterSummary$name", &CodeInterpreterSummary::M_NAME),
        ("PaymentConnectorSummary$type", &PaymentConnectorSummary::M_TYPE),
        (
            "RotatePaymentConnectorCredentialsResponse$status",
            &RotatePaymentConnectorCredentialsOutput::M_STATUS,
        ),
    ] {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            format.is_none(),
            "case {case:?}: the model annotates no format for this member, got {format:?}"
        );
    }
}

/// RULE, both halves on the BYTES: the codec writes a date-time member as an RFC 3339
/// string and a plain-`Timestamp` member as an epoch-seconds number, out of the same
/// structures and the same codec a response is serialized with.
///
/// The instants span the sub-second remainder a reported value can carry — a whole second
/// and one carrying milliseconds — because the fraction is the part a rendering can lose.
#[test]
fn the_codec_writes_each_timestamp_member_in_the_form_its_member_schema_names() {
    for (instant_case, millis) in [
        ("a whole second", 1_700_000_000_000i64),
        ("milliseconds", 1_700_000_123_456i64),
    ] {
        let instant = DateTime::from_millis(millis);

        // A page element of a listing: every date-time member of the element is a string.
        let case = &format!("ListRegistries element, {instant_case}");
        let body = rendered(
            case,
            &RegistrySummary::SCHEMA,
            &RegistrySummary {
                name: "catalog".to_string(),
                description: None,
                registry_id: "abcdefghijkl".to_string(),
                registry_arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:registry/\
                               abcdefghijkl"
                    .to_string(),
                authorizer_type: Some("AWS_IAM".to_string()),
                status: "READY".to_string(),
                status_reason: None,
                created_at: instant,
                updated_at: instant,
            },
        );
        for member in ["createdAt", "updatedAt"] {
            assert_date_time(case, member, &at(&body, member), instant);
        }

        // An element whose optional date-time member is present, and one where it is not:
        // an absent optional member is written not at all, never as a null or a number.
        for (presence, last_updated_at) in [("present", Some(instant)), ("absent", None)] {
            let case = &format!("ListCodeInterpreters element, lastUpdatedAt {presence}, {instant_case}");
            let body = rendered(
                case,
                &CodeInterpreterSummary::SCHEMA,
                &CodeInterpreterSummary {
                    code_interpreter_id: "aws.codeinterpreter.v1".to_string(),
                    code_interpreter_arn: "arn:aws:bedrock-agentcore:us-east-1:aws:\
                                           code-interpreter/aws.codeinterpreter.v1"
                        .to_string(),
                    name: None,
                    description: None,
                    status: "READY".to_string(),
                    created_at: Some(instant),
                    last_updated_at,
                },
            );
            assert_date_time(case, "createdAt", &at(&body, "createdAt"), instant);
            match last_updated_at {
                Some(_) => {
                    assert_date_time(case, "lastUpdatedAt", &at(&body, "lastUpdatedAt"), instant);
                }
                None => assert!(
                    body.get("lastUpdatedAt").is_none(),
                    "case {case:?}: an optional member nothing filled is not written, got {body}"
                ),
            }
        }

        // A mutation's envelope owes the same form a listing's element does.
        let case = &format!("RotatePaymentConnectorCredentials envelope, {instant_case}");
        let body = rendered(
            case,
            &RotatePaymentConnectorCredentialsOutput::SCHEMA,
            &RotatePaymentConnectorCredentialsOutput {
                payment_connector_id: "connector-0123456789".to_string(),
                payment_manager_id: "manager-0123456789".to_string(),
                last_updated_at: instant,
                status: "READY".to_string(),
            },
        );
        assert_date_time(case, "lastUpdatedAt", &at(&body, "lastUpdatedAt"), instant);

        // The other half, on the bytes: a member the model gives no format keeps the
        // protocol's epoch-seconds number.
        let case = &format!("ListMemories element, {instant_case}");
        let body = rendered(
            case,
            &MemorySummary::SCHEMA,
            &MemorySummary {
                arn: Some(
                    "arn:aws:bedrock-agentcore:us-east-1:000000000000:memory/mem-0123456789"
                        .to_string(),
                ),
                id: Some("mem-0123456789".to_string()),
                status: Some("ACTIVE".to_string()),
                created_at: instant,
                updated_at: instant,
                managed_by_resource_arn: None,
            },
        );
        for member in ["createdAt", "updatedAt"] {
            let value = at(&body, member);
            let seconds = value.as_f64().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {member} targets a plain Timestamp, which restJson1 renders \
                     as an epoch-seconds number, got {value}"
                )
            });
            let expected = millis as f64 / 1_000.0;
            // Sub-millisecond, the precision this API reports an instant to: the comparison
            // is on the INSTANT the number names, not on double rounding.
            assert!(
                (seconds - expected).abs() < 0.000_5,
                "case {case:?}: {member} names the instant it was written from, expected \
                 {expected}, got {seconds}"
            );
        }
    }
}
