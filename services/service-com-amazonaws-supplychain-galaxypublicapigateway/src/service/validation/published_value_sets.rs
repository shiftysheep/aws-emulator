// SPDX-License-Identifier: CC0-1.0

//! The value sets this service PUBLISHES for its enumerated members: the values it admits,
//! in the order it enumerates them.
//!
//! THE RULE: the set of values an enumerated member accepts — and the set a refusal of one
//! LISTS — is the set the SERVICE publishes, which is not always the set its published model
//! declares. A model is a snapshot of a service's enumerations: it can order them differently
//! from the service that answers, and it can be missing a value the service accepts and
//! advertises. Where the two differ the service is what a client meets, so the values live
//! here, stated once for the whole crate:
//!
//! * a refusal naming an enumerated member lists the PUBLISHED values, in the published order.
//!   The ROWS are this service's own data and live here; the lookup and the restatement are the
//!   tree's
//!   ([`::service_common::validation_message::StatedEnumValueSets`], matched as a SET against
//!   the values the model declares, and
//!   [`::service_common::validation_message::in_stated_enum_order`], which rewrites a violation
//!   without touching the clause around it), so a client reading a refusal to learn the
//!   accepted values is shown the values that really are accepted;
//! * a member whose published set is WIDER than the modelled one is held to the published set
//!   ITSELF ([`members_held_to_a_published_set`]): its modelled set is taken off the boundary
//!   walk (`skip_validation` on its input type) and restated here, because a walk reading the
//!   model's set would refuse a value the service accepts — and the restatement keeps that
//!   member's other modelled bound ([`violations`]), so moving WHICH set is applied does not
//!   change WHAT ELSE is applied.
//!
//! Nothing here is keyed to a request: each row is a service CONSTANT, found by the MEMBERSHIP
//! of the value set a violation carries rather than by the operation or the member a refusal
//! came from, so one published enumeration answers every operation and every member whose shape
//! targets that enum — a query-bound member and a body-bound one alike.

use ::service_common::validation_message::StatedEnumValueSets;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The values `DataIntegrationEventType` publishes, in the order the SERVICE enumerates them.
///
/// The MEMBERS are the ones the model declares
/// (`smithy_query(query="shape", shape="DataIntegrationEventType")`, sixteen of them — the
/// generated [`crate::ops::types::DATA_INTEGRATION_EVENT_TYPE_VALUES`], which the row below
/// pairs this with); the ORDER is the service's own, which that declaration does not share.
/// Every member of this service whose shape targets the enum states this one set, whether the
/// value arrives in the query string (`ListDataIntegrationEvents$eventType`) or in the body
/// (`SendDataIntegrationEvent$eventType`).
const DATA_INTEGRATION_EVENT_TYPES: &[&str] = &[
    "scn.data.dataset",
    "scn.data.processheader",
    "scn.data.inboundorder",
    "scn.data.supplyplan",
    "scn.data.processoperation",
    "scn.data.shipment",
    "scn.data.forecast",
    "scn.data.shipmentstop",
    "scn.data.processproduct",
    "scn.data.inboundorderlineschedule",
    "scn.data.reservation",
    "scn.data.inventorylevel",
    "scn.data.inboundorderline",
    "scn.data.shipmentstoporder",
    "scn.data.outboundshipment",
    "scn.data.outboundorderline",
];

/// The values `InstanceState` publishes, in the order the SERVICE enumerates them.
///
/// Six of them are the ones the model declares
/// (`smithy_query(query="shape", shape="InstanceState")`, the generated
/// [`crate::ops::types::INSTANCE_STATE_VALUES`]); `Inactive` is the seventh the service accepts
/// and advertises and that declaration omits. The order, again, is the service's own.
///
/// An instance of this emulator never REACHES `Inactive` — the states a stored instance moves
/// through are the ones [`crate::state`] writes — so a listing filtered on it reports no
/// instance; what the published set decides is that such a filter is a request this service
/// SERVES rather than one it refuses as naming a value that does not exist.
const INSTANCE_STATES: &[&str] = &[
    "Active",
    "Deleting",
    "DeleteFailed",
    "Inactive",
    "Initializing",
    "Deleted",
    "CreateFailed",
];

/// Every value set this service publishes, paired with the values the MODEL declares for the
/// same enumerated type — the shape the tree's own lookup takes
/// ([`::service_common::validation_message::StatedEnumValueSets`]): a row is found by matching
/// its model half, as a SET, against the values a violation carries.
///
/// The model halves are the generated value lists of this crate
/// ([`crate::ops::types::DATA_INTEGRATION_EVENT_TYPE_VALUES`],
/// [`crate::ops::types::INSTANCE_STATE_VALUES`]), so the membership a row is found by is read
/// off the model rather than written out a second time here.
pub(crate) const STATED_VALUE_SETS: &StatedEnumValueSets<'static> = &[
    (
        crate::ops::types::DATA_INTEGRATION_EVENT_TYPE_VALUES,
        DATA_INTEGRATION_EVENT_TYPES,
    ),
    (crate::ops::types::INSTANCE_STATE_VALUES, INSTANCE_STATES),
];

/// The members of ONE operation that are held to a published value set rather than to the
/// modelled one: the member path the REQUEST spells each at, the published set, and the
/// modelled `@length` maximum of the collection that member holds (`None` for a member that
/// is not a collection).
pub(crate) type MembersHeldToAPublishedSet =
    &'static [(&'static str, &'static [&'static str], Option<i64>)];

/// One route with such members: the modelled operation name, its input schema, and them.
type HeldToAPublishedSetRoute = (
    &'static str,
    &'static ::aws_smithy_schema::Schema,
    MembersHeldToAPublishedSet,
);

/// Every member of this service whose PUBLISHED value set is wider than the modelled one, and
/// which is therefore kept off the boundary walk (`skip_validation` on its input type) and
/// held to the published set here instead.
///
/// One row: the instance listing's state filter, whose elements target `InstanceState`
/// ([`INSTANCE_STATES`]) and whose list carries the modelled `@length` this restatement keeps
/// (`smithy_query(query="shape", shape="InstanceStateList")`: `@length(min: 0, max: 6)`). A
/// member whose published set is exactly the modelled one — every `eventType` of this service
/// — is NOT here: the walk's own set already admits the same values, and only the ORDER a
/// refusal lists them in is this module's ([`STATED_VALUE_SETS`]).
const MEMBERS_HELD_TO_A_PUBLISHED_SET: &[HeldToAPublishedSetRoute] = &[(
    "ListInstances",
    crate::ops::types::LIST_INSTANCES_INPUT_SCHEMA,
    &[("instanceStateFilter", INSTANCE_STATES, Some(6))],
)];

/// The members `operation` holds to a published value set, empty for an operation that holds
/// none — which is every operation whose enumerated members the walk can judge against the
/// model.
pub(crate) fn members_held_to_a_published_set(operation: &str) -> MembersHeldToAPublishedSet {
    for (named, _, members) in MEMBERS_HELD_TO_A_PUBLISHED_SET {
        if *named == operation {
            return members;
        }
    }
    &[]
}

/// Every constraint the held-back `members` of one request break, as the violations a refusal
/// states a clause per — empty when the request carries nothing those members refuse.
///
/// `submitted` is the (member path, value) pairs the request itself carried
/// ([`::service_common::validation::submitted_request_leaves`]), so what is judged here is the
/// value the request really held, at the path the validating walk reports a violation on it
/// at: the member itself for a scalar, and `<member>.<position>.member` for an element of a
/// collection it holds. The clause and the envelope are this service's one wording for a
/// refused input ([`super::envelope`]), so a value refused here reads exactly as one the walk
/// refused.
pub(crate) fn violations(
    members: MembersHeldToAPublishedSet,
    submitted: &[(String, String)],
) -> Vec<Violation> {
    let mut violations: Vec<Violation> = Vec::new();
    for (member, published, max_length) in members {
        let values: Vec<&(String, String)> = submitted
            .iter()
            .filter(|(path, _)| at_or_inside(path, member))
            .collect();
        if values.is_empty() {
            continue;
        }
        // The collection's own modelled bound first, which is the order the walk states a
        // member's own constraint and the constraints of what it holds in.
        if let Some(maximum) = max_length {
            if i64::try_from(values.len()).unwrap_or(i64::MAX) > *maximum {
                violations.push(at(member, ViolationKind::MaxLength(*maximum)));
            }
        }
        for (path, value) in values {
            if !published.contains(&value.as_str()) {
                violations.push(at(path, enum_value_set(published)));
            }
        }
    }
    violations
}

/// Whether the leaf at `path` is the member `member` itself, or an element of the collection
/// that member holds.
fn at_or_inside(path: &str, member: &str) -> bool {
    path == member || ::service_common::validation::list_of_element(path) == Some(member)
}

/// The violated value set as a violation carries one.
fn enum_value_set(published: &[&str]) -> ViolationKind {
    ViolationKind::EnumValue(published.iter().map(|value| (*value).to_string()).collect())
}

/// One violation of `kind` at `path`, as the framework's own walk reports one. The value is
/// not carried: no clause of this service renders one ([`super::envelope`]).
fn at(path: &str, kind: ViolationKind) -> Violation {
    Violation {
        path: path.to_string(),
        kind,
        value: None,
        sensitive: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a violation's value set is restated as the one the SERVICE publishes for that
    /// enumerated type — found by the MEMBERSHIP of the set the model declares, so the order the
    /// walk presented it in does not decide whether the row is found — and a set this service
    /// publishes no reading of is left exactly as declared.
    ///
    /// The rows span what the rule generalises over: each enumeration this service states a row
    /// for, presented in the model's own order and shuffled, a set whose membership matches no
    /// row, and a violation of another class entirely.
    #[test]
    fn a_reported_value_set_is_restated_as_the_one_the_service_publishes() {
        let declared = |values: &[&str]| -> Vec<String> {
            values.iter().map(|value| (*value).to_string()).collect()
        };
        let modelled_event_types = declared(crate::ops::types::DATA_INTEGRATION_EVENT_TYPE_VALUES);
        let mut shuffled_states = declared(crate::ops::types::INSTANCE_STATE_VALUES);
        shuffled_states.reverse();
        /// One row: the case, the violation a refusal carried, and the value set expected of it.
        type Row = (&'static str, Violation, Option<Vec<String>>);
        let published = |values: &[&str]| -> Option<Vec<String>> { Some(declared(values)) };
        let rows: Vec<Row> = vec![
            (
                "the event-type set, as the model declares it",
                at(
                    "eventType",
                    ViolationKind::EnumValue(modelled_event_types.clone()),
                ),
                published(DATA_INTEGRATION_EVENT_TYPES),
            ),
            (
                // The row is found by membership, so the order the set arrived in is immaterial
                // — and the published set holds a state the modelled one omits.
                "the instance states, presented in another order",
                at(
                    "instanceStateFilter.1.member",
                    ViolationKind::EnumValue(shuffled_states),
                ),
                published(INSTANCE_STATES),
            ),
            (
                "a value set this service publishes no reading of",
                at(
                    "fileType",
                    ViolationKind::EnumValue(declared(&["CSV", "JSON", "PARQUET"])),
                ),
                Some(declared(&["CSV", "JSON", "PARQUET"])),
            ),
            (
                "a violation that is not about a value set",
                at("maxResults", ViolationKind::MaxValue("20".to_string())),
                None,
            ),
        ];
        for (case, violation, expected) in rows {
            let stated = ::service_common::validation_message::in_stated_enum_order(
                &violation,
                STATED_VALUE_SETS,
            );
            let actual = match &stated.kind {
                ViolationKind::EnumValue(values) => Some(values.clone()),
                _ => None,
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert_eq!(
                stated.path, violation.path,
                "case {case:?}: the member path must not move, got {:?}",
                stated.path
            );
        }
    }

    /// RULE: every value a published row ADMITS is a value that row LISTS, so a member held to a
    /// published set can never admit a value its own refusal says does not exist — and every
    /// value the model declares is among them, so the published reading never drops one.
    #[test]
    fn a_published_row_lists_every_value_it_admits() {
        for (modelled, published) in STATED_VALUE_SETS {
            let case = format!("the set published as {published:?}");
            for value in *modelled {
                assert!(
                    published.contains(value),
                    "case {case}: the published set must list the declared value {value:?}"
                );
            }
        }
        for (member, published, _) in members_held_to_a_published_set("ListInstances") {
            let case = format!("{member} held to {published:?}");
            let listed = STATED_VALUE_SETS
                .iter()
                .any(|(_, stated)| stated == published);
            assert!(
                listed,
                "case {case}: the set a member is admitted against must be one a refusal lists"
            );
        }
    }

    /// RULE: a member held to a published set is refused for a value outside THAT set — the
    /// published member is admitted where the modelled set omits it — and the collection's own
    /// modelled bound is still applied.
    ///
    /// The rows differ in how many elements the request carried, which of them the set refuses,
    /// and whether the collection is over its modelled maximum.
    #[test]
    fn a_held_back_member_is_judged_against_the_published_set() {
        let held = members_held_to_a_published_set("ListInstances");
        assert!(
            !held.is_empty(),
            "case the instance listing: expected a member held to a published set, got none"
        );
        let leaves = |values: &[&str]| -> Vec<(String, String)> {
            values
                .iter()
                .enumerate()
                .map(|(position, value)| {
                    (
                        format!("instanceStateFilter.{}.member", position + 1),
                        (*value).to_string(),
                    )
                })
                .collect()
        };
        let rows: Vec<(&str, Vec<&str>, Vec<ViolationKind>)> = vec![
            ("every element a member of the set", vec!["Active", "Deleted"], Vec::new()),
            (
                // The value the published set adds to the modelled one.
                "the published member the model omits",
                vec!["Inactive"],
                Vec::new(),
            ),
            (
                "one element outside the set",
                vec!["Active", "Pending"],
                vec![enum_value_set(INSTANCE_STATES)],
            ),
            (
                "two elements outside the set",
                vec!["Pending", "Stopped"],
                vec![
                    enum_value_set(INSTANCE_STATES),
                    enum_value_set(INSTANCE_STATES),
                ],
            ),
            (
                "more elements than the collection's modelled maximum",
                vec![
                    "Active",
                    "Deleting",
                    "DeleteFailed",
                    "Inactive",
                    "Initializing",
                    "Deleted",
                    "CreateFailed",
                ],
                vec![ViolationKind::MaxLength(6)],
            ),
        ];
        for (case, values, expected) in rows {
            let found = violations(held, &leaves(&values));
            let kinds: Vec<ViolationKind> =
                found.iter().map(|violation| violation.kind.clone()).collect();
            assert_eq!(
                kinds, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a member held off the boundary walk really is one that walk no longer judges —
    /// its schema carries neither the value set nor the bound restated here — so a restatement
    /// can never be a second statement of a constraint the walk already applied.
    #[test]
    fn every_held_back_member_is_one_the_boundary_walk_does_not_judge() {
        for (operation, schema, members) in MEMBERS_HELD_TO_A_PUBLISHED_SET {
            assert!(
                !members.is_empty(),
                "case {operation:?}: a listed route holds at least one member back"
            );
            for (member, _, _) in *members {
                let case = format!("{operation}${member}");
                let declared = schema
                    .members()
                    .iter()
                    .copied()
                    .find(|declared| declared.member_name() == Some(member))
                    .unwrap_or_else(|| panic!("case {case:?}: the input declares the member"));
                let judged = declared.traits().is_some_and(|traits| {
                    traits
                        .get(&::aws_smithy_schema_server::constraints::LengthTrait::TRAIT_ID)
                        .is_some()
                        || traits
                            .get(
                                &::aws_smithy_schema_server::constraints::ElementConstraintsTrait::TRAIT_ID,
                            )
                            .is_some()
                });
                assert!(
                    !judged,
                    "case {case:?}: expected a member kept off the boundary walk, got one \
                     carrying its constraint traits"
                );
            }
        }
    }
}
