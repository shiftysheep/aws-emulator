// SPDX-License-Identifier: CC0-1.0

//! The Hooks this account and Region holds that NO STACK created.
//!
//! ## The rule this module carries
//!
//! A Hook is a record of the ACCOUNT AND REGION, not of a stack: what a template declaring one
//! does is activate it there ([`super::super::hooks`]), and a stack is only one of the ways a
//! client creates one. The Hook resource types are ordinary CloudFormation resource types, so a
//! client may equally create one through the API that acts on a resource of any type without a
//! stack — and the Hook that creates is the same Hook: the extension registry resolves it under
//! the type-name `Alias` it was created with, and CloudFormation invokes it on the stack
//! operations its own filters target, exactly as it does one a stack activated.
//!
//! So this store holds the activations a stack does not: one record per Hook created outside
//! one, each carrying the Hook RESOURCE it was created from — the resource type and the model —
//! because that is what both readers of a Hook are built from
//! ([`super::super::hooks::ActivatedHook::read`] for the invocation and
//! [`super::type_registry::activated_hook_extension`] for the registry record), so a Hook
//! created either way is read by one reader rather than two.
//!
//! ## What writes it, and what takes it away
//!
//! The resource operations on a Hook resource type: one creates a record here, an update
//! applies a model to it, and a delete removes it — the lifecycle of the RESOURCE, which is the
//! Hook. Nothing else reclaims one: unlike a Hook a stack holds, this activation belongs to no
//! stack, so no stack's deletion takes it away.
//!
//! The set is bounded at [`MAX_ACTIVATED_HOOKS`] per account, oldest reclaimed first, because
//! the records are created under caller-chosen names.

use ::std::time::SystemTime;

use crate::state::registry::{registry_type, type_arn};
use crate::state::StoredResource;

/// How many Hooks created outside a stack one account may hold at once.
///
/// CloudFormation publishes no quota for activated Hooks, so this is CHOSEN: the bound keeps a
/// store written under caller-chosen aliases from growing without end, and is far above the
/// Hooks an account puts to use.
pub const MAX_ACTIVATED_HOOKS: usize = 200;

/// One Hook this account and Region holds that no stack created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredActivatedHook {
    /// The Region the activation is in: the one the call that created it was signed for.
    pub region: String,
    /// The Hook RESOURCE the activation was made from — its type (one of the two Hook resource
    /// types), the model it carries, and the registry ARN it answers to as its physical id, the
    /// same record a stack holds for a Hook it declared.
    pub resource: StoredResource,
    /// When the activation was made, which is the instant its registry record is held at.
    pub activated_at: SystemTime,
}

/// The ARN the registry holds the Hook `alias` under in `region` — the account-scoped registry
/// ARN that IS the Hook's `HookArn`, minted by the same builder the ARN a stack publishes for
/// its own Hook comes from ([`crate::state::registry::type_arn`]), so one Hook has one handle
/// whichever API created it.
pub fn hook_arn(region: &str, alias: &str) -> String {
    type_arn(region, registry_type::HOOK, alias)
}

impl crate::state::ComAmazonawsCloudformationCloudformationState {
    /// Every Hook of `region` that no stack created, in the order they were activated.
    pub fn hook_activations_in<'a>(
        &'a self,
        region: &'a str,
    ) -> impl Iterator<Item = &'a StoredActivatedHook> {
        self.hook_activations
            .iter()
            .filter(move |activation| activation.region == region)
    }

    /// The Hook of `region` that answers to the registry ARN `hook_arn`, or `None` where this
    /// store holds no such activation.
    pub fn hook_activation(&self, region: &str, hook_arn: &str) -> Option<&StoredActivatedHook> {
        self.hook_activations
            .iter()
            .find(|activation| {
                activation.region == region
                    && activation.resource.physical_resource_id == hook_arn
            })
    }

    /// Record the Hook `resource` as activated in `region` as of `at` — what the create of a
    /// Hook resource outside a stack leaves behind.
    ///
    /// Bounded at [`MAX_ACTIVATED_HOOKS`], oldest reclaimed first, exactly as the registry's own
    /// records are.
    pub fn activate_hook(&mut self, region: &str, resource: StoredResource, at: SystemTime) {
        while self.hook_activations.len() >= MAX_ACTIVATED_HOOKS {
            self.hook_activations.remove(0);
        }
        self.hook_activations.push(StoredActivatedHook {
            region: region.to_string(),
            resource,
            activated_at: at,
        });
    }

    /// Apply `resource` to the Hook of `region` that answers to `hook_arn`, as of `at`, and
    /// answer whether this store held one.
    pub fn apply_hook_activation(
        &mut self,
        region: &str,
        hook_arn: &str,
        resource: StoredResource,
        at: SystemTime,
    ) -> bool {
        let Some(held) = self.hook_activations.iter_mut().find(|activation| {
            activation.region == region && activation.resource.physical_resource_id == hook_arn
        }) else {
            return false;
        };
        held.resource = resource;
        held.activated_at = at;
        true
    }

    /// Remove the Hook of `region` that answers to `hook_arn`, and answer whether this store
    /// held one: the Hook stops being invoked and leaves the registry with the resource.
    pub fn deactivate_hook(&mut self, region: &str, hook_arn: &str) -> bool {
        let held = self.hook_activations.len();
        self.hook_activations.retain(|activation| {
            activation.region != region || activation.resource.physical_resource_id != hook_arn
        });
        self.hook_activations.len() != held
    }
}
