// SPDX-License-Identifier: CC0-1.0

//! What a delivered trigger record says about the REFERENCE WRITE it reports, read where a
//! client reads it: off the Amazon SQS queue subscribed to the topic the trigger names.
//!
//! THE RULE UNDER TEST: `RepositoryTriggerEventEnum` declares three classes of reference
//! write — `createReference`, `updateReference`, `deleteReference`, beside the `all` that
//! stands for every one (`smithy_query(query="shape",shape="RepositoryTriggerEventEnum")`) —
//! and a trigger runs on the classes it names, so a record has to say WHICH class it
//! reports; that is the documented reason those event types exist. A record states it on the
//! reference it names, the way a git reference update states one: a reference the repository
//! did not hold before carries `created`, since it has no object name it moved from; one the
//! repository no longer holds carries `deleted` at the commit that reference HELD, which is
//! what tells its consumer which work the removal took away; and a reference that moved from
//! one commit to another carries neither, because both ends of that update are real commits.
//!
//! So a consumer routing on the event type reads one record and knows the class, whichever
//! trigger delivered it — the one naming that class alone, or the one naming `all`.
//!
//! The rows differ along what the rule generalises over: the class of write (a reference
//! created, moved and removed), the operation that makes it (`CreateBranch`, `PutFile`,
//! `CreateCommit`, `DeleteFile`, `DeleteBranch`), the trigger that delivers it (one naming
//! that class alone and one naming `all`), and the branch it is on (a branch the triggers
//! name and one they do not).
//!
//! Everything is driven over the real wire path: this service, Amazon SNS and Amazon SQS on
//! ONE shared engine, with the topic and its queue subscription created through those
//! services' own APIs, so the records are the ones a subscriber really received.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{base64, ok, string_at, REGION};
use crate::repository_trigger_test_notifications::{
    awaited_records, create_branch, emulator, given_topic, put_file, put_triggers,
};

/// The members a record marks the two classes that are not a move with, spelled out here
/// rather than imported from the service crate, so a wrong constant in the implementation
/// cannot make this suite pass.
const CREATED_MEMBER: &str = "created";
const DELETED_MEMBER: &str = "deleted";

/// The file a row adds and then removes, beside the one `PutFile` writes.
const EXTRA_FILE: &str = "added.txt";

/// Which class of reference write a row makes, and through which operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// A reference the repository did not hold, through `CreateBranch`.
    CreateBranch,
    /// A commit on a branch that already has one, through `PutFile`.
    PutFile,
    /// A commit adding [`EXTRA_FILE`], through `CreateCommit`.
    AddFile,
    /// A commit removing [`EXTRA_FILE`], through `DeleteFile`.
    RemoveFile,
    /// A reference the repository no longer holds, through `DeleteBranch`.
    DeleteBranch,
}

/// What the record of this class of write marks the reference with, or `None` for the move
/// between two commits, which is marked by neither member.
fn marked_with(write: Write) -> Option<&'static str> {
    match write {
        Write::CreateBranch => Some(CREATED_MEMBER),
        Write::DeleteBranch => Some(DELETED_MEMBER),
        Write::PutFile | Write::AddFile | Write::RemoveFile => None,
    }
}

/// The `(ref, commit, created, deleted)` one record's single reference names — what a
/// consumer routing on the event type reads off it.
fn reference_of(case: &str, record: &Value) -> (String, String, bool, bool) {
    let entry = record["Records"][0].clone();
    let references = entry["codecommit"]["references"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no codecommit.references in {entry}"))
        .clone();
    assert_eq!(
        references.len(),
        1,
        "case {case:?}: one write names one reference, got {references:?}"
    );
    let reference = references[0].clone();
    (
        reference["ref"].as_str().unwrap_or_default().to_string(),
        reference["commit"].as_str().unwrap_or_default().to_string(),
        reference[CREATED_MEMBER] == Value::Bool(true),
        reference[DELETED_MEMBER] == Value::Bool(true),
    )
}

/// The trigger names of `records`, sorted: which triggers one write ran.
fn triggers_that_ran(records: &[Value]) -> Vec<String> {
    let mut names: Vec<String> = records
        .iter()
        .map(|record| {
            record["Records"][0]["eventTriggerName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    names.sort();
    names
}

/// Write one commit through `CreateCommit` or `DeleteFile`, answering its id.
async fn commit_through(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> String {
    string_at(&ok(router, operation, body).await, "/commitId")
}

#[tokio::test]
async fn each_record_states_the_class_of_reference_write_it_reports() {
    let router = emulator();
    let repository = "reference-class-records";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let repository_arn = format!(
        "arn:aws:codecommit:{REGION}:{}:{repository}",
        engine::emulator_account_id()
    );
    let (destination, queue) = given_topic(&router, "reference-class-records").await;
    let seed = put_file(&router, repository, "main", None, b"# seed\n").await;

    // Four triggers of ONE configuration on one topic: one per class of reference write,
    // each carrying its own custom data, and one naming the value that stands for every
    // class. Every trigger applies to every branch, so which of them runs is decided by the
    // class of write alone.
    let configuration_id = put_triggers(
        &router,
        repository,
        &json!([
            {
                "name": "on-create",
                "destinationArn": destination,
                "events": ["createReference"],
                "customData": "created",
            },
            {
                "name": "on-update",
                "destinationArn": destination,
                "events": ["updateReference"],
                "customData": "updated",
            },
            {
                "name": "on-delete",
                "destinationArn": destination,
                "events": ["deleteReference"],
                "customData": "removed",
            },
            {
                "name": "on-everything",
                "destinationArn": destination,
                "events": ["all"],
                "customData": "every class",
            },
        ]),
    )
    .await;

    // (case, the write, the branch it writes, the triggers it must run)
    let rows: &[(&str, Write, &str, &[&str])] = &[
        (
            "a reference the repository did not hold",
            Write::CreateBranch,
            "topic-work",
            &["on-create", "on-everything"],
        ),
        (
            "a commit on that reference",
            Write::PutFile,
            "topic-work",
            &["on-everything", "on-update"],
        ),
        (
            "a commit written through CreateCommit",
            Write::AddFile,
            "topic-work",
            &["on-everything", "on-update"],
        ),
        (
            "a commit written through DeleteFile",
            Write::RemoveFile,
            "topic-work",
            &["on-everything", "on-update"],
        ),
        (
            "a commit on another branch of the same repository",
            Write::PutFile,
            "main",
            &["on-everything", "on-update"],
        ),
        (
            "a reference the repository no longer holds",
            Write::DeleteBranch,
            "topic-work",
            &["on-delete", "on-everything"],
        ),
    ];

    // Where each branch's reference stands, so a row writes on top of the commit the one
    // before it left — and a removal knows the commit its record has to name.
    let mut tips: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    tips.insert("main".to_string(), seed.clone());

    let mut records: Vec<Value> = Vec::new();
    for (index, (case, write, branch, expected)) in rows.iter().enumerate() {
        let parent = tips.get(*branch).cloned();
        // The commit the record of this write has to name: where the reference stands
        // afterwards, and for a removal the commit the reference HELD.
        let named_commit = match write {
            Write::CreateBranch => {
                let at = tips
                    .get("main")
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: main holds no tip"));
                create_branch(&router, repository, branch, &at).await;
                at
            }
            Write::PutFile => {
                put_file(
                    &router,
                    repository,
                    branch,
                    parent.as_deref(),
                    format!("# revision {index}\n").as_bytes(),
                )
                .await
            }
            Write::AddFile => {
                commit_through(
                    &router,
                    "CreateCommit",
                    &json!({
                        "repositoryName": repository,
                        "branchName": branch,
                        "parentCommitId": parent,
                        "commitMessage": "a file added",
                        "putFiles": [{
                            "filePath": EXTRA_FILE,
                            "fileContent": base64(format!("added at row {index}\n").as_bytes()),
                        }],
                    }),
                )
                .await
            }
            Write::RemoveFile => {
                commit_through(
                    &router,
                    "DeleteFile",
                    &json!({
                        "repositoryName": repository,
                        "branchName": branch,
                        "filePath": EXTRA_FILE,
                        "parentCommitId": parent,
                        "commitMessage": "a file removed",
                    }),
                )
                .await
            }
            Write::DeleteBranch => {
                ok(
                    &router,
                    "DeleteBranch",
                    &json!({ "repositoryName": repository, "branchName": branch }),
                )
                .await;
                parent
                    .clone()
                    .unwrap_or_else(|| panic!("case {case:?}: {branch} holds no tip"))
            }
        };
        match write {
            Write::DeleteBranch => {
                tips.remove(*branch);
            }
            _ => {
                tips.insert((*branch).to_string(), named_commit.clone());
            }
        }

        // Each look DELETES what it received, so a row's poll reports exactly the records
        // that arrived for its own write.
        let arrived = awaited_records(&router, &queue, expected.len()).await;
        records.extend(arrived.iter().cloned());
        let ran = triggers_that_ran(&arrived);
        let wanted: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            ran, wanted,
            "case {case:?}: expected the triggers {wanted:?} to run, got {ran:?} from {arrived:?}"
        );

        let marked = marked_with(*write);
        let wanted_reference = (
            format!("refs/heads/{branch}"),
            named_commit.clone(),
            marked == Some(CREATED_MEMBER),
            marked == Some(DELETED_MEMBER),
        );
        for record in &arrived {
            let entry = record["Records"][0].clone();
            assert_eq!(
                (
                    entry["eventSourceARN"].as_str(),
                    entry["eventTriggerConfigId"].as_str()
                ),
                (Some(repository_arn.as_str()), Some(configuration_id.as_str())),
                "case {case:?}: every record names the repository and the configuration it \
                 belongs to, got {entry}"
            );
            let named = reference_of(case, record);
            assert_eq!(
                named, wanted_reference,
                "case {case:?}: the record must name (ref, commit, created, deleted) \
                 {wanted_reference:?}, got {named:?}"
            );
        }
    }

    // Every class was reported by the trigger naming it alone AND by the one naming `all`,
    // which is what makes the event types routable: the custom data each carries says which
    // trigger a consumer is reading.
    let delivered: BTreeSet<String> = records
        .iter()
        .map(|record| {
            record["Records"][0]["customData"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        delivered,
        ["created", "every class", "removed", "updated"]
            .into_iter()
            .map(str::to_string)
            .collect::<BTreeSet<String>>(),
        "every trigger that ran must carry its own custom data, got {delivered:?}"
    );
}
