// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES about its own resources in the Amazon Chime family's shared,
//! ARN-keyed tag directory, so a tagging call naming one of them earns the same answer
//! whichever family member serves it.
//!
//! Five of the six Chime services bind the three generic tagging routes identically, and the
//! only thing in such a request that says whose resource it is about is the `ResourceARN` —
//! which travels in the request BODY for the two writes, where the predicate that claims a
//! request cannot see it. A request that names no family endpoint host is therefore served by
//! ONE declared member ([`::service_common::chime_family::CHIME_FAMILY_TAGGING_ENDPOINT`]),
//! and that member cannot read this service's store. What it CAN read is this directory, so
//! this service records in it the two facts a tagging call needs about one of its resources:
//!
//! * which resource KINDS this service mints at all ([`publish_owned_resource_kinds`]), stated
//!   as the service is mounted, together with the refusal it serves for an ARN of such a kind
//!   it holds nothing under ([`absent_resource_refusal`]);
//! * which ARNs of those kinds are LIVE — published by every create ([`publish_live_resource`])
//!   and taken back by every delete ([`withdraw_resource`]).
//!
//! Both halves are needed: a kind published only by a create speaks for an absent ARN of that
//! kind only once some other resource of it exists, so a client that created nothing would have
//! a never-created pipeline reported back as a live, untagged resource. Stating the kinds at
//! mount is what makes "this service holds nothing under that ARN" an answer the serving member
//! can give from the first call onwards.
//!
//! The refusal published here is the one THIS service answers a tagging call naming an absent
//! resource with ([`super::not_found`]) — the same class, `Code` and sentence — so the ARN
//! earns one verdict whether the call reached this service's own endpoint or a sibling's.

use ::service_common::chime_tags::{ChimeTagDirectory, Withdrawal, WithdrawnClass};

use super::{
    ERROR_CODE_NOT_FOUND, KINESIS_VIDEO_STREAM_POOL_RESOURCE_TYPE,
    MEDIA_INSIGHTS_CONFIGURATION_RESOURCE_TYPE, MEDIA_PIPELINE_RESOURCE_TYPE, NOT_FOUND_MESSAGE,
};

/// The resource KINDS this service mints, as the shared directory keys a publication by: the
/// resource TYPE each of this service's ARNs carries, with no part of any id in it.
///
/// Every ARN this service hands out is of the form
/// `arn:aws:chime:<region>:<account>:<type>/<id>` for one of these three types
/// ([`super::media_pipeline_arn`], [`super::media_insights_pipeline_configuration_arn`],
/// [`super::kinesis_video_stream_pool_arn`]), so the type IS the kind and no kind of this
/// service nests under another member's.
pub const OWNED_RESOURCE_KINDS: &[&str] = &[
    KINESIS_VIDEO_STREAM_POOL_RESOURCE_TYPE,
    MEDIA_INSIGHTS_CONFIGURATION_RESOURCE_TYPE,
    MEDIA_PIPELINE_RESOURCE_TYPE,
];

/// The refusal a tagging call naming an ARN of one of this service's kinds that it holds
/// nothing under earns, as THIS service answers it.
///
/// The class is the family's not-found one, because that is the shape this service's own model
/// declares for the claim and the status it answers it in
/// (`smithy_query(query="operation",operation="TagResource")` — `NotFoundException`,
/// `@httpError 404`), and the `Code` and the sentence are the ones [`super::not_found`] serves
/// every absent resource of this service with. So a sibling serving the call answers what this
/// service's own endpoint answers, down to the `Code` a client branches on.
///
/// It names nothing of the request: this service's not-found sentence is fixed text for every
/// operation and every resource kind, so the ARN the serving member asks about is not read.
#[must_use]
pub fn absent_resource_refusal(_resource_arn: &str) -> Withdrawal {
    Withdrawal::new(
        WithdrawnClass::NotFound,
        ERROR_CODE_NOT_FOUND,
        NOT_FOUND_MESSAGE,
    )
}

/// State the kinds this service mints in `directory`, with the refusal above — what the service
/// does as it is MOUNTED, for the reason this module's header gives.
pub fn publish_owned_resource_kinds(directory: &ChimeTagDirectoryState) {
    let mut directory = directory.lock();
    for kind in OWNED_RESOURCE_KINDS {
        directory.publish_resource_kind(kind, absent_resource_refusal);
    }
}

/// Publish `resource_arn` as a LIVE resource of its kind — what every create of this service
/// calls once the record is in the store, so a tagging call naming it is served rather than
/// refused.
pub fn publish_live_resource(directory: &ChimeTagDirectoryState, resource_arn: &str) {
    directory
        .lock()
        .publish_live_resource(resource_arn, absent_resource_refusal);
}

/// Take `resource_arn` back: its tags go with the resource, the ARN leaves the live set, and the
/// refusal above is recorded for it — what every delete of this service calls.
///
/// One call for all three, because the three state one fact: this service no longer holds a
/// resource under that ARN. A later create that mints the same ARN publishes it live again.
pub fn withdraw_resource(directory: &ChimeTagDirectoryState, resource_arn: &str) {
    directory
        .lock()
        .withdraw(resource_arn, absent_resource_refusal(resource_arn));
}

/// The shared tag directory as a handler reaches it ([`super::chime_tags`]).
pub type ChimeTagDirectoryState = ::engine::ServiceState<ChimeTagDirectory>;
