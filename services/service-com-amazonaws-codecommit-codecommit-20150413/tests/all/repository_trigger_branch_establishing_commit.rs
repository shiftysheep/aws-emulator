// SPDX-License-Identifier: CC0-1.0

//! Which class of reference change a repository trigger reports for the commit that
//! ESTABLISHES a branch, read where a client reads it: off the Amazon SQS queue
//! subscribed to the topic the trigger names.
//!
//! THE RULE UNDER TEST: a trigger runs on the classes of reference change it names —
//! `createReference`, `updateReference`, `deleteReference`, beside the `all` that stands
//! for every one (`smithy_query(query="shape",shape="RepositoryTriggerEventEnum")`) — and
//! the class one write is, for the trigger that runs on it and for the flags the record it
//! delivers carries, is the change the CALL itself makes to the reference. A call whose own
//! change is a COMMIT on a branch (`PutFile`, `CreateCommit`, `DeleteFile`, the merges)
//! leaves that branch at a new tip, so it is an update of that branch's reference and its
//! record carries neither `created` nor `deleted` — including the commit that establishes
//! the branch of a repository that holds none, because what the caller asked that call to
//! change is the branch's content, not the existence of a reference. A call whose own change
//! IS the reference (`CreateBranch`) creates one the repository did not hold, and its record
//! carries `created`.
//!
//! The rows differ along what the rule generalises over: the call that makes the write
//! (`PutFile`, `CreateCommit`, `CreateBranch`), whether the branch existed before it, and
//! the branch name it writes. Each row stores the same three triggers — one naming
//! `createReference`, one naming `updateReference`, one naming `all` — so which of them runs
//! is decided by the class of the write alone, and reads back both the triggers that ran and
//! the `(ref, commit, created, deleted)` their records name.
//!
//! Everything is driven over the real wire path: this service, Amazon SNS and Amazon SQS on
//! ONE shared engine, with the topic and its queue subscription created through those
//! services' own APIs, so the records are the ones a subscriber really received.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{base64, ok, string_at};
use crate::repository_trigger_test_notifications::{
    awaited_records, create_branch, emulator, given_topic, put_file, put_triggers,
};

/// The members a record marks the two classes that are not a move with, spelled out here
/// rather than imported from the service crate, so a wrong constant in the implementation
/// cannot make this suite pass.
const CREATED_MEMBER: &str = "created";
const DELETED_MEMBER: &str = "deleted";

/// The trigger naming each class of reference change, and the one naming every class.
const ON_CREATE: &str = "on-create";
const ON_UPDATE: &str = "on-update";
const ON_EVERYTHING: &str = "on-everything";

/// Which call a row makes its reference write with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// The repository's FIRST commit, written through `PutFile`: the branch it names does
    /// not exist and the commit establishes it.
    FirstCommitThroughPutFile,
    /// The repository's FIRST commit, written through `CreateCommit`.
    FirstCommitThroughCreateCommit,
    /// A commit through `PutFile` on a branch that already has one.
    NextCommitThroughPutFile,
    /// A reference `CreateBranch` adds at a commit the repository already holds.
    ReferenceThroughCreateBranch,
}

impl Write {
    /// The branch the row seeds before it stores its triggers, or `None` for a row whose
    /// write is the repository's first commit. A write on an existing branch seeds THAT
    /// branch; a reference added at a commit seeds another one, since the name it adds must
    /// be a name the repository does not hold. The seeding write must deliver nothing of its
    /// own, which is why it is made before the triggers are stored.
    fn seeded_branch(self, branch: &'static str) -> Option<&'static str> {
        match self {
            Self::FirstCommitThroughPutFile | Self::FirstCommitThroughCreateCommit => None,
            Self::NextCommitThroughPutFile => Some(branch),
            Self::ReferenceThroughCreateBranch => Some("main"),
        }
    }

    /// Whether the record of this write marks the reference `created`.
    fn creates_the_reference(self) -> bool {
        self == Self::ReferenceThroughCreateBranch
    }

    /// The triggers this class of write runs, in the order this suite asserts them (sorted
    /// by name): the one naming its class, and the one naming every class.
    fn triggers(self) -> Vec<String> {
        let mut names = ::std::vec![
            ON_EVERYTHING.to_string(),
            if self.creates_the_reference() {
                ON_CREATE.to_string()
            } else {
                ON_UPDATE.to_string()
            },
        ];
        names.sort();
        names
    }
}

/// The `(ref, commit, created, deleted)` one record's single reference names.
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

/// Write one commit through `CreateCommit`, answering its id. `parent` is the commit it is
/// written on top of, which the first commit of a repository has none of.
async fn create_commit(
    router: &MultiServiceRouter,
    repository: &str,
    branch: &str,
    parent: Option<&str>,
    content: &[u8],
) -> String {
    let mut body = json!({
        "repositoryName": repository,
        "branchName": branch,
        "commitMessage": "a revision",
        "putFiles": [{ "filePath": "README.md", "fileContent": base64(content) }],
    });
    if let Some(parent) = parent {
        body["parentCommitId"] = json!(parent);
    }
    string_at(&ok(router, "CreateCommit", &body).await, "/commitId")
}

/// Store the three triggers every row reads through on `repository`, all of them applying to
/// every branch, so the class of the write is what decides which of them runs.
async fn given_triggers(router: &MultiServiceRouter, repository: &str, destination: &str) -> String {
    put_triggers(
        router,
        repository,
        &json!([
            {
                "name": ON_CREATE,
                "destinationArn": destination,
                "events": ["createReference"],
            },
            {
                "name": ON_UPDATE,
                "destinationArn": destination,
                "events": ["updateReference"],
            },
            {
                "name": ON_EVERYTHING,
                "destinationArn": destination,
                "events": ["all"],
            },
        ]),
    )
    .await
}

#[tokio::test]
async fn a_commit_that_establishes_a_branch_is_reported_as_an_update_of_its_reference() {
    let router = emulator();
    let (destination, queue) = given_topic(&router, "branch-establishing-commits").await;

    // (case, the write, the branch it writes)
    let rows: &[(&str, Write, &str)] = &[
        (
            "the repository's first commit, through PutFile",
            Write::FirstCommitThroughPutFile,
            "main",
        ),
        (
            "the repository's first commit on a branch named something else",
            Write::FirstCommitThroughPutFile,
            "trunk",
        ),
        (
            "the repository's first commit, through CreateCommit",
            Write::FirstCommitThroughCreateCommit,
            "develop",
        ),
        (
            "a commit on a branch that already has one",
            Write::NextCommitThroughPutFile,
            "main",
        ),
        (
            "a reference added at a commit the repository holds",
            Write::ReferenceThroughCreateBranch,
            "feature-work",
        ),
    ];

    for (index, (case, write, branch)) in rows.iter().enumerate() {
        // Each row gets a repository of its own, because the commit that establishes a
        // branch is only possible in a repository that holds none.
        let repository = format!("establishing-commit-{index}");
        ok(
            &router,
            "CreateRepository",
            &json!({ "repositoryName": repository }),
        )
        .await;
        // A row that needs a commit to write on top of makes it BEFORE its triggers are
        // stored, so nothing that seeding write does is delivered.
        let mut seed: Option<String> = None;
        if let Some(seeded) = write.seeded_branch(branch) {
            seed = Some(put_file(&router, &repository, seeded, None, b"# seed\n").await);
        }
        let configuration_id = given_triggers(&router, &repository, &destination).await;

        let named_commit = match write {
            Write::FirstCommitThroughPutFile => {
                put_file(&router, &repository, branch, None, b"# first\n").await
            }
            Write::FirstCommitThroughCreateCommit => {
                create_commit(&router, &repository, branch, None, b"# first\n").await
            }
            Write::NextCommitThroughPutFile => {
                put_file(
                    &router,
                    &repository,
                    branch,
                    seed.as_deref(),
                    b"# a later revision\n",
                )
                .await
            }
            Write::ReferenceThroughCreateBranch => {
                let at = seed
                    .clone()
                    .unwrap_or_else(|| panic!("case {case:?}: the row seeds a commit"));
                create_branch(&router, &repository, branch, &at).await;
                at
            }
        };

        let expected = write.triggers();
        let arrived = awaited_records(&router, &queue, expected.len()).await;
        let ran = triggers_that_ran(&arrived);
        assert_eq!(
            ran, expected,
            "case {case:?}: expected the triggers {expected:?} to run, got {ran:?} from \
             {arrived:?}"
        );

        let wanted_reference = (
            format!("refs/heads/{branch}"),
            named_commit.clone(),
            write.creates_the_reference(),
            false,
        );
        for record in &arrived {
            let entry = record["Records"][0].clone();
            assert_eq!(
                entry["eventTriggerConfigId"].as_str(),
                Some(configuration_id.as_str()),
                "case {case:?}: every record names the configuration it belongs to, got {entry}"
            );
            let named = reference_of(case, record);
            assert_eq!(
                named, wanted_reference,
                "case {case:?}: the record must name (ref, commit, created, deleted) \
                 {wanted_reference:?}, got {named:?}"
            );
        }
    }
}
