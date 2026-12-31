// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a catalog search's LIST MEMBERS broke, refused the way
//! savingsplans refuses it: at the list member, quoting the whole list the request
//! sent, and requiring what that member is held to.
//!
//! ## The rule
//!
//! The validator the live service runs in front of its two catalog searches states a
//! constraint broken by a list member's ELEMENTS at the LIST MEMBER: the clause quotes
//! the whole list that member carried, rendered the way a list renders, and states the
//! member path rooted at [`CATALOG_ROOT`]. So one request is ONE validation error per
//! offending member, whichever constraint was broken and however many entries broke
//! it.
//!
//! What that clause REQUIRES depends on what the member is held to.
//!
//! ## A dimension of the catalog
//!
//! The two searches narrow their answers by the dimensions the rate card is
//! keyed by — the SERVICE a line item bills under (`serviceCodes`, which both
//! searches carry) and the PRODUCT it prices (`products`) — and the service holds
//! those members to the set of values its catalog names rather than to the element
//! shape's own constraints. A value that set does not hold is therefore ONE
//! validation error about the MEMBER, whichever constraint of the element shape it
//! happened to break, and the clause requires the accepted value set.
//!
//! So an unlisted service code, a product spelled in the wrong case, a code carrying
//! a character the member's expression excludes and one past its length maximum are
//! all answered with the same sentence — the one that tells a caller which values the
//! search accepts — and a list with two offending entries is one validation error
//! rather than two.
//!
//! ## Every other list member of the same two searches
//!
//! Every other list member is held to its ELEMENT SHAPE's declared constraints, and the
//! clause nests that shape's WHOLE set rather than the one constraint the value
//! happened to break (`Member must satisfy constraint: [ … ]`,
//! [`service_common::validation_message::element_set_requirement`]). So a usage type
//! carrying a character its expression excludes is answered with the member's length
//! bounds and its expression together.
//!
//! An enumerated element shape's accepted values are listed there the way the
//! validator walks its own table of them
//! ([`service_common::validation_message::hashed_enum_order`]) rather than in the
//! order the model declares them.
//!
//! The value half is the list that member carried, as the request sent it. A list the
//! collecting walk holds no rendering of — one of NUMBERS, whose elements are not the
//! caller's own bytes — is stated without one, and so is a member the model marks
//! `@sensitive`, whose value the validating walk withheld: that is the valueless form
//! every collection clause with nothing to quote takes
//! ([`service_common::validation_message::collection_clause`]).
//!
//! ## What it does NOT change
//!
//! Every member of every OTHER operation keeps the wording the service already
//! states, and so does a violation these two searches report anywhere but at a list
//! element: the framework's constraint walk reports a violation at the ELEMENT it
//! found it on (`<member>.<1-based position>.member`, quoting that one element) or at
//! the member inside a structure element (`filters.<position>.member.name`), and this
//! service roots that path at the request object. Nothing here re-checks anything
//! either: the violations are the framework's own, so a request it admits is never
//! refused by this, and both the dimension's value set and an element shape's
//! constraint set are read off the MODEL rather than listed again here.

use std::collections::{HashMap, HashSet};

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use service_common::validation::list_of_element;
use service_common::validation_message::{
    collection_clause, element_constraint_set, element_set_requirement, envelope_over,
    hashed_enum_order, requirement,
};
use smithy_server_runtime::Operation;

/// The object a clause about a catalog dimension roots its member path at.
///
/// Recorded behaviour of the live service, which no model records: a clause about one
/// of these members names the member from this object inwards
/// (`baseRequest.serviceCodes`), where every other clause of this service names it
/// from the one [`super::REQUEST_ROOT`] states. The two validators the live service
/// runs in front of these operations spell their roots differently, and this is the
/// one that holds the catalog dimensions.
const CATALOG_ROOT: &str = "baseRequest";

/// The member naming the SERVICE a line item bills under, on both catalog searches.
const SERVICE_CODES: &str = "serviceCodes";

/// The member naming the PRODUCT a rate prices, on the rate search.
const PRODUCTS: &str = "products";

/// The catalog dimensions the operation `key` names holds, or nothing for an
/// operation that is not a catalog search.
///
/// The operation is recognised by its own wire name ([`Operation::NAME`]), so no
/// name is spelled twice; the operation TYPE is named with a placeholder engine,
/// because nothing here constructs one.
fn dimensions(key: &str) -> &'static [&'static str] {
    use crate::ops::describe_savings_plans_offering_rates::DescribeSavingsPlansOfferingRates;
    use crate::ops::describe_savings_plans_offerings::DescribeSavingsPlansOfferings;

    if key == <DescribeSavingsPlansOfferingRates<()> as Operation>::NAME {
        // The rate search is keyed by both dimensions: `SavingsPlanRateServiceCode`
        // and `SavingsPlanProductType`.
        return &[SERVICE_CODES, PRODUCTS];
    }
    if key == <DescribeSavingsPlansOfferings<()> as Operation>::NAME {
        // The offerings search names the service only; its `productType` is a single
        // enum member rather than a list, so no clause of this class can be about it.
        return &[SERVICE_CODES];
    }
    &[]
}

/// The input shape of the catalog search the operation `key` names, or nothing for an
/// operation that is not one — the shape a list member's ELEMENT constraints are read
/// off.
///
/// The same two operations [`dimensions`] recognises, recognised the same way (by
/// [`Operation::NAME`], so no name is spelled twice), because they are the two the
/// catalog validator sits in front of.
fn catalog_input_schema(key: &str) -> Option<&'static Schema> {
    use crate::ops::describe_savings_plans_offering_rates::DescribeSavingsPlansOfferingRates;
    use crate::ops::describe_savings_plans_offerings::DescribeSavingsPlansOfferings;

    if key == <DescribeSavingsPlansOfferingRates<()> as Operation>::NAME {
        return Some(crate::ops::types::DESCRIBE_SAVINGS_PLANS_OFFERING_RATES_INPUT_SCHEMA);
    }
    if key == <DescribeSavingsPlansOfferings<()> as Operation>::NAME {
        return Some(crate::ops::types::DESCRIBE_SAVINGS_PLANS_OFFERINGS_INPUT_SCHEMA);
    }
    None
}

/// The clause the catalog validator states for a constraint `member`'s ELEMENTS broke —
/// `None` for a member whose element shape the model declares no constraint on.
///
/// The whole set is nested, not the constraint that failed: the set comes off the
/// model ([`element_constraint_set`]) and the refusal carries only what the value
/// broke, so one entry breaking two of its shape's constraints and two entries
/// breaking one are the same single clause. `quoted` answers the value half, the whole
/// list that member carried.
fn element_set_clause(
    schema: &'static Schema,
    member: &str,
    quoted: Option<&str>,
) -> Option<String> {
    let requirements: Vec<String> = element_constraint_set(&[schema], member)?
        .into_iter()
        .map(stated_requirement)
        .collect();
    Some(collection_clause(
        &format!("{CATALOG_ROOT}.{member}"),
        quoted,
        &element_set_requirement(&requirements),
    ))
}

/// The list the member `path` names an element of, as the clause quotes it — `None`
/// where the collecting walk holds no rendering of it, and `None` for a violation whose
/// value the validating walk WITHHELD, which a clause this module states is no more
/// free to disclose than the framework's own is ([`rooted`] carries that mark through
/// untouched).
fn quoted_list<'s>(
    violation: &Violation,
    member: &str,
    submitted: &'s HashMap<String, String>,
) -> Option<&'s str> {
    if violation.sensitive {
        return None;
    }
    submitted.get(member).map(String::as_str)
}

/// One requirement sentence of a nested element set: the framework's own words
/// ([`requirement`]), with an enumerated shape's accepted values in the order the
/// validator holding them walks its own table of them.
///
/// A `@pattern` keeps the model's expression VERBATIM, anchors and all, which is how
/// this service quotes one everywhere ([`super::rooted_at_request`]).
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::EnumValue(values) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&values)
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )),
        other => requirement(other),
    }
}

/// The values a catalog dimension accepts, as the clause about it lists them.
///
/// Read off the RATE search's input schema for both searches, because that is where
/// the model closes each dimension: `serviceCodes` targets
/// `SavingsPlanRateServiceCodeList` there and `products`
/// `SavingsPlanProductTypeList`, each over an enumerated element shape, while the
/// offerings search's own `serviceCodes` targets a string shape the model constrains
/// by expression alone. The service accepts the same services through both searches,
/// so the one declared set answers for both — and reading it off the model keeps the
/// clause in step with the catalog instead of restating the values here.
fn accepted_value_set(member: &str) -> Option<Vec<String>> {
    element_constraint_set(
        &[crate::ops::types::DESCRIBE_SAVINGS_PLANS_OFFERING_RATES_INPUT_SCHEMA],
        member,
    )?
    .into_iter()
    .find_map(|kind| match kind {
        ViolationKind::EnumValue(values) => Some(values),
        _ => None,
    })
}

/// The dimension `path` names an element of, with the values that dimension accepts —
/// `None` for a path that names no list element, for a member that is not a dimension
/// of this operation, and for one the model closes no value set for.
fn dimension_of(dimensions: &[&'static str], path: &str) -> Option<(&'static str, Vec<String>)> {
    let collection = list_of_element(path)?;
    let member = dimensions
        .iter()
        .copied()
        .find(|member| *member == collection)?;
    Some((member, accepted_value_set(member)?))
}

/// `violation` with its member path rooted at `root`.
///
/// ONLY the path is restated: the requirement sentence, the echoed value and the
/// `@sensitive` mark stay the framework's own, so the two roots this service states
/// cannot drift in anything but the root itself.
pub(super) fn rooted(root: &str, violation: &Violation) -> Violation {
    Violation {
        path: if violation.path.is_empty() {
            root.to_owned()
        } else {
            format!("{root}.{}", violation.path)
        },
        kind: violation.kind.clone(),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    }
}

/// The violations and the message this service states for `violations` under the
/// operation `key`, or `None` when none of them is about a list member of a catalog
/// search — which leaves the service's other wording exactly as it is.
///
/// `submitted` are the lists the request carried, keyed by the member path the
/// validating walk reports each at and rendered the way AWS quotes a list-valued
/// member (`service_common::validation::refusing_violations_with_lists`): the value
/// half of a clause stated at a list member is that member's own value, which no
/// violation carries.
///
/// One request is ONE counted refusal: a clause about a list member is stated once
/// however many of that member's entries offend and however many of their shape's
/// constraints they break, and every other violation of the same request is counted in
/// the same envelope with the clause it earns today.
pub(super) fn stated(
    key: &str,
    violations: &[Violation],
    submitted: &HashMap<String, String>,
) -> Option<(Vec<Violation>, String)> {
    let dimensions = dimensions(key);
    let schema = catalog_input_schema(key);
    let mut restated: Vec<Violation> = Vec::with_capacity(violations.len());
    let mut clauses: Vec<String> = Vec::new();
    // An identical clause is stated once; recognised through a set rather than by
    // rescanning what is already collected, so the cost stays linear in the violation
    // count (which the collecting walk itself bounds).
    let mut said: HashSet<String> = HashSet::new();
    let mut about_a_list_member = false;
    for violation in violations {
        // A DIMENSION is held to the catalog's value set, so its clause is stated
        // first; every other list member of the same search is held to its element
        // shape's own set.
        let collapsed = match dimension_of(dimensions, &violation.path) {
            Some((member, accepted)) => Some(collection_clause(
                &format!("{CATALOG_ROOT}.{member}"),
                quoted_list(violation, member, submitted),
                // The requirement is the framework's own sentence for an enumerated
                // value set, so the one clause class this module words reads like
                // every other clause the tree states.
                &requirement(ViolationKind::EnumValue(accepted)),
            )),
            None => schema.zip(list_of_element(&violation.path)).and_then(
                |(schema, member)| {
                    // The member is resolved ONCE and answers both halves of the clause:
                    // the path it is stated at and the list it quotes.
                    let quoted = quoted_list(violation, member, submitted);
                    element_set_clause(schema, member, quoted)
                },
            ),
        };
        let root = if collapsed.is_some() {
            CATALOG_ROOT
        } else {
            super::REQUEST_ROOT
        };
        let stated = rooted(root, violation);
        about_a_list_member |= collapsed.is_some();
        let clause = collapsed.unwrap_or_else(|| stated.message());
        restated.push(stated);
        if said.insert(clause.clone()) {
            clauses.push(clause);
        }
    }
    if !about_a_list_member {
        return None;
    }
    Some((restated, envelope_over(&clauses)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the dimensions collected are the list members of the catalog searches
    /// that name a service or a product, and nothing else — so no other member's
    /// clause is reworded.
    #[test]
    fn the_dimensions_are_the_catalog_searchs_service_and_product_members() {
        let rows: [(&str, &[&str]); 4] = [
            (
                "DescribeSavingsPlansOfferingRates",
                &[SERVICE_CODES, PRODUCTS],
            ),
            ("DescribeSavingsPlansOfferings", &[SERVICE_CODES]),
            ("DescribeSavingsPlans", &[]),
            ("NotAnOperation", &[]),
        ];
        for (key, expected) in rows {
            let found = dimensions(key);
            assert_eq!(
                found, expected,
                "case {key:?}: expected the dimensions {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a dimension's accepted value set is the enumerated one the model closes
    /// for it, and a member the model closes none for has none.
    #[test]
    fn an_accepted_value_set_is_the_one_the_model_closes() {
        let services = accepted_value_set(SERVICE_CODES)
            .expect("the model closes the rate search's serviceCodes over an enum");
        let products = accepted_value_set(PRODUCTS)
            .expect("the model closes the rate search's products over an enum");
        // Spot values from each set, and one value each set must NOT hold: the
        // spellings the sibling dimension uses.
        assert!(
            services.contains(&"AWSLambda".to_string()) && !services.contains(&"Lambda".to_string()),
            "the service dimension lists the service codes, got {services:?}"
        );
        assert!(
            products.contains(&"Lambda".to_string()) && !products.contains(&"AWSLambda".to_string()),
            "the product dimension lists the product types, got {products:?}"
        );
        for (member, values) in [(SERVICE_CODES, &services), (PRODUCTS, &products)] {
            let unique: HashSet<&String> = values.iter().collect();
            assert_eq!(
                unique.len(),
                values.len(),
                "case {member:?}: the accepted set states each value once, got {values:?}"
            );
        }
        assert!(
            accepted_value_set("usageTypes").is_none(),
            "a member the model constrains by expression closes no value set"
        );
    }

    /// RULE: an element path of a dimension is recognised; a path naming the list
    /// itself, a nested list, another member's element or no element at all is not.
    #[test]
    fn only_a_dimensions_element_path_is_recognised() {
        let dimensions: &[&'static str] = &[SERVICE_CODES, PRODUCTS];
        let matched: [(&str, Option<&str>); 7] = [
            ("serviceCodes.1.member", Some(SERVICE_CODES)),
            ("products.12.member", Some(PRODUCTS)),
            ("serviceCodes", None),
            ("products.1", None),
            ("filters.1.values.1.member", None),
            ("usageTypes.1.member", None),
            ("", None),
        ];
        for (path, expected) in matched {
            let found = dimension_of(dimensions, path).map(|(member, _)| member);
            assert_eq!(
                found, expected,
                "case {path:?}: expected the dimension {expected:?}, got {found:?}"
            );
        }
    }
}
