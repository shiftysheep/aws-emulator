// SPDX-License-Identifier: CC0-1.0

//! Which repository an ARN-scoped grant covers once that repository is RENAMED.
//!
//! THE RULE: every call of this API is authorized against the ARN of the repository the
//! request ADDRESSES as that repository stands at the instant of the call, and a
//! repository's ARN ends in its NAME. Renaming a repository therefore moves it to a
//! different resource: a statement naming the ARN it carried before the rename stops
//! covering it, one naming the ARN it carries after the rename starts covering it, and
//! nothing of either decision is cached — the ARN is built from the request and the
//! repository's current name, never from a record of what a grant once admitted.
//!
//! The rows span what the rule generalises over: the two directions a rename moves a
//! grant in (out of the old ARN, into the new one), several operations under one grant,
//! the rename call ITSELF — which names the repository it moves in `oldName` rather than
//! in `repositoryName`, and is judged against the ARN that name carries — and the name the
//! repository no longer answers to, which still matches the old grant and is then answered
//! by the operation rather than by the gate. Every repository name and policy here is this
//! suite's own; none of them is the document of any one recording.
//!
//! The harness is the one `tests/all/api_identity_authorization.rs` owns, so this suite and
//! every other suite over this gate drive one emulator.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_identity_authorization::{
    allow, assume_role_with_policy, emulator_with_sts, not_authorized, SESSION_ACCESS_KEY_ID,
};
use crate::harness::code_of;
use crate::repository_lifecycle::{base64, string_at, REGION};
use crate::wire::{call_as, ok_as, DEFAULT_ACCESS_KEY_ID};

/// The error an unauthorized call is refused with, and the status it travels with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The error this service answers a call naming a repository the account holds no record
/// of with — what a call the gate ADMITS and the operation then cannot serve carries.
const REPOSITORY_GONE: &str = "RepositoryDoesNotExistException";

/// The file every repository of this suite carries on its default branch.
const FILE_PATH: &str = "README.md";

/// The default branch every seed writes its file to.
const BRANCH: &str = "main";

/// The ARN the repository `name` carries in this suite's Region, built the way this
/// service builds the ARN it reports for one.
fn repository_arn(name: &str) -> String {
    engine::emulator_arn("codecommit", REGION, name)
}

/// Create the repository `name` with one file committed on its default branch, as the
/// ACCOUNT's own caller: the setup is not what is under test. Answers the ARN the service
/// reports for it.
async fn seeded(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "PutFile",
        &json!({
            "repositoryName": name,
            "branchName": BRANCH,
            "filePath": FILE_PATH,
            "fileContent": base64(format!("the bytes of {name}\n").as_bytes()),
            "commitMessage": format!("seed of {name}"),
        }),
    )
    .await;
    string_at(&created, "/repositoryMetadata/Arn")
}

/// Move the repository `old` to `new` as the ACCOUNT's own caller, and read it back under
/// its new name: the rename is a fixture of the rows that are about what it moves.
async fn renamed(router: &MultiServiceRouter, old: &str, new: &str) -> String {
    ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "UpdateRepositoryName",
        &json!({ "oldName": old, "newName": new }),
    )
    .await;
    let read = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "GetRepository",
        &json!({ "repositoryName": new }),
    )
    .await;
    string_at(&read, "/repositoryMetadata/Arn")
}

/// The request `operation` carries for the repository `name`.
fn request(operation: &str, name: &str) -> Value {
    match operation {
        "GetFile" => json!({ "repositoryName": name, "filePath": FILE_PATH }),
        _ => json!({ "repositoryName": name }),
    }
}

/// The operations each grant of this suite names, so one row is not one operation: a read
/// of the repository's metadata, a read of a file in it, and a listing of its branches.
const READS: [&str; 3] = ["GetRepository", "GetFile", "ListBranches"];

/// The actions [`READS`] are asked about, as a grant names them.
const READ_ACTIONS: [&str; 3] = [
    "codecommit:GetRepository",
    "codecommit:GetFile",
    "codecommit:ListBranches",
];

/// Assert the scoped session's `operation` on the repository `name` was ADMITTED.
async fn assert_admitted(router: &MultiServiceRouter, case: &str, operation: &str, name: &str) {
    let (status, payload) =
        call_as(router, SESSION_ACCESS_KEY_ID, operation, &request(operation, name)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} on {name:?} to be served, got {status} with \
         {payload}"
    );
}

/// Assert the scoped session's `operation` on the repository `name` was REFUSED as
/// unauthorized, naming `resource` in IAM's own sentence.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    principal: &str,
    operation: &str,
    name: &str,
    resource: &str,
) {
    let (status, payload) =
        call_as(router, SESSION_ACCESS_KEY_ID, operation, &request(operation, name)).await;
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {operation} on {name:?} to be refused, got {status} with \
         {payload}"
    );
    assert_eq!(
        code_of(&payload),
        ACCESS_DENIED,
        "case {case:?}: expected {ACCESS_DENIED} from {operation}, got {payload}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(not_authorized(principal, operation, resource).as_str()),
        "case {case:?}: expected IAM's wording naming {resource}, got {payload}"
    );
}

#[tokio::test]
async fn a_grant_naming_an_arn_stops_covering_the_repository_once_it_is_renamed() {
    // A grant scoped to the ARN the repository carries now admits every read it names;
    // once the repository is renamed, the same reads under the new name address the NEW
    // ARN, which that grant does not cover.
    let (router, engine) = emulator_with_sts();
    let before = seeded(&router, "moved-before").await;
    let principal = assume_role_with_policy(&engine, &allow(&READ_ACTIONS, &[before.as_str()]));

    for operation in READS {
        assert_admitted(
            &router,
            "the repository under the name the grant's ARN names",
            operation,
            "moved-before",
        )
        .await;
    }

    let after = renamed(&router, "moved-before", "moved-after").await;
    assert_eq!(
        after,
        repository_arn("moved-after"),
        "the rename must move the repository to the ARN of its new name, got {after}"
    );

    for operation in READS {
        assert_refused(
            &router,
            "the same repository under the name it was moved to",
            &principal,
            operation,
            "moved-after",
            &after,
        )
        .await;
    }

    // The name the repository no longer answers to still matches the grant, so that call
    // is decided by the operation rather than by the gate: the resource a request is judged
    // against is the ARN it names, never a check that the repository is there.
    let (status, payload) = call_as(
        &router,
        SESSION_ACCESS_KEY_ID,
        "GetFile",
        &request("GetFile", "moved-before"),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"the name the repository was moved away from\": expected the operation's own \
         refusal, got {status} with {payload}"
    );
    assert_eq!(
        code_of(&payload),
        REPOSITORY_GONE,
        "case \"the name the repository was moved away from\": expected {REPOSITORY_GONE}, got \
         {payload}"
    );
}

#[tokio::test]
async fn a_grant_naming_the_arn_a_rename_moves_to_covers_the_repository_only_afterwards() {
    // The other direction: a grant naming an ARN no repository carries yet admits nothing,
    // and starts admitting the reads exactly when a repository is moved onto that name.
    let (router, engine) = emulator_with_sts();
    let held = seeded(&router, "arriving-before").await;
    let arriving = repository_arn("arriving-after");
    let principal = assume_role_with_policy(&engine, &allow(&READ_ACTIONS, &[arriving.as_str()]));

    for operation in READS {
        assert_refused(
            &router,
            "the repository under the name the grant does not name",
            &principal,
            operation,
            "arriving-before",
            &held,
        )
        .await;
    }

    let after = renamed(&router, "arriving-before", "arriving-after").await;
    assert_eq!(
        after, arriving,
        "the rename must move the repository onto the ARN the grant names, got {after}"
    );

    for operation in READS {
        assert_admitted(
            &router,
            "the repository once it carries the name the grant's ARN names",
            operation,
            "arriving-after",
        )
        .await;
    }
}

#[tokio::test]
async fn the_rename_itself_is_judged_against_the_repository_it_moves() {
    // `UpdateRepositoryName` names the repository it addresses in `oldName` rather than in
    // `repositoryName`, and is judged against the ARN that name carries: a grant scoped to
    // that repository permits the rename, and one scoped to another repository refuses it,
    // naming the repository the call would have moved.
    struct Case {
        label: &'static str,
        /// `true` to scope the grant to the repository the rename moves, `false` to scope
        /// it to the other repository the row creates.
        scoped_to_moved: bool,
        permitted: bool,
    }
    let cases: &[Case] = &[
        Case {
            label: "a grant scoped to the repository the rename moves",
            scoped_to_moved: true,
            permitted: true,
        },
        Case {
            label: "a grant scoped to another repository entirely",
            scoped_to_moved: false,
            permitted: false,
        },
    ];

    for case in cases {
        let (router, engine) = emulator_with_sts();
        let moved = seeded(&router, "renaming-subject").await;
        let other = seeded(&router, "renaming-bystander").await;
        let scoped = if case.scoped_to_moved {
            moved.as_str()
        } else {
            other.as_str()
        };
        let principal = assume_role_with_policy(
            &engine,
            &allow(&["codecommit:UpdateRepositoryName"], &[scoped]),
        );
        let (status, payload) = call_as(
            &router,
            SESSION_ACCESS_KEY_ID,
            "UpdateRepositoryName",
            &json!({ "oldName": "renaming-subject", "newName": "renaming-moved" }),
        )
        .await;
        if case.permitted {
            assert_eq!(
                status, 200,
                "case {:?}: expected the rename to be served, got {status} with {payload}",
                case.label
            );
            // The rename it permitted really happened: the repository answers to its new
            // name and reports the ARN of that name.
            let read = ok_as(
                &router,
                DEFAULT_ACCESS_KEY_ID,
                "GetRepository",
                &json!({ "repositoryName": "renaming-moved" }),
            )
            .await;
            assert_eq!(
                string_at(&read, "/repositoryMetadata/Arn"),
                repository_arn("renaming-moved"),
                "case {:?}: expected the repository to report the ARN of its new name, got \
                 {read}",
                case.label
            );
            continue;
        }
        assert_eq!(
            status, ACCESS_DENIED_STATUS,
            "case {:?}: expected the rename to be refused, got {status} with {payload}",
            case.label
        );
        assert_eq!(
            code_of(&payload),
            ACCESS_DENIED,
            "case {:?}: expected {ACCESS_DENIED}, got {payload}",
            case.label
        );
        assert_eq!(
            payload.get("message").and_then(Value::as_str),
            Some(not_authorized(&principal, "UpdateRepositoryName", &moved).as_str()),
            "case {:?}: expected IAM's wording naming the repository the rename addresses, got \
             {payload}",
            case.label
        );
        // A refused rename moves nothing: the repository still answers to the name it had.
        let read = ok_as(
            &router,
            DEFAULT_ACCESS_KEY_ID,
            "GetRepository",
            &json!({ "repositoryName": "renaming-subject" }),
        )
        .await;
        assert_eq!(
            string_at(&read, "/repositoryMetadata/Arn"),
            moved,
            "case {:?}: a refused rename must leave the repository where it was, got {read}",
            case.label
        );
    }
}
