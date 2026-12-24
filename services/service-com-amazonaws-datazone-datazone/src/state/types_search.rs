// SPDX-License-Identifier: CC0-1.0

//! The searchable TYPES of a domain: the entries a types search answers from, and the
//! attributes it matches, filters and sorts them on.
//!
//! A types search is scoped to one kind of type (`TypesSearchScope` is ASSET_TYPE |
//! FORM_TYPE | LINEAGE_NODE_TYPE, smithy_query shape="TypesSearchScope") and asks for one
//! PROVENANCE of them: the types the SERVICE defines, or the ones a caller created in the
//! domain. So a search walks exactly the types of that scope the domain holds, keeps the
//! ones whose provenance the request asked for, and reports each as the matching member of
//! the `SearchTypesResultItem` union.
//!
//! Every entry is projected out of the SAME stored record its own reader reports
//! (`GetAssetType`, `GetFormType`), so a type created or deleted through those operations
//! appears in or disappears from a types search with no second copy to keep in step. A type
//! the service defines has no create and no delete: the asset types and metadata form types
//! of the `amazon.datazone.` namespace are registered in a domain when it is created
//! ([`super::managed_asset_types`], [`super::managed_form_types`]) and the lineage node
//! types are the ones every node of this service's graph carries
//! ([`super::LINEAGE_NODE_TYPE_DATASET`]).
//!
//! Beside the result item, an entry carries the ATTRIBUTES a query addresses, exactly as an
//! inventory entry does ([`super::InventoryEntry`]) and evaluated by the same functions —
//! [`super::clause_matches_attributes`] for `filters`,
//! [`super::attributes_text_match_rationale`] for `searchText` and
//! [`super::attribute_sort_key`] for `sort` — so the two searches cannot read one query
//! differently.

use std::collections::BTreeMap;

use super::{
    attribute_sort_key, date_time, lineage_node_type_form, lineage_node_type_revision, AssetType,
    Domain, FormType, ATTRIBUTE_CREATION_TIME, ATTRIBUTE_LAST_UPDATED_TIME, ATTRIBUTE_NAME,
    ATTRIBUTE_OWNING_PROJECT_ID, FIRST_REVISION, LINEAGE_NODE_TYPE_DATASET, LINEAGE_NODE_TYPE_JOB,
    LINEAGE_NODE_TYPE_JOB_RUN,
};
use crate::ops::types::{
    AssetTypeItem, FormEntryOutput, FormTypeData, LineageNodeTypeItem, Model,
    SearchTypesResultItem,
};

/// The `TypesSearchScope` members (smithy_query shape="TypesSearchScope"), named so the
/// handler and this projection cannot disagree about which types a scope walks.
pub const TYPES_SEARCH_SCOPE_ASSET_TYPE: &str = "ASSET_TYPE";
pub const TYPES_SEARCH_SCOPE_FORM_TYPE: &str = "FORM_TYPE";
pub const TYPES_SEARCH_SCOPE_LINEAGE_NODE_TYPE: &str = "LINEAGE_NODE_TYPE";

/// The attribute a type carries its `revision` under: a type is a revisioned schema, and
/// every member of the `SearchTypesResultItem` union declares the member as required.
pub const ATTRIBUTE_REVISION: &str = "revision";

/// Every attribute an entry of `scope` carries, which is exactly what a `sort` of a types
/// search may name.
///
/// Read off the member names of that scope's result item shape (smithy_query
/// query="closure" operation="SearchTypes") plus the two special timestamp attributes
/// DataZone documents for create/update time filtering, and kept beside the projection
/// below so the catalogue a sort is checked against and the attributes an entry actually
/// holds are one list.
#[must_use]
pub fn type_scope_attributes(scope: &str) -> &'static [&'static str] {
    match scope {
        TYPES_SEARCH_SCOPE_ASSET_TYPE => &[
            ATTRIBUTE_NAME,
            ATTRIBUTE_REVISION,
            "description",
            ATTRIBUTE_OWNING_PROJECT_ID,
            "createdBy",
            "updatedBy",
            ATTRIBUTE_CREATION_TIME,
            ATTRIBUTE_LAST_UPDATED_TIME,
        ],
        TYPES_SEARCH_SCOPE_FORM_TYPE => &[
            ATTRIBUTE_NAME,
            ATTRIBUTE_REVISION,
            "description",
            "status",
            ATTRIBUTE_OWNING_PROJECT_ID,
            "createdBy",
            ATTRIBUTE_CREATION_TIME,
            ATTRIBUTE_LAST_UPDATED_TIME,
        ],
        TYPES_SEARCH_SCOPE_LINEAGE_NODE_TYPE => &[
            ATTRIBUTE_NAME,
            ATTRIBUTE_REVISION,
            "description",
            ATTRIBUTE_CREATION_TIME,
            ATTRIBUTE_LAST_UPDATED_TIME,
        ],
        _ => &[],
    }
}

/// One type of a domain as a searchable entry: the item a match is reported as, and the
/// attributes a query matches it on.
#[derive(Debug, Clone)]
pub struct TypeEntry {
    /// The type's own NAME, which is the identifier its reader addresses it by and so the
    /// tiebreak of every order this entry takes part in: the order a types search pages
    /// through is TOTAL, and the name is unique among the types of one scope in a domain.
    pub name: String,
    /// The result item this entry is reported as.
    pub item: SearchTypesResultItem,
    /// The entry's text attributes, keyed by the member name the model gives them.
    pub text: BTreeMap<&'static str, Vec<String>>,
    /// The entry's numeric attributes — the two special timestamp attributes — in epoch
    /// milliseconds.
    pub numbers: BTreeMap<&'static str, i64>,
    /// The attributes FREE-TEXT search looks at: the text members the real service indexes
    /// for it, which are the type's name and its description. A filter and a sort reach
    /// every attribute above; an unqualified search text reaches only these.
    pub searchable: Vec<&'static str>,
}

impl TypeEntry {
    /// The key this entry takes in the order a types search sorted on `attribute` answers
    /// in, or the key of the order a search that sorts on nothing answers in: the type's
    /// name, which is the order the store keys the map under.
    #[must_use]
    pub fn sort_key(&self, attribute: Option<&str>) -> String {
        attribute_sort_key(&self.text, &self.numbers, attribute, &self.name)
    }
}

/// Every type of `domain` in `scope` whose provenance is the one `managed` asks for, in the
/// order the store keys them under.
///
/// `managed` is the request's own required member: a MANAGED type is one the SERVICE
/// defines — no create in this domain brought it about, since the domain was created
/// holding it — and an unmanaged one is a type a caller created. So a stored asset type and
/// a stored metadata form type are each managed exactly when they are one of the service's
/// own ([`AssetType::is_service_defined`], [`FormType::is_service_defined`]), and the
/// lineage node types are always managed: this service defines them and no operation
/// creates one.
#[must_use]
pub fn type_entries(domain: &Domain, scope: &str, managed: bool) -> Vec<TypeEntry> {
    match scope {
        TYPES_SEARCH_SCOPE_ASSET_TYPE => domain
            .asset_types
            .values()
            .filter(|asset_type| asset_type.is_service_defined() == managed)
            .filter_map(asset_type_entry)
            .collect(),
        TYPES_SEARCH_SCOPE_FORM_TYPE => domain
            .form_types
            .values()
            .filter(|form_type| form_type.is_service_defined() == managed)
            .filter_map(form_type_entry)
            .collect(),
        TYPES_SEARCH_SCOPE_LINEAGE_NODE_TYPE if managed => {
            [
                LINEAGE_NODE_TYPE_DATASET,
                LINEAGE_NODE_TYPE_JOB,
                LINEAGE_NODE_TYPE_JOB_RUN,
            ]
            .into_iter()
            .map(|type_name| lineage_node_type_entry(domain, type_name))
            .collect()
        }
        // The provenance asked for holds of no type of this scope: a lineage node type is
        // created by nobody at all, so no caller owns one. The scope is searchable and
        // carries no entry, rather than being refused.
        _ => Vec::new(),
    }
}

/// One stored asset type as a searchable entry, read at its LATEST revision — the revision
/// `GetAssetType` reports when a call names none, so a search and that read describe one
/// asset type alike. A record with no revision at all, which no create leaves behind, is no
/// entry.
fn asset_type_entry(asset_type: &AssetType) -> Option<TypeEntry> {
    let latest = asset_type.latest_revision()?;
    let first = asset_type.first_revision().unwrap_or(latest);
    let item = AssetTypeItem {
        domain_id: asset_type.domain_id.clone(),
        name: asset_type.name.clone(),
        revision: latest.revision_string(),
        description: latest.description.clone(),
        forms_output: super::asset_type_forms_output(&asset_type.name, latest),
        owning_project_id: asset_type.owning_project_id.clone(),
        // Where the type came from, which is another domain and project only for one the
        // SERVICE defines: a type a create minted here originated here and reports neither.
        origin_domain_id: asset_type.origin_domain_id.clone(),
        origin_project_id: asset_type.origin_project_id.clone(),
        created_at: Some(date_time(first.created_at_ms)),
        created_by: Some(first.created_by.clone()),
        updated_at: Some(date_time(latest.created_at_ms)),
        updated_by: Some(latest.created_by.clone()),
    };
    let mut entry = TypeEntry {
        name: asset_type.name.clone(),
        item: SearchTypesResultItem::assetTypeItem(item),
        text: BTreeMap::new(),
        numbers: BTreeMap::new(),
        searchable: vec![ATTRIBUTE_NAME, "description"],
    };
    put(&mut entry, ATTRIBUTE_NAME, Some(asset_type.name.clone()));
    put(
        &mut entry,
        ATTRIBUTE_REVISION,
        Some(latest.revision_string()),
    );
    put(&mut entry, "description", latest.description.clone());
    put(
        &mut entry,
        ATTRIBUTE_OWNING_PROJECT_ID,
        Some(asset_type.owning_project_id.clone()),
    );
    put(&mut entry, "createdBy", Some(first.created_by.clone()));
    put(&mut entry, "updatedBy", Some(latest.created_by.clone()));
    // The asset type came into being with its FIRST revision and was last changed by its
    // latest one, which is what the two timestamp attributes mean for a revisioned type.
    entry
        .numbers
        .insert(ATTRIBUTE_CREATION_TIME, first.created_at_ms);
    entry
        .numbers
        .insert(ATTRIBUTE_LAST_UPDATED_TIME, latest.created_at_ms);
    Some(entry)
}

/// One stored metadata form type as a searchable entry, read at its LATEST revision — the
/// revision `GetFormType` reports when a call names none, so a search and that read
/// describe one form type alike. A record with no revision at all, which no create leaves
/// behind, is no entry.
fn form_type_entry(form_type: &FormType) -> Option<TypeEntry> {
    let latest = form_type.latest_revision()?;
    let first = form_type.revisions.values().next().unwrap_or(latest);
    let item = FormTypeData {
        domain_id: form_type.domain_id.clone(),
        name: form_type.name.clone(),
        revision: latest.revision_string(),
        model: Some(Model::Smithy(latest.model_smithy.clone())),
        status: Some(latest.status.clone()),
        owning_project_id: form_type.owning_project_id.clone(),
        // A form type created in this domain ORIGINATES here; one the SERVICE defines was
        // created in no domain and no project at all, exactly as `GetFormType` reports it.
        origin_domain_id: (!form_type.is_service_defined()).then(|| form_type.domain_id.clone()),
        origin_project_id: form_type.owning_project_id.clone(),
        created_at: Some(date_time(latest.created_at_ms)),
        created_by: latest.created_by.clone(),
        description: latest.description.clone(),
        // `imports` reports the OTHER form types this one's model pulls in; nothing in this
        // emulator composes a form type out of others, so the list is empty rather than
        // absent — the way `GetFormType` projects it.
        imports: Some(Vec::new()),
    };
    let mut entry = TypeEntry {
        name: form_type.name.clone(),
        item: SearchTypesResultItem::formTypeItem(item),
        text: BTreeMap::new(),
        numbers: BTreeMap::new(),
        searchable: vec![ATTRIBUTE_NAME, "description"],
    };
    put(&mut entry, ATTRIBUTE_NAME, Some(form_type.name.clone()));
    put(
        &mut entry,
        ATTRIBUTE_REVISION,
        Some(latest.revision_string()),
    );
    put(&mut entry, "description", latest.description.clone());
    put(&mut entry, "status", Some(latest.status.clone()));
    put(
        &mut entry,
        ATTRIBUTE_OWNING_PROJECT_ID,
        form_type.owning_project_id.clone(),
    );
    put(&mut entry, "createdBy", latest.created_by.clone());
    // The form type came into being with its FIRST revision and was last changed by its
    // latest one, which is what the two timestamp attributes mean for a revisioned type.
    entry
        .numbers
        .insert(ATTRIBUTE_CREATION_TIME, first.created_at_ms);
    entry
        .numbers
        .insert(ATTRIBUTE_LAST_UPDATED_TIME, latest.created_at_ms);
    Some(entry)
}

/// One lineage node type as a searchable entry.
///
/// The node types are the service's own and every domain holds them, so each carries the
/// revision that managed type stands at ([`super::lineage_node_type_revision`], the same
/// revision a node of the type reports) and the instant the DOMAIN was created — the instant
/// the domain came to hold the service's types, which is also the one its managed form types carry
/// ([`super::managed_form_types`]) — and no user created it. Which form a node type defines
/// is read from the one place that states it ([`super::lineage_node_type_form`]), the same
/// place a read of a node of that type reads it from.
fn lineage_node_type_entry(domain: &Domain, type_name: &str) -> TypeEntry {
    let forms = lineage_node_type_form(type_name)
        .map(|(form_name, form_type_name)| {
            std::collections::HashMap::from([(
                form_name.to_string(),
                FormEntryOutput {
                    type_name: form_type_name.to_string(),
                    // The revision of the managed FORM type the entry names, which the
                    // service has not revised — not the node type's own revision.
                    type_revision: FIRST_REVISION.to_string(),
                    // The service attached the form rather than a create, so the type
                    // records no requirement for it and none is reported.
                    required: None,
                },
            )])
        })
        .unwrap_or_default();
    let item = LineageNodeTypeItem {
        domain_id: domain.id.clone(),
        name: Some(type_name.to_string()),
        description: None,
        created_at: Some(date_time(domain.created_at_ms)),
        created_by: None,
        updated_at: Some(date_time(domain.created_at_ms)),
        updated_by: None,
        revision: lineage_node_type_revision(type_name).to_string(),
        forms_output: forms,
    };
    let mut entry = TypeEntry {
        name: type_name.to_string(),
        item: SearchTypesResultItem::lineageNodeTypeItem(item),
        text: BTreeMap::new(),
        numbers: BTreeMap::new(),
        searchable: vec![ATTRIBUTE_NAME, "description"],
    };
    put(&mut entry, ATTRIBUTE_NAME, Some(type_name.to_string()));
    put(
        &mut entry,
        ATTRIBUTE_REVISION,
        Some(lineage_node_type_revision(type_name).to_string()),
    );
    entry
        .numbers
        .insert(ATTRIBUTE_CREATION_TIME, domain.created_at_ms);
    entry
        .numbers
        .insert(ATTRIBUTE_LAST_UPDATED_TIME, domain.created_at_ms);
    entry
}

/// Record one single-valued text attribute, when the type holds a value for it: an attribute
/// a type carries nothing under is ABSENT rather than present and empty, so an `EQ` filter on
/// it matches nothing.
fn put(entry: &mut TypeEntry, attribute: &'static str, value: Option<String>) {
    if let Some(value) = value {
        entry.text.insert(attribute, vec![value]);
    }
}
