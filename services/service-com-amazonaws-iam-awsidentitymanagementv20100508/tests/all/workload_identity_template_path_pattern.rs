// SPDX-License-Identifier: CC0-1.0

//! The FORM a workload identity template's `PathPattern` has to take, and the sentence IAM
//! refuses a value outside it with, end to end over the awsQuery wire.
//!
//! The rule under test: a string member's value has to satisfy the form the model publishes
//! for it, and a value outside that form is refused HTTP 400 with the code IAM answers a value
//! it cannot accept with (`ValidationError`) and AWS's one sentence for that member, with
//! nothing written. For this member the published form is
//! `WorkloadIdentityTemplatePathPatternType`'s: "slash-delimited segments with no leading
//! slash, no trailing slash and no empty segment. Each segment is either a plain literal or
//! exactly one whole placeholder, never a mix of the two, and at least one placeholder is
//! required. A placeholder is an attestation context key wrapped in braces"
//! (`smithy_query(query="shape", shape="WorkloadIdentityTemplatePathPatternType")`), with a
//! literal segment of `.` or `..` ruled out.
//!
//! The second rule under test: an absent workload identity template is refused `NoSuchEntity`
//! (HTTP 404) with `The Workload Identity Template with name <name> cannot be found.` — the
//! entity's own resource name, spaced and in title case, and the NAME the request's ARN
//! addressed, which is the form this service words every absent entity in.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: WHERE a value
//! leaves the published form (the delimiters, the segment grammar, the placeholder's braces,
//! the character class, the dot segments), which published bound a length sits on, and which
//! operation reads the absent template.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Error.Message`) of resources that were PERSISTED —
//! a refused create leaves nothing behind, which the provider's own delete is what proves. The
//! awsQuery harness (`call`, `element`, `error_code`, `param`, `borrowed`) is the one
//! `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own and every suite in this
//! crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The error code IAM names a refusal of a request's INPUT with, and its status: the code the
/// query protocols name a refused value with, which is what a client branches on.
const VALUE_REFUSAL_CODE: &str = "ValidationError";
const VALUE_REFUSAL_STATUS: u16 = 400;

/// The awsQuery error code and status `NoSuchEntityException` carries
/// (`smithy_query(query="operation", operation="GetWorkloadIdentityTemplate")` ->
/// `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// AWS's sentence for a `pathPattern` outside the published form: the whole form in prose,
/// naming the member in its wire spelling and carrying nothing of the value.
const PATH_PATTERN_REFUSAL: &str = "The specified value for pathPattern is invalid. It must be \
                                    a relative pattern with no leading or trailing slash and \
                                    no empty segment. It must contain at least one \
                                    condition-key placeholder enclosed in braces, and each \
                                    segment must be either one whole placeholder or a literal \
                                    containing only alphanumeric characters, periods (.), \
                                    underscores (_), or hyphens (-). Literal segments must not \
                                    be '.' or '..'.";

/// The published length bounds of `WorkloadIdentityTemplatePathPatternType` (@length
/// 3..16384), which the model-level walk takes before any handler runs.
const MIN_PATH_PATTERN: usize = 3;
const MAX_PATH_PATTERN: usize = 16384;

/// A placeholder a row renders identifiers from: an attestation context key wrapped in braces,
/// "spelled exactly as the condition key is spelled" — and carrying slashes of its own, which
/// is why segments cannot be found by splitting the value on the slash.
const PLACEHOLDER: &str = "{aws:WorkloadAttestation/aws/eks/Namespace}";

/// Create a `SPIFFE` provider named `name` claiming `domain`, and answer its ARN.
async fn create_provider(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    domain: &str,
) -> String {
    let params = vec![
        param("ProviderName", name),
        param("Scheme", "SPIFFE"),
        param("WorkloadIdentityDomain", domain),
    ];
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture provider must be created, got {status} with body {body}"
    );
    format!(
        "arn:aws:iam::{}:workload-identity-provider/{name}",
        account_id()
    )
}

/// The ARN a template named `name` in `collection` carries.
fn template_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-template/{name}")
}

/// Create the template `name` under `provider_arn` with the pattern `path_pattern`.
async fn create_template(
    router: &MultiServiceRouter,
    provider_arn: &str,
    name: &str,
    path_pattern: &str,
) -> (u16, String) {
    let params = vec![
        param("Name", name),
        param("WorkloadIdentityProviderArn", provider_arn),
        param("PathPattern", path_pattern),
    ];
    call(
        router,
        "CreateWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await
}

/// Read the template at `arn`.
async fn read_template(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityTemplateArn", arn)];
    call(router, "GetWorkloadIdentityTemplate", &borrowed(&params)).await
}

/// Submit the delete of the provider at `arn`.
async fn delete_provider(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    call(
        router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

// ---------------------------------------------------------------------------
// The form the pattern has to take
// ---------------------------------------------------------------------------

/// The patterns outside the published form, by WHERE each leaves it.
fn malformed_patterns() -> Vec<(&'static str, String)> {
    vec![
        ("a leading slash", format!("/{PLACEHOLDER}")),
        ("a trailing slash", format!("{PLACEHOLDER}/")),
        ("an empty segment", format!("prod//{PLACEHOLDER}")),
        ("nothing but delimiters", "///".to_string()),
        ("no placeholder at all", "prod/payments".to_string()),
        ("a '.' literal segment", format!("./{PLACEHOLDER}")),
        ("a '..' literal segment", format!("{PLACEHOLDER}/..")),
        (
            "a '.' literal segment between two others",
            format!("prod/./{PLACEHOLDER}"),
        ),
        (
            "a segment mixing a literal and a placeholder",
            format!("prod-{PLACEHOLDER}"),
        ),
        (
            "a placeholder that is never closed",
            "{aws:WorkloadAttestation/aws/eks/Namespace".to_string(),
        ),
        ("a placeholder wrapping nothing", "{}/prod".to_string()),
        (
            "a character outside the literal class",
            format!("prod namespace/{PLACEHOLDER}"),
        ),
        (
            "a colon in a literal segment, which only a placeholder admits",
            format!("aws:prod/{PLACEHOLDER}"),
        ),
    ]
}

/// RULE: a `PathPattern` outside the published form is refused HTTP 400 `ValidationError` with
/// AWS's one sentence for that member, and NOTHING is created — so the provider the refused
/// create named keeps no dependent and its own delete is served.
#[tokio::test]
async fn a_path_pattern_outside_the_published_form_is_refused() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Malformed", "mal.example.com")
        .await;

    for (index, (case, path_pattern)) in malformed_patterns().iter().enumerate() {
        let name = format!("Refused{index}");
        let (status, body) = create_template(&router, &provider, &name, path_pattern).await;
        assert_eq!(
            status, VALUE_REFUSAL_STATUS,
            "case {case:?} ({path_pattern:?}): expected HTTP {VALUE_REFUSAL_STATUS}, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?} ({path_pattern:?}): expected the code {VALUE_REFUSAL_CODE:?}, got \
             {body}"
        );
        assert_eq!(
            element(&body, "Type"),
            "Sender",
            "case {case:?} ({path_pattern:?}): expected the refusal classified Sender, got {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            PATH_PATTERN_REFUSAL,
            "case {case:?} ({path_pattern:?}): expected AWS's pathPattern sentence, got {body}"
        );

        // The refused create wrote nothing, so the ARN it would have taken names no template.
        let arn = template_arn(account_id(), &name);
        let (status, read) = read_template(&router, &arn).await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?} ({path_pattern:?}): a refused create must store no template, got \
             {status}: {read}"
        );
    }

    // No refused create left a dependent behind, so the provider every one of them referenced
    // is deleted rather than refused for still having templates under it.
    let (status, body) = delete_provider(&router, &provider).await;
    assert_eq!(
        status, 200,
        "expected the provider no accepted create referenced to be deleted, got {status}: {body}"
    );
    assert!(
        !element(&body, "DeletionTaskId").is_empty(),
        "expected the submit to answer a deletion token, got {body}"
    );
}

/// The patterns inside the published form, by WHICH part of the grammar each exercises.
fn published_patterns() -> Vec<(&'static str, String)> {
    vec![
        (
            "one placeholder alone, carrying slashes of its own",
            PLACEHOLDER.to_string(),
        ),
        (
            "the shortest value the member admits",
            "{a}".to_string(),
        ),
        (
            "a literal before a placeholder",
            format!("prod/{PLACEHOLDER}"),
        ),
        (
            "several segments mixing literals and placeholders",
            format!("{{aws:WorkloadAttestation/aws/eks/ClusterName}}/prod/{PLACEHOLDER}"),
        ),
        (
            "a literal carrying every punctuation character the class allows",
            format!("prod.eu-west_1/{PLACEHOLDER}"),
        ),
        (
            "a literal of three dots, one past the segments the form rules out",
            format!(".../{PLACEHOLDER}"),
        ),
        (
            "a literal opening on two dots",
            format!("..prod/{PLACEHOLDER}"),
        ),
        (
            "a placeholder segment followed by a literal one",
            format!("{PLACEHOLDER}/prod"),
        ),
    ]
}

/// RULE: a `PathPattern` inside the published form is served and PERSISTED — the template's own
/// read reports the pattern the create stored, byte for byte.
#[tokio::test]
async fn a_path_pattern_in_the_published_form_is_served_and_read_back() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Published", "pub.example.com")
        .await;

    for (index, (case, path_pattern)) in published_patterns().iter().enumerate() {
        let name = format!("Served{index}");
        let (status, body) = create_template(&router, &provider, &name, path_pattern).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({path_pattern:?}): expected the create to be served, got {status} \
             with body {body}"
        );
        assert_eq!(
            element(&body, "PathPattern"),
            *path_pattern,
            "case {case:?}: expected the create to report the pattern it stored, got {body}"
        );

        let arn = template_arn(account_id(), &name);
        let (status, read) = read_template(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({path_pattern:?}): expected the template to read back, got {status}: \
             {read}"
        );
        assert_eq!(
            element(&read, "PathPattern"),
            *path_pattern,
            "case {case:?}: expected the read to report the stored pattern, got {read}"
        );
    }
}

/// RULE: the pattern's published LENGTH bounds hold too — a value of exactly the longest the
/// member admits is served, and one character past it is refused HTTP 400 under the same code
/// a refused value carries, with nothing created.
#[tokio::test]
async fn the_published_length_bounds_of_the_pattern_hold() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Bounds", "bounds.example.com")
        .await;

    // `{a}` plus `/x` repeated fills the value with whole segments, so only its LENGTH differs
    // between the rows below.
    let filled = |length: usize| {
        let mut value = "{a}".to_string();
        while value.len() + 2 <= length {
            value.push_str("/x");
        }
        while value.len() < length {
            value.push('x');
        }
        value
    };

    for (case, length, expected_status) in [
        ("the shortest the member admits", MIN_PATH_PATTERN, 200),
        ("the longest the member admits", MAX_PATH_PATTERN, 200),
        (
            "one character past the longest",
            MAX_PATH_PATTERN + 1,
            VALUE_REFUSAL_STATUS,
        ),
    ] {
        let path_pattern = filled(length);
        assert_eq!(
            path_pattern.len(),
            length,
            "case {case:?}: the row must be {length} characters long, got {}",
            path_pattern.len()
        );
        let name = format!("Bound{length}");
        let (status, body) = create_template(&router, &provider, &name, &path_pattern).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for a {length}-character pattern, \
             got {status} with body {body}"
        );
        if expected_status != 200 {
            assert_eq!(
                error_code(&body),
                VALUE_REFUSAL_CODE,
                "case {case:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {body}"
            );
            let (status, read) = read_template(&router, &template_arn(account_id(), &name)).await;
            assert_eq!(
                status, NO_SUCH_ENTITY_STATUS,
                "case {case:?}: a refused create must store no template, got {status}: {read}"
            );
        }
    }

    // Leave nothing behind: the served rows are the provider's dependents.
    for length in [MIN_PATH_PATTERN, MAX_PATH_PATTERN] {
        let params = vec![param(
            "WorkloadIdentityTemplateArn",
            &template_arn(account_id(), &format!("Bound{length}")),
        )];
        let (status, body) = call(
            &router,
            "DeleteWorkloadIdentityTemplate",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "expected the served template of {length} characters to be deleted, got {status}: \
             {body}"
        );
    }
    let (status, body) = delete_provider(&router, &provider).await;
    assert_eq!(
        status, 200,
        "expected the provider nothing references any more to be deleted, got {status}: {body}"
    );
}

// ---------------------------------------------------------------------------
// The sentence an absent template is refused with
// ---------------------------------------------------------------------------

/// RULE: a read or a delete addressing an ARN the collection holds no template under is refused
/// `NoSuchEntity` (HTTP 404) with `The Workload Identity Template with name <name> cannot be
/// found.`, the name taken from the resource part of the ARN the request carried and nothing
/// else of it.
#[tokio::test]
async fn an_absent_template_is_refused_by_the_name_the_arn_addresses() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Absent", "absent.example.com")
        .await;
    let held = "HeldTemplate";
    let (status, body) = create_template(&router, &provider, held, PLACEHOLDER).await;
    assert_eq!(
        status, 200,
        "the held template must be created, got {status} with body {body}"
    );

    // Rows: how an ARN fails to name a held template — a name nothing is held under, the held
    // name in another collection, the held name in another case, a deleted template's own ARN,
    // and the punctuation `WorkloadIdentityTemplateNameType` (@length 1..128, pattern
    // `^[A-Za-z0-9_-]+$`) admits.
    let deleted = "DeletedTemplate";
    let (status, body) = create_template(&router, &provider, deleted, PLACEHOLDER).await;
    assert_eq!(
        status, 200,
        "the template to delete must be created, got {status} with body {body}"
    );
    let params = vec![param(
        "WorkloadIdentityTemplateArn",
        &template_arn(account_id(), deleted),
    )];
    let (status, body) = call(
        &router,
        "DeleteWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "the template must be deleted first, got {status} with body {body}"
    );

    let rows = [
        ("a name nothing is held under", "NothingHere".to_string()),
        ("the held name in another collection", held.to_string()),
        ("the held name in another case", held.to_lowercase()),
        ("a template that was deleted", deleted.to_string()),
        (
            "the punctuation the name pattern admits",
            "deep_named-template-9".to_string(),
        ),
        ("the longest name the member admits", "T".repeat(128)),
    ];
    for (case, name) in &rows {
        // The collection segment differs on the row that reads another collection's ARN, which
        // is what shows the sentence carries the NAME and nothing of the collection.
        let collection = if *case == "the held name in another collection" {
            "o-a1b2c3d4e5"
        } else {
            account_id()
        };
        let arn = template_arn(collection, name);
        for action in [
            "GetWorkloadIdentityTemplate",
            "DeleteWorkloadIdentityTemplate",
        ] {
            let params = vec![param("WorkloadIdentityTemplateArn", &arn)];
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            assert_eq!(
                status, NO_SUCH_ENTITY_STATUS,
                "case {case:?} on {action}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} \
                 with body {body}"
            );
            assert_eq!(
                error_code(&body),
                NO_SUCH_ENTITY_CODE,
                "case {case:?} on {action}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
            );
            let expected =
                format!("The Workload Identity Template with name {name} cannot be found.");
            assert_eq!(
                element(&body, "Message"),
                expected,
                "case {case:?} on {action}: expected the sentence {expected:?}, got {body}"
            );
        }
    }

    // The template the collection does hold survived every refusal, so the rows above were
    // refused for naming nothing rather than because nothing is served.
    let (status, body) = read_template(&router, &template_arn(account_id(), held)).await;
    assert_eq!(
        status, 200,
        "expected the held template to survive every refused request, got {status}: {body}"
    );
}
