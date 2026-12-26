// SPDX-License-Identifier: CC0-1.0

//! How every instant this service reports reaches the wire.
//!
//! The rule under test: a timestamp member whose model declares the `date-time` form is
//! written to the JSON wire as an RFC 3339 date-time STRING, never as the epoch-seconds
//! NUMBER the `restJson1` protocol defaults to. It holds for every operation that reports
//! an instant and every timestamp member of its output — a profile's and a profile entry's
//! `createdAt` and `updatedAt`, an extension release's `releasedAt` — because it is the
//! model's declaration that settles the form, not the operation.
//!
//! Two halves, so neither can pass on its own:
//!
//! * the MODEL half, which reads this crate's own model file and states that every
//!   timestamp it declares carries `date-time` — the fact that makes the rule apply to
//!   every member, rather than to the ones a list here happens to name;
//! * the WIRE half, which drives every operation of this service that SERVES an answer
//!   reporting an instant
//!   through the router and asserts each instant it answered is a date-time string a
//!   client's parser accepts. The answers span the operation kinds (create, read, listing,
//!   update) and both instant forms the service holds: a profile's and an entry's, minted
//!   from the clock and carrying a fractional second, and a release's, which falls on the
//!   second. The members searched for in each answer are the member NAMES the model
//!   declares as timestamps, so the wire half covers whatever the model declares rather
//!   than a list of pointers repeated here.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use ::aws_smithy_types::date_time::Format;
use ::aws_smithy_types::DateTime;

use crate::harness::{
    call, create_entry, create_profile, emulator, id_of, uri_label, SECRETS_EXTENSION,
};

/// This service's own Smithy model, as shipped in this crate: the source every expectation
/// about a member's declared form is read from.
fn model() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-cloudextensions-controlplane.json"
    );
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("read {path}: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("parse {path}: {error}"))
}

/// The `smithy.api#timestampFormat` a shape or a member declares, or `None` for one that
/// declares none.
fn declared_format(shape: &Value) -> Option<&str> {
    shape
        .get("traits")
        .and_then(|traits| traits.get("smithy.api#timestampFormat"))
        .and_then(Value::as_str)
}

/// RULE, read off the model rather than off a copied list: every timestamp this service
/// models carries the `date-time` form — on the timestamp shape itself and on each member
/// that targets it — and none carries another form.
///
/// This is what makes the wire half below a statement about the whole service: a model that
/// later gains an `epoch-seconds` member fails here, where the list of members under test
/// would otherwise go on passing while that member went out in the wrong form.
#[test]
fn every_timestamp_the_model_declares_carries_the_date_time_form() {
    let model = model();
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model must declare shapes");

    let timestamps: Vec<&String> = shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("timestamp"))
        .map(|(id, _)| id)
        .collect();
    assert!(
        !timestamps.is_empty(),
        "the model must declare at least one timestamp shape, found none"
    );
    for id in &timestamps {
        assert_eq!(
            declared_format(&shapes[*id]),
            Some("date-time"),
            "case {id:?}: a timestamp shape of this model declares the date-time form"
        );
    }

    let mut members = 0_usize;
    for (id, shape) in shapes {
        let Some(declared) = shape.get("members").and_then(Value::as_object) else {
            continue;
        };
        for (name, member) in declared {
            let target = member
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !timestamps.iter().any(|id| id.as_str() == target) {
                continue;
            }
            members += 1;
            let format = declared_format(member).or_else(|| declared_format(&shapes[target]));
            assert_eq!(
                format,
                Some("date-time"),
                "case {id}${name}: a member targeting a timestamp carries the date-time form"
            );
        }
    }
    assert!(
        members > 0,
        "the model must declare at least one timestamp member, found none"
    );
}

/// Every member NAME this model declares as a timestamp — a profile's and an entry's
/// `createdAt` and `updatedAt`, a release's `releasedAt` — read off the model rather than
/// listed here, so an answer is searched for the instants the model says it can carry and a
/// member the model later adds is covered without a row being added for it.
fn timestamp_member_names(model: &Value) -> BTreeSet<String> {
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model must declare shapes");
    let timestamps: BTreeSet<&str> = shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("timestamp"))
        .map(|(id, _)| id.as_str())
        .collect();
    let names: BTreeSet<String> = shapes
        .values()
        .filter_map(|shape| shape.get("members").and_then(Value::as_object))
        .flat_map(|members| members.iter())
        .filter(|(_, member)| {
            member
                .get("target")
                .and_then(Value::as_str)
                .is_some_and(|target| timestamps.contains(target))
        })
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !names.is_empty(),
        "the model must declare at least one timestamp member, found none"
    );
    names
}

/// One timestamp member of one answer: where it came from, and the value it carried.
struct Instant {
    /// The case this row names, reported by every assertion about it.
    case: String,
    /// The member's JSON value, as the answer carried it.
    value: Value,
}

/// Every instant `body` carries at a member the model declares a timestamp, at any depth —
/// an answer's own member, a member of a listing's item — each named for the operation
/// `case` and the path the member sits at.
///
/// The search is by member name over the whole answer rather than by a pointer per output
/// shape, so an operation is covered by driving it; the free-form `settings` documents these
/// cases submit carry no member of such a name, so nothing but a modelled instant is found.
fn instants(case: &str, body: &Value, names: &BTreeSet<String>) -> Vec<Instant> {
    fn walk(path: &str, node: &Value, names: &BTreeSet<String>, found: &mut Vec<Instant>) {
        match node {
            Value::Object(members) => {
                for (name, value) in members {
                    let member = format!("{path}.{name}");
                    if names.contains(name.as_str()) {
                        found.push(Instant {
                            case: member.clone(),
                            value: value.clone(),
                        });
                    }
                    walk(&member, value, names, found);
                }
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    walk(&format!("{path}[{index}]"), item, names, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(case, body, names, &mut found);
    found
}

/// RULE over the wire: every instant this service reports is an RFC 3339 date-time string a
/// client's own date-time parser reads, and never a JSON number.
///
/// The answers are every operation this service SERVES that reports an instant — the
/// profile write and read paths, the entry create and read paths, their listings, and the
/// published catalog's three reads — so no operation's projection can go out in the
/// protocol's epoch-seconds default while the others are correct. (`UpdateProfileEntry` is
/// still scaffolded, so it answers no projection to assert about yet; it joins these rows
/// when its own issue implements it.) Both instant forms the service holds are covered:
/// the profile and entry stamps, minted from the clock and carrying a fractional second, and
/// an extension release's `releasedAt`, which the catalog publishes on the second.
#[tokio::test]
async fn every_reported_instant_is_an_iso_8601_date_time_string() {
    let names = timestamp_member_names(&model());
    let router = emulator();

    let created = create_profile(&router, "stamped-profile").await;
    let profile = id_of(&created);
    let (_, read) = call(&router, "GET", &format!("/profiles/{profile}"), None).await;
    let (_, listed) = call(&router, "GET", "/profiles", None).await;
    let (_, updated) = call(
        &router,
        "PATCH",
        &format!("/profiles/{profile}"),
        Some(&json!({ "description": "a described profile" })),
    )
    .await;
    let (_, entry) = create_entry(&router, &profile, SECRETS_EXTENSION, json!({})).await;
    let entry_id = id_of(&entry);
    let (_, read_entry) = call(
        &router,
        "GET",
        &format!("/profiles/{profile}/entries/{entry_id}"),
        None,
    )
    .await;
    let (_, listed_entries) = call(
        &router,
        "GET",
        &format!("/profiles/{profile}/entries"),
        None,
    )
    .await;
    let extension = uri_label(SECRETS_EXTENSION);
    let (_, extensions) = call(&router, "GET", "/extensions", None).await;
    let (_, read_extension) = call(&router, "GET", &format!("/extensions/{extension}"), None).await;
    let (_, versions) = call(
        &router,
        "GET",
        &format!("/extensions/{extension}/versions"),
        None,
    )
    .await;

    let answers = [
        ("CreateProfile", created),
        ("GetProfile", read),
        ("ListProfiles", listed),
        ("UpdateProfile", updated),
        ("CreateProfileEntry", entry),
        ("GetProfileEntry", read_entry),
        ("ListProfileEntries", listed_entries),
        ("ListExtensions", extensions),
        ("GetExtension", read_extension),
        ("ListExtensionVersions", versions),
    ];

    for (case, body) in answers {
        let rows = instants(case, &body, &names);
        assert!(
            !rows.is_empty(),
            "case {case:?}: this answer reports an instant, found none in {body}"
        );
        for Instant { case, value } in rows {
            let text = match &value {
                Value::String(text) => text.clone(),
                other => panic!(
                    "case {case:?}: a date-time member is a JSON string, got {other} \
                     (a number is the protocol's epoch-seconds default, which no client of a \
                     date-time member parses)"
                ),
            };
            let parsed = DateTime::from_str(&text, Format::DateTime);
            assert!(
                parsed.is_ok(),
                "case {case:?}: expected an RFC 3339 date-time, got {text:?} ({parsed:?})"
            );
            assert!(
                text.ends_with('Z'),
                "case {case:?}: a date-time this service reports is stated in UTC, got {text:?}"
            );
        }
    }
}

/// RULE: `updatedAt` is "equal to createdAt until the first update", and an update moves it
/// forward — an ordering the date-time form has to preserve, since it is the text a client
/// compares.
///
/// The row that would catch a rendering whose width changes with the instant: two stamps of
/// one answer are comparable as the instants they name, whichever of them falls on a second
/// boundary.
#[tokio::test]
async fn a_date_time_orders_as_the_instant_it_names() {
    let router = emulator();
    let created = create_profile(&router, "ordered-profile").await;
    let id = id_of(&created);
    assert_eq!(
        instant(&created, "createdAt"),
        instant(&created, "updatedAt"),
        "a created profile has not been updated yet, got {created}"
    );

    let (status, updated) = call(
        &router,
        "PATCH",
        &format!("/profiles/{id}"),
        Some(&json!({ "description": "edited description" })),
    )
    .await;
    assert_eq!(status, 200, "the update answered {updated}");
    let created_at = instant(&updated, "createdAt");
    let updated_at = instant(&updated, "updatedAt");
    assert!(
        updated_at >= created_at,
        "updatedAt must not precede createdAt, got {updated_at:?} against {created_at:?}"
    );
    assert_eq!(
        instant(&created, "createdAt"),
        created_at,
        "an update does not move createdAt, got {updated}"
    );
}

/// The instant the `member` of `body` names, as the pair that orders chronologically. A
/// member that is not a date-time string fails here rather than comparing as nothing.
fn instant(body: &Value, member: &str) -> (i64, u32) {
    let text = body[member]
        .as_str()
        .unwrap_or_else(|| panic!("{member} must be a date-time string, got {body}"));
    let parsed = DateTime::from_str(text, Format::DateTime)
        .unwrap_or_else(|error| panic!("{member} must be an RFC 3339 date-time: {error}"));
    (parsed.secs(), parsed.subsec_nanos())
}
