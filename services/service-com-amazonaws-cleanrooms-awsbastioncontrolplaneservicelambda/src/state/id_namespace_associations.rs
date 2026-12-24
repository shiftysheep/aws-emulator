// SPDX-License-Identifier: CC0-1.0

//! The ID NAMESPACE ASSOCIATIONS a membership holds, and the Entity Resolution ID
//! namespace each one references.
//!
//! An association is created FROM a reference to a resource another service owns:
//! `IdNamespaceAssociationInputReferenceConfig$inputReferenceArn` is "the Amazon Resource
//! Name (ARN) of the Entity Resolution resource that is being associated to the
//! collaboration"
//! (`smithy_query(query="shape",shape="IdNamespaceAssociationInputReferenceConfig")`), and
//! the association's `inputReferenceProperties` — its `idNamespaceType` and the ID mapping
//! workflows it supports — are PROPERTIES OF THAT NAMESPACE rather than values a caller
//! sends. So the reference is resolved where the namespace lives
//! ([`referenced_id_namespace`], over Entity Resolution's own store), and a reference that
//! resolves to nothing is refused before anything is minted: an association whose namespace
//! does not exist would report properties nothing holds.
//!
//! What is stored is the modelled [`IdNamespaceAssociation`] as-is, like every other
//! association of this service: each of its members is absolute. The one fact the modelled
//! shape has no member for is the ACCOUNT that created it, which the collaboration-scoped
//! projections report (`CollaborationIdNamespaceAssociation$creatorAccountId`), so the
//! record carries it beside the association.

use super::*;

/// The workspace's ordered JSON document — objects keep the order their members were
/// declared in — which is what the echoed workflow document is built as and written by
/// (`compact()`), rather than by a second JSON writer stated here.
use ::service_common::ordered_json::Document as OrderedJson;

use crate::ops::types::{
    CollaborationIdNamespaceAssociation, CollaborationIdNamespaceAssociationSummary, IdMappingConfig,
    IdNamespaceAssociation, IdNamespaceAssociationInputReferenceProperties,
    IdNamespaceAssociationInputReferencePropertiesSummary, IdNamespaceAssociationSummary,
};

/// The largest number of ID namespace associations the store holds, for the same reason as
/// [`MAX_COLLABORATIONS`]: `CreateIdNamespaceAssociation` is the only operation that adds
/// one and past the cap the service answers the `ServiceQuotaExceededException` (HTTP 402)
/// it declares. The number is the EMULATOR's own bound, not a published AWS default.
pub const MAX_ID_NAMESPACE_ASSOCIATIONS: usize = 5_000;

/// The resource type a 404 about the referenced Entity Resolution ID namespace reports,
/// named the same way as [`RESOURCE_TYPE_ANALYSIS_TEMPLATE`]:
/// `ResourceNotFoundException$resourceType` is required and the model's `ResourceType`
/// catalog (CONFIGURED_TABLE | COLLABORATION | MEMBERSHIP |
/// CONFIGURED_TABLE_ASSOCIATION) names no ID namespace, so the member reports the type of
/// the resource that was not found rather than one of the four that is not it.
pub const RESOURCE_TYPE_ID_NAMESPACE: &str = "ID_NAMESPACE";

/// The action a referenced ID namespace is resolved by — the Entity Resolution read that
/// answers whether a namespace ARN names anything — as a refusal about such a reference
/// names it.
pub const ID_NAMESPACE_READ_ACTION: &str = "entityresolution:GetIdNamespace";

/// How this service states that a resource of ANOTHER service, named by ARN in the request,
/// does not exist: the ARN that resolved to nothing and the action it was resolved by.
pub fn referenced_resource_not_found_message(resource_arn: &str, action: &str) -> String {
    format!("The resource ARN: {resource_arn} does not exist for operation: {action}.")
}

/// What the service says when the ID namespace association a request addresses is not one
/// the collaboration in its path holds.
///
/// The one sentence AWS states a missing ID namespace association in, with the scope the
/// lookup was taken in being the COLLABORATION the request named: an association belongs to
/// exactly one collaboration, so the refusal names the pair that resolved to nothing. The
/// two variable parts are the identifiers the REQUEST carried, verbatim.
pub fn id_namespace_association_not_found_in_collaboration_message(
    association_id: &str,
    collaboration_id: &str,
) -> String {
    id_namespace_association_missing_message(association_id, "collaboration", collaboration_id)
}

/// The one sentence this service states a missing ID namespace association in: the resource
/// class and the identifier that resolved to nothing, the scope the lookup was taken in
/// (`scope` names the kind, `scope_id` the identifier the request carried for it), and the
/// remediation sentence that closes it.
///
/// Shared by every lookup of this resource class, so a membership-scoped and a
/// collaboration-scoped miss differ only in the scope they name rather than being worded two
/// ways.
fn id_namespace_association_missing_message(
    association_id: &str,
    scope: &str,
    scope_id: &str,
) -> String {
    format!(
        "The ID namespace association: {association_id} does not exist for {scope}: \
         {scope_id}. Confirm the ID namespace association exists and try again."
    )
}

/// `arn:aws:cleanrooms:<region>:<account>:membership/<membership id>/idnamespaceassociation/<id>`,
/// the form the model's `IdNamespaceAssociationArn` pattern declares — an association is a
/// sub-resource of the membership it was created under, so its ARN is nested in that
/// membership's.
pub fn id_namespace_association_arn(region: &str, membership_id: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("membership/{membership_id}/idnamespaceassociation/{id}"),
    )
}

/// One ID namespace association as `CreateIdNamespaceAssociation` recorded it.
#[derive(Debug, Clone)]
pub struct IdNamespaceAssociationRecord {
    /// The modelled shape, stored as-is: every one of its members is absolute, so a read
    /// reports it without deriving anything.
    pub association: IdNamespaceAssociation,
    /// The account whose call created it — the member of the collaboration that associated
    /// its own namespace, which is what the collaboration-scoped reads report.
    pub creator_account_id: String,
}

/// The message `CreateIdNamespaceAssociation` reports when the membership already holds an
/// association under the name the request carries.
///
/// The name identifies an association within its membership, so the conflict is reported as
/// the stored association already existing in that membership — in the one sentence every
/// membership-scoped create of this service reports
/// ([`resource_exists_in_membership_message`]), with the id the service minted for the
/// association that is in the way read from the store.
pub fn id_namespace_association_exists_message(association_id: &str, membership_id: &str) -> String {
    resource_exists_in_membership_message(
        &format!("ID namespace association with id: {association_id}"),
        membership_id,
    )
}

/// What the service says when the ID namespace association a MEMBERSHIP-scoped request
/// addresses is not one that membership holds.
///
/// Worded in the frame AWS states a missing membership sub-resource of this service in: the
/// resource class and the identifier that resolved to nothing, the membership the lookup was
/// scoped to, and the remediation sentence that closes it. The two variable parts are the
/// identifiers the REQUEST carried, verbatim — an association is a sub-resource of ONE
/// membership, so the membership is what says the lookup failed in that membership's
/// namespace rather than that the id exists nowhere. Shared by the read and the update of
/// the same resource, so both report the same thing.
pub fn id_namespace_association_not_found_message(
    association_id: &str,
    membership_id: &str,
) -> String {
    id_namespace_association_missing_message(association_id, "membership", membership_id)
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The association `membership_id` holds under `name`, if any. The name is the label a
    /// membership's associations are told apart by, so two of one membership cannot share
    /// one.
    pub fn id_namespace_association_named(
        &self,
        membership_id: &str,
        name: &str,
    ) -> Option<&IdNamespaceAssociationRecord> {
        let id = self
            .id_namespace_association_by_name
            .get(&(membership_id.to_string(), name.to_string()))?;
        self.id_namespace_associations.get(id)
    }

    /// The association `id` names, scoped to `collaboration_id`: an association belongs to
    /// exactly one collaboration (through the membership it was created under), so one of
    /// another collaboration names nothing here.
    pub fn id_namespace_association_in_collaboration(
        &self,
        collaboration_id: &str,
        id: &str,
    ) -> Option<&IdNamespaceAssociationRecord> {
        self.id_namespace_associations
            .get(id)
            .filter(|held| held.association.collaboration_id == collaboration_id)
    }

    /// Every association of `collaboration_id` in creation order — the order a listing
    /// pages in.
    pub fn id_namespace_associations_of_collaboration(
        &self,
        collaboration_id: &str,
    ) -> Vec<&IdNamespaceAssociationRecord> {
        self.id_namespace_association_order
            .iter()
            .filter_map(|id| self.id_namespace_associations.get(id))
            .filter(|held| held.association.collaboration_id == collaboration_id)
            .collect()
    }

    /// Every association of `membership_id` in creation order — the order a listing pages
    /// in. Scoped to the membership for the same reason
    /// [`Self::id_namespace_association_in`] is.
    pub fn id_namespace_associations_of_membership(
        &self,
        membership_id: &str,
    ) -> Vec<&IdNamespaceAssociationRecord> {
        self.id_namespace_association_order
            .iter()
            .filter_map(|id| self.id_namespace_associations.get(id))
            .filter(|held| held.association.membership_id == membership_id)
            .collect()
    }

    /// Store `record` and index it by the name its membership holds it under.
    pub fn insert_id_namespace_association(&mut self, record: IdNamespaceAssociationRecord) {
        let id = record.association.id.clone();
        self.id_namespace_association_by_name.insert(
            (
                record.association.membership_id.clone(),
                record.association.name.clone(),
            ),
            id.clone(),
        );
        self.id_namespace_associations.insert(id.clone(), record);
        self.id_namespace_association_order.push(id);
    }

    /// The stored association `id`, but only when it belongs to `membership_id`: an
    /// association is a sub-resource of ONE membership, so one addressed through another
    /// membership is not found there.
    pub fn id_namespace_association_in(
        &self,
        membership_id: &str,
        id: &str,
    ) -> Option<&IdNamespaceAssociationRecord> {
        self.id_namespace_associations
            .get(id)
            .filter(|held| held.association.membership_id == membership_id)
    }

    /// Update one association's METADATA, as `UpdateIdNamespaceAssociation` does: each
    /// member the request carried replaces the stored one, each it omitted is left as it
    /// was, and the association's `updateTime` moves to `at` — the same rule an analysis
    /// template's metadata update follows ([`Self::update_analysis_template_metadata`]).
    ///
    /// The REFERENCE is not metadata: `UpdateIdNamespaceAssociation` declares no member for
    /// `inputReferenceConfig`, so an update cannot move which Entity Resolution namespace
    /// the association points at, nor the properties read from that namespace.
    ///
    /// A new name is re-indexed under the membership, so the name a later create collides
    /// with, and the name a lookup resolves, are the one the association now carries.
    ///
    /// Scoped to `membership_id` for the same reason [`Self::id_namespace_association_in`]
    /// is. `None` when the pair names no stored association.
    pub fn update_id_namespace_association(
        &mut self,
        membership_id: &str,
        id: &str,
        name: Option<String>,
        description: Option<String>,
        id_mapping_config: Option<IdMappingConfig>,
        at: DateTime,
    ) -> Option<&IdNamespaceAssociation> {
        let held = self
            .id_namespace_associations
            .get_mut(id)
            .filter(|held| held.association.membership_id == membership_id)?;
        let previous_name = held.association.name.clone();
        if let Some(name) = name {
            held.association.name = name;
        }
        if let Some(description) = description {
            held.association.description = Some(description);
        }
        if let Some(id_mapping_config) = id_mapping_config {
            held.association.id_mapping_config = Some(id_mapping_config);
        }
        held.association.update_time = at;
        let current_name = held.association.name.clone();

        if current_name != previous_name {
            self.id_namespace_association_by_name
                .remove(&(membership_id.to_string(), previous_name));
            self.id_namespace_association_by_name
                .insert((membership_id.to_string(), current_name), id.to_string());
        }
        self.id_namespace_associations
            .get(id)
            .map(|held| &held.association)
    }

    /// Drop the association `id` of `membership_id` and answer the record that was removed,
    /// or `None` when the pair names no stored association — scoped to the membership for
    /// the same reason [`Self::id_namespace_association_in`] is.
    ///
    /// The record, its order entry, its name index entry and its tags all go, so the
    /// membership can hold a new association under that name afterwards and nothing is
    /// reachable through the ARN the removed resource was held at. The same rule the
    /// membership-wide removal ([`Self::remove_id_namespace_associations_of`]) applies to
    /// each of its associations.
    pub fn remove_id_namespace_association(
        &mut self,
        membership_id: &str,
        id: &str,
    ) -> Option<IdNamespaceAssociationRecord> {
        self.id_namespace_association_in(membership_id, id)?;
        let removed = self.id_namespace_associations.remove(id)?;
        self.id_namespace_association_order.retain(|held| held != id);
        self.id_namespace_association_by_name.remove(&(
            removed.association.membership_id.clone(),
            removed.association.name.clone(),
        ));
        self.tags.remove(&removed.association.arn);
        Some(removed)
    }

    /// Drop every ID namespace association of `membership_id` — the records, their order
    /// entries, their name index entries and their tags.
    ///
    /// An association is a sub-resource of ONE membership (every operation that addresses
    /// one by its membership does so under that membership), so it is not reachable once
    /// the membership is gone: it goes with it rather than staying behind, counting against
    /// the store's cap, holding its tags alive and being served by a collaboration-scoped
    /// listing. The same rule the configured table associations of a membership follow
    /// ([`Self::remove_configured_table_associations_of`]).
    pub fn remove_id_namespace_associations_of(&mut self, membership_id: &str) {
        let ids: Vec<String> = self
            .id_namespace_associations
            .values()
            .filter(|held| held.association.membership_id == membership_id)
            .map(|held| held.association.id.clone())
            .collect();
        for id in ids {
            self.remove_id_namespace_association(membership_id, &id);
        }
    }
}

/// The modelled `CollaborationIdNamespaceAssociation` for a stored association: the same
/// resource projected onto the collaboration-scoped shape, which drops the membership
/// members and adds the account that created it.
pub fn collaboration_id_namespace_association_view(
    record: &IdNamespaceAssociationRecord,
) -> CollaborationIdNamespaceAssociation {
    let association = &record.association;
    CollaborationIdNamespaceAssociation {
        id: association.id.clone(),
        arn: association.arn.clone(),
        collaboration_id: association.collaboration_id.clone(),
        collaboration_arn: association.collaboration_arn.clone(),
        name: association.name.clone(),
        description: association.description.clone(),
        creator_account_id: record.creator_account_id.clone(),
        create_time: association.create_time,
        update_time: association.update_time,
        input_reference_config: association.input_reference_config.clone(),
        input_reference_properties: association.input_reference_properties.clone(),
        id_mapping_config: association.id_mapping_config.clone(),
    }
}

/// The modelled `CollaborationIdNamespaceAssociationSummary` for a stored association —
/// the same projection as [`collaboration_id_namespace_association_view`], onto the summary
/// shape, whose `inputReferenceProperties` carries the namespace type alone.
pub fn collaboration_id_namespace_association_summary(
    record: &IdNamespaceAssociationRecord,
) -> CollaborationIdNamespaceAssociationSummary {
    let association = &record.association;
    CollaborationIdNamespaceAssociationSummary {
        arn: association.arn.clone(),
        create_time: association.create_time,
        id: association.id.clone(),
        update_time: association.update_time,
        collaboration_arn: association.collaboration_arn.clone(),
        collaboration_id: association.collaboration_id.clone(),
        creator_account_id: record.creator_account_id.clone(),
        input_reference_config: association.input_reference_config.clone(),
        name: association.name.clone(),
        description: association.description.clone(),
        input_reference_properties: IdNamespaceAssociationInputReferencePropertiesSummary {
            id_namespace_type: association
                .input_reference_properties
                .id_namespace_type
                .clone(),
        },
    }
}

/// The modelled `IdNamespaceAssociationSummary` for a stored association — the membership's
/// own view of it, which is the association's members minus the ones a summary leaves out
/// (`idMappingConfig`) and with `inputReferenceProperties` carrying the namespace type alone
/// (`smithy_query(query="shape",shape="IdNamespaceAssociationSummary")`).
pub fn id_namespace_association_summary(
    record: &IdNamespaceAssociationRecord,
) -> IdNamespaceAssociationSummary {
    let association = &record.association;
    IdNamespaceAssociationSummary {
        membership_id: association.membership_id.clone(),
        membership_arn: association.membership_arn.clone(),
        collaboration_arn: association.collaboration_arn.clone(),
        collaboration_id: association.collaboration_id.clone(),
        create_time: association.create_time,
        update_time: association.update_time,
        id: association.id.clone(),
        arn: association.arn.clone(),
        input_reference_config: association.input_reference_config.clone(),
        name: association.name.clone(),
        description: association.description.clone(),
        input_reference_properties: IdNamespaceAssociationInputReferencePropertiesSummary {
            id_namespace_type: association
                .input_reference_properties
                .id_namespace_type
                .clone(),
        },
    }
}

/// The properties of the Entity Resolution ID namespace `input_reference_arn` names, or
/// `None` when that ARN names no namespace Entity Resolution holds.
///
/// Asked of the service that OWNS the namespace, through its own state accessor — the same
/// records its `GetIdNamespace` serves — so a reference resolves here exactly when that read
/// would resolve it, and no second copy of the namespace catalog is kept beside it. An ARN
/// names a namespace only when it is EXACTLY the ARN Entity Resolution minted for it, so one
/// differing in any segment names nothing rather than matching the local record of the same
/// name.
///
/// The `idNamespaceType` reported is the namespace's own `type`, and one
/// `idMappingWorkflowsSupported` entry is reported per ID mapping workflow the namespace
/// declares, each echoing that workflow's whole declaration
/// ([`id_mapping_workflow_supported`]).
pub fn referenced_id_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    input_reference_arn: &str,
) -> Option<IdNamespaceAssociationInputReferenceProperties> {
    let namespaces =
        ::service_com_amazonaws_entityresolution_awsveniceservice::state::service_state(engine)?;
    let store = namespaces.lock();
    let held = store
        .id_namespaces
        .values()
        .find(|namespace| namespace.id_namespace_arn == input_reference_arn)?;
    Some(IdNamespaceAssociationInputReferenceProperties {
        id_namespace_type: held.r#type.clone(),
        id_mapping_workflows_supported: held
            .id_mapping_workflow_properties
            .iter()
            .flatten()
            .map(id_mapping_workflow_supported)
            .collect(),
    })
}

/// The member of `IdMappingWorkflowsSupported` one declared ID mapping workflow of the
/// referenced namespace is reported as.
///
/// The list's member is a `Document` (`smithy_query(query="shape",
/// shape="IdMappingWorkflowsSupported")` on this service's model), i.e. an OPAQUE document
/// rather than a shape with members of its own, and the wire form of one entry is the JSON
/// TEXT of the referenced namespace's declared workflow: the whole declaration, every member
/// it holds, nested and ordered as the shape that defines it declares them — Entity
/// Resolution's `IdNamespaceIdMappingWorkflowProperties` (`idMappingType`,
/// `ruleBasedProperties`, `providerProperties`;
/// `smithy_query(query="shape",shape="IdNamespaceIdMappingWorkflowProperties")` on that
/// model). A member the namespace did not declare is absent, because the document echoes
/// what the namespace holds; nothing is re-minted or summarised here.
///
/// The declaration is built as the workspace's ordered JSON document
/// ([`::service_common::ordered_json`]), whose objects keep the order their members were
/// declared in, and written by that module's `compact()`.
fn id_mapping_workflow_supported(
    properties: &::service_com_amazonaws_entityresolution_awsveniceservice::ops::types::IdNamespaceIdMappingWorkflowProperties,
) -> ::aws_smithy_types::Document {
    ::aws_smithy_types::Document::String(id_mapping_workflow_document(properties).compact())
}

/// One declared ID mapping workflow of the referenced namespace, in the member order
/// `IdNamespaceIdMappingWorkflowProperties` declares.
fn id_mapping_workflow_document(
    properties: &::service_com_amazonaws_entityresolution_awsveniceservice::ops::types::IdNamespaceIdMappingWorkflowProperties,
) -> OrderedJson {
    let mut members = vec![(
        "idMappingType".to_string(),
        OrderedJson::Text(properties.id_mapping_type.clone()),
    )];
    if let Some(rule_based) = properties.rule_based_properties.as_ref() {
        members.push((
            "ruleBasedProperties".to_string(),
            namespace_rule_based_properties_document(rule_based),
        ));
    }
    if let Some(provider) = properties.provider_properties.as_ref() {
        members.push((
            "providerProperties".to_string(),
            namespace_provider_properties_document(provider),
        ));
    }
    OrderedJson::Object(members)
}

/// The `ruleBasedProperties` of a declared workflow, as the namespace holds them:
/// `NamespaceRuleBasedProperties`' `rules` (each a `ruleName` and its `matchingKeys`),
/// `ruleDefinitionTypes`, `attributeMatchingModel` and `recordMatchingModels`, in that
/// declared order (`smithy_query(query="shape",shape="NamespaceRuleBasedProperties")` on
/// the Entity Resolution model).
fn namespace_rule_based_properties_document(
    properties: &::service_com_amazonaws_entityresolution_awsveniceservice::ops::types::NamespaceRuleBasedProperties,
) -> OrderedJson {
    let mut members: Vec<(String, OrderedJson)> = Vec::new();
    if let Some(rules) = properties.rules.as_ref() {
        members.push((
            "rules".to_string(),
            OrderedJson::List(rules.iter().map(rule_document).collect()),
        ));
    }
    if let Some(definition_types) = properties.rule_definition_types.as_ref() {
        members.push((
            "ruleDefinitionTypes".to_string(),
            text_list(definition_types),
        ));
    }
    if let Some(model) = properties.attribute_matching_model.as_ref() {
        members.push((
            "attributeMatchingModel".to_string(),
            OrderedJson::Text(model.clone()),
        ));
    }
    if let Some(models) = properties.record_matching_models.as_ref() {
        members.push(("recordMatchingModels".to_string(), text_list(models)));
    }
    OrderedJson::Object(members)
}

/// One matching `Rule` of a rule-based workflow: its required `ruleName` and the
/// `matchingKeys` two records are compared on, in that declared order
/// (`smithy_query(query="shape",shape="Rule")` on the Entity Resolution model).
fn rule_document(
    rule: &::service_com_amazonaws_entityresolution_awsveniceservice::ops::types::Rule,
) -> OrderedJson {
    OrderedJson::Object(vec![
        ("ruleName".to_string(), OrderedJson::Text(rule.rule_name.clone())),
        ("matchingKeys".to_string(), text_list(&rule.matching_keys)),
    ])
}

/// The `providerProperties` of a declared workflow: `NamespaceProviderProperties`' required
/// `providerServiceArn` and the opaque `providerConfiguration` the provider service takes,
/// in that declared order
/// (`smithy_query(query="shape",shape="NamespaceProviderProperties")` on the Entity
/// Resolution model), the configuration carried as the namespace holds it.
fn namespace_provider_properties_document(
    properties: &::service_com_amazonaws_entityresolution_awsveniceservice::ops::types::NamespaceProviderProperties,
) -> OrderedJson {
    let mut members = vec![(
        "providerServiceArn".to_string(),
        OrderedJson::Text(properties.provider_service_arn.clone()),
    )];
    if let Some(configuration) = properties.provider_configuration.as_ref() {
        members.push((
            "providerConfiguration".to_string(),
            carried_document(configuration, 0),
        ));
    }
    OrderedJson::Object(members)
}

/// A list of strings — the form every enum and string list of the referenced workflow takes
/// inside the echoed document.
fn text_list(values: &[String]) -> OrderedJson {
    OrderedJson::List(
        values
            .iter()
            .map(|value| OrderedJson::Text(value.clone()))
            .collect(),
    )
}

/// How deep the opaque `providerConfiguration` is carried into the echoed document.
///
/// The configuration's shape is the caller's to choose (it reaches the store as the
/// `providerConfiguration` of a `CreateIdNamespace` request), so this walk is bounded rather
/// than following whatever that request nested: past this depth the value is carried as
/// `null`. The EMULATOR's own bound on its own recursion, not a limit AWS publishes.
const MAX_CARRIED_DOCUMENT_DEPTH: usize = 32;

/// An opaque document the referenced namespace holds, carried into the echoed document.
///
/// Its members are taken in name order: the stored value is a map, which holds no order of
/// its own, so ordering them by name is what makes two reads of one namespace report the one
/// text.
fn carried_document(document: &::aws_smithy_types::Document, depth: usize) -> OrderedJson {
    use ::aws_smithy_types::{Document, Number};

    if depth >= MAX_CARRIED_DOCUMENT_DEPTH {
        return OrderedJson::Null;
    }
    match document {
        Document::Null => OrderedJson::Null,
        Document::Bool(value) => OrderedJson::Bool(*value),
        Document::String(value) => OrderedJson::Text(value.clone()),
        Document::Number(Number::PosInt(value)) => OrderedJson::Number((*value).into()),
        Document::Number(Number::NegInt(value)) => OrderedJson::Number((*value).into()),
        // JSON has no infinity and no NaN, so a float that is neither is carried as the
        // absence of a value rather than as text that is no JSON number.
        Document::Number(Number::Float(value)) => ::serde_json::Number::from_f64(*value)
            .map_or(OrderedJson::Null, OrderedJson::Number),
        Document::Array(items) => OrderedJson::List(
            items
                .iter()
                .map(|item| carried_document(item, depth + 1))
                .collect(),
        ),
        Document::Object(members) => {
            let mut carried: Vec<(String, OrderedJson)> = members
                .iter()
                .map(|(name, value)| (name.clone(), carried_document(value, depth + 1)))
                .collect();
            carried.sort_by(|(left, _), (right, _)| left.cmp(right));
            OrderedJson::Object(carried)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator, REGION};

    /// Every `IdNamespaceType` the model declares
    /// (`smithy_query(query="shape",shape="IdNamespaceType")`: SOURCE | TARGET), so the
    /// table below spans the catalog rather than the one value the issue cited.
    const ALL_ID_NAMESPACE_TYPES: [&str; 2] = ["SOURCE", "TARGET"];

    /// Every `IdMappingType` Entity Resolution declares for a namespace's ID mapping
    /// workflow (`smithy_query(query="shape",shape="IdMappingType")` on that model:
    /// PROVIDER | RULE_BASED).
    const ALL_ID_MAPPING_TYPES: [&str; 2] = ["RULE_BASED", "PROVIDER"];

    /// A collaboration and a membership in it, as every row below needs.
    async fn collaboration_and_membership(emulator: &Emulator, name: &str) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "namespace-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateCollaboration({name:?}) answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": collaboration_id,
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateMembership answered {membership}");
        let membership_id = at(&membership, "/membership/id").to_string();
        (collaboration_id, membership_id)
    }

    /// Create one Entity Resolution ID namespace, in the service that owns it, and answer
    /// the ARN it minted.
    async fn id_namespace(
        emulator: &Emulator,
        name: &str,
        namespace_type: &str,
        workflows: Option<Value>,
    ) -> String {
        let mut body = json!({ "idNamespaceName": name, "type": namespace_type });
        if let Some(workflows) = workflows {
            body["idMappingWorkflowProperties"] = workflows;
        }
        let (status, created) = emulator
            .entity_resolution("POST", "/idnamespaces", Some(body))
            .await;
        assert_eq!(
            status, 200,
            "CreateIdNamespace({name:?}) answered {created}"
        );
        at(&created, "/idNamespaceArn").to_string()
    }

    /// The create request associating `arn` under `name`.
    fn association(name: &str, arn: &str) -> Value {
        json!({
            "name": name,
            "inputReferenceConfig": {
                "inputReferenceArn": arn,
                "manageResourcePolicies": true,
            },
        })
    }

    /// The associations the collaboration-scoped listing serves, by id.
    async fn listed(emulator: &Emulator, collaboration_id: &str) -> Vec<Value> {
        let (status, body) = emulator
            .cleanrooms(
                "GET",
                &format!("/collaborations/{collaboration_id}/idnamespaceassociations"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "ListCollaborationIdNamespaceAssociations answered {body}"
        );
        body.pointer("/collaborationIdNamespaceAssociationSummaries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// RULE: a create whose reference names a resource of another service that does not
    /// exist is refused with the not-found that service's read answers — HTTP 404,
    /// `ResourceNotFoundException`, naming the ARN and the read it was resolved by — and
    /// nothing is stored for it. The rows span the ways an ARN can name no namespace: a name
    /// nothing created, and the ARN of a namespace that DOES exist with another region or
    /// another account in it.
    #[tokio::test]
    async fn a_reference_to_a_namespace_that_does_not_exist_is_refused() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "missing-namespace").await;
        let held = id_namespace(&emulator, "people-held", "SOURCE", None).await;

        let rows: [(&str, String); 4] = [
            (
                "a namespace name nothing created",
                held.replace("people-held", "absent-people"),
            ),
            (
                "a mistyped namespace name",
                held.replace("people-held", "people-held-2"),
            ),
            (
                "the held namespace's ARN in another region",
                held.replace("us-east-1", "eu-west-1"),
            ),
            (
                "the held namespace's ARN in another account",
                held.replace(::engine::emulator_account_id(), "210987654321"),
            ),
        ];

        for (label, arn) in rows {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association("people-link", &arn)),
                )
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected = super::referenced_resource_not_found_message(
                &arn,
                super::ID_NAMESPACE_READ_ACTION,
            );
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                emulator
                    .store()
                    .lock()
                    .id_namespace_associations
                    .is_empty(),
                "case {label:?}: a refused create must store nothing"
            );
            assert!(
                listed(&emulator, &collaboration_id).await.is_empty(),
                "case {label:?}: a refused create must leave the collaboration with no \
                 associations"
            );
        }
    }

    /// One row of the resolving-reference table: the namespace to create in Entity
    /// Resolution and the properties the association must then report for it.
    struct Held {
        label: &'static str,
        namespace: &'static str,
        namespace_type: &'static str,
        workflows: Option<Value>,
        supported: Vec<&'static str>,
    }

    /// RULE: a create whose reference resolves stores the association and reports the
    /// REFERENCED namespace's own properties, and every read of the collaboration serves
    /// that stored record. The rows span the namespace type catalog and the ID mapping
    /// workflow forms a namespace can declare (none, rule-based, provider-based).
    #[tokio::test]
    async fn a_reference_that_resolves_is_associated_and_read_back() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "held-namespaces").await;

        let rows = [
            Held {
                label: "a source namespace declaring no workflow",
                namespace: "people-source",
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
                workflows: None,
                supported: vec![],
            },
            Held {
                label: "a target namespace declaring a rule-based workflow",
                namespace: "people-target",
                namespace_type: ALL_ID_NAMESPACE_TYPES[1],
                workflows: Some(json!([{ "idMappingType": ALL_ID_MAPPING_TYPES[0] }])),
                supported: vec![ALL_ID_MAPPING_TYPES[0]],
            },
            Held {
                label: "a source namespace declaring a provider workflow",
                namespace: "people-provider",
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
                workflows: Some(json!([{
                    "idMappingType": ALL_ID_MAPPING_TYPES[1],
                    "providerProperties": {
                        "providerServiceArn":
                            "arn:aws:entityresolution:us-east-1::providerservice/Tester/Match",
                    },
                }])),
                supported: vec![ALL_ID_MAPPING_TYPES[1]],
            },
        ];

        let mut created: Vec<(String, String)> = Vec::new();
        for row in rows {
            let Held {
                label,
                namespace,
                namespace_type,
                workflows,
                supported,
            } = row;
            let arn = id_namespace(&emulator, namespace, namespace_type, workflows).await;
            let name = format!("link-to-{namespace}");
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association(&name, &arn)),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {answered}"
            );
            for (pointer, expected) in [
                ("/idNamespaceAssociation/name", name.as_str()),
                ("/idNamespaceAssociation/membershipId", membership_id.as_str()),
                (
                    "/idNamespaceAssociation/collaborationId",
                    collaboration_id.as_str(),
                ),
                (
                    "/idNamespaceAssociation/inputReferenceConfig/inputReferenceArn",
                    arn.as_str(),
                ),
                (
                    "/idNamespaceAssociation/inputReferenceProperties/idNamespaceType",
                    namespace_type,
                ),
            ] {
                let answered_value = at(&answered, pointer);
                assert_eq!(
                    answered_value, expected,
                    "case {label:?}: expected {pointer} to be {expected:?}, got \
                     {answered_value:?}"
                );
            }
            // The supported workflows are the referenced namespace's own, one entry per
            // workflow it declares, each carried as the JSON text of that declaration.
            let reported: Vec<String> = answered
                .pointer("/idNamespaceAssociation/inputReferenceProperties/idMappingWorkflowsSupported")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| {
                            let text = entry.as_str().unwrap_or("<not JSON text>");
                            let parsed: Value =
                                serde_json::from_str(text).unwrap_or(Value::Null);
                            at(&parsed, "/idMappingType").to_string()
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                reported, supported,
                "case {label:?}: expected the supported workflows to be {supported:?}, got \
                 {reported:?}"
            );

            // Read back through the collaboration-scoped read.
            let id = at(&answered, "/idNamespaceAssociation/id").to_string();
            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/idnamespaceassociations/{id}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetCollaborationIdNamespaceAssociation answered {read}"
            );
            for (pointer, expected) in [
                ("/collaborationIdNamespaceAssociation/id", id.as_str()),
                ("/collaborationIdNamespaceAssociation/name", name.as_str()),
                (
                    "/collaborationIdNamespaceAssociation/inputReferenceConfig/inputReferenceArn",
                    arn.as_str(),
                ),
                (
                    "/collaborationIdNamespaceAssociation/creatorAccountId",
                    ::engine::emulator_account_id(),
                ),
                (
                    "/collaborationIdNamespaceAssociation/arn",
                    at(&answered, "/idNamespaceAssociation/arn"),
                ),
            ] {
                let read_value = at(&read, pointer);
                assert_eq!(
                    read_value, expected,
                    "case {label:?}: expected {pointer} to be {expected:?}, got {read_value:?}"
                );
            }
            created.push((id, name));
        }

        // The listing serves every stored association of the collaboration, in creation
        // order, and nothing else.
        let summaries = listed(&emulator, &collaboration_id).await;
        let served: Vec<(String, String)> = summaries
            .iter()
            .map(|summary| (at(summary, "/id").to_string(), at(summary, "/name").to_string()))
            .collect();
        assert_eq!(
            served, created,
            "expected the listing to serve {created:?}, got {served:?}"
        );

        // The name identifies an association within its membership: a repeat create under
        // one is the conflict, not a second resource.
        let (id, name) = created[0].clone();
        let arn = at(&summaries[0], "/inputReferenceConfig/inputReferenceArn").to_string();
        let (status, answered) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association(&name, &arn)),
            )
            .await;
        assert_eq!(
            status, 409,
            "a repeat create under {name:?} must conflict, got {status}: {answered}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "ConflictException",
            "expected ConflictException, got {code:?}"
        );
        let stated = error_message(&answered);
        let expected = super::id_namespace_association_exists_message(&id, &membership_id);
        assert_eq!(
            stated, expected,
            "expected {expected:?}, got {stated:?}"
        );
        assert_eq!(
            listed(&emulator, &collaboration_id).await.len(),
            created.len(),
            "a refused repeat create must store nothing"
        );
    }

    /// RULE: an association is a sub-resource of ONE membership, so it is not reachable
    /// once that membership is gone: deleting the membership takes its associations, their
    /// order and their tags with it, rather than leaving a record a listing would still
    /// serve.
    #[tokio::test]
    async fn the_associations_of_a_deleted_membership_go_with_it() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "deleted-membership").await;
        let arn = id_namespace(&emulator, "people-held", "SOURCE", None).await;

        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association("people-link", &arn)),
            )
            .await;
        assert_eq!(status, 200, "CreateIdNamespaceAssociation answered {created}");
        let association_arn = at(&created, "/idNamespaceAssociation/arn").to_string();
        assert_eq!(
            listed(&emulator, &collaboration_id).await.len(),
            1,
            "the created association must be the one listed"
        );

        // The creator's own membership cannot be deleted while its collaboration is live,
        // so the collaboration goes first.
        let (status, answered) = emulator
            .cleanrooms("DELETE", &format!("/collaborations/{collaboration_id}"), None)
            .await;
        assert_eq!(status, 204, "DeleteCollaboration answered {status}: {answered}");
        let (status, answered) = emulator
            .cleanrooms("DELETE", &format!("/memberships/{membership_id}"), None)
            .await;
        assert_eq!(status, 204, "DeleteMembership answered {status}: {answered}");

        let store = emulator.store();
        let store = store.lock();
        assert!(
            store.id_namespace_associations.is_empty()
                && store.id_namespace_association_order.is_empty()
                && store.id_namespace_association_by_name.is_empty(),
            "the association of a deleted membership must leave no record behind"
        );
        assert!(
            !store.tags.contains_key(&association_arn),
            "the association's tag entry must go with it"
        );
        assert!(
            !store.holds_resource_at_arn(&association_arn),
            "no resource may be held at {association_arn} once its membership is gone"
        );
    }

    /// RULE: a membership the caller holds no record of names no collaboration to associate
    /// into, so the create is refused with the membership not-found and stores nothing —
    /// and the collaboration-scoped reads of an association no create minted answer their
    /// own not-found.
    #[tokio::test]
    async fn an_unknown_membership_or_association_is_refused() {
        let emulator = Emulator::new();
        let (collaboration_id, _) =
            collaboration_and_membership(&emulator, "unknown-handles").await;
        let held = id_namespace(&emulator, "people-held", "TARGET", None).await;

        for membership_id in [
            "00000000-0000-0000-0000-000000000000",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
        ] {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association("people-link", &held)),
                )
                .await;
            assert_eq!(
                status, 404,
                "case {membership_id:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {membership_id:?}: expected ResourceNotFoundException, got {code:?}"
            );
        }

        for association_id in [
            "00000000-0000-0000-0000-000000000000",
            "0123456f-89ab-cdef-0123-456789abcdef",
        ] {
            let (status, answered) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/idnamespaceassociations/\
                         {association_id}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 404,
                "case {association_id:?}: expected HTTP 404, got {status}: {answered}"
            );
            let stated = error_message(&answered);
            let expected = super::id_namespace_association_not_found_in_collaboration_message(
                association_id,
                &collaboration_id,
            );
            assert_eq!(
                stated, expected,
                "case {association_id:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// One row of the create table: what the caller sends, and the namespace its reference
    /// resolves to.
    struct Create {
        label: &'static str,
        name: String,
        description: Option<String>,
        /// `IdMappingConfig$allowUseAsDimensionColumn`, or `None` to send no
        /// `idMappingConfig` member at all.
        allow_use_as_dimension_column: Option<bool>,
        manage_resource_policies: bool,
        namespace: &'static str,
        namespace_type: &'static str,
        tags: Vec<(&'static str, &'static str)>,
    }

    /// The form the model's `IdNamespaceAssociationIdentifier` declares
    /// (`smithy_query(query="shape",shape="IdNamespaceAssociation")`, member `id`) is the
    /// `UUID` form every identifier of this service carries, so the one harness check for
    /// it is used here rather than a second copy.
    use crate::state::test_emulator::is_model_uuid;

    /// RULE: a create persists ONE record holding what the caller sent (the name, the
    /// optional description and ID mapping configuration, the input reference configuration
    /// and the tags) beside the identity the service mints for it (an id of the modelled
    /// form, an ARN nested in the membership's, and one create instant as both `createTime`
    /// and `updateTime`), and the response is that stored record rather than values computed
    /// beside it.
    ///
    /// The rows span what the rule generalises over: which optional members the request
    /// carries, both values of the mapping configuration's boolean, the name length bounds
    /// the model declares (1..100) and the number of tags (none, one, several).
    #[tokio::test]
    async fn a_create_records_what_the_caller_sent_and_what_the_service_mints() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "recorded-creates").await;
        let (membership_arn, collaboration_arn) = {
            let store = emulator.store();
            let store = store.lock();
            let held = store
                .memberships
                .get(&membership_id)
                .expect("the membership the create is made under");
            (held.arn.clone(), held.collaboration_arn.clone())
        };

        let rows = [
            Create {
                label: "no optional member, the shortest name the model admits",
                name: "a".to_string(),
                description: None,
                allow_use_as_dimension_column: None,
                manage_resource_policies: true,
                namespace: "people-plain",
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
                tags: vec![],
            },
            Create {
                label: "a description, a dimension-column mapping config and one tag",
                name: "people link".to_string(),
                description: Some("the partner's people namespace".to_string()),
                allow_use_as_dimension_column: Some(true),
                manage_resource_policies: false,
                namespace: "people-described",
                namespace_type: ALL_ID_NAMESPACE_TYPES[1],
                tags: vec![("team", "analytics")],
            },
            Create {
                label: "the longest name and description the model admits, several tags",
                name: "n".repeat(100),
                description: Some("d".repeat(255)),
                allow_use_as_dimension_column: Some(false),
                manage_resource_policies: true,
                namespace: "people-bounded",
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
                tags: vec![("team", "science"), ("tier", "gold"), ("owner", "partner")],
            },
        ];

        let mut minted_ids: Vec<String> = Vec::new();
        for row in rows {
            let Create {
                label,
                name,
                description,
                allow_use_as_dimension_column,
                manage_resource_policies,
                namespace,
                namespace_type,
                tags,
            } = row;
            let referenced = id_namespace(&emulator, namespace, namespace_type, None).await;

            let mut body = json!({
                "name": name,
                "inputReferenceConfig": {
                    "inputReferenceArn": referenced,
                    "manageResourcePolicies": manage_resource_policies,
                },
            });
            if let Some(description) = description.as_deref() {
                body["description"] = json!(description);
            }
            if let Some(allow) = allow_use_as_dimension_column {
                body["idMappingConfig"] = json!({ "allowUseAsDimensionColumn": allow });
            }
            if !tags.is_empty() {
                body["tags"] = Value::Object(
                    tags.iter()
                        .map(|(key, value)| ((*key).to_string(), json!(value)))
                        .collect(),
                );
            }

            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(body),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {answered}"
            );

            let id = at(&answered, "/idNamespaceAssociation/id").to_string();
            assert!(
                is_model_uuid(&id),
                "case {label:?}: expected a minted id in the modelled UUID form, got {id:?}"
            );
            let reported_arn = at(&answered, "/idNamespaceAssociation/arn").to_string();
            let nested = super::id_namespace_association_arn(REGION, &membership_id, &id);
            assert_eq!(
                reported_arn, nested,
                "case {label:?}: expected the ARN {nested:?}, got {reported_arn:?}"
            );

            for (pointer, expected) in [
                ("/idNamespaceAssociation/name", name.as_str()),
                ("/idNamespaceAssociation/membershipId", membership_id.as_str()),
                ("/idNamespaceAssociation/membershipArn", membership_arn.as_str()),
                (
                    "/idNamespaceAssociation/collaborationId",
                    collaboration_id.as_str(),
                ),
                (
                    "/idNamespaceAssociation/collaborationArn",
                    collaboration_arn.as_str(),
                ),
                (
                    "/idNamespaceAssociation/inputReferenceConfig/inputReferenceArn",
                    referenced.as_str(),
                ),
            ] {
                let answered_value = at(&answered, pointer);
                assert_eq!(
                    answered_value, expected,
                    "case {label:?}: expected {pointer} to be {expected:?}, got \
                     {answered_value:?}"
                );
            }

            let managed = answered
                .pointer("/idNamespaceAssociation/inputReferenceConfig/manageResourcePolicies")
                .and_then(Value::as_bool);
            assert_eq!(
                managed,
                Some(manage_resource_policies),
                "case {label:?}: expected manageResourcePolicies to be \
                 {manage_resource_policies:?}, got {managed:?}"
            );

            let reported_description = answered
                .pointer("/idNamespaceAssociation/description")
                .and_then(Value::as_str);
            assert_eq!(
                reported_description,
                description.as_deref(),
                "case {label:?}: expected the description {:?}, got {reported_description:?}",
                description.as_deref()
            );

            // An absent `idMappingConfig` stays absent: the member is optional, so a create
            // that sent none reports none rather than a configuration nothing asked for.
            let reported_config = answered.pointer("/idNamespaceAssociation/idMappingConfig");
            assert_eq!(
                reported_config.is_some(),
                allow_use_as_dimension_column.is_some(),
                "case {label:?}: expected an idMappingConfig only when one was sent, got \
                 {reported_config:?}"
            );
            let reported_allow = answered
                .pointer("/idNamespaceAssociation/idMappingConfig/allowUseAsDimensionColumn")
                .and_then(Value::as_bool);
            assert_eq!(
                reported_allow, allow_use_as_dimension_column,
                "case {label:?}: expected allowUseAsDimensionColumn to be \
                 {allow_use_as_dimension_column:?}, got {reported_allow:?}"
            );

            // One instant: nothing has updated the association yet, so its two timestamps
            // are the create's own.
            let created_at = answered
                .pointer("/idNamespaceAssociation/createTime")
                .and_then(Value::as_f64);
            let updated_at = answered
                .pointer("/idNamespaceAssociation/updateTime")
                .and_then(Value::as_f64);
            assert!(
                created_at.is_some() && created_at == updated_at,
                "case {label:?}: expected one create instant as both timestamps, got \
                 createTime {created_at:?} and updateTime {updated_at:?}"
            );

            {
                let store = emulator.store();
                let store = store.lock();
                let held = store
                    .id_namespace_associations
                    .get(&id)
                    .unwrap_or_else(|| panic!("case {label:?}: nothing stored under {id}"));
                assert_eq!(
                    held.association.arn, reported_arn,
                    "case {label:?}: expected the stored ARN {reported_arn:?}, got {:?}",
                    held.association.arn
                );
                assert_eq!(
                    held.association.name, name,
                    "case {label:?}: expected the stored name {name:?}, got {:?}",
                    held.association.name
                );
                assert_eq!(
                    held.association.description,
                    description,
                    "case {label:?}: expected the stored description {description:?}, got {:?}",
                    held.association.description
                );
                assert_eq!(
                    held.creator_account_id,
                    ::engine::emulator_account_id(),
                    "case {label:?}: expected the creating account {:?}, got {:?}",
                    ::engine::emulator_account_id(),
                    held.creator_account_id
                );
                let indexed = store
                    .id_namespace_association_named(&membership_id, &name)
                    .map(|held| held.association.id.clone());
                assert_eq!(
                    indexed.as_deref(),
                    Some(id.as_str()),
                    "case {label:?}: expected the membership's name index to hold {id:?}, got \
                     {indexed:?}"
                );

                // The tags a create carried are kept under the association's ARN, in the
                // one entry the tagging operations read and write. They are checked there
                // rather than through `ListTagsForResource`, whose `resourceArn` the model
                // caps at 100 characters — shorter than the ARN an association of a
                // membership gets, so no tag request can address one.
                let expected_tags: BTreeMap<String, String> = tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect();
                let stored_tags: BTreeMap<String, String> = store
                    .tags
                    .get(&reported_arn)
                    .map(|held| {
                        held.iter()
                            .map(|(key, value)| (key.clone(), value.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                assert_eq!(
                    stored_tags, expected_tags,
                    "case {label:?}: expected the tags {expected_tags:?}, got {stored_tags:?}"
                );
            }

            minted_ids.push(id);
        }

        let distinct: BTreeSet<&String> = minted_ids.iter().collect();
        assert_eq!(
            distinct.len(),
            minted_ids.len(),
            "each create mints its own id, got {minted_ids:?}"
        );
    }

    /// Every member the modelled `IdNamespaceAssociation` shape declares except
    /// `updateTime`, which every successful update restamps
    /// (`smithy_query(query="shape",shape="IdNamespaceAssociation")`). A row below asserts
    /// that each of these either carries the value the request sent for it or is untouched.
    const ID_NAMESPACE_ASSOCIATION_MEMBERS: [&str; 12] = [
        "id",
        "arn",
        "membershipId",
        "membershipArn",
        "collaborationId",
        "collaborationArn",
        "name",
        "description",
        "createTime",
        "inputReferenceConfig",
        "inputReferenceProperties",
        "idMappingConfig",
    ];

    /// The create request a row starts from: the reference under `name`, plus every member
    /// an update can later replace, so a row that omits one is asserted against a stored
    /// value rather than against nothing.
    fn seeded_association(name: &str, arn: &str) -> Value {
        let mut body = association(name, arn);
        body["description"] = json!("the namespace as first associated");
        body["idMappingConfig"] = json!({ "allowUseAsDimensionColumn": false });
        body
    }

    /// Associate `arn` under `name` and answer `(id, the created association)`.
    async fn seed(emulator: &Emulator, membership_id: &str, name: &str, arn: &str) -> (String, Value) {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(seeded_association(name, arn)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateIdNamespaceAssociation answered {status}: {created}"
        );
        let association = created["idNamespaceAssociation"].clone();
        let id = at(&created, "/idNamespaceAssociation/id").to_string();
        (id, association)
    }

    /// `PATCH /memberships/{membershipIdentifier}/idnamespaceassociations/{idNamespaceAssociationIdentifier}`
    /// — the `UpdateIdNamespaceAssociation` binding
    /// (`smithy_query(query="operation",operation="UpdateIdNamespaceAssociation")`).
    async fn update_association(
        emulator: &Emulator,
        membership_id: &str,
        id: &str,
        body: Value,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "PATCH",
                &format!("/memberships/{membership_id}/idnamespaceassociations/{id}"),
                Some(body),
            )
            .await
    }

    /// `GET /memberships/{membershipIdentifier}/idnamespaceassociations/{idNamespaceAssociationIdentifier}`
    /// — the `GetIdNamespaceAssociation` binding.
    async fn read_association(emulator: &Emulator, membership_id: &str, id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/idnamespaceassociations/{id}"),
                None,
            )
            .await
    }

    /// The epoch-seconds value one of an association's timestamp members carries.
    fn timestamp(association: &Value, member: &str, case: &str) -> f64 {
        association[member].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: {member} must be a timestamp, got {association}")
        })
    }

    /// One row of the PATCH table: the update body, and the members it must replace.
    struct UpdateCase {
        label: &'static str,
        update: Value,
        /// `IdNamespaceAssociation` member -> the value it must carry after the update.
        /// Every other member must equal the created record.
        expected: Vec<(&'static str, Value)>,
    }

    /// RULE: an update of an ID namespace association is a PATCH over the stored record —
    /// each member the request carries replaces the stored one, each it omits is left
    /// exactly as stored, `updateTime` is restamped, and the response is the record every
    /// later read serves, through the membership and through the collaboration.
    ///
    /// The rows vary what the rule generalises over: which member the request carries, how
    /// many at once, and the value it carries — both values of
    /// `IdMappingConfig$allowUseAsDimensionColumn` (a two-value member, so the rows span
    /// it), and the name and description at the bounds their modelled `length` constraints
    /// publish (`GenericResourceName` 1..100, `ResourceDescription` ..255).
    #[tokio::test]
    async fn an_update_replaces_the_members_it_carries_and_leaves_the_rest() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "association-updates").await;
        let arn = id_namespace(&emulator, "people-updated", "SOURCE", None).await;

        let cases = vec![
            UpdateCase {
                label: "an update carrying no member at all",
                update: json!({}),
                expected: vec![],
            },
            UpdateCase {
                label: "the name alone",
                update: json!({ "name": "renamed-link" }),
                expected: vec![("name", json!("renamed-link"))],
            },
            UpdateCase {
                label: "the description alone",
                update: json!({ "description": "the namespace after the rename" }),
                expected: vec![("description", json!("the namespace after the rename"))],
            },
            UpdateCase {
                label: "allowUseAsDimensionColumn flipped to true",
                update: json!({ "idMappingConfig": { "allowUseAsDimensionColumn": true } }),
                expected: vec![(
                    "idMappingConfig",
                    json!({ "allowUseAsDimensionColumn": true }),
                )],
            },
            UpdateCase {
                label: "allowUseAsDimensionColumn restated as false",
                update: json!({ "idMappingConfig": { "allowUseAsDimensionColumn": false } }),
                expected: vec![(
                    "idMappingConfig",
                    json!({ "allowUseAsDimensionColumn": false }),
                )],
            },
            UpdateCase {
                label: "every updatable member at once",
                update: json!({
                    "name": "fully-revised-link",
                    "description": "revised everywhere",
                    "idMappingConfig": { "allowUseAsDimensionColumn": true },
                }),
                expected: vec![
                    ("name", json!("fully-revised-link")),
                    ("description", json!("revised everywhere")),
                    (
                        "idMappingConfig",
                        json!({ "allowUseAsDimensionColumn": true }),
                    ),
                ],
            },
            UpdateCase {
                label: "a description emptied to the empty string",
                update: json!({ "description": "" }),
                expected: vec![("description", json!(""))],
            },
            UpdateCase {
                label: "a name at the one-character minimum",
                update: json!({ "name": "a" }),
                expected: vec![("name", json!("a"))],
            },
            UpdateCase {
                label: "a name at the hundred-character maximum",
                update: json!({ "name": "n".repeat(100) }),
                expected: vec![("name", json!("n".repeat(100)))],
            },
            UpdateCase {
                label: "a description at the 255-character maximum",
                update: json!({ "description": "d".repeat(255) }),
                expected: vec![("description", json!("d".repeat(255)))],
            },
        ];

        for (row, case) in cases.into_iter().enumerate() {
            let label = case.label;
            let (id, created) = seed(&emulator, &membership_id, &format!("link-{row}"), &arn).await;

            let (status, answered) =
                update_association(&emulator, &membership_id, &id, case.update).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected UpdateIdNamespaceAssociation 200, got {status}: \
                 {answered}"
            );
            let updated = answered["idNamespaceAssociation"].clone();

            for member in ID_NAMESPACE_ASSOCIATION_MEMBERS {
                let expected = case
                    .expected
                    .iter()
                    .find(|(name, _)| *name == member)
                    .map(|(_, value)| value.clone());
                match expected {
                    Some(expected) => assert_eq!(
                        updated[member],
                        expected,
                        "case {label:?}: {member} must carry the updated value, got {:?}",
                        updated.get(member)
                    ),
                    None => assert_eq!(
                        updated.get(member),
                        created.get(member),
                        "case {label:?}: {member} was not in the request so it must be \
                         unchanged, got {:?}",
                        updated.get(member)
                    ),
                }
            }

            let created_at = timestamp(&updated, "createTime", label);
            let updated_at = timestamp(&updated, "updateTime", label);
            assert!(
                updated_at >= created_at,
                "case {label:?}: updateTime must not precede createTime, got {updated_at} < \
                 {created_at}"
            );

            // Round trip: the membership-scoped read reports exactly what the update
            // persisted.
            let (status, read) = read_association(&emulator, &membership_id, &id).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected GetIdNamespaceAssociation 200, got {status}: {read}"
            );
            assert_eq!(
                read["idNamespaceAssociation"], updated,
                "case {label:?}: the read must report the updated association, got {}",
                read["idNamespaceAssociation"]
            );

            // And so does the collaboration-scoped projection of the same record: a rename
            // is visible to every party of the collaboration, not only through the
            // membership that made it.
            let (status, through_collaboration) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/collaborations/{collaboration_id}/idnamespaceassociations/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected GetCollaborationIdNamespaceAssociation 200, got \
                 {status}: {through_collaboration}"
            );
            for member in ["name", "description", "idMappingConfig", "updateTime"] {
                let projected =
                    through_collaboration["collaborationIdNamespaceAssociation"][member].clone();
                assert_eq!(
                    projected, updated[member],
                    "case {label:?}: the collaboration-scoped {member} must be the updated \
                     one {:?}, got {projected:?}",
                    updated[member]
                );
            }

            // The listing serves the same updated record.
            let summaries = listed(&emulator, &collaboration_id).await;
            let listed_names: Vec<&str> = summaries
                .iter()
                .filter(|summary| at(summary, "/id") == id)
                .map(|summary| at(summary, "/name"))
                .collect();
            assert_eq!(
                listed_names,
                vec![updated["name"].as_str().unwrap_or_default()],
                "case {label:?}: the listing must serve the updated name once, got \
                 {listed_names:?}"
            );
        }
    }

    /// RULE: an update addresses an association UNDER the membership that holds it, so a
    /// pair that names none is refused with the not-found of the resource that resolved to
    /// nothing — the membership when the membership is unknown, the association otherwise —
    /// and nothing is written.
    #[tokio::test]
    async fn an_update_of_an_association_the_membership_does_not_hold_is_refused() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "update-misses").await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "update-misses-other").await;
        let arn = id_namespace(&emulator, "people-missed", "TARGET", None).await;
        let (id, created) = seed(&emulator, &membership_id, "held-link", &arn).await;

        // Both identifiers in every row satisfy the modelled patterns (36 lowercase-hex
        // characters), so the refusal comes from the handler's state lookup rather than
        // from constraint validation.
        let absent_membership = "00000000-0000-0000-0000-000000000000";
        let absent_association = "ffffffff-ffff-ffff-ffff-ffffffffffff";
        let rows: [(&str, String, String, &str); 4] = [
            (
                "an association id nothing created",
                membership_id.clone(),
                absent_association.to_string(),
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
            ),
            (
                "an association of another membership",
                other_membership_id.clone(),
                id.clone(),
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
            ),
            (
                "a membership nothing created",
                absent_membership.to_string(),
                id.clone(),
                crate::state::RESOURCE_TYPE_MEMBERSHIP,
            ),
            (
                "a membership nothing created and an association nothing created",
                absent_membership.to_string(),
                absent_association.to_string(),
                crate::state::RESOURCE_TYPE_MEMBERSHIP,
            ),
        ];

        for (label, membership, association_id, resource_type) in rows {
            let (status, answered) = update_association(
                &emulator,
                &membership,
                &association_id,
                json!({ "name": "renamed-by-a-miss" }),
            )
            .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let reported_type = at(&answered, "/resourceType");
            assert_eq!(
                reported_type, resource_type,
                "case {label:?}: expected resourceType {resource_type:?}, got {reported_type:?}"
            );
            let stated = error_message(&answered);
            let expected = if resource_type == crate::state::RESOURCE_TYPE_MEMBERSHIP {
                crate::state::membership_not_found_message(
                    &membership,
                    ::engine::emulator_account_id(),
                )
            } else {
                super::id_namespace_association_not_found_message(&association_id, &membership)
            };
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );

            // The refused update wrote nothing: the stored association is the created one.
            let (status, read) = read_association(&emulator, &membership_id, &id).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the held association must still read back, got {status}: {read}"
            );
            assert_eq!(
                read["idNamespaceAssociation"], created,
                "case {label:?}: a refused update must leave the association untouched, got {}",
                read["idNamespaceAssociation"]
            );
        }
    }

    /// RULE: the name identifies an association within its membership, so a rename moves
    /// that label with it — the name it no longer carries is free for a new association,
    /// and the name it now carries is the one a repeat create collides with.
    #[tokio::test]
    async fn a_rename_moves_the_name_a_create_collides_with() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "rename-index").await;
        let arn = id_namespace(&emulator, "people-renamed", "SOURCE", None).await;
        let (id, _) = seed(&emulator, &membership_id, "first-name", &arn).await;

        let (status, answered) = update_association(
            &emulator,
            &membership_id,
            &id,
            json!({ "name": "second-name" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "the rename must be accepted, got {status}: {answered}"
        );

        // The name it no longer carries names nothing, so a create may take it.
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association("first-name", &arn)),
            )
            .await;
        assert_eq!(
            status, 200,
            "the freed name must be available to a create, got {status}: {created}"
        );

        // The name it now carries is the one a create collides with, reported against the
        // RENAMED association's id.
        let (status, answered) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association("second-name", &arn)),
            )
            .await;
        assert_eq!(
            status, 409,
            "a create under the new name must conflict, got {status}: {answered}"
        );
        let stated = error_message(&answered);
        let expected = super::id_namespace_association_exists_message(&id, &membership_id);
        assert_eq!(
            stated, expected,
            "expected the conflict to name the renamed association: {expected:?}, got {stated:?}"
        );
    }

    /// RULE: a value outside a modelled constraint is refused before the handler runs, so
    /// the request changes nothing. The rows take the name and the description one step
    /// past each bound their `length` constraints publish (`GenericResourceName` 1..100,
    /// `ResourceDescription` ..255).
    #[tokio::test]
    async fn an_update_outside_a_modelled_bound_is_refused_and_writes_nothing() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "update-bounds").await;
        let arn = id_namespace(&emulator, "people-bounded", "SOURCE", None).await;
        let (id, created) = seed(&emulator, &membership_id, "bounded-link", &arn).await;

        let rows: [(&str, Value); 3] = [
            ("a name below the one-character minimum", json!({ "name": "" })),
            (
                "a name past the hundred-character maximum",
                json!({ "name": "n".repeat(101) }),
            ),
            (
                "a description past the 255-character maximum",
                json!({ "description": "d".repeat(256) }),
            ),
        ];

        for (label, update) in rows {
            let (status, answered) =
                update_association(&emulator, &membership_id, &id, update).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ValidationException",
                "case {label:?}: expected ValidationException, got {code:?}"
            );

            let (_, read) = read_association(&emulator, &membership_id, &id).await;
            assert_eq!(
                read["idNamespaceAssociation"], created,
                "case {label:?}: a refused update must leave the association untouched, got {}",
                read["idNamespaceAssociation"]
            );
        }
    }

    /// One row of the echoed-document table: the ID mapping workflows the referenced
    /// namespace declares, which every association view must then report unchanged.
    struct Declared {
        label: &'static str,
        namespace: &'static str,
        /// `None` for a namespace that declares no workflow at all.
        workflows: Option<Value>,
    }

    /// The `idMappingWorkflowsSupported` entries a response carries at `pointer`.
    fn workflows_supported(body: &Value, pointer: &str) -> Value {
        body.pointer(&format!("{pointer}/inputReferenceProperties/idMappingWorkflowsSupported"))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// Assert that the members of `declared` that `text` carries appear in `text` in the
    /// order `declared` lists them — the order the shape declaring them declares them in.
    fn assert_members_in_order(text: &str, declared: &[&str], label: &str, view: &str) {
        let mut previous: Option<(&str, usize)> = None;
        for member in declared {
            let Some(found) = text.find(&format!("\"{member}\":")) else {
                continue;
            };
            if let Some((earlier, earlier_at)) = previous {
                assert!(
                    earlier_at < found,
                    "case {label:?}: {view} must carry {earlier:?} before {member:?}, got \
                     {text:?}"
                );
            }
            previous = Some((member, found));
        }
    }

    /// RULE: `inputReferenceProperties.idMappingWorkflowsSupported` is a list of opaque
    /// documents, so each entry carries the referenced namespace's declared ID mapping
    /// workflow WHOLE — as the JSON text of that declaration, every member it holds, nested
    /// and ordered as the shapes that define it declare them — in every view of the
    /// association, rather than a re-minted projection of some of its members.
    /// The rows span the forms a declaration takes: none, rule-based (one rule, and several
    /// rules with several matching keys), provider-based with an opaque provider
    /// configuration, and a declaration carrying only some of its optional members. A
    /// namespace declares at most one workflow
    /// (`smithy_query(query="operation",operation="GetIdNamespace")`:
    /// `idMappingWorkflowProperties` has length 1..1), so a row declares one or none.
    #[tokio::test]
    async fn the_referenced_workflow_document_is_echoed_whole() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "echoed-workflows").await;

        let rows = [
            Declared {
                label: "a namespace declaring no workflow",
                namespace: "people-bare",
                workflows: None,
            },
            Declared {
                label: "one rule-based workflow",
                namespace: "people-one-rule",
                workflows: Some(json!([{
                    "idMappingType": "RULE_BASED",
                    "ruleBasedProperties": {
                        "rules": [{ "ruleName": "email-exact", "matchingKeys": ["email"] }],
                        "ruleDefinitionTypes": ["SOURCE"],
                        "attributeMatchingModel": "ONE_TO_ONE",
                        "recordMatchingModels": ["ONE_SOURCE_TO_ONE_TARGET"],
                    },
                }])),
            },
            Declared {
                label: "a rule-based workflow of several rules and several matching keys",
                namespace: "people-many-rules",
                workflows: Some(json!([{
                    "idMappingType": "RULE_BASED",
                    "ruleBasedProperties": {
                        "rules": [
                            {
                                "ruleName": "name and address",
                                "matchingKeys": ["name", "address", "postal"],
                            },
                            { "ruleName": "phone", "matchingKeys": ["phone"] },
                        ],
                        "ruleDefinitionTypes": ["SOURCE", "TARGET"],
                        "attributeMatchingModel": "MANY_TO_MANY",
                        "recordMatchingModels": [
                            "MANY_SOURCE_TO_ONE_TARGET",
                            "ONE_SOURCE_TO_ONE_TARGET",
                        ],
                    },
                }])),
            },
            Declared {
                label: "a provider workflow carrying an opaque provider configuration",
                namespace: "people-provider",
                workflows: Some(json!([{
                    "idMappingType": "PROVIDER",
                    "providerProperties": {
                        "providerServiceArn":
                            "arn:aws:entityresolution:us-east-1::providerservice/Tester/Match",
                        "providerConfiguration": { "intermediate": { "depth": 2 } },
                    },
                }])),
            },
            Declared {
                label: "a rule-based workflow declaring only its rules",
                namespace: "people-rules-only",
                workflows: Some(json!([{
                    "idMappingType": "RULE_BASED",
                    "ruleBasedProperties": {
                        "rules": [{ "ruleName": "email-exact", "matchingKeys": ["email"] }],
                    },
                }])),
            },
        ];

        for row in rows {
            let Declared {
                label,
                namespace,
                workflows,
            } = row;
            let arn = id_namespace(&emulator, namespace, "SOURCE", workflows.clone()).await;

            // What the namespace itself reports is the reference value: the association
            // echoes the OWNING service's record, not a copy kept beside it.
            let (status, held) = emulator
                .entity_resolution("GET", &format!("/idnamespaces/{namespace}"), None)
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetIdNamespace answered {status}: {held}"
            );
            let expected = held
                .get("idMappingWorkflowProperties")
                .cloned()
                .unwrap_or_else(|| json!([]));
            if let Some(declared) = workflows.as_ref() {
                assert_eq!(
                    &expected, declared,
                    "case {label:?}: the namespace must hold the declaration it was created \
                     with, got {expected}"
                );
            }

            let (status, created) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idnamespaceassociations"),
                    Some(association(&format!("link-to-{namespace}"), &arn)),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: CreateIdNamespaceAssociation answered {status}: {created}"
            );
            let id = at(&created, "/idNamespaceAssociation/id").to_string();

            let (status, read) = read_association(&emulator, &membership_id, &id).await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetIdNamespaceAssociation answered {status}: {read}"
            );
            let (status, collaboration_read) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/collaborations/{collaboration_id}/idnamespaceassociations/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetCollaborationIdNamespaceAssociation answered {status}: \
                 {collaboration_read}"
            );

            // Each entry is the workflow's JSON TEXT: parsed back it is exactly the
            // namespace's own declaration, with nothing dropped on the way.
            for (view, body, pointer) in [
                ("CreateIdNamespaceAssociation", &created, "/idNamespaceAssociation"),
                ("GetIdNamespaceAssociation", &read, "/idNamespaceAssociation"),
                (
                    "GetCollaborationIdNamespaceAssociation",
                    &collaboration_read,
                    "/collaborationIdNamespaceAssociation",
                ),
            ] {
                let reported = workflows_supported(body, pointer);
                let entries = reported.as_array().cloned().unwrap_or_else(|| {
                    panic!("case {label:?}: {view} reported {reported} for the supported workflows")
                });
                let texts: Vec<String> = entries
                    .iter()
                    .map(|entry| {
                        entry
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {label:?}: {view} must report each workflow as JSON \
                                     text, got {entry}"
                                )
                            })
                            .to_string()
                    })
                    .collect();
                let parsed: Vec<Value> = texts
                    .iter()
                    .map(|text| {
                        serde_json::from_str(text).unwrap_or_else(|error| {
                            panic!(
                                "case {label:?}: {view} reported {text:?}, which is not JSON \
                                 ({error})"
                            )
                        })
                    })
                    .collect();
                assert_eq!(
                    Value::Array(parsed),
                    expected,
                    "case {label:?}: expected {view} to report the namespace's own workflows \
                     {expected}, got {texts:?}"
                );
                // The members are nested and ordered as the shapes that define them
                // declare them, which is the form the document is carried in.
                for text in &texts {
                    assert_members_in_order(
                        text,
                        &["idMappingType", "ruleBasedProperties", "providerProperties"],
                        label,
                        view,
                    );
                    assert_members_in_order(
                        text,
                        &[
                            "rules",
                            "ruleDefinitionTypes",
                            "attributeMatchingModel",
                            "recordMatchingModels",
                        ],
                        label,
                        view,
                    );
                    assert_members_in_order(text, &["ruleName", "matchingKeys"], label, view);
                    assert_members_in_order(
                        text,
                        &["providerServiceArn", "providerConfiguration"],
                        label,
                        view,
                    );
                }
            }
        }
    }

    /// What AWS says when the ID namespace association a membership-scoped request addresses
    /// is not one that membership holds — the sentence the read, the update and the delete
    /// all report, with the association id and the membership id from the request path.
    fn expected_membership_miss(association_id: &str, membership_id: &str) -> String {
        format!(
            "The ID namespace association: {association_id} does not exist for membership: \
             {membership_id}. Confirm the ID namespace association exists and try again."
        )
    }

    /// The same sentence with the scope a COLLABORATION-scoped lookup was taken in: an
    /// association belongs to one collaboration, so the refusal names the collaboration the
    /// request addressed it through. Written out here rather than read from the module under
    /// test, because what it pins is the wording.
    fn expected_collaboration_miss(association_id: &str, collaboration_id: &str) -> String {
        format!(
            "The ID namespace association: {association_id} does not exist for collaboration: \
             {collaboration_id}. Confirm the ID namespace association exists and try again."
        )
    }

    /// RULE: a delete removes the association from the membership that holds it, so every
    /// later read of that resource reports it absent: the membership-scoped read answers
    /// HTTP 404 `ResourceNotFoundException` naming the association id and the membership
    /// from the request path, and neither listing serves it any more — exactly as for an id
    /// that was never stored or one belonging to another membership.
    #[tokio::test]
    async fn a_deleted_association_is_reported_absent_by_the_membership_scoped_read() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "deleted-association").await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "another-collaboration").await;
        let arn = id_namespace(&emulator, "people-held", "SOURCE", None).await;

        let (removed_id, _) = seed(&emulator, &membership_id, "removed-link", &arn).await;
        let (kept_id, _) = seed(&emulator, &membership_id, "kept-link", &arn).await;
        let removed_arn = emulator
            .store()
            .lock()
            .id_namespace_association_in(&membership_id, &removed_id)
            .map(|held| held.association.arn.clone())
            .expect("the association the test seeded");
        let (elsewhere_id, _) = seed(&emulator, &other_membership_id, "elsewhere-link", &arn).await;

        let (status, answered) = emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/idnamespaceassociations/{removed_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 204,
            "DeleteIdNamespaceAssociation must answer 204, got {status}: {answered}"
        );

        // Every id the membership does not hold is reported the same way: one a delete
        // removed, one that was never stored, and one stored under another membership.
        let rows: [(&str, &str); 4] = [
            ("the association a delete removed", removed_id.as_str()),
            (
                "a repeat delete of the removed association",
                removed_id.as_str(),
            ),
            (
                "an id the membership never held",
                "00000000-0000-0000-0000-000000000000",
            ),
            (
                "an association of another membership",
                elsewhere_id.as_str(),
            ),
        ];

        for (label, association_id) in rows {
            let (status, answered) = if label.starts_with("a repeat delete") {
                emulator
                    .cleanrooms(
                        "DELETE",
                        &format!(
                            "/memberships/{membership_id}/idnamespaceassociations/{association_id}"
                        ),
                        None,
                    )
                    .await
            } else {
                read_association(&emulator, &membership_id, association_id).await
            };
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected = expected_membership_miss(association_id, &membership_id);
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            let reported_id = at(&answered, "/resourceId");
            assert_eq!(
                reported_id, association_id,
                "case {label:?}: expected resourceId {association_id:?}, got {reported_id:?}"
            );
            let reported_type = at(&answered, "/resourceType");
            assert_eq!(
                reported_type,
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
                "case {label:?}: expected resourceType {:?}, got {reported_type:?}",
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION
            );
        }

        // The association the delete did not name is still served, by the read and by both
        // listings; the removed one is served by neither.
        let (status, kept) = read_association(&emulator, &membership_id, &kept_id).await;
        assert_eq!(
            status, 200,
            "the association the delete did not name must still be served, got {status}: {kept}"
        );
        let listed_ids = listed_by_membership(&emulator, &membership_id).await;
        assert_eq!(
            listed_ids,
            vec![kept_id.clone()],
            "expected the membership to list only {kept_id:?}, got {listed_ids:?}"
        );
        let collaboration_ids: Vec<String> = listed(&emulator, &collaboration_id)
            .await
            .iter()
            .map(|summary| at(summary, "/id").to_string())
            .collect();
        assert_eq!(
            collaboration_ids,
            vec![kept_id.clone()],
            "expected the collaboration to list only {kept_id:?}, got {collaboration_ids:?}"
        );

        // Nothing of the removed resource is left behind: its tags, and the name its
        // membership held it under, go with it.
        {
            let store = emulator.store();
            let store = store.lock();
            assert!(
                !store.holds_resource_at_arn(&removed_arn),
                "no resource may be held at {removed_arn} once the association is deleted"
            );
            assert!(
                !store.tags.contains_key(&removed_arn),
                "the removed association's tag entry must go with it"
            );
        }
        let (status, recreated) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(association("removed-link", &arn)),
            )
            .await;
        assert_eq!(
            status, 200,
            "the deleted association's name must be free again, got {status}: {recreated}"
        );
    }

    /// RULE: the COLLABORATION-scoped views of an ID namespace association report an
    /// association the collaboration does not hold — one a delete removed, and one no create
    /// ever minted — as a resource that does not exist: HTTP 404
    /// `ResourceNotFoundException`, in the sentence AWS states a missing ID namespace
    /// association in with the COLLABORATION as the scope it was not found in, and the
    /// listing of that collaboration serves it no more.
    ///
    /// The rows span what the rule generalises over: which association of the collaboration
    /// the request names (one that was removed, one that never existed), with the
    /// associations the request did not name left in place.
    #[tokio::test]
    async fn the_collaboration_scoped_views_report_an_association_it_does_not_hold_as_absent() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "collaboration-misses").await;
        let arn = id_namespace(&emulator, "people-collaboration", "SOURCE", None).await;
        let (removed_id, _) = seed(&emulator, &membership_id, "removed-link", &arn).await;
        let (kept_id, _) = seed(&emulator, &membership_id, "kept-link", &arn).await;

        let (status, answered) = emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/idnamespaceassociations/{removed_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 204,
            "DeleteIdNamespaceAssociation must answer 204, got {status}: {answered}"
        );

        let rows: [(&str, &str); 2] = [
            ("the association a delete removed", removed_id.as_str()),
            (
                "an id the collaboration never held",
                "00000000-0000-0000-0000-000000000000",
            ),
        ];

        for (label, association_id) in rows {
            let (status, answered) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/idnamespaceassociations/\
                         {association_id}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected = expected_collaboration_miss(association_id, &collaboration_id);
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            let reported_type = at(&answered, "/resourceType");
            assert_eq!(
                reported_type,
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
                "case {label:?}: expected resourceType {:?}, got {reported_type:?}",
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION
            );
        }

        // The collaboration lists exactly the association the delete did not name.
        let served: Vec<String> = listed(&emulator, &collaboration_id)
            .await
            .iter()
            .map(|summary| at(summary, "/id").to_string())
            .collect();
        assert_eq!(
            served,
            vec![kept_id.clone()],
            "expected the collaboration to list only {kept_id:?}, got {served:?}"
        );

        // And the association it did not name is still served by its collaboration-scoped
        // read, so the refusals above are about the resource and not about the view.
        let (status, kept) = emulator
            .cleanrooms(
                "GET",
                &format!("/collaborations/{collaboration_id}/idnamespaceassociations/{kept_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "the association the delete did not name must still be served, got {status}: {kept}"
        );
    }

    /// `DELETE /memberships/{membershipIdentifier}/idnamespaceassociations/{idNamespaceAssociationIdentifier}`
    /// — the `DeleteIdNamespaceAssociation` binding
    /// (`smithy_query(query="operation",operation="DeleteIdNamespaceAssociation")`), whose
    /// success is HTTP 204 and whose output models no members.
    async fn delete_association(emulator: &Emulator, membership_id: &str, id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/idnamespaceassociations/{id}"),
                None,
            )
            .await
    }

    /// The association ids the MEMBERSHIP-scoped listing serves, in the order it pages them.
    async fn listed_by_membership(emulator: &Emulator, membership_id: &str) -> Vec<String> {
        let (status, body) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                None,
            )
            .await;
        assert_eq!(status, 200, "ListIdNamespaceAssociations answered {body}");
        body.pointer("/idNamespaceAssociationSummaries")
            .and_then(Value::as_array)
            .map(|summaries| {
                summaries
                    .iter()
                    .map(|summary| at(summary, "/id").to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One row of the deletion table: which of the three associations the row deletes, and
    /// the type of the Entity Resolution namespace they all reference.
    struct Removal {
        label: &'static str,
        /// Index, into the associations seeded in creation order, of the one this row
        /// deletes.
        target: usize,
        namespace_type: &'static str,
    }

    /// RULE: deleting an ID namespace association removes exactly the resource its path
    /// addresses — the call answers HTTP 204 with no body, every later read of that resource
    /// (through its membership and through its collaboration) reports it absent, both
    /// listings serve it no more while every other association of the membership is served
    /// unchanged and keeps its place in creation order, and no resource is held at the
    /// removed association's ARN afterwards.
    ///
    /// The rows span what the rule generalises over: WHICH of a membership's associations
    /// the request addresses (the first, the middle and the last in creation order) and the
    /// type of the referenced namespace (the whole `IdNamespaceType` catalog,
    /// [`ALL_ID_NAMESPACE_TYPES`]), so the recorded single-association case is one row
    /// among several.
    #[tokio::test]
    async fn a_delete_removes_exactly_the_association_its_path_addresses() {
        let emulator = Emulator::new();
        let names = ["first-link", "second-link", "third-link"];
        let rows = [
            Removal {
                label: "the first of three, referencing a source namespace",
                target: 0,
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
            },
            Removal {
                label: "the middle of three, referencing a target namespace",
                target: 1,
                namespace_type: ALL_ID_NAMESPACE_TYPES[1],
            },
            Removal {
                label: "the last of three, referencing a source namespace",
                target: 2,
                namespace_type: ALL_ID_NAMESPACE_TYPES[0],
            },
        ];

        for (row, case) in rows.into_iter().enumerate() {
            let label = case.label;
            // One collaboration (and so one membership) per row: an account holds at most
            // one membership per collaboration, and an association's name is taken per
            // membership.
            let (collaboration_id, membership_id) =
                collaboration_and_membership(&emulator, &format!("delete-row-{row}")).await;
            let arn = id_namespace(
                &emulator,
                &format!("people-row-{row}"),
                case.namespace_type,
                None,
            )
            .await;

            let mut ids: Vec<String> = Vec::new();
            let mut created: Vec<Value> = Vec::new();
            for name in names {
                let (id, association) = seed(&emulator, &membership_id, name, &arn).await;
                ids.push(id);
                created.push(association);
            }
            let target_id = ids[case.target].clone();
            let target_arn = at(&created[case.target], "/arn").to_string();
            let survivors: Vec<String> = ids
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != case.target)
                .map(|(_, id)| id.clone())
                .collect();

            let (status, answered) = delete_association(&emulator, &membership_id, &target_id).await;
            assert_eq!(
                status, 204,
                "case {label:?}: expected HTTP 204, got {status}: {answered}"
            );
            assert!(
                answered == Value::Null
                    || answered.as_object().is_some_and(serde_json::Map::is_empty),
                "case {label:?}: the output models no members, so the body carries none: \
                 got {answered}"
            );

            // Every later read of the removed resource reports it absent, through the
            // membership that held it and through its collaboration.
            let (status, refused) = read_association(&emulator, &membership_id, &target_id).await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected the membership-scoped read to answer 404, got \
                 {status}: {refused}"
            );
            let stated = error_message(&refused);
            let expected = expected_membership_miss(&target_id, &membership_id);
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            let (status, refused) = emulator
                .cleanrooms(
                    "GET",
                    &format!(
                        "/collaborations/{collaboration_id}/idnamespaceassociations/{target_id}"
                    ),
                    None,
                )
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected the collaboration-scoped read to answer 404, got \
                 {status}: {refused}"
            );
            let stated = error_message(&refused);
            let expected = expected_collaboration_miss(&target_id, &collaboration_id);
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );

            // A repeat delete of the same resource reports what a read of it reports.
            let (status, refused) = delete_association(&emulator, &membership_id, &target_id).await;
            assert_eq!(
                status, 404,
                "case {label:?}: a repeat delete must answer 404, got {status}: {refused}"
            );
            let code = error_code(&refused);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );

            // Every association the request did not address is served unchanged, and both
            // listings report exactly those, still in creation order.
            for (index, id) in ids.iter().enumerate() {
                if index == case.target {
                    continue;
                }
                let (status, read) = read_association(&emulator, &membership_id, id).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: association {id} must survive the delete, got {status}: \
                     {read}"
                );
                assert_eq!(
                    read["idNamespaceAssociation"], created[index],
                    "case {label:?}: association {id} must be unchanged, got {}",
                    read["idNamespaceAssociation"]
                );
            }
            let by_membership = listed_by_membership(&emulator, &membership_id).await;
            assert_eq!(
                by_membership, survivors,
                "case {label:?}: expected the membership to list {survivors:?}, got \
                 {by_membership:?}"
            );
            let by_collaboration: Vec<String> = listed(&emulator, &collaboration_id)
                .await
                .iter()
                .map(|summary| at(summary, "/id").to_string())
                .collect();
            assert_eq!(
                by_collaboration, survivors,
                "case {label:?}: expected the collaboration to list {survivors:?}, got \
                 {by_collaboration:?}"
            );

            // Nothing is left behind at the removed resource's ARN, and the name its
            // membership held it under is free for a new association.
            {
                let store = emulator.store();
                let store = store.lock();
                assert!(
                    !store.holds_resource_at_arn(&target_arn),
                    "case {label:?}: no resource may be held at {target_arn} after the delete"
                );
                assert!(
                    !store.tags.contains_key(&target_arn),
                    "case {label:?}: the removed association's tag entry must go with it"
                );
            }
            let (recreated_id, _) =
                seed(&emulator, &membership_id, names[case.target], &arn).await;
            assert_ne!(
                recreated_id, target_id,
                "case {label:?}: the re-created association must be a new resource"
            );
        }
    }

    /// RULE: a delete whose path addresses an association the membership in that path does
    /// not hold removes nothing and is refused as a resource that does not exist, naming
    /// the resource the lookup failed on — the association when the membership exists, and
    /// the membership itself when it does not — while a value outside a modelled constraint
    /// is refused before the handler runs at all.
    ///
    /// The rows span the ways a path can address no association: an id nothing minted, one
    /// a delete already removed, one another membership holds, and a membership nothing
    /// created (with an association id that is held and one that is not).
    #[tokio::test]
    async fn a_delete_of_an_association_a_membership_does_not_hold_removes_nothing() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "delete-misses").await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "delete-misses-other").await;
        let arn = id_namespace(&emulator, "people-missed-by-a-delete", "TARGET", None).await;
        let (held_id, held) = seed(&emulator, &membership_id, "held-link", &arn).await;
        let (elsewhere_id, elsewhere) =
            seed(&emulator, &other_membership_id, "elsewhere-link", &arn).await;
        let (removed_id, _) = seed(&emulator, &membership_id, "removed-link", &arn).await;
        let (status, answered) = delete_association(&emulator, &membership_id, &removed_id).await;
        assert_eq!(
            status, 204,
            "the delete that sets up the removed row must answer 204, got {status}: {answered}"
        );

        // Both identifiers in every row satisfy the modelled patterns (36 lowercase-hex
        // characters), so the refusal comes from the handler's state lookup rather than from
        // constraint validation.
        let absent_membership = "00000000-0000-0000-0000-000000000000";
        let absent_association = "ffffffff-ffff-ffff-ffff-ffffffffffff";
        let rows: [(&str, String, String, &str); 5] = [
            (
                "an association id nothing created",
                membership_id.clone(),
                absent_association.to_string(),
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
            ),
            (
                "an association a delete already removed",
                membership_id.clone(),
                removed_id.clone(),
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
            ),
            (
                "an association of another membership",
                membership_id.clone(),
                elsewhere_id.clone(),
                crate::state::RESOURCE_TYPE_ID_NAMESPACE_ASSOCIATION,
            ),
            (
                "a membership nothing created, with an association that is held",
                absent_membership.to_string(),
                held_id.clone(),
                crate::state::RESOURCE_TYPE_MEMBERSHIP,
            ),
            (
                "a membership nothing created and an association nothing created",
                absent_membership.to_string(),
                absent_association.to_string(),
                crate::state::RESOURCE_TYPE_MEMBERSHIP,
            ),
        ];

        for (label, membership, association_id, resource_type) in rows {
            let (status, refused) = delete_association(&emulator, &membership, &association_id).await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {refused}"
            );
            let code = error_code(&refused);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let reported_type = at(&refused, "/resourceType");
            assert_eq!(
                reported_type, resource_type,
                "case {label:?}: expected resourceType {resource_type:?}, got {reported_type:?}"
            );
            let membership_missing = resource_type == crate::state::RESOURCE_TYPE_MEMBERSHIP;
            let expected_id = if membership_missing {
                membership.as_str()
            } else {
                association_id.as_str()
            };
            let reported_id = at(&refused, "/resourceId");
            assert_eq!(
                reported_id, expected_id,
                "case {label:?}: expected resourceId {expected_id:?}, got {reported_id:?}"
            );
            let stated = error_message(&refused);
            let expected = if membership_missing {
                crate::state::membership_not_found_message(
                    &membership,
                    ::engine::emulator_account_id(),
                )
            } else {
                expected_membership_miss(&association_id, &membership)
            };
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );

            // The refused delete removed nothing: the association of each membership still
            // reads back exactly as created.
            let (status, read) = read_association(&emulator, &membership_id, &held_id).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the membership's own association must survive, got {status}: \
                 {read}"
            );
            assert_eq!(
                read["idNamespaceAssociation"], held,
                "case {label:?}: a refused delete must leave the association untouched, got {}",
                read["idNamespaceAssociation"]
            );
            let (status, read) =
                read_association(&emulator, &other_membership_id, &elsewhere_id).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the other membership's association must survive, got {status}: \
                 {read}"
            );
            assert_eq!(
                read["idNamespaceAssociation"], elsewhere,
                "case {label:?}: a refused delete must leave the association untouched, got {}",
                read["idNamespaceAssociation"]
            );
        }

        // An identifier outside the modelled `UUID` form is refused before the handler, so
        // nothing in the store is consulted for it.
        let malformed: [(&str, String); 3] = [
            (
                "an association identifier that is no UUID",
                format!("/memberships/{membership_id}/idnamespaceassociations/not-a-uuid"),
            ),
            (
                "an association identifier one character short",
                format!(
                    "/memberships/{membership_id}/idnamespaceassociations/\
                     0000000-0000-0000-0000-000000000000"
                ),
            ),
            (
                "a membership identifier that is no UUID",
                format!("/memberships/not-a-uuid/idnamespaceassociations/{held_id}"),
            ),
        ];
        for (label, path) in malformed {
            let (status, refused) = emulator.cleanrooms("DELETE", &path, None).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status}: {refused}"
            );
            let code = error_code(&refused);
            assert_eq!(
                code, "ValidationException",
                "case {label:?}: expected ValidationException, got {code:?}"
            );
        }

        // After every refusal, what the test created and did not delete is still served.
        let served = listed_by_membership(&emulator, &membership_id).await;
        assert_eq!(
            served,
            vec![held_id.clone()],
            "expected the membership to list only {held_id:?}, got {served:?}"
        );
    }
}

