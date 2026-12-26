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
//! The same refusal is what this service publishes for the resource KINDS it MINTS
//! ([`publish_owned_resource_kinds`], stated as the service is mounted) beside the ARNs of
//! those kinds it HOLDS ([`publish_live_resource`], what each of its creates records): a
//! sibling serving a tagging call cannot read this store, so without the publication it takes
//! every ARN of one of this service's kinds at its word and reports a resource nothing here
//! ever held as a live, untagged one. The withdrawal a delete records is the counterpart,
//! releasing the ARN from that published set.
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
//!
//! Every verdict is reported through a shape the SERVING operation's own error list declares
//! (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`):
//! the three tagging operations of this model declare `BadRequestException` (400) and
//! `ForbiddenException` (403) and no 404 shape at all, so an absence — whether this store's
//! own or one an owning member published — is reported through the `BadRequestException`
//! those operations do declare, with the owner's `Code` and sentence carried through
//! unchanged.

use ::service_common::chime_tags::{Withdrawal, WithdrawnClass};

use super::ComAmazonawsChimesdkmessagingChimemessagingserviceState;
use crate::ops::types::{BadRequestException, ForbiddenException};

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

/// The resource KINDS this service MINTS, as the family's shared directory keys a publication
/// by: the resource TYPE every ARN of this service carries, with the SEGMENT its resource hangs
/// off its app instance under and no part of any id.
///
/// Built from the crate's own statement of that space ([`super::names_messaging_resource`] admits
/// exactly these two segments under that type), so a kind published here is the kind the
/// directory reads back off an ARN this service minted rather than a second spelling of it. A
/// kind belongs to ONE member: the app instance these hang off, and its user and bot children,
/// are the Chime SDK Identity member's to publish.
#[must_use]
pub fn owned_resource_kinds() -> [String; 2] {
    [
        format!(
            "{}/{}",
            super::APP_INSTANCE_RESOURCE_TYPE,
            super::CHANNEL_SEGMENT
        ),
        format!(
            "{}/{}",
            super::APP_INSTANCE_RESOURCE_TYPE,
            super::CHANNEL_FLOW_SEGMENT
        ),
    ]
}

/// State, in the family's shared directory, the resource kinds this service OWNS, each with the
/// refusal above — what the service does as it is MOUNTED.
///
/// Which kinds a member mints is a fact about the member and not about what a caller has done
/// with it, so it is stated before any create: a publication made only by a create speaks for an
/// absent ARN of its kind only once some OTHER resource of that kind exists, which would leave a
/// client that created nothing with a never-created channel reported back by a serving sibling as
/// a live, untagged resource.
pub fn publish_owned_resource_kinds(
    directory: &::engine::ServiceState<::service_common::chime_tags::ChimeTagDirectory>,
) {
    let mut directory = directory.lock();
    for kind in owned_resource_kinds() {
        directory.publish_resource_kind(&kind, withdrawal_for);
    }
}

/// Publish `resource_arn` as a LIVE resource of its kind — what each of this service's creates
/// records once the resource is in this store, so a tagging call naming it is SERVED rather than
/// answered from the refusal its kind publishes.
///
/// The counterpart of the withdrawal a delete records ([`withdrawal_for`]), and the readmission a
/// create owes an ARN an earlier delete withdrew: a channel's id is the caller's to choose, so
/// this service hands the same ARN out again after a delete and a re-create, and the resource it
/// names then exists.
///
/// Takes the directory already locked, because a create writes its tags under the same guard:
/// the publication and the tags state one fact about one resource.
pub fn publish_live_resource(
    directory: &mut ::service_common::chime_tags::ChimeTagDirectory,
    resource_arn: &str,
) {
    directory.publish_live_resource(resource_arn, withdrawal_for);
}

/// How a tagging call that may NOT address the ARN it named is refused: the error CLASS
/// each of the three tagging operations declares a variant for, carrying the payload already
/// worded.
///
/// A class, not a variant of one operation's enum: `ListTagsForResource`, `TagResource` and
/// `UntagResource` each declare their own error enum over the same modelled shapes, so the
/// handler lifts this into its own variant and nothing here needs to know which of the three
/// routes is serving the call.
///
/// Two classes because the three tagging operations of this model declare two client-error
/// shapes between them and no 404 shape of any name
/// (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`):
/// a refusal has to be reported through a shape the serving operation itself declares, so
/// there is no third variant for a verdict these routes cannot answer.
#[derive(Debug)]
pub enum TaggingAddressRefusal {
    /// `BadRequestException` (HTTP 400): the ARN names no resource the member owning it
    /// holds, so the input is invalid. The one absence shape these operations declare, so
    /// every absence is reported through it — this store's own and an owning member's
    /// alike.
    BadRequest(BadRequestException),
    /// `ForbiddenException` (HTTP 403): access to the resource the ARN names is revoked for
    /// good.
    Forbidden(ForbiddenException),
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
/// the CLASS is mapped — onto the shape the SERVING operation declares for it — while the
/// `Code` a client branches on and the sentence are the owner's, carried through unchanged.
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
            // Both classes an owner states an ABSENCE in are reported through the one
            // absence shape these three operations declare: the owner that answers the
            // absence in the not-found status of its OWN model says nothing about the shapes
            // this one declares, and these operations declare no 404 shape, so the status
            // that travels is the one of the shape serving the call. Only the shape is this
            // service's; the `Code` a client branches on and the sentence stay the owner's.
            WithdrawnClass::InvalidRequest | WithdrawnClass::NotFound => {
                TaggingAddressRefusal::BadRequest(BadRequestException {
                    code: Some(code),
                    message: Some(message),
                })
            }
            WithdrawnClass::Forbidden => TaggingAddressRefusal::Forbidden(ForbiddenException {
                code: Some(code),
                message: Some(message),
            }),
        },
    )
}
