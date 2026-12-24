// SPDX-License-Identifier: CC0-1.0

//! The TAG SET a stored entity carries, addressed the way a tag call addresses one: by the
//! ARN this service minted for it, whichever of its entities that is.
//!
//! Every entity record holds the `tags` its own create was given ([`super::Rule`],
//! [`super::Template`], [`super::Policy`], [`super::Scope`], [`super::Deployment`]), so a tag
//! read is that record's own field rather than a set of its own — one copy, which is what makes
//! a tag a client set through a create visible to the tag calls and the reverse.
//!
//! The tag plane WRITES that same field through the same resolution
//! ([`ComAmazonawsNetworksecuritymanagerPiccolocustomerapiserviceState::tags_of_resource_mut`]),
//! so every entity type is covered by one implementation and a write is in the next read's map.

use std::collections::BTreeMap;

use crate::ops::types::{ResourceNotFoundException, ValidationException, ValidationExceptionField};

use super::*;

impl ComAmazonawsNetworksecuritymanagerPiccolocustomerapiserviceState {
    /// The tags the resource `identifier` names carries, or `None` when no stored entity
    /// answers to it — which is the modelled 404 of a tag call.
    ///
    /// `identifier` is the ARN the tag operations take ("The ARN of the resource to list tags
    /// for"), and each entity resolves it exactly as its own `Get…` does, so a tag read reaches
    /// the same record that read answers from. An entity carrying no tags answers an EMPTY set,
    /// which is a different answer from `None`: the resource exists and holds no tags.
    pub fn tags_of_resource(&self, identifier: &str) -> Option<BTreeMap<String, String>> {
        if let Some(rule) = self.rule_by_identifier(identifier) {
            return Some(rule.tags.clone());
        }
        if let Some(template) = self.template_by_identifier(identifier) {
            return Some(template.tags.clone());
        }
        if let Some(policy) = self.policy_by_identifier(identifier) {
            return Some(policy.tags.clone());
        }
        if let Some(scope) = self.scope_by_identifier(identifier) {
            return Some(scope.tags.clone());
        }
        self.deployment_by_identifier(identifier)
            .map(|deployment| deployment.tags.clone())
    }

    /// The tags the resource `identifier` names, to WRITE — the same record's same field
    /// [`Self::tags_of_resource`] reads, resolved through the same per-entity identifier
    /// lookups and in the same order, so a tag write and a tag read always address one copy of
    /// one tag set. `None` for an ARN no stored entity answers to, which is the modelled 404 of
    /// a tag call, exactly as on the read side.
    pub fn tags_of_resource_mut(
        &mut self,
        identifier: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        // Each arm resolves the entity's id first (an owned value, so no borrow of `self`
        // outlives the lookup) and then takes the record mutably.
        if let Some(id) = self.resolve_rule_id(identifier) {
            return self.rules.get_mut(&id).map(|rule| &mut rule.tags);
        }
        if let Some(id) = self.resolve_template_id(identifier) {
            return self
                .templates
                .get_mut(&id)
                .map(|template| &mut template.tags);
        }
        if let Some(id) = self.resolve_policy_id(identifier) {
            return self.policies.get_mut(&id).map(|policy| &mut policy.tags);
        }
        if let Some(id) = self.resolve_scope_id(identifier) {
            return self.scopes.get_mut(&id).map(|scope| &mut scope.tags);
        }
        let id = self.resolve_deployment_id(identifier)?;
        self.deployments
            .get_mut(&id)
            .map(|deployment| &mut deployment.tags)
    }
}

/// The `tags` member of a tag write, as the model names it: the member a refusal of the set it
/// would leave behind reports.
pub const TAGS_MEMBER: &str = "tags";

/// The most tags one resource of this service holds. `TagMap` is modelled
/// `@length(max: 200)`, so a larger set is one no tag read could serialize: a write that would
/// leave the resource holding more is refused instead ([`too_many_tags`]), rather than growing a
/// record's tag set for as long as a caller keeps adding keys.
pub const MAX_RESOURCE_TAGS: usize = 200;

/// The modelled `ValidationException` a tag write answers when the set it would leave on the
/// resource is larger than a tag map may be ([`MAX_RESOURCE_TAGS`]).
///
/// Fixed text for the error class naming the offending member and the maximum; nothing of the
/// request is interpolated.
pub fn too_many_tags() -> ValidationException {
    let message =
        format!("{TAGS_MEMBER} must leave the resource with at most {MAX_RESOURCE_TAGS} tags.");
    ValidationException {
        reason: Some(VALIDATION_REASON_FIELD.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: TAGS_MEMBER.to_string(),
            message: message.clone(),
        }]),
        message,
    }
}

/// The `ServiceResourceType` an identifier ADDRESSES, read out of the identifier itself
/// ([`entity_type_in`], the first segment of an ARN's resource field) rather than out of any
/// store — what a tag call's miss reports for an ARN nothing answers to.
///
/// An ARN whose resource field names none of this service's entity types, and a value that is
/// no ARN at all, address nothing this service holds: both are reported as the generic miss
/// that names neither an entity nor an id ([`RESOURCE_NOT_FOUND_MESSAGE`]), which is what
/// [`resource_not_found`] words for a deployment.
pub fn addressed_resource_type(identifier: &str) -> &'static str {
    let named = entity_type_in(identifier).unwrap_or_default();
    for resource_type in [
        RESOURCE_TYPE_RULE,
        RESOURCE_TYPE_TEMPLATE,
        RESOURCE_TYPE_POLICY,
        RESOURCE_TYPE_SCOPE,
    ] {
        if named.eq_ignore_ascii_case(resource_type) {
            return resource_type;
        }
    }
    RESOURCE_TYPE_DEPLOYMENT
}

/// The `message` a tag WRITE states for an ARN no resource of this service answers to: one
/// sentence for the whole tag plane, which names neither the entity type nor the id and so
/// interpolates nothing of the request — the resource the ARN addresses is reported by
/// `resourceType` / `resourceId` instead.
///
/// A write addresses a resource it must also be able to CHANGE, so what it reports is both
/// possibilities at once: the resource is not there, or it is not in a state that can take the
/// write.
pub const TAG_WRITE_RESOURCE_NOT_FOUND_MESSAGE: &str =
    "The specified resource does not exist or is not in an active state.";

/// The modelled `ResourceNotFoundException` a tag write answers for an ARN no stored entity
/// answers to: the tag plane's own sentence ([`TAG_WRITE_RESOURCE_NOT_FOUND_MESSAGE`]), the
/// resource type the ARN itself addresses ([`addressed_resource_type`]) and, as the resource's
/// id, the identifier the request supplied — which for the tag plane IS the ARN, the only name
/// the caller gave the resource. "The type of the resource that could not be found" and "the ID
/// of the resource that could not be found", as the model documents those members.
///
/// One home for it, so `TagResource` and `UntagResource` refuse an unheld ARN alike.
pub fn tag_write_resource_not_found(identifier: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: TAG_WRITE_RESOURCE_NOT_FOUND_MESSAGE.to_string(),
        resource_id: Some(identifier.to_string()),
        resource_type: Some(addressed_resource_type(identifier).to_string()),
    }
}
