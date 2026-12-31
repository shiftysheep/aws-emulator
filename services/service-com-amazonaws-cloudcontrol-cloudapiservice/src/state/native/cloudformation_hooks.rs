// SPDX-License-Identifier: CC0-1.0

//! The two CloudFormation HOOK resource types, as the Hooks they activate live in
//! CloudFormation's own registry.
//!
//! `AWS::CloudFormation::GuardHook` and `AWS::CloudFormation::LambdaHook` are ordinary
//! CloudFormation resource types: a resource of one ACTIVATES a Hook in the account and Region
//! — "CloudFormation treats that alias as the extension's type name within the account and
//! Region" — and from then on CloudFormation resolves that name in its extension registry and
//! invokes the Hook on the stack operations its own filters target. So the resource of such a
//! type is a record of CloudFormation's, and this provider holds a handle to THAT store and
//! nothing of its own: a Hook created here is the Hook `DescribeType` reports and the Hook a
//! stack operation runs, and one deleted here is a Hook that is in neither.
//!
//! The Hook's identity is the registry ARN of the alias it was activated under
//! (`/properties/HookArn`, which the type's schema declares read-only): CloudFormation assigns
//! it, so no desired state carries it and every answer about the resource reports it —
//! [`::service_com_amazonaws_cloudformation_cloudformation::state::provisioning::hooks::activations::hook_arn`]
//! is the one builder it comes from, the same one the ARN a stack publishes for a Hook it
//! declared is minted by.
//!
//! The resource model is the type's own: the properties the model carries are the Hook's
//! configuration, which CloudFormation reads when it invokes the Hook, so this provider stores
//! the model as the request stated it and reports it back beside the identity.

use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_cloudformation_cloudformation::state as cfn;

use super::{NativeRefusal, NativeResourceProvider};

/// The `TypeName`s this provider stands behind, one provider each.
pub const GUARD_HOOK_TYPE_NAME: &str = "AWS::CloudFormation::GuardHook";
pub const LAMBDA_HOOK_TYPE_NAME: &str = "AWS::CloudFormation::LambdaHook";

/// The property that carries both types' primary identifier, which their schemas point
/// `primaryIdentifier` at (`/properties/HookArn`): the registry ARN of the activated Hook.
const IDENTIFIER_PROPERTY: &str = "HookArn";

/// The property that carries the type-name ALIAS the Hook is activated under — "the type name
/// alias for the Hook", which is what its registry record is held under and what the Hook's ARN
/// is built from.
const ALIAS: &str = "Alias";

/// EVERY property `AWS::CloudFormation::GuardHook`'s registry schema declares, which is the set
/// a resource model of it may carry and no more.
///
/// Catalog source: the type's resource provider schema's `properties` — the alias the Hook is
/// activated under, the role CloudFormation runs its handler under, what a refused target does
/// to the operation, whether the Hook is invoked at all, which of a stack operation's targets it
/// is invoked against, the two filter documents, the Amazon S3 location of the GUARD RULE SET
/// that is this Hook's handler, the options that rule set is evaluated with, the bucket its
/// output is written to, and the read-only ARN of the activated Hook.
pub const GUARD_HOOK_DECLARED_PROPERTIES: &[&str] = &[
    ALIAS,
    "ExecutionRole",
    "FailureMode",
    IDENTIFIER_PROPERTY,
    "HookStatus",
    "LogBucket",
    "Options",
    "RuleLocation",
    "StackFilters",
    "TargetFilters",
    "TargetOperations",
];

/// EVERY property `AWS::CloudFormation::LambdaHook`'s registry schema declares: the same set,
/// with the AWS Lambda FUNCTION that is this Hook's handler in place of the Guard rule set and
/// the two properties that belong to one.
pub const LAMBDA_HOOK_DECLARED_PROPERTIES: &[&str] = &[
    ALIAS,
    "ExecutionRole",
    "FailureMode",
    IDENTIFIER_PROPERTY,
    "HookStatus",
    "LambdaFunction",
    "StackFilters",
    "TargetFilters",
    "TargetOperations",
];

/// The CloudFormation store the Hooks of these types live in — that service's OWN state
/// struct, reached through the shared engine, so a Hook this API activates is the one
/// `cloudformation:DescribeType` reports and the one a stack operation of that service invokes.
type CloudFormationState = cfn::ComAmazonawsCloudformationCloudformationState;

/// The Hooks of one engine's CloudFormation registry, as Cloud Control API resources.
pub struct HookProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<CloudFormationState>,
    /// Which of the two Hook resource types this provider stands behind.
    type_name: &'static str,
}

impl HookProvider {
    /// The provider for the CloudFormation store THIS engine carries, or `None` when it
    /// carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(
        engine: &Eng,
        type_name: &'static str,
    ) -> Option<Self> {
        cfn::service_state(engine).map(|state| Self { state, type_name })
    }

    /// The alias a resource model states, as the non-empty text it holds.
    fn alias(properties: &Value) -> Option<String> {
        properties
            .get(ALIAS)
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|alias| !alias.is_empty())
    }

    /// The Hook RESOURCE a model describes, as the record CloudFormation holds for a Hook: the
    /// resource type, the model itself, and the registry ARN the Hook answers to as its
    /// physical id — which is what both of that service's readers of a Hook are built from.
    fn hook_resource(&self, identifier: &str, properties: &Value) -> cfn::StoredResource {
        cfn::StoredResource {
            logical_id: String::new(),
            resource_type: self.type_name.to_string(),
            physical_resource_id: identifier.to_string(),
            attributes: ::std::collections::BTreeMap::new(),
            metadata: None,
            properties: properties.clone(),
            // The Hook really was activated, which is what this says.
            materialised: true,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }
}

impl NativeResourceProvider for HookProvider {
    fn type_name(&self) -> &'static str {
        self.type_name
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The Hook's ARN, which CloudFormation assigns from the alias the model states: the
    /// identifier is the registry handle of that alias in this Region, so a model stating no
    /// alias names no Hook and this answers none.
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        Self::alias(properties)
            .map(|alias| cfn::provisioning::hooks::activations::hook_arn(region, &alias))
    }

    /// The owning service's calls this provider's handler makes: activating the Hook in the
    /// extension registry, and deactivating it again.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const ACTIVATE: &[&str] = &["cloudformation:ActivateType"];
        const DEACTIVATE: &[&str] = &["cloudformation:DeactivateType"];
        match operation {
            crate::state::OPERATION_CREATE | crate::state::OPERATION_UPDATE => ACTIVATE,
            crate::state::OPERATION_DELETE => DEACTIVATE,
            _ => &[],
        }
    }

    /// The Hook's own registry ARN, which is the identifier itself: an IAM statement about one
    /// extension of this registry names that ARN.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        let _ = region;
        Some(identifier.to_string())
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let store = self.state.lock();
        let activation = store.hook_activation(region, identifier)?;
        (activation.resource.resource_type == self.type_name)
            .then(|| model(identifier, &activation.resource.properties))
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let store = self.state.lock();
        let mut held: Vec<(String, Value)> = store
            .hook_activations_in(region)
            .filter(|activation| activation.resource.resource_type == self.type_name)
            .map(|activation| {
                let identifier = activation.resource.physical_resource_id.clone();
                let model = model(&identifier, &activation.resource.properties);
                (identifier, model)
            })
            .filter(|(identifier, _)| after.is_none_or(|after| identifier.as_str() > after))
            .collect();
        // A listing of this type pages in IDENTIFIER order, while the owning store holds its
        // activations in the order they were made.
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        held
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let Some(alias) = Self::alias(properties) else {
            return Err(NativeRefusal::Invalid(format!(
                "{ALIAS} is the type name the Hook is activated under, so a model of {} \
                 cannot be without it",
                self.type_name
            )));
        };
        let mut store = self.state.lock();
        // The alias is a NAME OF THE EXTENSION REGISTRY: a name that registry already holds a
        // record for — a Hook another resource activated, an extension this account registered
        // or activated — is one this activation cannot take.
        let held = store
            .extension_by_name(region, cfn::registry::registry_type::HOOK, &alias)
            .is_some()
            || store
                .activated_hook_extension_named(region, cfn::registry::registry_type::HOOK, &alias)
                .is_some();
        if held {
            return Err(NativeRefusal::AlreadyExists);
        }
        if store.hook_activations_in(region).count()
            >= cfn::provisioning::hooks::activations::MAX_ACTIVATED_HOOKS
        {
            return Err(NativeRefusal::AtCapacity(format!(
                "The number of activated Hooks has reached the quota of {}.",
                cfn::provisioning::hooks::activations::MAX_ACTIVATED_HOOKS
            )));
        }
        let resource = self.hook_resource(identifier, properties);
        store.activate_hook(region, resource, at);
        Ok(model(identifier, properties))
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        // The Hook's identity is the alias it was activated under, so a model that would move
        // it to another alias describes another Hook: the model this applies is held to the
        // alias the Hook answers to.
        if let Some(alias) = Self::alias(properties) {
            if cfn::provisioning::hooks::activations::hook_arn(region, &alias) != identifier {
                return Err(NativeRefusal::Invalid(format!(
                    "{ALIAS} of this resource is the type name the Hook was activated under"
                )));
            }
        }
        let resource = self.hook_resource(identifier, properties);
        let mut store = self.state.lock();
        store
            .apply_hook_activation(region, identifier, resource, at)
            .then(|| model(identifier, properties))
            .ok_or(NativeRefusal::NotFound)
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = at;
        let mut store = self.state.lock();
        store
            .deactivate_hook(region, identifier)
            .then_some(())
            .ok_or(NativeRefusal::NotFound)
    }
}

/// The resource model one activated Hook renders as: the model it was created with, and the
/// identity CloudFormation assigned it.
fn model(identifier: &str, properties: &Value) -> Value {
    let mut model = properties.as_object().cloned().unwrap_or_else(Map::new);
    model.insert(
        IDENTIFIER_PROPERTY.to_string(),
        Value::String(identifier.to_string()),
    );
    Value::Object(model)
}
