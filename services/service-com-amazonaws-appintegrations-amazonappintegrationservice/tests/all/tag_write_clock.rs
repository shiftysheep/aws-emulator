// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rule the tag writes share with every other write path of this
//! service: a resource's tag set is a member of the resource's own record, so a
//! `TagResource` or `UntagResource` that CHANGES that set changed the resource — the
//! record's `last_modified_time` moves to that call's instant and, on a record that keeps
//! one, the region it was last modified in becomes the region that call was made in —
//! while a call that leaves the set exactly as it was (a re-sent tag, a key the resource
//! does not carry) leaves both alone.
//!
//! An application is the resource type whose model reports both members
//! (`smithy_query(query="operation", operation="GetApplication,ListApplications")`:
//! `LastModifiedTime` and `LastModifiedRegion`), so its cases are read entirely off the
//! wire, through the resource's own reader AND through the listing. No output of the event
//! or data integration models a timestamp, so for those two the clock is read from the
//! store the router serves from, while the tag set itself is still read off the wire.
//!
//! The tables' rows differ along what the rule generalises over: which tag write is made
//! (adding a key, replacing a value, re-sending a value, removing a carried key, removing
//! a key the resource does not carry, emptying the set), how many tags the resource
//! carries and how many the request names, the form and length of a key and a value, which
//! resource type the ARN names, and whether the tagging call is made in the region the
//! create was.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// The region every resource under test is created in.
const CREATED_IN: &str = REGION;

/// The region every tagging call under test is made in — a different one, so a region
/// that moved with the record is told apart from one that stayed where the create left
/// it.
const TAGGED_IN: &str = "eu-west-1";

/// `TagKey` is `len 1..128`, `TagValue` is `len 0..256`
/// (`smithy_query(query="shape", shape="TagKey,TagValue")`), so a key of 128 characters
/// and a value of 256 are at the published maximum and the empty string is a value like
/// any other.
const TAG_KEY_MAX: usize = 128;
const TAG_VALUE_MAX: usize = 256;

/// The tag write one case makes.
#[derive(Debug, Clone)]
enum TagWrite {
    /// `POST /tags/{resourceArn}` with these entries.
    Tag(Vec<(String, String)>),
    /// `DELETE /tags/{resourceArn}?tagKeys=...` with these keys.
    Untag(Vec<String>),
}

/// One row of both tables: a label, the tags the resource is created with, the tag write
/// made against it, and whether that write changes the stored set.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    created_with: Vec<(String, String)>,
    write: TagWrite,
    changes_the_set: bool,
}

fn entry(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// Every row of the table, one per shape of tag write the rule covers.
fn rows() -> Vec<Row> {
    let longest_key = "k".repeat(TAG_KEY_MAX);
    let longest_value = "v".repeat(TAG_VALUE_MAX);
    vec![
        Row {
            case: "a first key on a resource created untagged",
            created_with: vec![],
            write: TagWrite::Tag(vec![entry("team", "ops")]),
            changes_the_set: true,
        },
        Row {
            case: "a second key beside the one already carried",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![entry("env", "prod")]),
            changes_the_set: true,
        },
        Row {
            case: "a carried key given a different value",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![entry("owner", "team-b")]),
            changes_the_set: true,
        },
        Row {
            case: "a carried key emptied",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![entry("owner", "")]),
            changes_the_set: true,
        },
        Row {
            case: "the longest legal key and value added",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![entry(&longest_key, &longest_value)]),
            changes_the_set: true,
        },
        Row {
            case: "several keys at once, none carried",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![
                entry("env", "prod"),
                entry("cost:center", "4711"),
                entry("tier/level", "gold"),
            ]),
            changes_the_set: true,
        },
        Row {
            case: "a carried key re-sent beside a new one",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![entry("owner", "team-a"), entry("env", "prod")]),
            changes_the_set: true,
        },
        Row {
            case: "the only carried tag re-sent",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Tag(vec![entry("owner", "team-a")]),
            changes_the_set: false,
        },
        Row {
            case: "every carried tag re-sent",
            created_with: vec![entry("owner", "team-a"), entry("env", "prod")],
            write: TagWrite::Tag(vec![entry("owner", "team-a"), entry("env", "prod")]),
            changes_the_set: false,
        },
        Row {
            case: "a carried empty value re-sent",
            created_with: vec![entry("owner", "")],
            write: TagWrite::Tag(vec![entry("owner", "")]),
            changes_the_set: false,
        },
        Row {
            case: "the longest legal key and value re-sent",
            created_with: vec![entry(&longest_key, &longest_value)],
            write: TagWrite::Tag(vec![entry(&longest_key, &longest_value)]),
            changes_the_set: false,
        },
        Row {
            case: "the only carried key removed",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Untag(vec!["owner".to_string()]),
            changes_the_set: true,
        },
        Row {
            case: "one of several carried keys removed",
            created_with: vec![entry("owner", "team-a"), entry("env", "prod")],
            write: TagWrite::Untag(vec!["env".to_string()]),
            changes_the_set: true,
        },
        Row {
            case: "every carried key removed at once",
            created_with: vec![entry("owner", "team-a"), entry("env", "prod")],
            write: TagWrite::Untag(vec!["owner".to_string(), "env".to_string()]),
            changes_the_set: true,
        },
        Row {
            case: "a carried key removed beside one that is not carried",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Untag(vec!["owner".to_string(), "env".to_string()]),
            changes_the_set: true,
        },
        Row {
            case: "the longest legal key removed",
            created_with: vec![entry(&longest_key, &longest_value)],
            write: TagWrite::Untag(vec![longest_key]),
            changes_the_set: true,
        },
        Row {
            case: "a key the resource does not carry",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Untag(vec!["env".to_string()]),
            changes_the_set: false,
        },
        Row {
            case: "several keys, none of them carried",
            created_with: vec![entry("owner", "team-a")],
            write: TagWrite::Untag(vec!["env".to_string(), "tier".to_string()]),
            changes_the_set: false,
        },
        Row {
            case: "any key at all on a resource created untagged",
            created_with: vec![],
            write: TagWrite::Untag(vec!["owner".to_string()]),
            changes_the_set: false,
        },
    ]
}

impl Row {
    /// The tag set the resource carries once this row's write has landed.
    fn expected_tags(&self) -> BTreeMap<String, String> {
        let mut tags: BTreeMap<String, String> = self.created_with.iter().cloned().collect();
        match &self.write {
            TagWrite::Tag(entries) => {
                for (key, value) in entries {
                    tags.insert(key.clone(), value.clone());
                }
            }
            TagWrite::Untag(keys) => {
                for key in keys {
                    tags.remove(key);
                }
            }
        }
        tags
    }

    /// The `Tags` member a create carries for this row, or nothing when it is untagged.
    fn create_tags(&self) -> Option<Value> {
        if self.created_with.is_empty() {
            return None;
        }
        Some(Value::Object(
            self.created_with
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        ))
    }
}

/// Make this row's tag write against `arn`, from [`TAGGED_IN`], and assert it was
/// accepted with the no-content status both tagging mutations of this service answer.
async fn apply_write(emulator: &Emulator, case: &str, arn: &str, write: &TagWrite) {
    let reply = match write {
        TagWrite::Tag(entries) => {
            let tags: Value = Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                    .collect(),
            );
            emulator
                .send(
                    "POST",
                    &format!("/tags/{}", encode_label(arn)),
                    TAGGED_IN,
                    Some(json!({ "tags": tags })),
                )
                .await
        }
        TagWrite::Untag(keys) => {
            // A `@httpQuery` list travels one `tagKeys=` pair per key, and a key can carry
            // `+`, `=`, `:` and `/` (`TagKey` pattern `^(?!aws:)[a-zA-Z+-=._:/]+$`), so
            // every key is percent-encoded rather than left for the query parser to read
            // as a separator.
            let query = keys
                .iter()
                .map(|key| format!("tagKeys={}", urlencoding::encode(key)))
                .collect::<Vec<_>>()
                .join("&");
            emulator
                .send(
                    "DELETE",
                    &format!("/tags/{}?{query}", encode_label(arn)),
                    TAGGED_IN,
                    None,
                )
                .await
        }
    };
    assert_eq!(
        reply.status, 204,
        "case {case:?}: the tag write must be accepted, got {} / {}",
        reply.status, reply.body
    );
}

/// The tag set `ListTagsForResource` reports for `arn`, read off the wire.
async fn reported_tags(emulator: &Emulator, case: &str, arn: &str) -> BTreeMap<String, String> {
    let reply = emulator
        .send("GET", &format!("/tags/{}", encode_label(arn)), REGION, None)
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListTagsForResource must succeed, got {} / {}",
        reply.status, reply.body
    );
    reply
        .field("tags")
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The epoch seconds a reported timestamp carries.
fn seconds(case: &str, reply: &Reply, member: &str) -> f64 {
    reply
        .field(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a numeric {member}, got body {}", reply.body)
        })
}

/// Create one application with this row's `Tags`, answering its `Arn` and `Id`.
async fn create_application(emulator: &Emulator, case: &str, row: &Row) -> (String, String) {
    let mut body = json!({
        "Name": "clocked",
        "Namespace": "clocked-ns",
        "ApplicationSourceConfig": {
            "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
        },
    });
    if let Some(tags) = row.create_tags() {
        body["Tags"] = tags;
    }
    let created = emulator
        .send("POST", "/applications", CREATED_IN, Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateApplication must succeed, got {} / {}",
        created.status, created.body
    );
    (
        created
            .string("Arn")
            .expect("CreateApplication reports the minted Arn"),
        created
            .string("Id")
            .expect("CreateApplication reports the minted Id"),
    )
}

/// `GetApplication`, read from the region the create was made in so nothing about the
/// answer can come from the reading call.
async fn get_application(emulator: &Emulator, case: &str, arn: &str) -> Reply {
    let reply = emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(arn)),
            CREATED_IN,
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: GetApplication must succeed, got {} / {}",
        reply.status, reply.body
    );
    reply
}

/// The `ListApplications` summary of the application `id`.
async fn listed_application(emulator: &Emulator, case: &str, id: &str) -> Value {
    let reply = emulator
        .send("GET", "/applications", CREATED_IN, None)
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListApplications must succeed, got {} / {}",
        reply.status, reply.body
    );
    reply
        .field("Applications")
        .and_then(Value::as_array)
        .and_then(|page| {
            page.iter()
                .find(|entry| entry.get("Id").and_then(Value::as_str) == Some(id))
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: the application must be listed, got {}", reply.body))
}

#[tokio::test]
async fn a_tag_write_moves_an_applications_clock_exactly_when_it_changed_the_tag_set() {
    for row in rows() {
        let case = row.case;
        // A fresh store per row, so the (Namespace, Name) pair below is free.
        let emulator = Emulator::new();
        let (arn, id) = create_application(&emulator, case, &row).await;

        let before = get_application(&emulator, case, &arn).await;
        let created_time = seconds(case, &before, "CreatedTime");
        assert_eq!(
            seconds(case, &before, "LastModifiedTime"),
            created_time,
            "case {case:?}: a freshly created application reports one instant for both of \
             its times, got body {}",
            before.body
        );
        assert_eq!(
            before.string("LastModifiedRegion").as_deref(),
            Some(CREATED_IN),
            "case {case:?}: a freshly created application was last modified where it was \
             created, got {:?}",
            before.field("LastModifiedRegion")
        );

        apply_write(&emulator, case, &arn, &row.write).await;

        // The tag set the write left behind is what every reader reports, whether or not
        // the write changed anything.
        let expected_tags = row.expected_tags();
        let listed_tags = reported_tags(&emulator, case, &arn).await;
        assert_eq!(
            listed_tags, expected_tags,
            "case {case:?}: expected the tag set {expected_tags:?}, got {listed_tags:?}"
        );

        let after = get_application(&emulator, case, &arn).await;
        let last_modified = seconds(case, &after, "LastModifiedTime");
        let region = after.string("LastModifiedRegion");
        if row.changes_the_set {
            assert!(
                last_modified > created_time,
                "case {case:?}: a tag write that changed the tag set must move \
                 LastModifiedTime past {created_time}, got {last_modified}"
            );
            assert_eq!(
                region.as_deref(),
                Some(TAGGED_IN),
                "case {case:?}: expected LastModifiedRegion to be the tagging call's \
                 region, got {region:?}"
            );
        } else {
            assert_eq!(
                last_modified, created_time,
                "case {case:?}: a tag write that changed nothing must leave \
                 LastModifiedTime at {created_time}, got {last_modified}"
            );
            assert_eq!(
                region.as_deref(),
                Some(CREATED_IN),
                "case {case:?}: a tag write that changed nothing must leave \
                 LastModifiedRegion at the create's region, got {region:?}"
            );
        }
        assert_eq!(
            seconds(case, &after, "CreatedTime"),
            created_time,
            "case {case:?}: no tag write may move CreatedTime from {created_time}"
        );

        // The listing reports the same record, so it cannot disagree with the read.
        let summary = listed_application(&emulator, case, &id).await;
        assert_eq!(
            summary.get("LastModifiedTime").and_then(Value::as_f64),
            Some(last_modified),
            "case {case:?}: the listing must report the LastModifiedTime the read does \
             ({last_modified}), got {summary}"
        );
        assert_eq!(
            summary
                .get("LastModifiedRegion")
                .and_then(Value::as_str)
                .map(str::to_string),
            region,
            "case {case:?}: the listing must report the LastModifiedRegion the read does \
             ({region:?}), got {summary}"
        );

        // Making the very same write a second time changes nothing whatever it did the
        // first time, so the record's clock stays where that first write left it.
        apply_write(&emulator, case, &arn, &row.write).await;
        let repeated = get_application(&emulator, case, &arn).await;
        assert_eq!(
            seconds(case, &repeated, "LastModifiedTime"),
            last_modified,
            "case {case:?}: repeating a tag write that already landed must leave \
             LastModifiedTime at {last_modified}, got body {}",
            repeated.body
        );
        assert_eq!(
            repeated.string("LastModifiedRegion"),
            region,
            "case {case:?}: repeating a tag write that already landed must leave \
             LastModifiedRegion at {region:?}, got {:?}",
            repeated.field("LastModifiedRegion")
        );
    }
}

/// The `(created_time, last_modified_time)` the store keeps for the event integration
/// `name`.
fn event_integration_clock(emulator: &Emulator, name: &str) -> (SystemTime, SystemTime) {
    let state = emulator.appintegrations_state();
    let guard = state.lock();
    let record = guard
        .event_integrations
        .get(name)
        .expect("the event integration the create minted is stored");
    (record.created_time, record.last_modified_time)
}

/// The `(created_time, last_modified_time)` the store keeps for the data integration `id`.
fn data_integration_clock(emulator: &Emulator, id: &str) -> (SystemTime, SystemTime) {
    let state = emulator.appintegrations_state();
    let guard = state.lock();
    let record = guard
        .data_integrations
        .get(id)
        .expect("the data integration the create minted is stored");
    (record.created_time, record.last_modified_time)
}

/// Create one event integration with this row's `Tags`, answering its ARN and the clock
/// the store keeps for it.
async fn create_event_integration(
    emulator: &Emulator,
    case: &str,
    row: &Row,
) -> (String, (SystemTime, SystemTime)) {
    let name = "clocked-event-integration";
    let mut body = json!({
        "Name": name,
        "EventBridgeBus": "default",
        "EventFilter": { "Source": "aws.partner/demo" },
    });
    if let Some(tags) = row.create_tags() {
        body["Tags"] = tags;
    }
    let created = emulator
        .send("POST", "/eventIntegrations", CREATED_IN, Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateEventIntegration must succeed, got {} / {}",
        created.status, created.body
    );
    let arn = created
        .string("EventIntegrationArn")
        .expect("CreateEventIntegration reports the minted ARN");
    (arn, event_integration_clock(emulator, name))
}

/// Create one data integration with this row's `Tags`, answering its ARN and the clock the
/// store keeps for it.
async fn create_data_integration(
    emulator: &Emulator,
    case: &str,
    row: &Row,
) -> (String, (SystemTime, SystemTime)) {
    let kms_key = emulator.create_kms_key(CREATED_IN).await;
    let mut body = json!({ "Name": "clocked-data-integration", "KmsKey": kms_key });
    if let Some(tags) = row.create_tags() {
        body["Tags"] = tags;
    }
    let created = emulator
        .send("POST", "/dataIntegrations", CREATED_IN, Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateDataIntegration must succeed, got {} / {}",
        created.status, created.body
    );
    let arn = created
        .string("Arn")
        .expect("CreateDataIntegration reports the minted Arn");
    let id = created
        .string("Id")
        .expect("CreateDataIntegration reports the minted Id");
    (arn, data_integration_clock(emulator, &id))
}

#[tokio::test]
async fn a_tag_write_moves_an_integrations_clock_exactly_when_it_changed_the_tag_set() {
    // The other two taggable resource types of this service
    // (`smithy_query(query="operation",
    // operation="CreateEventIntegration,CreateDataIntegration")` both take `Tags`). Their
    // records keep the same clock an application's does; no output models it, so it is
    // read from the store the router serves from while the tag set stays on the wire.
    for row in rows() {
        let case = row.case;

        let emulator = Emulator::new();
        let (arn, (created, baseline)) = create_event_integration(&emulator, case, &row).await;
        assert_eq!(
            created, baseline,
            "case {case:?}: a freshly created event integration carries one instant for \
             both of its times, got {created:?} and {baseline:?}"
        );
        apply_write(&emulator, case, &arn, &row.write).await;
        let expected_tags = row.expected_tags();
        let listed_tags = reported_tags(&emulator, case, &arn).await;
        assert_eq!(
            listed_tags, expected_tags,
            "case {case:?}: expected the event integration's tag set {expected_tags:?}, \
             got {listed_tags:?}"
        );
        let (created_after, after) = event_integration_clock(&emulator, "clocked-event-integration");
        if row.changes_the_set {
            assert!(
                after > baseline,
                "case {case:?}: a tag write that changed an event integration's tag set \
                 must move last_modified_time past {baseline:?}, got {after:?}"
            );
        } else {
            assert_eq!(
                after, baseline,
                "case {case:?}: a tag write that changed nothing must leave an event \
                 integration's last_modified_time at {baseline:?}, got {after:?}"
            );
        }
        assert_eq!(
            created_after, created,
            "case {case:?}: no tag write may move an event integration's created_time \
             from {created:?}, got {created_after:?}"
        );

        let emulator = Emulator::new();
        let (arn, (created, baseline)) = create_data_integration(&emulator, case, &row).await;
        assert_eq!(
            created, baseline,
            "case {case:?}: a freshly created data integration carries one instant for \
             both of its times, got {created:?} and {baseline:?}"
        );
        apply_write(&emulator, case, &arn, &row.write).await;
        let listed_tags = reported_tags(&emulator, case, &arn).await;
        assert_eq!(
            listed_tags, expected_tags,
            "case {case:?}: expected the data integration's tag set {expected_tags:?}, \
             got {listed_tags:?}"
        );
        let id = arn
            .rsplit('/')
            .next()
            .expect("the minted ARN ends in the integration's id")
            .to_string();
        let (created_after, after) = data_integration_clock(&emulator, &id);
        if row.changes_the_set {
            assert!(
                after > baseline,
                "case {case:?}: a tag write that changed a data integration's tag set \
                 must move last_modified_time past {baseline:?}, got {after:?}"
            );
        } else {
            assert_eq!(
                after, baseline,
                "case {case:?}: a tag write that changed nothing must leave a data \
                 integration's last_modified_time at {baseline:?}, got {after:?}"
            );
        }
        assert_eq!(
            created_after, created,
            "case {case:?}: no tag write may move a data integration's created_time from \
             {created:?}, got {created_after:?}"
        );
    }
}
