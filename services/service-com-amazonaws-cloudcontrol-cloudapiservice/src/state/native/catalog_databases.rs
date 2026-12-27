// SPDX-License-Identifier: CC0-1.0

//! `AWS::Glue::Database`, as it lives in the AWS Glue Data Catalog's own store.
//!
//! A database is a resource of AWS Glue: `glue:CreateDatabase` writes one into a Data Catalog,
//! `glue:GetDatabase` reports it, `glue:GetDatabases` enumerates the catalog's databases,
//! `glue:UpdateDatabase` "updates an existing database definition in a Data Catalog" and
//! `glue:DeleteDatabase` removes it with the tables it holds. The record of it lives in that
//! service's state in the same shared engine, so this provider holds a handle to THAT store and
//! nothing of its own: a database this emulator holds is one Cloud Control API resolves whichever
//! API created it, a database created through this API is one `glue:GetDatabase` then reports, and
//! one AWS Glue no longer holds is one Cloud Control API reports as not found.
//!
//! The resource model is the type's registry schema. Catalog source: the `AWS::Glue::Database`
//! resource provider schema's `properties` — the `CatalogId` of the Data Catalog the database
//! belongs to, the whole `DatabaseInput` structure that schema publishes as the database's
//! definition, and the `DatabaseName` the database answers to, which is the property this type's
//! identifier is read off (the same name an import of this type takes,
//! `::service_com_amazonaws_cloudformation_cloudformation::state::import_identifiers`). Both
//! structures are spelled exactly as the owning service's own `DatabaseInput` is, member for
//! member, because that schema publishes that API structure: the resource model IS the input
//! `CreateDatabase` and `UpdateDatabase` take, so what a caller states here is what that service
//! stores.
//!
//! The database's own NAME is stated inside that structure (`DatabaseInput$Name`), which is where
//! CloudFormation reads it from for this very type
//! (`::service_com_amazonaws_cloudformation_cloudformation::state::template`), so a desired state
//! that carries only the definition still names the database it asks for
//! ([`DatabaseProvider::assigned_identifier`]) — and a model that carries no name at all leaves the
//! name to this service, the way a template that declares none leaves it to CloudFormation. AWS
//! Glue folds a catalog name to lower case when it stores it, so the identifier of a database is
//! its folded name: that is the name every read of the catalog reports it under, and the one every
//! call of that service on it resolves.
//!
//! Databases are REGIONAL — "the ID of the Data Catalog" addresses one Region's catalog of an
//! account, and the databases a create writes into it are records of THAT Region
//! (`glue::Catalog`) — so every answer here is about the Region the call was made in. The catalog
//! itself is the account's own Data Catalog, the one a request naming no `CatalogId` addresses
//! (`glue::resolve_catalog_id`): the identifier of this type is the database's name alone, so a
//! model naming another catalog names a database no reference of this type could address, and is
//! refused rather than written somewhere nothing can resolve it.

use ::std::collections::HashMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_glue_awsglue::ops::types as glue_types;
use ::service_com_amazonaws_glue_awsglue::state as glue;

use super::{text, GlueState, NativeRefusal, NativeResourceProvider};

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::Glue::Database";

/// The property that carries the type's primary identifier: the name the database answers to in
/// its Data Catalog.
const IDENTIFIER_PROPERTY: &str = "DatabaseName";

/// The Data Catalog the database belongs to (`CatalogId`), which every AWS Glue catalog call
/// takes and which defaults to the account's own catalog.
const CATALOG_ID: &str = "CatalogId";

/// The database's whole definition (`DatabaseInput`), the structure `CreateDatabase` and
/// `UpdateDatabase` take it as.
const DATABASE_INPUT: &str = "DatabaseInput";

/// EVERY property this type's registry schema declares, which is the set a resource model of it
/// may carry and no more.
pub const DECLARED_PROPERTIES: &[&str] = &[CATALOG_ID, DATABASE_INPUT, IDENTIFIER_PROPERTY];

/// The member of [`DATABASE_INPUT`] that carries the database's NAME, which is its identity.
const NAME: &str = "Name";

/// `DatabaseInput$Description`: "a description of the database".
const DESCRIPTION: &str = "Description";

/// `DatabaseInput$LocationUri`: "the location of the database (for example, an HDFS path)".
const LOCATION_URI: &str = "LocationUri";

/// `DatabaseInput$Parameters`: "these key-value pairs define parameters and properties of the
/// database".
const PARAMETERS: &str = "Parameters";

/// `DatabaseInput$CreateTableDefaultPermissions`: the Lake Formation grants new tables of the
/// database are created with.
const CREATE_TABLE_DEFAULT_PERMISSIONS: &str = "CreateTableDefaultPermissions";

/// The principal one [`CREATE_TABLE_DEFAULT_PERMISSIONS`] entry grants to
/// (`PrincipalPermissions$Principal`), and the one member that principal carries.
const PRINCIPAL: &str = "Principal";
const DATA_LAKE_PRINCIPAL_IDENTIFIER: &str = "DataLakePrincipalIdentifier";

/// The permissions one entry grants (`PrincipalPermissions$Permissions`).
const PERMISSIONS: &str = "Permissions";

/// `DatabaseInput$TargetDatabase`: the database this one is a RESOURCE LINK to, and the three
/// members that reference carries.
const TARGET_DATABASE: &str = "TargetDatabase";
const TARGET_DATABASE_NAME: &str = "DatabaseName";
const TARGET_REGION: &str = "Region";

/// `DatabaseInput$FederatedDatabase`: the database of a FEDERATED source this one stands for, and
/// the three members that reference carries.
const FEDERATED_DATABASE: &str = "FederatedDatabase";
const FEDERATED_IDENTIFIER: &str = "Identifier";
const CONNECTION_NAME: &str = "ConnectionName";
const CONNECTION_TYPE: &str = "ConnectionType";

/// The AWS Glue Data Catalog databases of one engine, as Cloud Control API resources.
pub struct DatabaseProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<GlueState>,
}

impl DatabaseProvider {
    /// The provider for the AWS Glue store THIS engine carries, or `None` when it carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        glue::service_state(engine).map(|state| Self { state })
    }
}

/// The Data Catalog this type's resources live in: the account's own, which is what a catalog
/// call naming no `CatalogId` addresses ("If none is provided, the Amazon Web Services account ID
/// is used by default").
fn account_catalog_id() -> String {
    glue::resolve_catalog_id(None)
}

impl NativeResourceProvider for DatabaseProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes: the write that carries the
    /// operation out, followed by the read it confirms the database with.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["glue:CreateDatabase", "glue:GetDatabase"];
        const CHANGE: &[&str] = &["glue:UpdateDatabase", "glue:GetDatabase"];
        const REMOVE: &[&str] = &["glue:DeleteDatabase", "glue:GetDatabase"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The database's own ARN, as the OWNING service builds it from the Region, the catalog and
    /// the name.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(glue::database_arn(
            region,
            &account_catalog_id(),
            identifier,
        ))
    }

    /// The resource the call that ENUMERATES this type is authorized on: the Data Catalog itself,
    /// which is what `glue:GetDatabases` names rather than any one database.
    fn enumerated_resource(&self, region: &str) -> Option<String> {
        Some(glue::catalog_arn(region, &account_catalog_id()))
    }

    /// The name the database a create describes will answer to: the one its definition states
    /// (`DatabaseInput$Name`, where this type publishes the database's name) or the property that
    /// carries the identifier, FOLDED the way the catalog stores it — and, for a model that names
    /// none, a name this service generates, the way CloudFormation names a resource a template
    /// leaves unnamed.
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        let named = properties
            .get(DATABASE_INPUT)
            .and_then(|input| input.get(NAME))
            .or_else(|| properties.get(IDENTIFIER_PROPERTY))
            .and_then(Value::as_str);
        Some(match named {
            Some(name) => glue::fold_name(name),
            None => glue::fold_name(&super::generated_name(false, "")),
        })
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let store = self.state.lock();
        store
            .catalogs
            .get(&account_catalog_id())
            .and_then(|catalog| catalog.database_in_region(region, identifier))
            .map(model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let store = self.state.lock();
        let Some(catalog) = store.catalogs.get(&account_catalog_id()) else {
            return Vec::new();
        };
        // The catalog's own name order over the databases of this Region is the order a Cloud
        // Control listing of this type pages over, so the window below is the page it reports.
        catalog
            .databases_ordered(region)
            .into_iter()
            .filter(|database| after.is_none_or(|after| database.name.as_str() > after))
            .take(limit)
            .map(|database| (database.name.clone(), model(database)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let catalog_id = account_catalog_id();
        let desired = DesiredModel::read(identifier, &catalog_id, properties)?;
        let mut store = self.state.lock();
        let held = store.catalogs.get(&catalog_id);
        // A name the catalog already holds is the verdict the OWNING handler reports — "Database
        // already exists." — which is a resource of this type being there, and what Cloud Control
        // API reports a create against.
        if held.is_some_and(|catalog| catalog.database_in_region(region, identifier).is_some()) {
            return Err(NativeRefusal::AlreadyExists);
        }
        // Every count the owning store keeps is capped, and it refuses a write past one with its
        // own limit error rather than growing: the catalog's databases, the store's databases,
        // the catalogs themselves and the Regions one catalog holds databases in.
        if held.is_some_and(|catalog| !catalog.can_store_database(region)) {
            return Err(NativeRefusal::AtCapacity(format!(
                "Catalog {catalog_id} already holds the maximum of {} databases",
                glue::MAX_DATABASES_PER_CATALOG
            )));
        }
        if !store.can_store_database() {
            return Err(NativeRefusal::AtCapacity(format!(
                "This account already holds the maximum of {} databases",
                glue::MAX_STORED_DATABASES
            )));
        }
        let entry = glue::DatabaseEntry::from_input(&desired.input, &catalog_id, None, at);
        let Some(catalog) = store.catalog_mut_for_create(&catalog_id) else {
            return Err(NativeRefusal::AtCapacity(format!(
                "This account already holds the maximum of {} Data Catalogs",
                glue::MAX_CATALOGS
            )));
        };
        let Some(databases) = catalog.databases_in_mut(region) else {
            return Err(NativeRefusal::AtCapacity(format!(
                "Catalog {catalog_id} already holds databases in the maximum of {} Regions",
                glue::MAX_REGIONS_PER_CATALOG
            )));
        };
        databases.insert(glue::fold_name(identifier), entry.clone());
        Ok(model(&entry))
    }

    /// `UpdateDatabase` "updates an existing database definition in a Data Catalog" and takes the
    /// same `DatabaseInput` the create did, so the definition the model carries is the whole
    /// definition the database holds afterwards: the members it states are written and the ones it
    /// omits are cleared, which is what that call does with the structure it is given.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = at;
        let catalog_id = account_catalog_id();
        let desired = DesiredModel::read(identifier, &catalog_id, properties)?;
        let mut store = self.state.lock();
        let Some(catalog) = store.catalogs.get_mut(&catalog_id) else {
            return Err(NativeRefusal::NotFound);
        };
        let Some(database) = catalog.database_in_region_mut(region, identifier) else {
            return Err(NativeRefusal::NotFound);
        };
        database.apply_input(&desired.input);
        Ok(model(database))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = at;
        let catalog_id = account_catalog_id();
        let mut store = self.state.lock();
        let Some(catalog) = store.catalogs.get_mut(&catalog_id) else {
            return Err(NativeRefusal::NotFound);
        };
        // The Region's databases are materialised only once this Region is known to hold the one
        // being deleted, so a delete that removes nothing stores nothing either. Removing the
        // record removes the tables it owns with it, which is the cascade the owning service's own
        // delete performs.
        if catalog.database_in_region(region, identifier).is_none() {
            return Err(NativeRefusal::NotFound);
        }
        catalog
            .databases_in_mut(region)
            .and_then(|databases| databases.remove(&glue::fold_name(identifier)))
            .ok_or(NativeRefusal::NotFound)
            .map(|_| ())
    }
}

/// The resource model one database renders as — the schema's properties the owning record
/// carries.
///
/// The definition is reported for every database, because the type's READ handler builds it from
/// the `Database` AWS Glue's own read reports, whose members are spelled exactly as
/// `DatabaseInput`'s are: a pointer a patch addresses a member of the definition by is therefore
/// in the model of every database, and a member the record does not hold is reported by neither
/// API.
fn model(database: &glue::DatabaseEntry) -> Value {
    let mut input = Map::new();
    input.insert(NAME.to_string(), Value::from(database.name.clone()));
    if let Some(description) = &database.description {
        input.insert(DESCRIPTION.to_string(), Value::from(description.clone()));
    }
    if let Some(location) = &database.location_uri {
        input.insert(LOCATION_URI.to_string(), Value::from(location.clone()));
    }
    if let Some(parameters) = &database.parameters {
        input.insert(PARAMETERS.to_string(), string_map(parameters));
    }
    input.insert(
        CREATE_TABLE_DEFAULT_PERMISSIONS.to_string(),
        Value::Array(
            database
                .create_table_default_permissions
                .iter()
                .map(grant)
                .collect(),
        ),
    );
    if let Some(target) = &database.target_database {
        input.insert(TARGET_DATABASE.to_string(), target_database(target));
    }
    if let Some(federated) = &database.federated_database {
        input.insert(FEDERATED_DATABASE.to_string(), federated_database(federated));
    }
    Value::Object(Map::from_iter([
        (
            CATALOG_ID.to_string(),
            Value::from(database.catalog_id.clone()),
        ),
        (
            IDENTIFIER_PROPERTY.to_string(),
            Value::from(database.name.clone()),
        ),
        (DATABASE_INPUT.to_string(), Value::Object(input)),
    ]))
}

/// A name/value map as the model reports it.
fn string_map(parameters: &HashMap<String, String>) -> Value {
    let ordered: ::std::collections::BTreeMap<&String, &String> = parameters.iter().collect();
    Value::Object(
        ordered
            .into_iter()
            .map(|(key, value)| (key.clone(), Value::from(value.clone())))
            .collect(),
    )
}

/// One `CreateTableDefaultPermissions` entry as the model reports it: the principal the grant is
/// to and the permissions it carries.
fn grant(stored: &glue_types::PrincipalPermissions) -> Value {
    let mut entry = Map::new();
    if let Some(principal) = &stored.principal {
        let mut named = Map::new();
        if let Some(identifier) = &principal.data_lake_principal_identifier {
            named.insert(
                DATA_LAKE_PRINCIPAL_IDENTIFIER.to_string(),
                Value::from(identifier.clone()),
            );
        }
        entry.insert(PRINCIPAL.to_string(), Value::Object(named));
    }
    if let Some(permissions) = &stored.permissions {
        entry.insert(
            PERMISSIONS.to_string(),
            Value::Array(
                permissions
                    .iter()
                    .map(|permission| Value::from(permission.clone()))
                    .collect(),
            ),
        );
    }
    Value::Object(entry)
}

/// The `TargetDatabase` of a resource link as the model reports it.
fn target_database(stored: &glue_types::DatabaseIdentifier) -> Value {
    let mut reference = Map::new();
    if let Some(catalog_id) = &stored.catalog_id {
        reference.insert(CATALOG_ID.to_string(), Value::from(catalog_id.clone()));
    }
    if let Some(database) = &stored.database_name {
        reference.insert(
            TARGET_DATABASE_NAME.to_string(),
            Value::from(database.clone()),
        );
    }
    if let Some(region) = &stored.region {
        reference.insert(TARGET_REGION.to_string(), Value::from(region.clone()));
    }
    Value::Object(reference)
}

/// The `FederatedDatabase` of a federated database as the model reports it.
fn federated_database(stored: &glue_types::FederatedDatabase) -> Value {
    let mut reference = Map::new();
    if let Some(identifier) = &stored.identifier {
        reference.insert(
            FEDERATED_IDENTIFIER.to_string(),
            Value::from(identifier.clone()),
        );
    }
    if let Some(connection) = &stored.connection_name {
        reference.insert(CONNECTION_NAME.to_string(), Value::from(connection.clone()));
    }
    if let Some(connection_type) = &stored.connection_type {
        reference.insert(
            CONNECTION_TYPE.to_string(),
            Value::from(connection_type.clone()),
        );
    }
    Value::Object(reference)
}

/// What a resource model asks a database to be: the definition this path APPLIES, as the owning
/// service's own calls take it.
struct DesiredModel {
    /// The whole definition `CreateDatabase`/`UpdateDatabase` is given.
    input: glue_types::DatabaseInput,
}

impl DesiredModel {
    /// Read `properties` as the model of the database `identifier` in the catalog `catalog_id`, or
    /// state why the owning service would not take it.
    ///
    /// The identity is held to the resource's own: a read reports the name under both properties
    /// that carry it, so a model a client round-trips carries them, but only ever naming THIS
    /// database — the catalog folds a name when it stores it, so any casing of that name names it.
    fn read(
        identifier: &str,
        catalog_id: &str,
        properties: &Value,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut input = glue_types::DatabaseInput {
            name: identifier.to_string(),
            ..glue_types::DatabaseInput::default()
        };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => require_name(property, value, identifier)?,
                // The Data Catalog a database belongs to is part of where the resource IS, and
                // the reference this type is addressed by names only the database: a model that
                // asks for another catalog asks for a database nothing could then resolve.
                CATALOG_ID => super::require_value(property, value, catalog_id)?,
                DATABASE_INPUT => read_definition(identifier, value, &mut input)?,
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(Self { input })
    }
}

/// Read the `DatabaseInput` the model carries into the definition the owning service's calls take,
/// or state why that service would not take it.
fn read_definition(
    identifier: &str,
    value: &Value,
    input: &mut glue_types::DatabaseInput,
) -> Result<(), NativeRefusal> {
    let Some(definition) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{DATABASE_INPUT} must be an object carrying the database's definition"
        )));
    };
    for (member, carried) in definition {
        match member.as_str() {
            NAME => require_name(member, carried, identifier)?,
            DESCRIPTION => input.description = Some(text(member, carried)?),
            LOCATION_URI => input.location_uri = Some(text(member, carried)?),
            PARAMETERS => input.parameters = Some(read_string_map(member, carried)?),
            CREATE_TABLE_DEFAULT_PERMISSIONS => {
                input.create_table_default_permissions = Some(read_grants(carried)?);
            }
            TARGET_DATABASE => input.target_database = Some(read_target_database(carried)?),
            FEDERATED_DATABASE => {
                input.federated_database = Some(read_federated_database(carried)?);
            }
            other => {
                return Err(NativeRefusal::Invalid(format!(
                    "{other} is not a member of {DATABASE_INPUT}"
                )));
            }
        }
    }
    Ok(())
}

/// Check that `property` names THIS database: the catalog folds a name when it stores one, so a
/// value naming the database in any casing names it, and any other value asks for a different
/// resource.
fn require_name(property: &str, value: &Value, identifier: &str) -> Result<(), NativeRefusal> {
    let named = value.as_str().map(glue::fold_name);
    (named.as_deref() == Some(identifier))
        .then_some(())
        .ok_or_else(|| {
            NativeRefusal::Invalid(format!("{property} of this resource is {identifier}"))
        })
}

/// The name/value map `value` carries, or why it is not one.
fn read_string_map(
    property: &str,
    value: &Value,
) -> Result<HashMap<String, String>, NativeRefusal> {
    let Some(named) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{property} must be a map of names to values"
        )));
    };
    let mut parameters = HashMap::with_capacity(named.len());
    for (name, carried) in named {
        parameters.insert(name.clone(), text(name, carried)?);
    }
    Ok(parameters)
}

/// The `CreateTableDefaultPermissions` list `value` carries, or why it is not one.
fn read_grants(value: &Value) -> Result<Vec<glue_types::PrincipalPermissions>, NativeRefusal> {
    let Some(entries) = value.as_array() else {
        return Err(NativeRefusal::Invalid(format!(
            "{CREATE_TABLE_DEFAULT_PERMISSIONS} must be a list of grants"
        )));
    };
    let mut grants = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(members) = entry.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "every {CREATE_TABLE_DEFAULT_PERMISSIONS} entry must carry {PRINCIPAL} and \
                 {PERMISSIONS}"
            )));
        };
        let mut grant = glue_types::PrincipalPermissions::default();
        for (member, carried) in members {
            match member.as_str() {
                PRINCIPAL => grant.principal = Some(read_principal(carried)?),
                PERMISSIONS => grant.permissions = Some(read_text_list(member, carried)?),
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a member of a {CREATE_TABLE_DEFAULT_PERMISSIONS} entry"
                    )));
                }
            }
        }
        grants.push(grant);
    }
    Ok(grants)
}

/// The principal one grant is to, or why it is not one.
fn read_principal(value: &Value) -> Result<glue_types::DataLakePrincipal, NativeRefusal> {
    let Some(members) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{PRINCIPAL} must be an object carrying {DATA_LAKE_PRINCIPAL_IDENTIFIER}"
        )));
    };
    let mut principal = glue_types::DataLakePrincipal::default();
    for (member, carried) in members {
        match member.as_str() {
            DATA_LAKE_PRINCIPAL_IDENTIFIER => {
                principal.data_lake_principal_identifier = Some(text(member, carried)?);
            }
            other => {
                return Err(NativeRefusal::Invalid(format!(
                    "{other} is not a member of {PRINCIPAL}"
                )));
            }
        }
    }
    Ok(principal)
}

/// The `TargetDatabase` a resource link names, or why it is not one.
fn read_target_database(value: &Value) -> Result<glue_types::DatabaseIdentifier, NativeRefusal> {
    let Some(members) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{TARGET_DATABASE} must be an object naming the database it points at"
        )));
    };
    let mut reference = glue_types::DatabaseIdentifier::default();
    for (member, carried) in members {
        match member.as_str() {
            CATALOG_ID => reference.catalog_id = Some(text(member, carried)?),
            TARGET_DATABASE_NAME => reference.database_name = Some(text(member, carried)?),
            TARGET_REGION => reference.region = Some(text(member, carried)?),
            other => {
                return Err(NativeRefusal::Invalid(format!(
                    "{other} is not a member of {TARGET_DATABASE}"
                )));
            }
        }
    }
    Ok(reference)
}

/// The `FederatedDatabase` a federated database names, or why it is not one.
fn read_federated_database(value: &Value) -> Result<glue_types::FederatedDatabase, NativeRefusal> {
    let Some(members) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{FEDERATED_DATABASE} must be an object naming the federated source"
        )));
    };
    let mut reference = glue_types::FederatedDatabase::default();
    for (member, carried) in members {
        match member.as_str() {
            FEDERATED_IDENTIFIER => reference.identifier = Some(text(member, carried)?),
            CONNECTION_NAME => reference.connection_name = Some(text(member, carried)?),
            CONNECTION_TYPE => reference.connection_type = Some(text(member, carried)?),
            other => {
                return Err(NativeRefusal::Invalid(format!(
                    "{other} is not a member of {FEDERATED_DATABASE}"
                )));
            }
        }
    }
    Ok(reference)
}

/// The list of text `value` carries, or why it is not one.
fn read_text_list(property: &str, value: &Value) -> Result<Vec<String>, NativeRefusal> {
    let Some(entries) = value.as_array() else {
        return Err(NativeRefusal::Invalid(format!(
            "{property} must be a list of values"
        )));
    };
    entries
        .iter()
        .map(|entry| text(property, entry))
        .collect::<Result<Vec<String>, NativeRefusal>>()
}
