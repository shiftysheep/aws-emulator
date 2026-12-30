// SPDX-License-Identifier: CC0-1.0

//! Reading the ARN a service-last-accessed report is asked ABOUT, end to end over the
//! awsQuery wire.
//!
//! RULE under test: a member documented as an ARN is taken in TWO readings, and the reading
//! that rejected a value decides the CLASS the refusal is answered under —
//!
//! 1. a value IAM's ARN parser cannot read AT ALL — one that is not an ARN frame
//!    (`arn:<partition>:<service>:<region>:<account>:<resource>`), or one whose identifier is
//!    past a length IAM publishes for the parts of the resource the ARN addresses, which
//!    names no resource that could ever exist — never reaches IAM's own reading of the
//!    member. It is refused HTTP 400 under the code the query protocol names a refused value
//!    with (`ValidationError`) and the parser's own fixed sentence, which quotes NOTHING of
//!    the value: `Invalid ARN:  Could not be parsed!`, the ARN the parser managed to read
//!    rendered between the template's two spaces, which for such a value is nothing;
//! 2. a value that READS as an ARN and merely names another service's resource, or an IAM
//!    resource of a type no report is generated for, reached that reading and failed it,
//!    which is the operation's own modelled client-input error (`InvalidInput`, HTTP 400),
//!    whose sentence names the value it was given;
//! 3. an ARN that reads and names one of the four resources a report IS generated for is
//!    carried into the lookup, so the account's own answer follows — the report job for a
//!    resource it holds, and the modelled not-found for one it does not.
//!
//! So the ANSWER follows from the reading, not from whether the account happens to hold the
//! resource: a client telling malformed input from a missing resource sees one sentence for
//! every unreadable value rather than one that grows with the value.
//!
//! The rows differ along what the rule generalises over: HOW the value fails to read (no
//! frame at all, a frame short of a field, an identifier past a published length), WHICH part
//! of the identifier is over-long (a user's, a group's and a role's friendly name — three
//! different published lengths — a path, a managed policy's name and a policy's path), how
//! far past that length it goes, and which KIND of resource the ARN names. Every row stays
//! inside `arnType`'s own 20..2048 bound (`smithy_query(query="operation",
//! operation="GenerateServiceLastAccessedDetails")`), so what refuses it is this reading
//! rather than the model-level constraint walk, whose clause names the member and the bound
//! and is a different answer. Each published length is asserted at its own maximum as well as
//! one past it, so the rows pin the boundary rather than the direction.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery code, `Message`). The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares, and
//! `tests/all/service_last_accessed_details.rs` owns the report job this operation records.

use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// AWS's sentence for a value IAM cannot read as an ARN, written out here rather than read
/// from the implementation's constant: what this suite pins is the SENTENCE AWS answers, so a
/// reworded constant has to fail here rather than agree with itself. The two spaces after the
/// colon belong to the template — the slot it states the ARN it read in, rendered empty.
const ARN_NOT_PARSEABLE: &str = "Invalid ARN:  Could not be parsed!";

/// The awsQuery code the query protocol names a refused value with.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The awsQuery code this operation's modelled client-input error renders as
/// (`InvalidInputException`, `awsQueryError` code `InvalidInput`, HTTP 400 —
/// `smithy_query(query="operation", operation="GenerateServiceLastAccessedDetails")`).
const INVALID_INPUT_CODE: &str = "InvalidInput";

/// The awsQuery code the modelled not-found renders as (`NoSuchEntityException`, HTTP 404).
const MISSING_ENTITY_CODE: &str = "NoSuchEntity";

/// The published maximum of a USER's friendly name: `userNameType`, len 1..64
/// (`smithy_query(query="shape", shape="userNameType")`).
const MAX_USER_NAME: usize = 64;

/// The published maximum of a GROUP's friendly name: `groupNameType`, len 1..128.
const MAX_GROUP_NAME: usize = 128;

/// The published maximum of a ROLE's friendly name: `roleNameType`, len 1..64 — the same
/// number as a user's and half a group's, which is what makes the KIND the ARN names part of
/// the reading.
const MAX_ROLE_NAME: usize = 64;

/// The published maximum of an identity's PATH, counted with the `/` that opens and closes
/// it: `pathType`, len 1..512.
const MAX_ENTITY_PATH: usize = 512;

/// The published maximum of a managed policy's friendly name: `policyNameType`, len 1..128.
const MAX_POLICY_NAME: usize = 128;

/// The published maximum of a managed policy's PATH, counted the same way: `policyPathType`,
/// len 1..512.
const MAX_POLICY_PATH: usize = 512;

/// The published minimum of `arnType`, which no row of this suite may sit under.
const MIN_ARN_CHARACTERS: usize = 20;

/// The ARN of an IAM resource of `resource_type`, under `path`, whose friendly name is
/// `characters` long.
fn resource_arn(resource_type: &str, path: &str, characters: usize) -> String {
    format!(
        "arn:aws:iam::{}:{resource_type}{path}{}",
        account_id(),
        "n".repeat(characters)
    )
}

/// A path of `characters` counted with the `/` that opens and closes it.
fn path_of(characters: usize) -> String {
    format!("/{}/", "p".repeat(characters - 2))
}

/// Ask for a report about `arn`.
async fn generate(
    router: &smithy_server_runtime::MultiServiceRouter,
    arn: &str,
) -> (u16, String) {
    call(router, "GenerateServiceLastAccessedDetails", &[("Arn", arn)]).await
}

/// RULE 1: every value IAM's ARN parser cannot read is refused 400 `ValidationError` with the
/// one unparseable-ARN sentence, quoting nothing of the value.
#[tokio::test]
async fn a_value_the_arn_parser_cannot_read_is_refused_as_unparseable() {
    let router = router();
    let account = account_id();
    // Rows: the two ways a value is no ARN frame at all, and an identifier past each of the
    // published lengths the parts of an IAM resource's ARN are held under — one past it and
    // far past it, across the three identity kinds, a path, and a managed policy's name and
    // path.
    let rows: Vec<(String, String)> = vec![
        (
            "no `arn:` frame at all".to_string(),
            "not-an-arn-but-long-enough".to_string(),
        ),
        (
            "an `arn:` frame one field short".to_string(),
            format!("arn:aws:iam::{account}"),
        ),
        (
            "another service's frame, one field short".to_string(),
            format!("arn:aws:sqs:us-east-1:{account}"),
        ),
        (
            "a user name one past the published maximum".to_string(),
            resource_arn("user", "/", MAX_USER_NAME + 1),
        ),
        (
            "a user name far past the published maximum".to_string(),
            resource_arn("user", "/", MAX_USER_NAME * 8),
        ),
        (
            "a group name one past the published maximum".to_string(),
            resource_arn("group", "/", MAX_GROUP_NAME + 1),
        ),
        (
            "a role name one past the published maximum".to_string(),
            resource_arn("role", "/", MAX_ROLE_NAME + 1),
        ),
        (
            "a user name under a path, one past the published maximum".to_string(),
            resource_arn("user", "/eng/west/", MAX_USER_NAME + 1),
        ),
        (
            "an identity path one past the published maximum".to_string(),
            resource_arn("user", &path_of(MAX_ENTITY_PATH + 1), 1),
        ),
        (
            "a managed policy name one past the published maximum".to_string(),
            resource_arn("policy", "/", MAX_POLICY_NAME + 1),
        ),
        (
            "a managed policy path one past the published maximum".to_string(),
            resource_arn("policy", &path_of(MAX_POLICY_PATH + 1), 1),
        ),
    ];
    for (case, arn) in rows {
        assert!(
            arn.chars().count() >= MIN_ARN_CHARACTERS,
            "case {case:?}: the row must stay inside `arnType`'s published minimum, got {} \
             characters",
            arn.chars().count()
        );
        let (status, body) = generate(&router, &arn).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            ARN_NOT_PARSEABLE,
            "case {case:?}: expected the one unparseable-ARN sentence, got {:?}",
            element(&body, "Message")
        );
        assert!(
            !body.contains(&arn),
            "case {case:?}: the refusal must quote nothing of the value, got {body}"
        );
    }
}

/// RULE 2 + 3: an identifier AT a published length reads, so the value reaches IAM's own
/// reading of the member — answered as the resource the ARN names: the modelled not-found for
/// one of the four resources a report is generated for, and the modelled client-input error,
/// naming the value, for an ARN of any other resource.
#[tokio::test]
async fn an_arn_that_reads_is_answered_by_the_resource_it_names() {
    let router = router();
    let account = account_id();
    // Rows: each published length at its own maximum (the boundary one past which the rows
    // above are refused), and the two ways a value that READS as an ARN names a resource no
    // report is generated for.
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a user name at the published maximum".to_string(),
            resource_arn("user", "/", MAX_USER_NAME),
            MISSING_ENTITY_CODE,
        ),
        (
            "a group name at the published maximum".to_string(),
            resource_arn("group", "/", MAX_GROUP_NAME),
            MISSING_ENTITY_CODE,
        ),
        (
            "a role name at the published maximum".to_string(),
            resource_arn("role", "/", MAX_ROLE_NAME),
            MISSING_ENTITY_CODE,
        ),
        (
            "a role name past a GROUP's maximum but inside its own".to_string(),
            resource_arn("group", "/", MAX_ROLE_NAME + 1),
            MISSING_ENTITY_CODE,
        ),
        (
            "an identity path at the published maximum".to_string(),
            resource_arn("user", &path_of(MAX_ENTITY_PATH), 1),
            MISSING_ENTITY_CODE,
        ),
        (
            "a managed policy name at the published maximum".to_string(),
            resource_arn("policy", "/", MAX_POLICY_NAME),
            MISSING_ENTITY_CODE,
        ),
        (
            "a managed policy path at the published maximum".to_string(),
            resource_arn("policy", &path_of(MAX_POLICY_PATH), 1),
            MISSING_ENTITY_CODE,
        ),
        (
            "another service's resource".to_string(),
            format!("arn:aws:sqs:us-east-1:{account}:a-queue"),
            INVALID_INPUT_CODE,
        ),
        (
            "an IAM resource of another type".to_string(),
            format!("arn:aws:iam::{account}:instance-profile/a-profile"),
            INVALID_INPUT_CODE,
        ),
    ];
    for (case, arn, expected_code) in rows {
        let (status, body) = generate(&router, &arn).await;
        let expected_status = if expected_code == MISSING_ENTITY_CODE {
            404
        } else {
            400
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code:?}, got {:?}: {body}",
            error_code(&body)
        );
        let expected_message = if expected_code == MISSING_ENTITY_CODE {
            format!("ARN {arn} does not exist.")
        } else {
            // An ARN this service READS that names no resource a last-accessed report covers
            // is reported as an unsupported entity ARN, naming the ARN the request supplied.
            format!("Invalid Entity Arn: {arn} is not supported.")
        };
        assert_eq!(
            element(&body, "Message"),
            expected_message,
            "case {case:?}: expected the sentence of the reading that rejected the value"
        );
    }
}

/// RULE 3, served: an ARN that reads and names a resource the account HOLDS is carried into
/// the lookup and answered with the report job, so the reading above refuses nothing a report
/// can be generated for.
#[tokio::test]
async fn an_arn_that_reads_and_names_a_held_resource_records_a_report() {
    let router = router();
    let user = "n".repeat(MAX_USER_NAME);
    let (status, body) = call(
        &router,
        "CreateUser",
        &[("UserName", user.as_str()), ("Path", "/")],
    )
    .await;
    assert_eq!(status, 200, "CreateUser must succeed, got {status}: {body}");
    let arn = element(&body, "Arn");

    let (status, body) = generate(&router, &arn).await;
    assert_eq!(
        status, 200,
        "a held user's ARN must be served, got {status}: {body}"
    );
    let job_id = element(&body, "JobId");
    // `jobIDType` is exactly 36 characters (`smithy_query(query="operation",
    // operation="GenerateServiceLastAccessedDetails")`).
    assert_eq!(
        job_id.chars().count(),
        36,
        "expected the 36-character job id, got {job_id:?}"
    );
}
