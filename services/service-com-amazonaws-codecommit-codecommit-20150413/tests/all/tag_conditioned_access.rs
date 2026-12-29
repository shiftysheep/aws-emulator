// SPDX-License-Identifier: CC0-1.0

//! Tag-based access control over this service's API: a grant conditioned on a tag of the
//! repository the call addresses.
//!
//! THE RULE: every call is authorized against the caller's identity-based policies
//! re-evaluated against the resource it addresses AS IT STANDS, so the tags that resource
//! carries at request time are the values of the `aws:ResourceTag/<key>` condition keys the
//! decision reads. A grant conditioned on a tag therefore admits the call exactly while the
//! addressed repository carries that pair: removing the tag from one repository revokes the
//! grant on THAT repository and on no other, and putting it back restores it — nothing is
//! cached, and nothing but the addressed resource's own tags decides the clause.
//!
//! The tables span what the rule generalises over: the operator families a tag clause is
//! written with, a key the repository carries and one it does not, a value that differs, a
//! repository carrying no tag at all, a repository this account holds no record of, several
//! operations under one grant, each of the repositories a batch names, and a call addressed
//! by a comment id — whose repository is resolved from state rather than named — and a
//! repository that was RENAMED, whose tags move with it. Every tag key and value here is
//! this suite's own; none of them is the pair of any one recording.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_identity_authorization::{
    assume_role_with_policy, emulator_with_sts, SESSION_ACCESS_KEY_ID,
};
use crate::harness::code_of;
use crate::repository_lifecycle::{base64, string_at, REGION};
use crate::wire::{call_as, fresh_client_request_token, ok_as, DEFAULT_ACCESS_KEY_ID};

/// The error an unauthorized call is refused with, and the status it travels with: the AWS
/// "Common Errors" table's `AccessDeniedException`, which this service's model declares no
/// shape of its own for.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The tag this suite's grants are conditioned on, and the value they name. A tag key is the
/// caller's to choose; these are the suite's own.
const TAG_KEY: &str = "access-team";
const TAG_VALUE: &str = "platform";

/// A second tag, so a row can turn on a key the repository carries beside the first one.
const OTHER_KEY: &str = "tier";
const OTHER_VALUE: &str = "gold";

/// The file every repository of this suite carries on its default branch, which is what a
/// `GetFile` the grant admits answers the bytes of.
const FILE_PATH: &str = "shared.txt";

/// The condition key naming one tag of the resource a request addresses, as IAM spells it:
/// `aws:ResourceTag/tag-key`.
fn resource_tag_key(tag_key: &str) -> String {
    format!("aws:ResourceTag/{tag_key}")
}

/// A `Condition` comparing one tag of the addressed resource under `operator`.
fn clause(operator: &str, tag_key: &str, stated: &str) -> Value {
    let key = resource_tag_key(tag_key);
    json!({ operator: { key: stated } })
}

/// The clause this suite's headline grant carries: the repository carries [`TAG_KEY`] with
/// [`TAG_VALUE`].
fn tagged_clause() -> Value {
    clause("StringEquals", TAG_KEY, TAG_VALUE)
}

/// A policy allowing `actions` on every resource, conditioned on `condition`.
fn allow_where(actions: &[&str], condition: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": actions,
            "Resource": "*",
            "Condition": condition,
        }],
    })
    .to_string()
}

/// Create the repository `name` carrying `tags`, with one file committed on its default
/// branch, as the ACCOUNT's own caller: the setup is not what is under test. Answers the
/// repository's ARN and the commit that file was written in.
async fn repository_with_tags(
    router: &MultiServiceRouter,
    name: &str,
    tags: &[(&str, &str)],
) -> (String, String) {
    let tags: serde_json::Map<String, Value> = tags
        .iter()
        .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
        .collect();
    let created = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "CreateRepository",
        &json!({ "repositoryName": name, "tags": Value::Object(tags) }),
    )
    .await;
    let written = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "PutFile",
        &json!({
            "repositoryName": name,
            "branchName": "main",
            "filePath": FILE_PATH,
            "fileContent": base64(format!("the bytes of {name}\n").as_bytes()),
            "commitMessage": format!("seed of {name}"),
        }),
    )
    .await;
    (
        string_at(&created, "/repositoryMetadata/Arn"),
        string_at(&written, "/commitId"),
    )
}

/// The sentence IAM refuses `action` on `resource` with for `principal`, for a request no
/// readable statement allows.
fn not_authorized(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: codecommit:{action} on resource: \
         {resource} because no identity-based policy allows the codecommit:{action} action"
    )
}

/// Assert the scoped session's `operation` on `body` was ADMITTED.
async fn assert_admitted(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) {
    let (status, payload) = call_as(router, SESSION_ACCESS_KEY_ID, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to be served, got {status} with {payload}"
    );
}

/// Assert the scoped session's `operation` on `body` was REFUSED as unauthorized, naming
/// `resource` in IAM's own sentence.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    principal: &str,
    operation: &str,
    body: &Value,
    resource: &str,
) {
    let (status, payload) = call_as(router, SESSION_ACCESS_KEY_ID, operation, body).await;
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {operation} to be refused, got {status} with {payload}"
    );
    let code = code_of(&payload);
    assert_eq!(
        code, ACCESS_DENIED,
        "case {case:?}: expected {ACCESS_DENIED}, got {payload}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(not_authorized(principal, operation, resource).as_str()),
        "case {case:?}: expected IAM's wording, got {payload}"
    );
}

/// The `GetFile` request for `repository`'s seeded file.
fn get_file(repository: &str) -> Value {
    json!({ "repositoryName": repository, "filePath": FILE_PATH })
}

/// The `repositoryName` request every single-repository operation of this suite carries.
fn names_repository(repository: &str) -> Value {
    json!({ "repositoryName": repository })
}

/// The repository name an ARN of this service names, which is its last field.
fn name_of(arn: &str) -> String {
    arn.rsplit(':')
        .next()
        .expect("a repository ARN names the repository last")
        .to_string()
}

/// How one row builds the request it sends from the repository's name.
type RequestFor = fn(&str) -> Value;

#[tokio::test]
async fn removing_a_tag_revokes_the_grant_conditioned_on_it_for_that_repository_alone() {
    // Two repositories carrying the same pair, and a grant naming the tag rather than
    // either repository: both are readable, the one the tag is removed from stops being
    // readable, the other keeps serving, and putting the tag back restores the read.
    let (router, engine) = emulator_with_sts();
    let (untagged, _) = repository_with_tags(&router, "revoked-one", &[(TAG_KEY, TAG_VALUE)]).await;
    let (kept, _) = repository_with_tags(&router, "revoked-two", &[(TAG_KEY, TAG_VALUE)]).await;
    let principal = assume_role_with_policy(
        &engine,
        &allow_where(&["codecommit:GetFile"], tagged_clause()),
    );

    // The positive control: the grant admits the read of both repositories while both
    // carry the pair.
    for arn in [&untagged, &kept] {
        assert_admitted(
            &router,
            "both repositories carrying the tag",
            "GetFile",
            &get_file(&name_of(arn)),
        )
        .await;
    }

    // The tag is removed from ONE repository.
    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "UntagResource",
        &json!({ "resourceArn": untagged, "tagKeys": [TAG_KEY] }),
    )
    .await;
    let listed = ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "ListTagsForResource",
        &json!({ "resourceArn": untagged }),
    )
    .await;
    assert_eq!(
        listed.pointer(&format!("/tags/{TAG_KEY}")),
        None,
        "the untag must leave the key off the repository's tags, got {listed}"
    );

    assert_refused(
        &router,
        "the repository the tag was removed from",
        &principal,
        "GetFile",
        &get_file(&name_of(&untagged)),
        &untagged,
    )
    .await;
    assert_admitted(
        &router,
        "the repository that kept the tag",
        "GetFile",
        &get_file(&name_of(&kept)),
    )
    .await;

    // Putting the pair back restores the read: the decision reads the tags as they stand,
    // so nothing of the earlier refusal is carried over.
    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "TagResource",
        &json!({ "resourceArn": untagged, "tags": { TAG_KEY: TAG_VALUE } }),
    )
    .await;
    assert_admitted(
        &router,
        "the repository the tag was put back on",
        "GetFile",
        &get_file(&name_of(&untagged)),
    )
    .await;
}

#[tokio::test]
async fn a_tag_clause_is_decided_from_the_tags_the_addressed_repository_carries() {
    // (case, the clause the grant carries — operator, tag key, the value it states — the
    //  tags the repository carries, whether the grant then admits the call)
    struct Case {
        label: &'static str,
        operator: &'static str,
        tag_key: &'static str,
        stated: &'static str,
        tags: &'static [(&'static str, &'static str)],
        admitted: bool,
    }
    let cases: &[Case] = &[
        Case {
            label: "the pair the clause names",
            operator: "StringEquals",
            tag_key: TAG_KEY,
            stated: TAG_VALUE,
            tags: &[(TAG_KEY, TAG_VALUE)],
            admitted: true,
        },
        Case {
            label: "another value for the key the clause names",
            operator: "StringEquals",
            tag_key: TAG_KEY,
            stated: TAG_VALUE,
            tags: &[(TAG_KEY, "payments")],
            admitted: false,
        },
        Case {
            label: "a repository carrying another key entirely",
            operator: "StringEquals",
            tag_key: TAG_KEY,
            stated: TAG_VALUE,
            tags: &[(OTHER_KEY, OTHER_VALUE)],
            admitted: false,
        },
        Case {
            label: "a repository carrying no tag at all",
            operator: "StringEquals",
            tag_key: TAG_KEY,
            stated: TAG_VALUE,
            tags: &[],
            admitted: false,
        },
        Case {
            label: "a pattern over a key the repository carries",
            operator: "StringLike",
            tag_key: OTHER_KEY,
            stated: "go*",
            tags: &[(OTHER_KEY, OTHER_VALUE)],
            admitted: true,
        },
        Case {
            label: "a pattern over a key the repository does not carry",
            operator: "StringLike",
            tag_key: OTHER_KEY,
            stated: "go*",
            tags: &[(TAG_KEY, TAG_VALUE)],
            admitted: false,
        },
        Case {
            label: "a negated comparison over a key the repository does not carry",
            operator: "StringNotEquals",
            tag_key: OTHER_KEY,
            stated: OTHER_VALUE,
            tags: &[(TAG_KEY, TAG_VALUE)],
            admitted: true,
        },
        Case {
            label: "a presence test satisfied by the key being carried",
            operator: "Null",
            tag_key: TAG_KEY,
            stated: "false",
            tags: &[(TAG_KEY, "whatever this value is")],
            admitted: true,
        },
        Case {
            label: "a presence test asking for a key the repository does carry",
            operator: "Null",
            tag_key: TAG_KEY,
            stated: "true",
            tags: &[(TAG_KEY, TAG_VALUE)],
            admitted: false,
        },
        Case {
            label: "a presence test asking for a key the repository does not carry",
            operator: "Null",
            tag_key: TAG_KEY,
            stated: "true",
            tags: &[(OTHER_KEY, OTHER_VALUE)],
            admitted: true,
        },
    ];

    for case in cases {
        let (router, engine) = emulator_with_sts();
        let (arn, _) = repository_with_tags(&router, "clause-subject", case.tags).await;
        let principal = assume_role_with_policy(
            &engine,
            &allow_where(
                &["codecommit:GetFile"],
                clause(case.operator, case.tag_key, case.stated),
            ),
        );
        if case.admitted {
            assert_admitted(&router, case.label, "GetFile", &get_file(&name_of(&arn))).await;
        } else {
            assert_refused(
                &router,
                case.label,
                &principal,
                "GetFile",
                &get_file(&name_of(&arn)),
                &arn,
            )
            .await;
        }
    }
}

#[tokio::test]
async fn one_tag_conditioned_grant_decides_every_operation_and_every_resource_of_a_batch() {
    // The rule is about the resource a call addresses, not about one operation: a grant
    // naming several actions under one tag clause admits each of them on a repository
    // carrying the pair, and a batch is decided repository by repository — the first one
    // the clause does not hold for refuses the whole call and is the one the refusal names.
    let (router, engine) = emulator_with_sts();
    let (tagged, _) = repository_with_tags(&router, "fleet-one", &[(TAG_KEY, TAG_VALUE)]).await;
    let (other, _) = repository_with_tags(&router, "fleet-two", &[(OTHER_KEY, OTHER_VALUE)]).await;
    let principal = assume_role_with_policy(
        &engine,
        &allow_where(
            &[
                "codecommit:GetFile",
                "codecommit:GetRepository",
                "codecommit:ListBranches",
                "codecommit:BatchGetRepositories",
            ],
            tagged_clause(),
        ),
    );

    // Operations spanning the surface the grant names, each decided against the tags of
    // the repository it addresses.
    let requests: &[(&str, RequestFor)] = &[
        ("GetFile", get_file),
        ("GetRepository", names_repository),
        ("ListBranches", names_repository),
    ];
    for (operation, body) in requests {
        assert_admitted(
            &router,
            "a repository carrying the pair",
            operation,
            &body(&name_of(&tagged)),
        )
        .await;
        assert_refused(
            &router,
            "a repository carrying another key",
            &principal,
            operation,
            &body(&name_of(&other)),
            &other,
        )
        .await;
    }

    // A batch naming only the repository the clause holds for is served; one that also
    // names the other is refused, naming that one.
    assert_admitted(
        &router,
        "a batch naming only the repository carrying the pair",
        "BatchGetRepositories",
        &json!({ "repositoryNames": [name_of(&tagged)] }),
    )
    .await;
    assert_refused(
        &router,
        "a batch naming a repository the clause does not hold for",
        &principal,
        "BatchGetRepositories",
        &json!({ "repositoryNames": [name_of(&tagged), name_of(&other)] }),
        &other,
    )
    .await;
}

#[tokio::test]
async fn a_call_addressed_by_a_comment_id_reads_the_tags_of_the_repository_holding_it() {
    // A comment lives in a repository, so a clause over that repository's tags decides the
    // call even though the request names no repository at all — and removing the tag
    // revokes it there too.
    let (router, engine) = emulator_with_sts();
    let (arn, tip) = repository_with_tags(&router, "commented-one", &[(TAG_KEY, TAG_VALUE)]).await;
    let posted = ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "PostCommentForComparedCommit",
        &json!({
            "repositoryName": name_of(&arn),
            "afterCommitId": tip,
            "content": "a note",
            "clientRequestToken": fresh_client_request_token(),
        }),
    )
    .await;
    let comment_id = string_at(&posted, "/comment/commentId");
    let principal = assume_role_with_policy(
        &engine,
        &allow_where(&["codecommit:GetComment"], tagged_clause()),
    );

    assert_admitted(
        &router,
        "a comment of a repository carrying the pair",
        "GetComment",
        &json!({ "commentId": comment_id }),
    )
    .await;

    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "UntagResource",
        &json!({ "resourceArn": arn, "tagKeys": [TAG_KEY] }),
    )
    .await;
    assert_refused(
        &router,
        "a comment of a repository the tag was removed from",
        &principal,
        "GetComment",
        &json!({ "commentId": comment_id }),
        &arn,
    )
    .await;
}

#[tokio::test]
async fn a_call_addressed_by_a_resource_arn_reads_that_resources_tags() {
    // A tagging call is addressed by the repository's ARN rather than its name, and is
    // judged against the tags that repository carries at request time just the same.
    let (router, engine) = emulator_with_sts();
    let (arn, _) = repository_with_tags(&router, "arn-addressed", &[(TAG_KEY, TAG_VALUE)]).await;
    let principal = assume_role_with_policy(
        &engine,
        &allow_where(&["codecommit:ListTagsForResource"], tagged_clause()),
    );
    let request = json!({ "resourceArn": arn });

    assert_admitted(
        &router,
        "a repository carrying the pair, addressed by its ARN",
        "ListTagsForResource",
        &request,
    )
    .await;

    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "UntagResource",
        &json!({ "resourceArn": arn, "tagKeys": [TAG_KEY] }),
    )
    .await;
    assert_refused(
        &router,
        "the same ARN once the tag is gone",
        &principal,
        "ListTagsForResource",
        &request,
        &arn,
    )
    .await;
}

#[tokio::test]
async fn renaming_a_repository_keeps_the_tags_a_grant_is_conditioned_on() {
    // What a rename moves is the repository's ARN; its tags move WITH it. A grant
    // conditioned on a tag of the resource the call addresses therefore keeps admitting the
    // call under the repository's new name — and stops only when the pair itself is
    // removed, under that new name just as under the old one.
    let (router, engine) = emulator_with_sts();
    let (arn, _) = repository_with_tags(&router, "renamed-tagged", &[(TAG_KEY, TAG_VALUE)]).await;
    let moved = engine::emulator_arn("codecommit", REGION, "renamed-tagged-moved");
    let principal = assume_role_with_policy(
        &engine,
        &allow_where(&["codecommit:GetFile"], tagged_clause()),
    );

    assert_admitted(
        &router,
        "the repository under the name it was created with",
        "GetFile",
        &get_file(&name_of(&arn)),
    )
    .await;

    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "UpdateRepositoryName",
        &json!({ "oldName": name_of(&arn), "newName": "renamed-tagged-moved" }),
    )
    .await;

    assert_admitted(
        &router,
        "the same repository under the name it was moved to",
        "GetFile",
        &get_file("renamed-tagged-moved"),
    )
    .await;

    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "UntagResource",
        &json!({ "resourceArn": moved, "tagKeys": [TAG_KEY] }),
    )
    .await;
    assert_refused(
        &router,
        "the moved repository once the pair is removed from it",
        &principal,
        "GetFile",
        &get_file("renamed-tagged-moved"),
        &moved,
    )
    .await;
}

#[tokio::test]
async fn a_repository_this_account_holds_no_record_of_admits_no_tag_conditioned_call() {
    // The tag set of a repository nothing holds is not KNOWN — which is not the same as
    // known to be empty — so a clause over it cannot be satisfied and the call is refused
    // as unauthorized, rather than answered with anything about what the account holds.
    let (router, engine) = emulator_with_sts();
    let principal = assume_role_with_policy(
        &engine,
        &allow_where(&["codecommit:GetFile"], tagged_clause()),
    );
    let absent = engine::emulator_arn("codecommit", REGION, "never-created");
    assert_refused(
        &router,
        "a repository this account holds no record of",
        &principal,
        "GetFile",
        &get_file("never-created"),
        &absent,
    )
    .await;
}
