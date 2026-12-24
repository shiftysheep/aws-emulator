// SPDX-License-Identifier: CC0-1.0

//! The WORDS of this service's input-constraint refusals: how the structured
//! [`Refusal`]s the framework's boundary walk produces become the error code and the
//! `message` an awsQuery caller is refused with.
//!
//! [`crate::service`] owns the SEAM (`Service::override_refusal`) and this module owns the
//! sentence, so the clause rules live in one place rather than in the seam that applies
//! them. WHAT is enforced is always the model's: every violation handed here comes from
//! `aws_smithy_schema_server::constraints`, which reads the `@required`, `@length`,
//! `@range`, `@pattern`, `@enum` and `@uniqueItems` traits codegen captured off the model.
//! Only the WORDS are chosen here — and not even all of them: the envelope, the member
//! paths, the requirement sentences, the grouped clause and the two renderings below are
//! `service_common::validation_message`'s, this workspace's one home for them, so nothing
//! about them can drift per crate.
//!
//! The rules, each holding for every constrained member of every operation rather than for
//! the members one report happened to cite:
//!
//! 1. one error CODE for every structural refusal of this query API, whichever layer found
//!    it ([`VALIDATION_ERROR`]) — an absent required member is found while READING the
//!    request and a bad value while WALKING the one that was read, but to a caller they
//!    are one class of refusal and a client branches on one code for both. The framework's
//!    own default splits them (`MalformedInput` for the read, `ValidationError` for the
//!    walk), which is what this rule replaces;
//! 2. the envelope is AWS's `N validation error(s) detected: ` over one clause per
//!    offending member, joined with `; ` in the order the walk found them — the
//!    framework's own, so it cannot drift;
//! 3. a clause states the position and the REQUIREMENT, and reproduces the value the
//!    member held only where the requirement does not itself describe what was admissible:
//!    a NUMERIC bound (`@range`) is the one class whose clause quotes the value, because
//!    the bound alone does not say what the caller sent. Every other class withholds it
//!    ([`withholds_the_submitted_value`]) — an ABSENT member held no value to report, an
//!    enum rejection's clause carries the admitted SET, a `@length` rejection's carries the
//!    BOUND (and the value is the caller's own payload, which for a member bounded in the
//!    hundreds of kilobytes is a document no refusal reproduces), and a `@pattern`
//!    rejection's carries the EXPRESSION every value of that member has to match. All of
//!    them are decided by the violation's CLASS, so each holds for every member of every
//!    operation carrying that constraint;
//! 4. an enum clause states the admitted VALUE SET and the position. The set's MEMBERSHIP
//!    is the model's; the ORDER is the order the hash table the layer in front of this
//!    service holds those values in is walked — ascending bucket of each value's own string
//!    hash (`service_common::validation_message::in_hashed_enum_order`), which is neither
//!    the order the model declares them in nor lexicographic. The order is computed from
//!    the values themselves, so it belongs to the enumerated TYPE and not to a member, an
//!    operation or a depth: one enum states one ordered set wherever it is reached, at a
//!    scalar member as much as inside a collection's nested set;
//! 5. a constraint one of a LIST's own ELEMENTS broke is stated ONCE at the LIST member —
//!    no element position and no `member` step in the path — with the element shape's WHOLE
//!    declared constraint set nested inside `Member must satisfy constraint: [ … ]`
//!    ([`element_set`]) and no value at all. The set is read off the MODEL
//!    ([`INPUT_SCHEMAS`], [`NESTED_COLLECTION_SHAPES`]) because a refusal carries only the
//!    constraint that FAILED, so a request breaking two of an element's constraints, or
//!    carrying two offending elements, is ONE validation error about one member. A
//!    constraint broken by the collection ITSELF, or by a member nested inside a STRUCTURE
//!    that is a list's element, is not one of the list's own elements and keeps its own
//!    clause and the indexed path the walk reported it at;
//! 6. a `@pattern` requirement is quoted with the whole-value anchors dropped
//!    (`service_common::validation::unanchored`) — the expression this endpoint publishes
//!    for a member, rather than the model's own anchored text. The CHECK is always the
//!    model's pattern as written; only what the message advertises is chosen here.
//!
//! A violation class this module has no wording for keeps the FRAMEWORK's own requirement
//! sentence for that one violation ([`ViolationKind`] is `#[non_exhaustive]`, so a class can
//! be added upstream); rule 3 still decides its value half, because which classes quote a
//! value is a property of the clause and not of the requirement inside it.
//!
//! An authentication refusal is not a structural one and keeps the framework's 403 and
//! wording.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{Violation, ViolationKind};
use service_common::submitted_collections::{
    declaring_member, in_hashed_value_order, stated_requirement,
};
use service_common::validation::{list_of_element, unanchored, MAX_VIOLATIONS};
use service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations,
    element_constraint_set, element_set_requirement, in_hashed_enum_order,
};
use smithy_server_runtime::{Refusal, Refused};

/// The error code this service's query API answers EVERY structural refusal with (rule 1).
///
/// It is also the code the framework's query renderer picks for a value that failed a
/// declared bound, so the rule changes only the other half — a member the request left
/// out, which the framework answers `MalformedInput` for.
const VALIDATION_ERROR: &str = "ValidationError";

/// The INPUT shapes of this service that declare a LIST of constrained scalars, which is
/// where the set a clause nests at a list member is read from ([`element_set`]).
///
/// Two of them, and this model says so: a list's elements carry a constraint only where the
/// element shape declares one, and of every list this service's inputs declare
/// (`smithy_query(query="shape",shape="PolicyNameList,ConfigurationSetAttributeList,\
/// IdentityList,ReceiptRuleNamesList,AddressList,BouncedRecipientInfoList,\
/// BulkEmailDestinationList,MessageTagList")`) only `PolicyNameList` (its element
/// `@length` 1..64) and `ConfigurationSetAttributeList` (its element an enumerated type) do
/// — every other one has an element shape that declares nothing, so codegen attaches no
/// element-constraint set to that member and a lookup over its input could not match. Each
/// of the two members is declared by exactly ONE operation of this model, so no second
/// shape can disagree about its set.
///
/// A member no shape here declares keeps the framework's own per-element clause, which is
/// the fail-safe direction: a set that is not read off the model is not stated.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::GET_IDENTITY_POLICIES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CONFIGURATION_SET_INPUT_SCHEMA,
];

/// The structures this service's inputs NEST that declare a list of CONSTRAINED scalars,
/// over which the set a clause states at such a list's member is read ([`element_set`]).
///
/// A member schema carries its own traits and not the members of the shape it targets, so
/// a list member nested inside a structure is looked up by its own name in the structure
/// that declares it; an operation's own input answers for every TOP-LEVEL list member, so
/// only the nesting structures are listed here. `EventDestination$MatchingEventTypes` is
/// the one — `smithy_query(query="shape",shape="EventTypes")` gives its element the
/// `EventType` enumerated type, where every other list a structure of this model declares
/// (`query="shape",shape="RecipientsList,ReceiptActionsList,AddressList,\
/// CloudWatchDimensionConfigurations,MessageTagList"`) has an element shape that declares
/// no constraint at all. A member no shape here declares keeps the framework's own
/// per-element clause, which is the fail-safe direction: a set that is not read off the
/// model is not stated.
const NESTED_COLLECTION_SHAPES: &[&Schema] = &[crate::ops::types::EVENT_DESTINATION_SCHEMA];

/// Whether a clause of this violation's class WITHHOLDS the value the member held
/// (rule 3).
///
/// The value is reproduced for a NUMERIC bound alone: the requirement states a limit and
/// not what arrived, so the clause has to carry both. Every other class states a
/// requirement that already describes what was admissible — the admitted set, the length
/// bound, the expression — or is about a member that held nothing at all, so its clause
/// names the member and the requirement and stops there.
fn withholds_the_submitted_value(violation: &Violation) -> bool {
    !matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

/// One constraint of a list's ELEMENT shape as a clause of this endpoint states it.
///
/// The SENTENCE is the framework's own and the two renderings around it are the shared ones
/// (`service_common::submitted_collections::stated_requirement`, which every grouped clause
/// of this workspace states its set through): rule 4's order for an enumerated type's value
/// set (`in_hashed_value_order`) and rule 6's rendering of a `@pattern` ([`unanchored`]). So
/// a requirement nested inside a list's set reads exactly like one a reported member gets,
/// and nothing of it is spelled twice.
fn element_requirement(kind: ViolationKind) -> String {
    stated_requirement(kind, unanchored, in_hashed_value_order)
}

/// Every constraint the ELEMENT shape of the list member `collection` declares, narrowed
/// to the shapes that declare the constraint the request actually BROKE — and `None`
/// where that still leaves two different sets, or where no shape of this model declares
/// such a set for that member.
///
/// The set is read off the MODEL and not off the refusal, which carries only the
/// constraint that FAILED: a caller is told what every element of that list has to
/// satisfy rather than which of its rules one element happened to miss first. Narrowing by
/// the broken constraint is what keeps two operations declaring a member of the same NAME
/// apart: the value was weighed against that constraint, so a set holding it is a set the
/// request was weighed against. `None` is the fail-safe direction — the framework's own
/// per-element clause rather than a set not known to be true of the request.
fn declared_element_set(collection: &str, broken: &ViolationKind) -> Option<Vec<ViolationKind>> {
    let nested = declaring_member(collection);
    let mut declaring = INPUT_SCHEMAS
        .iter()
        .filter_map(|schema| element_constraint_set(std::slice::from_ref(schema), collection))
        .chain(
            NESTED_COLLECTION_SHAPES
                .iter()
                .filter_map(|schema| element_constraint_set(std::slice::from_ref(schema), nested)),
        )
        .filter(|declared| declared.contains(broken));
    let set = declaring.next()?;
    if declaring.any(|other| other != set) {
        return None;
    }
    Some(set)
}

/// The nested requirement a clause stated at the list member `collection` carries: the
/// whole set [`declared_element_set`] read, each constraint worded as rule 3's sentences
/// word it, inside the shared `Member must satisfy constraint: [ … ]` wrapper.
fn element_set(collection: &str, broken: &ViolationKind) -> Option<String> {
    let declared = declared_element_set(collection, broken)?;
    let stated: Vec<String> = declared.into_iter().map(element_requirement).collect();
    Some(element_set_requirement(&stated))
}

/// The nested requirement every list whose ELEMENTS a violation reports gets, as `(the list
/// member the clause is stated at, that requirement)`.
///
/// Built from the violations as the WALK reported them — before an enumerated set is
/// re-ordered — because the constraint a violation carries is what names the element shape
/// the set is read off ([`element_set`]).
///
/// BOUNDED by the same ceiling the framework's own walk collects violations under
/// ([`MAX_VIOLATIONS`]), which is also the ceiling the shared renderer states clauses under,
/// so the work one refusal costs — and the length of this list — is a constant of these
/// crates rather than something a request chooses. A LIST rather than a map for that reason:
/// at that size a scan is the cheaper lookup, and it is the only lookup made.
fn element_sets(violations: &[Violation]) -> Vec<(String, String)> {
    violations
        .iter()
        .take(MAX_VIOLATIONS)
        .filter_map(|violation| {
            let collection = list_of_element(&violation.path)?;
            Some((
                collection.to_string(),
                element_set(collection, &violation.kind)?,
            ))
        })
        .collect()
}

/// The requirement `sets` holds for the list member `collection`, and `None` for a member
/// none of them is about.
fn element_set_of<'s>(sets: &'s [(String, String)], collection: &str) -> Option<&'s str> {
    sets.iter()
        .find(|(member, _)| member == collection)
        .map(|(_, requirement)| requirement.as_str())
}

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording — the whole `Service::override_refusal` body for this service.
///
/// The code travels with the message, always: a client branches on the code, so a message
/// without its matching code is worse than leaving both alone.
///
/// No clause QUOTES the collection its elements belong to (rule 5 states no value), and no
/// element set is read by the shared entry point itself — every one of them is stated here
/// over [`element_set`], so the enumerated sets nested inside them carry rule 4's order
/// exactly as a reported member's clause does.
pub fn refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        // Not a structural refusal: an unauthenticated caller keeps the framework's 403
        // code and wording.
        return None;
    };
    let sets = element_sets(violations);
    // Each clause's enumerated set is re-ordered BEFORE the envelope is rendered, so the
    // clause itself — the member path, the requirement's wording and the envelope around
    // it — still comes from the one place that writes it.
    let stated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    let refused = aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &Refusal::Invalid(stated),
        // Every element set is stated by this module ([`element_set`]) rather than read by
        // the shared body, and this model declares no MAP input member for the grouping to
        // tell from a list.
        &[],
        unanchored,
        |_collection| None,
        withholds_the_submitted_value,
        |collection| element_set_of(&sets, collection).map(str::to_string),
    )?;
    Some(Refused {
        code: VALIDATION_ERROR.to_string(),
        message: refused.message,
    })
}

#[cfg(test)]
mod tests;
