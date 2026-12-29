// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue PARTITION arms: the partition an `AWS::Glue::Partition` declares on one of the
//! Data Catalog tables [`super::platform_services`] creates. One file of [`super`]'s per-type
//! arms, dispatched to by its `Provisioner`.
//!
//! A partition is a resource OF a catalog table rather than a named resource of its own:
//! `CreatePartition` takes no identifier and takes the catalog, the database, the table and the
//! partition's own VALUES — the values `GetPartition`, `UpdatePartition` and `DeletePartition`
//! each address one by — so those four ARE the partition's identity, and the physical id of one
//! is them joined ([`glue_partition_identity`]), which is what the type's `Ref` returns. A
//! generated `<stack>-<logical id>-<unique id>` would name no partition the Data Catalog holds
//! at all.
//!
//! The type's properties ARE `CreatePartition`'s own members — `CatalogId`, `DatabaseName`,
//! `TableName` and the whole `PartitionInput` structure, named identically on both sides — so
//! the resolved property document IS the request, and nothing in it is CloudFormation's to
//! decide: a partition carries no name, its identity being the values its own declaration
//! states.
//!
//! The type publishes no `Tags` property and `CreatePartition` takes no tags: a partition is
//! not a resource AWS Glue holds tags on, so nothing is propagated to one.

use super::*;

/// `AWS::Glue::Partition`: "Ref returns the ID of the resource", which for this type is the
/// composite identity a partition is addressed by — the catalog, the database, the table and
/// the partition's values ([`glue_partition_identity`]).
pub(in crate::state) const GLUE_PARTITION: &str = "AWS::Glue::Partition";

/// The property a declaration states the partition's definition in, which is the
/// `PartitionInput` member `CreatePartition` and `UpdatePartition` take it as.
const GLUE_PARTITION_INPUT_PROPERTY: &str = "PartitionInput";

/// The member of that input structure carrying the partition's VALUES: "the values of the
/// partition", which are what identifies one inside its table.
const GLUE_PARTITION_VALUES_MEMBER: &str = "Values";

/// The member `GetPartition` and `DeletePartition` take those values as, and the one
/// `UpdatePartition` takes the values of the partition it is CHANGING as.
const GLUE_PARTITION_VALUES_MEMBER_READ: &str = "PartitionValues";
const GLUE_PARTITION_VALUES_MEMBER_UPDATE: &str = "PartitionValueList";

/// The property the TABLE the partition belongs to is named in, which every call about a
/// partition takes as its own `TableName`.
const GLUE_PARTITION_TABLE_NAME_PROPERTY: &str = "TableName";

/// The member of `GetPartition`'s answer that carries the partition itself, whose members are
/// spelled exactly as `PartitionInput`'s are.
const REPORTED_PARTITION: &str = "Partition";

/// The physical resource id an `AWS::Glue::Partition` declaration resolves to: the catalog, the
/// database, the table and the partition's values, joined with
/// [`crate::state::template::COMPOSITE_IDENTITY_SEPARATOR`] — the four things `CreatePartition`
/// takes to make one and `GetPartition`, `UpdatePartition` and `DeletePartition` each take to
/// address it.
///
/// The catalog half is the `CatalogId` the declaration states or, where it states none, the
/// account's own catalog — which is that member's own documented default across the Data
/// Catalog ("If none is provided, the Amazon Web Services account ID is used by default"), so
/// the identity names the catalog the partition was really created in either way.
///
/// `None` for a declaration that names no database, no table or no partition values: such a
/// declaration identifies no partition at all, so the resource keeps the identity the naming
/// rules computed and AWS Glue's own validation of the missing member is what judges it.
pub(in crate::state) fn glue_partition_identity(properties: &Value) -> Option<String> {
    let separator = crate::state::template::COMPOSITE_IDENTITY_SEPARATOR;
    let database = declared_text(properties, GLUE_DATABASE_NAME_PROPERTY)?;
    let table = declared_text(properties, GLUE_PARTITION_TABLE_NAME_PROPERTY)?;
    let values = declared_partition_values(properties)?;
    let catalog = declared_text(properties, GLUE_CATALOG_ID_PROPERTY)
        .unwrap_or_else(|| ::emulator_server::emulator_account_id().to_string());
    let mut parts = vec![catalog, database, table];
    parts.extend(values);
    Some(parts.join(separator))
}

/// The partition's VALUES as its declaration states them, or `None` where it states none at
/// all — which identifies no partition.
fn declared_partition_values(properties: &Value) -> Option<Vec<String>> {
    let values = properties
        .get(GLUE_PARTITION_INPUT_PROPERTY)?
        .get(GLUE_PARTITION_VALUES_MEMBER)?
        .as_array()?;
    let values: Vec<String> = values.iter().filter_map(scalar_text).collect();
    if values.is_empty() {
        return None;
    }
    Some(values)
}

/// Create the partition an `AWS::Glue::Partition` declares, in the table its declaration names,
/// so a client that deployed the stack and then calls `glue GetPartition` or `GetPartitions`
/// with the values the stack publishes reads the partition back rather than an
/// `EntityNotFoundException`.
///
/// The partition is created in the service that OWNS it, so everything the declaration states
/// is resolved by AWS Glue exactly as it is for a client's own call: a database or a table the
/// Data Catalog does not hold, values that do not match the table's partition keys, and a
/// partition the table already holds are all that service's refusals, which fail the resource
/// and roll the stack back rather than publishing a partition nothing holds.
pub(super) async fn create_glue_partition(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = glue_partition_scope(&resource.properties);
    if let Some(input) = resource.properties.get(GLUE_PARTITION_INPUT_PROPERTY) {
        request.insert(GLUE_PARTITION_INPUT_PROPERTY.to_string(), input.clone());
    }
    call_glue(ctx, region, "CreatePartition", &Value::Object(request)).await?;
    // `CreatePartition` answers nothing and the type publishes no `Fn::GetAtt` attribute: the
    // identity in force is the composite one the declaration already states.
    Ok(Created::default())
}

/// Apply a changed `AWS::Glue::Partition` declaration to the partition the stack created.
///
/// `UpdatePartition` takes the whole `PartitionInput` against the values of the partition being
/// changed, so the declaration this deployment states IS that input. The values themselves are
/// part of the partition's IDENTITY, so a declaration restating them asks for a DIFFERENT
/// partition, which the deployment replaces ([`super::provisioning::is_same_resource`]) — this
/// arm is therefore only ever reached where the values are unchanged, which is why the
/// declaration's own values address the partition to change and the resource's record is not
/// read for them.
pub(super) async fn update_glue_partition(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = glue_partition_scope(declared);
    let values = request
        .remove(GLUE_PARTITION_VALUES_MEMBER_READ)
        .unwrap_or_else(|| Value::Array(Vec::new()));
    request.insert(GLUE_PARTITION_VALUES_MEMBER_UPDATE.to_string(), values);
    request.insert(
        GLUE_PARTITION_INPUT_PROPERTY.to_string(),
        declared
            .get(GLUE_PARTITION_INPUT_PROPERTY)
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new())),
    );
    call_glue(ctx, region, "UpdatePartition", &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Delete the partition a stack created, addressed by the catalog, the database, the table and
/// the values AWS Glue keys one by — which its declaration carries and which are this
/// resource's physical id.
///
/// A partition that service no longer holds (`EntityNotFoundException`, judged on the CODE and
/// never on a message that carries the request's own names) is already in the state the delete
/// asks for — as is one whose table or database is already gone, which answers the same code.
pub(super) async fn delete_glue_partition(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = Value::Object(glue_partition_scope(&resource.properties));
    match call_glue(ctx, region, "DeletePartition", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The partition as AWS Glue reports it, for drift detection: its own read's `Partition`
/// document, reported under the property the type declares that definition in, beside the
/// catalog, database and table the partition belongs to. The `Partition` shape's members are
/// spelled exactly as `PartitionInput`'s are, so a declared member is compared against the one
/// AWS Glue holds.
pub(super) async fn describe_glue_partition(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = Value::Object(glue_partition_scope(&resource.properties));
    match call_glue(ctx, region, "GetPartition", &request).await {
        Ok(answer) => {
            let partition = reported_member(&answer, REPORTED_PARTITION);
            let mut actual = Map::new();
            for member in [
                GLUE_CATALOG_ID_PROPERTY,
                GLUE_DATABASE_NAME_PROPERTY,
                GLUE_PARTITION_TABLE_NAME_PROPERTY,
            ] {
                if let Some(reported) = partition.get(member) {
                    actual.insert(member.to_string(), reported.clone());
                }
            }
            actual.insert(GLUE_PARTITION_INPUT_PROPERTY.to_string(), partition);
            Ok(Some(Value::Object(actual)))
        }
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The catalog, the database, the table and the VALUES a request about one partition is
/// addressed by, read off a declaration — the four AWS Glue keys a partition by, each sent
/// only where the declaration states it, a member it leaves out being that member's own
/// documented default or the omission that service's own validation judges.
fn glue_partition_scope(declared: &Value) -> Map<String, Value> {
    let mut request = glue_table_scope(declared);
    if let Some(table) = declared_text(declared, GLUE_PARTITION_TABLE_NAME_PROPERTY) {
        request.insert(
            GLUE_PARTITION_TABLE_NAME_PROPERTY.to_string(),
            Value::String(table),
        );
    }
    if let Some(values) = declared
        .get(GLUE_PARTITION_INPUT_PROPERTY)
        .and_then(|input| input.get(GLUE_PARTITION_VALUES_MEMBER))
    {
        request.insert(
            GLUE_PARTITION_VALUES_MEMBER_READ.to_string(),
            values.clone(),
        );
    }
    request
}
