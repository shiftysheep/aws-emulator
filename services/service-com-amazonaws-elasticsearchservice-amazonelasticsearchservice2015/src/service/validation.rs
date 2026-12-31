// SPDX-License-Identifier: CC0-1.0

//! How this service STATES the boundary refusal of a request whose input breaks a
//! constraint the model declares.
//!
//! [`crate::service`] owns the seams — the per-operation wrapper that has the REQUEST, and
//! `Service::override_refusal` for a refusal that reaches the centralized walk anyway — and
//! this module owns the wording, so the two paths cannot word one constraint differently.
//! WHAT is enforced is always the model's: every violation comes from the framework's own
//! walk, which reads the `@length`, `@range`, `@pattern`, `@enum` and `@uniqueItems` traits
//! codegen captured off this service's model. The envelope, the member paths and every
//! requirement sentence are the fleet's one home for them
//! ([`::service_common::validation_message`]), so a clause this service states cannot drift
//! from another service's for the same constraint.
//!
//! Three things about such a report are this API's own:
//!
//! * a violation on an ELEMENT of a collection member is stated against the COLLECTION
//!   MEMBER — no element position and no `member` step in the path — with the ELEMENT
//!   SHAPE'S WHOLE constraint set nested inside `Member must satisfy constraint: [ … ]`,
//!   and the collection itself quoted as the value. The set is the element shape's, not
//!   just the constraint that happened to fail: the clause tells a caller what every
//!   element of that member has to satisfy, so one request that breaks two of an element's
//!   constraints is ONE validation error about one member rather than one error per
//!   constraint at an indexed path. It is read off the MODEL — the input schemas
//!   [`input_schemas`] hands over — because the refusal carries only the constraints that
//!   FAILED. A violation on the collection member ITSELF (its own `@length`, its
//!   `@uniqueItems`) is not nested, and neither is one on a member INSIDE a structure
//!   element, which keeps its own full path;
//! * the value such a clause quotes, which is the collection the REQUEST carried at that
//!   member — read from the request by the fleet's own collecting walk
//!   (`::service_common::validation::refusing_violations_with_rendered_collections_over`,
//!   reached through the per-operation seam) and never rebuilt from the violations, which
//!   carry only the elements that offended. That walk COMPOSES a collection out of the
//!   positions it reached — a list from its elements, a structure from the members
//!   [`PRINTED_STRUCTURES`] states, an instant as [`PRINTED_INSTANTS`] renders one — so a
//!   list of structures is quoted exactly as a list of strings is. A collection it offers no
//!   rendering for (one past [`RENDERED_POSITIONS`], one holding a `@sensitive` value, a map)
//!   leaves the framework's own echo in place rather than a value the caller never sent, and
//!   so does a refusal reaching the request-less seam;
//! * the value the clause of a COLLECTION MEMBER'S OWN `@length` quotes, which is that
//!   collection too. The framework checks a `@length` ON the member, before it descends
//!   into the elements, so the only rendering it has for the rejected value is the SIZE it
//!   counted — a list as `<n> items`, a map as `<n> entries` — a cardinality no caller
//!   sent, which the fleet's default clause therefore drops
//!   (`Value at '<member>' failed to satisfy constraint: …`). This API states the
//!   collection itself there, whatever its elements are, so the clause identifies the input
//!   it rejected ([`quoting_collections`]);
//! * a `@pattern` requirement quotes the expression the service PUBLISHES for the member's
//!   shape ([`crate::state::quoted_pattern`], the one home for that choice, which the
//!   handler-stated clauses reach too);
//! * the two parts of a clause this API publishes for a SHAPE rather than deriving from the
//!   model ([`published_clauses`]): the shape whose clause about a value past its length
//!   ceiling states no value, and the requirement set stated at a collection member the input
//!   shapes name only under the structure that holds it.
//!
//! Two things about the message as a WHOLE are this API's too:
//!
//! * the ORDER its clauses are stated in, which is by the member each names
//!   ([`as_this_api_states_them`]) rather than the order the validating walk reached them in;
//! * whether its clauses state the submitted values AT ALL, which is one answer for the whole
//!   report ([`reports_no_value`]) rather than one per clause.
//!
//! Everything else keeps the framework's own clause, verbatim.
//!
//! ONE refusal of this surface is not a wording of the modelled constraints at all: a
//! `CognitoOptions$RoleArn` that is not a well-formed IAM role ARN is refused for NOT BEING
//! ONE ([`invalid_role_arn`], over the rule `crate::state::role_arn_refusal` states once for
//! the handlers as well). That form rule holds for a value of any length, and the member's
//! `@length` lower bound is a bound a value of the wrong form usually trips too, so the
//! report is decided here — where the value the request carried is in hand — rather than
//! being left to the length clause the boundary walk found.

mod published_clauses;

use std::collections::{BTreeSet, HashMap};

use ::aws_smithy_schema::Schema;
use ::service_common::validation::{
    list_of_element, InstantRendering, PrintedStructures, SubmittedEcho,
};
use ::service_common::validation_message::{
    quoting_an_empty_submitted_collection, quoting_the_submitted_collection, submitted_collection,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// How this service prints a STRUCTURE inside the value a clause quotes: the shape's name
/// over EVERY member the shape declares, in declaration order, with one the request left
/// unset stated as the fleet's unset marker.
///
/// The form the validation layer in front of this service prints a modelled structure in,
/// which this crate already states for the one structure a HANDLER quotes
/// ([`crate::state::log_publishing_options_refusal`] renders a `LogPublishingOption` that
/// way); stating it here too is what keeps a structure inside a collection a clause quotes
/// reading like that one, whichever layer worded the clause.
pub(super) const PRINTED_STRUCTURES: PrintedStructures = PrintedStructures::MembersDeclared;

/// How this service renders an INSTANT inside the value a clause quotes: the printed date
/// ([`::service_common::validation::printed_instant`]).
///
/// The same layer choice as [`PRINTED_STRUCTURES`], for the other rendering a structure's
/// members need: the layer that prints every declared member of a structure is the one that
/// prints a date-valued member as a printed date rather than in the model's wire form, and a
/// clause quoting a collection of structures quotes their instant members too.
pub(super) const PRINTED_INSTANTS: InstantRendering = ::service_common::validation::printed_instant;

/// The member POSITIONS the collecting walk may visit while composing the collections a
/// clause of this service quotes.
///
/// A collection renders only when every one of its children was walked, so the ceiling is
/// read off the MODEL: the largest collection of STRUCTURES this model declares admits 100
/// elements (`AutoTuneOptionsInput$MaintenanceSchedules`,
/// `smithy_query(query="shape",shape="AutoTuneMaintenanceScheduleList")`), a request refused
/// by that bound carries at least one more, and one element of that shape occupies six
/// positions — its own, the three members it declares, and the two of the `Duration` one of
/// them carries. 1024 covers that collection with room for the rest of the request, and is a
/// model constant rather than a request-sized one: a caller sending more than it covers gets
/// the framework's own count summary back, which is the fail-safe direction.
pub(super) const RENDERED_POSITIONS: usize = 1024;

/// The members of `violations` whose clauses state NO submitted value: the ones the request
/// broke SEVERAL constraints of.
///
/// This front door echoes the value a member submitted while it has ONE thing to say about
/// that member, and states the member and its requirements alone once it has several: what
/// distinguishes the clauses of such a report is the requirement each names, and the value
/// is the same in all of them. Which members those are is read here, and whether a REPORT
/// states any value at all is decided over them ([`reports_no_value`]).
///
/// A violation on a collection's ELEMENT is not counted: however many constraints the
/// elements of one collection break, this API states them as ONE clause at the collection
/// member over the element shape's whole set, so there is no repeated value half to drop —
/// and the one clause quotes the collection the request carried.
fn members_stated_without_their_value(violations: &[Violation]) -> BTreeSet<String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut several: BTreeSet<String> = BTreeSet::new();
    for violation in violations
        .iter()
        .filter(|violation| list_of_element(&violation.path).is_none())
    {
        if !seen.insert(violation.path.as_str()) {
            several.insert(violation.path.clone());
        }
    }
    several
}

/// This service's wording for the violations the framework's walk found, or `None` when
/// there is nothing to word.
///
/// `lists` is every collection the REQUEST carried, keyed by the member path the walk
/// reports that collection at and already rendered
/// (`::service_common::validation::refusing_violations_with_rendered_collections_over`) — the
/// value a clause stated at a collection member needs and no violation carries. It is read
/// only for a violation that states a COLLECTION ([`needs_the_submitted_collection`]), so a
/// refusal that has none drops it, and the request-less seam passes none at all.
///
/// Taken by VALUE rather than behind a closure: the collections are already composed by the
/// walk that found the violations, so there is nothing left to defer, and a generic
/// parameter here would be one copy of this body per operation of this service in an
/// emulator that links every operation of every service at once.
pub(super) fn refusal(
    violations: &[Violation],
    lists: HashMap<String, String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    if let Some(stated) = invalid_role_arn(violations) {
        return Some(stated);
    }
    let lists = if violations.iter().any(needs_the_submitted_collection) {
        lists
    } else {
        HashMap::new()
    };
    let stated = quoting_collections(violations, &lists);
    let states_no_value = reports_no_value(&stated);
    ::service_common::validation_message::aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &as_this_api_states_them(&stated),
        &input_schemas(),
        crate::state::quoted_pattern,
        |collection| {
            (!states_no_value)
                .then(|| lists.get(collection).cloned())
                .flatten()
        },
        |violation| states_no_value && violation.value.is_some(),
        published_clauses::stated_element_set,
    )
}

/// The refusal this API gives a Cognito role ARN that is not a well-formed IAM role ARN,
/// when the boundary walk ALSO found that value outside the `@length` its shape declares —
/// or `None` when no violation of this refusal names such a value.
///
/// The FORM rule is the service's own ([`crate::state::role_arn_refusal`], where the surface
/// states it once for the handlers that store Cognito options too), and it is decided before
/// the modelled constraints are worded because that is the reason the service gives: a value
/// that is not a role ARN is refused for not being one, whatever its length, and the member's
/// `@length` lower bound is a bound a value of the wrong FORM frequently trips as well.
/// Wording the length clause instead would tell a caller to pad a value that cannot be made
/// into a role ARN by padding.
///
/// It is stated over the value the REQUEST carried — the violation's own echo, restored to
/// the caller's bytes by the collecting walk `crate::service::stated_refusal` runs — so the
/// sentence names the ARN as supplied. The whole report is this one sentence: it is the
/// reason the request was refused, not one clause among the modelled ones.
fn invalid_role_arn(violations: &[Violation]) -> Option<Refused> {
    let path = crate::state::cognito_role_arn_path();
    let message = violations
        .iter()
        .filter(|violation| violation.path == path && !violation.sensitive)
        .find_map(|violation| crate::state::role_arn_refusal(violation.value.as_deref()?))?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message,
    })
}

/// The error code this API answers a constraint refusal with on its JSON protocol, and the
/// code the framework's own default picks there — named here so a message this module
/// chooses always travels with its matching code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Whether the REPORT states no submitted value in any of its clauses.
///
/// This front door quotes the values a request submitted while it can quote EVERY one of
/// them, and names the members and their requirements alone once it cannot quote one: the
/// value half is a property of the report rather than of the clause it would sit in. Two
/// things make a value unquotable, and either one decides the whole report:
///
/// * a member the request broke SEVERAL constraints of
///   ([`members_stated_without_their_value`]) — what distinguishes those clauses is the
///   requirement each names, and the value is the same in all of them;
/// * a value past the ceiling of a shape whose published form states none
///   ([`published_clauses::withholds_the_value_past_the_ceiling`]).
///
/// A clause about a member that was not there AT ALL keeps its own half: `Value null at
/// '<member>' …` is about the request's SHAPE rather than about a value it carried, so there
/// is no value in it to drop — which is what the `value.is_some()` half of the predicate
/// above states.
fn reports_no_value(violations: &[Violation]) -> bool {
    let several = members_stated_without_their_value(violations);
    violations.iter().any(|violation| {
        several.contains(&violation.path)
            || published_clauses::withholds_the_value_past_the_ceiling(violation)
    })
}

/// `violations` as this API STATES them: ordered by the member each clause names, with every
/// enumerated value set they report listed in the order this front door states one.
///
/// The value SET order is the order a hash table over the admitted values is walked
/// ([`::service_common::validation_message::in_hashed_enum_order`], the fleet's one home for
/// it), which is the order a recorded refusal of this surface lists a set in — the model
/// declares `EngineType` `[OpenSearch, Elasticsearch]`
/// (`smithy_query(query="shape",shape="EngineType")`) and codegen hands the walk the values
/// sorted, so neither of those orders is what a clause states. MEMBERSHIP is untouched, and
/// so is every other part of each violation: only the order inside the bracketed set changes.
///
/// The ORDER is the member path's ([`::service_common::validation_message::in_member_path_order`],
/// the fleet's one home for it), not the order the validating walk reached the violations in —
/// which is the input shape's member declaration order, a fact about the model rather than
/// about the request. It is STABLE and over the path alone, so two requirements of ONE member
/// keep the order the walk collected them in and only the members move; a constraint one of a
/// collection's elements broke sorts under the element's path, which carries the collection
/// member's own as its prefix, so it sorts where the member it is stated at does.
fn as_this_api_states_them(violations: &[Violation]) -> Refusal {
    Refusal::Invalid(
        ::service_common::validation_message::in_member_path_order(violations)
            .into_iter()
            .map(::service_common::validation_message::in_hashed_enum_order)
            .collect::<Vec<Violation>>(),
    )
}

/// Whether wording `violation` needs the collection the REQUEST carried: a constraint one
/// of a collection's ELEMENTS broke, which AWS states at the collection member, or a
/// collection member's OWN `@length`, whose clause quotes that collection too.
fn needs_the_submitted_collection(violation: &Violation) -> bool {
    list_of_element(&violation.path).is_some() || submitted_collection(violation).is_some()
}

/// `violations` with every clause about a COLLECTION member quoting the collection the
/// request carried, where the framework's walk stored its own summary of that collection's
/// SIZE in place of a value.
///
/// A `@length` on a list or a map is checked ON the member, before the walk descends into
/// its elements, so the only rendering the framework has for the rejected value is `<n>
/// items` / `<n> entries` — a cardinality, not a value any caller sent. AWS states the
/// collection itself there, and that is one rule about every collection member of every
/// operation rather than one about a named member, so it is applied here, over the
/// violations, rather than in any handler:
///
/// * `lists` are the renderings the collecting walk composed for the request's collections,
///   keyed by the member path the validating walk reports each at
///   (`::service_common::validation::refusing_violations_with_rendered_collections_over`,
///   whose walk owns every bound on what one clause may quote). A collection that walk could
///   not render in full contributes no entry, so the framework's summary stands, which is the
///   fail-safe direction;
/// * EMPTY is the one collection the summary alone determines — `0 items` is `[]` and
///   `0 entries` is `{}` — so it is stated with no request at all
///   ([`quoting_an_empty_submitted_collection`]), which is what lets a refusal reaching the
///   request-less seam state it too. It is the one collection a bound of this model can
///   reject without the request being read back: most of the collection `@length`s it
///   declares are a minimum of one
///   (`smithy_query(query="shape",shape="Filter,DescribePackagesFilter,ValueStringList")`),
///   which nothing but an empty collection breaks, while the one MAXIMUM it declares
///   (`AutoTuneOptionsInput$MaintenanceSchedules`, 100) is broken by a collection the walk
///   above renders.
///
/// Both restorings are the fleet's own, called rather than restated, so a clause this
/// service states cannot drift from another service's for the same constraint. Nothing else
/// about a clause is touched: a violation whose stored value is already the caller's own
/// bytes is returned exactly as the walk recorded it.
fn quoting_collections(violations: &[Violation], lists: &HashMap<String, String>) -> Vec<Violation> {
    violations
        .iter()
        .cloned()
        .map(|violation| {
            let quoted = match lists.get(&violation.path) {
                Some(rendered) => quoting_the_submitted_collection(
                    violation,
                    SubmittedEcho::Rendered(rendered.clone()),
                ),
                None => violation,
            };
            quoting_an_empty_submitted_collection(quoted)
        })
        .collect()
}

/// Every INPUT shape of this service, as the generated schema statics.
///
/// All of them, not the ones one report happened to cite: an element constraint is a
/// property of an input shape, so leaving an operation out would silently word its
/// collection clauses with less than the model declares. Regenerate with
/// `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`, which names exactly these statics; an input
/// shape missing from this list is not a wrong clause, only a clause that states the
/// constraints that failed rather than the element shape's whole set.
fn input_schemas() -> Vec<&'static Schema> {
    use crate::ops::types as t;
    vec![
        t::ACCEPT_INBOUND_CROSS_CLUSTER_SEARCH_CONNECTION_INPUT_SCHEMA,
        t::ADD_TAGS_INPUT_SCHEMA,
        t::ASSOCIATE_PACKAGE_INPUT_SCHEMA,
        t::AUTHORIZE_VPC_ENDPOINT_ACCESS_INPUT_SCHEMA,
        t::CANCEL_DOMAIN_CONFIG_CHANGE_INPUT_SCHEMA,
        t::CANCEL_ELASTICSEARCH_SERVICE_SOFTWARE_UPDATE_INPUT_SCHEMA,
        t::CREATE_ELASTICSEARCH_DOMAIN_INPUT_SCHEMA,
        t::CREATE_OUTBOUND_CROSS_CLUSTER_SEARCH_CONNECTION_INPUT_SCHEMA,
        t::CREATE_PACKAGE_INPUT_SCHEMA,
        t::CREATE_VPC_ENDPOINT_INPUT_SCHEMA,
        t::DELETE_ELASTICSEARCH_DOMAIN_INPUT_SCHEMA,
        t::DELETE_INBOUND_CROSS_CLUSTER_SEARCH_CONNECTION_INPUT_SCHEMA,
        t::DELETE_OUTBOUND_CROSS_CLUSTER_SEARCH_CONNECTION_INPUT_SCHEMA,
        t::DELETE_PACKAGE_INPUT_SCHEMA,
        t::DELETE_VPC_ENDPOINT_INPUT_SCHEMA,
        t::DESCRIBE_DOMAIN_AUTO_TUNES_INPUT_SCHEMA,
        t::DESCRIBE_DOMAIN_CHANGE_PROGRESS_INPUT_SCHEMA,
        t::DESCRIBE_ELASTICSEARCH_DOMAINS_INPUT_SCHEMA,
        t::DESCRIBE_ELASTICSEARCH_DOMAIN_CONFIG_INPUT_SCHEMA,
        t::DESCRIBE_ELASTICSEARCH_DOMAIN_INPUT_SCHEMA,
        t::DESCRIBE_ELASTICSEARCH_INSTANCE_TYPE_LIMITS_INPUT_SCHEMA,
        t::DESCRIBE_INBOUND_CROSS_CLUSTER_SEARCH_CONNECTIONS_INPUT_SCHEMA,
        t::DESCRIBE_OUTBOUND_CROSS_CLUSTER_SEARCH_CONNECTIONS_INPUT_SCHEMA,
        t::DESCRIBE_PACKAGES_INPUT_SCHEMA,
        t::DESCRIBE_RESERVED_ELASTICSEARCH_INSTANCES_INPUT_SCHEMA,
        t::DESCRIBE_RESERVED_ELASTICSEARCH_INSTANCE_OFFERINGS_INPUT_SCHEMA,
        t::DESCRIBE_VPC_ENDPOINTS_INPUT_SCHEMA,
        t::DISSOCIATE_PACKAGE_INPUT_SCHEMA,
        t::GET_COMPATIBLE_ELASTICSEARCH_VERSIONS_INPUT_SCHEMA,
        t::GET_PACKAGE_VERSION_HISTORY_INPUT_SCHEMA,
        t::GET_UPGRADE_HISTORY_INPUT_SCHEMA,
        t::GET_UPGRADE_STATUS_INPUT_SCHEMA,
        t::LIST_DOMAINS_FOR_PACKAGE_INPUT_SCHEMA,
        t::LIST_DOMAIN_NAMES_INPUT_SCHEMA,
        t::LIST_ELASTICSEARCH_INSTANCE_TYPES_INPUT_SCHEMA,
        t::LIST_ELASTICSEARCH_VERSIONS_INPUT_SCHEMA,
        t::LIST_PACKAGES_FOR_DOMAIN_INPUT_SCHEMA,
        t::LIST_TAGS_INPUT_SCHEMA,
        t::LIST_VPC_ENDPOINTS_FOR_DOMAIN_INPUT_SCHEMA,
        t::LIST_VPC_ENDPOINTS_INPUT_SCHEMA,
        t::LIST_VPC_ENDPOINT_ACCESS_INPUT_SCHEMA,
        t::PURCHASE_RESERVED_ELASTICSEARCH_INSTANCE_OFFERING_INPUT_SCHEMA,
        t::REJECT_INBOUND_CROSS_CLUSTER_SEARCH_CONNECTION_INPUT_SCHEMA,
        t::REMOVE_TAGS_INPUT_SCHEMA,
        t::REVOKE_VPC_ENDPOINT_ACCESS_INPUT_SCHEMA,
        t::START_ELASTICSEARCH_SERVICE_SOFTWARE_UPDATE_INPUT_SCHEMA,
        t::UPDATE_ELASTICSEARCH_DOMAIN_CONFIG_INPUT_SCHEMA,
        t::UPDATE_PACKAGE_INPUT_SCHEMA,
        t::UPDATE_VPC_ENDPOINT_INPUT_SCHEMA,
        t::UPGRADE_ELASTICSEARCH_DOMAIN_INPUT_SCHEMA,
    ]
}
