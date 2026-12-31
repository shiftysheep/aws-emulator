// SPDX-License-Identifier: CC0-1.0

//! The rules a KEY of one of this service's attribute maps has to satisfy, applied.
//!
//! The framework's validating walk captures a map's key as a PATH SEGMENT rather than as a
//! constrained leaf of its own (`vendor/smithy-macros`: "Map *keys* are not captured"), so no
//! constraint a key shape declares reaches a request before a handler runs: a map whose key
//! the model does not admit arrives at the handler, where a rule about which ENTRIES the map
//! holds would otherwise answer a malformed key with a requirement about a different problem.
//!
//! Two rules are applied here, in the order the service answers them, and both run BEFORE any
//! rule about which entries a map has to carry — so a request is answered with the requirement
//! it actually broke:
//!
//! 1. the GRAMMAR the key shape declares, which says how an attribute name is SPELLED: a key
//!    the expression does not admit is refused with the modelled `ValidationException`, stated
//!    at the MAP MEMBER with the whole constraint set the key shape declares
//!    ([`::service_common::validation_message::map_key_requirements_clause`], the tree's one
//!    spelling of that clause) and with nothing of the key itself;
//! 2. then, for a map a read takes as the ENTITY TO REPORT ON, whether each name IS one of the
//!    attributes of the entity model: a well-spelled name that names no attribute addresses no
//!    entity, and is refused with the sentence naming that attribute ([`AttributeNames`] states
//!    which maps those are, and why the maps that record or filter by attributes are not among
//!    them).
//!
//! Every attribute map of this service's input surface keys on one shape, so one grammar
//! serves them all; the maps themselves are enumerated here, by the wire path each is reported
//! at, so an operation that takes several of them states one counted refusal over all of them.

use std::collections::HashMap;

use super::*;

/// The grammar an attribute-map key has to satisfy: the `@pattern` the key shape of every
/// `Attributes` map declares (`smithy_query(query="shape", shape="Attributes")`:
/// `key -> KeyAttributeName`, and `smithy_query(query="shape", shape="KeyAttributeName")`:
/// `@pattern ^[a-zA-Z]{1,50}$`).
///
/// Spelled here because the runtime schema a member carries holds a collection's ELEMENT
/// constraints and not its key's, so there is nothing to read the expression off at the
/// boundary; the expression itself is the model's, and the VALUE it is applied to is the
/// caller's key.
pub const KEY_ATTRIBUTE_NAME_PATTERN: &str = "^[a-zA-Z]{1,50}$";

/// The attribute names a map a read takes as the ENTITY TO REPORT ON may carry: the fields
/// its member doc enumerates (`smithy_query(query="doc", shape="GetServiceInput",
/// member="KeyAttributes")`: "It can include the following fields" — `Type`, `ResourceType`,
/// `Name`, `Identifier`, `Environment`), plus the account such a map states its entity's
/// account in, which the one entity map whose doc lists it names
/// (`smithy_query(query="doc", shape="ListEntityEventsInput", member="Entity")`:
/// `AwsAccountId`).
///
/// A name is an IDENTIFIER of the entity model rather than a label of the caller's choosing,
/// so a map addressing an entity by a name outside this set addresses no entity whatever its
/// values are, and is refused ([`UNKNOWN_IDENTIFIER_PREFIX`]) — which is a different rule from
/// the grammar above: a name may be spelled the way the key shape requires and still name no
/// attribute at all.
const DOCUMENTED_ATTRIBUTE_NAMES: [&str; 6] = [
    TYPE_ATTRIBUTE,
    RESOURCE_TYPE_ATTRIBUTE,
    NAME_ATTRIBUTE,
    IDENTIFIER_ATTRIBUTE,
    ENVIRONMENT_ATTRIBUTE,
    ACCOUNT_ID_ATTRIBUTE,
];

/// Whether a map's keys have to NAME attributes of the entity model.
///
/// The same shape serves two jobs in this service's input surface, and the rule follows the
/// job rather than the shape — the distinction [`entity_identity_refusal`] already draws:
///
/// * a map a read takes as the ENTITY TO REPORT ON addresses one object of the entity model,
///   so each of its names has to be one of that model's attributes;
/// * a map that RECORDS or FILTERS BY attributes — the entity an objective relates to, the
///   further attributes a metric source carries — is matched against what is stored rather
///   than resolved to an object, and its member docs drop the field list, so any name the key
///   shape's grammar admits is one of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttributeNames {
    /// The names have to be attributes of the entity model.
    Documented,
    /// Any well-spelled name is the caller's own.
    FreeForm,
}

/// The member an `Attributes` map a `DependencyConfig` carries is reported at
/// (`smithy_query(query="shape", shape="DependencyConfig")`: `DependencyKeyAttributes`), in
/// the lowerCamel casing this service's `ValidationException` envelope states a member with.
const DEPENDENCY_KEY_ATTRIBUTES_MEMBER: &str = "dependencyKeyAttributes";

/// [`DEPENDENCY_KEY_ATTRIBUTES_MEMBER`], for the map identifying a `MetricSource`.
const METRIC_SOURCE_KEY_ATTRIBUTES_MEMBER: &str = "metricSourceKeyAttributes";

/// [`DEPENDENCY_KEY_ATTRIBUTES_MEMBER`], for the further attributes a `MetricSource` carries
/// beside the ones identifying it.
const METRIC_SOURCE_ATTRIBUTES_MEMBER: &str = "metricSourceAttributes";

/// [`DEPENDENCY_KEY_ATTRIBUTES_MEMBER`], for the structure a `DependencyConfig` is carried in.
const DEPENDENCY_CONFIG_MEMBER: &str = "dependencyConfig";

/// [`DEPENDENCY_KEY_ATTRIBUTES_MEMBER`], for the structure a `MetricSource` is carried in.
const METRIC_SOURCE_MEMBER: &str = "metricSource";

/// [`DEPENDENCY_KEY_ATTRIBUTES_MEMBER`], for the metric config a period-based SLI config
/// carries.
const SLI_METRIC_CONFIG_MEMBER: &str = "sliMetricConfig";

/// [`DEPENDENCY_KEY_ATTRIBUTES_MEMBER`], for the metric config a request-based SLI config
/// carries.
const REQUEST_BASED_SLI_METRIC_CONFIG_MEMBER: &str = "requestBasedSliMetricConfig";

/// One attribute map of a request, by the wire path a refusal states it at.
struct AddressedMap<'request> {
    /// The dotted wire path of the member the map arrived in.
    member_path: String,
    /// The map itself.
    attributes: &'request HashMap<String, String>,
    /// Which names its keys may carry.
    names: AttributeNames,
}

/// The refusal the ENTITY map at `member_path` earns, or `None` when every key of it is one
/// the model admits.
///
/// The ONE entry point for an operation taking a single entity map; an operation taking
/// several states them together ([`attribute_key_refusal_over`]), because AWS counts every
/// violation of one request in one envelope.
pub fn attribute_key_refusal(
    member_path: &str,
    attributes: &HashMap<String, String>,
) -> Option<String> {
    attribute_key_refusal_over(&[AddressedMap {
        member_path: member_path.to_string(),
        attributes,
        names: AttributeNames::Documented,
    }])
}

/// The refusal the attribute maps `maps` earn together, or `None` when every key of every one
/// of them is admitted.
///
/// Two rules, in the order the service answers them:
///
/// 1. the GRAMMAR the key shape declares, stated as a constraint violation at the map member
///    — one clause per offending MAP, never per offending key: the clause names the member and
///    the constraint set a key of it has to satisfy, so two keys of one map that break the
///    grammar are one validation error about one member, exactly as two elements of one
///    collection are;
/// 2. then, for a map whose names the API enumerates, whether each name IS one of them, stated
///    as the sentence about that name ([`UNKNOWN_IDENTIFIER_PREFIX`]).
///
/// The grammar comes first because a name it rejects is not a name at all: reporting it as an
/// unknown identifier would echo a malformed value back and state the wrong requirement.
fn attribute_key_refusal_over(maps: &[AddressedMap<'_>]) -> Option<String> {
    let mut clauses: Vec<String> = Vec::new();
    for map in maps {
        if map.attributes.keys().all(|key| admits_key(key)) {
            continue;
        }
        let clause = key_grammar_clause(&map.member_path);
        if !clauses.contains(&clause) {
            clauses.push(clause);
        }
    }
    if !clauses.is_empty() {
        return Some(validation_envelope(&clauses));
    }
    maps.iter()
        .filter(|map| map.names == AttributeNames::Documented)
        .find_map(|map| unknown_identifier(map.attributes))
        .map(|name| format!("{UNKNOWN_IDENTIFIER_PREFIX}{name}{UNKNOWN_IDENTIFIER_SUFFIX}"))
}

/// What the sentence about a name outside the documented set opens with, and what closes it:
/// the whole message is that sentence, naming the attribute the request sent and nothing else —
/// no envelope, no member path and no count, because the fault is the NAME rather than a
/// constraint on a member's value.
///
/// The wording is the one the recorded refusal of such a request carries: a read whose
/// attribute map carries a well-spelled name the entity model does not publish is answered with
/// this sentence about that name, and not with the constraint clause a name the GRAMMAR rejects
/// earns. Only the sentence is from the recording; the name in it comes from the request.
const UNKNOWN_IDENTIFIER_PREFIX: &str = "Attribute ";

/// The close of [`UNKNOWN_IDENTIFIER_PREFIX`]'s sentence.
const UNKNOWN_IDENTIFIER_SUFFIX: &str = " is not a valid identifier";

/// The name of the first entry of `attributes` that is no documented attribute, or `None` when
/// every one of them is.
///
/// "First" is by the total order on the NAMES themselves: a request's own entry order is not a
/// property of a map — the wire carries a JSON object and the built input is a hash map — so a
/// map breaking the rule twice is answered about the same attribute on every call rather than
/// about whichever entry a traversal happened to reach first.
fn unknown_identifier(attributes: &HashMap<String, String>) -> Option<&str> {
    attributes
        .keys()
        .map(String::as_str)
        .filter(|name| !DOCUMENTED_ATTRIBUTE_NAMES.contains(name))
        .min()
}

/// Whether `key` is a key the model's grammar admits.
///
/// Evaluated by the shared reading of a modelled expression
/// ([`::service_common::unapplied_patterns::modelled_pattern_admits`]) — the same engine the
/// framework's boundary holds every other `@pattern` of this service's input to — so a key and
/// a value of one map are held to their shapes' expressions by one evaluation rather than by a
/// character grammar re-derived here.
fn admits_key(key: &str) -> bool {
    ::service_common::unapplied_patterns::modelled_pattern_admits(KEY_ATTRIBUTE_NAME_PATTERN, key)
}

/// The clause stated at `member_path` for a key the grammar does not admit: the key shape's
/// whole declared constraint set, nested inside the tree's one `Map keys must satisfy
/// constraint: [ … ]` rendering, and no value at all — the same half every other refusal of
/// this service drops ([`constraint_clause`]).
///
/// The set is the ONE constraint the key shape declares, so the list carries exactly that
/// expression, rendered the way this service renders every other one ([`unanchored`]): the
/// requirement stated is the expression a key must satisfy, not the anchoring the model uses
/// to make the match total.
fn key_grammar_clause(member_path: &str) -> String {
    let requirement = ::service_common::validation_message::requirement(
        ::smithy_server_runtime::ViolationKind::Pattern(
            unanchored(KEY_ATTRIBUTE_NAME_PATTERN).to_string(),
        ),
    );
    ::service_common::validation_message::map_key_requirements_clause(
        member_path,
        None,
        std::slice::from_ref(&requirement),
    )
}

/// The refusal the attribute maps an SLO WRITE carries earn, or `None` when every key of every
/// one of them is admitted.
///
/// A create and an update take the same two mutually exclusive indicator configs, each nesting
/// the same metric config, so the maps are enumerated once here and both writers state the
/// same refusal for the same request.
pub fn sli_config_attribute_key_refusal(
    sli_config: Option<&ServiceLevelIndicatorConfig>,
    request_based_sli_config: Option<&RequestBasedServiceLevelIndicatorConfig>,
) -> Option<String> {
    let mut maps: Vec<AddressedMap<'_>> = Vec::new();
    if let Some(config) = sli_config {
        let metric = &config.sli_metric_config;
        let prefix = format!("{SLI_CONFIG_MEMBER_PATH}.{SLI_METRIC_CONFIG_MEMBER}");
        maps.extend(metric_maps(
            &prefix,
            metric.key_attributes.as_ref(),
            metric.dependency_config.as_ref(),
            metric.metric_source.as_ref(),
        ));
    }
    if let Some(config) = request_based_sli_config {
        let metric = &config.request_based_sli_metric_config;
        let prefix = format!(
            "{REQUEST_BASED_SLI_CONFIG_MEMBER_PATH}.{REQUEST_BASED_SLI_METRIC_CONFIG_MEMBER}"
        );
        maps.extend(metric_maps(
            &prefix,
            metric.key_attributes.as_ref(),
            metric.dependency_config.as_ref(),
            metric.metric_source.as_ref(),
        ));
    }
    attribute_key_refusal_over(&maps)
}

/// The refusal the attribute maps an SLO LISTING's filters carry earn, or `None` when every
/// key of every one of them is admitted.
///
/// The filters are members of the operation's own input, so their paths carry no config prefix
/// — the same maps the writers nest, named where this request names them.
pub fn slo_filter_attribute_key_refusal(
    key_attributes: Option<&HashMap<String, String>>,
    dependency_config: Option<&DependencyConfig>,
    metric_source: Option<&MetricSource>,
) -> Option<String> {
    attribute_key_refusal_over(&metric_maps(
        "",
        key_attributes,
        dependency_config,
        metric_source,
    ))
}

/// Every attribute map a metric config or a filter set carries, by the wire path each is
/// reported at: the config's own key attributes, the dependency it names and the metric source
/// it names.
///
/// `prefix` is the path of the structure carrying them, empty for members of an operation's own
/// input, so one enumeration serves a map nested in a config and the same map taken as a
/// filter. Every map here RECORDS or FILTERS BY attributes rather than addressing an object to
/// report on, so each is held to the key shape's grammar alone ([`AttributeNames::FreeForm`]).
fn metric_maps<'request>(
    prefix: &str,
    key_attributes: Option<&'request HashMap<String, String>>,
    dependency_config: Option<&'request DependencyConfig>,
    metric_source: Option<&'request MetricSource>,
) -> Vec<AddressedMap<'request>> {
    let mut maps: Vec<AddressedMap<'request>> = Vec::new();
    if let Some(attributes) = key_attributes {
        maps.push(AddressedMap {
            member_path: nested_path(prefix, KEY_ATTRIBUTES_MEMBER_PATH),
            attributes,
            names: AttributeNames::FreeForm,
        });
    }
    if let Some(dependency) = dependency_config {
        let path = nested_path(prefix, DEPENDENCY_CONFIG_MEMBER);
        maps.push(AddressedMap {
            member_path: nested_path(&path, DEPENDENCY_KEY_ATTRIBUTES_MEMBER),
            attributes: &dependency.dependency_key_attributes,
            names: AttributeNames::FreeForm,
        });
    }
    if let Some(source) = metric_source {
        let path = nested_path(prefix, METRIC_SOURCE_MEMBER);
        maps.push(AddressedMap {
            member_path: nested_path(&path, METRIC_SOURCE_KEY_ATTRIBUTES_MEMBER),
            attributes: &source.metric_source_key_attributes,
            names: AttributeNames::FreeForm,
        });
        if let Some(attributes) = source.metric_source_attributes.as_ref() {
            maps.push(AddressedMap {
                member_path: nested_path(&path, METRIC_SOURCE_ATTRIBUTES_MEMBER),
                attributes,
                names: AttributeNames::FreeForm,
            });
        }
    }
    maps
}

/// The wire path of `member` inside the structure at `prefix`: the dotted path the validating
/// walk spells a nested member with, and the member alone when `prefix` names no structure.
fn nested_path(prefix: &str, member: &str) -> String {
    if prefix.is_empty() {
        return member.to_string();
    }
    format!("{prefix}.{member}")
}
