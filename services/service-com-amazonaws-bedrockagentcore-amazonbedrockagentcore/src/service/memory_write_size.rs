// SPDX-License-Identifier: CC0-1.0

//! How LARGE a request the memory WRITE surface accepts, judged before anything reads it.
//!
//! THE RULE, read off the request's own body length and not expressible as a modelled
//! constraint: the ENDPOINT reads no body longer than [`MAX_REQUEST_BYTES`] at all — the front
//! door's own verdict, in the tree's one wrapper for it
//! (`service_common::front_door::ContentLengthCapped`), stated as the status alone because
//! that is what the recorded refusal of an oversized event carries — no body, and no error
//! shape in a header or in it, so a client resolves no modelled error and reports the status
//! itself.
//!
//! How much CONTENT one write may hand a container is a bound on the PAYLOAD rather than on
//! the request: the recorded service counts the payload's own items — and the DOCUMENT a json
//! item carries rather than the bytes a client's serializer wrote around it — so that bound is
//! applied where the deserialized payload is ([`crate::service::payload_bounds`]) and nothing
//! here derives a refusal of it from the request's length.
//!
//! WHY A WRAPPER AND NOT A LINE IN EACH HANDLER: the bound is on the request's own length,
//! and a handler is handed its deserialized INPUT — the bytes the caller sent are no longer
//! there to count. A wrapper around the operation is where the request still is, which is
//! also where the real service judges it: ahead of deserialization, of input validation and
//! of the handler.
//!
//! Which requests the bound covers is the memory write surface — `CreateEvent` and
//! `IngestData`, the two calls that hand a container content — read off the modelled URIs
//! (`POST /memories/{memoryId}/events`, `POST /memories/{memoryId}/ingest`, source:
//! `smithy_query(query="operation", operation="CreateEvent,IngestData")`), so every request
//! of either is bounded alike and a request of any other operation is untouched.

/// The longest request body this endpoint reads at all, in bytes: ten mebibytes.
///
/// A body past it is refused with no error shape named at all, which is what the recorded
/// refusal of an oversized event carries, while a body up to it reaches the application — a
/// payload of the hundred conversational entries the model admits, each of the hundred
/// thousand characters `Content$text` admits, is about that size and is served. The model
/// declares no such bound, so this is the recorded ceiling rather than a modelled one.
pub(crate) const MAX_REQUEST_BYTES: usize = 10 * 1024 * 1024;

/// WHICH memory write a request addresses, for the seam that routes one behind the bound
/// above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MemoryWrite {
    /// `CreateEvent`: `POST /memories/{memoryId}/events`.
    Event,
    /// `IngestData`: `POST /memories/{memoryId}/ingest`.
    Ingest,
}

/// The write `path` addresses, or `None` for a path that addresses neither: the two modelled
/// URIs named in the module header, matched on their segments so the `memoryId` label between
/// them is whatever the request spelled.
///
/// The METHOD is not read here: the one seam that asks this question has already answered the
/// request of any other method ([`crate::service::EmulatedService::override_operation`]), so
/// both writes are routed for the `POST` their model binds and for nothing else.
pub(crate) fn addressed_memory_write(path: &str) -> Option<MemoryWrite> {
    if service_common::nth_path_segment(path, 0) != Some(MEMORIES_SEGMENT)
        || service_common::nth_path_segment(path, 3).is_some()
    {
        return None;
    }
    match service_common::nth_path_segment(path, 2)? {
        EVENTS_SEGMENT => Some(MemoryWrite::Event),
        INGEST_SEGMENT => Some(MemoryWrite::Ingest),
        _ => None,
    }
}

/// The segments of those two URIs.
const MEMORIES_SEGMENT: &str = "memories";
/// See [`MEMORIES_SEGMENT`].
const EVENTS_SEGMENT: &str = "events";
/// See [`MEMORIES_SEGMENT`].
const INGEST_SEGMENT: &str = "ingest";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the two memory writes are the requests this bound covers, at whatever `memoryId`
    /// the request spells, and no other path of this service is.
    #[test]
    fn the_bound_covers_the_memory_write_surface() {
        // (case, the request path, the write it addresses)
        let rows: [(&str, &str, Option<MemoryWrite>); 7] = [
            (
                "the event write",
                "/memories/m-0123456789/events",
                Some(MemoryWrite::Event),
            ),
            (
                "the ingest write",
                "/memories/m-0123456789/ingest",
                Some(MemoryWrite::Ingest),
            ),
            (
                "an ARN-spelled container's event write",
                "/memories/arn:aws:bedrock-agentcore:us-east-1:123456789012:memory%2Fm-0123456789/events",
                Some(MemoryWrite::Event),
            ),
            (
                "the records listing",
                "/memories/m-0123456789/memoryRecords",
                None,
            ),
            (
                "a read of one event",
                "/memories/m-0123456789/events/1%230a",
                None,
            ),
            (
                "a browser session start",
                "/browsers/b-1/sessions/start",
                None,
            ),
            ("the memories root", "/memories", None),
        ];
        for (case, path, expected) in rows {
            assert_eq!(
                addressed_memory_write(path),
                expected,
                "case {case:?}: expected {expected:?} for {path:?}"
            );
        }
    }
}
