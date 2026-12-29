// SPDX-License-Identifier: CC0-1.0

//! The TAGS this service holds on one resource, read by the ARN that names it.
//!
//! `ListTagsForResource` takes a `ResourceArn` and nothing else, and its modelled errors name
//! every resource kind of this service — an accelerator, a listener, an endpoint group and a
//! cross-account attachment — so one reading has to answer for all of them, and refuse an ARN
//! this store holds no resource for with the not-found error of the kind that ARN NAMES.
//!
//! Which kinds a tag set can be ASKED for is not which kinds carry one: `Tags` is a member of
//! `CreateAccelerator`, `CreateCustomRoutingAccelerator` and `CreateCrossAccountAttachment`
//! alone, so a listener and an endpoint group that exist carry no tags at all and the read
//! answers the empty set for them rather than refusing it.
//!
//! One file of [`super`]'s, because the reading spans every map of this store rather than
//! belonging to any one of them.

use crate::ops::types::Tag;

use super::GlobalAcceleratorState;

/// The ARN segment that says which resource kind an ARN of this service names — the nested
/// paths its own minting builds (`accelerator/<id>`, `…/listener/<id>`,
/// `…/endpoint-group/<id>`, `attachment/<id>`).
const LISTENER_SEGMENT: &str = "/listener/";
const ENDPOINT_GROUP_SEGMENT: &str = "/endpoint-group/";
const ATTACHMENT_SEGMENT: &str = ":attachment/";

/// Which resource kind an ARN names, read off the path it carries.
///
/// The deepest segment wins, because the nesting is literal: an endpoint group's ARN carries
/// its listener's, which carries its accelerator's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedKind {
    Accelerator,
    Listener,
    EndpointGroup,
    Attachment,
}

/// The kind the ARN `arn` names. An ARN naming none of the nested paths is read as an
/// accelerator's, which is the only kind of this service whose ARN carries no further segment.
pub fn tagged_kind(arn: &str) -> TaggedKind {
    if arn.contains(ENDPOINT_GROUP_SEGMENT) {
        TaggedKind::EndpointGroup
    } else if arn.contains(LISTENER_SEGMENT) {
        TaggedKind::Listener
    } else if arn.contains(ATTACHMENT_SEGMENT) {
        TaggedKind::Attachment
    } else {
        TaggedKind::Accelerator
    }
}

impl GlobalAcceleratorState {
    /// The tags this store holds on the resource at `arn`, or `None` where it holds no
    /// resource under that ARN at all — which is what the caller answers the not-found error
    /// of [`tagged_kind`]'s kind for.
    ///
    /// A listener and an endpoint group that exist answer the EMPTY set: no call of this
    /// service puts a tag on either.
    pub fn tags_of_resource(&self, arn: &str) -> Option<Vec<(String, String)>> {
        match tagged_kind(arn) {
            TaggedKind::EndpointGroup => self
                .endpoint_groups
                .contains_key(arn)
                .then(Vec::new),
            TaggedKind::Listener => self.listeners.contains_key(arn).then(Vec::new),
            TaggedKind::Attachment => self
                .cross_account_attachments
                .get(arn)
                .map(|record| record.tags.clone()),
            TaggedKind::Accelerator => self
                .accelerators
                .get(arn)
                .or_else(|| self.custom_routing_accelerators.get(arn))
                .map(|record| record.tags.clone()),
        }
    }
}

/// The key/value pairs the store holds as the modelled `Tags` list, in the order they were
/// supplied — the reverse of [`super::tags_to_pairs`].
pub fn pairs_to_tags(pairs: &[(String, String)]) -> Vec<Tag> {
    pairs
        .iter()
        .map(|(key, value)| Tag {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}
