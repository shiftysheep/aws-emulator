// SPDX-License-Identifier: CC0-1.0

//! WHETHER a tagging call may address the `ResourceARN` it named, and with which refusal
//! when it may not — decided here ONCE for the three generic tagging operations.
//!
//! The verdict is two steps, in this order: what THIS service's own store says about an ARN
//! naming one of its meetings
//! ([`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::tagging_refusal`]), and then
//! what the family's shared directory says about an ARN whose OWNING member reports it names
//! none of its live resources
//! ([`::service_common::chime_tags::ChimeTagDirectory::withdrawn_refusal`]). Both
//! steps answer a class of refusal rather than a shape, because each of `TagResource`,
//! `UntagResource` and `ListTagsForResource` declares its own error enum; this module
//! resolves the class AND the payload, and the handler only lifts that payload into the
//! variant its own model names.
//!
//! One decision for the three routes is the point: the same ARN has to earn the same verdict
//! whichever of them a client happened to call, and a copy of the branch per handler is a
//! copy that can gain a case or swap the two steps on its own. The payloads these refusals
//! carry are already stated once in [`super`]; the ORDER they are chosen in is stated here.

use super::*;

/// How a tagging call that may NOT address the ARN it named is refused: the error CLASS
/// every one of the three tagging operations declares a variant for, carrying the payload
/// already worded.
///
/// A class, not a shape of one operation's enum: the three operations declare three enums
/// over the same modelled shapes, so the handler maps this onto its own variant and nothing
/// here needs to know which route is serving the call.
#[derive(Debug)]
pub enum TaggingAddressRefusal {
    /// `BadRequestException` (HTTP 400): the ARN carries an identifier no resource is held
    /// under, so the input is invalid.
    BadRequest(BadRequestException),
    /// `ForbiddenException` (HTTP 403): access to the resource the ARN names is revoked for
    /// good.
    Forbidden(ForbiddenException),
    /// `ResourceNotFoundException` (HTTP 404): the ARN names no resource this service could
    /// resolve at all.
    ResourceNotFound(ResourceNotFoundException),
}

/// This service's meeting store and the family's shared tag directory, LOCKED TOGETHER
/// in the order [`chime_tags`] declares — the store first, the directory second.
///
/// A call that spans the two stores spans ONE fact about one resource: that a meeting
/// exists and carries these tags, or that it is gone and its ARN addresses nothing. The
/// two halves of such a fact are published and read while BOTH guards are held, because a
/// caller landing between them observes a resource in neither state — a meeting already
/// removed from this store whose tags are still in the shared directory with no withdrawal
/// recorded, which is exactly the "deleted resource reported as a live one" that
/// withdrawal record exists to rule out, or tags written under an ARN whose meeting was
/// deleted meanwhile, which no later delete withdraws.
///
/// Stating the order in ONE place is what keeps every one of those calls taking the two
/// guards the same way round, so the order cannot invert and no pair of them can deadlock.
pub fn lock_store_and_tag_directory<'stores>(
    state: &'stores ::engine::ServiceState<
        ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState,
    >,
    directory: &'stores ::engine::ServiceState<::service_common::chime_tags::ChimeTagDirectory>,
) -> (
    ::std::sync::MutexGuard<'stores, ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState>,
    ::std::sync::MutexGuard<'stores, ::service_common::chime_tags::ChimeTagDirectory>,
) {
    let store = state.lock();
    let tags = directory.lock();
    (store, tags)
}

/// What THIS service publishes in the family's shared directory about an ARN of its own
/// resource type that names none of the meetings it holds: the refusal it serves for a
/// tagging call naming such an ARN.
///
/// ONE value for the two halves of that publication, because it answers one question — this
/// service holds no meeting under this ARN — however the ARN came to name none: a create
/// publishes it beside the live ARNs of the meeting type
/// ([`::service_common::chime_tags::ChimeTagDirectory::publish_live_resource`]), so an ARN of
/// the type that was NEVER minted earns it, and a delete records it for the ARN it has just
/// stopped holding
/// ([`::service_common::chime_tags::ChimeTagDirectory::withdraw`]).
///
/// The class, the `Code` and the sentence are the ones [`invalid_meeting_id`] carries — the
/// own-store arm of [`tagging_address_refusal`] for exactly that ARN — so what a sibling
/// serves off the published record is what this service serves out of its own store, the
/// `Code` a client branches on included.
///
/// The ARN the refusal is worded for is the parameter the family's directory words every
/// published refusal by
/// ([`::service_common::chime_tags::AbsentResourceRefusal`]); this service's sentence is fixed
/// text naming no value of the request, so it answers the same refusal for every ARN of its
/// type that names no meeting.
#[must_use]
pub fn absent_meeting_refusal(_resource_arn: &str) -> ::service_common::chime_tags::Withdrawal {
    ::service_common::chime_tags::Withdrawal::new(
        ::service_common::chime_tags::WithdrawnClass::InvalidRequest,
        BAD_REQUEST_CODE,
        INVALID_MEETING_ID_MESSAGE,
    )
}

/// The refusal a tagging call naming `resource_arn` earns, or `None` when the call may be
/// served.
///
/// `store` is this service's own state and `directory` the family's shared ARN-keyed tag
/// directory, BOTH already locked by the caller ([`lock_store_and_tag_directory`]) and held
/// across the directory read or write this verdict admits: the verdict and the access it
/// permits are one call's view of one resource, so a delete must not land between them.
/// Read by `TagResource`, `UntagResource` and `ListTagsForResource`, so one ARN gets one
/// verdict whichever of them read it.
#[must_use]
pub fn tagging_address_refusal(
    store: &ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState,
    directory: &::service_common::chime_tags::ChimeTagDirectory,
    resource_arn: &str,
) -> Option<TaggingAddressRefusal> {
    // A meeting's tags live exactly as long as the meeting, so an ARN of this service whose
    // meeting the store does not hold carries an id that is not one of this service's; a
    // value that names no resource of this family at all resolves to nothing.
    if let Some(refusal) = store.tagging_refusal(resource_arn) {
        return Some(match refusal {
            TaggingRefusal::InvalidMeetingId => {
                TaggingAddressRefusal::BadRequest(invalid_meeting_id())
            }
            TaggingRefusal::UnresolvedResource => {
                TaggingAddressRefusal::ResourceNotFound(tagged_resource_not_found(resource_arn))
            }
        });
    }
    // An ARN whose OWNING member says it names none of its live resources — one it deleted,
    // or one of a resource type it publishes that it never held — is refused with that
    // owner's refusal, read from the shared directory because this store cannot see a
    // sibling's resources. Only the CLASS is
    // mapped, onto the shape THIS model declares for it; the `Code` a client branches on and
    // the sentence are the owner's, carried through unchanged.
    directory.withdrawn_refusal(resource_arn).map(
        |::service_common::chime_tags::Withdrawal {
             class,
             code,
             message,
         }| match class {
            ::service_common::chime_tags::WithdrawnClass::InvalidRequest => {
                TaggingAddressRefusal::BadRequest(bad_request_with_code(code, message))
            }
            ::service_common::chime_tags::WithdrawnClass::Forbidden => {
                TaggingAddressRefusal::Forbidden(forbidden_with_code(code, message))
            }
            ::service_common::chime_tags::WithdrawnClass::NotFound => {
                TaggingAddressRefusal::ResourceNotFound(tagged_resource_not_found_with_code(
                    code,
                    message,
                    resource_arn,
                ))
            }
        },
    )
}
