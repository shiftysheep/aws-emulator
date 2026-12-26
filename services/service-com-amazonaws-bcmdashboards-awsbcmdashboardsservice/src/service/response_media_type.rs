// SPDX-License-Identifier: CC0-1.0

//! The media types this service's responses announce, and which layer announces which.
//!
//! # What the wire shows
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! which implies `application/x-amz-json-1.0`, and that is the value the framework's renderers
//! stamp — `AwsJson10()` for a serialized body, the service macro's per-protocol pre-dispatch
//! declaration for a framework-rendered one. The recorded wire of this service announces
//! `application/x-amz-json-1.1` on what its FRONT DOOR answers: a dashboard update, a dashboard
//! delete, a resource-policy read, a scheduled-report listing and the 400 a read of a dashboard
//! or of a scheduled report nothing is stored under is refused with all carry it.
//!
//! The operations that REPORT stored dashboards carry the protocol-implied value on SUCCESS
//! instead: the dashboard READ and the dashboard LISTING both have a recorded 200 announcing
//! `application/x-amz-json-1.0`, while the 400 each is refused with about stored state carries
//! the door's own `1.1`. So which value those two answer with is read off the response's own
//! STATUS, and every other operation of the door announces `1.1` on success and error alike.
//!
//! A refusal reporting the REQUEST as invalid is answered by the request validator in FRONT of
//! that door and keeps the media type the protocol trait implies, as do the responses rendered
//! before this service is asked anything: an unroutable request, a transport-level failure and
//! the authentication refusal. So does everything the resource-TAGGING tier answers: its
//! recorded not-found carries the protocol-implied value, and tagging is a plane of its own on
//! this API — which is why that tier is served by the generated table untouched
//! (`crate::service`).
//!
//! So this service is the two-announcer case of the shared rule
//! ([`service_common::response_media_type`]): [`RESPONSE_MEDIA_TYPE`] is its pair, applied
//! through `Service::override_operation` to the responses the front door produced — which the
//! shared predicate
//! [`not_an_input_validation_refusal`](service_common::response_media_type::not_an_input_validation_refusal)
//! names, so two services on that wire cannot disagree about which announcer answered.
//! `tests/all/response_media_type.rs` pins both values across the layers that answer, and
//! `tests/all/shared_media_type_rule.rs` pins them across the media type the REQUEST
//! announced.
//!
//! The REQUEST side is untouched by it: the media type a caller sends is never re-read,
//! requests route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and the awsJson
//! `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent under either
//! one reads byte for byte.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use service_common::response_media_type::{
    not_an_input_validation_refusal, ResponseMediaType, AWS_JSON_1_0, AWS_JSON_1_1,
};

/// The media type this service's protocol trait implies, which every response but the front
/// door's carries: the request validator's refusal, the resource-tagging tier's answers, an
/// unroutable request, a transport-level failure and the authentication refusal. Taken from
/// the tree's single statement of that value ([`service_common::response_media_type`]).
pub const PROTOCOL_MEDIA_TYPE: &str = AWS_JSON_1_0;

/// The media type this service's FRONT DOOR announces on what it answers — every success and
/// every error a handler raises about stored state.
pub const ANNOUNCED_MEDIA_TYPE: &str = AWS_JSON_1_1;

/// The pair the front door's responses are re-announced across: the media type the model's
/// protocol trait implies, and the one that door's recorded answers carry. Named once, so the
/// seam that re-announces and the suites that pin it read the same two values.
pub const RESPONSE_MEDIA_TYPE: ResponseMediaType =
    ResponseMediaType::new(PROTOCOL_MEDIA_TYPE, ANNOUNCED_MEDIA_TYPE);

/// Which responses of an operation that REPORTS STORED DASHBOARDS the front door's own media
/// type reaches: the errors it raises about stored state, and nothing it answers successfully.
///
/// The recorded wire of the dashboard read and of the dashboard listing carries the
/// protocol-implied value on a 200 and the door's own value on the 400 each is refused with
/// about stored state, so the status is what tells the two announcers apart there. A refusal
/// reporting the REQUEST as invalid is the validator's on every operation alike
/// ([`not_an_input_validation_refusal`]), so it keeps the protocol-implied value here too.
#[must_use]
pub fn an_error_a_dashboard_read_raised(resp: &RtResponse) -> bool {
    !resp.status().is_success() && not_an_input_validation_refusal(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the two values are the two awsJson media types — the protocol trait's own on what
    /// the framework renders, and the `1.1` one on what this service's front door answers.
    #[test]
    fn the_pair_is_the_protocols_value_re_announced_as_the_front_doors() {
        assert_eq!(
            RESPONSE_MEDIA_TYPE.implied(),
            "application/x-amz-json-1.0",
            "case \"the implied media type\": expected the awsJson1_0 media type, got {}",
            RESPONSE_MEDIA_TYPE.implied()
        );
        assert_eq!(
            RESPONSE_MEDIA_TYPE.announced(),
            "application/x-amz-json-1.1",
            "case \"the announced media type\": expected the awsJson1_1 media type, got {}",
            RESPONSE_MEDIA_TYPE.announced()
        );
    }
}
