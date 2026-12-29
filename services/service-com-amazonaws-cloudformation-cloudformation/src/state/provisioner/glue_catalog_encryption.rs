// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue DATA CATALOG ENCRYPTION arm: the setting an
//! `AWS::Glue::DataCatalogEncryptionSettings` declares for one Data Catalog. One file of
//! [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! The setting is no entity of AWS Glue's own: a catalog carries exactly ONE encryption
//! configuration, which `PutDataCatalogEncryptionSettings` REPLACES and
//! `GetDataCatalogEncryptionSettings` reports, each addressed by the `CatalogId` and nothing
//! else — so that service mints no identifier for one and the type declares no name. What
//! identifies the resource is therefore the catalog the setting is ON, which is what its `Ref`
//! returns ([`crate::state::template::composite_identity_properties`]), and re-pointing it at
//! another catalog asks for a DIFFERENT resource: the catalog this one is on would keep the
//! configuration it put there.
//!
//! A stack that declares the setting and puts nothing leaves a catalog whose later writes are
//! not encrypted at all and whose connection passwords are returned in the clear — the opposite
//! of what the declaration asked for — so the configuration is put here through that service's
//! own call, which resolves the key the declaration names exactly as it does for a client's own
//! call.
//!
//! The type's two properties ARE that call's own members, named identically on both sides, so
//! the resolved property document IS the request.

use super::*;

/// `AWS::Glue::DataCatalogEncryptionSettings`: "Ref returns the catalog id" — the one value
/// every call about a catalog's encryption configuration takes.
pub(in crate::state) const GLUE_DATA_CATALOG_ENCRYPTION_SETTINGS: &str =
    "AWS::Glue::DataCatalogEncryptionSettings";

/// The property that IS this resource's identity: the Data Catalog the configuration is on.
pub(in crate::state) const GLUE_DATA_CATALOG_ENCRYPTION_IDENTITY: &[&str] =
    &[GLUE_CATALOG_ID_PROPERTY];

/// The property the configuration itself is declared in, which is the
/// `DataCatalogEncryptionSettings` member the put and the read both carry it as.
const GLUE_ENCRYPTION_SETTINGS_PROPERTY: &str = "DataCatalogEncryptionSettings";

/// The two members of that configuration, and the value each carries when nothing encrypts the
/// catalog: "DISABLED" is the catalog encryption mode of a catalog whose writes are not
/// encrypted ("if `SSE-KMS` … is `DISABLED`, no encryption at rest"), and a catalog that does
/// not encrypt connection passwords returns them unencrypted.
const GLUE_ENCRYPTION_AT_REST_MEMBER: &str = "EncryptionAtRest";
const GLUE_CONNECTION_PASSWORD_ENCRYPTION_MEMBER: &str = "ConnectionPasswordEncryption";
const GLUE_CATALOG_ENCRYPTION_MODE_MEMBER: &str = "CatalogEncryptionMode";
const GLUE_CATALOG_ENCRYPTION_DISABLED: &str = "DISABLED";
const GLUE_RETURN_PASSWORD_ENCRYPTED_MEMBER: &str = "ReturnConnectionPasswordEncrypted";

/// Put the encryption configuration an `AWS::Glue::DataCatalogEncryptionSettings` declares onto
/// the catalog its declaration names, so a client that deployed the stack and then calls
/// `glue GetDataCatalogEncryptionSettings` reads back the configuration the stack asked for —
/// and so the catalog's later writes really are encrypted under the key it names.
///
/// The type publishes no `Tags` property and the call takes none: the configuration is no
/// resource AWS Glue holds tags on, so nothing is propagated to one.
pub(super) async fn put_glue_data_catalog_encryption_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = catalog_encryption_request(
        &resource.properties,
        resource
            .properties
            .get(GLUE_ENCRYPTION_SETTINGS_PROPERTY)
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new())),
    );
    call_glue(
        ctx,
        region,
        "PutDataCatalogEncryptionSettings",
        &Value::Object(request),
    )
    .await?;
    // The call answers nothing, and the type publishes no `Fn::GetAtt` attribute: the identity
    // in force is the catalog the declaration already states.
    Ok(Created::default())
}

/// Apply a changed declaration to the catalog's configuration: the same put, with the
/// configuration this deployment states — "the security configuration is applied to every
/// catalog write thereafter", so replacing it IS the update.
pub(super) async fn update_glue_data_catalog_encryption_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let request = catalog_encryption_request(
        &resource.properties,
        declared
            .get(GLUE_ENCRYPTION_SETTINGS_PROPERTY)
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new())),
    );
    call_glue(
        ctx,
        region,
        "PutDataCatalogEncryptionSettings",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::default())
}

/// Remove the configuration a stack put on a catalog.
///
/// There is no call that DELETES a catalog's encryption configuration — the catalog always
/// carries one — so the resource leaving the stack returns the catalog to the configuration of
/// a catalog nothing encrypts: the catalog encryption mode `DISABLED`, and connection passwords
/// returned unencrypted. Leaving the stack's configuration in place would keep a catalog
/// encrypted under a key the template no longer declares, which is not the state the delete
/// asks for.
pub(super) async fn reset_glue_data_catalog_encryption_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = catalog_encryption_request(
        &resource.properties,
        serde_json::json!({
            GLUE_ENCRYPTION_AT_REST_MEMBER: {
                GLUE_CATALOG_ENCRYPTION_MODE_MEMBER: GLUE_CATALOG_ENCRYPTION_DISABLED,
            },
            GLUE_CONNECTION_PASSWORD_ENCRYPTION_MEMBER: {
                GLUE_RETURN_PASSWORD_ENCRYPTED_MEMBER: false,
            },
        }),
    );
    call_glue(
        ctx,
        region,
        "PutDataCatalogEncryptionSettings",
        &Value::Object(request),
    )
    .await?;
    Ok(())
}

/// The catalog's encryption configuration as AWS Glue reports it, for drift detection: the
/// `DataCatalogEncryptionSettings` its own read answers with, reported under the property the
/// type declares it as, beside the catalog it is on. The shapes are the same on both sides, so
/// a declared member is compared against the one AWS Glue holds.
pub(super) async fn describe_glue_data_catalog_encryption_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = Value::Object(glue_catalog_scope(&resource.properties));
    match call_glue(ctx, region, "GetDataCatalogEncryptionSettings", &request).await {
        Ok(answer) => {
            let mut actual = glue_catalog_scope(&resource.properties);
            actual.insert(
                GLUE_ENCRYPTION_SETTINGS_PROPERTY.to_string(),
                reported_member(&answer, GLUE_ENCRYPTION_SETTINGS_PROPERTY),
            );
            Ok(Some(Value::Object(actual)))
        }
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// One `PutDataCatalogEncryptionSettings` request: the catalog the declaration names — or
/// nothing, which is that member's own documented default, the account's own catalog — and the
/// configuration to put.
fn catalog_encryption_request(declared: &Value, settings: Value) -> Map<String, Value> {
    let mut request = glue_catalog_scope(declared);
    request.insert(GLUE_ENCRYPTION_SETTINGS_PROPERTY.to_string(), settings);
    request
}
