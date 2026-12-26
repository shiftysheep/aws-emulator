// SPDX-License-Identifier: CC0-1.0

//! The Chime SDK MEETING a capture source names, resolved where Chime SDK Meetings holds it.
//!
//! A media capture pipeline records the meeting the caller names
//! (`CreateMediaCapturePipeline$SourceArn`, with `SourceType` `ChimeSdkMeeting` — the only
//! source type the model declares), and the real service will not mint a pipeline for a
//! meeting that is not there: the source has to resolve at create time, so a request naming a
//! meeting whose delete has completed is refused exactly as one naming a meeting that never
//! existed. The member's modelled `@pattern` only says the value is ARN-shaped, so the create
//! resolves it BEFORE anything is written. This module is that one resolution, kept out of the
//! handler so the store and the hop stay separable.
//!
//! The question is put to this emulator's own Chime SDK Meetings, the way every emulated
//! service reaches another: the AWS SDK over the emulator's in-process transport, through the
//! operation callback — the ONE construction of that hop
//! ([`::service_common::chime_sdk_meetings_client`]) — which opens no socket, resolves no name
//! and reaches nothing outside this process. So the meeting a client staged with `CreateMeeting`
//! is the meeting this read resolves, and a `DeleteMeeting` is observable here at the next
//! create.
//!
//! Only what that service ANSWERED establishes anything, which is the rule every cross-service
//! pre-condition in this tree follows (see [`crate::state::sink_bucket`] for the same reading of
//! an object store's answer): a meeting is absent only where Chime SDK Meetings SAID it holds
//! none under that identifier. An emulator assembled with no Chime SDK Meetings to ask, and an
//! answer that could not be read, leave the question open rather than refused, because a refusal
//! has to be grounded in what the owning service said.
//!
//! Nothing here holds a store guard: the question is awaited.

/// The `MediaPipelineSourceType` whose `SourceArn` names a MEETING, and so the one a create
/// resolves there. Source:
/// `smithy_query(query="shape",shape="MediaPipelineSourceType")` — `ChimeSdkMeeting`, the one
/// value the enum declares.
pub const CHIME_SDK_MEETING_SOURCE: &str = "ChimeSdkMeeting";

/// The resource TYPE the ARN of a Chime SDK meeting carries —
/// `arn:<partition>:chime:<region>:<account>:meeting/<MeetingId>`, as the owning member mints
/// it — which is what says that a well-formed Chime ARN names a meeting rather than some other
/// resource of the family.
pub const MEETING_RESOURCE_TYPE: &str = "meeting";

/// The sentence a create naming a source meeting Chime SDK Meetings holds none of is refused
/// with, beside this service's modelled `BadRequestException` (HTTP 400).
///
/// The model states no text for it, so this is RECORDED behaviour: fixed text for the whole
/// class, naming neither the meeting, the ARN nor the identifier the request carried.
pub const REQUESTED_MEETING_NOT_FOUND_MESSAGE: &str = "Requested meeting not found";

/// The `MeetingId` the source ARN `source_arn` names, and the Region that ARN is in.
///
/// `None` for a value this emulator has nothing to ask about: one that is no ARN, one of
/// another vendor than the Chime family's ARN namespace, one naming another resource type of
/// the family, one carrying no identifier under that type, and one whose Region field is no
/// Region label (so no endpoint of the owning service is addressed by it).
#[must_use]
pub fn meeting_named_by(source_arn: &str) -> Option<(&str, &str)> {
    let namespace = ::service_common::chime_tags::CHIME_ARN_NAMESPACE;
    let region = ::service_common::arn::region_of(source_arn, namespace)?;
    let meeting_id = ::service_common::arn::resource_id_of_type(source_arn, MEETING_RESOURCE_TYPE)
        .filter(|id| !id.is_empty())?;
    Some((meeting_id, region))
}

/// Whether this emulator's Chime SDK Meetings ANSWERED that it holds no meeting the source
/// `source_type`/`source_arn` names.
///
/// `false` — admit the create — for a source that names no meeting of this emulator at all (the
/// module docs say which values those are), for a source type that names no meeting, and
/// whenever nothing was established about one: a create is refused only on what the owning
/// service said.
///
/// Exactly ONE resolution is made per create, whatever the request carries: the operation
/// declares a single `SourceArn`.
///
/// Call it with NO state guard held — it awaits.
pub async fn absent_source_meeting(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    source_type: &str,
    source_arn: &str,
) -> bool {
    if source_type != CHIME_SDK_MEETING_SOURCE {
        return false;
    }
    let Some((meeting_id, region)) = meeting_named_by(source_arn) else {
        return false;
    };
    ::service_common::chime_sdk_meetings_client::meeting_is_absent(ctx, region, meeting_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the case, the source ARN, and the meeting id and Region it names.
    struct Row {
        case: &'static str,
        source_arn: &'static str,
        named: Option<(&'static str, &'static str)>,
    }

    /// RULE: a source ARN names a meeting of this emulator only when it is a well-formed ARN
    /// of the family's namespace, of the meeting resource type, carrying an identifier under
    /// it and a Region label — and the identifier and the Region are read out of the ARN
    /// itself rather than out of anything the caller said elsewhere.
    ///
    /// The rows span what the rule generalises over: both separators AWS writes a resource
    /// field with, another Region and another partition, another vendor, another resource type
    /// of the same family, a missing identifier, a Region field that is no label, and values
    /// that are no ARN at all.
    #[test]
    fn a_source_arn_names_the_meeting_it_addresses() {
        let rows: &[Row] = &[
            Row {
                case: "a meeting ARN",
                source_arn:
                    "arn:aws:chime:us-west-2:000000000000:meeting/2bd1a3bc-1b1e-4d2a-9d5f-0d0a1b2c3d4e",
                named: Some(("2bd1a3bc-1b1e-4d2a-9d5f-0d0a1b2c3d4e", "us-west-2")),
            },
            Row {
                case: "the colon spelling of the same resource field",
                source_arn: "arn:aws:chime:us-east-1:000000000000:meeting:m-1",
                named: Some(("m-1", "us-east-1")),
            },
            Row {
                case: "another partition",
                source_arn: "arn:aws-us-gov:chime:us-gov-west-1:000000000000:meeting/m-1",
                named: Some(("m-1", "us-gov-west-1")),
            },
            Row {
                case: "another vendor's resource",
                source_arn: "arn:aws:kinesisvideo:us-west-2:000000000000:meeting/m-1",
                named: None,
            },
            Row {
                case: "another resource type of the same family",
                source_arn: "arn:aws:chime:us-west-2:000000000000:media-pipeline/m-1",
                named: None,
            },
            Row {
                case: "the meeting type with no identifier under it",
                source_arn: "arn:aws:chime:us-west-2:000000000000:meeting/",
                named: None,
            },
            Row {
                case: "the meeting type alone",
                source_arn: "arn:aws:chime:us-west-2:000000000000:meeting",
                named: None,
            },
            Row {
                case: "a partition-global ARN, whose Region field is empty",
                source_arn: "arn:aws:chime::000000000000:meeting/m-1",
                named: None,
            },
            Row {
                case: "a Region field that is no Region label",
                source_arn: "arn:aws:chime:us-west-2/evil.example.com:000000000000:meeting/m-1",
                named: None,
            },
            Row {
                case: "a value that is no ARN",
                source_arn: "meeting/m-1",
                named: None,
            },
            Row {
                case: "the empty value",
                source_arn: "",
                named: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let actual = meeting_named_by(row.source_arn);
            assert_eq!(
                actual, row.named,
                "case {case:?}: expected {:?}, got {actual:?}",
                row.named
            );
        }
    }
}
