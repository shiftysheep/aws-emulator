// SPDX-License-Identifier: CC0-1.0

//! The log EVENT one exported span is delivered as, for an export that names the log group its
//! spans are to be queryable in.
//!
//! An export addressed at a destination log group has its spans delivered there as log events,
//! which is what makes a span queryable through CloudWatch Logs at all. The event is the SPAN —
//! the entity the exporter sent — rather than the segment document that span also records
//! ([`super::segment_document`]): a reader of the group asks for a span by the identifiers and
//! the members the protocol gives it, so the event carries the span's own `traceId` and
//! `spanId` in the protocol's own hexadecimal spelling, the span's `name`, the `kind` the
//! protocol names that kind, the attributes the export's resource described the producing
//! service with, and the instants the span carries — with the duration those instants state,
//! which is the one value of the event derived rather than copied.
//!
//! Nothing is invented: every member comes from the span or from the resource that shipped it,
//! and a member the span does not carry is absent rather than written as a zero a client would
//! read as a fact. A span the exporter sent before it closed carries no end, so it states no
//! duration either.

use opentelemetry_proto::tonic::common::v1::{any_value, AnyValue, KeyValue};
use opentelemetry_proto::tonic::trace::v1::{span::SpanKind, Span};
use serde_json::{Map, Value};

/// The prefix the protocol's generated name for a span kind carries (`SPAN_KIND_SERVER`),
/// which a delivered event spells the kind without.
///
/// The names themselves are the protocol's own ([`SpanKind::as_str_name`]), so the catalog of
/// kinds is read off the published definitions rather than restated here.
const SPAN_KIND_PREFIX: &str = "SPAN_KIND_";

/// How deep a nested attribute value is read before it is left out: an attribute value may
/// nest arrays and key-value lists without bound, and a delivered event is one log event.
const MAX_VALUE_DEPTH: usize = 4;

/// The log event `span` is delivered as, with `resource_attributes` describing the service
/// that produced it (the export's own `resource`).
pub fn span_event(span: &Span, resource_attributes: &[KeyValue]) -> String {
    let mut event = Map::new();
    event.insert(
        "resource".to_string(),
        Value::Object(Map::from_iter([(
            "attributes".to_string(),
            Value::Object(attribute_map(resource_attributes, 0)),
        )])),
    );
    event.insert(
        "traceId".to_string(),
        Value::String(super::hexadecimal(&span.trace_id)),
    );
    event.insert(
        "spanId".to_string(),
        Value::String(super::hexadecimal(&span.span_id)),
    );
    // A span recorded under another span of the same trace names it; a root span names none,
    // and the protocol writes "no parent" as an unset id.
    if span.parent_span_id.iter().any(|byte| *byte != 0) {
        event.insert(
            "parentSpanId".to_string(),
            Value::String(super::hexadecimal(&span.parent_span_id)),
        );
    }
    event.insert("name".to_string(), Value::String(span.name.clone()));
    event.insert("kind".to_string(), Value::String(kind_name(span.kind)));
    event.insert(
        "startTimeUnixNano".to_string(),
        Value::from(span.start_time_unix_nano),
    );
    // "Specify either an end_time or in_progress": a span the exporter sent before it closed
    // carries neither an end nor the duration an end states.
    if span.end_time_unix_nano != 0 {
        event.insert(
            "endTimeUnixNano".to_string(),
            Value::from(span.end_time_unix_nano),
        );
        event.insert(
            "durationNano".to_string(),
            Value::from(
                span.end_time_unix_nano
                    .saturating_sub(span.start_time_unix_nano),
            ),
        );
    }
    if !span.attributes.is_empty() {
        event.insert(
            "attributes".to_string(),
            Value::Object(attribute_map(&span.attributes, 0)),
        );
    }
    Value::Object(event).to_string()
}

/// The name the protocol gives the span kind `kind`, without the prefix those names carry — so
/// the kind the protocol numbers 2 is delivered as `SERVER`. A number the protocol assigns no
/// kind is the unspecified one, which is what an unset kind is.
fn kind_name(kind: i32) -> String {
    let named = SpanKind::try_from(kind).unwrap_or_default().as_str_name();
    named.strip_prefix(SPAN_KIND_PREFIX).unwrap_or(named).to_string()
}

/// `attributes` as the object a reader looks one up in by its key: the value each key carries,
/// at nesting level `depth`.
fn attribute_map(attributes: &[KeyValue], depth: usize) -> Map<String, Value> {
    attributes
        .iter()
        .filter_map(|attribute| {
            // A key the export states as an INDEX into a strings table of its own names a key
            // this event cannot resolve, and an attribute no reader can look up by its key is
            // not one this event carries.
            if attribute.key.is_empty() {
                return None;
            }
            let value = attribute.value.as_ref()?;
            Some((attribute.key.clone(), attribute_value(value, depth)?))
        })
        .collect()
}

/// The one value an attribute holds, as the JSON value it is, or `None` for a value nested
/// past [`MAX_VALUE_DEPTH`] and for one the protocol holds nothing in.
fn attribute_value(value: &AnyValue, depth: usize) -> Option<Value> {
    if depth >= MAX_VALUE_DEPTH {
        return None;
    }
    match value.value.as_ref()? {
        any_value::Value::StringValue(text) => Some(Value::String(text.clone())),
        any_value::Value::BoolValue(flag) => Some(Value::Bool(*flag)),
        any_value::Value::IntValue(number) => Some(Value::from(*number)),
        any_value::Value::DoubleValue(number) => Some(Value::from(*number)),
        any_value::Value::ArrayValue(values) => Some(Value::Array(
            values
                .values
                .iter()
                .filter_map(|value| attribute_value(value, depth + 1))
                .collect(),
        )),
        any_value::Value::KvlistValue(pairs) => Some(Value::Object(attribute_map(
            &pairs.values,
            depth.saturating_add(1),
        ))),
        // The protocol carries an opaque value as bytes, which JSON states in the encoding the
        // protocol's own JSON mapping gives them.
        any_value::Value::BytesValue(bytes) => {
            Some(Value::String(::data_encoding::BASE64.encode(bytes)))
        }
        // A value the export states as an index into a strings table of its own names a string
        // this event cannot resolve, so it carries none.
        any_value::Value::StringValueStrindex(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry_proto::tonic::common::v1::{ArrayValue, KeyValueList};

    /// One string attribute.
    fn text(key: &str, value: &str) -> KeyValue {
        KeyValue {
            key: key.to_string(),
            value: Some(AnyValue {
                value: Some(any_value::Value::StringValue(value.to_string())),
            }),
            ..KeyValue::default()
        }
    }

    /// One span of the trace and ids given, of `kind`, closed at `ended`.
    fn span(kind: i32, parent: Vec<u8>, ended: u64) -> Span {
        Span {
            trace_id: (0u8..16).collect(),
            span_id: vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 1],
            parent_span_id: parent,
            name: "handler".to_string(),
            kind,
            start_time_unix_nano: 1_700_000_400_000_000_000,
            end_time_unix_nano: ended,
            ..Span::default()
        }
    }

    /// RULE: a delivered span event carries the span's own identifiers, name, kind as the
    /// protocol names it, the instants it carries and the duration they state, and the
    /// attributes the export's resource described its service with.
    ///
    /// The rows span what the rule generalises over: every kind the protocol numbers, a span
    /// that is still open, and a span recorded under another.
    #[test]
    fn a_delivered_event_is_the_span_the_exporter_sent() {
        let resource = vec![text("service.name", "checkout")];
        let parent = vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 2];
        let ended = 1_700_000_401_500_000_000;
        // (case, the span, the members the event must carry)
        let rows: Vec<(&str, Span, Value)> = vec![
            (
                "a server span",
                span(2, Vec::new(), ended),
                ::serde_json::json!({
                    "resource": {"attributes": {"service.name": "checkout"}},
                    "traceId": "000102030405060708090a0b0c0d0e0f",
                    "spanId": "9ab0000000000001",
                    "name": "handler",
                    "kind": "SERVER",
                    "startTimeUnixNano": 1_700_000_400_000_000_000u64,
                    "endTimeUnixNano": 1_700_000_401_500_000_000u64,
                    "durationNano": 1_500_000_000u64,
                }),
            ),
            (
                "a client span recorded under another span",
                span(3, parent, ended),
                ::serde_json::json!({
                    "resource": {"attributes": {"service.name": "checkout"}},
                    "traceId": "000102030405060708090a0b0c0d0e0f",
                    "spanId": "9ab0000000000001",
                    "parentSpanId": "9ab0000000000002",
                    "name": "handler",
                    "kind": "CLIENT",
                    "startTimeUnixNano": 1_700_000_400_000_000_000u64,
                    "endTimeUnixNano": 1_700_000_401_500_000_000u64,
                    "durationNano": 1_500_000_000u64,
                }),
            ),
            (
                "an internal span the exporter sent before it closed",
                span(1, Vec::new(), 0),
                ::serde_json::json!({
                    "resource": {"attributes": {"service.name": "checkout"}},
                    "traceId": "000102030405060708090a0b0c0d0e0f",
                    "spanId": "9ab0000000000001",
                    "name": "handler",
                    "kind": "INTERNAL",
                    "startTimeUnixNano": 1_700_000_400_000_000_000u64,
                }),
            ),
            (
                "a producer span",
                span(4, Vec::new(), ended),
                ::serde_json::json!({
                    "resource": {"attributes": {"service.name": "checkout"}},
                    "traceId": "000102030405060708090a0b0c0d0e0f",
                    "spanId": "9ab0000000000001",
                    "name": "handler",
                    "kind": "PRODUCER",
                    "startTimeUnixNano": 1_700_000_400_000_000_000u64,
                    "endTimeUnixNano": 1_700_000_401_500_000_000u64,
                    "durationNano": 1_500_000_000u64,
                }),
            ),
            (
                "a consumer span",
                span(5, Vec::new(), ended),
                ::serde_json::json!({
                    "resource": {"attributes": {"service.name": "checkout"}},
                    "traceId": "000102030405060708090a0b0c0d0e0f",
                    "spanId": "9ab0000000000001",
                    "name": "handler",
                    "kind": "CONSUMER",
                    "startTimeUnixNano": 1_700_000_400_000_000_000u64,
                    "endTimeUnixNano": 1_700_000_401_500_000_000u64,
                    "durationNano": 1_500_000_000u64,
                }),
            ),
            (
                "a span of no kind at all",
                span(0, Vec::new(), ended),
                ::serde_json::json!({
                    "resource": {"attributes": {"service.name": "checkout"}},
                    "traceId": "000102030405060708090a0b0c0d0e0f",
                    "spanId": "9ab0000000000001",
                    "name": "handler",
                    "kind": "UNSPECIFIED",
                    "startTimeUnixNano": 1_700_000_400_000_000_000u64,
                    "endTimeUnixNano": 1_700_000_401_500_000_000u64,
                    "durationNano": 1_500_000_000u64,
                }),
            ),
        ];
        for (case, span, expected) in rows {
            let written = span_event(&span, &resource);
            let actual: Value = ::serde_json::from_str(&written).expect("a JSON document");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the event {expected}, got {actual}"
            );
        }
    }

    /// RULE: the attributes a span and its resource carry are the values they hold, whatever
    /// kind of value that is, looked up by the key that carries them.
    #[test]
    fn an_events_attributes_are_the_values_they_hold() {
        let composite = KeyValue {
            key: "retries".to_string(),
            value: Some(AnyValue {
                value: Some(any_value::Value::ArrayValue(ArrayValue {
                    values: vec![
                        AnyValue {
                            value: Some(any_value::Value::IntValue(1)),
                        },
                        AnyValue {
                            value: Some(any_value::Value::DoubleValue(2.5)),
                        },
                    ],
                })),
            }),
            ..KeyValue::default()
        };
        let nested = KeyValue {
            key: "client".to_string(),
            value: Some(AnyValue {
                value: Some(any_value::Value::KvlistValue(KeyValueList {
                    values: vec![text("sdk", "otel")],
                })),
            }),
            ..KeyValue::default()
        };
        let flagged = KeyValue {
            key: "sampled".to_string(),
            value: Some(AnyValue {
                value: Some(any_value::Value::BoolValue(true)),
            }),
            ..KeyValue::default()
        };
        let opaque = KeyValue {
            key: "digest".to_string(),
            value: Some(AnyValue {
                value: Some(any_value::Value::BytesValue(vec![0x01, 0x02, 0x03])),
            }),
            ..KeyValue::default()
        };
        let mut span = span(2, Vec::new(), 1_700_000_401_000_000_000);
        span.attributes = vec![composite, nested, flagged, opaque];
        let written = span_event(&span, &[text("service.name", "checkout")]);
        let actual: Value = ::serde_json::from_str(&written).expect("a JSON document");
        assert_eq!(
            actual.get("attributes"),
            Some(&::serde_json::json!({
                "retries": [1, 2.5],
                "client": {"sdk": "otel"},
                "sampled": true,
                "digest": "AQID",
            })),
            "expected the attributes the span carried, got {actual}"
        );
    }
}
