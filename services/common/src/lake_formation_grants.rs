// SPDX-License-Identifier: CC0-1.0

//! The ONE rendering of what identifies a LAKE FORMATION GRANT of Data Catalog permissions, for
//! every service that has to name one.
//!
//! A grant declares no name: what identifies it is the PAIR it binds — the principal it was made to
//! and the Data Catalog resource it is on — so the identity of `AWS::LakeFormation::PrincipalPermissions`
//! is the two read-only properties its resource provider schema points `primaryIdentifier` at,
//! `PrincipalIdentifier` and `ResourceIdentifier`, each the structure its half IS rendered as a JSON
//! document.
//!
//! Two services answer about the same grant and MUST name it the same way: CloudFormation returns
//! that pair as a declared resource's `Ref` and its two `Fn::GetAtt` attributes, and Cloud Control
//! API reports it as the resource's `Identifier` and in the model it lists. One grant has ONE
//! identity, whichever API a client reaches it through, so the rendering lives here once rather than
//! being restated per crate — two copies of a rule that has to agree byte for byte would drift.
//!
//! Catalog source: the `properties` of that type's resource provider definition schema — the members
//! of Lake Formation's own `DataLakePrincipal` and `Resource` shapes
//! (`smithy_query(query="shape",shape="Resource,DataLakePrincipal")` on the `lakeformation` model),
//! in the order that type's own property reference publishes them.

use ::serde_json::Value;

/// The one member of `DataLakePrincipal` ("an identifier for the Lake Formation principal").
pub const DATA_LAKE_PRINCIPAL_IDENTIFIER: &str = "DataLakePrincipalIdentifier";

/// The members of Lake Formation's `Resource` the type publishes, in the order its own property
/// reference lists them.
///
/// The two members that shape carries BEYOND them (`LFTagExpression` and `RLSPolicy`, and the
/// `AnyResource` and `UserDefinedFunction` it has since gained) are no property of the type, so a
/// grant of the type names no resource of those kinds and the rendering publishes no member for one.
pub const RESOURCE_MEMBERS: &[&str] = &[
    "Catalog",
    "Database",
    "Table",
    "TableWithColumns",
    "DataLocation",
    "DataCellsFilter",
    "LFTag",
    "LFTagPolicy",
];

/// The `PrincipalIdentifier` half: the `DataLakePrincipal` the grant was made to, as the document
/// that shape is — one member, carrying `null` where the grant names no principal at all.
///
/// `principal` is the `DataLakePrincipal` itself, and `None` where the caller holds none.
#[must_use]
pub fn principal_identifier(principal: Option<&Value>) -> String {
    document(&[(
        DATA_LAKE_PRINCIPAL_IDENTIFIER,
        principal
            .and_then(|principal| principal.get(DATA_LAKE_PRINCIPAL_IDENTIFIER))
            .cloned()
            .unwrap_or(Value::Null),
    )])
}

/// The `ResourceIdentifier` half: the `Resource` the grant is on, as the document that shape is —
/// EVERY member the type publishes ([`RESOURCE_MEMBERS`]), the kind the grant is on carrying its
/// value and the rest `null`.
///
/// The identifier describes which KIND of Data Catalog resource the grant is on, and that is said by
/// which member is populated, so the absent ones are part of the document rather than left out.
#[must_use]
pub fn resource_identifier(resource: Option<&Value>) -> String {
    let members: Vec<(&str, Value)> = RESOURCE_MEMBERS
        .iter()
        .map(|member| {
            (
                *member,
                resource
                    .and_then(|resource| resource.get(member))
                    .cloned()
                    .unwrap_or(Value::Null),
            )
        })
        .collect();
    document(&members)
}

/// One JSON object as the TEXT an identifier property carries, with its members in the order given.
///
/// The members are written in the order the type's own property reference publishes them rather than
/// in whatever order a map holds them in, because this document is part of the resource's IDENTITY:
/// the identifier a read reports has to be the same string on every read and in every build. Each
/// member's name and value is still rendered by the JSON serialiser ([`Value::to_string`]), so
/// nothing here decides how a value is escaped.
fn document(members: &[(&str, Value)]) -> String {
    let mut rendered = String::from("{");
    for (index, (member, value)) in members.iter().enumerate() {
        if index > 0 {
            rendered.push(',');
        }
        rendered.push_str(&Value::String((*member).to_string()).to_string());
        rendered.push(':');
        rendered.push_str(&value.to_string());
    }
    rendered.push('}');
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each half of a grant's identity is the structure it IS, rendered as a JSON document with
    /// the members the type publishes in the order it publishes them — the kind the grant is on
    /// carrying its value and every other member `null`.
    ///
    /// The rows differ along the kind of Data Catalog resource the grant is on and along what the
    /// caller holds at all.
    #[test]
    fn an_identity_half_is_the_structure_it_is() {
        let rows: &[(&str, Option<Value>, &str)] = &[
            (
                "a grant on a database",
                Some(::serde_json::json!({ "Database": { "CatalogId": "0", "Name": "sales" } })),
                "{\"Catalog\":null,\"Database\":{\"CatalogId\":\"0\",\"Name\":\"sales\"},\"Table\":null,\
                 \"TableWithColumns\":null,\"DataLocation\":null,\"DataCellsFilter\":null,\
                 \"LFTag\":null,\"LFTagPolicy\":null}",
            ),
            (
                "a grant on the catalog itself",
                Some(::serde_json::json!({ "Catalog": {} })),
                "{\"Catalog\":{},\"Database\":null,\"Table\":null,\"TableWithColumns\":null,\
                 \"DataLocation\":null,\"DataCellsFilter\":null,\"LFTag\":null,\"LFTagPolicy\":null}",
            ),
            (
                "a grant on a resource of a kind the type does not publish",
                Some(::serde_json::json!({ "RLSPolicy": { "Name": "rows" } })),
                "{\"Catalog\":null,\"Database\":null,\"Table\":null,\"TableWithColumns\":null,\
                 \"DataLocation\":null,\"DataCellsFilter\":null,\"LFTag\":null,\"LFTagPolicy\":null}",
            ),
            (
                "a grant naming no resource at all",
                None,
                "{\"Catalog\":null,\"Database\":null,\"Table\":null,\"TableWithColumns\":null,\
                 \"DataLocation\":null,\"DataCellsFilter\":null,\"LFTag\":null,\"LFTagPolicy\":null}",
            ),
        ];
        for (case, resource, expected) in rows {
            let rendered = resource_identifier(resource.as_ref());
            assert_eq!(
                rendered, *expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }

        for (case, principal, expected) in [
            (
                "a grant to an IAM role",
                Some(::serde_json::json!({
                    DATA_LAKE_PRINCIPAL_IDENTIFIER: "arn:aws:iam::000000000000:role/analyst"
                })),
                "{\"DataLakePrincipalIdentifier\":\"arn:aws:iam::000000000000:role/analyst\"}",
            ),
            (
                "a grant to the IAM-allowed group",
                Some(::serde_json::json!({
                    DATA_LAKE_PRINCIPAL_IDENTIFIER: "IAM_ALLOWED_PRINCIPALS"
                })),
                "{\"DataLakePrincipalIdentifier\":\"IAM_ALLOWED_PRINCIPALS\"}",
            ),
            (
                "a grant naming no principal",
                Some(::serde_json::json!({})),
                "{\"DataLakePrincipalIdentifier\":null}",
            ),
            (
                "no principal at all",
                None,
                "{\"DataLakePrincipalIdentifier\":null}",
            ),
        ] {
            let rendered = principal_identifier(principal.as_ref());
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }
    }
}
