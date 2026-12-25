// SPDX-License-Identifier: CC0-1.0

//! The ONE name-uniqueness lookup every named resource of this service is governed by,
//! and the per-kind wrappers that name the index it is decided against.
//!
//! Each of this service's named resources documents its name as unique among the
//! resources of its own kind ("The billing group name. The names must be unique.", "The
//! name must be unique to each pricing plan", "The pricing rule name. The names must be
//! unique to each pricing rule"), so the decision is always the same one — does the
//! kind's name index hold this name for a resource OTHER than the one the request is
//! about — and only the index differs. It is written once here, beside the single
//! refusal that answer earns ([`super::resource_name_conflict`]), so a change to how a
//! name index is keyed, or to what counts as "another" resource, is made in one place
//! and reaches every kind.

use super::*;

/// The resource a name is held by in `index`, when it is not `addressed_arn`'s own name.
///
/// `index` is a kind's name index — the name a resource carries mapped to that
/// resource's ARN — and `addressed_arn` is the resource the request is about, so an
/// owner that IS the addressed resource is not a conflict and a rename to the name
/// already carried is allowed. A resource that does not exist yet is addressed by the
/// crate's empty-string sentinel (the same one
/// [`ComAmazonawsBillingconductorAwsbillingconductorState::other_auto_associate_billing_groups`]
/// takes): no ARN this service mints is empty
/// ([`ComAmazonawsBillingconductorAwsbillingconductorState::mint_resource_id`]), so a
/// create sees EVERY resource holding the name.
pub fn name_owner_other_than<'a>(
    index: &'a BTreeMap<String, String>,
    name: &str,
    addressed_arn: &str,
) -> Option<&'a str> {
    index
        .get(name)
        .map(String::as_str)
        .filter(|owner| *owner != addressed_arn)
}

impl ComAmazonawsBillingconductorAwsbillingconductorState {
    /// The pricing rule a name is taken by, when it is not `rule_arn`'s own name —
    /// [`name_owner_other_than`] over the pricing-rule name index.
    pub fn conflicting_pricing_rule_name(&self, name: &str, rule_arn: &str) -> Option<&str> {
        name_owner_other_than(&self.pricing_rule_names, name, rule_arn)
    }

    /// The pricing plan a name is taken by, when it is not `plan_arn`'s own name —
    /// [`name_owner_other_than`] over the pricing-plan name index.
    pub fn conflicting_pricing_plan_name(&self, name: &str, plan_arn: &str) -> Option<&str> {
        name_owner_other_than(&self.pricing_plan_names, name, plan_arn)
    }

    /// The billing group a name is taken by, when it is not `group_arn`'s own name —
    /// [`name_owner_other_than`] over the billing-group name index.
    pub fn conflicting_billing_group_name(&self, name: &str, group_arn: &str) -> Option<&str> {
        name_owner_other_than(&self.billing_group_names, name, group_arn)
    }
}
