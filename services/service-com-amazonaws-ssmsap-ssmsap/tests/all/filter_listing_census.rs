// SPDX-License-Identifier: CC0-1.0

//! WHICH listings the one shared `Filters` rule governs, checked against the shipped
//! Smithy model.
//!
//! Every wire case goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint validation, the handler and the response serialization all run exactly as
//! they do in the emulator binary; the in-crate cases drive the one validation those
//! listings share, because a filter list past the modelled bound never reaches a handler
//! over the wire.
//!
//! RULE under test: the shared filter validation governs EVERY listing whose input the
//! model gives a `Filters` member — no more and no fewer — each with its own
//! `Filter$Name` catalogue and all of them under the same modelled bounds, so the crate's
//! census of listings-and-catalogues is exactly that model-derived set and a listing is
//! never left out of the shared rule.
//!
//! The rows span what the rule generalises over: every operation the model declares, so
//! the census is checked both for a listing it omits and for one it names that the model
//! does not make filtered; each listing of the census crossed with a name of its own
//! catalogue, a name of another listing's catalogue it does not carry, and a name no
//! shape of this service carries; and each of the three shared bounds at its limit and
//! one past it, for every listing of the census.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use service_com_amazonaws_ssmsap_ssmsap::ops::types::Filter;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    validate_filters, FilterOperators, FILTER_NAME_CATALOGUES, FILTER_NAME_MAX_LENGTH,
    FILTER_OPERATOR_EQUALS, FILTER_VALUE_MAX_LENGTH, MAX_FILTERS,
};

use crate::application_lifecycle::Emulator;
use crate::filter_operator_model_contract::{model, NAMESPACE};
use crate::filter_validation::{filter, listings};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The list shape every `Filters` member of this service targets, so one set of bounds
/// governs all of them (`smithy_query(query="shape", shape="FilterList")`).
const FILTER_LIST: &str = "FilterList";

/// A `Filter$Name` no shape of this service carries.
const UNKNOWN_NAME: &str = "NotAMember";

/// A `Filter$Value` inside the modelled length bound; what a filter selects is another
/// suite's rule, so every row here carries the same value.
const VALUE: &str = "alpha";

/// Every input shape the model gives a `Filters` member, read off the operations this
/// service binds — the set the shared rule must govern, derived from the model rather
/// than written out beside the assertion.
fn filtered_inputs(model: &Value) -> BTreeMap<String, String> {
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the shipped model declares shapes");

    let mut filtered = BTreeMap::new();
    for (id, shape) in shapes {
        if shape.get("type").and_then(Value::as_str) != Some("operation")
            || !id.starts_with(&format!("{NAMESPACE}#"))
        {
            continue;
        }
        let Some(input) = shape
            .get("input")
            .and_then(|input| input.get("target"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let Some(members) = shapes
            .get(input)
            .and_then(|input| input.get("members"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        let Some(filters) = members.get("Filters") else {
            continue;
        };
        let target = filters
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or_default();
        filtered.insert(short_name(input).to_string(), short_name(target).to_string());
    }
    filtered
}

/// A shape id without its namespace.
fn short_name(shape_id: &str) -> &str {
    shape_id.rsplit('#').next().unwrap_or(shape_id)
}

/// One filter carrying `name`, with a value inside the bound and an operator every
/// listing of this service offers.
fn usable(name: &str) -> Filter {
    Filter {
        name: name.to_string(),
        value: VALUE.to_string(),
        operator: FILTER_OPERATOR_EQUALS.to_string(),
    }
}

/// RULE: the crate's census of filtered listings is exactly the set of inputs the MODEL
/// gives a `Filters` member — so a listing the model makes filtered cannot be missing
/// from the shared rule, and the census cannot name one the model leaves unfiltered.
#[test]
fn the_census_names_every_listing_the_model_gives_a_filters_member() {
    let model = model();
    let modelled = filtered_inputs(&model);

    let census: BTreeSet<String> = FILTER_NAME_CATALOGUES
        .iter()
        .map(|(input_shape, _)| (*input_shape).to_string())
        .collect();
    let expected: BTreeSet<String> = modelled.keys().cloned().collect();
    assert_eq!(
        census, expected,
        "case \"the census\": expected a row for every input the model gives a Filters \
         member ({expected:?}), got {census:?}"
    );
    assert_eq!(
        census.len(),
        FILTER_NAME_CATALOGUES.len(),
        "case \"the census\": each listing is named once, got {FILTER_NAME_CATALOGUES:?}"
    );

    // One `FilterList` for all of them, which is why one set of bounds governs every
    // listing of the census rather than one listing's requests.
    for (input_shape, target) in &modelled {
        assert_eq!(
            target, FILTER_LIST,
            "case {input_shape:?}: expected its Filters member to target {FILTER_LIST}, got \
             {target:?}"
        );
    }

    // Every row carries a catalogue of names, so no listing reaches the shared rule with
    // nothing it can filter by.
    for (input_shape, catalogue) in FILTER_NAME_CATALOGUES {
        assert!(
            !catalogue.is_empty(),
            "case {input_shape:?}: a filtered listing filters by at least one name, got \
             {catalogue:?}"
        );
        for name in *catalogue {
            assert!(
                name.chars().count() <= FILTER_NAME_MAX_LENGTH,
                "case {input_shape:?}: {name:?} must be a name a request can carry, at most \
                 {FILTER_NAME_MAX_LENGTH} characters, got {}",
                name.chars().count()
            );
        }
    }
}

/// RULE: the three bounds the shared validation enforces are bounds on a request to ANY
/// listing of the census, not on one listing's — so each of them is accepted at its limit
/// and refused one past it, with the same wording, whichever listing's catalogue is
/// passed.
#[test]
fn the_shared_bounds_govern_every_listing_of_the_census() {
    for (input_shape, catalogue) in FILTER_NAME_CATALOGUES {
        let name = catalogue.first().expect("a listing filters by a name");

        // The operator every listing of this service offers, so what each row below
        // checks is the BOUND rather than the operator.
        // As many filters as the model's FilterList admits: accepted.
        let at_limit: Vec<Filter> = (0..MAX_FILTERS).map(|_| usable(name)).collect();
        assert!(
            validate_filters(&at_limit, FilterOperators::Modelled, catalogue).is_ok(),
            "case {input_shape:?}: {MAX_FILTERS} filters are within the modelled bound, so \
             they are accepted"
        );

        // One filter past it: refused, with the count the request carried.
        let past_limit: Vec<Filter> = (0..=MAX_FILTERS).map(|_| usable(name)).collect();
        let refusal = validate_filters(&past_limit, FilterOperators::Modelled, catalogue)
            .expect_err("a filter list past the bound is refused")
            .message
            .unwrap_or_default();
        let expected = format!(
            "Filters holds at most {MAX_FILTERS} filters, but {} were given",
            past_limit.len()
        );
        assert_eq!(
            refusal, expected,
            "case {input_shape:?}: expected {expected:?}, got {refusal:?}"
        );

        // The two length bounds, at the limit and one past it.
        for (member, bound, wording) in [
            ("Filter$Name", FILTER_NAME_MAX_LENGTH, "Filter Name"),
            ("Filter$Value", FILTER_VALUE_MAX_LENGTH, "Filter Value"),
        ] {
            let case = format!("{input_shape} {member}");
            let at_bound = "n".repeat(bound);
            let past_bound = "n".repeat(bound + 1);
            for (text, past) in [(at_bound, false), (past_bound, true)] {
                let mut row = usable(name);
                if wording == "Filter Name" {
                    row.name = text.clone();
                } else {
                    row.value = text.clone();
                }
                let outcome = validate_filters(
                    std::slice::from_ref(&row),
                    FilterOperators::Modelled,
                    catalogue,
                );
                let refusal = outcome.err().map(|error| error.message.unwrap_or_default());
                let expected = if past {
                    // Past the bound: the length refusal, before the catalogue is read.
                    Some(format!(
                        "{wording} is at most {bound} characters, but {} were given",
                        text.chars().count()
                    ))
                } else if wording == "Filter Name" {
                    // At the bound: past the length check, so the name is read against
                    // this listing's own catalogue.
                    Some(format!(
                        "Filter Name must be one of {}, but was {text}",
                        catalogue.join(", ")
                    ))
                } else {
                    None
                };
                assert_eq!(
                    refusal, expected,
                    "case {case:?}: expected {expected:?}, got {refusal:?}"
                );
            }
        }
    }
}

/// RULE: every listing of the census really serves filters over the wire, applying its
/// OWN catalogue through the shared validation — a name of its catalogue is served, and a
/// name another listing of the census filters by, or one no shape carries, is refused as
/// `ValidationException` (HTTP 400) naming the catalogue that listing could have used.
#[tokio::test]
async fn every_listing_of_the_census_applies_its_own_catalogue_over_the_wire() {
    let emulator = Emulator::new();
    let listings = listings(&emulator).await;

    // The harness drives one operation per census row, so the wire cases below really do
    // cover every listing the shared rule governs.
    let driven: BTreeSet<String> = listings
        .iter()
        .map(|listing| format!("{}Input", listing.label))
        .collect();
    let census: BTreeSet<String> = FILTER_NAME_CATALOGUES
        .iter()
        .map(|(input_shape, _)| (*input_shape).to_string())
        .collect();
    assert_eq!(
        driven, census,
        "case \"the wire rows\": expected one operation per census row ({census:?}), got \
         {driven:?}"
    );

    for listing in &listings {
        let input = format!("{}Input", listing.label);
        let row = FILTER_NAME_CATALOGUES
            .iter()
            .find(|row| row.0 == input)
            .unwrap_or_else(|| panic!("case {:?}: the census names it", listing.label));
        assert_eq!(
            listing.names, row.1,
            "case {:?}: expected it to filter by its census catalogue {:?}, got {:?}",
            listing.label, row.1, listing.names
        );

        for name in row.1 {
            let case = format!("{} {name}", listing.label);
            let reply = emulator
                .send(
                    listing.path,
                    listing.body(vec![filter(name, FILTER_OPERATOR_EQUALS)]),
                )
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a name of its own catalogue is served, got {}: {:?}",
                reply.status, reply.body
            );
        }

        // A name another listing of the census filters by, and one no shape carries: both
        // refused by the shared rule, naming this listing's catalogue.
        let foreign: Vec<String> = FILTER_NAME_CATALOGUES
            .iter()
            .flat_map(|entry| entry.1.iter().copied())
            .filter(|name| !row.1.contains(name))
            .map(str::to_string)
            .chain(std::iter::once(UNKNOWN_NAME.to_string()))
            .collect();
        assert!(
            foreign.len() > 1,
            "case {:?}: another listing of the census filters by a name it does not, got \
             {foreign:?}",
            listing.label
        );
        for name in foreign {
            let case = format!("{} {name}", listing.label);
            let reply = emulator
                .send(
                    listing.path,
                    listing.body(vec![filter(&name, FILTER_OPERATOR_EQUALS)]),
                )
                .await;
            assert_eq!(
                reply.status, 400,
                "case {case:?}: expected 400, got {}: {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.code(),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
            );
            let actual = message(&reply);
            let expected = listing.name_refusal(&name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
