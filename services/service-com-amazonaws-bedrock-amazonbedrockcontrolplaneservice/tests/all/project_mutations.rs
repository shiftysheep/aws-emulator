// SPDX-License-Identifier: CC0-1.0

//! Project MUTATIONS end to end: `UpdateProject` and `ArchiveProject` over HTTP, through the
//! same `MultiServiceRouter` the emulator boots, each read back through `GetProject` and the
//! listing.
//!
//! # The rule
//!
//! A mutation that succeeds WRITES the project record every later read of that project is
//! projected from, so the next `GetProject` and the next `ListProjects` report exactly what
//! the mutation accepted and nothing of the state it replaced: an update reports the new
//! display name or the new `dataRetention.mode`, an archive reports `status` `archived` with
//! `archivedAt` at the archive instant, and the identity and `createdAt` the create wrote
//! stand unchanged through both. Archive is TERMINAL — "there is no delete" — so a repeated
//! archive succeeds reporting the instant the first one wrote, and a later update is refused
//! with the state conflict rather than accepted.
//!
//! A refused mutation writes nothing: the project reads back exactly as it did before the
//! refusal.
//!
//! Every instant reported for these mutations is the RFC 3339 `date-time` text the model's
//! `@timestampFormat("date-time")` makes part of the contract
//! (`smithy_query(query="shape",shape="UpdateProjectResponse")`), which is what
//! [`crate::support::Reply::instant`] insists on.
//!
//! # What the tables below generalise over
//!
//! [`an_update_is_what_every_later_read_reports`] drives one row per mutable field and per
//! value class the rule generalises over: the display name (one character, the longest
//! `ProjectName`'s `@length(1..127)` admits, one carrying spaces and non-ASCII letters) and
//! every mode `DataRetentionMode` publishes — `default`, `none`, `aws_review`,
//! `provider_data_share`, `inherit`, from
//! `smithy_query(query="shape",shape="DataRetentionMode")` — including the mode the project
//! already holds, so a write that changes nothing is covered beside the ones that do. Each
//! row is driven through BOTH spellings a `ProjectIdentifier` admits, and read back through
//! both.
//!
//! [`archiving_is_terminal_and_a_repeat_reports_the_first_archive`] drives the archive over
//! both spellings and over projects carrying different retention modes and names, reads the
//! archived project back through the read and through each value of the listing's
//! `statusFilter`, repeats the archive, and then drives the update AWS refuses on a terminal
//! project.
//!
//! [`a_refused_mutation_changes_nothing`] drives the refusals: an update naming neither
//! mutable field and one naming both, the account's default project in either spelling, an id
//! that was never minted, a bare word, and a project this account really holds in ANOTHER
//! region — each with the status, the error type and the sentence it is refused with, and the
//! live project read back unchanged after every one.
//!
//! [`the_field_choice_is_answered_before_the_project_is_resolved`] crosses the two: the
//! cross-member rule "exactly one of name or dataRetention must be set"
//! (`smithy_query(query="operation",operation="UpdateProject")`) is asked of the REQUEST, so
//! a body naming neither field or both is refused with that sentence whatever project it
//! addresses — a live one, an archived one, the account's default project, an id that was
//! never minted, a project of another region — while a body naming exactly one field is
//! answered by the project it addresses instead: accepted on a live project, refused with the
//! terminal, the default-project or the not-found sentence on the others.

use serde_json::{json, Value};

use crate::support::{emulator, label, wall_clock_seconds, Emulator, Reply, ACCOUNT, REGION};

/// The URI `CreateProject` is bound to, and the prefix every project-addressed operation
/// sits under (`smithy_query(query="operation",operation="UpdateProject")`).
const PROJECTS_URI: &str = "/projects";

/// A region these suites do NOT sign for, so a project created in it is a project of another
/// account-region.
const OTHER_REGION: &str = "eu-central-1";

/// `ProjectStatus` — "The project has not been archived".
const STATUS_ACTIVE: &str = "active";

/// `ProjectStatus` — the terminal state an archive moves a project to.
const STATUS_ARCHIVED: &str = "archived";

/// Every mode `DataRetentionMode` publishes, in the order the enum names them
/// (`smithy_query(query="shape",shape="DataRetentionMode")`).
const RETENTION_MODES: &[&str] = &[
    "default",
    "none",
    "aws_review",
    "provider_data_share",
    "inherit",
];

/// The `ProjectResourceId` of the account's default project, as `ProjectResourceId`
/// documents it.
const DEFAULT_PROJECT: &str = "default";

/// The sentence an identifier naming no project of this account is refused with. Spelled out
/// here rather than read off the handler, so a re-wording of it fails this suite instead of
/// following it.
const NOT_FOUND_SENTENCE: &str = "The requested project was not found.";

/// The sentence an update carrying `dataRetention` BESIDE `name` is refused with: the member
/// "must be set on its own".
const RETENTION_NOT_ALONE_SENTENCE: &str = "'dataRetention' must be set on its own";

/// The sentence an update naming NEITHER mutable field is refused with.
const NO_FIELD_SENTENCE: &str = "Either 'name' or 'dataRetention' must be set";

/// The sentence an update of the account's default project is refused with.
const DEFAULT_NOT_UPDATABLE: &str = "The default project cannot be updated.";

/// The sentence an update of an ARCHIVED project is refused with.
const ARCHIVED_NOT_UPDATABLE: &str = "cannot update an archived project";

/// The sentence an archive of the account's default project is refused with.
const DEFAULT_NOT_ARCHIVABLE: &str = "The default project cannot be archived.";

/// `POST /projects` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator.call("POST", PROJECTS_URI, Some(body)).await
}

/// `GET /projects/{projectIdentifier}`, the identifier percent-encoded the way an SDK writes
/// it into a path label.
async fn get(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("{PROJECTS_URI}/{}", label(identifier)),
            None,
        )
        .await
}

/// `POST /projects/{projectIdentifier}` with `body`.
async fn update(emulator: &Emulator, identifier: &str, body: Value) -> Reply {
    emulator
        .call(
            "POST",
            &format!("{PROJECTS_URI}/{}", label(identifier)),
            Some(body),
        )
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

/// `GET /projects` with `query` appended (empty for no query at all).
async fn list(emulator: &Emulator, query: &str) -> Reply {
    emulator
        .call("GET", &format!("{PROJECTS_URI}{query}"), None)
        .await
}

/// The summaries a listing reported.
fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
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
        .clone()
}

/// The summary the listing reports for the project `arn` names, or `Value::Null` when the
/// listing reports none.
fn summary_of(case: &str, reply: &Reply, arn: &str) -> Value {
    summaries(case, reply)
        .into_iter()
        .find(|summary| summary.get("arn").and_then(Value::as_str) == Some(arn))
        .unwrap_or(Value::Null)
}

/// A project of this account, created with `name` and `mode`; hands back the create's reply.
async fn created_project(emulator: &Emulator, name: &str, mode: &str) -> Reply {
    let reply = create(
        emulator,
        json!({ "name": name, "dataRetention": { "mode": mode } }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "CreateProject must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
}

/// What one row of the update table changes, and what the project must report afterwards.
struct Change {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The `name` the update carries, when it carries one.
    name: Option<String>,
    /// The `dataRetention.mode` it carries, when it carries one.
    mode: Option<&'static str>,
}

/// The rows the update table is driven over: each mutable field, over the value classes the
/// rule generalises over.
fn changes() -> Vec<Change> {
    let mut rows = vec![
        Change {
            case: "a one-character name",
            name: Some("a".to_string()),
            mode: None,
        },
        Change {
            case: "the longest name ProjectName admits",
            name: Some("n".repeat(127)),
            mode: None,
        },
        Change {
            case: "a name carrying spaces and non-ASCII letters",
            name: Some("projet de données 2026".to_string()),
            mode: None,
        },
    ];
    // Every mode the enum publishes, including the one the project already carries: a write
    // that changes nothing is part of the same rule.
    for mode in RETENTION_MODES {
        rows.push(Change {
            case: "a data-retention mode",
            name: None,
            mode: Some(mode),
        });
    }
    rows
}

/// The request body one row carries.
fn update_body(change: &Change) -> Value {
    match (change.name.as_ref(), change.mode) {
        (Some(name), None) => json!({ "name": name }),
        (None, Some(mode)) => json!({ "dataRetention": { "mode": mode } }),
        _ => unreachable!("an update carries exactly one mutable field"),
    }
}

#[tokio::test]
async fn an_update_is_what_every_later_read_reports() {
    let emulator = emulator();
    // The mode the project is created with, so a row setting the SAME mode is a write that
    // changes nothing and a row setting another one is a write that does.
    let created_mode = "default";
    let created_name = "created name";

    for change in changes() {
        for spelling in ["the id", "the ARN"] {
            let case = format!("{} addressed by {spelling}", change.case);
            let created = created_project(&emulator, created_name, created_mode).await;
            let id = created.text("id");
            let arn = created.text("arn");
            let created_at = created.text("createdAt");
            let identifier = if spelling == "the id" { &id } else { &arn };

            let updated = update(&emulator, identifier, update_body(&change)).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: UpdateProject must answer 200, got {} {:?}",
                updated.status, updated.body
            );

            let expected_name = change.name.clone().unwrap_or_else(|| created_name.to_string());
            let expected_mode = change.mode.unwrap_or(created_mode);
            assert_eq!(
                updated.text("name"),
                expected_name,
                "case {case:?}: expected the name {expected_name:?}, got {:?}",
                updated.get("name")
            );
            assert_eq!(
                updated.get("dataRetention"),
                json!({ "mode": expected_mode }),
                "case {case:?}: expected the mode {expected_mode:?}, got {:?}",
                updated.get("dataRetention")
            );
            assert_eq!(
                updated.text("status"),
                STATUS_ACTIVE,
                "case {case:?}: an update does not move the lifecycle, expected \
                 {STATUS_ACTIVE:?}, got {:?}",
                updated.get("status")
            );
            assert_eq!(
                updated.get("archivedAt"),
                Value::Null,
                "case {case:?}: nothing has archived the project, so there is no archivedAt, \
                 got {:?}",
                updated.body
            );
            assert_eq!(
                (updated.text("id"), updated.text("arn")),
                (id.clone(), arn.clone()),
                "case {case:?}: an update does not re-mint the identity, expected \
                 {:?}, got {:?}",
                (&id, &arn),
                (updated.get("id"), updated.get("arn"))
            );
            assert_eq!(
                updated.text("createdAt"),
                created_at,
                "case {case:?}: an update does not re-stamp createdAt, expected \
                 {created_at:?}, got {:?}",
                updated.get("createdAt")
            );
            // The wire form of the instant: an RFC 3339 `date-time` string, never the
            // protocol's default epoch number.
            let _ = updated.instant("createdAt");

            // Every later read reports exactly the updated project, through either spelling
            // and through the listing.
            for (read_by, read_identifier) in [("the id", id.as_str()), ("the ARN", arn.as_str())] {
                let read = get(&emulator, read_identifier).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?} read by {read_by}: GetProject must answer 200, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body, updated.body,
                    "case {case:?} read by {read_by}: expected the read to report the updated \
                     project {:?}, got {:?}",
                    updated.body, read.body
                );
            }
            let listed = summary_of(&case, &list(&emulator, "").await, &arn);
            assert_eq!(
                listed, updated.body,
                "case {case:?}: expected the listing to report the updated project {:?}, got \
                 {listed:?}",
                updated.body
            );
        }
    }
}

#[tokio::test]
async fn archiving_is_terminal_and_a_repeat_reports_the_first_archive() {
    let emulator = emulator();

    // (case, the name the project carries, the retention mode it carries, the spelling the
    // archive addresses it by) — the archive moves the lifecycle whatever the project holds
    // and however it is named.
    let rows: &[(&str, &str, &str, &str)] = &[
        ("an inherited project by its id", "inherited", "inherit", "the id"),
        ("a zero-retention project by its ARN", "zero retention", "none", "the ARN"),
        (
            "a shared-with-the-provider project by its id",
            "projet partagé",
            "provider_data_share",
            "the id",
        ),
    ];

    for (case, name, mode, spelling) in rows {
        let created = created_project(&emulator, name, mode).await;
        let id = created.text("id");
        let arn = created.text("arn");
        let created_at = created.text("createdAt");
        let identifier = if *spelling == "the id" { &id } else { &arn };

        let before = wall_clock_seconds();
        let archived = archive(&emulator, identifier).await;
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
        assert_eq!(
            archived.text("createdAt"),
            created_at,
            "case {case:?}: an archive does not re-stamp createdAt, expected {created_at:?}, \
             got {:?}",
            archived.get("createdAt")
        );
        assert_eq!(
            (archived.text("name"), archived.get("dataRetention")),
            (name.to_string(), json!({ "mode": mode })),
            "case {case:?}: an archive changes neither the name nor the retention mode, \
             expected {:?}, got {:?}",
            (name, mode),
            (archived.get("name"), archived.get("dataRetention"))
        );

        // The read and the listing report the archived project, and the listing's filter
        // tells the two statuses apart.
        let read = get(&emulator, &arn).await;
        assert_eq!(
            read.body, archived.body,
            "case {case:?}: expected the read to report the archived project {:?}, got {:?}",
            archived.body, read.body
        );
        let filtered = summary_of(
            case,
            &list(&emulator, "?statusFilter=archived").await,
            &arn,
        );
        assert_eq!(
            filtered, archived.body,
            "case {case:?}: expected statusFilter=archived to report the archived project \
             {:?}, got {filtered:?}",
            archived.body
        );
        let still_active = summary_of(case, &list(&emulator, "?statusFilter=active").await, &arn);
        assert_eq!(
            still_active,
            Value::Null,
            "case {case:?}: an archived project is no longer active, got {still_active:?}"
        );

        // "Archiving an already-archived project succeeds without effect": the repeat reports
        // the instant the FIRST archive wrote.
        let repeated = archive(&emulator, &id).await;
        assert_eq!(
            repeated.status, 200,
            "case {case:?}: a repeated archive must answer 200, got {} {:?}",
            repeated.status, repeated.body
        );
        assert_eq!(
            repeated.body, archived.body,
            "case {case:?}: a repeated archive changes nothing, expected {:?}, got {:?}",
            archived.body, repeated.body
        );

        // And the terminal state rejects the mutation AWS refuses on it.
        let refused = update(&emulator, &id, json!({ "name": "renamed after archiving" })).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an update of an archived project is refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {case:?}: an update of a terminal project is reported as ValidationException, \
             got {:?}",
            refused.error
        );
        assert_eq!(
            refused.text("message"),
            ARCHIVED_NOT_UPDATABLE,
            "case {case:?}: expected the sentence {ARCHIVED_NOT_UPDATABLE:?}, got {:?}",
            refused.get("message")
        );
        let after_refusal = get(&emulator, &id).await;
        assert_eq!(
            after_refusal.body, archived.body,
            "case {case:?}: a refused update writes nothing, expected {:?}, got {:?}",
            archived.body, after_refusal.body
        );
    }
}

/// The mutation one refusal row drives.
enum Mutation {
    /// `UpdateProject` with this body.
    Update(Value),
    /// `ArchiveProject`.
    Archive,
}

#[tokio::test]
async fn a_refused_mutation_changes_nothing() {
    let emulator = emulator();
    // The project every row reads back afterwards: a refusal of another identifier, or of a
    // body this operation will not take, leaves it exactly as it stood.
    let live = created_project(&emulator, "a live project", "default").await;
    let live_id = live.text("id");

    // A project of ANOTHER region, so its ARN names a project this endpoint does not serve.
    let elsewhere = emulator
        .call_in_region(
            OTHER_REGION,
            "POST",
            PROJECTS_URI,
            Some(json!({ "name": "a project of another region" })),
        )
        .await;
    assert_eq!(
        elsewhere.status, 200,
        "the project of {OTHER_REGION} must be created, got {} {:?}",
        elsewhere.status, elsewhere.body
    );
    let other_region_arn = elsewhere.text("arn");
    let never_minted = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/proj_aaaaaaaaaaaaaaaaaaaa");

    // (case, the identifier, the mutation, the status, the error type, the sentence)
    let rows: Vec<(&str, String, Mutation, u16, &str, &str)> = vec![
        (
            "an update naming neither mutable field",
            live_id.clone(),
            Mutation::Update(json!({})),
            400,
            "ValidationException",
            NO_FIELD_SENTENCE,
        ),
        (
            "an update naming both mutable fields",
            live_id.clone(),
            Mutation::Update(json!({ "name": "both", "dataRetention": { "mode": "none" } })),
            400,
            "ValidationException",
            RETENTION_NOT_ALONE_SENTENCE,
        ),
        (
            "an update of the default project by its id",
            DEFAULT_PROJECT.to_string(),
            Mutation::Update(json!({ "name": "renaming the default project" })),
            400,
            "ValidationException",
            DEFAULT_NOT_UPDATABLE,
        ),
        (
            "an update of the default project by its ARN",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{DEFAULT_PROJECT}"),
            Mutation::Update(json!({ "dataRetention": { "mode": "none" } })),
            400,
            "ValidationException",
            DEFAULT_NOT_UPDATABLE,
        ),
        (
            "an archive of the default project by its id",
            DEFAULT_PROJECT.to_string(),
            Mutation::Archive,
            400,
            "ValidationException",
            DEFAULT_NOT_ARCHIVABLE,
        ),
        (
            "an archive of the default project by its ARN",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{DEFAULT_PROJECT}"),
            Mutation::Archive,
            400,
            "ValidationException",
            DEFAULT_NOT_ARCHIVABLE,
        ),
        (
            "an update of an id that was never minted",
            "proj_aaaaaaaaaaaaaaaaaaaa".to_string(),
            Mutation::Update(json!({ "name": "nobody's project" })),
            404,
            "ResourceNotFoundException",
            NOT_FOUND_SENTENCE,
        ),
        (
            "an archive of an ARN that was never minted",
            never_minted,
            Mutation::Archive,
            404,
            "ResourceNotFoundException",
            NOT_FOUND_SENTENCE,
        ),
        (
            "an update of a bare word",
            "not-a-project".to_string(),
            Mutation::Update(json!({ "name": "nobody's project" })),
            404,
            "ResourceNotFoundException",
            NOT_FOUND_SENTENCE,
        ),
        (
            "an archive of a project of another region",
            other_region_arn.clone(),
            Mutation::Archive,
            404,
            "ResourceNotFoundException",
            NOT_FOUND_SENTENCE,
        ),
        (
            "an update of a project of another region",
            other_region_arn,
            Mutation::Update(json!({ "name": "another region's project" })),
            404,
            "ResourceNotFoundException",
            NOT_FOUND_SENTENCE,
        ),
    ];

    for (case, identifier, mutation, status, error, sentence) in rows {
        let reply = match mutation {
            Mutation::Update(body) => update(&emulator, &identifier, body).await,
            Mutation::Archive => archive(&emulator, &identifier).await,
        };
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected HTTP {status}, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some(error),
            "case {case:?}: expected {error}, got {:?}",
            reply.error
        );
        assert_eq!(
            reply.text("message"),
            sentence,
            "case {case:?}: expected the sentence {sentence:?}, got {:?}",
            reply.get("message")
        );
        let read = get(&emulator, &live_id).await;
        assert_eq!(
            read.body, live.body,
            "case {case:?}: a refused mutation writes nothing, expected the project to read \
             back as {:?}, got {:?}",
            live.body, read.body
        );
    }
}

/// How one refusal is answered: the HTTP status, the wire error type and the sentence.
type Refusal = (u16, &'static str, &'static str);

/// One row of the field-choice table: what the body is about, the body itself, and the
/// refusal the REQUEST alone owes — `None` when the addressed project is what answers it.
type FieldChoiceRow = (&'static str, Value, Option<Refusal>);

/// What the `projectIdentifier` of one field-choice row names.
#[derive(Clone, Copy)]
enum AddressedProject {
    /// A project this account holds, active, addressed by its id.
    LiveById,
    /// The same, addressed by its ARN.
    LiveByArn,
    /// A project this account holds that an archive has moved to the terminal status.
    Archived,
    /// The project every account holds without having created it, by its id.
    DefaultById,
    /// The same, by its ARN.
    DefaultByArn,
    /// An id of this service's own form that no create ever minted.
    NeverMinted,
    /// A project this account really holds, in a region this endpoint does not serve.
    AnotherRegion,
}

impl AddressedProject {
    /// How the row names itself in every assertion it makes.
    fn description(self) -> &'static str {
        match self {
            Self::LiveById => "a live project by its id",
            Self::LiveByArn => "a live project by its ARN",
            Self::Archived => "an archived project",
            Self::DefaultById => "the default project by its id",
            Self::DefaultByArn => "the default project by its ARN",
            Self::NeverMinted => "an id that was never minted",
            Self::AnotherRegion => "a project of another region",
        }
    }
}

/// How a well-formed update — one naming exactly one mutable field — of the addressed project
/// is answered.
enum Served {
    /// The update is taken, and what it carried is what the project then reports.
    Accepted,
    /// The update is refused this way.
    Refused(Refusal),
}

/// Stages the project one row addresses, and hands back the identifier it is addressed by
/// beside how a well-formed update of it is answered.
async fn addressed(emulator: &Emulator, which: AddressedProject) -> (String, Served) {
    match which {
        AddressedProject::LiveById => {
            let live = created_project(emulator, "a live project", "default").await;
            (live.text("id"), Served::Accepted)
        }
        AddressedProject::LiveByArn => {
            let live = created_project(emulator, "a live project", "default").await;
            (live.text("arn"), Served::Accepted)
        }
        AddressedProject::Archived => {
            let project = created_project(emulator, "a project about to be archived", "none").await;
            let id = project.text("id");
            let archived = archive(emulator, &id).await;
            assert_eq!(
                archived.status, 200,
                "staging {}: the archive must answer 200, got {} {:?}",
                which.description(),
                archived.status,
                archived.body
            );
            (
                id,
                Served::Refused((400, "ValidationException", ARCHIVED_NOT_UPDATABLE)),
            )
        }
        AddressedProject::DefaultById => (
            DEFAULT_PROJECT.to_string(),
            Served::Refused((400, "ValidationException", DEFAULT_NOT_UPDATABLE)),
        ),
        AddressedProject::DefaultByArn => (
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{DEFAULT_PROJECT}"),
            Served::Refused((400, "ValidationException", DEFAULT_NOT_UPDATABLE)),
        ),
        AddressedProject::NeverMinted => (
            "proj_bbbbbbbbbbbbbbbbbbbb".to_string(),
            Served::Refused((404, "ResourceNotFoundException", NOT_FOUND_SENTENCE)),
        ),
        AddressedProject::AnotherRegion => {
            let elsewhere = emulator
                .call_in_region(
                    OTHER_REGION,
                    "POST",
                    PROJECTS_URI,
                    Some(json!({ "name": "a project of another region" })),
                )
                .await;
            assert_eq!(
                elsewhere.status, 200,
                "staging {}: the create in {OTHER_REGION} must answer 200, got {} {:?}",
                which.description(),
                elsewhere.status,
                elsewhere.body
            );
            (
                elsewhere.text("arn"),
                Served::Refused((404, "ResourceNotFoundException", NOT_FOUND_SENTENCE)),
            )
        }
    }
}

/// The bodies every identifier is driven with: the two the cross-member rule answers on the
/// request alone, each with the status, error type and sentence it owes, and the two it admits
/// — one per mutable field — which the addressed project answers instead (`None`).
fn field_choice_bodies() -> Vec<FieldChoiceRow> {
    vec![
        (
            "a body naming no mutable field",
            json!({}),
            Some((400, "ValidationException", NO_FIELD_SENTENCE)),
        ),
        (
            "a body naming both mutable fields",
            json!({ "name": "named beside a retention mode", "dataRetention": { "mode": "aws_review" } }),
            Some((400, "ValidationException", RETENTION_NOT_ALONE_SENTENCE)),
        ),
        (
            "a body naming the name on its own",
            json!({ "name": "renamed by the field-choice table" }),
            None,
        ),
        (
            "a body naming dataRetention on its own",
            json!({ "dataRetention": { "mode": "provider_data_share" } }),
            None,
        ),
    ]
}

#[tokio::test]
async fn the_field_choice_is_answered_before_the_project_is_resolved() {
    let emulator = emulator();

    for which in [
        AddressedProject::LiveById,
        AddressedProject::LiveByArn,
        AddressedProject::Archived,
        AddressedProject::DefaultById,
        AddressedProject::DefaultByArn,
        AddressedProject::NeverMinted,
        AddressedProject::AnotherRegion,
    ] {
        for (body_case, body, decided_by_the_request) in field_choice_bodies() {
            // A fresh project per row, so a row the service TAKES cannot change what the next
            // row addresses.
            let (identifier, served) = addressed(&emulator, which).await;
            let case = format!("{body_case} against {}", which.description());

            // The refusal the row expects: the one the body owes whatever it addresses, else
            // the one the addressed project owes a well-formed update.
            let expected = decided_by_the_request.or(match served {
                Served::Accepted => None,
                Served::Refused(refusal) => Some(refusal),
            });
            // A row that expects a refusal reads the project FIRST, so what it reads after the
            // refusal is compared against the state the refusal was supposed to leave alone.
            let before = if expected.is_some() {
                Some(get(&emulator, &identifier).await)
            } else {
                None
            };

            let reply = update(&emulator, &identifier, body.clone()).await;

            match expected {
                Some((status, error, sentence)) => {
                    assert_eq!(
                        reply.status, status,
                        "case {case:?}: expected HTTP {status}, got {} {:?}",
                        reply.status, reply.body
                    );
                    assert_eq!(
                        reply.error.as_deref(),
                        Some(error),
                        "case {case:?}: expected {error}, got {:?}",
                        reply.error
                    );
                    assert_eq!(
                        reply.text("message"),
                        sentence,
                        "case {case:?}: expected the sentence {sentence:?}, got {:?}",
                        reply.get("message")
                    );
                    // A refused update writes nothing: the addressed project reads back
                    // exactly as it did before the refusal — including as the same absence.
                    let before = before.expect("a refused row read the project first");
                    let after = get(&emulator, &identifier).await;
                    assert_eq!(
                        (after.status, &after.body),
                        (before.status, &before.body),
                        "case {case:?}: a refused update writes nothing, expected the read to \
                         answer {} {:?}, got {} {:?}",
                        before.status,
                        before.body,
                        after.status,
                        after.body
                    );
                }
                None => {
                    assert_eq!(
                        reply.status, 200,
                        "case {case:?}: UpdateProject must answer 200, got {} {:?}",
                        reply.status, reply.body
                    );
                    // What the one admitted field carried is what the response reports.
                    for (member, value) in body.as_object().expect("the row carries an object") {
                        assert_eq!(
                            reply.get(member),
                            *value,
                            "case {case:?}: expected {member} to be reported as {value:?}, got \
                             {:?}",
                            reply.get(member)
                        );
                    }
                    let read = get(&emulator, &identifier).await;
                    assert_eq!(
                        read.body, reply.body,
                        "case {case:?}: expected the read to report the updated project {:?}, \
                         got {:?}",
                        reply.body, read.body
                    );
                }
            }
        }
    }
}
