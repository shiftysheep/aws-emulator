// SPDX-License-Identifier: CC0-1.0

//! The refusal of a request that fills a UNION position of ACM's organization-scoped
//! Certificate INVENTORY surface without setting one of that union's members.
//!
//! A union models a CHOICE: exactly one of its members carries the value. A request that
//! sets none of them names no choice at all, and that surface refuses it by naming WHICH
//! position is wrong and WHICH alternatives it admits — the JSON pointer to the position,
//! the class of defect, and the union's members ([`invalid_members_message`]). Nothing of
//! the request's own values travels in it: the pointer is built from the member names the
//! MODEL declares (read off the model-derived union schemas, [`alternatives_of`]) and, for a
//! position inside a list, the index the request put the element at.
//!
//! It is read HERE, off the request body AS SENT, because a value the codec cannot read
//! never becomes an input: the request is refused while it is being deserialized, before
//! any handler could say which position the value stood in. The generated reader of a union
//! reports the SHAPE it was reading (`vendor/smithy-macros` writes
//! "union '<Shape>' had no member set"), which names neither the request member a caller has
//! to fix, nor where in a list it stood, nor the alternatives — so the body is read ahead of
//! the dispatch, in the scope every request of this surface already passes through
//! ([`super::inventory_refusals`]).
//!
//! The tree's shared walk of the same question
//! ([`::service_common::unstated_members::unstated_members`]) reports the MEMBER NAME of a
//! union-typed member a request set other than exactly once, which is what a refusal naming
//! the member and its alternatives needs (`service-com-amazonaws-assurance` words one from
//! it). This surface's report needs two things that walk does not carry: the POSITION inside
//! the request — the index of the element and every container above it, which is the whole
//! point of a JSON pointer — and the difference between a choice NOT MADE and one made
//! twice, which are different defects with different reports. So the pointer is walked here
//! over the body, and only the alternatives are read off the model.
//!
//! The wording belongs to this SURFACE and not to the service: ACM's certificate SEARCH
//! operation words the same defect as a verdict on the union's cardinality
//! (`crate::ops::types::exactly_one_member_message`), which is what that operation is
//! recorded answering, so the positions this module walks are the inventory surface's own.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::Schema;
use serde_json::Value;

/// The fixed text this surface opens an invalid-member report with.
const INVALID_MEMBERS: &str = "The request has one or more invalid members: ";

/// How this surface names the defect of a position that sets none of a union's members: the
/// choice the request had to make is missing.
const REQUIRED_FIELD_MISSING: &str = "REQUIRED_FIELD_MISSING";

/// What one member of a union carries, which is where the walk goes next when the request
/// set that member. A member that carries no union of its own has no row at all.
#[derive(Debug, Clone, Copy)]
enum Carried {
    /// Another union, named as its own schema names it.
    Union(&'static str),
    /// A list whose elements are that union.
    ListOf(&'static str),
}

/// One member of a union that carries another union: the name the model declares it under,
/// and what it carries.
#[derive(Debug)]
struct Nested {
    member: &'static str,
    carries: Carried,
}

/// One union an input of this surface carries a value at: the model-derived schema whose
/// members ARE its alternatives, and the members of it that nest.
#[derive(Debug)]
struct Union {
    schema: &'static Schema,
    nested: &'static [Nested],
}

/// The shape names the table refers to its unions by.
const AGGREGATE_REQUEST: &str = "InventoryAggregateRequest";
const FILTER_STATEMENT: &str = "InventoryFilterStatement";
const FILTER_PREDICATE: &str = "InventoryFilterPredicate";

/// How `InventoryFilterStatement` nests: `And` and `Or` hold lists of statements, `Not` one
/// statement, and `Filter` one predicate
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#InventoryFilterStatement")`). The
/// other two unions of this surface carry no union at all, so they declare no row.
const FILTER_STATEMENT_NESTING: &[Nested] = &[
    Nested { member: "And", carries: Carried::ListOf(FILTER_STATEMENT) },
    Nested { member: "Or", carries: Carried::ListOf(FILTER_STATEMENT) },
    Nested { member: "Not", carries: Carried::Union(FILTER_STATEMENT) },
    Nested { member: "Filter", carries: Carried::Union(FILTER_PREDICATE) },
];

/// Every union an input of this surface carries a value at.
///
/// The alternatives are NOT listed here: each row carries the model-derived schema of its
/// union, so the members a report names, and the order it names them in, come from the model
/// ([`alternatives_of`]). The tests below read the shipped model and hold the table to it: a
/// union reachable from one of those inputs that is missing here fails there rather than
/// reporting the reader's own sentence to a caller.
const UNIONS: &[Union] = &[
    Union {
        schema: crate::ops::types::INVENTORY_AGGREGATE_REQUEST_SCHEMA,
        nested: &[],
    },
    Union {
        schema: crate::ops::types::INVENTORY_FILTER_STATEMENT_SCHEMA,
        nested: FILTER_STATEMENT_NESTING,
    },
    Union {
        schema: crate::ops::types::INVENTORY_FILTER_PREDICATE_SCHEMA,
        nested: &[],
    },
];

/// Where each operation of this surface takes a union: the TOP-LEVEL input member, and what
/// that member carries. Every position deeper than that is reached by walking the unions
/// above.
const UNION_POSITIONS: &[(&str, &[Nested])] = &[
    (
        "GetInventoryInsights",
        &[Nested {
            member: "RequestedAggregates",
            carries: Carried::ListOf(AGGREGATE_REQUEST),
        }],
    ),
    (
        "SearchInventory",
        &[Nested {
            member: "Filter",
            carries: Carried::Union(FILTER_STATEMENT),
        }],
    ),
];

/// The union whose shape is named `name`, or `None` for a name no row carries.
fn union(name: &str) -> Option<&'static Union> {
    UNIONS
        .iter()
        .find(|union| union.schema.shape_id().shape_name() == name)
}

/// The alternatives `union_schema` declares, in the order the model declares them — the
/// members exactly one of which a position has to carry.
fn alternatives_of(union_schema: &'static Schema) -> Vec<&'static str> {
    union_schema
        .members()
        .iter()
        .filter_map(|member| Schema::member_name(member))
        .collect()
}

/// The whole message refusing the position `pointer`: the fixed report text, the JSON
/// pointer to the position, the defect, and the alternatives exactly one of which the
/// position had to carry.
///
/// The alternatives are listed as the model declares them, joined as a sentence lists a
/// choice — each but the last separated by a comma, the last by `or`.
fn invalid_members_message(pointer: &str, alternatives: &[&str]) -> String {
    let choice = match alternatives.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    };
    format!(
        "{INVALID_MEMBERS}{pointer} {REQUIRED_FIELD_MISSING}: Must set exactly one of {choice}"
    )
}

/// The sentence refusing `req`'s body for a union position that sets none of its members —
/// or `None` when every union position the body fills carries a member, which is every
/// request of every operation that takes no union at all.
///
/// The answer is the FIRST such position, over the operation's own members in the order the
/// model declares them and the elements of a list in the order the request lists them, so
/// one body earns one sentence rather than one that depends on the order a map happened to
/// be walked in.
pub(super) fn invalid_members_refusal(operation: &str, req: &RtRequest) -> Option<String> {
    let (_, positions) = UNION_POSITIONS
        .iter()
        .find(|(served, _)| *served == operation)?;
    let body = req.body().bytes()?;
    // The body as the caller sent it, read by the maintained JSON reader this tree reads
    // every request body with — whose own nesting limit is what bounds the walk below. A
    // body that reader cannot read at all is no union defect: it keeps the framework's own
    // answer for an unreadable request.
    let document: Value = serde_json::from_slice(body).ok()?;
    let members = document.as_object()?;
    positions.iter().find_map(|position| {
        let held = members.get(position.member)?;
        unset_union(held, position.carries, &format!("/{}", position.member))
    })
}

/// The refusal for the first position under `held` that sets none of its union's members,
/// where `held` carries what `carries` says and stands at `pointer`.
///
/// Recursive over the unions that nest, and bounded by the JSON reader above rather than by
/// the request: a document nested deeper than that reader descends does not parse at all, so
/// what this walk is handed is already no deeper than that reader's own limit.
///
/// A position that sets SEVERAL members is left alone: that is a different defect from a
/// choice not made, and the reader of the union answers it.
fn unset_union(held: &Value, carries: Carried, pointer: &str) -> Option<String> {
    let name = match carries {
        Carried::ListOf(name) => {
            return held.as_array()?.iter().enumerate().find_map(|(index, element)| {
                unset_union(element, Carried::Union(name), &format!("{pointer}/{index}"))
            })
        }
        Carried::Union(name) => name,
    };
    let union = union(name)?;
    let alternatives = alternatives_of(union.schema);
    let stated = held.as_object()?;
    // A member the body carries as an explicit `null` is a member that body does not set,
    // exactly as the reader of the body takes one.
    let mut set = alternatives
        .iter()
        .filter(|member| stated.get(**member).is_some_and(|held| !held.is_null()));
    let Some(only) = set.next() else {
        return Some(invalid_members_message(pointer, &alternatives));
    };
    if set.next().is_some() {
        return None;
    }
    // A member that carries no union of its own ends the walk: there is no further position
    // inside it where a choice could be missing.
    let nested = union.nested.iter().find(|nested| nested.member == *only)?;
    unset_union(
        stated.get(*only)?,
        nested.carries,
        &format!("{pointer}/{only}"),
    )
}

#[cfg(test)]
mod tests {
    //! What a wire test cannot see: that the unions above are the model's, that every union
    //! an input of this surface reaches is covered, and that every member name the table
    //! itself spells is a member the model declares.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acm-certificatemanager.json"
    );

    /// How an inventory operation of this model is named, as
    /// [`super::super::inventory_refusals`] files that surface's membership.
    const INVENTORY: &str = "Inventory";

    /// The model as it ships beside this crate.
    fn model() -> serde_json::Value {
        let text = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        serde_json::from_str(&text).expect("the model that generated this crate is JSON")
    }

    /// Every member name the model declares on the union `name`, in declaration order.
    fn modelled_members(model: &serde_json::Value, name: &str) -> Vec<String> {
        let shape = &model["shapes"][format!("com.amazonaws.acm#{name}")];
        assert_eq!(
            shape["type"], "union",
            "case {name:?}: the table names a union of the model"
        );
        shape["members"]
            .as_object()
            .expect("a union declares members")
            .keys()
            .cloned()
            .collect()
    }

    /// Every union shape reachable from the shape `shape`, each visited once.
    fn reachable_unions(
        shapes: &serde_json::Map<String, serde_json::Value>,
        shape: &str,
        seen: &mut Vec<String>,
        unions: &mut Vec<String>,
    ) {
        if seen.iter().any(|visited| visited == shape) {
            return;
        }
        seen.push(shape.to_string());
        let Some(declared) = shapes.get(shape) else {
            return;
        };
        if declared["type"] == "union" {
            if let Some(name) = shape.split('#').nth(1) {
                unions.push(name.to_string());
            }
        }
        let mut targets: Vec<&str> = Vec::new();
        if let Some(members) = declared["members"].as_object() {
            targets.extend(members.values().filter_map(|member| member["target"].as_str()));
        }
        for step in ["member", "key", "value"] {
            targets.extend(declared[step]["target"].as_str());
        }
        for target in targets {
            reachable_unions(shapes, target, seen, unions);
        }
    }

    /// The input shape of the operation `operation`, as the model names it.
    fn input_of(model: &serde_json::Value, operation: &str) -> Option<String> {
        model["shapes"][format!("com.amazonaws.acm#{operation}")]["input"]["target"]
            .as_str()
            .map(str::to_string)
    }

    /// RULE: the schema each row carries is its union's own, with the model's members in the
    /// model's declaration order — which is the order a report lists the alternatives in.
    #[test]
    fn every_union_states_the_modelled_members_in_order() {
        let model = model();
        for union in UNIONS {
            let name = union.schema.shape_id().shape_name();
            let declared = modelled_members(&model, name);
            let listed: Vec<String> = alternatives_of(union.schema)
                .into_iter()
                .map(str::to_string)
                .collect();
            assert_eq!(
                listed, declared,
                "case {name:?}: expected the modelled members in declaration order, got {listed:?}"
            );
        }
    }

    /// RULE: every union an INVENTORY operation's input reaches is covered, so no position
    /// of that surface is left reporting the reader's own sentence.
    ///
    /// The operations come from the MODEL rather than from the table, so an inventory
    /// operation whose input reaches a union and that is missing from [`UNION_POSITIONS`]
    /// fails here. The operations of the other surfaces are deliberately absent: ACM words
    /// the same defect differently for them (see the module header).
    #[test]
    fn every_union_an_inventory_input_reaches_is_covered() {
        let model = model();
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut covered = 0usize;
        for (id, shape) in shapes {
            let Some(name) = id.split('#').nth(1) else {
                continue;
            };
            if shape["type"] != "operation" || !name.contains(INVENTORY) {
                continue;
            }
            let Some(input) = input_of(&model, name) else {
                continue;
            };
            let mut seen: Vec<String> = Vec::new();
            let mut unions: Vec<String> = Vec::new();
            reachable_unions(shapes, &input, &mut seen, &mut unions);
            if unions.is_empty() {
                continue;
            }
            covered += 1;
            assert!(
                UNION_POSITIONS.iter().any(|(served, _)| *served == name),
                "case {name:?}: an inventory operation whose input reaches a union must be \
                 served through this module, got the covered set \
                 {:?}",
                UNION_POSITIONS
                    .iter()
                    .map(|(served, _)| *served)
                    .collect::<Vec<&str>>()
            );
            for union_name in unions {
                assert!(
                    union(&union_name).is_some(),
                    "case {name:?}: the union {union_name:?} of its input must be covered"
                );
            }
        }
        assert!(
            covered > 1,
            "case setup: the model must declare inventory operations whose input reaches a \
             union, got {covered}"
        );
    }

    /// RULE: every member name the table itself spells — the top-level position of an
    /// operation and a member that nests — is a member the model declares at that position,
    /// so a typo cannot leave a position unwalked.
    #[test]
    fn every_member_the_table_names_is_the_models_own() {
        let model = model();
        for (operation, positions) in UNION_POSITIONS {
            let input = input_of(&model, operation)
                .unwrap_or_else(|| panic!("case {operation:?}: the operation declares an input"));
            let members = model["shapes"][&input]["members"]
                .as_object()
                .unwrap_or_else(|| panic!("case {operation:?}: its input declares members"));
            for position in *positions {
                assert!(
                    members.contains_key(position.member),
                    "case {operation:?}: {:?} must be a member of {input}",
                    position.member
                );
            }
        }
        for union in UNIONS {
            let name = union.schema.shape_id().shape_name();
            let declared = modelled_members(&model, name);
            for nested in union.nested {
                assert!(
                    declared.iter().any(|member| member == nested.member),
                    "case {name:?}: the nesting row {:?} must be a member of that union",
                    nested.member
                );
            }
        }
    }

    /// RULE: the alternatives are listed as a sentence lists a choice — commas between all
    /// but the last, `or` before it — whatever the union's size.
    #[test]
    fn the_alternatives_read_as_a_choice() {
        // (case, the alternatives, the sentence's tail)
        let cases: [(&str, Vec<&str>, &str); 3] = [
            (
                "the aggregate request, six alternatives",
                alternatives_of(crate::ops::types::INVENTORY_AGGREGATE_REQUEST_SCHEMA),
                "Must set exactly one of ExpiryWindow, IssuanceType, Region, InUse, KeyAlgorithm \
                 or HighestFindingSeverity",
            ),
            (
                "a filter statement, four alternatives",
                alternatives_of(crate::ops::types::INVENTORY_FILTER_STATEMENT_SCHEMA),
                "Must set exactly one of And, Or, Not or Filter",
            ),
            (
                "one alternative, which needs no comma",
                vec!["Only"],
                "Must set exactly one of Only",
            ),
        ];
        for (case, alternatives, tail) in cases {
            let stated = invalid_members_message("/Pointer/0", &alternatives);
            assert_eq!(
                stated,
                format!("{INVALID_MEMBERS}/Pointer/0 {REQUIRED_FIELD_MISSING}: {tail}"),
                "case {case:?}: expected the invalid-members report, got {stated:?}"
            );
        }
    }
}
