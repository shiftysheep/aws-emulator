// SPDX-License-Identifier: CC0-1.0

//! The media type this service announces on a response whose whole body is a modelled blob
//! `@httpPayload`.
//!
//! # The rule
//!
//! An operation whose output binds one member as the response's whole `@httpPayload` answers
//! with that member's bytes and nothing else, and the `restJson1` renderer labels the
//! response from the payload member's TYPE: [`PAYLOAD_IMPLIED_MEDIA_TYPE`], the opaque
//! download a blob implies (`vendor/smithy-schema-server/src/http_binding.rs`).
//!
//! RECORDED behaviour: DataZone labels such a payload [`ANNOUNCED_MEDIA_TYPE`], because what
//! the blob carries is the JSON document the caller posted and reads back — the OpenLineage
//! document a lineage event is — rather than an opaque download, so a client or proxy that
//! branches on the media type parses it instead of saving it.
//!
//! [`PAYLOAD_BODIED_READS`] is every operation of this model that answers with such a
//! payload; every other operation answers the JSON envelope its renderer already labels
//! `application/json`, so every other response is left exactly as its producer wrote it, a
//! modelled refusal of this same read among them — only the payload-implied value is
//! replaced.
//!
//! The re-announcement itself is the shared rule of
//! [`::service_common::response_media_type`] — this service states only its own pair, and
//! nothing else about the response (its status, its body, every other header) is touched.
//!
//! Where this service takes it: `Service::override_operation`, behind the authorization
//! decision every modelled operation of this service is served behind
//! ([`super::authorization`]) — the wrapper serves the modelled operation the routing key
//! names and announces the media type on what that walk answered, so the request still walks
//! the one deserialize -> validate -> handle -> serialize path every other operation walks
//! and nothing of the decision or of this service's refusal wording is bypassed.

use ::aws_smithy_schema::Schema;
use ::service_common::response_media_type::{ResponseMediaType, ResponseMediaTypeOperation};

/// The media type the `restJson1` renderer stamps on a response whose body is a blob
/// `@httpPayload` — Smithy's default for a blob, and the only value this module replaces.
const PAYLOAD_IMPLIED_MEDIA_TYPE: &str = "application/octet-stream";

/// The media type DataZone labels such a payload with: the document it carries is JSON.
const ANNOUNCED_MEDIA_TYPE: &str = "application/json";

/// The pair a payload answer of this service is re-announced across.
const MEDIA_TYPE: ResponseMediaType =
    ResponseMediaType::new(PAYLOAD_IMPLIED_MEDIA_TYPE, ANNOUNCED_MEDIA_TYPE);

/// The walk of one modelled operation, with the media type this service labels a document
/// payload with announced on what it answered. Held as a value because the gate this service
/// serves its operations behind is handed the front it serves one through.
pub(crate) const ANNOUNCED_EVENT_PAYLOAD: ResponseMediaTypeOperation =
    ResponseMediaTypeOperation::new(MEDIA_TYPE);

/// Every operation of this model whose SUCCESS body is a document carried as the response's
/// whole payload, beside the generated OUTPUT schema that binding is read from.
///
/// Source: the `event` member of `GetLineageEventOutput`, which
/// `smithy_query(query="operation", operation="GetLineageEvent")` reports as
/// `{httpPayload: true, type: blob}` — the one such OUTPUT this model binds
/// (`PostLineageEvent` binds a blob payload on its INPUT, which this rule does not reach).
const PAYLOAD_BODIED_READS: &[(&str, &Schema)] = &[(
    "GetLineageEvent",
    crate::ops::types::GET_LINEAGE_EVENT_OUTPUT_SCHEMA,
)];

/// The operations of this model whose answer is such a payload, as the routing keys the
/// generated table holds them under — which is what the service wires the wrapper above to.
///
/// Read off the MODEL: a key is one of these only while the shipped output schema still binds
/// a member as the response's whole payload ([`binds_the_body_as_a_payload`]), so an output
/// that stopped carrying one would stop being announced here rather than keeping a label the
/// renderer no longer stamps.
pub(crate) fn payload_bodied_reads() -> impl Iterator<Item = &'static str> {
    PAYLOAD_BODIED_READS
        .iter()
        .filter(|(_, output)| binds_the_body_as_a_payload(output))
        .map(|(operation, _)| *operation)
}

/// Whether `output` binds one of its members as the response's whole `@httpPayload`.
fn binds_the_body_as_a_payload(output: &Schema) -> bool {
    output
        .members()
        .iter()
        .any(|member| member.http_payload().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model binds a payload body on exactly the reads this module announces for: the
    /// claim the pair above rests on, read off the shipped schemas.
    #[test]
    fn the_announced_reads_are_the_ones_the_model_binds_a_payload_body_on() {
        for (operation, output) in PAYLOAD_BODIED_READS {
            assert!(
                binds_the_body_as_a_payload(output),
                "case {operation:?}: expected the model to bind this output as the response's \
                 whole payload, got members {:?}",
                output
                    .members()
                    .iter()
                    .map(|member| member.member_name())
                    .collect::<Vec<_>>()
            );
            assert!(
                payload_bodied_reads().any(|read| read == *operation),
                "case {operation:?}: expected this key to name a document-payload read"
            );
        }
    }

    /// An answer of this service that is a JSON ENVELOPE is none of this module's business:
    /// its key is not claimed, whatever it reports — including the post that carries such a
    /// payload on its REQUEST and the two listings beside this read.
    #[test]
    fn an_operation_answering_an_envelope_is_not_announced_here() {
        for operation in [
            "PostLineageEvent",
            "DeleteLineageEvent",
            "ListLineageEvents",
            "GetLineageNode",
            "QueryGraph",
        ] {
            assert!(
                !payload_bodied_reads().any(|read| read == operation),
                "case {operation:?}: expected an operation answering an envelope to keep the \
                 media type its own producer stamped"
            );
        }
    }

    /// Only the payload-implied value is replaced: an answer already carrying the media type
    /// this service announces, or carrying any other, is handed back as its producer wrote it.
    #[test]
    fn only_the_payload_implied_media_type_is_replaced() {
        assert_eq!(
            MEDIA_TYPE.implied(),
            PAYLOAD_IMPLIED_MEDIA_TYPE,
            "expected the pair to replace only the media type a blob payload implies"
        );
        assert_eq!(
            MEDIA_TYPE.announced(),
            ANNOUNCED_MEDIA_TYPE,
            "expected the pair to announce the media type this service labels a document with"
        );
    }
}
