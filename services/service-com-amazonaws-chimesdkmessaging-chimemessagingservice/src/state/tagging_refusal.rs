// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal a tagging call earns for an ARN of THIS service that names no resource
//! it holds, read in both directions.
//!
//! The family's three generic tagging routes (`GET /tags?arn=…`,
//! `POST /tags?operation=tag-resource`, `POST /tags?operation=untag-resource`) are bound by
//! five of the six Chime SDK services, and a tagging request names no service: for the two
//! writes the resource ARN travels in the request BODY. So whichever member a client's
//! request reached serves it, for every member's resource, and that member cannot read a
//! sibling's store. Two readers of this one refusal follow from that:
//!
//! * FORWARDS — the three tagging handlers of this crate, which refuse an ARN of a resource
//!   type this service mints when this store holds nothing under it;
//! * BACKWARDS — this service's own deletes, which PUBLISH that same refusal in the family's
//!   shared ARN-keyed directory ([`::service_common::chime_tags::ChimeTagDirectory::withdraw`])
//!   for the ARN they have just stopped holding, so a sibling serving the next tagging call
//!   named by that ARN answers the owner's refusal instead of reporting a deleted resource as
//!   a live, untagged one.
//!
//! Stating it once is what keeps the two directions from drifting: the refusal a sibling
//! serves for one of this service's deleted ARNs is the refusal this service serves for it,
//! `Code` — the member a client branches on — included.
//!
//! The DECISION that consumes those payloads is stated here too ([`tagging_refusal`]): the
//! two steps a tagging call's `ResourceARN` is judged by, in their order — what THIS store
//! says about an ARN of a resource type this service mints, and then what the shared
//! directory says about an ARN whose OWNING member reports it names none of its live
//! resources — and which error CLASS each verdict belongs to. The three tagging routes of
//! this crate read that one decision, so the same ARN earns the same verdict whichever of
//! them a client happened to call; a copy of the branch per handler is a copy that can gain
//! a class or swap the two steps on its own. What stays in a handler is only the lifting of
//! the chosen payload into the variant its OWN error enum names.

use ::service_common::chime_tags::{Withdrawal, WithdrawnClass};

use super::ComAmazonawsChimesdkmessagingChimemessagingserviceState;
use crate::ops::types::{BadRequestException, ForbiddenException, NotFoundException};

/// The `Code` a tagging call's refusal of an ARN this service holds no resource under
/// carries.
///
/// The three tagging operations of this model declare no 404 shape at all
/// (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`),
/// so the absence is reported through the modelled `BadRequestException` (HTTP 400) and it is
/// this `Code` that tells a client which 400 it is.
pub const ABSENT_TAGGED_RESOURCE_CODE: &str = "NotFound";

/// The `Message` that refusal carries.
///
/// It names no resource KIND because these routes are served by one member for every
/// member's resource, so the kind behind an ARN a tagging call names is not this service's
/// to state; the ARN itself is echoed, which is the only part of the request the refusal is
/// about.
#[must_use]
pub fn absent_tagged_resource_message(resource_arn: &str) -> String {
    format!("resource {resource_arn} does not exist")
}

/// What a delete of `resource_arn` records in the family's shared directory: the class, the
/// `Code` and the wording THIS service answers a tagging call naming that ARN with, now that
/// it holds no resource under it.
///
/// The class is the one its `Code` and sentence belong to — the family's
/// `BadRequestException` — and the member that happens to serve the call maps that class onto
/// the shape its OWN model declares for it, carrying the `Code` and the sentence through
/// unchanged.
#[must_use]
pub fn withdrawal_for(resource_arn: &str) -> Withdrawal {
    Withdrawal::new(
        WithdrawnClass::InvalidRequest,
        ABSENT_TAGGED_RESOURCE_CODE,
        absent_tagged_resource_message(resource_arn),
    )
}

/// How a tagging call that may NOT address the ARN it named is refused: the error CLASS
/// each of the three tagging operations declares a variant for, carrying the payload already
/// worded.
///
/// A class, not a variant of one operation's enum: `ListTagsForResource`, `TagResource` and
/// `UntagResource` each declare their own error enum over the same modelled shapes, so the
/// handler lifts this into its own variant and nothing here needs to know which of the three
/// routes is serving the call.
#[derive(Debug)]
pub enum TaggingAddressRefusal {
    /// `BadRequestException` (HTTP 400): the ARN names no resource the member owning it
    /// holds, so the input is invalid.
    BadRequest(BadRequestException),
    /// `ForbiddenException` (HTTP 403): access to the resource the ARN names is revoked for
    /// good.
    Forbidden(ForbiddenException),
    /// `NotFoundException` (HTTP 404): the owning member answers the absence as a resource
    /// that is not there rather than as a malformed request.
    NotFound(NotFoundException),
}

/// The refusal a tagging call naming `resource_arn` earns, or `None` when the call may be
/// served — the ONE decision the three tagging routes of this crate read.
///
/// Two steps, in this order: whether THIS store still holds a resource under an ARN of a
/// type this service mints
/// ([`ComAmazonawsChimesdkmessagingChimemessagingserviceState::taggable`]), refused with the
/// payloads stated above; and then whether the ARN's OWNING member reports it names none of
/// its live resources
/// ([`::service_common::chime_tags::ChimeTagDirectory::withdrawn_refusal`]), of which only
/// the CLASS is mapped — onto the shape THIS model declares for it — while the `Code` a
/// client branches on and the sentence are the owner's, carried through unchanged.
///
/// The two stores are taken in the order this crate declares ([`super::service_state`] first,
/// [`super::chime_tags`] second) and neither guard outlives the step that reads it, so a
/// handler going on to read or write the directory takes it again rather than holding it
/// across the verdict.
#[must_use]
pub fn tagging_refusal(
    state: &::engine::ServiceState<ComAmazonawsChimesdkmessagingChimemessagingserviceState>,
    directory: &::engine::ServiceState<::service_common::chime_tags::ChimeTagDirectory>,
    resource_arn: &str,
) -> Option<TaggingAddressRefusal> {
    if !state.lock().taggable(resource_arn) {
        // These operations model no 404 shape of their own for an absent resource of THIS
        // service, so it is reported through the modelled `BadRequestException` carrying the
        // `Code` stated above — the same refusal [`withdrawal_for`] publishes for an ARN a
        // delete has just released.
        return Some(TaggingAddressRefusal::BadRequest(BadRequestException {
            code: Some(ABSENT_TAGGED_RESOURCE_CODE.to_string()),
            message: Some(absent_tagged_resource_message(resource_arn)),
        }));
    }
    // An ARN whose OWNING member has stopped holding the resource it named is refused with
    // that member's own refusal: the family's shared tagging routes are served by whichever
    // member the request reached, which cannot read a sibling's store, so the fact that the
    // resource is gone is read from the shared directory its owner recorded it in.
    directory.lock().withdrawn_refusal(resource_arn).map(
        |Withdrawal {
             class,
             code,
             message,
         }| match class {
            WithdrawnClass::InvalidRequest => {
                TaggingAddressRefusal::BadRequest(BadRequestException {
                    code: Some(code),
                    message: Some(message),
                })
            }
            WithdrawnClass::Forbidden => TaggingAddressRefusal::Forbidden(ForbiddenException {
                code: Some(code),
                message: Some(message),
            }),
            WithdrawnClass::NotFound => TaggingAddressRefusal::NotFound(NotFoundException {
                code: Some(code),
                message: Some(message),
            }),
        },
    )
}
