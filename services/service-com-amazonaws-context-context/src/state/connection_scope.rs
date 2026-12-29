// SPDX-License-Identifier: CC0-1.0

//! The ingestion SCOPE a connection carries: which resources of the connection's data
//! source its selectors name, and whether that data source really holds them.
//!
//! `DataSourceScope` is "The part of the data source that a connection ingests, as a list
//! of resource selectors", and `PathSegment.id` is "The ID of the resource at this level"
//! which "AWS Context matches exactly" — so a selector of a `GLUE_DATA_CATALOG` connection
//! names resources of an AWS Glue Data Catalog, and whether such a resource exists is a
//! question only that catalog can answer. The catalog is AWS Glue's own store, so it is
//! read from the service that OWNS it rather than from a second copy kept here.
//!
//! Both the create and the update resolve a scope through this one reading, so neither can
//! store a scope the other would refuse — which is what lets the update's own rule,
//! "resending the stored scope unchanged succeeds", hold.

use std::collections::BTreeSet;

use super::*;
use crate::ops::types::ResourceSelector;

/// The hierarchy level whose `id` names the AWS Glue Data Catalog a selector descends
/// into.
///
/// Source: `smithy_query(query="doc", shape="DataSourceScope")` — a selector's
/// `glueCatalog` segment, which a `glueService` segment may follow.
pub const SCOPE_LEVEL_GLUE_CATALOG: &str = "glueCatalog";

/// The hierarchy level whose `id` names the SERVICE a selector selects, rather than a
/// resource.
pub const SCOPE_LEVEL_GLUE_SERVICE: &str = "glueService";

/// The hierarchy level whose `id` names one AWS Glue database.
pub const SCOPE_LEVEL_GLUE_DATABASE: &str = "glueDatabase";

/// The hierarchy level whose `id` names one AWS Glue table, under its database.
pub const SCOPE_LEVEL_GLUE_TABLE: &str = "glueTable";

/// The hierarchy level whose `id` names one Databricks catalog.
pub const SCOPE_LEVEL_DATABRICKS_CATALOG: &str = "databricksCatalog";

/// The hierarchy level whose `id` names one Snowflake database.
pub const SCOPE_LEVEL_SNOWFLAKE_DATABASE: &str = "snowflakeDatabase";

/// The resource one scope selector addresses that the connection's data source does not
/// hold, or `None` when every resource it names exists.
///
/// Only a `GLUE_DATA_CATALOG` scope is resolved: the other connection types name
/// resources of a third-party catalog or of an Amazon Bedrock knowledge base, which this
/// store cannot read. A segment naming a catalog of ANOTHER account is left alone for the
/// same reason — `dataSource` "can name a catalog or an AWS Glue connection in another
/// account", and no store here holds that account's catalog.
pub fn missing_scope_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    data_source: &DataSourceReference,
    scope: Option<&DataSourceScope>,
) -> Option<ResourceNotFoundException> {
    if data_source.r#type != CONNECTION_TYPE_GLUE_DATA_CATALOG {
        return None;
    }
    let selectors = scope.and_then(|scope| scope.selectors.as_ref())?;
    if selectors.iter().all(|selector| {
        selector
            .path
            .iter()
            .all(|segment| segment.level != SCOPE_LEVEL_GLUE_DATABASE)
    }) {
        return None;
    }
    let catalog = ::service_com_amazonaws_glue_awsglue::state::service_state(engine)?;
    // The Data Catalog's own guard, taken for the lookups of one request and released
    // with this borrow. Nothing here reaches back into this service's store, so the
    // order the two are taken in is the same on every path.
    let store = catalog.lock();
    for selector in selectors {
        let mut address = catalog_address(region, &data_source.location.arn);
        let mut database: Option<String> = None;
        for segment in &selector.path {
            match segment.level.as_str() {
                SCOPE_LEVEL_GLUE_CATALOG => {
                    address = named_catalog_address(region, &segment.id);
                    database = None;
                }
                SCOPE_LEVEL_GLUE_DATABASE => {
                    // A catalog this store cannot be asked about leaves the databases
                    // under it unresolved rather than reported missing.
                    database = match address.as_ref() {
                        None => None,
                        Some(address) => {
                            if store
                                .database(&address.region, &address.catalog_id, &segment.id)
                                .is_none()
                            {
                                return Some(glue_database_not_found(&segment.id));
                            }
                            Some(segment.id.clone())
                        }
                    };
                }
                SCOPE_LEVEL_GLUE_TABLE => {
                    // A table is addressed under the database the selector already
                    // descended into; a selector that names none addresses no one table
                    // this catalog could be asked about.
                    let (Some(address), Some(database)) = (address.as_ref(), database.as_ref())
                    else {
                        continue;
                    };
                    let held = store
                        .database(&address.region, &address.catalog_id, database)
                        .and_then(|database| {
                            database.tables.get(
                                &::service_com_amazonaws_glue_awsglue::state::fold_name(
                                    &segment.id,
                                ),
                            )
                        });
                    if held.is_none() {
                        return Some(glue_table_not_found(&segment.id));
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Why a scope cannot name as many of one level's resources as it does, or `None` when it
/// can.
///
/// `scope`'s create doc: "A DATABRICKS scope names at most one `databricksCatalog`, and a
/// SNOWFLAKE scope one `snowflakeDatabase`"; its update doc adds "unless the existing
/// scope already names each one", so a scope that is widened past the cap is refused while
/// one that keeps what the connection already ingests is not.
pub fn scope_cardinality_rejection(
    connection_type: &str,
    requested: &DataSourceScope,
    stored: Option<&DataSourceScope>,
) -> Option<String> {
    let level = match connection_type {
        CONNECTION_TYPE_DATABRICKS => SCOPE_LEVEL_DATABRICKS_CATALOG,
        CONNECTION_TYPE_SNOWFLAKE => SCOPE_LEVEL_SNOWFLAKE_DATABASE,
        _ => return None,
    };
    let named = ids_at_level(Some(requested), level);
    if named.len() <= 1 {
        return None;
    }
    let already = ids_at_level(stored, level);
    if named.iter().all(|id| already.contains(id)) {
        return None;
    }
    Some(format!(
        "A {connection_type} connection's scope names at most one {level}, and this scope \
         names {}.",
        named.len()
    ))
}

/// Why an update cannot replace the stored scope with `requested`, or `None` when it can.
///
/// `scope`'s update doc: "If the stored scope has a selector with a `glueService` segment,
/// the new scope can't be empty. Every selector that it adds must also have a
/// `glueService` segment … You can keep a selector that the stored scope already has, so
/// resending the stored scope unchanged succeeds."
pub fn scope_service_selection_rejection(
    stored: Option<&DataSourceScope>,
    requested: &DataSourceScope,
) -> Option<String> {
    if !selects_by_service(stored) {
        return None;
    }
    let requested_selectors = requested.selectors.as_deref().unwrap_or_default();
    if requested_selectors.is_empty() {
        return Some(
            "The stored scope selects by service, so the new scope cannot be empty."
                .to_string(),
        );
    }
    // A SET, so comparing the new scope against the stored one costs one lookup per selector
    // rather than a scan of the stored list: both lists are the caller's, and a rule that
    // walked one for each entry of the other would cost their PRODUCT. Each is capped at
    // `ResourceSelectorList`'s own `@length(min: 0, max: 100)`, refused before this handler
    // runs, so the work here is bounded whatever the request carries.
    let kept: BTreeSet<String> = stored
        .and_then(|scope| scope.selectors.as_ref())
        .map(|selectors| selectors.iter().map(selector_key).collect())
        .unwrap_or_default();
    for selector in requested_selectors {
        let added = !kept.contains(&selector_key(selector));
        let names_service = selector
            .path
            .iter()
            .any(|segment| segment.level == SCOPE_LEVEL_GLUE_SERVICE);
        if added && !names_service {
            return Some(
                "The stored scope selects by service, so every selector the new scope adds \
                 must also name a glueService segment."
                    .to_string(),
            );
        }
    }
    None
}

/// Whether any selector of `scope` names a `glueService` segment.
fn selects_by_service(scope: Option<&DataSourceScope>) -> bool {
    scope
        .and_then(|scope| scope.selectors.as_ref())
        .is_some_and(|selectors| {
            selectors.iter().any(|selector| {
                selector
                    .path
                    .iter()
                    .any(|segment| segment.level == SCOPE_LEVEL_GLUE_SERVICE)
            })
        })
}

/// The ids every selector of `scope` names at `level`, so two scopes are compared by the
/// resources they select rather than by how their selectors are laid out.
///
/// A SET: the ids are counted and looked up, never scanned for, so comparing one scope with
/// another costs one lookup per id rather than a walk of the other scope.
fn ids_at_level(scope: Option<&DataSourceScope>, level: &str) -> BTreeSet<String> {
    scope
        .and_then(|scope| scope.selectors.as_ref())
        .map(|selectors| {
            selectors
                .iter()
                .flat_map(|selector| selector.path.iter())
                .filter(|segment| segment.level == level)
                .map(|segment| segment.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// One selector as the value two scopes are compared by: its ordered `{level, id}` path,
/// which is what identifies the resource it selects.
fn selector_key(selector: &ResourceSelector) -> String {
    selector
        .path
        .iter()
        .map(|segment| format!("{}={}", segment.level, segment.id))
        .collect::<Vec<_>>()
        .join("/")
}

/// Where one AWS Glue Data Catalog lives: the Region it is held in and the `CatalogId`
/// that addresses it.
struct CatalogAddress {
    region: String,
    catalog_id: String,
}

/// The catalog `arn` addresses, or `None` for a value that addresses no catalog of THIS
/// account.
///
/// A `GLUE_DATA_CATALOG` `dataSource` is "An AWS Glue Data Catalog ARN (`:catalog` or
/// `:catalog/<path>`)", so the account field names the Data Catalog that holds it: a bare
/// `catalog` is that account's own Data Catalog, addressed by the account id, and a path
/// names one catalog resource inside it. An AWS Glue connection ARN
/// (`:connection/<name>`) is not a catalog and takes no scope of catalog resources.
fn catalog_address(region: &str, arn: &str) -> Option<CatalogAddress> {
    let parsed = ::service_common::arn::parse(arn)?;
    if parsed.vendor != "glue" || parsed.account != ::engine::emulator_account_id() {
        return None;
    }
    let path = match parsed.resource.strip_prefix("catalog") {
        Some("") => None,
        Some(path) => Some(path.trim_start_matches(['/', ':'])),
        None => return None,
    };
    let in_region = if parsed.region.is_empty() {
        region.to_string()
    } else {
        parsed.region.to_string()
    };
    Some(CatalogAddress {
        region: in_region,
        catalog_id: match path {
            None => parsed.account.to_string(),
            Some(name) => ::service_com_amazonaws_glue_awsglue::state::child_catalog_id(
                parsed.account,
                &::service_com_amazonaws_glue_awsglue::state::fold_name(name),
            ),
        },
    })
}

/// The catalog a `glueCatalog` segment names, when this store can be asked about it.
///
/// The segment's `id` is the catalog's ARN, as the hierarchy writes one. An id in any
/// other form names a catalog this store cannot resolve — the Data Catalog addresses a
/// catalog resource by a `CatalogId`, which a selector does not say it carries — so the
/// resources under it are left unresolved rather than reported missing.
fn named_catalog_address(region: &str, id: &str) -> Option<CatalogAddress> {
    id.starts_with("arn:")
        .then(|| catalog_address(region, id))
        .flatten()
}

/// The modelled 404 for a scope segment naming an AWS Glue database the connection's Data
/// Catalog does not hold.
///
/// `resourceType` is left absent: `ResourceType`'s values are this service's own resource
/// kinds, and an AWS Glue database is none of them, so naming one there would report a
/// kind the enum does not define.
fn glue_database_not_found(name: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("Glue database {name} not found."),
        resource_id: Some(name.to_string()),
        resource_type: None,
    }
}

/// The same 404 for a segment naming a table its database does not hold.
fn glue_table_not_found(name: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("Glue table {name} not found."),
        resource_id: Some(name.to_string()),
        resource_type: None,
    }
}
