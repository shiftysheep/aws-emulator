// SPDX-License-Identifier: CC0-1.0

//! The layer that READS a request's JSON body, in front of every modelled operation of this
//! service.
//!
//! A member of an operation's input that targets an ENUMERATED type admits exactly the values
//! that type declares, so a body carrying any other value is not a body that can be read into
//! the operation's input at all. Such a request is refused where the body is read — ahead of
//! the member-level validation the handlers' own refusals come from — with HTTP 400, the error
//! code [`INVALID_REQUEST_EXCEPTION`] and the wholly fixed sentence [`INVALID_REQUEST_BODY`],
//! which names no member, no value and no accepted set. That code is NOT a shape of this
//! service's model, which is exactly what it says: the refusal is the frontend's and not the
//! modelled operation's, so it is worded through the framework's refusal channel rather than
//! through an operation's error enum.
//!
//! That is a different ANSWER from the framework's own report of a member constraint — a
//! different error code, which is what a client branches on, and a sentence that states
//! nothing of the request where the report states the member path, the submitted value and
//! the accepted set. Nothing is acted on either way: the refusal happens before any handler
//! runs.
//!
//! Which values this covers follows the model rather than any one operation: every member of
//! this service's inputs whose target is an enumerated type is carried in the request BODY —
//! `GetAttachment$UrlContentDisposition` (`ContentDisposition`), `GetTranscript$ScanDirection`
//! (`ScanDirection`) and `GetTranscript$SortOrder` (`SortKey`), and the elements of
//! `CreateParticipantConnection$Type` (`ConnectionType`) — and the door reads each violated
//! member's HTTP binding off the serving operation's own input schema, so a value bound to the
//! URI (`DescribeView`'s `{ViewToken}` path segment) is never answered here.
//!
//! The rule the layer applies and the answer it renders are the shared ones
//! ([`::service_common::front_door`]); this module holds only this service's half — which
//! operations are served behind it, and the words it answers a body it could not read with.

use ::service_common::front_door::FrontDoorTable;
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{OperationRoutingTable, Refused, Violation, ViolationKind};
use ::std::sync::Arc;

/// The error code a request body this service could not read is refused with. It is not a
/// shape of this service's model: the refusal comes from the frontend that reads the body,
/// ahead of the modelled operation, so it names no modelled error.
pub const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// What the service answers such a request: entirely fixed text, with nothing of the
/// request interpolated — no member, no value, no accepted set.
pub const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// Every modelled operation of this service, each served behind the body-reading layer and
/// keyed by its own modelled name (which [`FrontDoorTable`] reads off the operation), so the
/// rule is applied by ONE code path rather than once per operation.
///
/// Every operation is here, including the ones whose input binds no enumerated member at all:
/// such an operation simply never raises a violation this door answers, which the door decides
/// from that operation's own input schema rather than from a list kept here.
pub fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut door = FrontDoorTable::worded(unreadable_body);
    door.serve(
        crate::ops::cancel_participant_authentication::CancelParticipantAuthentication::new(
            Arc::clone(engine),
        ),
    )
    .serve(crate::ops::complete_attachment_upload::CompleteAttachmentUpload::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::create_participant_connection::CreateParticipantConnection::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::describe_view::DescribeView::new(Arc::clone(engine)))
    .serve(crate::ops::disconnect_participant::DisconnectParticipant::new(Arc::clone(engine)))
    .serve(crate::ops::get_attachment::GetAttachment::new(Arc::clone(engine)))
    .serve(crate::ops::get_authentication_url::GetAuthenticationUrl::new(Arc::clone(engine)))
    .serve(crate::ops::get_transcript::GetTranscript::new(Arc::clone(engine)))
    .serve(crate::ops::send_event::SendEvent::new(Arc::clone(engine)))
    .serve(crate::ops::send_message::SendMessage::new(Arc::clone(engine)))
    .serve(crate::ops::start_attachment_upload::StartAttachmentUpload::new(Arc::clone(engine)));
    door.finish()
}

/// How this service words a request BODY it could not read: [`INVALID_REQUEST_EXCEPTION`] with
/// the fixed sentence [`INVALID_REQUEST_BODY`], for a body carrying a value outside an
/// enumerated member's declared value set, and `None` — leaving the refusal to the layers
/// behind the door — for every other class.
///
/// ANY such value answers, rather than only a refusal made up of them alone: a value the
/// enumerated type does not declare is not a value the input shape can hold, so reading the
/// body stops there and whatever else it carried was never validated at all. Every other class
/// is a value the body DID carry — a string past a bound, an absent required member, an empty
/// list — which this service reports through its modelled validation error instead, so a
/// refusal carrying none of these is declined whole.
fn unreadable_body(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    refused
        .iter()
        .any(|(violation, _)| matches!(violation.kind, ViolationKind::EnumValue(_)))
        .then(|| Refused {
            code: INVALID_REQUEST_EXCEPTION.to_string(),
            message: INVALID_REQUEST_BODY.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `path`, of `kind`, with a value echoed as the framework echoes a short
    /// one.
    fn refused(path: &str, kind: ViolationKind) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some("DOWNLOAD".to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered("DOWNLOAD".to_string()),
        )
    }

    /// The value set `ContentDisposition` declares, as the model states it
    /// (`smithy_query(query="shape",shape="ContentDisposition")` -> [INLINE, ATTACHMENT]).
    fn disposition_values() -> ViolationKind {
        ViolationKind::EnumValue(vec!["INLINE".to_string(), "ATTACHMENT".to_string()])
    }

    /// One row of the table below: the case, the violations one request broke, and whether this
    /// door answers it.
    type Row = (&'static str, Vec<(Violation, SubmittedEcho)>, bool);

    #[test]
    fn only_a_value_outside_an_enumerated_set_is_answered_as_an_unreadable_body() {
        // The rows span this service's four enumerated body members, a value outside one of
        // them beside another member's violation, and the classes this door leaves to the
        // layers behind it.
        let cases: Vec<Row> = vec![
            (
                "a disposition outside ContentDisposition",
                vec![refused("urlContentDisposition", disposition_values())],
                true,
            ),
            (
                "a scan direction outside ScanDirection",
                vec![refused(
                    "scanDirection",
                    ViolationKind::EnumValue(vec![
                        "FORWARD".to_string(),
                        "BACKWARD".to_string(),
                    ]),
                )],
                true,
            ),
            (
                "a sort order outside SortKey",
                vec![refused(
                    "sortOrder",
                    ViolationKind::EnumValue(vec![
                        "DESCENDING".to_string(),
                        "ASCENDING".to_string(),
                    ]),
                )],
                true,
            ),
            (
                "a connection type outside ConnectionType",
                vec![refused(
                    "type.1.member",
                    ViolationKind::EnumValue(vec!["WEBSOCKET".to_string()]),
                )],
                true,
            ),
            (
                "a value outside the set beside another member's violation, which the body \
                 reader never reached",
                vec![
                    refused("urlContentDisposition", disposition_values()),
                    refused("attachmentId", ViolationKind::MinLength(1)),
                ],
                true,
            ),
            (
                "a client token past its maximum, a value the body carried",
                vec![refused("clientToken", ViolationKind::MaxLength(500))],
                false,
            ),
            (
                "an empty connection type list",
                vec![refused("type", ViolationKind::MinLength(1))],
                false,
            ),
            (
                "an absent required member",
                vec![refused(
                    "attachmentId",
                    ViolationKind::MissingRequiredMember,
                )],
                false,
            ),
            (
                "an expiry past its range",
                vec![refused(
                    "urlExpiryInSeconds",
                    ViolationKind::MaxValue("300".to_string()),
                )],
                false,
            ),
            ("no violations", Vec::new(), false),
        ];
        for (case, violations, expected) in cases {
            let answered = unreadable_body(&violations);
            assert_eq!(
                answered.is_some(),
                expected,
                "case {case:?}: expected this door to answer the refusal: {expected}, got \
                 {answered:?}"
            );
            if let Some(answer) = answered {
                assert_eq!(
                    (answer.code.as_str(), answer.message.as_str()),
                    (INVALID_REQUEST_EXCEPTION, INVALID_REQUEST_BODY),
                    "case {case:?}: expected the body refusal's own code and sentence"
                );
            }
        }
    }

    #[test]
    fn the_sentence_carries_nothing_of_the_request() {
        // What the framework's own report of the member constraint would state: the member
        // path as the boundary spells it, the rejected value, and the accepted set.
        for fragment in [
            "urlContentDisposition",
            "DOWNLOAD",
            "INLINE",
            "ATTACHMENT",
            "validation error",
            "enum value set",
        ] {
            assert!(
                !INVALID_REQUEST_BODY.contains(fragment),
                "case {fragment:?}: the sentence must not carry it, got \
                 {INVALID_REQUEST_BODY:?}"
            );
        }
    }
}
