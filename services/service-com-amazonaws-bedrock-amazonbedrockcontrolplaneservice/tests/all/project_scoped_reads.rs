// SPDX-License-Identifier: CC0-1.0

//! The PROJECT a catalogue read is scoped to, driven end to end through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! An operation that carries an optional `projectIdentifier` is scoped to that project, so
//! the scope is resolved before the call is served, and "a project that doesn't exist or is
//! archived causes a `ValidationException`"
//! (`smithy_query(query="doc",shape="GetFoundationModelRequest",member="projectIdentifier")`,
//! the same sentence on every member of this kind). Which half of that rule the scope broke is
//! what the refusal states, each a fixed sentence of the project family with no identifier, no
//! account and no region in it: an identifier naming no project of this account — in either
//! spelling `ProjectIdentifier` admits, the bare id and the `project/<id>` ARN — gets "The
//! requested project was not found.", and one naming a project that is no longer `active` gets
//! "The requested project is not active.". A project the account really holds and has not
//! archived is served, and so is `default`, the id `ProjectResourceId` documents as "the
//! account's default project" (`smithy_query(query="shape",shape="ProjectResourceId")`), which
//! no call archives. `GetProject`, which is ADDRESSED by the project rather than scoped to it,
//! answers the not-found sentence under its own modelled `ResourceNotFoundException` (404) and
//! keeps reporting an archived project.
//!
//! # What the tables below generalise over
//!
//! [`a_project_scoped_read_resolves_the_project_it_is_scoped_to`] crosses every operation of
//! this service that carries an optional `projectIdentifier` and is implemented
//! (`GetFoundationModel`, `ListFoundationModels`, `GetInferenceProfile`,
//! `ListInferenceProfiles` —
//! `smithy_query(query="operation",operation="GetFoundationModel,ListFoundationModels,GetInferenceProfile,ListInferenceProfiles")`)
//! with the identifiers a scope arrives as: a project this account created (bare id and ARN),
//! the default project (bare id and ARN), an id nothing created, an id of the generated form
//! nothing created, the ARN spelling of one, a project of ANOTHER region, and a bare word.
//! [`a_project_scoped_read_requires_the_project_to_be_active`] crosses the same operations
//! with the lifecycle the scope resolved to — a project still active, the same project once
//! archived in either spelling, the default project, and no scope at all — so the half of the
//! rule the status decides is driven for each of them.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// The sentence a project that is not there is reported with. Spelled out here rather than
/// read off the crate, so a re-wording of it fails this suite instead of following it.
const PROJECT_NOT_FOUND: &str = "The requested project was not found.";

/// The sentence a scope naming a project that is no longer `active` is refused with — the
/// other half of one member's rule, spelled out here for the same reason.
const PROJECT_NOT_ACTIVE: &str = "The requested project is not active.";

/// `ProjectStatus` — the terminal state an archive moves a project to.
const STATUS_ARCHIVED: &str = "archived";

/// A region these suites do NOT sign for, so a project created in it is another
/// account-region's project.
const OTHER_REGION: &str = "eu-central-1";

/// A model the published catalogue offers, which is what makes the read itself serveable.
const MODEL_ID: &str = "amazon.nova-lite-v1:0";

/// The ARN spelling of the project `id` in `region`, as `ProjectArn` spells it.
fn project_arn(region: &str, id: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:project/{id}")
}

/// Create a project in `region` and hand back its `ProjectResourceId`.
async fn create_project(emu: &Emulator, region: &str, name: &str) -> String {
    let reply = emu
        .call_in_region(region, "POST", "/projects", Some(json!({ "name": name })))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreateProject must be accepted, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("id")
}

/// The four implemented operations that carry an optional `projectIdentifier`, each as the
/// request it is reached by: the path, and whether the scope travels in a query string that
/// already carries another parameter.
fn scoped_requests(profile: &str, project: &str) -> Vec<(String, String)> {
    vec![
        (
            "GetFoundationModel".to_string(),
            format!(
                "/foundation-models/{}?projectIdentifier={}",
                label(MODEL_ID),
                label(project)
            ),
        ),
        (
            "ListFoundationModels".to_string(),
            format!("/foundation-models?projectIdentifier={}", label(project)),
        ),
        (
            "GetInferenceProfile".to_string(),
            format!(
                "/inference-profiles/{}?projectIdentifier={}",
                label(profile),
                label(project)
            ),
        ),
        (
            "ListInferenceProfiles".to_string(),
            format!("/inference-profiles?projectIdentifier={}", label(project)),
        ),
    ]
}

/// That one answer is a refusal of the scope, carrying `sentence`.
fn assert_refused(case: &str, reply: &Reply, sentence: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = reply.get("message").as_str().unwrap_or_default().to_string();
    assert_eq!(
        stated, sentence,
        "case {case:?}: expected {sentence:?}, got {stated:?}"
    );
}

/// The identifier of a published inference profile, read off the listing rather than written
/// out here, so the profile read has something to report when the scope resolves.
async fn published_profile(emu: &Emulator) -> String {
    let listing = emu.call("GET", "/inference-profiles", None).await;
    let summaries = listing.get("inferenceProfileSummaries");
    summaries
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("inferenceProfileId"))
        .and_then(Value::as_str)
        .expect("the published catalogue publishes at least one inference profile")
        .to_string()
}

#[tokio::test]
async fn a_project_scoped_read_resolves_the_project_it_is_scoped_to() {
    let emu = emulator();
    let held = create_project(&emu, REGION, "scoped reads").await;
    let elsewhere = create_project(&emu, OTHER_REGION, "another region's project").await;
    // A published cross-region inference profile exists in every region this catalogue
    // serves, so the profile read has something to report when the scope resolves.
    let profile = published_profile(&emu).await;

    // (case, the identifier the scope arrives as, whether this account holds that project)
    let scopes: Vec<(String, String, bool)> = vec![
        ("a project this account created".to_string(), held.clone(), true),
        (
            "the ARN of a project this account created".to_string(),
            project_arn(REGION, &held),
            true,
        ),
        (
            "the account's default project".to_string(),
            "default".to_string(),
            true,
        ),
        (
            "the ARN of the account's default project".to_string(),
            project_arn(REGION, "default"),
            true,
        ),
        (
            "a generated id nothing created".to_string(),
            "proj_aaaaaaaaaaaaaaaaaaaa".to_string(),
            false,
        ),
        (
            "the ARN of a generated id nothing created".to_string(),
            project_arn(REGION, "proj_aaaaaaaaaaaaaaaaaaaa"),
            false,
        ),
        ("a bare word".to_string(), "nope".to_string(), false),
        (
            "a project this account holds in another region".to_string(),
            elsewhere.clone(),
            false,
        ),
        (
            "the ARN of a project this account holds in another region".to_string(),
            project_arn(OTHER_REGION, &elsewhere),
            false,
        ),
    ];

    for (scope_case, project, held_here) in scopes {
        for (operation, path) in scoped_requests(&profile, &project) {
            let case = format!("{operation} / {scope_case}");
            let reply = emu.call("GET", &path, None).await;
            if held_here {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: a scope this account holds is served, got {} {:?}",
                    reply.status, reply.body
                );
            } else {
                assert_refused(&case, &reply, PROJECT_NOT_FOUND);
            }
        }
    }

    // The same misses, addressed BY the project rather than scoped to it: `GetProject`
    // answers the same sentence under the error its own model declares for a resource that is
    // not there.
    for (case, identifier) in [
        ("a generated id nothing created", "proj_aaaaaaaaaaaaaaaaaaaa".to_string()),
        ("a bare word", "nope".to_string()),
        (
            "a project this account holds in another region",
            elsewhere.clone(),
        ),
    ] {
        let reply = emu
            .call("GET", &format!("/projects/{}", label(&identifier)), None)
            .await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case \"GetProject / {case}\": expected 404 ResourceNotFoundException, got {} {:?}",
            reply.status,
            reply.body
        );
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            stated, PROJECT_NOT_FOUND,
            "case \"GetProject / {case}\": expected {PROJECT_NOT_FOUND:?}, got {stated:?}"
        );
    }
}

/// The same four operations WITHOUT a scope, so the row that drops `projectIdentifier` drives
/// exactly the request an SDK sends when the member is unset.
fn unscoped_requests(profile: &str) -> Vec<(String, String)> {
    vec![
        (
            "GetFoundationModel".to_string(),
            format!("/foundation-models/{}", label(MODEL_ID)),
        ),
        (
            "ListFoundationModels".to_string(),
            "/foundation-models".to_string(),
        ),
        (
            "GetInferenceProfile".to_string(),
            format!("/inference-profiles/{}", label(profile)),
        ),
        (
            "ListInferenceProfiles".to_string(),
            "/inference-profiles".to_string(),
        ),
    ]
}

/// RULE: a scope resolves only to a project that is still `active` — "a project that doesn't
/// exist or is archived causes a `ValidationException`" — so the same read that is served
/// while the project is active is refused once it is archived, in either spelling of its
/// identifier, while the UNSCOPED read and the `default` scope keep answering and the project
/// itself keeps reading back as archived.
#[tokio::test]
async fn a_project_scoped_read_requires_the_project_to_be_active() {
    let emu = emulator();
    let held = create_project(&emu, REGION, "scoped reads over a lifecycle").await;
    let profile = published_profile(&emu).await;

    // While the project is active, every scoped read of it is served — the control the
    // archived rows below are measured against.
    for (operation, path) in scoped_requests(&profile, &held) {
        let reply = emu.call("GET", &path, None).await;
        assert_eq!(
            reply.status, 200,
            "case \"{operation} / an active project\": a scope this account holds and has not \
             archived is served, got {} {:?}",
            reply.status, reply.body
        );
    }

    let archived = emu
        .call("POST", &format!("/projects/{}/archive", label(&held)), None)
        .await;
    assert_eq!(
        (archived.status, archived.text("status").as_str()),
        (200, STATUS_ARCHIVED),
        "case \"the archive\": expected 200 {STATUS_ARCHIVED:?}, got {} {:?}",
        archived.status,
        archived.body
    );

    // (case, the identifier the scope arrives as, the sentence it is refused with)
    let archived_scopes = [
        ("the archived project's id", held.clone(), PROJECT_NOT_ACTIVE),
        (
            "the archived project's ARN",
            project_arn(REGION, &held),
            PROJECT_NOT_ACTIVE,
        ),
        (
            "an id nothing created",
            "proj_aaaaaaaaaaaaaaaaaaaa".to_string(),
            PROJECT_NOT_FOUND,
        ),
    ];
    for (scope_case, project, sentence) in archived_scopes {
        for (operation, path) in scoped_requests(&profile, &project) {
            let case = format!("{operation} / {scope_case}");
            let reply = emu.call("GET", &path, None).await;
            assert_refused(&case, &reply, sentence);
        }
    }

    // The scopes an archive does not touch keep answering: the account's default project, and
    // no scope at all.
    for (scope_case, project) in [
        ("the account's default project", "default".to_string()),
        (
            "the ARN of the account's default project",
            project_arn(REGION, "default"),
        ),
    ] {
        for (operation, path) in scoped_requests(&profile, &project) {
            let reply = emu.call("GET", &path, None).await;
            assert_eq!(
                reply.status, 200,
                "case \"{operation} / {scope_case}\": a scope no archive touches is served, got \
                 {} {:?}",
                reply.status, reply.body
            );
        }
    }
    for (operation, path) in unscoped_requests(&profile) {
        let reply = emu.call("GET", &path, None).await;
        assert_eq!(
            reply.status, 200,
            "case \"{operation} / no scope at all\": an unscoped read is served, got {} {:?}",
            reply.status, reply.body
        );
    }

    // The refusals wrote nothing: the project still reads back archived.
    let read = emu
        .call("GET", &format!("/projects/{}", label(&held)), None)
        .await;
    assert_eq!(
        read.text("status"),
        STATUS_ARCHIVED,
        "case \"GetProject after the refusals\": expected {STATUS_ARCHIVED:?}, got {:?}",
        read.body
    );
}
