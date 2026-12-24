// SPDX-License-Identifier: CC0-1.0

//! The asset types the SERVICE defines — the catalog every domain is born holding — and
//! what a call addressing one may do to it.
//!
//! An asset type is the schema an asset is created against, and the ones Amazon DataZone
//! publishes itself are registered in a domain as part of CREATING that domain: no
//! `CreateAssetType` ever names them, which is why a types search for the managed
//! provenance answers from a domain nothing has written to and why `GetAssetType` resolves
//! one there. The same ownership is why a caller can neither create nor delete a name this
//! module lists ([`service_defined_asset_type_message`]) — exactly as for the metadata form
//! types the service defines ([`super::MANAGED_FORM_TYPES`]), whose catalog this one
//! mirrors.
//!
//! Such a type belongs to Amazon DataZone's own catalog rather than to the caller's domain,
//! so it reports [`SERVICE_ASSET_TYPE_PRINCIPAL`] as the user that created it and the
//! catalog's own domain and project ([`MANAGED_CATALOG_DOMAIN_ID`],
//! [`MANAGED_CATALOG_PROJECT_ID`]) as where it originated and which project owns it, while
//! `domainId` is the domain the read was addressed to — the domain holds a registration of
//! the published type, not a copy a caller owns.
//!
//! SOURCE: the service model declares no shape for the catalog of types the service ships
//! — it models the asset-type API, not that catalog — so which types a new domain holds,
//! the revision each is published at, which metadata form each declares and that the form is
//! required of an asset of the type are RECORDED behaviour of a managed types search in a
//! freshly created domain. Every domain holds exactly these, so nothing here is keyed to one
//! request: the forms they declare are form types the service itself defines, registered in
//! the same domain at the same instant ([`super::managed_form_types`]).

use std::collections::BTreeMap;

use super::{AssetType, AssetTypeForm, AssetTypeRevision, FIRST_REVISION};

/// The `createdBy` a type the SERVICE defines reports: the service itself, not a DataZone
/// user of the caller's domain. Recorded behaviour of a managed asset type.
pub const SERVICE_ASSET_TYPE_PRINCIPAL: &str = "SYSTEM";

/// The domain Amazon DataZone's own type catalog lives in, which a managed type reports as
/// the domain it ORIGINATED in. Recorded behaviour; it satisfies `DomainId`'s modelled
/// `^dzd[-_][a-zA-Z0-9_-]{1,36}$` (smithy_query shape="DomainId").
pub const MANAGED_CATALOG_DOMAIN_ID: &str = "dzd_amazon_datazone_domain";

/// The project in that catalog domain a managed type is owned by and originated in — the
/// `owningProjectId`/`originProjectId` of every type the service defines. Recorded
/// behaviour; it satisfies `ProjectId`'s modelled `^[a-zA-Z0-9_-]{1,36}$`.
pub const MANAGED_CATALOG_PROJECT_ID: &str = "dzd_amazon_datazone_domain_project";

/// One asset type the service defines: the name it is published under, the revision its
/// published schema stands at, and the metadata form it declares.
pub struct ManagedAssetType {
    /// The qualified `TypeName` a read addresses it by.
    pub name: &'static str,
    /// The revision the service's own catalog PUBLISHES this type at, which is the revision
    /// a domain registers it at and therefore the one every read of it reports and every
    /// asset created against it is bound to.
    ///
    /// A type the service publishes is revised as the service evolves its schema, and a
    /// domain registers whatever the catalog stands at rather than a first revision it never
    /// had — which is why a caller cannot pin such a type to revision one. SOURCE: recorded
    /// behaviour, like the rest of this catalog; the revision a domain's type registry
    /// reports for the published type, and [`PUBLISHED_CATALOG_REVISION`] says which entry it
    /// was recorded for. The service may revise one of its types without the other, so the
    /// revision is carried per type.
    pub revision: u32,
    /// The `formName` its one metadata form is reported under — the naming convention the
    /// service's own forms follow, the form type's name with the `amazon.datazone.`
    /// namespace and the `Type` suffix dropped.
    pub form_name: &'static str,
    /// The `FormTypeName` that form must satisfy: one of the form types the service defines
    /// ([`super::MANAGED_FORM_TYPES`]), so a domain holds the form type as well as the
    /// asset type that declares it.
    pub form_type_name: &'static str,
}

/// The revision the published catalog of asset types this emulator mirrors stands at.
///
/// The catalog is a snapshot of types the service has revised many times over, so its entries
/// are registered well past a first revision. SOURCE: this is the revision RECORDED for
/// `amazon.datazone.GlueTableAssetType`; the catalog's other entry carries it as the
/// snapshot's revision because no recording states its own, and each entry names its revision
/// separately ([`ManagedAssetType::revision`]) so a later recording can correct one of them
/// alone.
pub const PUBLISHED_CATALOG_REVISION: u32 = 24;

/// The name the service publishes the asset type of a table of the AWS Glue Data Catalog
/// under: the type an asset BACKED BY a Glue table is created against.
///
/// Named once here, beside the catalog entry it is the name of, because more than the
/// catalog turns on it: an asset of this type is the only one whose ownership can be
/// transferred ([`super::ownership_transfer_supported_for_type`]).
pub const GLUE_TABLE_ASSET_TYPE_NAME: &str = "amazon.datazone.GlueTableAssetType";

/// Every asset type the service defines, in name order.
///
/// See this module's own documentation for where the catalog comes from. A type is listed
/// here exactly when the service owns it, so this one list decides all three of what a new
/// domain holds, what a managed types search reports, and what a create or a delete is
/// refused on.
pub const MANAGED_ASSET_TYPES: &[ManagedAssetType] = &[
    ManagedAssetType {
        // The type an asset imported from a table of the AWS Glue Data Catalog is of. Its
        // published revision is the one RECORDED for this type.
        name: GLUE_TABLE_ASSET_TYPE_NAME,
        revision: PUBLISHED_CATALOG_REVISION,
        form_name: "GlueTableForm",
        form_type_name: "amazon.datazone.GlueTableFormType",
    },
    ManagedAssetType {
        // The type an asset imported from a collection of Amazon S3 objects is of. No
        // recording states a revision of its own, so it stands at the snapshot's revision
        // until one does.
        name: "amazon.datazone.S3ObjectCollectionAssetType",
        revision: PUBLISHED_CATALOG_REVISION,
        form_name: "S3ObjectCollectionForm",
        form_type_name: "amazon.datazone.S3ObjectCollectionFormType",
    },
];

/// The asset type the service defines under `name`, when it defines one.
///
/// The one predicate every handler that has to tell a service-defined asset type from a
/// caller's own reads, so a read, a search, a create and a delete cannot disagree about
/// which names the service owns. The comparison is exact: an asset type is addressed by its
/// whole name, and a name in the service's namespace this catalog does not list is not a
/// type the service defines.
#[must_use]
pub fn managed_asset_type(name: &str) -> Option<&'static ManagedAssetType> {
    MANAGED_ASSET_TYPES
        .iter()
        .find(|managed| managed.name == name)
}

/// The asset types a NEW domain is created holding: one stored record per asset type the
/// service defines ([`MANAGED_ASSET_TYPES`]), keyed the way every asset type of a domain is
/// (by its name).
///
/// Each is registered at the revision the catalog publishes it at
/// ([`ManagedAssetType::revision`]) and at the instant the domain was — the service registered
/// it as part of creating the domain — and carries the catalog's own ownership rather than
/// the caller's, so every projection of it reports the service as its creator and the catalog
/// domain and project as where it came from. The registration holds the published revision
/// alone: a domain registers the type as the catalog publishes it, not a history of revisions
/// it never served.
#[must_use]
pub fn managed_asset_types(domain_id: &str, created_at_ms: i64) -> BTreeMap<String, AssetType> {
    MANAGED_ASSET_TYPES
        .iter()
        .map(|managed| {
            (
                managed.name.to_string(),
                AssetType {
                    name: managed.name.to_string(),
                    domain_id: domain_id.to_string(),
                    owning_project_id: MANAGED_CATALOG_PROJECT_ID.to_string(),
                    origin_domain_id: Some(MANAGED_CATALOG_DOMAIN_ID.to_string()),
                    origin_project_id: Some(MANAGED_CATALOG_PROJECT_ID.to_string()),
                    revisions: BTreeMap::from([(
                        managed.revision,
                        AssetTypeRevision {
                            revision: managed.revision,
                            description: None,
                            forms: BTreeMap::from([(
                                managed.form_name.to_string(),
                                AssetTypeForm {
                                    type_name: managed.form_type_name.to_string(),
                                    // The form type is registered in the same domain at its
                                    // first revision ([`super::managed_form_types`]), which
                                    // is the revision the asset type's form binds.
                                    type_revision: FIRST_REVISION.to_string(),
                                    // The type IS its form: an asset of it carries the form
                                    // that describes the source table or object collection,
                                    // so the entry is required. Recorded behaviour.
                                    required: Some(true),
                                },
                            )]),
                            created_at_ms,
                            created_by: SERVICE_ASSET_TYPE_PRINCIPAL.to_string(),
                        },
                    )]),
                },
            )
        })
        .collect()
}

/// The `ConflictException` message a create or a delete addressing an asset type the service
/// defines is refused with.
///
/// The catalog is service-owned, so neither call is something a caller may do: the type is
/// already registered in every domain, and nothing a caller does registers or unregisters
/// it. The sentence names the asset type the request asked for, which is what says which
/// name was refused — worded the way the same refusal for a metadata form type is
/// ([`super::service_defined_form_type_message`]), so the two cannot drift.
#[must_use]
pub fn service_defined_asset_type_message(name: &str) -> String {
    format!(
        "The asset type {name} is defined by Amazon DataZone, so it cannot be created or deleted."
    )
}
