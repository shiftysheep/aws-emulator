// SPDX-License-Identifier: CC0-1.0

//! `ArchiveProject` end to end, from the side of everything it must LEAVE ALONE: over HTTP,
//! through the same `MultiServiceRouter` the emulator boots, against a store holding several
//! projects at once.
//!
//! # The rule
//!
//! An archive writes the lifecycle of the ONE project record its `projectIdentifier` resolves
//! to — `status` becomes `archived` and `archivedAt` the instant of the call, an instant no
//! earlier than the `createdAt` that record already carried — and writes nothing else: that
//! project's identity, display name, data-retention mode, `createdAt` and tags stand as they
//! stood, and so does every OTHER project of the account, whether it is still active or was
//! archived by an earlier call. Because the archive is terminal and idempotent, the instant a
//! project carries is written once: every later read of it, and every later archive of ANOTHER
//! project, reports that same instant, through the read, through the unfiltered listing and
//! through the tagging read.
//!
//! This is the confinement half of the archive rule; [`crate::project_mutations`] drives the
//! move itself, the repeat and the refusals.
//!
//! # What the table generalises over
//!
//! [`an_archive_moves_only_the_project_it_names`] holds every row of [`rows`] in ONE store and
//! archives them one at a time, so each archive is taken against a store carrying projects that
//! are still active beside projects already archived, and after every archive each row is read
//! back and compared against the projection it last reported. The rows differ along what the
//! rule generalises over: the display name (ASCII, non-ASCII, two rows sharing one name — names
//! "do not have to be unique"), the data-retention mode (`inherit`, `none`, `default`,
//! `aws_review`, from `smithy_query(query="shape",shape="DataRetentionMode")`), the tag set
//! (none, one pair, several) and the identifier spelling the archive addresses the project by
//! (the id, the ARN), which the archive resolves either way.

use serde_json::{json, Value};

use crate::support::{emulator, label, wall_clock_seconds, Emulator, Reply};
use crate::tagging::{list_tags, listed, tag_list};

/// The URI `CreateProject` and `ListProjects` are bound to, and the prefix every
/// project-addressed operation sits under
/// (`smithy_query(query="operation",operation="ArchiveProject")`).
const PROJECTS_URI: &str = "/projects";

/// `ProjectStatus` — "The project has not been archived".
const STATUS_ACTIVE: &str = "active";

/// `ProjectStatus` — the terminal state an archive moves a project to.
const STATUS_ARCHIVED: &str = "archived";

/// `POST /projects` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator.call("POST", PROJECTS_URI, Some(body)).await
}

/// `GET /projects/{projectIdentifier}`, the identifier percent-encoded the way an SDK writes
/// it into a path label.
async fn get(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .call("GET", &format!("{PROJECTS_URI}/{}", label(identifier)), None)
        .await
}

/// `POST /projects/{projectIdentifier}/archive`.
async fn archive(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!("{PROJECTS_URI}/{}/archive", label(identifier)),
            None,
        )
        .await
}

/// The summary the UNFILTERED listing reports for the project `arn` names, or `Value::Null`
/// when it reports none.
async fn listed_summary(case: &str, emulator: &Emulator, arn: &str) -> Value {
    let reply = emulator.call("GET", PROJECTS_URI, None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListProjects must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("projectSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: projectSummaries is @required and admits zero entries, so it is \
                 a present array, got {:?}",
                reply.body
            )
        })
        .iter()
        .find(|summary| summary.get("arn").and_then(Value::as_str) == Some(arn))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The tags a project reports, as sorted `(key, value)` pairs — the order a tagging read
/// reports them in is not part of this rule, only the SET is.
async fn tags_of(case: &str, emulator: &Emulator, arn: &str) -> Vec<(String, String)> {
    let mut reported = listed(case, &list_tags(emulator, arn).await);
    reported.sort();
    reported
}

/// One project the store holds while the archives run.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The `name` the create carries.
    name: &'static str,
    /// The `dataRetention.mode` it carries.
    mode: &'static str,
    /// The `tags` it carries.
    tags: &'static [(&'static str, &'static str)],
    /// Whether the archive addresses the project by its ARN rather than by its id — both
    /// spellings a `ProjectIdentifier` admits name the same record.
    by_arn: bool,
}

/// The projects one store holds, differing along what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an untagged inherited project archived by its id",
            name: "shared name",
            mode: "inherit",
            tags: &[],
            by_arn: false,
        },
        Row {
            case: "a zero-retention project with one tag archived by its ARN",
            name: "zero retention",
            mode: "none",
            tags: &[("owner", "platform")],
            by_arn: true,
        },
        Row {
            case: "a several-tag project with a non-ASCII name archived by its id",
            name: "projet de données 2026",
            mode: "default",
            tags: &[("owner", "platform"), ("cost-centre", "4711"), ("stage", "test")],
            by_arn: false,
        },
        Row {
            case: "a project sharing another's name archived by its ARN",
            name: "shared name",
            mode: "aws_review",
            tags: &[("stage", "test")],
            by_arn: true,
        },
    ]
}

#[tokio::test]
async fn an_archive_moves_only_the_project_it_names() {
    let emulator = emulator();
    let rows = rows();

    // The store every archive below is taken against: every row at once, each still active.
    let mut ids: Vec<String> = Vec::new();
    let mut arns: Vec<String> = Vec::new();
    // What each project must report from here on: the create's projection until that project
    // is archived, then the projection its OWN archive reported.
    let mut expected: Vec<Value> = Vec::new();
    for row in &rows {
        let created = create(
            &emulator,
            json!({
                "name": row.name,
                "dataRetention": { "mode": row.mode },
                "tags": tag_list(row.tags),
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateProject must answer 200, got {} {:?}",
            row.case, created.status, created.body
        );
        assert_eq!(
            created.text("status"),
            STATUS_ACTIVE,
            "case {:?}: a created project is {STATUS_ACTIVE:?}, got {:?}",
            row.case,
            created.get("status")
        );
        ids.push(created.text("id"));
        arns.push(created.text("arn"));
        expected.push(created.body.clone());
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let identifier = if row.by_arn {
            arns[index].clone()
        } else {
            ids[index].clone()
        };

        let before = wall_clock_seconds();
        let archived = archive(&emulator, &identifier).await;
        let after = wall_clock_seconds();
        assert_eq!(
            archived.status, 200,
            "case {case:?}: ArchiveProject must answer 200, got {} {:?}",
            archived.status, archived.body
        );
        assert_eq!(
            archived.text("status"),
            STATUS_ARCHIVED,
            "case {case:?}: an archived project is {STATUS_ARCHIVED:?}, got {:?}",
            archived.get("status")
        );
        let archived_at = archived.instant("archivedAt");
        assert!(
            archived_at >= before - 1.0 && archived_at <= after + 1.0,
            "case {case:?}: archivedAt must be the instant of the archive, expected within \
             [{before}, {after}], got {archived_at}"
        );
        // The archive is the project's LAST lifecycle event, so its instant is no earlier
        // than the instant the create wrote.
        let created_at = archived.instant("createdAt");
        assert!(
            archived_at >= created_at,
            "case {case:?}: archivedAt must not precede createdAt, got {archived_at} against \
             {created_at}"
        );
        // Everything else the project holds is what the create wrote: the archive adds the
        // two lifecycle members to that very projection and changes no other one.
        let mut moved = expected[index].clone();
        moved["status"] = json!(STATUS_ARCHIVED);
        moved["archivedAt"] = archived.get("archivedAt");
        assert_eq!(
            archived.body, moved,
            "case {case:?}: an archive writes only status and archivedAt, expected {moved:?}, \
             got {:?}",
            archived.body
        );
        expected[index] = archived.body.clone();

        // Nothing else in the store moved: every row — the ones still active and the ones an
        // EARLIER archive already moved — reports exactly the projection it last reported,
        // through both identifier spellings, through the unfiltered listing and through the
        // tagging read.
        for (other, other_row) in rows.iter().enumerate() {
            let case = format!("{case} — then {} read back", other_row.case);
            for (spelling, identifier) in [
                ("the id", ids[other].as_str()),
                ("the ARN", arns[other].as_str()),
            ] {
                let read = get(&emulator, identifier).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?} by {spelling}: GetProject must answer 200, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body, expected[other],
                    "case {case:?} by {spelling}: expected {:?}, got {:?}",
                    expected[other], read.body
                );
            }
            let summary = listed_summary(&case, &emulator, &arns[other]).await;
            assert_eq!(
                summary, expected[other],
                "case {case:?}: the unfiltered listing reports an archived project beside an \
                 active one, expected {:?}, got {summary:?}",
                expected[other]
            );
            let reported = tags_of(&case, &emulator, &arns[other]).await;
            let mut carried: Vec<(String, String)> = other_row
                .tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            carried.sort();
            assert_eq!(
                reported, carried,
                "case {case:?}: an archive touches no project's tags, expected {carried:?}, \
                 got {reported:?}"
            );
        }
    }

    // Every row ended archived, and each one kept its OWN archive instant rather than the
    // last archive's.
    let instants: Vec<String> = expected
        .iter()
        .map(|project| {
            project
                .get("archivedAt")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every row is archived by now, got {project:?}"))
                .to_string()
        })
        .collect();
    for (index, row) in rows.iter().enumerate() {
        let read = get(&emulator, &arns[index]).await;
        assert_eq!(
            read.text("archivedAt"),
            instants[index],
            "case {:?}: expected the instant its own archive wrote {:?}, got {:?}",
            row.case,
            instants[index],
            read.get("archivedAt")
        );
    }
}
