// SPDX-License-Identifier: CC0-1.0

//! The has-this-member-at-all question asked of a MAP-valued property, whose members a
//! declaration names rather than the type's schema.
//!
//! A resource type's schema states some property values as an OBJECT whose members are not
//! named one by one — a map from a key a declaration chooses to a value — and constrains the
//! KEYS of such an object by a pattern instead, admitting no member outside it. So a map
//! carrying a key that pattern does not admit is a document no handler of the type could ever be
//! given, exactly as one carrying a member the type does not state is
//! ([`super::declared_properties`] asks that question of the property document and
//! [`super::nested_declared_members`] of the structures inside it): the stage that runs before
//! provisioning reports it and the operation deploys nothing. Without that answer the key is
//! carried to the owning service, which refuses it — so the resource fails where it is created
//! and the stack rolls back, rather than the operation being refused before anything is made.
//!
//! What it reports is the SAME sentence those two questions report
//! ([`super::declared_properties::unsupported_property_reason`]) — `Unsupported property
//! [<member>]`, whose one variable part is the member the declaration wrote, here the KEY it
//! chose — at the JSON pointer of the MAP that carried the key, which is the element of the
//! submitted template the validation was applied to ([`super::member_path`] spells that
//! pointer). The map is what the author has to fix, and the key is what the sentence names, for
//! the same reason the sibling question about a structure's members names the structure.
//!
//! The catalogue is the same kind as the rest of that stage's and is read the same way: one row
//! per (resource type, map-valued property), carrying the expression that property's schema
//! admits its keys under, so a map no row covers is left to the service that owns the resource
//! rather than guessed at. A value that is no object (an expression this service left
//! unevaluated, a value the author wrote where the schema states a map) is passed over: what it
//! fails is a constraint another question of this stage judges.

use super::{PropertyFailure, StoredResource};

/// One map-valued property whose type's schema admits only keys of a stated form.
#[derive(Debug, Clone, Copy)]
pub struct PatternKeyedMap {
    /// The resource type the property belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The chain of members leading from the resource's property document down to the map
    /// judged, each spelled as a template spells it — the same chain every other question of
    /// this stage carries, walked the same way ([`super::judged_at`]), so a map nested inside a
    /// list-valued property is judged once per element.
    pub map: &'static [&'static str],
    /// The regular expression the schema admits that map's keys under, in the schema's own
    /// spelling.
    pub key_pattern: &'static str,
}

/// The map-valued properties this stage knows the admitted key form of.
///
/// Source for each row: the KEY form the resource type's entry in the "AWS resource and property
/// types reference" of the CloudFormation User Guide publishes for that property, which the
/// type's registry schema states as the `patternProperties` of an object admitting no other
/// member — the form the OWNING API publishes for the map's key, so a key outside it is one that
/// service would refuse and the validation refuses it first.
///
/// `AWS::AppSync::GraphQLApi`'s environment variables are the row here: AWS AppSync's own
/// `EnvironmentVariableKey` is `@pattern "^[A-Za-z]+\w*$"`
/// (`smithy_query(query="shape", shape="EnvironmentVariableKey",
/// model_path="services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/\
/// smithy-model/com-amazonaws-appsync-awsdeepdishcontrolplaneservice.json")`, which
/// `PutGraphqlApiEnvironmentVariables` spells in words as "keys must begin with a letter" and
/// "keys can only contain letters, numbers, and the underscore character (_)"), and that is the
/// expression the type's schema admits the members of `EnvironmentVariables` under.
pub const PATTERN_KEYED_MAPS: &[PatternKeyedMap] = &[PatternKeyedMap {
    resource_type: crate::state::template::APPSYNC_GRAPHQL_API,
    map: &[crate::state::provisioning::appsync_resources::ENVIRONMENT_VARIABLES],
    key_pattern: r"^[A-Za-z]+\w*$",
}];

/// Every key a resource's declaration writes in a map-valued property it states that that
/// property's schema does not admit ([`PATTERN_KEYED_MAPS`]) — the rows of the catalogue in the
/// order it holds them, within a row the maps in the order the declaration states them, and
/// within a map the first key the schema does not admit, in the document's own order; empty for
/// a type with no row, for a property the declaration does not state, and for a map every key of
/// which the schema admits.
///
/// A value that is no object at all judges nothing, and neither does an INTRINSIC FUNCTION
/// written where a map belongs ([`crate::state::template::is_intrinsic`] reads what one looks
/// like) — an expression this service left unevaluated is not a map carrying keys the schema
/// does not admit.
pub(super) fn keys_outside_their_patterns(resource: &StoredResource) -> Vec<PropertyFailure> {
    PATTERN_KEYED_MAPS
        .iter()
        .filter(|row| row.resource_type == resource.resource_type)
        .flat_map(|row| {
            super::judged_at(&resource.properties, row.map)
                .into_iter()
                .filter_map(|(at, stated)| {
                    stated
                        .as_object()
                        .filter(|keys| !crate::state::template::is_intrinsic(keys))
                        .map(|keys| (at, keys))
                })
                .filter_map(|(at, keys)| {
                    let unsupported = keys
                        .keys()
                        .find(|key| !admits(row.key_pattern, key.as_str()))?;
                    let at: Vec<&str> = at.iter().map(String::as_str).collect();
                    Some(PropertyFailure {
                        logical_id: resource.logical_id.clone(),
                        resource_type: resource.resource_type.clone(),
                        reason: super::declared_properties::unsupported_property_reason(
                            unsupported,
                        ),
                        path: super::member_path(&resource.logical_id, &at),
                    })
                })
                .collect::<Vec<PropertyFailure>>()
        })
        .collect()
}

/// Whether `pattern` ADMITS `key`, by the ONE evaluation of a published expression this tree
/// holds — the same reading the spelling question of this stage is in
/// ([`super::patterned_properties`] records why it is the only one).
fn admits(pattern: &'static str, key: &str) -> bool {
    ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::{json, Value};
    use ::std::collections::BTreeMap;

    /// One declared resource of `resource_type` carrying `properties`.
    fn declared(logical_id: &str, resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: logical_id.to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: format!("{logical_id}-physical"),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The type whose map-valued property this catalogue holds a row for, and the API's other
    /// required property, so every row below is a declaration that differs only in its map.
    const GRAPHQL_API: &str = crate::state::template::APPSYNC_GRAPHQL_API;

    /// One row: the case, the map the declaration states, and the key the stage must name —
    /// `None` for a map it admits.
    type Row = (&'static str, Value, Option<&'static str>);

    /// RULE: a key a map-valued property's schema does not admit fails the validation, naming
    /// that key in its sentence and the MAP that carried it in its pointer; a map every key of
    /// which the schema admits does not.
    ///
    /// The rows differ along what the rule generalises over: which character takes the key
    /// outside the admitted form and where in the key it sits, how many keys the map carries,
    /// the form the property's value takes at all, and whether the type has a row here.
    #[test]
    fn a_key_a_map_valued_property_does_not_admit_fails_the_validation() {
        let rows: &[Row] = &[
            (
                "a key carrying a hyphen",
                json!({"EnvironmentVariables": {"Deploy-Tier": "gold"}}),
                Some("Deploy-Tier"),
            ),
            (
                "a key carrying a dot",
                json!({"EnvironmentVariables": {"Deploy.Tier": "gold"}}),
                Some("Deploy.Tier"),
            ),
            (
                "a key carrying a space",
                json!({"EnvironmentVariables": {"Deploy Tier": "gold"}}),
                Some("Deploy Tier"),
            ),
            (
                "a key beginning with a digit",
                json!({"EnvironmentVariables": {"1Tier": "gold"}}),
                Some("1Tier"),
            ),
            (
                "a key beginning with the underscore the rest of it admits",
                json!({"EnvironmentVariables": {"_Tier": "gold"}}),
                Some("_Tier"),
            ),
            (
                "the empty key",
                json!({"EnvironmentVariables": {"": "gold"}}),
                Some(""),
            ),
            (
                "the first inadmissible key of several, in the document's own order",
                json!({
                    "EnvironmentVariables": {
                        "Allowed": "yes",
                        "Deploy-Tier": "gold",
                        "Another.One": "no",
                    }
                }),
                Some("Deploy-Tier"),
            ),
            (
                "keys of letters alone",
                json!({"EnvironmentVariables": {"DeployTier": "gold"}}),
                None,
            ),
            (
                "keys carrying the digits and the underscore the form admits",
                json!({"EnvironmentVariables": {"Deploy_Tier2": "gold", "Ab": "c"}}),
                None,
            ),
            (
                "a declaration stating no environment variables at all",
                json!({"Name": "orders"}),
                None,
            ),
            (
                "an empty map",
                json!({"EnvironmentVariables": {}}),
                None,
            ),
            (
                "a value that is no map at all",
                json!({"EnvironmentVariables": "Deploy-Tier=gold"}),
                None,
            ),
            (
                "a value this service left unevaluated",
                json!({"EnvironmentVariables": {"Ref": "Variables"}}),
                None,
            ),
        ];
        for (case, properties, unsupported) in rows {
            let mut document = properties.clone();
            document["Name"] = Value::String("orders".to_string());
            document["AuthenticationType"] = Value::String("API_KEY".to_string());
            let resources = vec![declared("Graph", GRAPHQL_API, document)];
            let failed = super::super::failure(&resources);
            assert_eq!(
                failed.as_ref().map(|failure| failure.reason.clone()),
                unsupported.map(super::super::declared_properties::unsupported_property_reason),
                "case {case:?}: expected the unsupported key {unsupported:?}, got {failed:?}"
            );
            if let (Some(failure), Some(_)) = (&failed, unsupported) {
                assert_eq!(
                    failure.path, "/Resources/Graph/Properties/EnvironmentVariables",
                    "case {case:?}: expected the pointer of the map judged, got {failure:?}"
                );
            }
        }
    }

    /// RULE, at the other end: the SAME map on a type this catalogue holds no row for is left to
    /// the service that owns the resource.
    #[test]
    fn a_type_with_no_row_is_not_judged_here() {
        let resources = vec![declared(
            "Fn",
            "AWS::Lambda::Function",
            json!({"EnvironmentVariables": {"Deploy-Tier": "gold"}}),
        )];
        let failed = super::super::failure(&resources);
        assert_eq!(
            failed, None,
            "expected a type with no row to be left unjudged, got {failed:?}"
        );
    }
}
