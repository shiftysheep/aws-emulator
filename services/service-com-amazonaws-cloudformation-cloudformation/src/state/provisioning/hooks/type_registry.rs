// SPDX-License-Identifier: CC0-1.0

//! The REGISTRY RECORD of a Hook a stack activated: the extension
//! ([`crate::state::registry`]) a registry read reports for a Hook this account and Region
//! holds, derived from the resource that activated it.
//!
//! ## The rule this module implements
//!
//! A Hook is a record of the ACCOUNT AND REGION, and a template that declares one activates it
//! there: the declaration states the type-name `Alias` "CloudFormation treats … as the
//! extension's type name within the account and Region", and from then on that name is a name
//! the extension registry holds — it is what a client configures the Hook by, reads its
//! invocation results by and verifies the Hook is active through. So an extension registry read
//! resolves a Hook a stack activated for as long as that activation exists, and the registry's
//! `TypeNotFoundException` is reserved for a name no record stands behind.
//!
//! The record is the account's ACTIVATION of the public Hook extension the declaration's
//! resource type activates ([`crate::state::registry::AWS_HOOKS_LAMBDA_HOOK`],
//! [`crate::state::registry::AWS_HOOKS_GUARD_HOOK`]) — the same shape `ActivateType` writes for
//! an activation a client makes through the registry API, built from the same published record
//! ([`crate::state::registry::aws_published`]), so a client cannot tell the two apart: the local
//! name is the alias, `OriginalTypeName` is the public Hook behind it, and the extension is
//! `IsActivated`.
//!
//! ## What writes it, and what takes it away
//!
//! Nothing: the record is DERIVED from the stack resource that activated the Hook, exactly as
//! the invocations of that Hook are ([`super::ActivatedHook`]). A Hook exists because a stack
//! created it, so the Hook's registry record lives exactly as long as the stack holding it
//! does — which is why a read of a deleted Hook's stack answers that the type cannot be found,
//! and why no second lifecycle has to be kept in step with the stack's.
//!
//! A Hook that is DISABLED is still a Hook the registry holds — `HookStatus` says whether it is
//! invoked, not whether it exists — so the record is derived from the Hook RESOURCE rather than
//! from the activated-Hook view, which is narrowed to the Hooks a stack operation invokes.

use ::std::time::SystemTime;

use super::{text_of, ALIAS, EXECUTION_ROLE, GUARD_HOOK, LAMBDA_HOOK};
use crate::state::registry::{self, registry_type, StoredExtension};
use crate::state::StoredResource;

/// The public Hook extension a resource of `resource_type` ACTIVATES, or `None` for a resource
/// type that activates no Hook.
fn activated_public_hook(resource_type: &str) -> Option<&'static str> {
    match resource_type {
        LAMBDA_HOOK => Some(registry::AWS_HOOKS_LAMBDA_HOOK),
        GUARD_HOOK => Some(registry::AWS_HOOKS_GUARD_HOOK),
        _ => None,
    }
}

/// The type-name ALIAS the Hook `resource` is held in the registry under: the `Alias` its
/// declaration states, and the name CloudFormation generated for the resource where it states
/// none — the same name the Hook's invocations are recorded under
/// ([`super::ActivatedHook::read`]), so the registry and the event stream cannot name one Hook
/// differently.
fn hook_type_name(resource: &StoredResource) -> Option<String> {
    let type_name =
        text_of(&resource.properties, ALIAS).unwrap_or_else(|| super::generated_name(resource));
    (!type_name.is_empty()).then_some(type_name)
}

/// The registry record of the Hook `resource` activated in `region`, as of the instant `at` the
/// stack operation that activated it left it at; `None` for a resource that activates no Hook.
///
/// It is this account and Region's ACTIVATION of the public Hook extension the resource's type
/// activates, so everything the activation carries comes from that published record: the ARN of
/// the public Hook behind the local name, its publisher, the document its account-level
/// configuration is declared against, and the version the activation installed. The local name
/// is the alias, and the extension's own ARN is the account-scoped registry ARN the resource
/// publishes as its `HookArn` ([`crate::state::registry::type_arn`]) — so the handle a stack
/// hands a client addresses this very record.
///
/// What it deliberately does NOT carry: `AutoUpdate`, which is a choice `ActivateType` takes
/// from its caller and which a Hook declaration states nothing about.
pub fn activated_hook_extension(
    region: &str,
    resource: &StoredResource,
    at: SystemTime,
) -> Option<StoredExtension> {
    let public_name = activated_public_hook(&resource.resource_type)?;
    let type_name = hook_type_name(resource)?;
    let published = registry::aws_published(region, registry_type::HOOK, public_name)?;

    let mut record = StoredExtension::new(region, registry_type::HOOK, &type_name);
    // "PUBLIC: the extension is publicly visible and usable within any Amazon Web Services
    // account" is the scope the extension behind the activation is published in; the record a
    // read REPORTS this activation in is the account's own
    // ([`StoredExtension::reported_visibility`]).
    record.visibility = registry::visibility::PUBLIC.to_string();
    record.publisher_id = published.publisher_id.clone();
    record.original_type_name = Some(public_name.to_string());
    record.original_type_arn = Some(published.arn.clone());
    record.configuration_schema = published.configuration_schema.clone();
    // "Whether the extension is activated in the account and Region": the activation is in
    // force for as long as the stack that made it holds the Hook.
    record.is_activated = Some(true);

    let version_id = registry::next_public_version_id(&[]);
    let mut version = registry::StoredTypeVersion::new(&record.arn, &version_id, at);
    // The Hook is addressed by the extension's own ARN — the handle the resource that activated
    // it publishes as its `HookArn`, and the ARN CloudFormation reports for the Hook — so the
    // version carries it UNSUFFIXED, the way the public extensions this registry publishes do
    // ([`crate::state::registry::aws_published`]). A read of the Hook and the output the stack
    // published therefore name it identically.
    version.arn = record.arn.clone();
    if let Some(public_version) = published.versions.iter().next_back() {
        version.description = public_version.description.clone();
        version.schema = public_version.schema.clone();
        version.provisioning_type = public_version.provisioning_type.clone();
        version.public_version_number = public_version.public_version_number.clone();
        version.source_url = public_version.source_url.clone();
        version.documentation_url = public_version.documentation_url.clone();
    }
    // "The latest version of a public extension that is available for use": the version of the
    // published Hook this activation installed.
    record.latest_public_version = version.public_version_number.clone();
    // "The name of the IAM execution role to use to activate the extension": the role
    // CloudFormation runs this Hook's handler under, which its declaration states.
    version.execution_role_arn = text_of(&resource.properties, EXECUTION_ROLE);
    record.versions.push(version);
    Some(record)
}

impl crate::state::ComAmazonawsCloudformationCloudformationState {
    /// Every Hook the live stacks of `region` hold, as the registry records them, in the order
    /// those stacks declared them — followed by the registry records of the Hooks of that
    /// Region that NO STACK created ([`super::activations`]).
    ///
    /// Read off the stacks that really hold one, for the same reason the invocations of those
    /// Hooks are ([`Self::activated_hooks`]): the Hook is in the registry because a stack
    /// activated it, so it leaves the registry with that stack. A Hook created without a stack
    /// is in the registry because its own resource exists, and leaves the registry with it.
    pub fn activated_hook_extensions(&self, region: &str) -> Vec<StoredExtension> {
        self.live_stacks(region)
            .flat_map(|stack| {
                stack.resources.iter().filter_map(|deployed| {
                    activated_hook_extension(region, &deployed.resource, deployed.status_timestamp)
                })
            })
            .chain(self.hook_activations_in(region).filter_map(|activation| {
                activated_hook_extension(region, &activation.resource, activation.activated_at)
            }))
            .collect()
    }

    /// The registry record a `Type`-and-`TypeName` request names among the Hooks the live
    /// stacks of `region` hold — the derived half of [`Self::extension_by_name`]'s answer.
    pub fn activated_hook_extension_named(
        &self,
        region: &str,
        type_kind: &str,
        type_name: &str,
    ) -> Option<StoredExtension> {
        (type_kind == registry_type::HOOK)
            .then(|| {
                self.activated_hook_extensions(region)
                    .into_iter()
                    .find(|record| record.type_name == type_name)
            })
            .flatten()
    }

    /// The registry record an `Arn` request names among the Hooks the live stacks of `region`
    /// hold — the derived half of [`Self::extension_by_arn`]'s answer. A Hook's ARN carries its
    /// kind and its Region already, so it is matched against the record's own ARN.
    pub fn activated_hook_extension_by_arn(
        &self,
        region: &str,
        arn: &str,
    ) -> Option<StoredExtension> {
        self.activated_hook_extensions(region)
            .into_iter()
            .find(|record| record.arn == arn)
    }
}
