// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue USER-DEFINED FUNCTION arms: the function an `AWS::Glue::UserDefinedFunction`
//! declares in one of the Data Catalog databases [`super::platform_services`] creates. One file
//! of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! A user-defined function is a resource OF a catalog database: `CreateUserDefinedFunction`
//! takes the catalog, the database and the whole `FunctionInput`, and `GetUserDefinedFunction`,
//! `UpdateUserDefinedFunction` and `DeleteUserDefinedFunction` each address one by the catalog,
//! the database and the function's own name — so a stack that declares one and creates nothing
//! leaves a deployment whose Hive-compatible queries have no function to call:
//! `GetUserDefinedFunction` answers `EntityNotFoundException` for a resource the stack reported
//! as created.
//!
//! The type's properties ARE `CreateUserDefinedFunction`'s own members — `CatalogId`,
//! `DatabaseName` and the members of the `FunctionInput` structure, named identically on both
//! sides — so the resolved property document IS the request, with the one member CloudFormation
//! decides set inside that input on the way out: the function's `FunctionName`, which is the
//! identifier every AWS Glue operation on one takes.
//!
//! "Ref returns the Amazon Resource Name (ARN) of the function", which is the Data Catalog's own
//! layout for one ([`glue_user_defined_function_arn`]) — the naming rules compute the NAME, so
//! the ARN the create reports is the identity in force, and the calls about an existing function
//! take the name off the resource's own declaration.
//!
//! The type publishes no `Tags` property and that call takes no tags: a function is not a
//! resource AWS Glue holds tags on, so nothing is propagated to one.

use super::*;

/// `AWS::Glue::UserDefinedFunction`: "Ref returns the Amazon Resource Name (ARN) of the
/// function" — the Data Catalog's own layout for one. The `FunctionName` the declaration states
/// inside the `FunctionInput` the owning API takes the definition in
/// ([`crate::state::template::declared_name_paths`]) is the name the function is HELD under,
/// which every call about one addresses it by.
pub(in crate::state) const GLUE_USER_DEFINED_FUNCTION: &str = "AWS::Glue::UserDefinedFunction";

/// The resource type a user-defined function is addressed by in a Data Catalog ARN
/// (`arn:aws:glue:<region>:<catalog>:userDefinedFunction/<database>/<name>`): a function is
/// addressed under the database that holds it, exactly as a table is.
const GLUE_FUNCTION_ARN_RESOURCE_TYPE: &str = "userDefinedFunction";

/// The attribute the type publishes for that ARN, so a template reading it back through
/// `Fn::GetAtt` gets the same value the `Ref` resolves to.
const ARN_ATTRIBUTE: &str = "Arn";

/// The property a declaration states the function's definition in, which is the
/// `UserDefinedFunctionInput` the create and the update both take it as.
pub(in crate::state) const GLUE_FUNCTION_INPUT_PROPERTY: &str = "FunctionInput";

/// The member of that input structure — and of every call about one function — that carries the
/// function's NAME. Unlike the catalog's databases and tables, whose input structures spell the
/// name `Name` (`GLUE_INPUT_NAME_MEMBER`), a function's is its full noun.
pub(in crate::state) const GLUE_FUNCTION_NAME_MEMBER: &str = "FunctionName";

/// The nested member path a function's name is stated at, read as the resource's physical id.
/// The nested member paths a function's name is stated at, read as the resource's physical id:
/// the `FunctionName` the owning API takes it as, and the `Name` a declaration may spell it as
/// inside the same structure — either names the same function, and the create submits it as the
/// member that API takes.
pub(in crate::state) const GLUE_FUNCTION_NAME_PATH: &[&str] = &[
    GLUE_FUNCTION_INPUT_PROPERTY,
    GLUE_FUNCTION_NAME_MEMBER,
];

/// Those paths, as the list of alternatives the naming rules read a nested name from.
pub(in crate::state) const GLUE_FUNCTION_NAME_PATHS: &[&[&str]] = &[
    GLUE_FUNCTION_NAME_PATH,
    &[GLUE_FUNCTION_INPUT_PROPERTY, GLUE_INPUT_NAME_MEMBER],
];

/// The members of `UserDefinedFunctionInput` the type publishes, which a declaration may state
/// as properties of its own rather than inside the input structure the owning API takes the
/// definition in (`smithy_query(query="shape",shape="UserDefinedFunctionInput")`). Either
/// spelling describes the same function, so both reach that call as the one input it takes.
const GLUE_FUNCTION_INPUT_MEMBERS: &[&str] = &[
    "ClassName",
    "OwnerName",
    "OwnerType",
    "FunctionType",
    "ResourceUris",
    "ArtifactLocation",
    "GovernanceMode",
];

/// The member of `GetUserDefinedFunction`'s answer that carries the function itself, whose
/// members are spelled exactly as `UserDefinedFunctionInput`'s are.
const REPORTED_USER_DEFINED_FUNCTION: &str = "UserDefinedFunction";

/// Create the user-defined function an `AWS::Glue::UserDefinedFunction` declares, in the
/// database its declaration names, so a client that deployed the stack and then calls
/// `glue GetUserDefinedFunction` with the name the stack publishes reads the function back
/// rather than an `EntityNotFoundException`.
///
/// The function is created in the service that OWNS it, so everything the declaration states is
/// resolved by AWS Glue exactly as it is for a client's own call: a database the Data Catalog
/// does not hold and a name that database already holds a function under are its refusals,
/// which fail the resource and roll the stack back rather than publishing a function nothing
/// holds.
pub(super) async fn create_glue_user_defined_function(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let name = declared_function_name(resource);
    let mut request = glue_table_scope(&resource.properties);
    request.insert(
        GLUE_FUNCTION_INPUT_PROPERTY.to_string(),
        named_function_input(&resource.properties, &name),
    );
    call_glue(
        ctx,
        region,
        "CreateUserDefinedFunction",
        &Value::Object(request),
    )
    .await?;
    // The create answers nothing, so the identity in force is the one the TYPE publishes: the
    // function's ARN, which the naming rules compute no stand-in for.
    let arn = glue_user_defined_function_arn(region, &resource.properties, &name);
    let mut attributes = BTreeMap::new();
    attributes.insert(ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Apply a changed `AWS::Glue::UserDefinedFunction` declaration to the function the stack
/// created.
///
/// `UpdateUserDefinedFunction` takes the whole `FunctionInput` over again, against the catalog,
/// the database and the `FunctionName` the function is held under — so the declaration this
/// deployment states IS that input, and the function keeps its identity. A declaration stating a
/// different name names a function under a different ARN, which is a different resource
/// ([`super::provisioning::is_same_resource`]), so this arm is only ever reached where the
/// declared name is unchanged.
pub(super) async fn update_glue_user_defined_function(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let name = declared_function_name(resource);
    let mut request = glue_function_address(declared, &name);
    request.insert(
        GLUE_FUNCTION_INPUT_PROPERTY.to_string(),
        named_function_input(declared, &name),
    );
    call_glue(
        ctx,
        region,
        "UpdateUserDefinedFunction",
        &Value::Object(request),
    )
    .await?;
    Ok(Created::default())
}

/// Delete the function a stack created, addressed by the catalog, the database and its own name
/// — the three its declaration carries, this resource's physical id being the function's ARN.
///
/// A function AWS Glue no longer holds (`EntityNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own names) is already in the state the delete asks
/// for — as is one whose database is already gone, which answers the same code.
pub(super) async fn delete_glue_user_defined_function(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = Value::Object(glue_function_address(
        &resource.properties,
        &declared_function_name(resource),
    ));
    match call_glue(ctx, region, "DeleteUserDefinedFunction", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The function as AWS Glue reports it, for drift detection: its own read's
/// `UserDefinedFunction` document, reported under the property the type declares that definition
/// in, beside the database that holds it. That shape's members are spelled exactly as
/// `UserDefinedFunctionInput`'s are, so a declared member is compared against the one AWS Glue
/// holds.
pub(super) async fn describe_glue_user_defined_function(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = Value::Object(glue_function_address(
        &resource.properties,
        &declared_function_name(resource),
    ));
    match call_glue(ctx, region, "GetUserDefinedFunction", &request).await {
        Ok(answer) => {
            let function = reported_member(&answer, REPORTED_USER_DEFINED_FUNCTION);
            let mut actual = Map::new();
            for member in [GLUE_CATALOG_ID_PROPERTY, GLUE_DATABASE_NAME_PROPERTY] {
                if let Some(reported) = function.get(member) {
                    actual.insert(member.to_string(), reported.clone());
                }
            }
            actual.insert(GLUE_FUNCTION_INPUT_PROPERTY.to_string(), function);
            Ok(Some(Value::Object(actual)))
        }
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The three members that address ONE function: the catalog and the database its declaration
/// names, and the function's own name.
fn glue_function_address(declared: &Value, name: &str) -> Map<String, Value> {
    let mut request = glue_table_scope(declared);
    request.insert(
        GLUE_FUNCTION_NAME_MEMBER.to_string(),
        Value::String(name.to_string()),
    );
    request
}

/// The NAME the function is held under: the one the declaration states, wherever it states it
/// ([`GLUE_FUNCTION_NAME_PATHS`], and the `FunctionName` property beside them), and otherwise the
/// identity the naming rules computed for the resource — which is that same name wherever the
/// declaration carries one, so the fallback only ever serves a declaration that names the
/// function nowhere, whose omission of the required member is AWS Glue's own to judge.
fn declared_function_name(resource: &StoredResource) -> String {
    GLUE_FUNCTION_NAME_PATHS
        .iter()
        .find_map(|path| {
            crate::state::template::property_at(&resource.properties, path).and_then(scalar_text)
        })
        .or_else(|| declared_text(&resource.properties, GLUE_FUNCTION_NAME_MEMBER))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| resource.physical_resource_id.clone())
}

/// The ARN the Data Catalog addresses one function by: its own namespace, the Region the stack
/// belongs to, the catalog the declaration names (or the account's own, which is that member's
/// documented default) and the function's place under the database that holds it — built through
/// the one minter every Data Catalog ARN of this service's is built with
/// ([`super::lake_formation_permissions::glue_arn`]).
fn glue_user_defined_function_arn(region: &str, declared: &Value, name: &str) -> String {
    let database = declared_text(declared, GLUE_DATABASE_NAME_PROPERTY).unwrap_or_default();
    super::lake_formation_permissions::glue_arn(
        region,
        declared_text(declared, GLUE_CATALOG_ID_PROPERTY).as_deref(),
        &format!("{GLUE_FUNCTION_ARN_RESOURCE_TYPE}/{database}/{name}"),
    )
}

/// The function's declared definition with the NAME CloudFormation decided set inside it,
/// leaving every other member the declaration states where it is — and making the structure
/// where a declaration carries none, so the create still names the function the stack published.
///
/// A member the declaration states as a PROPERTY of its own rather than inside that structure
/// travels in it too ([`GLUE_FUNCTION_INPUT_MEMBERS`]): the type publishes the definition's
/// members either way, and the owning API takes exactly one input.
fn named_function_input(declared: &Value, name: &str) -> Value {
    let mut input = declared
        .get(GLUE_FUNCTION_INPUT_PROPERTY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(Map::new);
    for member in GLUE_FUNCTION_INPUT_MEMBERS {
        if input.contains_key(*member) {
            continue;
        }
        if let Some(value) = declared.get(*member) {
            input.insert((*member).to_string(), value.clone());
        }
    }
    // A declaration that spelled the name as the structure's `Name` states the same function;
    // the member AWS Glue takes it as is the one the create sends, so the other is not carried
    // beside it.
    input.remove(GLUE_INPUT_NAME_MEMBER);
    input.insert(
        GLUE_FUNCTION_NAME_MEMBER.to_string(),
        Value::String(name.to_string()),
    );
    Value::Object(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the definition one `CreateUserDefinedFunction` carries is the whole of what the
    /// declaration states about the function, wherever it states it — inside the input structure
    /// the owning API takes it in, as properties of the type's own, or both — with the name
    /// CloudFormation decided carried as the member that API takes it as.
    ///
    /// The rows differ along where the declaration states each member, which members it states,
    /// and how it spells the name.
    #[test]
    fn the_declared_definition_reaches_the_create_whichever_way_it_is_stated() {
        /// One row: the case, the declared properties, and the members the submitted input
        /// must carry.
        type Row = (&'static str, Value, &'static [(&'static str, &'static str)]);
        let rows: &[Row] = &[
            (
                "every member inside the input structure",
                serde_json::json!({
                    "CatalogId": "000000000000",
                    "DatabaseName": "estate",
                    "FunctionInput": {
                        "FunctionName": "declared",
                        "ClassName": "com.example.Redact",
                        "OwnerName": "platform",
                        "OwnerType": "USER",
                    },
                }),
                &[
                    ("FunctionName", "stack-decided"),
                    ("ClassName", "com.example.Redact"),
                    ("OwnerName", "platform"),
                    ("OwnerType", "USER"),
                ],
            ),
            (
                "every member as a property of the type's own",
                serde_json::json!({
                    "CatalogId": "000000000000",
                    "DatabaseName": "estate",
                    "FunctionName": "declared",
                    "ClassName": "com.example.Redact",
                    "OwnerName": "platform",
                    "OwnerType": "USER",
                }),
                &[
                    ("FunctionName", "stack-decided"),
                    ("ClassName", "com.example.Redact"),
                    ("OwnerName", "platform"),
                    ("OwnerType", "USER"),
                ],
            ),
            (
                "the name inside the structure and the rest beside it",
                serde_json::json!({
                    "FunctionInput": { "FunctionName": "declared" },
                    "ClassName": "com.example.Redact",
                }),
                &[
                    ("FunctionName", "stack-decided"),
                    ("ClassName", "com.example.Redact"),
                ],
            ),
            (
                "the name spelled as the structure's own Name",
                serde_json::json!({
                    "FunctionInput": { "Name": "declared", "ClassName": "com.example.Redact" },
                }),
                &[
                    ("FunctionName", "stack-decided"),
                    ("ClassName", "com.example.Redact"),
                ],
            ),
            (
                "a declaration stating nothing but the name",
                serde_json::json!({ "FunctionName": "declared" }),
                &[("FunctionName", "stack-decided")],
            ),
        ];
        for (case, declared, expected) in rows {
            let input = named_function_input(declared, "stack-decided");
            for (member, value) in *expected {
                assert_eq!(
                    input.get(*member).and_then(Value::as_str),
                    Some(*value),
                    "case {case:?}: expected the submitted input's {member} to be {value:?}, got \
                     {input}"
                );
            }
            // The structure's own `Name` is never carried beside the member AWS Glue takes the
            // name as: one input states one name.
            assert!(
                input.get(GLUE_INPUT_NAME_MEMBER).is_none(),
                "case {case:?}: expected no {GLUE_INPUT_NAME_MEMBER} beside the function's name, \
                 got {input}"
            );
        }
    }
}
