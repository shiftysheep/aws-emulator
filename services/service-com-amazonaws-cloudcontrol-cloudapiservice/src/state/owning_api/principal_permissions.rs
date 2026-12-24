// SPDX-License-Identifier: CC0-1.0

//! `AWS::LakeFormation::PrincipalPermissions`, as the grants live in AWS Lake Formation itself.
//!
//! A resource of this type IS one grant of Data Catalog permissions: `lakeformation:GrantPermissions`
//! records what a principal holds on a Data Catalog resource, `lakeformation:RevokePermissions` takes
//! it away and `lakeformation:ListPermissions` reports it
//! (`smithy_query(query="operation",operation="ListPermissions")` of the `lakeformation` model:
//! `POST /ListPermissions`, taking the `CatalogId`, the `Resource` the grants are on, `MaxResults` and
//! a `NextToken`). So a listing of this type is THAT call: the grants a client reads through Cloud
//! Control API are the grants Lake Formation holds, whichever API made them, and a grant that service
//! no longer holds is one no listing here reports.
//!
//! ## Why the enumeration is called with the request's `ResourceModel`
//!
//! Lake Formation enumerates the grants OF A RESOURCE rather than every grant an account holds, so the
//! type's list handler cannot be called without the resource whose grants are wanted: that is the
//! `required` its provider's `handlers.list.handlerSchema` declares, which
//! [`super::super::list_handler_input`] holds the service to before anything is listed. The model is
//! therefore the handler's INPUT — the scope of the enumeration — rather than a filter over an answer,
//! which is why a listing of this type is not narrowed again by it
//! ([`super::listing_is_scoped_by_the_model`]).
//!
//! ## What a listed model carries
//!
//! Catalog source: the `AWS::LakeFormation::PrincipalPermissions` resource provider schema's
//! `properties` — `Catalog`, `Principal`, `Resource`, `Permissions` and `PermissionsWithGrantOption`,
//! which that schema states under the names Lake Formation's own calls take them, plus the two it
//! declares `readOnlyProperties` and points `primaryIdentifier` at: `PrincipalIdentifier`, the
//! principal as its own structure, and `ResourceIdentifier`, the resource as its own. Each record
//! `ListPermissions` answers carries the principal, the resource and the two permission lists, so a
//! listing reports the whole model of every grant rather than an identity it would have to read again
//! ([`super::super::LISTED_IN_FULL`]).
//!
//! The identity of a grant is the PAIR it binds — a grant declares no name of its own — so the
//! primary identifier is those two halves joined by the registry's delimiter, rendered exactly as the
//! deployment path of this emulator renders them
//! (`service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/lake_formation_permissions.rs`,
//! whose `principal_identifier` and `resource_identifier` are the same two documents): one grant has
//! one identity, whichever API a client reaches it through.

use ::serde_json::{Map, Value};

use super::super::COMPOUND_IDENTIFIER_DELIMITER;
use super::MAX_OWNING_PAGES;

/// The `TypeName` this module stands behind.
pub const TYPE_NAME: &str = "AWS::LakeFormation::PrincipalPermissions";

/// The property the type's schema names the principal half of its composite primary identifier,
/// which is the FIRST pointer of that identifier.
pub const IDENTIFIER_PROPERTY: &str = "PrincipalIdentifier";

/// The property the type's schema names the resource half of that identifier.
const RESOURCE_IDENTIFIER_PROPERTY: &str = "ResourceIdentifier";

/// The properties the type states under the names Lake Formation's own calls take them.
const CATALOG: &str = "Catalog";
const PRINCIPAL: &str = "Principal";
const RESOURCE: &str = "Resource";
const PERMISSIONS: &str = "Permissions";
const PERMISSIONS_WITH_GRANT_OPTION: &str = "PermissionsWithGrantOption";

/// The owning service, as its own model names it on the wire (`sigv4Name`/`endpointPrefix`
/// `lakeformation`), and the URI its enumeration binds (`POST /ListPermissions`). That service speaks
/// `restJson1`, so the call carries its request as a JSON document and answers one.
const LAKEFORMATION_SIGNING_NAME: &str = "lakeformation";
const LIST_PERMISSIONS_URI: &str = "/ListPermissions";

/// The members the enumeration takes and answers.
const CATALOG_ID_MEMBER: &str = "CatalogId";
const MAX_RESULTS_MEMBER: &str = "MaxResults";
const NEXT_TOKEN_MEMBER: &str = "NextToken";
const PRINCIPAL_RESOURCE_PERMISSIONS_MEMBER: &str = "PrincipalResourcePermissions";

/// The members a reported `Resource` names the Data Catalog it lives in with: `CatalogId` for every
/// kind of it, `Id` for the catalog itself and `TableCatalogId` for a data cells filter ("the ID of
/// the catalog to which the table belongs"), as that service's own model declares them
/// (`smithy_query(query="shape",shape="Resource")` and the shapes its members target).
const CATALOG_ID_MEMBERS: &[&str] = &[CATALOG_ID_MEMBER, "Id", "TableCatalogId"];

/// The page size each call of that enumeration asks for: the published maximum of
/// `ListPermissions$MaxResults` (`range 1..1000`), so one window is walked in as few calls as that
/// operation allows.
const LISTED_PAGE_SIZE: i64 = 1000;

/// The error shapes the FRAMEWORK answers a hop that reached no emulated service with, rather than
/// shapes any operation of the owning service declares: a deployment that does not carry Lake
/// Formation at all says nothing about the account's grants, which is a different fact from that
/// service refusing the enumeration.
const UNREACHED_SERVICE_SHAPES: &[&str] = &["UnknownService", "AmbiguousService"];

/// The member a `restJson1` failure words its diagnostic in.
const MESSAGE_MEMBER: &str = "Message";

/// The grants Lake Formation holds on the resource `model` names, as `(primary identifier, resource
/// model)` in identifier order: at most `limit` of them, and only those whose identifier sorts AFTER
/// `after`.
///
/// `Err` carries the OWNING service's own diagnostic for an enumeration IT refused — its verdict
/// about the handler's input, whichever of its modelled refusals it answered — so the listing reports
/// that refusal instead of an empty page: "this enumeration was refused" and "the resource carries no
/// such grant" are different facts.
///
/// A call that could not be PUT at all, and one no emulated service answered
/// ([`UNREACHED_SERVICE_SHAPES`]), leave the window EMPTY: nothing was said about the account's
/// grants, and a deployment whose Lake Formation is not mounted holds none to report.
pub async fn list(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    model: Option<&Value>,
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<(String, Value)>, String> {
    let Some(input) = model.and_then(handler_input) else {
        return Ok(Vec::new());
    };
    // "The identifier for the Data Catalog. By default, the account ID": a listing of a catalog the
    // model names is made in THAT catalog, and one that names none in the caller's own.
    let catalog_id = input
        .get(CATALOG_ID_MEMBER)
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut window: Vec<(String, Value)> = Vec::new();
    let mut token: Option<String> = None;
    for _page in 0..MAX_OWNING_PAGES {
        let mut request = input.clone();
        request.insert(MAX_RESULTS_MEMBER.to_string(), Value::from(LISTED_PAGE_SIZE));
        if let Some(token) = &token {
            request.insert(NEXT_TOKEN_MEMBER.to_string(), Value::String(token.clone()));
        }
        let Some(answered) = list_permissions(ctx, region, &Value::Object(request)).await else {
            break;
        };
        let answered = answered?;
        for record in answered
            .get(PRINCIPAL_RESOURCE_PERMISSIONS_MEMBER)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let Some(entry) = listed_grant(record, catalog_id.as_deref()) else {
                continue;
            };
            if after.is_none_or(|after| entry.0.as_str() > after) {
                window.push(entry);
            }
        }
        // The window is kept at the page this listing is about to report, so the memory one call
        // drives is that page rather than every grant the resource carries.
        window.sort_by(|(left, _), (right, _)| left.cmp(right));
        window.dedup_by(|(left, _), (right, _)| left == right);
        window.truncate(limit);
        match answered.get(NEXT_TOKEN_MEMBER).and_then(Value::as_str) {
            Some(next) if !next.is_empty() => token = Some(next.to_string()),
            _ => break,
        }
    }
    Ok(window)
}

/// The enumeration's own input, as the model a request carried states it: the Data Catalog the
/// grants are held in, the resource they are ON — which the handler cannot be called without — and
/// the principal the model narrows them to, each under the member that call takes it as.
///
/// `None` for a model that names no resource at all: that is the requirement the stage before this
/// one holds the request to ([`super::super::list_handler_input`]), and nothing here enumerates
/// without it. The remaining properties of the type are no member of that call — a permission list
/// is what a grant HOLDS rather than something an enumeration selects by — so they name no scope.
fn handler_input(model: &Value) -> Option<Map<String, Value>> {
    let resource = model.get(RESOURCE).filter(|named| named.is_object())?;
    let mut input = Map::new();
    if let Some(catalog_id) = model.get(CATALOG).and_then(Value::as_str) {
        input.insert(
            CATALOG_ID_MEMBER.to_string(),
            Value::String(catalog_id.to_string()),
        );
    }
    // "Specifies a principal to filter the permissions returned" (`ListPermissions$Principal`): a
    // model that names the principal its grants are held by is a listing of THAT principal's grants,
    // which is what the handler is then called with.
    if let Some(principal) = model.get(PRINCIPAL).filter(|named| named.is_object()) {
        input.insert(PRINCIPAL.to_string(), principal.clone());
    }
    input.insert(RESOURCE.to_string(), resource.clone());
    Some(input)
}

/// One record of that enumeration as `(primary identifier, resource model)`, or `None` for an entry
/// that names no principal and no resource — which identifies no grant.
///
/// The model is what the record carries, under the property names the type's schema states them with:
/// nothing here is read off the REQUEST — the catalog the model reports is the one the RECORD's own
/// resource names, which is the catalog that grant is held in.
fn listed_grant(record: &Value, catalog_id: Option<&str>) -> Option<(String, Value)> {
    let principal = record.get(PRINCIPAL).filter(|named| named.is_object())?;
    let resource = record.get(RESOURCE).filter(|named| named.is_object())?;
    let principal_identifier =
        ::service_common::lake_formation_grants::principal_identifier(Some(principal));
    let resource_identifier =
        ::service_common::lake_formation_grants::resource_identifier(Some(resource));
    let mut model = Map::new();
    if let Some(catalog_id) = reported_catalog_id(resource).or(catalog_id) {
        model.insert(CATALOG.to_string(), Value::String(catalog_id.to_string()));
    }
    model.insert(PRINCIPAL.to_string(), principal.clone());
    model.insert(RESOURCE.to_string(), resource.clone());
    for member in [PERMISSIONS, PERMISSIONS_WITH_GRANT_OPTION] {
        model.insert(
            member.to_string(),
            record
                .get(member)
                .filter(|held| held.is_array())
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
    }
    model.insert(
        IDENTIFIER_PROPERTY.to_string(),
        Value::String(principal_identifier.clone()),
    );
    model.insert(
        RESOURCE_IDENTIFIER_PROPERTY.to_string(),
        Value::String(resource_identifier.clone()),
    );
    Some((
        format!("{principal_identifier}{COMPOUND_IDENTIFIER_DELIMITER}{resource_identifier}"),
        Value::Object(model),
    ))
}

/// The Data Catalog the resource a record reports lives in: the catalog id its populated member
/// carries ([`CATALOG_ID_MEMBERS`]), which is the `Catalog` property of the grant — "the identifier
/// for the Data Catalog. By default, the account ID of the caller", and the owning service resolves
/// that default before it records a grant, so what it reports is the catalog in force.
///
/// `None` for a resource whose kind names no catalog at all, which leaves the listing's own
/// addressed catalog to answer for it.
fn reported_catalog_id(resource: &Value) -> Option<&str> {
    let members = resource.as_object()?;
    members.values().find_map(|named| {
        CATALOG_ID_MEMBERS
            .iter()
            .find_map(|member| named.get(*member).and_then(Value::as_str))
            .filter(|catalog_id| !catalog_id.is_empty())
    })
}

/// One `ListPermissions` call on the owning service, put IN-PROCESS over the framework's callback.
///
/// `None` is "the call could not be put, or no emulated service answered it": the transport, not the
/// account. `Some(Err(detail))` is the refusal that service itself worded, and `Some(Ok(document))`
/// its answer.
///
/// The callback is the framework's documented seam for calling another emulated service: it dispatches
/// to the service mounted beside this one INSIDE this process. No socket is opened, no host name is
/// resolved, and the only part of the address a caller contributes is the Region token its own
/// credential scope named, which `crate::state::request_region` has already narrowed to the characters
/// a Region name is made of. The request carries the emulator's OWN credential, signed through the
/// tree's one in-process signer, because the emulator verifies every request signature; the caller's
/// `Authorization` header is never forwarded.
async fn list_permissions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    request: &Value,
) -> Option<Result<Value, String>> {
    use ::aws_smithy_runtime_api::client::http::HttpConnector;

    let host = format!("{LAKEFORMATION_SIGNING_NAME}.{region}.amazonaws.com");
    let body = ::serde_json::to_vec(request).ok()?;
    let mut call = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{LIST_PERMISSIONS_URI}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(body)
        .ok()?;
    ::service_common::in_process_sigv4::sign_in_process_request(
        &mut call,
        LAKEFORMATION_SIGNING_NAME,
        region,
        ctx,
    )
    .await
    .ok()?;
    let (parts, body) = call.into_parts();
    let call = ::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    );
    let call = ::aws_smithy_runtime_api::http::Request::try_from(call).ok()?;
    let connector = ctx.callback().http_connector();
    let answer = HttpConnector::call(&connector, call).await.ok()?;
    let status = answer.status().as_u16();
    let document: Value = ::serde_json::from_slice(answer.body().bytes()?).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Some(Ok(document));
    }
    // What the OWNING service itself answered is its verdict about the call, passed on rather than
    // re-worded. An answer no emulated service gave — the service is not mounted in this deployment,
    // the hop itself failed, or the answer names no error shape at all — says nothing about the
    // account's grants.
    if ::service_common::error_type_locator::answered_error_shape(&answer)
        .is_none_or(|shape| UNREACHED_SERVICE_SHAPES.contains(&shape.as_str()))
    {
        return None;
    }
    Some(Err(document
        .get(MESSAGE_MEMBER)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The workspace's one record of what identifies a grant, which the rows below read the member
    // names and the published member order from rather than restating either.
    use ::service_common::lake_formation_grants::{
        DATA_LAKE_PRINCIPAL_IDENTIFIER, RESOURCE_MEMBERS,
    };

    /// One record as that enumeration answers it, which the rows below vary.
    fn record(principal: &str, resource: Value, permissions: &[&str]) -> Value {
        ::serde_json::json!({
            PRINCIPAL: { DATA_LAKE_PRINCIPAL_IDENTIFIER: principal },
            RESOURCE: resource,
            PERMISSIONS: permissions,
            "LastUpdatedBy": "arn:aws:iam::000000000000:user/someone",
        })
    }

    /// RULE: one record of the owning service's own enumeration becomes one resource of the type: the
    /// model it carries under the property names the type's schema states, and the primary identifier
    /// the two halves of its composite identity are joined into.
    ///
    /// The rows differ along the KIND of Data Catalog resource the grant is on, which is what the
    /// resource half of the identity says by which member it populates.
    #[test]
    fn a_reported_grant_is_one_resource_of_the_type() {
        let rows: &[(&str, &str, Value, &str)] = &[
            (
                "a grant on a database",
                "arn:aws:iam::000000000000:role/analyst",
                ::serde_json::json!({ "Database": { "CatalogId": "000000000000", "Name": "sales" } }),
                "\"Database\":{\"CatalogId\":\"000000000000\",\"Name\":\"sales\"}",
            ),
            (
                "a grant on a table",
                "IAM_ALLOWED_PRINCIPALS",
                ::serde_json::json!({
                    "Table": { "CatalogId": "000000000000", "DatabaseName": "sales", "Name": "orders" }
                }),
                "\"Table\":{\"CatalogId\":\"000000000000\",\"DatabaseName\":\"sales\",\"Name\":\"orders\"}",
            ),
            (
                "a grant on a registered location",
                "arn:aws:iam::000000000000:user/auditor",
                ::serde_json::json!({
                    "DataLocation": { "CatalogId": "000000000000", "ResourceArn": "arn:aws:s3:::lake" }
                }),
                "\"DataLocation\":{\"CatalogId\":\"000000000000\",\"ResourceArn\":\"arn:aws:s3:::lake\"}",
            ),
        ];
        for (case, principal, resource, populated) in rows {
            let answered = record(principal, resource.clone(), &["SELECT", "DESCRIBE"]);
            let (identifier, model) =
                listed_grant(&answered, None).unwrap_or_else(|| panic!("case {case:?}: no grant"));
            // The identity is the pair the grant binds, joined by the registry's delimiter.
            let (left, right) = identifier
                .split_once(COMPOUND_IDENTIFIER_DELIMITER)
                .unwrap_or_else(|| panic!("case {case:?}: expected two halves, got {identifier:?}"));
            assert_eq!(
                left,
                format!("{{\"{DATA_LAKE_PRINCIPAL_IDENTIFIER}\":\"{principal}\"}}"),
                "case {case:?}: expected the principal half, got {left:?}"
            );
            assert!(
                right.contains(populated),
                "case {case:?}: expected the resource half to carry {populated:?}, got {right:?}"
            );
            // Every member the type publishes is in that half, the kinds the grant is not on as
            // `null`, so the identity says which kind it IS on.
            for member in RESOURCE_MEMBERS {
                assert!(
                    right.contains(&format!("\"{member}\":")),
                    "case {case:?}: expected the member {member:?} in {right:?}"
                );
            }
            // The model is the record's own: the principal, the resource and both permission lists,
            // with the two halves of the identity reported as the read-only properties they are.
            assert_eq!(
                (model.get(PRINCIPAL), model.get(RESOURCE)),
                (answered.get(PRINCIPAL), Some(resource)),
                "case {case:?}: expected the record's own principal and resource, got {model:?}"
            );
            assert_eq!(
                (
                    model.get(PERMISSIONS),
                    model.get(PERMISSIONS_WITH_GRANT_OPTION)
                ),
                (
                    Some(&::serde_json::json!(["SELECT", "DESCRIBE"])),
                    Some(&::serde_json::json!([]))
                ),
                "case {case:?}: expected both permission lists, got {model:?}"
            );
            assert_eq!(
                (
                    model.get(IDENTIFIER_PROPERTY).and_then(Value::as_str),
                    model
                        .get(RESOURCE_IDENTIFIER_PROPERTY)
                        .and_then(Value::as_str)
                ),
                (Some(left), Some(right)),
                "case {case:?}: expected the identity's halves as the read-only properties, got \
                 {model:?}"
            );
            // Nothing of the record beyond the type's own properties travels into the model.
            assert!(
                model.get("LastUpdatedBy").is_none(),
                "case {case:?}: expected no property the type does not declare, got {model:?}"
            );
        }
    }

    /// RULE: the Data Catalog a grant is held in is the one the RECORD's own resource names, so every
    /// listing reports the same `Catalog` for one grant whether or not the request spelled the catalog
    /// out — and a resource whose kind names no catalog leaves the catalog the listing addressed to
    /// answer for it.
    ///
    /// The rows differ along which member of the resource carries the catalog id, whether the record
    /// carries one at all, and what the listing itself addressed.
    #[test]
    fn the_catalog_a_grant_is_held_in_is_the_one_its_resource_names() {
        let held = "222222222222";
        let addressed = "111111111111";
        // (case, the resource the record reported, what the listing addressed, the catalog reported)
        let rows: &[(&str, Value, Option<&str>, Option<&str>)] = &[
            (
                "a database naming its catalog",
                ::serde_json::json!({ "Database": { "CatalogId": held, "Name": "sales" } }),
                None,
                Some(held),
            ),
            (
                "a database of another catalog than the one addressed",
                ::serde_json::json!({ "Database": { "CatalogId": held, "Name": "sales" } }),
                Some(addressed),
                Some(held),
            ),
            (
                "the catalog itself, which names its id under its own member",
                ::serde_json::json!({ "Catalog": { "Id": held } }),
                None,
                Some(held),
            ),
            (
                "a data cells filter, whose catalog is the table's",
                ::serde_json::json!({
                    "DataCellsFilter": { "TableCatalogId": held, "Name": "pii" }
                }),
                None,
                Some(held),
            ),
            (
                "a resource naming no catalog, with one addressed",
                ::serde_json::json!({ "Database": { "Name": "sales" } }),
                Some(addressed),
                Some(addressed),
            ),
            (
                "a resource naming no catalog and no listing catalog either",
                ::serde_json::json!({ "Database": { "Name": "sales" } }),
                None,
                None,
            ),
        ];
        for (case, resource, addressed, expected) in rows {
            let answered = record(
                "arn:aws:iam::000000000000:role/analyst",
                resource.clone(),
                &["DESCRIBE"],
            );
            let (_, model) = listed_grant(&answered, *addressed)
                .unwrap_or_else(|| panic!("case {case:?}: no grant"));
            assert_eq!(
                model.get(CATALOG).and_then(Value::as_str),
                *expected,
                "case {case:?}: expected the catalog {expected:?}, got {model:?}"
            );
        }
    }

    /// RULE: the model a request carries IS the enumeration's input, so each property of it that the
    /// owning service's call takes travels into that call under the member it is — the Data Catalog,
    /// the resource the grants are on and the principal they are held by — and a property that call
    /// takes no member for scopes nothing.
    ///
    /// The rows differ along which of those the model states, and along the properties of the type
    /// the call has no member for.
    #[test]
    fn the_model_a_request_carries_is_the_enumerations_input() {
        let resource = ::serde_json::json!({ "Database": { "Name": "sales" } });
        let principal =
            ::serde_json::json!({ DATA_LAKE_PRINCIPAL_IDENTIFIER: "arn:aws:iam::000000000000:role/a" });
        let rows: &[(&str, Value, Option<Value>)] = &[
            (
                "a model naming the resource alone",
                ::serde_json::json!({ RESOURCE: resource }),
                Some(::serde_json::json!({ RESOURCE: resource })),
            ),
            (
                "a model naming the Data Catalog beside it",
                ::serde_json::json!({ CATALOG: "111111111111", RESOURCE: resource }),
                Some(::serde_json::json!({
                    CATALOG_ID_MEMBER: "111111111111",
                    RESOURCE: resource,
                })),
            ),
            (
                "a model naming the principal the grants are held by",
                ::serde_json::json!({ PRINCIPAL: principal, RESOURCE: resource }),
                Some(::serde_json::json!({ PRINCIPAL: principal, RESOURCE: resource })),
            ),
            (
                // A permission list is what a grant HOLDS: that call takes no member for one, so it
                // selects nothing and no member is written for it.
                "a model naming the permissions too",
                ::serde_json::json!({
                    RESOURCE: resource,
                    PERMISSIONS: ["DESCRIBE"],
                    PERMISSIONS_WITH_GRANT_OPTION: [],
                }),
                Some(::serde_json::json!({ RESOURCE: resource })),
            ),
            (
                "a model naming no resource at all",
                ::serde_json::json!({ PRINCIPAL: principal }),
                None,
            ),
            (
                "a model whose resource is not an object",
                ::serde_json::json!({ RESOURCE: "sales" }),
                None,
            ),
        ];
        for (case, model, expected) in rows {
            let input = handler_input(model).map(Value::Object);
            assert_eq!(
                input.as_ref(),
                expected.as_ref(),
                "case {case:?}: expected the input {expected:?}, got {input:?}"
            );
        }
    }

    /// An entry that names no principal or no resource identifies no grant, so it is no resource of
    /// the type.
    #[test]
    fn an_entry_that_identifies_no_grant_is_not_a_resource() {
        let rows: &[(&str, Value)] = &[
            (
                "an entry naming no principal",
                ::serde_json::json!({ RESOURCE: { "Database": { "Name": "sales" } } }),
            ),
            (
                "an entry naming no resource",
                ::serde_json::json!({ PRINCIPAL: { DATA_LAKE_PRINCIPAL_IDENTIFIER: "a" } }),
            ),
            ("an empty entry", ::serde_json::json!({})),
        ];
        for (case, answered) in rows {
            let listed = listed_grant(answered, None);
            assert!(
                listed.is_none(),
                "case {case:?}: expected no resource, got {listed:?}"
            );
        }
    }
}
