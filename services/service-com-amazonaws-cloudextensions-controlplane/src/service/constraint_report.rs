// SPDX-License-Identifier: CC0-1.0

//! How this service states the constraint report for a value inside a COLLECTION.
//!
//! The centralized request walk reports a constraint the member shape of a collection
//! declares at the ELEMENT that broke it — a map's entry as `<member>.<key>`, a list's as
//! `<member>.<position>.member` — with only the one bound that failed. A service states that
//! report at the COLLECTION MEMBER instead: it quotes the entries that member carried,
//! names the member as the service names it, and nests the element shape's WHOLE declared
//! set of requirements, so a caller is told which member failed and every rule its elements
//! have to satisfy.
//!
//! Every sentence here is the shared one each service answering this report states
//! (`::service_common::validation_message`, `::service_common::validation`), and the
//! requirement set is read off the model through the element constraints codegen attaches to
//! the collection member's schema — never spelled here — so this service's report cannot
//! drift from another's, nor from the model.
//!
//! Only a collection's own elements are grouped. A constraint on the collection ITSELF (its
//! size), on a member inside a structure element, or on a member the request names directly
//! keeps the walk's own clause; a member the request names is not this layer's at all, since
//! the service judges those itself ([`crate::state::input_fields`]).
//!
//! WHICH layer worded the report decides the class it is answered under. A TAG collection
//! belongs to the resource-tagging layer in front of this service, which names the collection
//! itself ([`crate::state::tag_rules`]) and answers under its own bad-request class; every
//! other collection is the service's own, reported at the member the model declares and under
//! the error shape the model declares. The operations whose tags this seam still sees are the
//! ones still scaffolded — an implemented operation judges its own tags before any handler
//! work, through the same rules and the same sentences.

use ::aws_smithy_schema::Schema;
use ::service_common::validation_message as wording;
use smithy_server_runtime::{Refusal, Refused};

/// The error shape this service states a constraint report under, the one its model declares
/// for a request it refuses.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member of a request the walk reports the tag keys of an untag at, which the tagging
/// layer names [`crate::state::REMOVED_TAG_KEYS_MEMBER`] instead.
const TAG_KEYS_MEMBER: &str = "tagKeys";

/// The report for a TAG collection the walk refused, under the class the tagging layer
/// answers one with, or `None` when `member` is no tag collection of this service.
///
/// The entries are the ones the walk reported — all it carries of the collection — and the
/// sentence, the member the layer names and both published bounds are
/// [`crate::state::tag_rules`]'s, so a report this seam states and one an implemented
/// operation states are the same report, carried the same way: as the refusal's own prose.
fn tagging_layer_report(member: &str, entries: &[&str]) -> Option<Refused> {
    let report = match member {
        TAG_KEYS_MEMBER => {
            crate::state::tag_key_report(crate::state::REMOVED_TAG_KEYS_MEMBER, entries)
        }
        crate::state::TAGS_MEMBER => crate::state::tag_map_report(
            crate::state::ADDED_TAGS_MEMBER,
            Some(&entries.iter().map(|entry| entry_pair(entry)).collect()),
        ),
        _ => return None,
    }?;
    Some(Refused {
        code: ::service_common::tagging_refusal::TAG_BAD_REQUEST_ERROR_CODE.to_string(),
        message: report,
    })
}

/// One reported map entry split back into the key and value the walk found it under, as the
/// tag rules take a map: the walk reports a map's entry under its key, so the two halves are
/// carried joined by this seam and separated here.
fn entry_pair(entry: &str) -> (String, String) {
    match entry.split_once(ENTRY_SEPARATOR) {
        Some((key, value)) => (key.to_string(), value.to_string()),
        None => (entry.to_string(), String::new()),
    }
}

/// How this seam carries one reported map entry's key and value together.
const ENTRY_SEPARATOR: char = '=';

/// Which collection entry a violation is about.
#[derive(Debug)]
enum Entry {
    /// One entry of a MAP member, under the key the caller chose.
    MapValue(String),
    /// One element of a LIST member.
    Element,
}

/// One clause of the report: a clause already stated, or the collection member whose clause
/// is stated once every entry of it is in hand.
#[derive(Debug)]
enum Slot {
    /// A clause the walk itself states.
    Stated(String),
    /// The position in `grouped` of the collection member this clause is about.
    Grouped(usize),
}

/// The entries of ONE collection member that a request broke a constraint of, in the order
/// the walk found them.
#[derive(Debug)]
struct Grouped {
    /// The member path the walk reported the entries at.
    member: String,
    /// Whether the member is a map, which decides how the entries are quoted and which
    /// requirement the clause nests.
    map: bool,
    /// The offending entries: a key for a map's entry, and the value each carried.
    entries: Vec<(Option<String>, String)>,
}

/// State `refusal` the way this service states a constraint report over a collection's
/// entries, or `None` to keep the framework's own wording for a refusal holding none.
pub(super) fn reworded(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The input shapes the element constraint sets are read off: this service's inputs that
    // declare a collection of constrained scalars. Built here rather than held as a static
    // because the generated schemas are statics themselves.
    let schemas: [&'static Schema; 5] = [
        crate::ops::types::CREATE_PROFILE_INPUT_SCHEMA,
        crate::ops::types::CREATE_PROFILE_ENTRY_INPUT_SCHEMA,
        crate::ops::types::UPDATE_PROFILE_ENTRY_INPUT_SCHEMA,
        crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
        crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ];

    // One slot per clause the report states, in the order the walk found the violations: a
    // collection member takes ONE slot however many of its entries broke a constraint, since
    // two offending entries of one collection are one validation error about one member.
    let mut grouped: Vec<Grouped> = Vec::new();
    let mut slots: Vec<Slot> = Vec::new();
    for violation in violations {
        let Some((member, entry)) = collection_entry(&violation.path, &schemas) else {
            // Not a collection's entry: the walk's own clause states it.
            slots.push(Slot::Stated(violation.message()));
            continue;
        };
        let position = match grouped.iter().position(|held| held.member == member) {
            Some(position) => position,
            None => {
                grouped.push(Grouped {
                    member: member.to_string(),
                    map: matches!(entry, Entry::MapValue(_)),
                    entries: Vec::new(),
                });
                slots.push(Slot::Grouped(grouped.len() - 1));
                grouped.len() - 1
            }
        };
        let key = match entry {
            Entry::MapValue(key) => Some(key),
            Entry::Element => None,
        };
        grouped[position]
            .entries
            .push((key, violation.value.clone().unwrap_or_default()));
    }
    if grouped.is_empty() {
        return None;
    }

    // A TAG collection is the tagging layer's report, which that layer answers ahead of
    // anything the service would say about the same request — under its own class and naming
    // the collection as it names it.
    for held in &grouped {
        let entries: Vec<String> = held
            .entries
            .iter()
            .map(|(key, value)| match key {
                Some(key) => format!("{key}{ENTRY_SEPARATOR}{value}"),
                None => value.clone(),
            })
            .collect();
        let reported: Vec<&str> = entries.iter().map(String::as_str).collect();
        if let Some(refused) = tagging_layer_report(&held.member, &reported) {
            return Some(refused);
        }
    }

    let clauses: Vec<String> = slots
        .into_iter()
        .map(|slot| match slot {
            Slot::Stated(clause) => clause,
            Slot::Grouped(position) => stated(&grouped[position], &schemas),
        })
        .collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: wording::envelope_over(&clauses)?,
    })
}

/// The clause stated at one collection member: the entries it carried, quoted the way AWS
/// quotes a collection, and the element shape's whole declared requirement set.
fn stated(held: &Grouped, schemas: &[&'static Schema]) -> String {
    let requirements: Vec<String> = wording::element_constraint_set(schemas, &held.member)
        .unwrap_or_default()
        .into_iter()
        .map(wording::requirement)
        .collect();
    let requirement = match held.map {
        true => wording::map_value_set_requirement(&requirements),
        false => wording::element_set_requirement(&requirements),
    };
    let quoted = match held.map {
        true => {
            let entries: Vec<(&str, &str)> = held
                .entries
                .iter()
                .map(|(key, value)| (key.as_deref().unwrap_or_default(), value.as_str()))
                .collect();
            ::service_common::validation::rendered_map(&entries)
        }
        false => {
            let elements: Vec<&str> = held
                .entries
                .iter()
                .map(|(_, value)| value.as_str())
                .collect();
            ::service_common::validation::rendered_list(&elements)
        }
    };
    wording::collection_clause(&held.member, Some(&quoted), &requirement)
}

/// The collection member a violation's path names an entry of, and which entry it is, or
/// `None` for a path that names no entry of a collection of constrained scalars.
///
/// Which of the two a member is, is a property of the MODEL and is read off the schemas
/// (`::service_common::validation_message::declares_map_member`): the walk spells a map
/// entry's key where a list element's position goes, so a key written in digits would
/// otherwise be read as a position. A member whose element shape declares no constraint at
/// all — a map of structures, say — is no such collection, and the walk's own clause states
/// what a member inside one of its elements broke.
fn collection_entry<'path>(
    path: &'path str,
    schemas: &[&'static Schema],
) -> Option<(&'path str, Entry)> {
    let (member, entry) = match path.split_once('.') {
        Some((member, key)) if wording::declares_map_member(schemas, member) => {
            (member, Entry::MapValue(key.to_string()))
        }
        _ => (
            ::service_common::validation::list_of_element(path)?,
            Entry::Element,
        ),
    };
    wording::element_constraint_set(schemas, member)?;
    Some((member, entry))
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

    use super::*;

    /// A violation the walk found in a TAG collection is the tagging layer's report: that
    /// layer's own class and the member it names the collection by.
    ///
    /// A tag key list is the one collection of constrained scalars any input of this service
    /// still leaves to the walk: every other member a request names — `approve`'s elements
    /// among them — is judged by the operation itself, which reports a broken element at
    /// that element rather than at the member holding it ([`crate::state::input_fields`]).
    #[test]
    fn a_tag_collection_is_the_tagging_layers_report() {
        let key = "k".repeat(129);
        let refusal = Refusal::Invalid(vec![Violation {
            path: "tagKeys.1.member".to_string(),
            kind: ViolationKind::MaxLength(128),
            value: Some(key.clone()),
            sensitive: false,
        }]);
        let refused = reworded(&refusal).expect("a tag key's constraint is stated here");
        assert_eq!(refused.code, "BadRequestException", "got {refused:?}");
        assert_eq!(
            refused.message,
            format!(
                "1 validation error detected: Value '[{key}]' at 'removedTagKeys' failed to \
                 satisfy constraint: Member must satisfy constraint: [Member must have length \
                 less than or equal to 128, Member must have length greater than or equal to 1]"
            ),
            "got {refused:?}"
        );
    }

    /// A refusal about a member the request names directly is not this layer's: it keeps the
    /// framework's own wording.
    #[test]
    fn a_named_member_keeps_the_frameworks_wording() {
        let refusal = Refusal::Invalid(vec![Violation {
            path: "description".to_string(),
            kind: ViolationKind::MaxLength(256),
            value: Some("x".repeat(257)),
            sensitive: false,
        }]);
        assert!(
            reworded(&refusal).is_none(),
            "a named member is judged by the service itself"
        );
        assert!(
            reworded(&Refusal::Unauthenticated).is_none(),
            "an authentication refusal states no constraint"
        );
    }
}
