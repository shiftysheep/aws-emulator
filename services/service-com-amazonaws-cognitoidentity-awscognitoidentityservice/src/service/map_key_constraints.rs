// SPDX-License-Identifier: CC0-1.0

//! The one modelled constraint class the validating walk ahead of a handler never reports:
//! the constraints a MAP's KEY SHAPE declares.
//!
//! The framework's constraint walk treats a map's key as a PATH SEGMENT rather than as a
//! constrained leaf — codegen captures the element/value shape's constraints on a collection
//! member and nothing of the key's (`vendor/smithy-macros/src/lib.rs`) — so a key outside the
//! bounds its key shape states reaches a handler unrefused. AWS applies it with every other
//! modelled constraint of the request: a key outside its shape's bounds is refused with HTTP
//! 400 `ValidationException` before the operation runs, and the clause about it is counted in
//! the SAME envelope as every clause the walk itself found, because AWS counts all the
//! violations of one request together.
//!
//! That is why the rule lives HERE, in the constraint layer every operation of this service
//! is served behind ([`super::validation::QuotingSubmittedValues`]), and not in each handler:
//!
//! * a request whose map also breaks a constraint the WALK reports — the map's own `@length`,
//!   say — is refused by the walk before any handler runs, so a handler could never add its
//!   clause to that refusal and the envelope would undercount;
//! * the refusal is a property of the request rather than of the resource it addresses, so it
//!   is answered before the pool is looked up, before the caller's grant is read and before a
//!   login is verified — which is the order AWS admits a request in.
//!
//! WHAT a key has to satisfy is read from this service's model, held as data
//! ([`KEY_CONSTRAINED_MAPS`]) because the generated schemas carry no key constraints at all:
//! `tests::every_key_constrained_map_is_stated` rebuilds the table from the model that ships
//! beside this crate and fails when a map member is missing from it, carries the wrong
//! bounds, or names a member the model does not declare.
//!
//! The length a key is ADMITTED by is the one the service applies, which is not always the one
//! the key shape declares: where the service admits keys the shape's maximum would refuse, the
//! wider bound is what the clause is decided on and what it states, and the shape's own stays in
//! the table beside it ([`KeyConstrainedMap::admitted_length`]) so the table still answers to the
//! model. Every map keyed by an identity provider NAME is such a member
//! ([`PROVIDER_NAME_KEY_LENGTH`]): this endpoint spells a provider name longer than the key
//! shape's maximum admits, so the key is held to the length a provider name is admitted by
//! wherever one is carried. A key the service admits is then decided by the OPERATION's own
//! rules, which is where a provider-keyed map's key meets the pool it is filed against and the
//! token presented beside it.
//!
//! Nothing of the WORDING is this module's: the clause, the bracketed requirement list and
//! the sentence for each requirement are the shared ones
//! (`service_common::validation_message::map_key_clause_quoting`, over the framework's own
//! requirement sentences), the value half is the map the request carried rendered as every
//! clause of this service renders one ([`crate::state::rendered_map`], and
//! [`super::map_length_clause`] for the one map whose values are modelled structures), and the
//! envelope that counts the clauses is the framework's ([`super::validation`]).

use ::service_common::submitted_collections::submitted_map_entries_at;
use ::service_common::validation::{quoted_echo_up_to, unanchored};
use ::service_common::validation_message::map_key_clause_quoting;
use aws_smithy_runtime_api::http::Request as RtRequest;

/// One map member of one operation of this service, with the constraints its KEY SHAPE
/// declares.
///
/// The operation is named as the model names it and the routing table keys it, and the
/// member as a validation path spells one segment (lowerCamel), so a clause stated here names
/// the member exactly as a clause the walk states does.
#[derive(Debug)]
struct KeyConstrainedMap {
    /// The operation whose input declares the member.
    operation: &'static str,
    /// The member path the map sits at, which the clause is stated at.
    member: &'static str,
    /// The key shape's declared `@length`, as `(min, max)`.
    key_length: (usize, usize),
    /// The `@length` the service ADMITS a key of this map by, where that is not the one the key
    /// shape declares ([`Self::admitted_length`]), and `None` where the two are the same.
    admitted_key_length: Option<(usize, usize)>,
    /// The key shape's declared `@pattern`, as the MODEL writes it, and `None` for a key
    /// shape that declares none.
    key_pattern: Option<&'static str>,
}

impl KeyConstrainedMap {
    /// The `@length` a key of this map is really admitted by, as `(min, max)`: the one the
    /// SERVICE applies, which is the key shape's own unless this member states a different one.
    ///
    /// It is what a key is decided on AND what a clause about one states, so a caller is
    /// answered with the bounds its key was held to rather than a bound nothing applied.
    const fn admitted_length(&self) -> (usize, usize) {
        match self.admitted_key_length {
            Some(admitted) => admitted,
            None => self.key_length,
        }
    }
}

/// The MODELLED `@pattern` of `RoleType`, the key shape of `RolesMap`
/// (`smithy_query(query="shape",shape="RolesMap,RoleType")`) — the one key shape of this
/// model that declares an expression at all.
const ROLE_TYPE_PATTERN: &str = crate::state::pool_configuration::ROLE_TYPE_PATTERN;

/// The map member of the maps keyed by a provider name whose VALUES are modelled STRUCTURES:
/// `SetIdentityPoolRoles$RoleMappings`
/// (`smithy_query(query="shape",shape="RoleMappingMap")`: key `IdentityProviderName`,
/// `length 1..128`), the one member whose quoted map no body reader renders.
const ROLE_MAPPINGS_MEMBER: &str = "roleMappings";

/// The `@length` the service ADMITS the key of a map keyed by an IDENTITY PROVIDER NAME by,
/// which is wider than the 128 `IdentityProviderName` declares: such a key names a provider the
/// way this endpoint spells one — an Amazon Cognito user pool carrying the app client the token
/// was issued to appended to it
/// ("cognito-idp.us-east-1.amazonaws.com/us-east-1_abcdefghi:app_client_id",
/// `SetIdentityPoolRolesInput$RoleMappings`) — and such a name routinely runs past 128
/// characters. Observed behaviour of the service rather than anything the model states: a key of
/// 129 characters and one of 2048 are both admitted by the length rule and then answered by the
/// operation's own rules — over the pool's configuration for a mapping, over the token presented
/// beside it for a login, stored for a login provider the pool is being configured with — while
/// only a longer or an empty one is refused by the length rule itself.
///
/// The maximum is the endpoint's own for a provider NAME
/// ([`crate::state::ADMITTED_PROVIDER_NAME_MAX`]), which the provider-name LIST
/// `UnlinkIdentity` takes is admitted by as well
/// ([`super::unapplied_element_bounds`]) — one figure, so no member a provider name reaches can
/// drift from another.
const PROVIDER_NAME_KEY_LENGTH: (usize, usize) = (1, crate::state::ADMITTED_PROVIDER_NAME_MAX);

/// The `@length` `IdentityProviderName` declares, the key shape of every provider-keyed map —
/// stated as such a row's modelled bound, beside the wider one it is admitted by, so the table
/// still answers to the model.
const IDENTITY_PROVIDER_NAME_LENGTH: (usize, usize) = (1, 128);

/// Every map member of every operation of this service whose KEY SHAPE declares a
/// constraint, with the bounds that shape declares, the bounds a key of it is really admitted
/// by, and the expression the shape states.
///
/// Four key shapes, each `length 1..128`
/// (`smithy_query(query="shape",shape="TagKeysType,PrincipalTagID,IdentityProviderName,RoleType")`):
/// `TagKeysType` for a tag map, `PrincipalTagID` for a principal-tag map,
/// `IdentityProviderName` for a provider-keyed map, and `RoleType` for the role map, which
/// alone also declares [`ROLE_TYPE_PATTERN`]. Every member keyed by `IdentityProviderName` — a
/// login map, a supported-login-provider map and the role-mapping map — is admitted by the
/// WIDER length this endpoint enforces on a provider name ([`PROVIDER_NAME_KEY_LENGTH`]) and
/// states the shape's own beside it.
///
/// Rebuilt from the model by `tests::every_key_constrained_map_is_stated`, so a member the
/// model declares and this table does not is a failing test rather than an admitted request.
const KEY_CONSTRAINED_MAPS: &[KeyConstrainedMap] = &[
    KeyConstrainedMap {
        operation: "CreateIdentityPool",
        member: "supportedLoginProviders",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "CreateIdentityPool",
        member: "identityPoolTags",
        key_length: (1, 128),
        admitted_key_length: None,
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "GetCredentialsForIdentity",
        member: "logins",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "GetId",
        member: "logins",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "GetOpenIdToken",
        member: "logins",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "GetOpenIdTokenForDeveloperIdentity",
        member: "logins",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "GetOpenIdTokenForDeveloperIdentity",
        member: "principalTags",
        key_length: (1, 128),
        admitted_key_length: None,
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "SetIdentityPoolRoles",
        member: "roles",
        key_length: (1, 128),
        admitted_key_length: None,
        key_pattern: Some(ROLE_TYPE_PATTERN),
    },
    KeyConstrainedMap {
        operation: "SetIdentityPoolRoles",
        member: ROLE_MAPPINGS_MEMBER,
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "SetPrincipalTagAttributeMap",
        member: "principalTags",
        key_length: (1, 128),
        admitted_key_length: None,
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "TagResource",
        member: "tags",
        key_length: (1, 128),
        admitted_key_length: None,
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "UnlinkIdentity",
        member: "logins",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "UpdateIdentityPool",
        member: "supportedLoginProviders",
        key_length: IDENTITY_PROVIDER_NAME_LENGTH,
        admitted_key_length: Some(PROVIDER_NAME_KEY_LENGTH),
        key_pattern: None,
    },
    KeyConstrainedMap {
        operation: "UpdateIdentityPool",
        member: "identityPoolTags",
        key_length: (1, 128),
        admitted_key_length: None,
        key_pattern: None,
    },
];

/// One clause per map member of `operation` whose KEY constraints the request broke, in the
/// order [`KEY_CONSTRAINED_MAPS`] declares them — which is the order this service's model
/// declares the members in.
///
/// A member fails one constraint ONCE: the value a clause is about is the MEMBER's own, so a
/// map carrying several keys outside the bounds earns one clause rather than one per key, and
/// the requirement half lists everything a key of that map has to satisfy rather than only
/// what this request broke.
///
/// Empty for a request whose maps are within their bounds, for one carrying none of them, and
/// for a body no reader of the two wire forms can read a map out of — the fail-safe
/// direction, in which the operation's own refusals stand.
#[must_use]
pub(super) fn refused_map_key_clauses(operation: &str, req: &RtRequest) -> Vec<String> {
    let body = req.body().bytes().unwrap_or_default();
    KEY_CONSTRAINED_MAPS
        .iter()
        .filter(|declared| declared.operation == operation)
        .filter_map(|declared| refused_clause(declared, body))
        .collect()
}

/// The clause the map at `declared`'s member earns, or `None` when the request carried no
/// such map or every key of it satisfies what a key of that map has to.
///
/// The bounds the clause STATES are the ones it was decided on — the length a key of that map
/// is admitted by — so the requirement list a caller is answered with is the one its key was
/// really held to.
fn refused_clause(declared: &KeyConstrainedMap, body: &[u8]) -> Option<String> {
    let quoted = quoted_submitted_map(declared, body)?;
    if quoted.keys.iter().all(|key| satisfies_key_shape(declared, key)) {
        return None;
    }
    let (min, max) = declared.admitted_length();
    // The expression is quoted UNANCHORED, as every constraint clause of this service quotes
    // one ([`super::validation`]); the CHECK above used the model's own, anchors included.
    let pattern = declared.key_pattern.map(unanchored);
    Some(map_key_clause_quoting(
        declared.member,
        Some(&quoted.value),
        i64::try_from(min).unwrap_or(i64::MAX),
        i64::try_from(max).unwrap_or(i64::MAX),
        pattern.as_deref(),
    ))
}

/// Whether `key` satisfies everything a key of `declared`'s map has to: the `@length` it is
/// ADMITTED by ([`KeyConstrainedMap::admitted_length`]), counted in CHARACTERS as the trait
/// measures a string, and the expression its key shape declares, matched as AWS's constraint
/// layer reads a modelled expression
/// ([`crate::state::pool_configuration::satisfies_modelled_pattern`]).
fn satisfies_key_shape(declared: &KeyConstrainedMap, key: &str) -> bool {
    let (min, max) = declared.admitted_length();
    if !crate::state::length_is_within(key, &(min..=max)) {
        return false;
    }
    declared.key_pattern.is_none_or(|pattern| {
        crate::state::pool_configuration::satisfies_modelled_pattern(key, pattern)
    })
}

/// A map the request carried: the keys it holds, and the whole map as a clause quotes it.
struct SubmittedMap {
    /// The keys, as the request spelled them — what the constraints are checked against.
    keys: Vec<String>,
    /// The map as the value half of a clause states it, `{<key>=<value>, …}`.
    value: String,
}

/// The map the request carried at `declared`'s member, or `None` when its body carries none
/// there.
///
/// Both renderings are the shared ones, and WHICH of them a member takes is read from the
/// model rather than from the body: a map whose values are modelled STRUCTURES has no value
/// any reader renders, so its entries are stated as the layer in front of this service prints
/// such a value ([`super::map_length_clause`]), and every other map is quoted over the values
/// the caller sent ([`crate::state::rendered_map`]). The rendering is held to the same
/// ceiling one clause of this service quotes a value up to
/// ([`super::validation::MAX_QUOTED_VALUE`]), so no message is sized by the request.
///
/// A map whose VALUE shape the model marks `@sensitive` is quoted over the values the caller
/// sent like every other map, which is the rendering the clauses stated at the SAME members by
/// the walk ahead of a handler carry ([`super::validation`], whose quoting states a marked
/// map's values too): an AWS constraint clause reports the offending input back to the one
/// reader that sent it, so a caller recovers the entry it has to fix from between the two
/// fixed halves around it, and `@sensitive` governs what this service DISCLOSES elsewhere —
/// nothing of the map is stored, logged or answered anywhere else by this.
fn quoted_submitted_map(declared: &KeyConstrainedMap, body: &[u8]) -> Option<SubmittedMap> {
    let member = declared.member;
    if let Some(printed) = super::map_length_clause::quoted_printed_map(member, body) {
        return Some(SubmittedMap {
            keys: printed.0,
            value: printed.1,
        });
    }
    let entries = submitted_map_entries_at(body, &[member])?;
    let keys: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
    let submitted: ::std::collections::BTreeMap<String, String> = entries.into_iter().collect();
    let value = quoted_echo_up_to(
        &crate::state::rendered_map(&submitted),
        super::validation::MAX_QUOTED_VALUE,
    )
    .into_owned();
    Some(SubmittedMap { keys, value })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json"
    );

    /// A request carrying `body`.
    fn request(body: String) -> RtRequest {
        RtRequest::new(::aws_smithy_types::body::SdkBody::from(body))
    }

    /// One row of the table, as the model states it:
    /// `(operation, member, min, max, pattern)`.
    type DeclaredMap = (String, String, i64, i64, Option<String>);

    /// Every `(operation, member, key bounds, key pattern)` the MODEL declares a
    /// key-constrained map at: an operation's input member whose target is a map whose KEY
    /// target declares a `@length` or a `@pattern`.
    fn declared_key_constrained_maps(model: &serde_json::Value) -> Vec<DeclaredMap> {
        let shapes = model["shapes"]
            .as_object()
            .expect("the model declares shapes");
        let mut declared: Vec<DeclaredMap> = Vec::new();
        for (shape_id, shape) in shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = shape_id
                .rsplit('#')
                .next()
                .expect("a shape id names a shape")
                .to_owned();
            let Some(input) = shape["input"]["target"].as_str() else {
                continue;
            };
            let Some(members) = shapes[input]["members"].as_object() else {
                continue;
            };
            for (member, declared_member) in members {
                let Some(target) = declared_member["target"].as_str() else {
                    continue;
                };
                let Some(map) = shapes.get(target) else {
                    continue;
                };
                if map["type"] != "map" {
                    continue;
                }
                let Some(key) = map["key"]["target"].as_str() else {
                    continue;
                };
                let traits = &shapes[key]["traits"];
                let length = &traits["smithy.api#length"];
                let pattern = traits["smithy.api#pattern"].as_str().map(ToOwned::to_owned);
                let (min, max) = (length["min"].as_i64(), length["max"].as_i64());
                if min.is_none() && max.is_none() && pattern.is_none() {
                    continue;
                }
                declared.push((
                    operation.clone(),
                    ::aws_smithy_schema_server::constraints::path::member(member),
                    min.unwrap_or(0),
                    max.unwrap_or(i64::MAX),
                    pattern,
                ));
            }
        }
        declared.sort();
        declared
    }

    /// RULE applied to the whole model: every map member whose key shape declares a
    /// constraint is stated here, with the bounds and the expression that shape declares, and
    /// nothing else is.
    ///
    /// The rows come from the MODEL rather than from a second hand-written list, so a member
    /// added to the model fails here instead of silently admitting a key AWS refuses.
    #[test]
    fn every_key_constrained_map_is_stated() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let declared = declared_key_constrained_maps(&model);
        let mut stated: Vec<DeclaredMap> = KEY_CONSTRAINED_MAPS
            .iter()
            .map(|row| {
                (
                    row.operation.to_owned(),
                    row.member.to_owned(),
                    i64::try_from(row.key_length.0).expect("a modelled bound fits an i64"),
                    i64::try_from(row.key_length.1).expect("a modelled bound fits an i64"),
                    row.key_pattern.map(ToOwned::to_owned),
                )
            })
            .collect();
        stated.sort();
        assert_eq!(
            stated, declared,
            "case \"the model's key-constrained maps\": expected {declared:?}, got {stated:?}"
        );
    }

    /// RULE: where a row admits keys the MODEL's own maximum would refuse, the bound it admits
    /// by is WIDER than the modelled one and the minimum is unchanged — a departure from the
    /// model only ever admits more keys, never refuses a key the model admits. A row that
    /// states a departure at all has to be a real one, so the override cannot be dropped back
    /// to the modelled bound and still satisfy this.
    #[test]
    fn an_admitted_bound_never_narrows_the_modelled_one() {
        for row in KEY_CONSTRAINED_MAPS {
            let (modelled_min, modelled_max) = row.key_length;
            let (min, max) = row.admitted_length();
            assert_eq!(
                min, modelled_min,
                "case {:?}: expected the modelled minimum {modelled_min}, got {min}",
                row.member
            );
            if row.admitted_key_length.is_some() {
                assert!(
                    max > modelled_max,
                    "case {:?}: a stated departure must admit keys the modelled maximum \
                     {modelled_max} refuses, got {max}",
                    row.member
                );
                continue;
            }
            assert_eq!(
                max, modelled_max,
                "case {:?}: a row stating no departure is held to the modelled maximum \
                 {modelled_max}, got {max}",
                row.member
            );
        }
    }

    /// RULE: every expression this table names is one the service's matcher actually applies
    /// — the matcher answers `true` for an expression it holds no compiled form of, so a
    /// pattern missing from it would admit every key.
    #[test]
    fn every_stated_expression_is_matched() {
        // A key no expression of this model admits: it is spelled with a character class
        // none of them names.
        let outside_every_expression = "!!not-a-modelled-key!!";
        for row in KEY_CONSTRAINED_MAPS {
            let Some(pattern) = row.key_pattern else {
                continue;
            };
            assert!(
                !crate::state::pool_configuration::satisfies_modelled_pattern(
                    outside_every_expression,
                    pattern
                ),
                "case {:?}: the expression {pattern:?} must be one the matcher compiles",
                row.member
            );
        }
    }

    /// RULE: a key outside the bounds a key of its map is admitted by earns one clause at the
    /// MAP MEMBER, quoting the whole map the request carried and listing what a key of that
    /// map has to satisfy — the bounds it was really held to; a request whose keys are inside
    /// them earns none.
    ///
    /// The rows differ along what the rule generalises over: which bound is broken (over the
    /// maximum, under the minimum), how many entries the map carries and how many of them are
    /// bad, the operation and the member, the key shape's expression, a map of modelled
    /// structures, the members admitted past their key shape's maximum, and the control rows
    /// sitting exactly ON each bound.
    #[test]
    fn a_key_outside_its_shape_earns_one_clause_at_the_member() {
        let over = "k".repeat(129);
        let at_maximum = "k".repeat(128);
        let (_, provider_name_max) = PROVIDER_NAME_KEY_LENGTH;
        let over_provider_name = "k".repeat(provider_name_max + 1);
        let at_provider_name_max = "k".repeat(provider_name_max);
        let tags_over = format!(r#"{{"ResourceArn":"arn","Tags":{{"{over}":"over"}}}}"#);
        let tags_at_bound = format!(r#"{{"ResourceArn":"arn","Tags":{{"{at_maximum}":"ok"}}}}"#);
        let role_mappings = |key: &str| {
            format!(
                r#"{{"IdentityPoolId":"us-east-1:0","Roles":{{}},"RoleMappings":{{"{key}":{{"Type":"Token"}}}}}}"#
            )
        };

        // (case, operation, body, the member each clause is expected at, the maximum each of
        // those clauses states)
        let rows: Vec<(&str, &str, String, Vec<&str>, usize)> = vec![
            (
                "a tag key one character past the maximum",
                "TagResource",
                tags_over,
                vec!["tags"],
                128,
            ),
            (
                "a tag key exactly on the maximum",
                "TagResource",
                tags_at_bound,
                vec![],
                128,
            ),
            (
                "an empty tag key, under the minimum",
                "TagResource",
                r#"{"ResourceArn":"arn","Tags":{"":"under"}}"#.to_owned(),
                vec!["tags"],
                128,
            ),
            (
                "a bad key beside a good one, in a map of three",
                "TagResource",
                r#"{"ResourceArn":"arn","Tags":{"":"under","Owner":"platform","Env":"test"}}"#
                    .to_owned(),
                vec!["tags"],
                128,
            ),
            (
                "the same map on an operation that declares no such member",
                "DescribeIdentityPool",
                r#"{"IdentityPoolId":"us-east-1:0","Tags":{"":"under"}}"#.to_owned(),
                vec![],
                128,
            ),
            (
                "a role key outside the role expression",
                "SetIdentityPoolRoles",
                r#"{"IdentityPoolId":"us-east-1:0","Roles":{"guest":"arn:aws:iam::1:role/r"}}"#
                    .to_owned(),
                vec!["roles"],
                128,
            ),
            (
                "the role keys the expression admits",
                "SetIdentityPoolRoles",
                r#"{"IdentityPoolId":"us-east-1:0","Roles":{"authenticated":"arn:a","unauthenticated":"arn:b"}}"#
                    .to_owned(),
                vec![],
                128,
            ),
            (
                "a role-mapping provider past its key shape's maximum, within the one the \
                 service enforces",
                "SetIdentityPoolRoles",
                role_mappings(&over),
                vec![],
                provider_name_max,
            ),
            (
                "a role-mapping provider exactly on the maximum the service enforces",
                "SetIdentityPoolRoles",
                role_mappings(&at_provider_name_max),
                vec![],
                provider_name_max,
            ),
            (
                "a role-mapping provider one character past that maximum, a map of modelled \
                 structures",
                "SetIdentityPoolRoles",
                role_mappings(&over_provider_name),
                vec!["roleMappings"],
                provider_name_max,
            ),
            (
                "an empty role-mapping provider, under the minimum",
                "SetIdentityPoolRoles",
                role_mappings(""),
                vec!["roleMappings"],
                provider_name_max,
            ),
            (
                "a principal-tag key and a login key, both past the key shape's maximum: only \
                 the principal tag is refused, a login being keyed by a provider name",
                "GetOpenIdTokenForDeveloperIdentity",
                format!(
                    r#"{{"IdentityPoolId":"us-east-1:0","Logins":{{"{over}":"t"}},"PrincipalTags":{{"{over}":"tier"}}}}"#
                ),
                vec!["principalTags"],
                128,
            ),
            (
                "a login key past the maximum a provider name is admitted by",
                "GetCredentialsForIdentity",
                format!(
                    r#"{{"IdentityId":"us-east-1:0","Logins":{{"{over_provider_name}":"t"}}}}"#
                ),
                vec!["logins"],
                provider_name_max,
            ),
            (
                "a supported login provider exactly on the maximum a provider name is admitted \
                 by",
                "CreateIdentityPool",
                format!(
                    r#"{{"IdentityPoolName":"pool","SupportedLoginProviders":{{"{at_provider_name_max}":"app"}}}}"#
                ),
                vec![],
                provider_name_max,
            ),
            (
                "an empty supported login provider, under the minimum",
                "CreateIdentityPool",
                r#"{"IdentityPoolName":"pool","SupportedLoginProviders":{"":"app"}}"#.to_owned(),
                vec!["supportedLoginProviders"],
                provider_name_max,
            ),
            (
                "a request carrying no map at all",
                "GetId",
                r#"{"IdentityPoolId":"us-east-1:0"}"#.to_owned(),
                vec![],
                128,
            ),
        ];

        for (case, operation, body, members, maximum) in rows {
            let clauses = refused_map_key_clauses(operation, &request(body));
            let stated: Vec<String> = clauses
                .iter()
                .map(|clause| {
                    clause
                        .split_once("' at '")
                        .and_then(|(_, rest)| rest.split_once('\''))
                        .map(|(member, _)| member.to_owned())
                        .unwrap_or_else(|| panic!("case {case:?}: a clause names its member, got {clause:?}"))
                })
                .collect();
            assert_eq!(
                stated, members,
                "case {case:?}: expected clauses at {members:?}, got {clauses:?}"
            );
            let requirements = format!(
                "Map keys must satisfy constraint: [Member must have length less than or equal \
                 to {maximum}, Member must have length greater than or equal to 1"
            );
            for clause in &clauses {
                assert!(
                    clause.contains(&requirements),
                    "case {case:?}: expected {requirements:?}, got {clause:?}"
                );
            }
        }
    }
}
