// SPDX-License-Identifier: CC0-1.0

//! The FORM the `x-amzn-errortype` header names a REFUSED INPUT's error shape in.
//!
//! `restJson1` carries a failure's error shape in that header, and the value this control
//! plane's wire carries there for a refused input is not the bare shape name: it is the name, a
//! `:`, and then the LOCATOR of the namespace that declares the shape, under the service
//! stack's locator root —
//!
//! ```text
//! x-amzn-errortype: ValidationException:http://internal.amazon.com/coral/com.amazonaws.vpclattice/
//! ```
//!
//! The locator is not part of the shape's NAME — every SDK resolves the shape from the text
//! before the separator — but it is what the wire carries, and a client that reads or validates
//! the whole header value sees it: one that splits the qualified name resolves the modelled
//! `ValidationException` from this service exactly as it does from the real one, where a bare
//! name leaves it resolving an unmodelled error.
//!
//! The form itself is not implemented here: how a locator is built and how a rendered response
//! is completed with one are `service_common::error_type_locator`'s, the shared home for the
//! two places a JSON failure names a shape. The namespace is not written out either — it is
//! DERIVED from this service's own Smithy shape id, which is the namespace that declares
//! `ValidationException` (`smithy_query(query="shape",shape="ValidationException")`), so a
//! model moved to another namespace qualifies its shapes under that one with no edit here.
//! What this module states is which answers carry the qualified value — every
//! `ValidationException`, the 400 the model gives that shape, whichever layer rendered it.
//! Every other shape keeps the name its renderer wrote, because that is where the recorded
//! evidence reaches. [`super::served_error_shape`] is where this form is put on the answers this
//! service writes — both the ones its operations produce and the ones its definition renders
//! itself. The wire behaviour they add up to is `tests/all/validation_error_type_form.rs`.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::service_common::error_type_locator::{
    header_shape_named, shape_locator, with_error_type_locator, ERROR_TYPE_HEADER,
};

/// The HTTP status the model gives `ValidationException` (`@httpError(400)`), which is the
/// status the qualified form is carried on.
const VALIDATION_STATUS: u16 = 400;

/// The locator every `ValidationException` of this service is qualified with: the namespace
/// that declares the shape, read off the service's own Smithy shape id
/// (`service_shape_id`) rather than written out. Built once per service rather than per
/// response, since nothing about it is per request.
#[must_use]
pub fn validation_error_type_locator(service_shape_id: &str) -> String {
    shape_locator(service_shape_id)
}

/// `resp` with a refused input's error shape named in the qualified form
/// ([`with_error_type_locator`]).
///
/// Everything else is returned exactly as its renderer wrote it — a success, a failure of
/// another status, and a failure naming another shape — so only the one header value this rule
/// owns moves. IDEMPOTENT, because the shape is read back out of whatever the header carries,
/// so two layers applying this cannot report two locators for one answer.
#[must_use]
pub fn with_qualified_validation_error_type(resp: RtResponse, locator: &str) -> RtResponse {
    if resp.status().as_u16() != VALIDATION_STATUS {
        return resp;
    }
    let refused_input = resp
        .headers()
        .get(ERROR_TYPE_HEADER)
        .is_some_and(|named| header_shape_named(named) == super::VALIDATION_EXCEPTION);
    if !refused_input {
        return resp;
    }
    with_error_type_locator(resp, locator)
}

#[cfg(test)]
mod tests {
    //! The form, over responses built by hand. The wire behaviour it adds up to is
    //! `tests/all/validation_error_type_form.rs`.

    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// The value the header is expected to carry once a refused input is qualified, under this
    /// model's own namespace.
    const QUALIFIED: &str =
        "ValidationException:http://internal.amazon.com/coral/com.amazonaws.vpclattice/";

    /// This service's Smithy shape id, the namespace the locator is derived from.
    const SHAPE_ID: &str = "com.amazonaws.vpclattice#MercuryControlPlane";

    /// A response of `status` whose header carries `named`, or none at all for `None`.
    fn answered(status: u16, named: Option<&str>) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("the test status is a valid constant"),
            SdkBody::from(r#"{"message":"no"}"#),
        );
        if let Some(named) = named {
            resp.headers_mut()
                .insert(ERROR_TYPE_HEADER, named.to_string());
        }
        resp
    }

    /// The header value an answer carries, or `""` when it carries none.
    fn error_type(resp: &RtResponse) -> &str {
        resp.headers().get(ERROR_TYPE_HEADER).unwrap_or_default()
    }

    /// RULE: a refused input names its shape in the qualified form, whichever form the
    /// renderer wrote it in. The rows differ along what the renderer wrote: the bare name, the
    /// name under this model's namespace, and the qualified value itself (which must come back
    /// unchanged rather than doubled).
    #[test]
    fn a_refused_input_names_its_shape_in_the_qualified_form() {
        let locator = validation_error_type_locator(SHAPE_ID);
        for (case, written) in [
            ("the bare shape name", "ValidationException"),
            (
                "the name under the model's namespace",
                "com.amazonaws.vpclattice#ValidationException",
            ),
            ("the qualified value itself", QUALIFIED),
        ] {
            let served =
                with_qualified_validation_error_type(answered(400, Some(written)), &locator);
            assert_eq!(
                error_type(&served),
                QUALIFIED,
                "case {case:?}: expected the qualified form, got {:?}",
                error_type(&served)
            );
        }
    }

    /// An answer this form does not own keeps the header its renderer wrote: a success, a
    /// failure of another status, a failure naming another shape, and one naming none at all.
    #[test]
    fn an_answer_this_form_does_not_own_keeps_the_header_its_renderer_wrote() {
        let locator = validation_error_type_locator(SHAPE_ID);
        for (case, status, written) in [
            ("a created resource", 201, None),
            ("a not-found", 404, Some("ResourceNotFoundException")),
            ("a conflict", 409, Some("ConflictException")),
            (
                "a 400 naming another shape",
                400,
                Some("SerializationException"),
            ),
            ("a 400 naming no shape at all", 400, None),
        ] {
            let served = with_qualified_validation_error_type(answered(status, written), &locator);
            assert_eq!(
                error_type(&served),
                written.unwrap_or_default(),
                "case {case:?}: expected the header untouched, got {:?}",
                error_type(&served)
            );
        }
    }
}
