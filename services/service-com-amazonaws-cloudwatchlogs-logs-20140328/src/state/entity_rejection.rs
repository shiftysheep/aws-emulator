// SPDX-License-Identifier: CC0-1.0

//! Why the ENTITY a `PutLogEvents` request carried was rejected, when it was.
//!
//! "The entity associated with the log events in a `PutLogEvents` call" is telemetry
//! metadata about what produced the events, not part of them: the events of a request whose
//! entity cannot be read are still ingested, and the response says why the entity was not —
//! `PutLogEventsResponse$rejectedEntityInfo`, "information about why the entity is rejected
//! when calling PutLogEvents. Only returned when the entity is rejected." So an entity this
//! module rejects costs the batch nothing, and an entity it admits adds no member to the
//! response at all.
//!
//! What makes an entity readable is the contract of its own two maps:
//!
//! * `Entity$keyAttributes`, "the attributes of the entity which identify the specific
//!   entity […] There are five allowed attributes (key names): `Type`, `ResourceType`,
//!   `Identifier`, `Name`, and `Environment`" — so the `Type` says which kind of object the
//!   rest identifies, the attributes that kind is identified by have to be there, an
//!   attribute that states ANOTHER kind's identity does not belong beside it, and a key name
//!   outside those five is not an attribute of an entity at all;
//! * `Entity$attributes`, "additional attributes of the entity that are not used to specify
//!   the identity of the entity", which identify nothing: an attribute of one is a COORDINATE
//!   its producer states about itself, named the way the guide that member links to names them
//!   — one of the names that guide publishes, or a producer's own in the same namespaced form
//!   ([`reads_as_an_attribute`]) — so a word that names no coordinate of anything is not an
//!   attribute of an entity, and neither is a coordinate the SERVICE itself defines the values
//!   of ([`PublishedAttribute::values`]) stated as something outside them, while what is
//!   stated under every other name that names an attribute is the producer's own text, held to
//!   the length its shape declares and to nothing else.
//!
//! The SIZE of the whole entity is read before any of it ([`MAX_ENTITY_BYTES`]): an entity
//! that spends more than that on its two maps together is too large to read, whatever it
//! carries. Then the REQUIRED fields of the identity map, its extra key names after them, and
//! the additional attributes beside it last ([`error_type`]), so an entity that identifies
//! nothing is reported for what it is missing rather than for what it carries besides.
//!
//! Every value the rejection can carry is one of the modelled
//! [`EntityRejectionErrorType`](crate::ops::types::ENTITY_REJECTION_ERROR_TYPE_VALUES)
//! values, each naming the part of the entity that could not be read — which is the whole
//! diagnostic a caller gets, since the call still answers 200.
//!
//! The two maps are also held to the bounds the model gives them — `keyAttributes` 2..4
//! entries, `attributes` 0..10, each key and value bounded — but those are modelled
//! constraints of the REQUEST, so the framework's own validation refuses a request that
//! breaks one before this module is reached: the rejections stated here are the ones left for
//! the service to take.

use std::collections::HashMap;

use crate::ops::types::{Entity, RejectedEntityInfo};

/// The `keyAttributes` key that says which kind of object the entity is: "There are five
/// allowed attributes (key names): `Type`, `ResourceType`, `Identifier`, `Name`, and
/// `Environment`" (`Entity$keyAttributes`), of which this one is the entity's type.
const TYPE_ATTRIBUTE: &str = "Type";

/// The `keyAttributes` key naming the type of the AWS resource a `Resource` entity is.
const RESOURCE_TYPE_ATTRIBUTE: &str = "ResourceType";

/// The `keyAttributes` key naming the identifier of the AWS resource a `Resource` entity is.
const IDENTIFIER_ATTRIBUTE: &str = "Identifier";

/// The `keyAttributes` key naming a `Service` entity.
const NAME_ATTRIBUTE: &str = "Name";

/// The `keyAttributes` key naming the environment an entity runs in.
const ENVIRONMENT_ATTRIBUTE: &str = "Environment";

/// The entity types that identify an object by its NAME: a service of the account, a service
/// it calls, and the AWS-managed form of one. The CloudWatch entity `Type` catalogue is one
/// across the services that take an entity; its values are the ones the sibling Application
/// Signals model documents for the same `Type` attribute
/// (`smithy_query(query="doc",shape="KeyAttributes")` there).
const NAMED_ENTITY_TYPES: [&str; 3] = ["Service", "RemoteService", "AWS::Service"];

/// The entity types that identify an object by its RESOURCE TYPE AND IDENTIFIER. See
/// [`NAMED_ENTITY_TYPES`] for where the catalogue comes from.
const RESOURCE_ENTITY_TYPES: [&str; 2] = ["Resource", "AWS::Resource"];

/// The error type for an entity whose `keyAttributes` carry a key name that is not one of the
/// five the member admits, or one of the five that states ANOTHER entity type's identity than
/// the one the entity declared.
const INVALID_KEY_ATTRIBUTES: &str = "InvalidKeyAttributes";

/// The error type for an entity whose `Type` is not one of the entity types
/// ([`NAMED_ENTITY_TYPES`], [`RESOURCE_ENTITY_TYPES`]).
const INVALID_TYPE_VALUE: &str = "InvalidTypeValue";

/// The error type for an entity that leaves out an attribute its own type is identified by.
const MISSING_REQUIRED_FIELDS: &str = "MissingRequiredFields";

/// The error type for an entity whose `attributes` carry an entry that cannot be read as an
/// additional attribute of an entity ([`reads_as_an_attribute`]): a name that names no
/// attribute at all, or a coordinate the service defines the values of stated as something
/// outside them.
const INVALID_ATTRIBUTES: &str = "InvalidAttributes";

/// The error type for an entity that is too large to be read at all
/// ([`MAX_ENTITY_BYTES`]).
const ENTITY_SIZE_TOO_LARGE: &str = "EntitySizeTooLarge";

/// How many bytes ONE entity's two maps may spend on their keys and values together.
///
/// RECORDED: an entity carrying one 512-character value beside a complete identity is answered
/// `EntitySizeTooLarge` — for a `keyAttributes` value and for an `attributes` value alike —
/// while the same entity with small values is read. So the budget the entity has for its
/// identity and its additional attributes TOGETHER is the width of ONE value, not one per
/// entry: an entity that spends a whole value's worth of it and then names anything else is
/// past the size one can be read at, however many entries it has. The number is that width,
/// which is also the widest single value either map admits (`EntityKeyAttributesValue` and
/// `EntityAttributesValue` are each `@length(max: 512)`) — the bound the recorded boundary sits
/// exactly on.
const MAX_ENTITY_BYTES: usize = 512;

/// The `attributes` names the telemetry guide PUBLISHES.
///
/// `Entity$attributes` links its names to "How to add related information to telemetry" in the
/// CloudWatch User Guide
/// (`smithy_query(query="doc",shape="Entity",member="attributes")`), whose table of attributes
/// is this list: the platform an entity runs on, where the name of a service entity came from,
/// and the Kubernetes, EC2, host and telemetry coordinates beside them.
///
/// The guide's own names are the ones a producer does not have to NAMESPACE: two of them are a
/// bare word (`Host`, `PlatformType`), and every other attribute name is read by its FORM
/// instead ([`names_a_producers_own_coordinate`]). So this list is what admits those two rather
/// than a closed set of everything an entity may carry.
///
/// Most of the names state what the PRODUCER observed of itself — the cluster it runs in, the
/// host it runs on, the version of the agent that sent the telemetry — so what is stated under
/// one of those is the producer's own text, held to the `@length` its shape declares
/// (`EntityAttributesValue`, 1..512) and to nothing else ([`VALUE_STATED_BY_THE_PRODUCER`]).
/// RECORDED: an entity filling the whole map the member admits with such coordinates is read,
/// and the response carries no `rejectedEntityInfo` at all.
///
/// A name whose coordinate the SERVICE defines carries the values it defines beside it
/// ([`PublishedAttribute::values`]).
const ATTRIBUTE_CATALOGUE: [PublishedAttribute; 16] = [
    PublishedAttribute::stated("AWS.Application"),
    PublishedAttribute::stated("AWS.Application.ARN"),
    PublishedAttribute::stated("AWS.ServiceNameSource"),
    PublishedAttribute::stated("EC2.AutoScalingGroup"),
    PublishedAttribute::stated("EC2.InstanceId"),
    PublishedAttribute::stated("EKS.Cluster"),
    PublishedAttribute::stated("Host"),
    PublishedAttribute::stated("K8s.Cluster"),
    PublishedAttribute::stated("K8s.Namespace"),
    PublishedAttribute::stated("K8s.Node"),
    PublishedAttribute::stated("K8s.Pod"),
    PublishedAttribute::stated("K8s.Workload"),
    PublishedAttribute::drawn_from("PlatformType", PLATFORM_TYPES),
    PublishedAttribute::stated("Telemetry.Agent"),
    PublishedAttribute::stated("Telemetry.SDK"),
    PublishedAttribute::stated("Telemetry.Source"),
];

/// What ONE of the attribute names the guide publishes admits: the name, and the values the
/// coordinate it states is drawn from.
#[derive(Debug)]
struct PublishedAttribute {
    /// The attribute name, as the guide's table publishes it ([`ATTRIBUTE_CATALOGUE`]).
    name: &'static str,
    /// The values this coordinate is drawn FROM, where it is one the SERVICE defines rather
    /// than one the producer observed of itself: an entity that states anything else under
    /// this name states a coordinate of nothing, so it is no more readable than one named by a
    /// word that names no coordinate at all. [`VALUE_STATED_BY_THE_PRODUCER`] (empty) is the
    /// name whose value is the producer's own text, read whatever it says.
    values: &'static [&'static str],
}

impl PublishedAttribute {
    /// A published name whose value is the producer's own text
    /// ([`VALUE_STATED_BY_THE_PRODUCER`]).
    const fn stated(name: &'static str) -> Self {
        Self {
            name,
            values: VALUE_STATED_BY_THE_PRODUCER,
        }
    }

    /// A published name whose coordinate is drawn from the values `values`.
    const fn drawn_from(name: &'static str, values: &'static [&'static str]) -> Self {
        Self { name, values }
    }
}

/// The values of an attribute whose coordinate the PRODUCER states of itself: none the service
/// knows, so the text it carries is read whatever it says
/// ([`PublishedAttribute::values`]).
const VALUE_STATED_BY_THE_PRODUCER: &[&str] = &[];

/// The platforms an entity can run ON, which `PlatformType` states: the compute platforms of
/// the guide's own table for that name (the three container and instance platforms of AWS, its
/// serverless one, Kubernetes anywhere else, and the platform of a producer that is on none of
/// them), the one coordinate of the table whose values the SERVICE defines rather than the
/// producer.
///
/// RECORDED: an entity whose `PlatformType` states a word outside them is answered
/// `InvalidAttributes`, while the same entity stating one of them is read.
const PLATFORM_TYPES: &[&str] = &[
    "AWS::EC2",
    "AWS::ECS",
    "AWS::EKS",
    "AWS::Lambda",
    "Generic",
    "K8s",
];

/// The separator between the segments of a NAMESPACED attribute name: every attribute name the
/// guide publishes past its two bare words is `<Namespace>.<Name>` — the producer that observed
/// the coordinate, then the coordinate (`K8s.Namespace`, `EC2.InstanceId`,
/// `Telemetry.Source`) — and that is the form a producer names an attribute of its own by.
const ATTRIBUTE_NAMESPACE_SEPARATOR: char = '.';

/// The entry of the guide's table `name` names, for a name it publishes
/// ([`ATTRIBUTE_CATALOGUE`]).
fn published_attribute(name: &str) -> Option<&'static PublishedAttribute> {
    ATTRIBUTE_CATALOGUE
        .iter()
        .find(|attribute| attribute.name == name)
}

/// Whether `name` is a name in the NAMESPACED form the guide's own names take — a producer's
/// namespace and the coordinate it states, each segment carrying text.
///
/// RECORDED, both halves: an entity whose attributes map is at the count the member admits and
/// names namespaced coordinates the guide's own table does not carry is READ, and the response
/// says nothing about its entity — so the names are not a closed set; while a bare one-character
/// name is answered `InvalidAttributes` — so a word that names no coordinate of anything is no
/// attribute name either.
fn names_a_producers_own_coordinate(name: &str) -> bool {
    name.contains(ATTRIBUTE_NAMESPACE_SEPARATOR)
        && name
            .split(ATTRIBUTE_NAMESPACE_SEPARATOR)
            .all(|segment| !segment.trim().is_empty())
}

/// Why `entity` was rejected, or `None` for a request that carried no entity or carried one
/// this service can read — in which case the response reports no `rejectedEntityInfo` at all
/// (see the module docs).
#[must_use]
pub fn rejection(entity: Option<&Entity>) -> Option<RejectedEntityInfo> {
    let entity = entity?;
    error_type(entity).map(|error_type| RejectedEntityInfo {
        error_type: error_type.to_string(),
    })
}

/// The [`EntityRejectionErrorType`](crate::ops::types::ENTITY_REJECTION_ERROR_TYPE_VALUES)
/// value naming what cannot be read in `entity`.
///
/// The SIZE of the whole entity comes first: one past the budget is too large to read whatever
/// it carries, so nothing of its content is read for it ([`MAX_ENTITY_BYTES`]).
///
/// Then the REQUIRED fields — the `Type` that says which kind of object the entity is, and the
/// attributes that type is identified by — because they are what the entity has to carry to
/// identify anything at all; only an entity that does identify something is then held to what
/// its identity map carries BESIDES that identity: a key name outside the five the member
/// admits, and one of the five that states another type's identity. So an entity that
/// identifies nothing is reported for what it is missing rather than for what it carries
/// beyond it. The ADDITIONAL attributes come last, because they identify nothing at all
/// ([`states_unreadable_attribute`]).
fn error_type(entity: &Entity) -> Option<&'static str> {
    if entity_bytes(entity) > MAX_ENTITY_BYTES {
        return Some(ENTITY_SIZE_TOO_LARGE);
    }
    let key_attributes = entity.key_attributes.as_ref()?;
    let Some(entity_type) = key_attributes
        .get(TYPE_ATTRIBUTE)
        .filter(|entity_type| !entity_type.trim().is_empty())
    else {
        // The `Type` is what the rest of the key attributes are read under, so an entity
        // without one identifies nothing.
        return Some(MISSING_REQUIRED_FIELDS);
    };
    let identified_by: &[&str] = if NAMED_ENTITY_TYPES.contains(&entity_type.as_str()) {
        &[NAME_ATTRIBUTE]
    } else if RESOURCE_ENTITY_TYPES.contains(&entity_type.as_str()) {
        &[RESOURCE_TYPE_ATTRIBUTE, IDENTIFIER_ATTRIBUTE]
    } else {
        // An entity type outside the catalogue identifies nothing either, and which
        // attributes it would be identified BY is unknown, so it is reported for the type.
        return Some(INVALID_TYPE_VALUE);
    };
    if identified_by
        .iter()
        .any(|attribute| missing(key_attributes, attribute))
    {
        return Some(MISSING_REQUIRED_FIELDS);
    }
    // What the entity carries BESIDES a complete identity, which is one question and not two:
    // a key name outside the five the member admits is no attribute of an entity at all, and
    // one of the five that states ANOTHER type's identity does not fit the type this entity
    // declared — either way the identity map carries a key attribute that cannot be read
    // there. The environment an entity runs in fits every type, since it states no identity of
    // its own.
    if key_attributes.keys().any(|key| {
        ![TYPE_ATTRIBUTE, ENVIRONMENT_ATTRIBUTE].contains(&key.as_str())
            && !identified_by.contains(&key.as_str())
    }) {
        return Some(INVALID_KEY_ATTRIBUTES);
    }
    // The additional attributes identify nothing, so they are read last.
    states_unreadable_attribute(entity.attributes.as_ref()).then_some(INVALID_ATTRIBUTES)
}

/// How many bytes `entity` spends: the keys and the values of both its maps, which is
/// everything one carries ([`MAX_ENTITY_BYTES`]).
fn entity_bytes(entity: &Entity) -> usize {
    [entity.key_attributes.as_ref(), entity.attributes.as_ref()]
        .into_iter()
        .flatten()
        .flat_map(HashMap::iter)
        .map(|(name, value)| name.len().saturating_add(value.len()))
        .fold(0usize, usize::saturating_add)
}

/// Whether `attributes` carries an entry that cannot be read as an additional attribute of an
/// entity ([`reads_as_an_attribute`]).
fn states_unreadable_attribute(attributes: Option<&HashMap<String, String>>) -> bool {
    let Some(attributes) = attributes else {
        return false;
    };
    attributes
        .iter()
        .any(|(name, value)| !reads_as_an_attribute(name.as_str(), value.as_str()))
}

/// Whether the entry `name` = `value` reads as an additional attribute of an entity: its name
/// names an attribute at all ([`ATTRIBUTE_CATALOGUE`],
/// [`names_a_producers_own_coordinate`]), and — where the coordinate that name
/// states is one the SERVICE defines the values of ([`PublishedAttribute::values`]) — its value
/// is one of them. Under every other name that names an attribute, what is stated is the
/// producer's own text, and is read whatever it says.
fn reads_as_an_attribute(name: &str, value: &str) -> bool {
    match published_attribute(name) {
        Some(attribute) => {
            attribute.values.is_empty() || attribute.values.contains(&value)
        }
        None => names_a_producers_own_coordinate(name),
    }
}

/// Whether `attributes` states nothing under `attribute`: an attribute present with no text
/// names nothing, so it is as absent as one that was left out.
fn missing(attributes: &HashMap<String, String>, attribute: &str) -> bool {
    attributes
        .get(attribute)
        .is_none_or(|value| value.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One entity, from its key attributes alone.
    fn entity(key_attributes: &[(&str, &str)]) -> Entity {
        Entity {
            key_attributes: Some(
                key_attributes
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            ),
            attributes: None,
        }
    }

    /// One row of the table below: the case, the entity's key attributes, and the error type
    /// the rejection carries (`None` for an entity that is read).
    type Row = (&'static str, &'static [(&'static str, &'static str)], Option<&'static str>);

    /// The entries of one map of an entity, as a row below writes them.
    type Attributes = Vec<(String, String)>;

    /// RULE: an entity is read by its `Type` and the attributes that type is identified by,
    /// and the rejection names the part that could not be read — the key names first, then
    /// the type, then the attributes it is identified by.
    #[test]
    fn an_entity_is_rejected_for_the_part_that_cannot_be_read() {
        let rows: &[Row] = &[
            (
                "a service entity",
                &[("Type", "Service"), ("Name", "orders"), ("Environment", "prod")],
                None,
            ),
            (
                "a resource entity",
                &[
                    ("Type", "Resource"),
                    ("ResourceType", "AWS::EC2::Instance"),
                    ("Identifier", "i-0123456789abcdef0"),
                ],
                None,
            ),
            (
                "an AWS-managed service entity",
                &[("Type", "AWS::Service"), ("Name", "orders")],
                None,
            ),
            (
                "a type outside the catalogue",
                &[("Type", "Widget"), ("Name", "orders")],
                Some(INVALID_TYPE_VALUE),
            ),
            (
                "a type whose case does not match the catalogue",
                &[("Type", "service"), ("Name", "orders")],
                Some(INVALID_TYPE_VALUE),
            ),
            (
                "a type carrying no text",
                &[("Type", ""), ("Name", "orders")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a key name outside the five allowed, beside a complete identity",
                &[("Type", "Service"), ("Name", "orders"), ("Owner", "team-a")],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
            (
                "a key name outside the five allowed, with no identity at all",
                &[("Type", "Service"), ("Owner", "team-a")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "no type at all",
                &[("Name", "orders"), ("Environment", "prod")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a service entity with no name",
                &[("Type", "Service"), ("Environment", "prod")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a resource entity with no identifier",
                &[("Type", "Resource"), ("ResourceType", "AWS::EC2::Instance")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a resource entity whose identifier carries no text",
                &[
                    ("Type", "Resource"),
                    ("ResourceType", "AWS::EC2::Instance"),
                    ("Identifier", "  "),
                ],
                Some(MISSING_REQUIRED_FIELDS),
            ),
        ];
        for (case, key_attributes, expected) in rows {
            let rejected = rejection(Some(&entity(key_attributes)));
            let actual = rejected.as_ref().map(|info| info.error_type.as_str());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
            if let Some(error_type) = actual {
                assert!(
                    crate::ops::types::ENTITY_REJECTION_ERROR_TYPE_VALUES.contains(&error_type),
                    "case {case:?}: {error_type:?} is not a modelled rejection error type"
                );
            }
        }
        // A request that carried no entity has nothing to reject.
        assert!(
            rejection(None).is_none(),
            "case \"no entity at all\": expected no rejection"
        );
    }

    /// RULE: beside a complete identity, the identity map is held to the five names it may
    /// carry and to the ones that state the TYPE it declared.
    #[test]
    fn the_identity_map_is_held_to_the_names_it_may_carry() {
        let identity = [
            ("Type".to_string(), "Service".to_string()),
            ("Name".to_string(), "orders".to_string()),
        ];
        let with_attributes = |attributes: Vec<(String, String)>| Entity {
            key_attributes: Some(identity.iter().cloned().collect()),
            attributes: Some(attributes.into_iter().collect()),
        };
        // (case, the attributes beside the identity, the rejection)
        let rows: Vec<(&str, Attributes, Option<&str>)> = vec![
            (
                "an attribute of the telemetry guide's own table",
                vec![(
                    "AWS.ServiceNameSource".to_string(),
                    "UserConfiguration".to_string(),
                )],
                None,
            ),
            (
                "two published attributes",
                vec![
                    ("Host".to_string(), "i-0".to_string()),
                    ("PlatformType".to_string(), "AWS::EC2".to_string()),
                ],
                None,
            ),
            ("no attributes at all", Vec::new(), None),
        ];
        for (case, attributes, expected) in rows {
            let rejected = rejection(Some(&with_attributes(attributes)));
            let actual = rejected.as_ref().map(|info| info.error_type.as_str());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
        }

        // The identity map carries its own five names, and only the ones that state the type
        // it declared.
        let key_attributes = |entries: Vec<(String, String)>| Entity {
            key_attributes: Some(entries.into_iter().collect()),
            attributes: None,
        };
        for (case, entries, expected) in [
            (
                "as many key attributes as the map admits",
                vec![
                    ("Type".to_string(), "Resource".to_string()),
                    ("ResourceType".to_string(), "AWS::EC2::Instance".to_string()),
                    ("Identifier".to_string(), "i-0".to_string()),
                    ("Environment".to_string(), "prod".to_string()),
                ],
                None,
            ),
            (
                "an attribute of the OTHER map among the key attributes",
                vec![
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                    ("Host".to_string(), "i-0".to_string()),
                ],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
            (
                "a resource entity's identifier beside a service entity's name",
                vec![
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                    ("Identifier".to_string(), "i-0".to_string()),
                ],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
            (
                "a service entity's name beside a resource entity's identity",
                vec![
                    ("Type".to_string(), "Resource".to_string()),
                    ("ResourceType".to_string(), "AWS::EC2::Instance".to_string()),
                    ("Identifier".to_string(), "i-0".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                ],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
        ] {
            let rejected = rejection(Some(&key_attributes(entries)));
            let actual = rejected.as_ref().map(|info| info.error_type.as_str());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an additional attribute is read by its NAME — one the guide publishes, or a
    /// producer's own in the same namespaced form — and what it states under a name whose
    /// coordinate the producer observes of itself is the producer's own text, read whatever it
    /// says; a word that names no coordinate of anything is no attribute of an entity at all.
    ///
    /// Every published name whose value is the producer's own is given several values: one the
    /// guide documents for it, one documented for ANOTHER name, and text no guide documents at
    /// all — none of which is a reading of the entity. The namespaced form is walked over a
    /// producer's own names, and the names that are no attribute name are refused at both ends
    /// of the length their shape admits (`EntityAttributesKey`, `@length` 1..256) and one past
    /// it.
    #[test]
    fn an_additional_attribute_is_read_by_the_name_it_states() {
        let with_attributes = |attributes: Attributes| Entity {
            key_attributes: Some(
                [
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                ]
                .into_iter()
                .collect(),
            ),
            attributes: Some(attributes.into_iter().collect()),
        };
        let one = |name: &str, value: &str| -> Attributes {
            vec![(name.to_string(), value.to_string())]
        };
        let rejection_of = |attributes: Attributes| -> Option<String> {
            rejection(Some(&with_attributes(attributes))).map(|info| info.error_type)
        };
        // Values the guide documents for one name each, a value of another name's list, and
        // text nothing documents: under a name that names an attribute every one is read.
        let values = [
            "AWS::EC2",
            "Generic",
            "UserConfiguration",
            "RdsDbInstance",
            "i-0123456789abcdef0",
            "a value a producer chose",
            "0",
        ];
        let named: Vec<&str> = ATTRIBUTE_CATALOGUE
            .iter()
            // The coordinates a producer states of ITSELF, whose text is read whatever it
            // says; the ones the service defines the values of are walked by the test below.
            .filter(|attribute| attribute.values.is_empty())
            .map(|attribute| attribute.name)
            // A producer's own namespaced coordinates, which the guide's table does not carry:
            // one segment past the guide's forms, a deeper namespace, and a short one.
            .chain([
                "Producer.OwnAttribute",
                "K8s.Deployment",
                "Service.Mesh.Name",
                "a.b",
            ])
            .collect();
        for name in named {
            for value in values {
                let case = format!("{name}={value:?}, a value under an attribute name");
                let actual = rejection_of(one(name, value));
                assert_eq!(
                    actual, None,
                    "case {case:?}: expected no rejection, got {actual:?}"
                );
            }
        }
        // A bare word the guide does not publish names no coordinate of anything, so it is no
        // attribute of an entity however short or long it is and whatever it carries — and
        // neither is a namespaced name one of whose segments states nothing.
        for name in [
            "a",
            "OwnAttribute",
            "platformtype",
            &"n".repeat(256),
            &"n".repeat(257),
            ".",
            "Producer.",
            ".OwnAttribute",
            "Producer. ",
        ] {
            let case = format!("{name:?}, a name that names no attribute");
            let actual = rejection_of(one(name, "a value"));
            assert_eq!(
                actual.as_deref(),
                Some(INVALID_ATTRIBUTES),
                "case {case:?}: expected the rejection {INVALID_ATTRIBUTES:?}, got {actual:?}"
            );
        }
        // The whole map the member admits — "attributes: EntityAttributes map length 0..10" —
        // is read, and so is every count under it.
        for count in 0..=10usize {
            let filled: Attributes = ATTRIBUTE_CATALOGUE
                .iter()
                .filter(|attribute| attribute.values.is_empty())
                .take(count)
                .map(|attribute| (attribute.name.to_string(), format!("value-{count}")))
                .collect();
            let case = format!("{count} attributes, the count the map admits");
            let actual = rejection_of(filled);
            assert_eq!(
                actual, None,
                "case {case:?}: expected no rejection, got {actual:?}"
            );
        }
    }

    /// RULE: an additional attribute whose coordinate the SERVICE defines the values of is read
    /// only when it states one of them; anything else under that name states a coordinate of
    /// nothing, so the entity is rejected for its attributes.
    ///
    /// The table walks EVERY name of the catalogue that is drawn from a value set, over every
    /// value of its set (each read) and over values outside it: a value of another coordinate of
    /// the same table, the same value in another case and another form, a value the shape admits
    /// but no catalogue carries, and text a producer chose \u2014 none of which the service can read.
    #[test]
    fn an_attribute_drawn_from_a_value_set_is_read_only_inside_it() {
        let with_attribute = |name: &str, value: &str| Entity {
            key_attributes: Some(
                [
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                ]
                .into_iter()
                .collect(),
            ),
            attributes: Some(
                [(name.to_string(), value.to_string())]
                    .into_iter()
                    .collect(),
            ),
        };
        let drawn_from: Vec<&PublishedAttribute> = ATTRIBUTE_CATALOGUE
            .iter()
            .filter(|attribute| !attribute.values.is_empty())
            .collect();
        assert!(
            !drawn_from.is_empty(),
            "the catalogue carries at least one coordinate the service defines the values of"
        );
        for attribute in drawn_from {
            // Every value the coordinate is drawn from is read.
            for value in attribute.values {
                let case = format!("{}={value:?}, a value of its own set", attribute.name);
                let actual =
                    rejection(Some(&with_attribute(attribute.name, value))).map(|info| info.error_type);
                assert_eq!(
                    actual, None,
                    "case {case:?}: expected no rejection, got {actual:?}"
                );
            }
            // Nothing outside it is. The first row is a value of ANOTHER coordinate of the
            // table, the next two the same value in another case and another form, then a
            // value the shape admits that no catalogue carries, and text a producer chose.
            let inside = attribute.values.first().copied().unwrap_or_default();
            let outside: Vec<String> = ["UserConfiguration".to_string()]
                .into_iter()
                .chain([
                    inside.to_lowercase(),
                    inside.replace("::", "."),
                    "NotAPlatform".to_string(),
                    "a value a producer chose".to_string(),
                    "0".to_string(),
                ])
                .filter(|value| !attribute.values.contains(&value.as_str()))
                .collect();
            for value in outside {
                let case = format!("{}={value:?}, a value outside its set", attribute.name);
                let actual = rejection(Some(&with_attribute(attribute.name, &value)))
                    .map(|info| info.error_type);
                assert_eq!(
                    actual.as_deref(),
                    Some(INVALID_ATTRIBUTES),
                    "case {case:?}: expected the rejection {INVALID_ATTRIBUTES:?}, got {actual:?}"
                );
            }
        }
    }

    /// RULE: an entity whose two maps spend more than the budget on their keys and values
    /// together is too large to read, whatever it carries.
    ///
    /// The budget is walked from under it to past it on both maps: the identity map's own
    /// value, and the additional attributes beside a complete identity.
    #[test]
    fn an_entity_past_the_size_budget_is_too_large() {
        let service = |name: &str| -> Entity {
            Entity {
                key_attributes: Some(
                    [
                        ("Type".to_string(), "Service".to_string()),
                        ("Name".to_string(), name.to_string()),
                    ]
                    .into_iter()
                    .collect(),
                ),
                attributes: None,
            }
        };
        // "Type" + "Service" + "Name" is what every row below spends beside its own value.
        let spent = "Type".len() + "Service".len() + "Name".len();
        for (case, name_length, expected) in [
            ("a name inside the budget", MAX_ENTITY_BYTES - spent, None),
            (
                "a name one byte past the budget",
                MAX_ENTITY_BYTES - spent + 1,
                Some(ENTITY_SIZE_TOO_LARGE),
            ),
            (
                "a name as wide as the map admits",
                512,
                Some(ENTITY_SIZE_TOO_LARGE),
            ),
        ] {
            let entity = service(&"n".repeat(name_length));
            let actual = rejection(Some(&entity)).map(|info| info.error_type);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
        }
        // The additional attributes are spent out of the same budget as the identity.
        let mut wide = service("orders");
        wide.attributes = Some(
            [("Host".to_string(), "h".repeat(512))]
                .into_iter()
                .collect(),
        );
        let actual = rejection(Some(&wide)).map(|info| info.error_type);
        assert_eq!(
            actual.as_deref(),
            Some(ENTITY_SIZE_TOO_LARGE),
            "case \"an attribute as wide as the map admits\": expected the rejection \
             {ENTITY_SIZE_TOO_LARGE:?}, got {actual:?}"
        );
    }
}
