// SPDX-License-Identifier: CC0-1.0

//! The schema `ops::types` exports for a shape that carries a `@timestampFormat` member.
//!
//! The rule under test: for every shape this service exports, each member the MODEL points
//! at a `timestamp` shape carrying `@timestampFormat("date-time")` reports that format on
//! the member schema the codec reads, so the instant goes onto the restJson1 wire as the
//! modelled RFC 3339 string instead of the protocol default (epoch seconds).
//! `tests/all/created_metadata_wire_form.rs` pins the wire form an answer carries; this
//! suite pins the schema BEHIND it, which is what decides that form for every path — the
//! answers this service already serves and any later one.
//!
//! Both the shapes and the members come from the model file at test time, not from a list
//! written here, so this fails if a model update points a new member at the dated timestamp
//! shape without the hand-written declaration following it.
//!
//! Why the schema can be the wrong one: `shared_types` is rendered from the model, and
//! `#[smithy_macros::smithy(shape = ...)]` emits member schemas with no timestamp format at
//! all, so every shape with such a member is declared by hand in
//! `src/ops/types/dated_shared_types.rs` instead — beside the rendered twin a model update
//! writes back into `shared_types`. This asserts that the declaration `ops::types` exports
//! is the one carrying the format.

use std::collections::BTreeSet;

use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::{Schema, ShapeType};
use serde_json::{Map, Value};
use service_com_amazonaws_emrcontainers_awschicagowebservice::ops::types;

/// The model every shape of this crate is declared from.
const MODEL: &str = "smithy-model/com-amazonaws-emrcontainers-awschicagowebservice.json";

/// The namespace every shape of this service sits in.
const NAMESPACE: &str = "com.amazonaws.emrcontainers";

/// The `shapes` object of this crate's model, keyed by shape id.
fn model_shapes() -> Map<String, Value> {
    let path = format!("{}/{MODEL}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("the model file {path} reads back: {error}"));
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("the model file {path} parses: {error}"));
    parsed["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("the model file {path} declares shapes"))
        .clone()
}

/// The member names of `local` the model points at a `timestamp` shape carrying
/// `@timestampFormat("date-time")`.
///
/// The target shape is resolved through the model rather than assumed: the trait sits on
/// the TARGET (`Date`), which is why the rendered member schema can end up without it.
fn date_time_members(shapes: &Map<String, Value>, local: &str) -> BTreeSet<String> {
    let shape_id = format!("{NAMESPACE}#{local}");
    let shape = shapes
        .get(&shape_id)
        .unwrap_or_else(|| panic!("{shape_id}: the model declares this shape"));
    let Some(members) = shape["members"].as_object() else {
        return BTreeSet::new();
    };
    members
        .iter()
        .filter(|(_, member)| {
            let Some(target) = member["target"].as_str() else {
                return false;
            };
            // A target outside this namespace is a prelude shape, which no `Date` is.
            shapes.get(target).is_some_and(|target| {
                target["type"] == "timestamp"
                    && target["traits"]["smithy.api#timestampFormat"] == "date-time"
            })
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// The names of the members of `schema` whose schema reports `ShapeType::Timestamp`.
fn timestamp_members(schema: &Schema) -> BTreeSet<String> {
    schema
        .members()
        .iter()
        .filter(|member| matches!(member.shape_type(), ShapeType::Timestamp))
        .map(|member| {
            member
                .member_name()
                .unwrap_or_else(|| panic!("a member schema of {schema:?} carries no member name"))
                .to_string()
        })
        .collect()
}

/// Every shape `ops::types` exports whose model declaration carries a dated member, each
/// with the schema the codec reads for it.
///
/// Source: the shapes `src/ops/types/dated_shared_types.rs` declares. The assertion below
/// checks this list against the model, so a shape the model dates and this list omits
/// fails the first test here rather than going unnoticed.
fn dated_shapes() -> Vec<(&'static str, &'static Schema)> {
    vec![
        ("JobRun", types::JOB_RUN_SCHEMA),
        ("JobTemplate", types::JOB_TEMPLATE_SCHEMA),
        ("Endpoint", types::ENDPOINT_SCHEMA),
        (
            "SecurityConfiguration",
            types::SECURITY_CONFIGURATION_SCHEMA,
        ),
        ("VirtualCluster", types::VIRTUAL_CLUSTER_SCHEMA),
    ]
}

/// Every shape of the model that has at least one `date-time` member, so the table above
/// cannot quietly stop covering one.
#[test]
fn every_shape_the_model_dates_is_one_this_suite_covers() {
    let shapes = model_shapes();
    let covered: BTreeSet<&str> = dated_shapes().into_iter().map(|(local, _)| local).collect();

    for (shape_id, shape) in &shapes {
        if shape["type"] != "structure" {
            continue;
        }
        let Some(local) = shape_id.strip_prefix(&format!("{NAMESPACE}#")) else {
            continue;
        };
        let dated = date_time_members(&shapes, local);
        if dated.is_empty() {
            continue;
        }
        // An operation's own input/output shape carries its dated members too; those are
        // declared in the per-operation modules, each covered where the operation is
        // tested. This suite is about the shapes MORE THAN ONE operation reaches.
        if local.ends_with("Request") || local.ends_with("Response") {
            continue;
        }
        assert!(
            covered.contains(local),
            "the model dates {local}'s {dated:?}, which no row of this suite covers"
        );
    }
    assert_eq!(
        covered.len(),
        5,
        "the table lists {} shapes, expected the five shared dated ones",
        covered.len()
    );
}

/// The rule: the schema `ops::types` exports for a dated shape reports `date-time` on
/// exactly the members the model dates.
#[test]
fn a_dated_member_reports_the_modelled_timestamp_format() {
    let shapes = model_shapes();

    for (local, schema) in dated_shapes() {
        let declared = date_time_members(&shapes, local);
        assert!(
            !declared.is_empty(),
            "case {local:?}: the model dates no member of this shape, so the row proves nothing"
        );

        // The schema reports a timestamp member for each one the model dates, and for no
        // other member: a hand-written declaration that fell behind a model update shows
        // up here as the difference between the two sets.
        let reported = timestamp_members(schema);
        assert_eq!(
            reported, declared,
            "case {local:?}: the exported schema's timestamp members are {reported:?}, the \
             model dates {declared:?}"
        );

        for member in schema.members() {
            if !matches!(member.shape_type(), ShapeType::Timestamp) {
                continue;
            }
            let name = member.member_name().unwrap_or_default();
            let format = member.timestamp_format().map(|trait_| trait_.format());
            assert!(
                matches!(format, Some(TimestampFormat::DateTime)),
                "case {local:?}: member {name:?} reports {format:?}, so it would go onto the \
                 wire in the protocol's default form instead of the modelled date-time one"
            );
        }
    }
}
