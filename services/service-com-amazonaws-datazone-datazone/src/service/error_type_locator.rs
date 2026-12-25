// SPDX-License-Identifier: CC0-1.0

//! WHICH error class a failure of this service's resource-TAGGING plane names in the
//! `x-amzn-errortype` response header, and in which FORM.
//!
//! # The rule
//!
//! The three operations this model binds on `/tags/{resourceArn}` — `TagResource`,
//! `UntagResource` and `ListTagsForResource`, whose only identifier is that ARN
//! (`smithy_query(query="operation",
//! operation="TagResource,UntagResource,ListTagsForResource")`) — are answered by the shared
//! resource-tagging layer in front of a service rather than by the code that owns this
//! model's own errors. So a refusal that layer decides for itself carries ITS OWN error
//! class, which no model declares:
//!
//! * an ARN it read and resolved to no resource — the layer's not-found class, at the
//!   not-found status ([`unresolved_resource`]);
//! * a request it refuses outright, before or instead of resolving anything: a `resourceArn`
//!   it cannot read as an ARN ([`unreadable_resource_arn`]) and a tag key carrying the prefix
//!   AWS reserves for system tags ([`reserved_tag_key`]) — the layer's bad-request class, at
//!   the client-error status.
//!
//! Nothing in such a request says which resource CLASS was meant, which is why the layer
//! answers under a class of its own and states a sentence that names no resource: a reader of
//! this service addressed by a typed identifier answers this model's own
//! `ResourceNotFoundException`, which does say what it looked for, and keeps it.
//!
//! The class travels as the BARE class name — what the framework's `restJson1` renderer
//! writes from the error channel's own `shape_name`, and what a client resolves the error
//! from: no namespace in front of it and no locator of a declaring namespace behind it. This
//! module therefore writes no header; it chooses the CHANNEL the plane's handlers answer on,
//! and the renderer names it.
//!
//! # What this module does not decide
//!
//! * The classes themselves, their statuses and their default sentences, which are
//!   [`::service_common::tagging_refusal`]'s — one layer in front of many services must not
//!   drift in class, status or wording between them. The sentence this service's plane words
//!   a class with, where it words one itself, is [`crate::state::tagging`]'s.
//! * Every other failure of this service: a domain-scoped read or write names its own
//!   modelled shape, exactly as before. This rule reaches the ARN-addressed plane alone.
//! * The per-resource tag CEILING (`crate::state::MAX_TAGS_PER_RESOURCE`), which is a claim
//!   about the tag set a resource would hold rather than one the layer decides from the
//!   request, so it keeps the modelled `ValidationException` its operation declares.

use ::service_common::tagging_refusal::{TaggingRefusal, TAG_BAD_REQUEST};

/// The refusal of a `resourceArn` the tagging layer cannot read as an ARN at all, answered
/// before any resource is looked up — there is nothing to look up.
pub(crate) fn unreadable_resource_arn() -> TaggingRefusal {
    TaggingRefusal::malformed_resource_arn()
}

/// The refusal of a `resourceArn` the layer read as an ARN and resolved to no resource of
/// this service.
pub(crate) fn unresolved_resource() -> TaggingRefusal {
    TaggingRefusal::not_found()
}

/// The refusal of a tag key carrying the prefix AWS reserves for system tags, in this
/// service's own words ([`crate::state::RESERVED_TAG_KEY_MESSAGE`]): the layer's bad-request
/// class, because it is a refusal of the REQUEST the layer decides from the keys it was
/// handed, whichever resource the call addressed and whether or not that resource exists.
pub(crate) fn reserved_tag_key() -> TaggingRefusal {
    TaggingRefusal::worded(&TAG_BAD_REQUEST, crate::state::RESERVED_TAG_KEY_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::tagging_refusal::{
        TAG_BAD_REQUEST_ERROR_CODE, TAG_BAD_REQUEST_MESSAGE, TAG_BAD_REQUEST_STATUS,
        TAG_NOT_FOUND_ERROR_CODE, TAG_NOT_FOUND_MESSAGE, TAG_NOT_FOUND_STATUS,
    };

    /// Every condition of the plane earns one of the layer's two classes, with that class's
    /// own code and status — never a shape of this model. The rows differ along the
    /// condition and so along which class it earns.
    #[test]
    fn each_condition_of_the_plane_earns_the_layers_own_class() {
        let rows: Vec<(&str, TaggingRefusal, &str, u16)> = vec![
            (
                "a resourceArn the layer cannot read as an ARN",
                unreadable_resource_arn(),
                TAG_BAD_REQUEST_ERROR_CODE,
                TAG_BAD_REQUEST_STATUS,
            ),
            (
                "a tag key carrying the reserved prefix",
                reserved_tag_key(),
                TAG_BAD_REQUEST_ERROR_CODE,
                TAG_BAD_REQUEST_STATUS,
            ),
            (
                "an ARN resolving to no resource",
                unresolved_resource(),
                TAG_NOT_FOUND_ERROR_CODE,
                TAG_NOT_FOUND_STATUS,
            ),
        ];

        for (case, refusal, code, status) in rows {
            assert_eq!(
                refusal.error_code(),
                code,
                "case {case:?}: expected the layer's class {code:?}, got {:?}",
                refusal.error_code()
            );
            assert_eq!(
                refusal.http_status(),
                status,
                "case {case:?}: expected status {status}, got {}",
                refusal.http_status()
            );
            // A shape of this model is never what the plane names: the layer's classes are
            // declared in no model at all.
            assert!(
                !matches!(
                    refusal.error_code(),
                    "ResourceNotFoundException" | "ValidationException"
                ),
                "case {case:?}: expected a class no operation of this model declares, got {:?}",
                refusal.error_code()
            );
        }
    }

    /// The sentence each refusal carries: the layer's own where this service words none, and
    /// this service's fixed text where it does. Read off the rendered body rather than from
    /// the constant the constructor was handed.
    #[test]
    fn each_refusal_carries_the_fixed_sentence_of_its_condition() {
        for (case, refusal, sentence) in [
            (
                "a resourceArn the layer cannot read as an ARN",
                unreadable_resource_arn(),
                TAG_BAD_REQUEST_MESSAGE,
            ),
            (
                "an ARN resolving to no resource",
                unresolved_resource(),
                TAG_NOT_FOUND_MESSAGE,
            ),
            (
                "a tag key carrying the reserved prefix",
                reserved_tag_key(),
                crate::state::RESERVED_TAG_KEY_MESSAGE,
            ),
        ] {
            let rendered = format!("{refusal}");
            assert!(
                rendered.ends_with(sentence),
                "case {case:?}: expected the sentence {sentence:?}, got {rendered:?}"
            );
        }
    }
}
