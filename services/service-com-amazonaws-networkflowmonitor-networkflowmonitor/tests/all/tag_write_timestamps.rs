// SPDX-License-Identifier: CC0-1.0

//! What a TAG WRITE does to the record it writes to: `tags` is a member of the
//! stored record and of what a read of that record reports, so a `TagResource` or
//! `UntagResource` that leaves a different tag set behind CHANGED the record, and
//! the record's "last modified" timestamp names that change — while a write that
//! leaves the tag set as it was moves nothing.
//!
//! That is the same rule this service's records follow for every other change to
//! them (a resource-list edit through an update, and the provisioning transition
//! the clock owes), asserted here over a SET of inputs: every record type that
//! reports the timestamp (monitor, performance monitor), and a walk of tag writes
//! differing in operation, key count, whether the key was already carried and
//! whether the value differs — so no row is privileged. A scope reports no such
//! timestamp (`GetScope`'s output declares no `modifiedAt` member), which the last
//! test pins: a tag write there still lands, and there is nothing for it to move.
//!
//! The harness and the tag-plane calls are the ones `tests/all/harness.rs` and
//! `tests/all/resource_tags.rs` already own; nothing is dispatched twice.

use serde_json::{json, Value};

use crate::harness::{await_condition, Answer, Emulator};
use crate::resource_tags::{create, Kind, Resource};

/// The status a successful tag mutation answers with: its output declares no
/// members, so there is no content to report.
const NO_CONTENT: u16 = 204;

/// The tag set every walk below starts from, carried by the create.
fn created_with() -> Value {
    json!({ "env": "prod", "owner": "net" })
}

/// The call one step of the walk makes.
enum Call {
    /// `TagResource` with this map.
    Tag(Value),
    /// `UntagResource` with these keys.
    Untag(&'static [&'static str]),
}

/// One step of the walk: the call, whether it leaves a DIFFERENT tag set behind
/// (which is what decides whether the record's timestamp moves), and the whole tag
/// set the resource carries afterwards.
struct Step {
    case: &'static str,
    call: Call,
    changes_record: bool,
    expected: Value,
}

/// The walk, applied in order to a resource created with [`created_with`].
fn walk() -> Vec<Step> {
    vec![
        Step {
            case: "tagging with an empty map",
            call: Call::Tag(json!({})),
            changes_record: false,
            expected: json!({ "env": "prod", "owner": "net" }),
        },
        Step {
            case: "re-stating a key with the value it already carries",
            call: Call::Tag(json!({ "env": "prod" })),
            changes_record: false,
            expected: json!({ "env": "prod", "owner": "net" }),
        },
        Step {
            case: "adding a key the resource does not carry",
            call: Call::Tag(json!({ "team": "net-eng" })),
            changes_record: true,
            expected: json!({ "env": "prod", "owner": "net", "team": "net-eng" }),
        },
        Step {
            case: "the same addition replayed",
            call: Call::Tag(json!({ "team": "net-eng" })),
            changes_record: false,
            expected: json!({ "env": "prod", "owner": "net", "team": "net-eng" }),
        },
        Step {
            case: "an existing key taking a new value",
            call: Call::Tag(json!({ "env": "staging" })),
            changes_record: true,
            expected: json!({ "env": "staging", "owner": "net", "team": "net-eng" }),
        },
        Step {
            case: "several keys at once, one added and one re-stated",
            call: Call::Tag(json!({ "note": "", "owner": "net" })),
            changes_record: true,
            expected: json!({
                "env": "staging", "owner": "net", "team": "net-eng", "note": ""
            }),
        },
        Step {
            case: "untagging a key the resource does not carry",
            call: Call::Untag(&["never-set"]),
            changes_record: false,
            expected: json!({
                "env": "staging", "owner": "net", "team": "net-eng", "note": ""
            }),
        },
        Step {
            case: "untagging one key it does carry",
            call: Call::Untag(&["team"]),
            changes_record: true,
            expected: json!({ "env": "staging", "owner": "net", "note": "" }),
        },
        Step {
            case: "untagging several keys, one carried and one not",
            call: Call::Untag(&["note", "never-set"]),
            changes_record: true,
            expected: json!({ "env": "staging", "owner": "net" }),
        },
        Step {
            case: "untagging the rest",
            call: Call::Untag(&["env", "owner"]),
            changes_record: true,
            expected: json!({}),
        },
        Step {
            case: "untagging a resource that carries nothing",
            call: Call::Untag(&["env"]),
            changes_record: false,
            expected: json!({}),
        },
        Step {
            case: "tagging a resource emptied of tags",
            call: Call::Tag(json!({ "env": "prod" })),
            changes_record: true,
            expected: json!({ "env": "prod" }),
        },
    ]
}

/// The record types that report when they were last modified: the two monitor
/// kinds, both of whose readers carry `modifiedAt`.
const KINDS_REPORTING_MODIFIED_AT: &[Kind] = &[Kind::Monitor, Kind::PerformanceMonitor];

/// Whether a read reports the resource in the terminal status the clock owes it, so
/// the only thing that can move the timestamp from there on is the write under test.
fn settled(read: &Answer) -> bool {
    read.text("monitorStatus") == "ACTIVE" || read.text("status") == "SUCCEEDED"
}

/// Read the record back, looking again until the clock has settled it — the
/// CONDITION, never a span of the clock.
async fn settled_read(emulator: &Emulator, resource: &Resource, what: &str) -> Answer {
    await_condition(|| resource.read(emulator), settled, what).await
}

/// What a record reports for `tags`: a record carrying none reports no member at
/// all, so an empty expectation is the absent member.
fn expected_tags_member(expected: &Value) -> Value {
    if expected == &json!({}) {
        Value::Null
    } else {
        expected.clone()
    }
}

/// Everything a read reports EXCEPT the two members a tag write is allowed to
/// touch, so a step can assert it changed nothing else.
fn other_members(read: &Answer) -> Value {
    let mut body = read.body.clone();
    if let Some(object) = body.as_object_mut() {
        object.remove("tags");
        object.remove("modifiedAt");
    }
    body
}

#[tokio::test]
async fn a_tag_write_moves_modified_at_exactly_when_it_changed_the_tag_set() {
    for kind in KINDS_REPORTING_MODIFIED_AT {
        let emulator = Emulator::new();
        let resource = create(&emulator, *kind, 41, Some(&created_with())).await;
        let settled_first = settled_read(&emulator, &resource, "the record under test").await;
        let created_at = settled_first.instant("createdAt");

        for step in walk() {
            let case = step.case;
            let before_read = resource.read(&emulator).await;
            let before = before_read.instant("modifiedAt");
            let untouched = other_members(&before_read);

            // The instant a record reports moves at the resolution this service reports one
            // — the millisecond — so a write whose move has to be observable lands after
            // the clock has passed the stamp it is compared against, looked for through the
            // emulator rather than waited out.
            if step.changes_record {
                emulator.await_clock_past(before, case).await;
            }
            let answer = match &step.call {
                Call::Tag(tags) => emulator.tag_resource(resource.arn(), tags).await,
                Call::Untag(keys) => emulator.untag_resource(resource.arn(), keys).await,
            };
            assert_eq!(
                answer.status, NO_CONTENT,
                "case {kind:?}/{case:?}: expected {NO_CONTENT} from the tag write, got {} with \
                 body {}",
                answer.status, answer.body
            );

            let read = resource.read(&emulator).await;
            let after = read.instant("modifiedAt");
            assert_eq!(
                read.member("tags"),
                &expected_tags_member(&step.expected),
                "case {kind:?}/{case:?}: expected the record to carry {}, got {}",
                expected_tags_member(&step.expected),
                read.member("tags")
            );
            if step.changes_record {
                assert!(
                    after > before,
                    "case {kind:?}/{case:?}: a tag write that changed the record moves \
                     modifiedAt past {before}, got {after}"
                );
            } else {
                assert_eq!(
                    after, before,
                    "case {kind:?}/{case:?}: a tag write that changed nothing leaves modifiedAt \
                     at {before}, got {after}"
                );
            }
            assert_eq!(
                read.instant("createdAt"),
                created_at,
                "case {kind:?}/{case:?}: createdAt never moves, got {} after {created_at}",
                read.instant("createdAt")
            );
            assert_eq!(
                other_members(&read),
                untouched,
                "case {kind:?}/{case:?}: a tag write leaves every other member alone, got {} \
                 after {untouched}",
                other_members(&read)
            );
        }
    }
}

#[tokio::test]
async fn a_refused_tag_write_leaves_modified_at_where_it_was() {
    // A write the handler refuses applied nothing, so it is not a change to the
    // record and the timestamp stays where the last real change left it.
    for kind in KINDS_REPORTING_MODIFIED_AT {
        let emulator = Emulator::new();
        let resource = create(&emulator, *kind, 42, Some(&created_with())).await;
        let settled_first = settled_read(&emulator, &resource, "the record under test").await;
        let before = settled_first.instant("modifiedAt");

        // An ARN of the same shape that this store holds nothing under: the 404
        // leaves every record alone, including this one.
        let elsewhere = format!("{}-not-a-stored-resource", resource.arn());
        let refused = emulator
            .tag_resource(&elsewhere, &json!({ "env": "staging" }))
            .await;
        assert_eq!(
            refused.status, 404,
            "case {kind:?}: expected 404 for an ARN nothing was minted under, got {} with body {}",
            refused.status, refused.body
        );

        let read = resource.read(&emulator).await;
        assert_eq!(
            read.instant("modifiedAt"),
            before,
            "case {kind:?}: a refused tag write moves no record's modifiedAt, got {} after \
             {before}",
            read.instant("modifiedAt")
        );
        assert_eq!(
            read.member("tags"),
            &created_with(),
            "case {kind:?}: a refused tag write changes no record's tags, got {}",
            read.member("tags")
        );
    }
}

#[tokio::test]
async fn a_scope_has_no_modified_at_for_a_tag_write_to_move() {
    // The rule is about the member the record reports, so a record that reports no
    // such member has nothing to move — and the tag write still lands.
    let emulator = Emulator::new();
    let resource = create(&emulator, Kind::Scope, 43, Some(&created_with())).await;
    let settled_first = settled_read(&emulator, &resource, "the scope under test").await;
    assert_eq!(
        settled_first.member("modifiedAt"),
        &Value::Null,
        "a scope reports no modifiedAt, got {}",
        settled_first.member("modifiedAt")
    );

    for (case, call, expected) in [
        (
            "adding a key",
            Call::Tag(json!({ "team": "net-eng" })),
            json!({ "env": "prod", "owner": "net", "team": "net-eng" }),
        ),
        (
            "removing one",
            Call::Untag(&["owner"]),
            json!({ "env": "prod", "team": "net-eng" }),
        ),
    ] {
        let answer = match &call {
            Call::Tag(tags) => emulator.tag_resource(resource.arn(), tags).await,
            Call::Untag(keys) => emulator.untag_resource(resource.arn(), keys).await,
        };
        assert_eq!(
            answer.status, NO_CONTENT,
            "case {case:?}: expected {NO_CONTENT} from the tag write, got {} with body {}",
            answer.status, answer.body
        );
        let read = resource.read(&emulator).await;
        assert_eq!(
            read.member("tags"),
            &expected,
            "case {case:?}: expected the scope to carry {expected}, got {}",
            read.member("tags")
        );
        assert_eq!(
            read.member("modifiedAt"),
            &Value::Null,
            "case {case:?}: a scope still reports no modifiedAt, got {}",
            read.member("modifiedAt")
        );
    }
}
