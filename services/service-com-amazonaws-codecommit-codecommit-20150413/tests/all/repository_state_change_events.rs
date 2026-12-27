// SPDX-License-Identifier: CC0-1.0

//! What EventBridge is told when a REFERENCE of a repository moves.
//!
//! THE RULE UNDER TEST: every write this service ACCEPTS that leaves a branch reference
//! pointing somewhere new — however the call is spelled, and whether the reference comes
//! into existence, moves between two commits or goes out of existence — publishes exactly
//! ONE envelope onto the account's default event bus, with no opt-in and no trigger
//! configuration, as `source` `aws.codecommit` with `detail-type` `CodeCommit Repository
//! State Change`, naming the REPOSITORY's ARN as the one entry of `resources`, and
//! carrying in `detail` the class of the transition (`referenceCreated`,
//! `referenceUpdated`, `referenceDeleted`), the kind of reference, the reference BOTH as
//! the bare name the API takes and as the fully qualified ref a git client sees, the
//! commit the reference points at after the write, the commit it pointed at before (left
//! out where there was none), the repository the write was on and the identity whose call
//! made it. A call this service REFUSES moves no reference, so it publishes NOTHING —
//! which is what lets a consumer tell a refused write from an accepted one — and a write
//! on a repository a rule is not scoped to reaches that rule's target not at all.
//!
//! The table below spans what the rule generalises over: the FACE of the write (a file
//! written, a branch created at a tip, a whole commit, a file deleted, a fast-forward
//! merge, a branch deleted), the CLASS of the transition each of those makes, and the
//! writes that publish nothing (two refusal classes, and an accepted write on another
//! repository).
//!
//! Source for the envelope: CodeCommit's EventBridge events are documented behaviour that
//! the Smithy model does not express — it models the control plane only — so the envelope's
//! fixed spellings are written out here as literals rather than imported from the
//! implementation, and every variable value asserted is one this run's own calls reported.
//!
//! Everything is driven over the real wire path: this service, EventBridge and Amazon SQS
//! are mounted on ONE shared engine, the rule and its target are created through
//! EventBridge's and SQS's own APIs, and every delivered envelope is read back through
//! SQS's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::pull_request_lifecycle_events::{
    delivered, drain, emulator, given_repository, given_target, CALLER,
};
use crate::repository_lifecycle::{base64, string_at, REGION};
use crate::wire::{caller_arn, ok_as, refusal_as};

/// The fixed spellings of the envelope a reference write is published as.
const EVENT_SOURCE: &str = "aws.codecommit";
const REPOSITORY_STATE_CHANGE: &str = "CodeCommit Repository State Change";
const REFERENCE_CREATED: &str = "referenceCreated";
const REFERENCE_UPDATED: &str = "referenceUpdated";
const REFERENCE_DELETED: &str = "referenceDeleted";
const REFERENCE_TYPE_BRANCH: &str = "branch";
const REFS_HEADS: &str = "refs/heads/";

/// The git object name a reference that points at nothing carries, which is what the
/// removal of a reference publishes as the commit it now points at: git's null object id,
/// forty zeros.
const NULL_OBJECT_ID: &str = "0000000000000000000000000000000000000000";

/// The branches this suite writes, and the paths the commits carry.
const MAIN: &str = "main";
const FEATURE: &str = "feature";
const SEED_FILE: &str = "seed.txt";
const EXTRA_FILE: &str = "extra.txt";
const REFUSED_FILE: &str = "refused.txt";

/// The repositories of this run: the one the rule is scoped to, and another whose writes
/// that rule must not be delivered.
const WATCHED: &str = "reference-events-watched";
const UNWATCHED: &str = "reference-events-unwatched";

/// One face of a reference write, which is one row of the table.
#[derive(Clone, Copy, Debug)]
enum Face {
    /// `PutFile` on a branch the repository does not hold: the reference comes into
    /// existence.
    PutFileCreatesTheBranch,
    /// `PutFile` on the branch it created: the reference moves.
    PutFileMovesTheBranch,
    /// `CreateBranch` at another branch's tip: a second reference comes into existence.
    CreateBranchAtATip,
    /// `CreateCommit`, which writes a whole file set rather than one file.
    CreateCommitOnTheBranch,
    /// `DeleteFile`, which leaves the branch at the commit that removed the path.
    DeleteFileOnTheBranch,
    /// `MergeBranchesByFastForward`, which moves the TARGET branch's reference.
    FastForwardMergeMovesTheTarget,
    /// `DeleteBranch`: the reference goes out of existence.
    DeleteBranchRemovesTheReference,
    /// `PutFile` naming a `parentCommitId` the branch has moved past: refused.
    RefusedForAStaleParent,
    /// `CreateBranch` naming a branch the repository already holds: refused.
    RefusedForAnExistingBranchName,
    /// An accepted write on a repository this rule is not scoped to.
    AnotherRepositorysWrite,
}

/// Every face, in the order one repository's history reaches them.
const FACES: [Face; 10] = [
    Face::PutFileCreatesTheBranch,
    Face::PutFileMovesTheBranch,
    Face::CreateBranchAtATip,
    Face::CreateCommitOnTheBranch,
    Face::DeleteFileOnTheBranch,
    Face::FastForwardMergeMovesTheTarget,
    Face::RefusedForAStaleParent,
    Face::RefusedForAnExistingBranchName,
    Face::AnotherRepositorysWrite,
    Face::DeleteBranchRemovesTheReference,
];

/// What the envelope of one accepted write must say, read off this run's own calls.
struct Published {
    /// The class of the transition: `detail.event`.
    event: &'static str,
    /// The BARE name of the reference the write moved.
    branch: &'static str,
    /// The commit the reference points at AFTER the write.
    commit_id: String,
    /// The commit it pointed at before, which a reference that came into existence has
    /// none of.
    old_commit_id: Option<String>,
}

/// Where the repository stands as the table walks it.
struct History {
    /// The first commit `main` ever held, which the refused write names as its parent.
    first: String,
    /// Where `main` points now.
    main_tip: String,
    /// Where `feature` points now.
    feature_tip: String,
}

/// Assert the envelope's fixed members and every variable one this run reported.
fn assert_envelope(
    case: &str,
    envelope: &Value,
    repository_arn: &str,
    repository_id: &str,
    published: &Published,
) {
    for (member, expected) in [
        ("source", EVENT_SOURCE.to_string()),
        ("detail-type", REPOSITORY_STATE_CHANGE.to_string()),
        ("region", REGION.to_string()),
        ("account", engine::emulator_account_id().to_string()),
    ] {
        assert_eq!(
            envelope[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: {member} must be {expected:?}, got {envelope}"
        );
    }
    assert_eq!(
        envelope["resources"],
        json!([repository_arn]),
        "case {case:?}: the repository ARN must be the one resource, got {envelope}"
    );
    assert!(
        envelope["time"].is_string(),
        "case {case:?}: the envelope must be stamped with when the write happened, got \
         {envelope}"
    );
    let detail = &envelope["detail"];
    for (member, expected) in [
        ("event", published.event.to_string()),
        ("referenceType", REFERENCE_TYPE_BRANCH.to_string()),
        ("referenceName", published.branch.to_string()),
        (
            "referenceFullName",
            format!("{REFS_HEADS}{}", published.branch),
        ),
        ("commitId", published.commit_id.clone()),
        ("repositoryName", WATCHED.to_string()),
        ("repositoryId", repository_id.to_string()),
        ("callerUserArn", caller_arn(CALLER)),
    ] {
        assert_eq!(
            detail[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: detail.{member} must be {expected:?}, got {envelope}"
        );
    }
    assert_eq!(
        detail["oldCommitId"].as_str(),
        published.old_commit_id.as_deref(),
        "case {case:?}: detail.oldCommitId must be {:?}, got {envelope}",
        published.old_commit_id
    );
}

/// Make the write `face` is, answering what it owes the bus — `None` for a write that owes
/// nothing at all.
async fn written(
    router: &MultiServiceRouter,
    face: Face,
    history: &mut History,
    unwatched_url: &str,
) -> Option<Published> {
    let case = format!("{face:?}");
    match face {
        Face::PutFileCreatesTheBranch => {
            let written = ok_as(
                router,
                CALLER,
                "PutFile",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": MAIN,
                    "filePath": SEED_FILE,
                    "fileContent": base64(b"seed\n"),
                    "commitMessage": "seed",
                }),
            )
            .await;
            let commit_id = string_at(&written, "/commitId");
            history.first.clone_from(&commit_id);
            history.main_tip.clone_from(&commit_id);
            Some(Published {
                event: REFERENCE_CREATED,
                branch: MAIN,
                commit_id,
                old_commit_id: None,
            })
        }
        Face::PutFileMovesTheBranch => {
            let old = history.main_tip.clone();
            let written = ok_as(
                router,
                CALLER,
                "PutFile",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": MAIN,
                    "filePath": SEED_FILE,
                    "fileContent": base64(b"seed\nand more\n"),
                    "commitMessage": "a revision",
                    "parentCommitId": &old,
                }),
            )
            .await;
            let commit_id = string_at(&written, "/commitId");
            history.main_tip.clone_from(&commit_id);
            Some(Published {
                event: REFERENCE_UPDATED,
                branch: MAIN,
                commit_id,
                old_commit_id: Some(old),
            })
        }
        Face::CreateBranchAtATip => {
            let commit_id = history.main_tip.clone();
            ok_as(
                router,
                CALLER,
                "CreateBranch",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": FEATURE,
                    "commitId": &commit_id,
                }),
            )
            .await;
            history.feature_tip.clone_from(&commit_id);
            Some(Published {
                event: REFERENCE_CREATED,
                branch: FEATURE,
                commit_id,
                old_commit_id: None,
            })
        }
        Face::CreateCommitOnTheBranch => {
            let old = history.feature_tip.clone();
            let written = ok_as(
                router,
                CALLER,
                "CreateCommit",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": FEATURE,
                    "parentCommitId": &old,
                    "commitMessage": "another file",
                    "putFiles": [{
                        "filePath": EXTRA_FILE,
                        "fileContent": base64(b"extra\n"),
                    }],
                }),
            )
            .await;
            let commit_id = string_at(&written, "/commitId");
            history.feature_tip.clone_from(&commit_id);
            Some(Published {
                event: REFERENCE_UPDATED,
                branch: FEATURE,
                commit_id,
                old_commit_id: Some(old),
            })
        }
        Face::DeleteFileOnTheBranch => {
            let old = history.feature_tip.clone();
            let written = ok_as(
                router,
                CALLER,
                "DeleteFile",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": FEATURE,
                    "filePath": EXTRA_FILE,
                    "parentCommitId": &old,
                    "commitMessage": "the file goes",
                }),
            )
            .await;
            let commit_id = string_at(&written, "/commitId");
            history.feature_tip.clone_from(&commit_id);
            Some(Published {
                event: REFERENCE_UPDATED,
                branch: FEATURE,
                commit_id,
                old_commit_id: Some(old),
            })
        }
        Face::FastForwardMergeMovesTheTarget => {
            let old = history.main_tip.clone();
            let merged = ok_as(
                router,
                CALLER,
                "MergeBranchesByFastForward",
                &json!({
                    "repositoryName": WATCHED,
                    "sourceCommitSpecifier": FEATURE,
                    "destinationCommitSpecifier": MAIN,
                    "targetBranch": MAIN,
                }),
            )
            .await;
            let commit_id = string_at(&merged, "/commitId");
            assert_eq!(
                commit_id, history.feature_tip,
                "case {case:?}: a fast-forward merge leaves the target at the source's tip, \
                 got {commit_id:?} for a source at {:?}",
                history.feature_tip
            );
            history.main_tip.clone_from(&commit_id);
            Some(Published {
                event: REFERENCE_UPDATED,
                branch: MAIN,
                commit_id,
                old_commit_id: Some(old),
            })
        }
        Face::DeleteBranchRemovesTheReference => {
            let old = history.feature_tip.clone();
            ok_as(
                router,
                CALLER,
                "DeleteBranch",
                &json!({ "repositoryName": WATCHED, "branchName": FEATURE }),
            )
            .await;
            Some(Published {
                event: REFERENCE_DELETED,
                branch: FEATURE,
                commit_id: NULL_OBJECT_ID.to_string(),
                old_commit_id: Some(old),
            })
        }
        Face::RefusedForAStaleParent => {
            let (code, _) = refusal_as(
                router,
                CALLER,
                "PutFile",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": MAIN,
                    "filePath": REFUSED_FILE,
                    "fileContent": base64(b"refused\n"),
                    "commitMessage": "refused",
                    "parentCommitId": &history.first,
                }),
                400,
            )
            .await;
            assert_eq!(
                code, "ParentCommitIdOutdatedException",
                "case {case:?}: a parent the branch has moved past is refused as an outdated \
                 parent, got {code:?}"
            );
            None
        }
        Face::RefusedForAnExistingBranchName => {
            let (code, _) = refusal_as(
                router,
                CALLER,
                "CreateBranch",
                &json!({
                    "repositoryName": WATCHED,
                    "branchName": MAIN,
                    "commitId": &history.main_tip,
                }),
                400,
            )
            .await;
            assert_eq!(
                code, "BranchNameExistsException",
                "case {case:?}: a branch the repository already holds is refused, got {code:?}"
            );
            None
        }
        Face::AnotherRepositorysWrite => {
            let written = ok_as(
                router,
                CALLER,
                "PutFile",
                &json!({
                    "repositoryName": UNWATCHED,
                    "branchName": MAIN,
                    "filePath": SEED_FILE,
                    "fileContent": base64(b"elsewhere\n"),
                    "commitMessage": "elsewhere",
                }),
            )
            .await;
            let commit_id = string_at(&written, "/commitId");
            // That write's OWN rule is what says this publication's delivery pass has run,
            // so the watched queue's emptiness below is a delivery withheld rather than one
            // still on its way.
            let arrived = delivered(router, unwatched_url, 1).await;
            assert_eq!(
                arrived.len(),
                1,
                "case {case:?}: the other repository's own rule must receive its envelope, got \
                 {arrived:?}"
            );
            assert_eq!(
                arrived[0]["detail"]["commitId"].as_str(),
                Some(commit_id.as_str()),
                "case {case:?}: that envelope must name the commit the write reported, got {}",
                arrived[0]
            );
            None
        }
    }
}

/// RULE: each face of an accepted reference write publishes exactly the one envelope that
/// write owes, and a refused write — or a write on a repository the rule is not scoped to
/// — publishes none to that rule's target.
#[tokio::test]
async fn every_reference_write_publishes_the_envelope_it_owes() {
    let router = emulator();
    let watched_arn = given_repository(&router, WATCHED).await;
    let unwatched_arn = given_repository(&router, UNWATCHED).await;
    let repository_id = string_at(
        &ok_as(
            &router,
            CALLER,
            "GetRepository",
            &json!({ "repositoryName": WATCHED }),
        )
        .await,
        "/repositoryMetadata/repositoryId",
    );

    let watched_url =
        given_target(&router, "watched-references", &reference_pattern(&watched_arn)).await;
    let unwatched_url = given_target(
        &router,
        "unwatched-references",
        &reference_pattern(&unwatched_arn),
    )
    .await;

    let mut history = History {
        first: String::new(),
        main_tip: String::new(),
        feature_tip: String::new(),
    };

    for face in FACES {
        let case = format!("{face:?}");
        let owed = written(&router, face, &mut history, &unwatched_url).await;
        match owed {
            Some(published) => {
                let arrived = delivered(&router, &watched_url, 1).await;
                assert_eq!(
                    arrived.len(),
                    1,
                    "case {case:?}: an accepted reference write publishes exactly one envelope, \
                     got {arrived:?}"
                );
                assert_envelope(&case, &arrived[0], &watched_arn, &repository_id, &published);
            }
            None => {
                let arrived = drain(&router, &watched_url).await;
                assert!(
                    arrived.is_empty(),
                    "case {case:?}: a write that moves no reference of this repository \
                     publishes nothing, got {arrived:?}"
                );
            }
        }
    }

    // And nothing else followed any of them.
    let left = drain(&router, &watched_url).await;
    assert!(
        left.is_empty(),
        "no write of the table publishes a second envelope, got {left:?}"
    );
}

/// The pattern a rule for one repository's reference events carries: the source and
/// detail-type this service publishes them under, scoped to that repository's ARN.
fn reference_pattern(repository_arn: &str) -> Value {
    json!({
        "source": [EVENT_SOURCE],
        "detail-type": [REPOSITORY_STATE_CHANGE],
        "resources": [repository_arn],
    })
}
