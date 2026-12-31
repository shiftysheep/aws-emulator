// SPDX-License-Identifier: CC0-1.0

//! What a `CreateBranch` has to get RIGHT about the backend it binds a branch to, and what
//! every later reader of that branch therefore reports.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `amplify` signing name — so what is asserted is what an AWS SDK
//! client would see.
//!
//! The rules under test, each over a TABLE spanning the class it generalises over rather
//! than over one recorded request:
//!
//! 1. A Gen 2 backend stack is provisioned for ONE branch and named for it
//!    (`amplify-<appId>-<branchName>-branch-<suffix>`), so `backend.stackArn` and
//!    `branchName` have to agree: a request attaching a stack named for another branch of the
//!    app is refused HTTP 400 `BadRequestException` and stores nothing, while a stack named
//!    for the branch itself — or one whose name is not a branch stack's at all — is accepted
//!    and reported back as the request supplied it.
//! 2. `backendEnvironmentArn` REFERS to a backend environment of the app, and the member is
//!    free text at the boundary, so the service reads it: a value that names no backend
//!    environment at all is HTTP 400 `BadRequestException`, an ARN naming one the app does
//!    not hold is the modelled HTTP 404 `NotFoundException`, and the ARN of an environment
//!    the app holds is accepted.
//! 3. `displayName` IS the branch's default domain prefix, which is a host label, so a value
//!    outside a label's alphabet is refused HTTP 400 `BadRequestException` and stores
//!    nothing.
//! 4. A `@pattern` requirement is quoted as this service PUBLISHES that expression:
//!    `StackArn` is published exactly as the model declares it, anchors included, while the
//!    expressions this service publishes without the model's whole-value anchor pair keep
//!    that rendering (`tests/all/request_refusal_wording.rs` is that half's table).
//!
//! The harness (`Emulator`, `Reply`) is the one `app_branch_lifecycle` already drives.

use serde_json::{json, Value};

use crate::app_branch_lifecycle::{string_member, Emulator, Reply, ACCOUNT_ID, REGION};

/// `StackArn`'s modelled `@pattern`, written here independently of the service so the suite
/// pins the expression a refusal quotes rather than the code that quotes it. Source:
/// `smithy_query(query="shape",shape="Backend,StackArn")` (`@length 20..2048` beside it).
const STACK_ARN_PATTERN: &str = r"^arn:aws:cloudformation:[a-z0-9-]+:\d{12}:stack/.+/.+$";

/// The CloudFormation stack id segment every stack ARN below closes with — the `<stackId>` of
/// `stack/<stackName>/<stackId>`, which the grammar requires and which nothing in these rules
/// reads.
const STACK_ID: &str = "3c9a1f07-d2b4-11ee-9f1a-0a1b2c3d4e5f";

/// The ARN of the backend stack Amplify provisions for ONE branch of one app, written as
/// Amplify names it: `amplify-<appId>-<branchName>-branch-<suffix>`.
fn branch_stack_arn(app_id: &str, branch_name: &str, suffix: &str) -> String {
    format!(
        "arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stack/\
         amplify-{app_id}-{branch_name}-branch-{suffix}/{STACK_ID}"
    )
}

/// The `backend` member of a `CreateBranch` request naming `stack_arn`.
fn backend(stack_arn: &str) -> Value {
    json!({ "stackArn": stack_arn })
}

/// The `backend.stackArn` a branch record reports, or `Value::Null` when it reports none.
fn reported_stack_arn(branch: &Value) -> Value {
    branch
        .get("backend")
        .and_then(|backend| backend.get("stackArn"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Assert `reply` is a refusal with `status`, the modelled error `code` and `message`.
fn assert_refusal(case: &str, reply: &Reply, status: u16, code: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {reply:?}"
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some(code),
        "case {case:?}: expected the modelled {code}, got {:?}",
        reply.error_code
    );
    assert_eq!(
        reply.message().as_deref(),
        Some(message),
        "case {case:?}: expected {message:?}, got {:?}",
        reply.message()
    );
}

/// Rule 1's refusal, as AWS words it: entirely fixed text naming the two members that
/// disagree, with nothing from the request in it.
const EXPECTED_MISMATCH_MESSAGE: &str =
    "The branchName in the request does not match the branchName in the stackArn";

/// Rule 1: the stack a request attaches has to be the addressed branch's own.
#[tokio::test]
async fn a_backend_stack_named_for_another_branch_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let app_id = emulator.app_id_of_new_app("branch-stack-binding").await;

    // One row per way a stack can name a DIFFERENT branch of the app: a name that is
    // another branch's outright, one that merely extends the addressed branch's name, one
    // that is a prefix of it, and one differing only in case — none of them the pair the
    // issue recorded.
    let other_branches = [
        ("a stack provisioned for an unrelated branch", "main", "legacy"),
        (
            "a stack whose branch name extends the one addressed",
            "release",
            "release-candidate",
        ),
        (
            "a stack whose branch name is a prefix of the one addressed",
            "feature-login-v2",
            "feature",
        ),
        (
            "a stack whose branch name differs only in case",
            "Preview",
            "preview",
        ),
    ];
    for (case, branch_name, stack_owner) in other_branches {
        let refused = emulator
            .create_branch(
                &app_id,
                &json!({
                    "branchName": branch_name,
                    "backend": backend(&branch_stack_arn(&app_id, stack_owner, "a1b2c3d4e5")),
                }),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "BadRequestException",
            EXPECTED_MISMATCH_MESSAGE,
        );

        // The refused create stored NOTHING: the branch AWS would not have created does
        // not answer a later read.
        let read = emulator.get_branch(&app_id, branch_name).await;
        assert_refusal(
            case,
            &read,
            404,
            "NotFoundException",
            &format!("Branch {branch_name} not found."),
        );
    }

    // One row per form a stack name takes that is NOT another branch's: the addressed
    // branch's own stack, over branch names spanning the symbols a branch name admits, and
    // stack names outside the branch-stack convention, which name no branch of the app at
    // all. Each is accepted and reported back exactly as the request supplied it.
    let own_stacks = [
        (
            "the branch's own stack",
            "main".to_string(),
            branch_stack_arn(&app_id, "main", "a1b2c3d4e5"),
        ),
        (
            "the branch's own stack, for a hyphenated branch name",
            "release-1-0".to_string(),
            branch_stack_arn(&app_id, "release-1-0", "0f1e2d3c4b"),
        ),
        (
            "the branch's own stack, for a dotted branch name",
            "release.2".to_string(),
            branch_stack_arn(&app_id, "release.2", "99887766aa"),
        ),
        (
            "a stack of another app, which names no branch of this one",
            "borrowed".to_string(),
            branch_stack_arn("dotherapp0001", "whatever", "5566778899"),
        ),
        (
            "a stack whose name is not a branch stack's",
            "handwritten".to_string(),
            format!(
                "arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stack/amplify-demo/{STACK_ID}"
            ),
        ),
        (
            "a stack named for the branch with no app prefix",
            "bare".to_string(),
            format!(
                "arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stack/bare-branch-1a2b/{STACK_ID}"
            ),
        ),
    ];
    for (case, branch_name, stack_arn) in own_stacks {
        let created = emulator
            .create_branch(
                &app_id,
                &json!({ "branchName": &branch_name, "backend": backend(&stack_arn) }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {created:?}"
        );
        assert_eq!(
            reported_stack_arn(&created.member("branch")),
            json!(stack_arn),
            "case {case:?}: the created branch must report its own stack, got {created:?}"
        );

        // The stack is PERSISTED against this branch, not carried over from any other:
        // the read reports the ARN this request supplied.
        let read = emulator.get_branch(&app_id, &branch_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetBranch, got {read:?}"
        );
        assert_eq!(
            reported_stack_arn(&read.member("branch")),
            json!(stack_arn),
            "case {case:?}: GetBranch must report the branch's own stack, got {read:?}"
        );
    }
}

/// Rule 2's first refusal, as AWS words it: fixed text naming the member's subject and the
/// rule the value broke, with nothing from the request in it.
const EXPECTED_INVALID_ARN_MESSAGE: &str = "Backend environment arn is not valid";

/// `CreateBackendEnvironment` over the wire, handing back the ARN the service derived for the
/// environment it created.
async fn backend_environment_arn(emulator: &Emulator, app_id: &str, name: &str) -> String {
    let created = emulator
        .call(
            "POST",
            &format!("/apps/{app_id}/backendenvironments"),
            Some(&json!({ "environmentName": name })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected HTTP 200 from CreateBackendEnvironment for {name}, got {created:?}"
    );
    string_member(
        &created.member("backendEnvironment"),
        "backendEnvironmentArn",
    )
}

/// Rule 2: the backend environment a branch names has to be one the app holds.
#[tokio::test]
async fn a_branch_is_bound_only_to_a_backend_environment_the_app_holds() {
    let emulator = Emulator::new();
    let app_id = emulator.app_id_of_new_app("backend-environment-binding").await;
    let existing = backend_environment_arn(&emulator, &app_id, "dev").await;

    // One row per way a value can name no backend environment AT ALL: text that is no ARN,
    // text carrying a control character, an ARN of another vendor, one missing the account
    // or the Region a backend environment lives in, and one whose resource path addresses
    // something else or nothing further.
    let not_an_arn = [
        ("free text", "dev".to_string()),
        ("text carrying a tab", "not an arn\twith tab".to_string()),
        ("the ARN prefix and nothing else", "arn:".to_string()),
        (
            "another vendor's ARN",
            format!("arn:aws:s3:{REGION}:{ACCOUNT_ID}:apps/{app_id}/backendenvironments/dev"),
        ),
        (
            "an ARN naming no account",
            format!("arn:aws:amplify:{REGION}::apps/{app_id}/backendenvironments/dev"),
        ),
        (
            "an ARN naming no Region",
            format!("arn:aws:amplify::{ACCOUNT_ID}:apps/{app_id}/backendenvironments/dev"),
        ),
        (
            "an ARN addressing the app itself",
            format!("arn:aws:amplify:{REGION}:{ACCOUNT_ID}:apps/{app_id}"),
        ),
        (
            "an ARN addressing a branch instead",
            format!("arn:aws:amplify:{REGION}:{ACCOUNT_ID}:apps/{app_id}/branches/main"),
        ),
        (
            "an ARN with no environment name",
            format!("arn:aws:amplify:{REGION}:{ACCOUNT_ID}:apps/{app_id}/backendenvironments/"),
        ),
        (
            "an ARN carrying a further path segment",
            format!(
                "arn:aws:amplify:{REGION}:{ACCOUNT_ID}:apps/{app_id}/backendenvironments/dev/x"
            ),
        ),
    ];
    for (index, (case, arn)) in not_an_arn.into_iter().enumerate() {
        let branch_name = format!("invalid-arn-{index}");
        let refused = emulator
            .create_branch(
                &app_id,
                &json!({ "branchName": &branch_name, "backendEnvironmentArn": &arn }),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "BadRequestException",
            EXPECTED_INVALID_ARN_MESSAGE,
        );
        let read = emulator.get_branch(&app_id, &branch_name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused create must store nothing, got {read:?}"
        );
    }

    // One row per way a WELL-FORMED ARN can name an environment that does not exist: a name
    // this app never created, the name of one under another app, and an ARN in another
    // Region or account.
    let unknown = [
        (
            "an environment name this app never created",
            format!("arn:aws:amplify:{REGION}:{ACCOUNT_ID}:apps/{app_id}/backendenvironments/prod"),
        ),
        (
            "the same environment name under another app",
            format!(
                "arn:aws:amplify:{REGION}:{ACCOUNT_ID}:apps/dotherapp0001/backendenvironments/dev"
            ),
        ),
        (
            "this app's environment in another Region",
            format!("arn:aws:amplify:eu-west-1:{ACCOUNT_ID}:apps/{app_id}/backendenvironments/dev"),
        ),
        (
            "this app's environment in another account",
            format!("arn:aws:amplify:{REGION}:999988887777:apps/{app_id}/backendenvironments/dev"),
        ),
    ];
    for (index, (case, arn)) in unknown.into_iter().enumerate() {
        let branch_name = format!("unknown-environment-{index}");
        let refused = emulator
            .create_branch(
                &app_id,
                &json!({ "branchName": &branch_name, "backendEnvironmentArn": &arn }),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            404,
            "NotFoundException",
            &format!("Backend environment {arn} not found."),
        );
        let read = emulator.get_branch(&app_id, &branch_name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused create must store nothing, got {read:?}"
        );
    }

    // And the ARN of an environment this app DOES hold is accepted and read back, whichever
    // environment of the app it names.
    let second = backend_environment_arn(&emulator, &app_id, "staging").await;
    for (case, arn) in [
        ("the first environment of the app", existing),
        ("a second environment of the app", second),
    ] {
        let branch_name = format!("bound-to-{}", arn.rsplit('/').next().unwrap_or("env"));
        let created = emulator
            .create_branch(
                &app_id,
                &json!({ "branchName": &branch_name, "backendEnvironmentArn": &arn }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: an environment the app holds must be accepted, got {created:?}"
        );
        let read = emulator.get_branch(&app_id, &branch_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetBranch, got {read:?}"
        );
        assert_eq!(
            string_member(&read.member("branch"), "backendEnvironmentArn"),
            arn,
            "case {case:?}: the branch must report the ARN its create supplied, got {read:?}"
        );
    }
}

/// Rule 3: the display names a create accepts, which are the values already written in a host
/// label's alphabet — letters, digits and the hyphen — over the length `DisplayName` models
/// (`length 0..255`, `smithy_query(query="shape",shape="Branch")`).
fn accepted_display_names() -> Vec<(&'static str, String)> {
    vec![
        ("one lowercase label", "main".to_string()),
        ("a hyphenated label", "release-1-0".to_string()),
        ("mixed case", "Experimental-1".to_string()),
        ("digits only", "20260101".to_string()),
        ("a leading hyphen, which the alphabet admits", "-edge".to_string()),
        ("the modelled length maximum", "d".repeat(255)),
        // `length 0..255` admits the empty value, which names no prefix of its own.
        ("the empty value the model admits", String::new()),
    ]
}

/// Rule 3: the display names a create refuses, one row per class of character outside a host
/// label's alphabet, none of them the value the issue recorded.
fn refused_display_names() -> Vec<(&'static str, String)> {
    vec![
        ("a space", "main site".to_string()),
        ("an underscore", "main_site".to_string()),
        ("a dot", "release.2".to_string()),
        ("a path separator", "feature/login".to_string()),
        ("a non-ASCII letter", "café".to_string()),
        ("a newline", "line one\nline two".to_string()),
        ("an em dash", "one — two".to_string()),
        ("a label with one refused character at the end", "main!".to_string()),
    ]
}

/// Rule 3: a display name is the branch's default domain prefix, so it is held to a label's
/// alphabet.
#[tokio::test]
async fn a_display_name_outside_a_host_labels_alphabet_is_refused() {
    let emulator = Emulator::new();
    let app_id = emulator.app_id_of_new_app("display-name-rule").await;

    for (index, (case, display_name)) in accepted_display_names().into_iter().enumerate() {
        let branch_name = format!("accepted-display-{index}");
        let created = emulator
            .create_branch(
                &app_id,
                &json!({ "branchName": &branch_name, "displayName": &display_name }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a display name inside the alphabet must be accepted, got {created:?}"
        );
        let read = emulator.get_branch(&app_id, &branch_name).await;
        assert_eq!(
            string_member(&read.member("branch"), "displayName"),
            display_name,
            "case {case:?}: the branch must report the display name its create supplied, \
             got {read:?}"
        );
    }

    for (index, (case, display_name)) in refused_display_names().into_iter().enumerate() {
        let branch_name = format!("refused-display-{index}");
        let refused = emulator
            .create_branch(
                &app_id,
                &json!({ "branchName": &branch_name, "displayName": &display_name }),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "BadRequestException",
            &format!("Failed to create branch. The display name {display_name} is invalid."),
        );
        let read = emulator.get_branch(&app_id, &branch_name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused create must store nothing, got {read:?}"
        );
    }
}

/// Rule 4: the values a `stackArn` outside its modelled expression takes, one row per clause
/// of that expression — all of them at least the 20 characters `@length` requires, so the
/// pattern is the only constraint each row violates.
fn stack_arns_outside_the_pattern() -> Vec<(&'static str, String)> {
    vec![
        (
            "a stack ARN with no stack id segment",
            format!(
                "arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stack/amplify-d1-main-branch-a1b2"
            ),
        ),
        (
            "a stack ARN with an empty stack name",
            format!("arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stack//{STACK_ID}"),
        ),
        (
            "a Region label in upper case",
            format!("arn:aws:cloudformation:US-EAST-1:{ACCOUNT_ID}:stack/a-stack/{STACK_ID}"),
        ),
        (
            "an account of eleven digits",
            format!("arn:aws:cloudformation:{REGION}:00000000000:stack/a-stack/{STACK_ID}"),
        ),
        (
            "another vendor's ARN",
            format!("arn:aws:s3:{REGION}:{ACCOUNT_ID}:stack/a-stack/{STACK_ID}"),
        ),
        (
            "a value that is no ARN at all",
            "not-an-arn-but-long-enough".to_string(),
        ),
    ]
}

/// Rule 4: `StackArn` is quoted exactly as the model declares it, while a shape this service
/// publishes without the model's anchor pair keeps that rendering.
#[tokio::test]
async fn the_stack_arn_expression_is_quoted_as_the_model_declares_it() {
    let emulator = Emulator::new();
    let app_id = emulator.app_id_of_new_app("stack-arn-quoting").await;

    for (index, (case, stack_arn)) in stack_arns_outside_the_pattern().into_iter().enumerate() {
        assert!(
            stack_arn.len() >= 20,
            "case {case:?}: a row of this table must stay inside @length(20, 2048), \
             got {stack_arn:?}"
        );
        let refused = emulator
            .create_branch(
                &app_id,
                &json!({
                    "branchName": format!("quoting-{index}"),
                    "backend": backend(&stack_arn),
                }),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "ValidationException",
            &format!(
                "1 validation error detected: Value '{stack_arn}' at 'backend.stackArn' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: {STACK_ARN_PATTERN}"
            ),
        );
    }

    // The exception belongs to the EXPRESSION, not to refusals in general: `TTL`
    // (`pattern ^\d*$`) is one of the expressions this service publishes without the
    // model's whole-value anchor pair, and it still is.
    let refused = emulator
        .create_branch(
            &app_id,
            &json!({ "branchName": "quoting-ttl", "ttl": "soon" }),
        )
        .await;
    assert_refusal(
        "a ttl that is not a number of seconds",
        &refused,
        400,
        "ValidationException",
        "1 validation error detected: Value 'soon' at 'ttl' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: \\d*",
    );
}

/// Rules 1-3 together: the record a reader answers is the one the ACCEPTED create supplied,
/// member for member — never one a refused request left behind.
#[tokio::test]
async fn every_reader_answers_the_accepted_creates_own_members() {
    let emulator = Emulator::new();
    let app_id = emulator.app_id_of_new_app("accepted-create-readback").await;
    let environment = backend_environment_arn(&emulator, &app_id, "dev").await;
    let branch_name = "sim-ready";
    let stack_arn = branch_stack_arn(&app_id, branch_name, "a1b2c3d4e5");

    // A refused request comes FIRST, carrying different values for every member the
    // accepted one sets, so a record carried over from it would be visible.
    let refused = emulator
        .create_branch(
            &app_id,
            &json!({
                "branchName": branch_name,
                "backend": backend(&branch_stack_arn(&app_id, "other-branch", "ffeeddccbb")),
                "backendEnvironmentArn": "not an arn\twith tab",
                "displayName": "a display name",
                "pullRequestEnvironmentName": "pr-1",
            }),
        )
        .await;
    assert_eq!(
        refused.status, 400,
        "the first request must be refused, got {refused:?}"
    );

    let created = emulator
        .create_branch(
            &app_id,
            &json!({
                "branchName": branch_name,
                "backend": backend(&stack_arn),
                "backendEnvironmentArn": &environment,
                "displayName": "sim-ready-site",
                "pullRequestEnvironmentName": "pr-7",
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the well-formed request must be accepted, got {created:?}"
    );

    for (reader, branch) in [
        ("CreateBranch", created.member("branch")),
        (
            "GetBranch",
            emulator
                .get_branch(&app_id, branch_name)
                .await
                .member("branch"),
        ),
    ] {
        assert_eq!(
            reported_stack_arn(&branch),
            json!(stack_arn),
            "case {reader:?}: the branch must report its own stack, got {branch:?}"
        );
        for (member, expected) in [
            ("backendEnvironmentArn", environment.as_str()),
            ("displayName", "sim-ready-site"),
            ("pullRequestEnvironmentName", "pr-7"),
            ("branchName", branch_name),
        ] {
            assert_eq!(
                string_member(&branch, member),
                expected,
                "case {reader:?}: {member} must be the accepted request's value, got {branch:?}"
            );
        }
    }
}
