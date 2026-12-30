// SPDX-License-Identifier: CC0-1.0

//! The document a SYNCHRONOUS transcription's reported output location serves.
//!
//! It lives beside the job families' own output documents ([`super::jobs`]) because it is
//! the same rule for the same reason: a location this service REPORTS serves what the
//! answer would have carried, and what the answer carries is the speech recovered from the
//! audio — the words the samples held, never invented ones (see
//! [`super::transcript_document`]).
//!
//! Everything else about the synchronous path — what the audio declares about itself, what
//! that refuses, and which address the transcript is written at — belongs to the one
//! operation that makes those determinations and lives with its handler
//! (`crate::ops::transcribe_audio`).

use crate::ops::types::{TranscribeAudioOutput, TranscriptResponse, TRANSCRIBE_AUDIO_OUTPUT_SCHEMA};

/// The media type the write of a synchronous transcript document DECLARES.
///
/// The transcript is an opaque stream of bytes to the object store, so the write states
/// the generic binary media type registered for exactly that (RFC 2046 §4.5.1,
/// `application/octet-stream`) rather than one derived from the key's extension or the
/// document's own content. `PutObject$ContentType` is bound to `Content-Type`, and Amazon
/// S3 keeps the media type a write declares and reports it verbatim on a later `GetObject`
/// or `HeadObject` — so this is what a client that follows the reported location is told,
/// never the store's own default for a write that declares nothing.
pub const SYNC_TRANSCRIPT_MEDIA_TYPE: &str = "application/octet-stream";

/// The transcript document written at the location a request directed its output to: the
/// very response document the caller would have been handed had it asked for none, so the
/// location serves what the answer would have carried.
///
/// "If you include `OutputConfiguration`, Amazon Transcribe writes the transcript to the
/// Amazon S3 location you specify instead, and the response contains only that location"
/// (`smithy_query(query="operation", operation="TranscribeAudio")`) — the transcript that
/// moved out of the answer, not a second rendering of it. So the bytes are the operation's
/// OWN response document, serialized by the very codec this service's wire protocol
/// serializes `TranscribeAudioResponse` with and against that shape's own schema: the
/// top-level `TranscriptResponse` member, each member's name, its nesting and its omission
/// when the call determined nothing for it are the protocol's, and cannot drift from what a
/// caller that asked for no output location is answered with.
///
/// JSON, as `SyncOutputConfiguration$OutputMediaFileUri`'s own examples name a `.json`
/// file — which is what that codec writes.
///
/// `None` where the codec could not render the document, which leaves the call with
/// nothing to store rather than an object holding something else.
#[must_use]
pub fn sync_transcript_document(transcript: &TranscriptResponse) -> Option<String> {
    use ::aws_smithy_schema::codec::Codec;
    use ::aws_smithy_schema::serde::ShapeSerializer;

    let answered = TranscribeAudioOutput {
        // "Present only if you included OutputConfiguration in your request": the member
        // that reports WHERE the transcript went is not part of the transcript itself.
        output_configuration: None,
        transcript_response: Some(transcript.clone()),
    };
    // The members of this service's shapes are spelled on the wire by their own member
    // names (awsJson1_1 carries no `@jsonName`), which is what this codec writes.
    let mut serializer =
        ::aws_smithy_schema_server::json::JsonCodec::new().create_serializer();
    if let Err(error) = serializer.write_struct(TRANSCRIBE_AUDIO_OUTPUT_SCHEMA, &answered) {
        ::tracing::warn!(
            %error,
            "a synchronous transcript could not be rendered, so nothing was written for it"
        );
        return None;
    }
    Some(serializer.into_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{SyncItem, TranscribeAudioMetadata, TranscribeAudioResults};

    /// The document is the response document: the transcript under the top-level
    /// `TranscriptResponse` member, with every member the call determined spelled as the
    /// model names it and no member it determined nothing for.
    #[test]
    fn the_document_is_the_response_document() {
        let transcript = TranscriptResponse {
            metadata: Some(TranscribeAudioMetadata {
                media_format: Some("mp3".to_string()),
                media_sample_rate_hertz: Some(22_050),
                ..TranscribeAudioMetadata::default()
            }),
            results: Some(TranscribeAudioResults {
                transcript: Some("Today.".to_string()),
                items: Some(vec![
                    SyncItem {
                        id: Some(0),
                        content: Some("Today".to_string()),
                        start_time: Some(0.08),
                        end_time: Some(0.36),
                        ..SyncItem::default()
                    },
                    SyncItem {
                        id: Some(1),
                        content: Some(".".to_string()),
                        ..SyncItem::default()
                    },
                ]),
            }),
            redacted_results: None,
        };
        let document = sync_transcript_document(&transcript).expect("the document renders");
        let read: ::serde_json::Value =
            ::serde_json::from_str(&document).expect("the document is JSON");
        assert_eq!(
            read,
            ::serde_json::json!({
                "TranscriptResponse": {
                    "Metadata": {"MediaFormat": "mp3", "MediaSampleRateHertz": 22_050},
                    "Results": {
                        "Transcript": "Today.",
                        "Items": [
                            {"Id": 0, "Content": "Today", "StartTime": 0.08, "EndTime": 0.36},
                            {"Id": 1, "Content": "."},
                        ],
                    },
                }
            }),
            "case \"a transcript with one word and its closing mark\": expected the \
             response document, got {read:?}"
        );
    }

    /// The same for a REDACTED transcript: the redacted reading is written under the
    /// member the model names it with, and the unredacted one is absent where the request
    /// asked for none.
    #[test]
    fn a_redacted_reading_is_written_under_its_own_member() {
        let transcript = TranscriptResponse {
            metadata: Some(TranscribeAudioMetadata::default()),
            results: None,
            redacted_results: Some(TranscribeAudioResults {
                transcript: Some("[PII]".to_string()),
                items: Some(Vec::new()),
            }),
        };
        let document = sync_transcript_document(&transcript).expect("the document renders");
        let read: ::serde_json::Value =
            ::serde_json::from_str(&document).expect("the document is JSON");
        assert_eq!(
            read,
            ::serde_json::json!({
                "TranscriptResponse": {
                    "Metadata": {},
                    "RedactedResults": {"Transcript": "[PII]", "Items": []},
                }
            }),
            "case \"a redacted reading alone\": expected the response document, got \
             {read:?}"
        );
    }
}
