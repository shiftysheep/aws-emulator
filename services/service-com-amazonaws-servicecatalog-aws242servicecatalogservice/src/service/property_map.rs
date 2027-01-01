// SPDX-License-Identifier: CC0-1.0

//! The clauses this service states for a `ProvisionedProductProperties` entry the service does
//! not admit — a KEY the model's key shape does not declare, and a VALUE that names no AWS
//! resource — and the checks behind them.
//!
//! A map's KEY is the one constraint class no walk ahead of a handler reports: that walk treats
//! a key as a path SEGMENT rather than as a constrained leaf
//! (`vendor/smithy-schema-server/src/constraints.rs`), and codegen attaches a map member's
//! element constraints for its VALUES only — so a key outside the set its shape declares
//! reaches the handler and would be written to state. Every OTHER constraint of that map is
//! refused before any handler runs: its own `@length` through the collection pass of
//! [`super::submitted_collections`], and the `@length` its value shape declares through the
//! framework's own validating walk.
//!
//! The clause is stated at the MAP MEMBER, quoting the map the request carried and listing the
//! whole set a key of it has to satisfy, through the fleet's own statement of that clause
//! (`service_common::validation_message::map_key_requirements_refusal` over `…::requirement`):
//! nothing of the sentence is spelled here, so a clause about a key reads exactly like one
//! about a member the walk did report. The ORDER that set is listed in is not spelled here
//! either — it is computed from the declared values themselves
//! (`service_common::validation_message::hashed_enum_order`), so it belongs to the enumerated
//! TYPE and holds for a type the model gains without a row anywhere. What this module states is
//! only WHICH shape's values a key of this map has to be one of.
//!
//! # The VALUE half
//!
//! Both keys the model admits take an ARN — "the LAUNCH_ROLE key accepts role ARNs … Only a
//! role ARN is valid. A user ARN is invalid", "the OWNER key accepts user ARNs, IAM role ARNs,
//! and STS assumed-role ARNs" (`smithy_query query="doc"
//! shape="UpdateProvisionedProductPropertiesInput" member="ProvisionedProductProperties"`) — and
//! the model constrains that value by LENGTH alone, so what the value has to be is the service's
//! own check rather than the walk's ([`property_value_refusal`]). What is checked here is the
//! half BOTH keys state: a value that is not a well-formed ARN names no resource at all, and the
//! IAM entity an admitted ARN names is held to the `@length` that entity's own API declares for
//! its name.
//!
//! What is NOT checked here is which KIND of ARN each key narrows to — a user ARN under
//! `LAUNCH_ROLE`, or an ARN of another service under either key. Those values are no role and no
//! identity, so the service refuses them, but with what code and what sentence is recorded
//! nowhere this crate can read, and answering a guessed refusal would state a refusal AWS does
//! not. They are therefore left to a recording of that class rather than invented here.

/// The values a key of this map has to be one of: the ones the model declares for `PropertyKey`
/// (`smithy_query query="shape" shape="PropertyKey"`: `OWNER` | `LAUNCH_ROLE`), as the generated
/// list holds them — so a value the model gains or loses needs no edit here, and a refusal can
/// neither advertise a value the enum does not admit nor leave one out. The ORDER a clause lists
/// them in is not this list's ([`stated_property_keys`]).
use crate::ops::types::PROPERTY_KEY_VALUES;

/// The member path a clause about the properties map is stated at, as a violation spells one
/// (lowerCamel, `aws_smithy_schema_server::constraints::path`).
const PROPERTIES_MEMBER_PATH: &str = "provisionedProductProperties";

/// `PropertyKey`'s value set in the order a clause of this service lists it, which is the order
/// the front door in front of these services walks its own table of the admissible values in
/// (`service_common::validation_message::hashed_enum_order`) rather than the order the model
/// declares them in.
///
/// Computed from the declared values, so it is a property of the enumerated TYPE: nothing of the
/// request and nothing in the store varies it, and no member of this service carries a listing
/// order of its own. [`the_stated_key_set_is_every_modelled_value_as_the_front_door_lists_them`]
/// pins the result against the recorded listing.
fn stated_property_keys() -> Vec<String> {
    ::service_common::validation_message::hashed_enum_order(PROPERTY_KEY_VALUES)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// `PropertyKey`'s declared `@length` bounds
/// (`smithy_query query="shape" shape="PropertyKey"`: `@length` 1..128), which a clause about a
/// key of this map lists beside that key shape's value set.
const MAX_PROPERTY_KEY: i64 = 128;
const MIN_PROPERTY_KEY: i64 = 1;

/// The whole refusal a `ProvisionedProductProperties` map carrying a key the model's
/// `PropertyKey` does not admit earns, or `None` for a map every key of which it does.
#[must_use]
pub(crate) fn property_key_refusal(
    properties: &::std::collections::HashMap<String, String>,
) -> Option<String> {
    if properties
        .keys()
        .all(|key| PROPERTY_KEY_VALUES.contains(&key.as_str()))
    {
        return None;
    }
    // The clause quotes the map in KEY order, which is the one order the built input has.
    let mut entries: Vec<(&str, String)> = properties
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    Some(
        ::service_common::validation_message::map_key_requirements_refusal(
            PROPERTIES_MEMBER_PATH,
            quoted.as_deref(),
            // What a key has to satisfy is the WHOLE set `PropertyKey` declares — its `@length`
            // bounds and its value set, in the order a clause lists a key's requirements —
            // each sentence the framework's own, and the value set in the order a clause of this
            // service lists one ([`stated_property_keys`]).
            &[
                ::service_common::validation_message::requirement(
                    ::aws_smithy_schema_server::constraints::ViolationKind::MaxLength(
                        MAX_PROPERTY_KEY,
                    ),
                ),
                ::service_common::validation_message::requirement(
                    ::aws_smithy_schema_server::constraints::ViolationKind::MinLength(
                        MIN_PROPERTY_KEY,
                    ),
                ),
                ::service_common::validation_message::requirement(
                    ::aws_smithy_schema_server::constraints::ViolationKind::EnumValue(
                        stated_property_keys(),
                    ),
                ),
            ],
        ),
    )
}

/// How this service refuses a property value it cannot read as an ARN at all.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, check
/// `servicecatalog.update-provisioned-product-properties-value-over-1024-chars-rejected`): the
/// sentence is fixed and the value, exactly as the request spelled it, is its only variable
/// part — the member it arrived on is named nowhere, so one map's entries are refused in one
/// wording whichever key carried the value.
fn arn_syntax_invalid(value: &str) -> String {
    format!("Arn syntax is invalid: {value}")
}

/// What the NAME of one kind of IAM entity has to satisfy, for a property value whose ARN
/// names an entity of that kind.
struct StatedEntityName {
    /// The token an ARN's resource field opens with for this kind of entity (`role/<name>`,
    /// `user/<name>`), as [`::service_common::arn::Arn::resource_type`] reads one.
    resource_type: &'static str,
    /// The parameter a refusal names that entity's name as, which is how the API that owns the
    /// entity spells it rather than how this request's own member is spelled.
    parameter: &'static str,
    /// The `@length` bounds that API declares for the name.
    min_length: i64,
    max_length: i64,
}

/// What an admitted property value's ARN has to name, per kind of IAM entity: AWS IAM declares
/// a role's name (`RoleName`) and a user's name (`UserName`) as 1 to 64 characters each, and a
/// refusal of a value naming a longer one states that bound at the entity's own parameter.
///
/// An ARN whose resource names something else — an STS assumed-role session, a resource of
/// another service — carries no name this table bounds, so only the ARN form is read of it.
const STATED_ENTITY_NAMES: &[StatedEntityName] = &[
    StatedEntityName {
        resource_type: "role",
        parameter: "roleName",
        min_length: 1,
        max_length: 64,
    },
    StatedEntityName {
        resource_type: "user",
        parameter: "userName",
        min_length: 1,
        max_length: 64,
    },
];

/// What separates an ARN resource field's TYPE from the path and name that follow it, in either
/// form a resource field is written in (`role/<name>`, `role:<name>`) — the same two separators
/// `service_common::arn::Arn::resource_type` reads that type up to.
const RESOURCE_NAME_SEPARATORS: [char; 2] = ['/', ':'];

/// What separates an IAM entity's PATH from its name, which is written with `/` alone.
const ENTITY_PATH_SEPARATOR: char = '/';

/// The whole refusal a `ProvisionedProductProperties` map carrying a VALUE that names no AWS
/// resource earns, or `None` for a map every value of which does.
///
/// One rule over both keys the model admits, since both take an ARN: a value that is not a
/// well-formed ARN is refused as unreadable ([`arn_syntax_invalid`]), and the IAM entity an ARN
/// of a kind this service bounds names is held to that name's own `@length`
/// ([`STATED_ENTITY_NAMES`]). The LENGTH of the value itself is the model's
/// (`PropertyValue` `@length` 0..1024) and is refused before any handler runs, so nothing of it
/// is read here.
#[must_use]
pub(crate) fn property_value_refusal(
    properties: &::std::collections::HashMap<String, String>,
) -> Option<String> {
    // The entries are read in KEY order, so a map breaking the rule in more than one entry is
    // refused about the same entry however the built map iterates.
    let mut entries: Vec<(&str, &str)> = properties
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    entries.sort_unstable();
    entries
        .into_iter()
        .find_map(|(_, value)| stated_value_refusal(value))
}

/// The refusal ONE property value earns: the ARN form first, since a value that is no ARN
/// names no entity whose name could be bounded at all.
fn stated_value_refusal(value: &str) -> Option<String> {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return Some(arn_syntax_invalid(value));
    };
    // Which KIND of resource the ARN addresses, read the one way this tree reads one
    // (`service_common::arn::Arn::resource_type`, which takes the `…:type/id` and the
    // `…:type:id` form alike); a kind this bounds no name of carries nothing to check.
    let stated = STATED_ENTITY_NAMES
        .iter()
        .find(|entity| entity.resource_type == arn.resource_type())?;
    // What follows that type in the resource field is the name, and a resource field naming
    // none at all (`…:role`) has nothing to bound either.
    let (_, path_and_name) = arn.resource.split_once(RESOURCE_NAME_SEPARATORS)?;
    // An entity's name may be preceded by a PATH (`role/service-role/<name>`), which is no
    // part of the name the bound is about.
    let name = match path_and_name.rsplit_once(ENTITY_PATH_SEPARATOR) {
        Some((_path, name)) => name,
        None => path_and_name,
    };
    let length = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    let broken = if length > stated.max_length {
        ::aws_smithy_schema_server::constraints::ViolationKind::MaxLength(stated.max_length)
    } else if length < stated.min_length {
        ::aws_smithy_schema_server::constraints::ViolationKind::MinLength(stated.min_length)
    } else {
        return None;
    };
    entity_name_refusal(stated.parameter, broken)
}

/// The clause a name outside those bounds is refused with, in AWS's validation envelope: the
/// parameter the name arrived as and the bound it missed, with the name itself WITHHELD —
/// the requirement is what that parameter admits rather than the one value that missed it.
///
/// Every word of it is the fleet's own statement of that clause
/// (`service_common::validation_message::valueless_clause` over the framework's requirement,
/// in `…::envelope_over`'s envelope), so a clause this service states about an entity's name
/// reads exactly like one the validating walk reported about a member.
fn entity_name_refusal(
    parameter: &str,
    broken: ::aws_smithy_schema_server::constraints::ViolationKind,
) -> Option<String> {
    let violation = ::aws_smithy_schema_server::constraints::Violation {
        path: parameter.to_string(),
        kind: broken,
        value: None,
        sensitive: false,
    };
    let clause = ::service_common::validation_message::valueless_clause(&violation)?;
    ::service_common::validation_message::envelope_over(&[clause])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The set a clause of this service states for `PropertyKey` is every value the model
    /// declares for it, in the order the front door lists them — which for this type is the
    /// RECORDED listing (corpus `simparity-behavioral-aws-v1`, check
    /// `servicecatalog.update-provisioned-product-properties-over-100-entries-rejected`) and not
    /// the order the model declares the values in.
    ///
    /// Both halves matter: the derivation may neither advertise a value the enum does not admit
    /// nor leave one out, and the order it computes is part of the message a client compares.
    #[test]
    fn the_stated_key_set_is_every_modelled_value_as_the_front_door_lists_them() {
        let stated = stated_property_keys();
        let mut held: Vec<&str> = stated.iter().map(String::as_str).collect();
        let mut modelled: Vec<&str> = PROPERTY_KEY_VALUES.to_vec();
        held.sort_unstable();
        modelled.sort_unstable();
        assert_eq!(
            held, modelled,
            "expected the stated set to hold every modelled PropertyKey, got {stated:?} against \
             {PROPERTY_KEY_VALUES:?}"
        );
        assert_eq!(
            stated,
            vec!["LAUNCH_ROLE".to_string(), "OWNER".to_string()],
            "expected the recorded listing of PropertyKey's values, got {stated:?}"
        );
    }

    /// One row of the properties-map table: the entries the request carried, and the
    /// requirement the clause refusing it must state (`None` for a map every key of which the
    /// model admits).
    struct PropertyMapRow<'row> {
        case: &'row str,
        entries: Vec<(&'row str, &'row str)>,
        requirement: Option<&'row str>,
    }

    /// The set a clause states for a key outside `PropertyKey`: the whole set that key shape
    /// declares, in the order a clause lists a key's requirements.
    const KEY_SET: &str =
        "Map keys must satisfy constraint: [Member must have length less than or equal to 128, \
         Member must have length greater than or equal to 1, Member must satisfy enum value \
         set: [LAUNCH_ROLE, OWNER]]";

    /// A map every key of which the model admits earns no refusal; one carrying any other key
    /// earns a clause stating the map and the whole set a key of it has to satisfy.
    ///
    /// The rows differ along how many entries the map holds, which of them the model admits,
    /// where the offending key sits and how long the values are.
    #[test]
    fn a_key_outside_the_modelled_set_is_refused_about_the_map() {
        let map = |entries: &[(&str, &str)]| {
            entries
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<::std::collections::HashMap<String, String>>()
        };
        // `PropertyValue` admits up to 1024 characters: a value of that length is no key's
        // business, so a map carrying one and nothing else earns no clause here.
        let longest = "v".repeat(1024);
        let cases = vec![
            PropertyMapRow {
                case: "one admitted key",
                entries: vec![("OWNER", "arn")],
                requirement: None,
            },
            PropertyMapRow {
                case: "every admitted key",
                entries: vec![("OWNER", "arn"), ("LAUNCH_ROLE", "role")],
                requirement: None,
            },
            PropertyMapRow {
                case: "no entry at all",
                entries: vec![],
                requirement: None,
            },
            PropertyMapRow {
                case: "an empty value, the shortest admitted",
                entries: vec![("OWNER", "")],
                requirement: None,
            },
            PropertyMapRow {
                case: "a value of exactly the declared length",
                entries: vec![("OWNER", longest.as_str())],
                requirement: None,
            },
            PropertyMapRow {
                case: "one key the model does not admit",
                entries: vec![("P001", "v")],
                requirement: Some(KEY_SET),
            },
            PropertyMapRow {
                case: "an admitted key beside one the model does not admit",
                entries: vec![("OWNER", "arn"), ("P001", "v")],
                requirement: Some(KEY_SET),
            },
        ];
        for row in &cases {
            let case = row.case;
            let answered = property_key_refusal(&map(&row.entries));
            assert_eq!(
                answered.is_some(),
                row.requirement.is_some(),
                "case {case:?}: expected the map to {} refused, got {answered:?}",
                if row.requirement.is_some() {
                    "be"
                } else {
                    "not be"
                }
            );
            if let (Some(stated), Some(requirement)) = (answered, row.requirement) {
                assert!(
                    stated.starts_with("1 validation error detected: Value '{")
                        && stated.contains(&format!("' at '{PROPERTIES_MEMBER_PATH}' failed to "))
                        && stated.ends_with(requirement),
                    "case {case:?}: expected a clause stating {requirement:?}, got {stated:?}"
                );
            }
        }
    }

    /// One row of the property-VALUE table: the entries the request carried, and the whole
    /// refusal they earn (`None` for a map every value of which names a resource).
    struct PropertyValueRow {
        case: &'static str,
        entries: Vec<(&'static str, String)>,
        refusal: Option<String>,
    }

    /// A property value names a resource: one that is no ARN at all is refused as unreadable,
    /// and the IAM entity an ARN names is held to that entity's own name bounds — at the
    /// parameter the API that owns the entity spells it as.
    ///
    /// The rows differ along which key carries the value, which kind of entity the ARN names,
    /// which of the two bounds is broken and by how much, and whether the name sits behind a
    /// path.
    #[test]
    fn a_property_value_names_a_resource_whose_name_is_within_its_bounds() {
        let map = |entries: &[(&str, String)]| {
            entries
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect::<::std::collections::HashMap<String, String>>()
        };
        let role = |name: &str| format!("arn:aws:iam::000000000000:role/{name}");
        let user = |name: &str| format!("arn:aws:iam::000000000000:user/{name}");
        // The two bounds AWS IAM declares for an entity's name, as a refusal states them.
        let too_long = |parameter: &str| {
            format!(
                "1 validation error detected: Value at '{parameter}' failed to satisfy \
                 constraint: Member must have length less than or equal to 64"
            )
        };
        let too_short = |parameter: &str| {
            format!(
                "1 validation error detected: Value at '{parameter}' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1"
            )
        };
        let cases = vec![
            PropertyValueRow {
                case: "a role ARN of the account",
                entries: vec![("LAUNCH_ROLE", role("launcher"))],
                refusal: None,
            },
            PropertyValueRow {
                case: "a user ARN of the account",
                entries: vec![("OWNER", user("heir"))],
                refusal: None,
            },
            PropertyValueRow {
                case: "an assumed-role session ARN, whose name this bounds nothing of",
                entries: vec![(
                    "OWNER",
                    format!("arn:aws:sts::000000000000:assumed-role/{}/session", "r".repeat(70)),
                )],
                refusal: None,
            },
            PropertyValueRow {
                case: "a role name of exactly the largest admitted",
                entries: vec![("LAUNCH_ROLE", role(&"r".repeat(64)))],
                refusal: None,
            },
            PropertyValueRow {
                case: "a role name one character past the largest admitted",
                entries: vec![("LAUNCH_ROLE", role(&"r".repeat(65)))],
                refusal: Some(too_long("roleName")),
            },
            PropertyValueRow {
                case: "a user name one character past the largest admitted",
                entries: vec![("OWNER", user(&"u".repeat(65)))],
                refusal: Some(too_long("userName")),
            },
            PropertyValueRow {
                case: "a role name of exactly the shortest admitted",
                entries: vec![("LAUNCH_ROLE", role("r"))],
                refusal: None,
            },
            PropertyValueRow {
                case: "a role ARN naming no name at all",
                entries: vec![("LAUNCH_ROLE", role(""))],
                refusal: Some(too_short("roleName")),
            },
            PropertyValueRow {
                case: "a role name behind a path",
                entries: vec![("LAUNCH_ROLE", role(&format!("service-role/{}", "r".repeat(64))))],
                refusal: None,
            },
            PropertyValueRow {
                case: "a role name behind a path, past the largest admitted",
                entries: vec![("LAUNCH_ROLE", role(&format!("service-role/{}", "r".repeat(65))))],
                refusal: Some(too_long("roleName")),
            },
            PropertyValueRow {
                case: "no value at all",
                entries: vec![("OWNER", String::new())],
                refusal: Some("Arn syntax is invalid: ".to_string()),
            },
            PropertyValueRow {
                case: "a value that is no ARN",
                entries: vec![("OWNER", "first-owner".to_string())],
                refusal: Some("Arn syntax is invalid: first-owner".to_string()),
            },
            PropertyValueRow {
                case: "a value with too few of an ARN's fields",
                entries: vec![("OWNER", "arn:aws:iam::000000000000".to_string())],
                refusal: Some("Arn syntax is invalid: arn:aws:iam::000000000000".to_string()),
            },
            PropertyValueRow {
                case: "an ARN of another service, which names no entity this bounds",
                entries: vec![("OWNER", "arn:aws:s3:::bucket/key".to_string())],
                refusal: None,
            },
            PropertyValueRow {
                case: "an admitted value beside one that is no ARN",
                entries: vec![
                    ("LAUNCH_ROLE", role("launcher")),
                    ("OWNER", "second-owner".to_string()),
                ],
                refusal: Some("Arn syntax is invalid: second-owner".to_string()),
            },
        ];
        for row in &cases {
            let case = row.case;
            let answered = property_value_refusal(&map(&row.entries));
            assert_eq!(
                answered, row.refusal,
                "case {case:?}: expected {:?}, got {answered:?}",
                row.refusal
            );
        }
    }
}
