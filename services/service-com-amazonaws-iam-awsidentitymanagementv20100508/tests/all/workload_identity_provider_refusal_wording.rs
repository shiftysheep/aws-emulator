// SPDX-License-Identifier: CC0-1.0

//! How the workload identity provider surface WORDS the two refusals its model states in prose
//! rather than as an error shape, end to end over the awsQuery wire.
//!
//! Two rules are under test:
//!
//! 1. A create whose `Scheme` and `WorkloadIdentityDomain` cannot hold together — the pair the
//!    member's own documentation states, "required when Scheme is SPIFFE … Do not include it
//!    when Scheme is NONE"
//!    (`smithy_query(query="operation", operation="CreateWorkloadIdentityProvider")` ->
//!    `CreateWorkloadIdentityProviderRequest$WorkloadIdentityDomain`) — is a value IAM will not
//!    accept, so it is refused by IAM's own value-refusal layer: HTTP 400 under the code every
//!    unacceptable value is refused with (`ValidationError`), never under the `InvalidInput`
//!    that the modelled `InvalidInputException` renders through its `awsQueryError` trait. Each
//!    combination carries IAM's own fixed sentence: the SPIFFE side states the member the
//!    scheme makes required, and the NONE side states the rule over the trust domain the scheme
//!    roots no identifier at.
//!
//! 2. A `GetWorkloadIdentityProviderDeletionStatus` read of a `DeletionTaskId` that names no
//!    deletion — one the account holds nothing under, and one whose validity is up — is refused
//!    `NoSuchEntity` (HTTP 404, `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`) in
//!    ONE fixed sentence stating both of those conditions and echoing no part of the id it was
//!    asked about.
//!
//! Each suite is a TABLE whose rows differ along what its rule generalises over — for the
//! create, which side of the pair is wrong and the shape of the domain the request did or did
//! not carry (absent, one label, several labels, the longest the member admits); for the read,
//! how a token fails to name a held deletion and the shape of the value it carries (the
//! shortest and the longest `DeletionTaskIdType` admits, a near miss of a held token, a value
//! of another family's shape) — so no single request is the specification.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Error.Message`) of a provider that really was
//! persisted and a deletion that really was submitted. The awsQuery harness (`call`,
//! `element`, `error_code`, `param`, `borrowed`) is the one `tests/all/user_lifecycle.rs` and
//! `tests/all/role_lifecycle.rs` own and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The code and status IAM refuses a value it will not accept with: the query protocols' own
/// validation code, which this service states for every input refusal it takes itself
/// (`src/service.rs`, and `crate::scaffolded::Scaffolded::validation_error` for a rule a
/// handler enforces).
const VALUE_REFUSAL_CODE: &str = "ValidationError";
const VALUE_REFUSAL_STATUS: u16 = 400;

/// The code and status `NoSuchEntityException` carries
/// (`smithy_query(query="operation", operation="GetWorkloadIdentityProviderDeletionStatus")` ->
/// `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// The sentence a read of a `DeletionTaskId` naming no deletion is refused with: wholly fixed,
/// stating BOTH conditions that produce the refusal and interpolating nothing.
const NO_SUCH_DELETION_TASK: &str =
    "The DeletionTaskId does not identify a deletion task, or the task has expired.";

/// The ARN a provider named `name` in this account carries.
fn provider_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:workload-identity-provider/{name}",
        account_id()
    )
}

/// One `CreateWorkloadIdentityProvider` request whose scheme and domain the row judges.
struct SchemeCase {
    /// What the row exercises, named in every assertion.
    case: &'static str,
    /// `Scheme`, one of the values `workloadIdentityProviderSchemeType` declares (NONE |
    /// SPIFFE).
    scheme: &'static str,
    /// `WorkloadIdentityDomain`, or `None` for a request that carries none.
    domain: Option<String>,
    /// The sentence the refusal must carry, or `None` when the combination is served.
    refusal: Option<&'static str>,
}

/// Call `CreateWorkloadIdentityProvider` for `name` with the row's scheme and domain.
async fn create(
    router: &MultiServiceRouter,
    name: &str,
    scheme: &str,
    domain: Option<&str>,
) -> (u16, String) {
    let mut params = vec![param("ProviderName", name), param("Scheme", scheme)];
    if let Some(domain) = domain {
        params.push(param("WorkloadIdentityDomain", domain));
    }
    call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

/// RULE: a `Scheme`/`WorkloadIdentityDomain` combination the scheme does not admit is refused
/// HTTP 400 under IAM's value-refusal code — not the modelled `InvalidInput` — with the
/// sentence stating the rule over the domain, and nothing is created.
#[tokio::test]
async fn a_scheme_and_domain_that_cannot_hold_together_is_refused_as_a_bad_value() {
    let router = router();

    // The rows span both sides of the pair and the domain shapes `WorkloadIdentityDomainType`
    // admits (@length 1..64, pattern
    // `^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?){0,31}$`):
    // one label, several labels, and the longest value the member admits.
    // 64 characters, the longest the member admits, in two labels each inside the 63-character
    // label the pattern allows.
    let longest = {
        let mut domain = "a".repeat(62);
        domain.push('.');
        domain.push('b');
        domain
    };
    let rows = [
        SchemeCase {
            case: "NONE carrying a multi-label domain",
            scheme: "NONE",
            domain: Some("refused.example.com".to_string()),
            refusal: Some("Domain must be omitted when Scheme is NONE."),
        },
        SchemeCase {
            case: "NONE carrying a single-label domain",
            scheme: "NONE",
            domain: Some("refused".to_string()),
            refusal: Some("Domain must be omitted when Scheme is NONE."),
        },
        SchemeCase {
            case: "NONE carrying the longest domain the member admits",
            scheme: "NONE",
            domain: Some(longest.clone()),
            refusal: Some("Domain must be omitted when Scheme is NONE."),
        },
        SchemeCase {
            case: "SPIFFE carrying no domain at all",
            scheme: "SPIFFE",
            domain: None,
            refusal: Some("WorkloadIdentityDomain is required."),
        },
        SchemeCase {
            case: "SPIFFE carrying a multi-label domain",
            scheme: "SPIFFE",
            domain: Some("served.example.com".to_string()),
            refusal: None,
        },
        SchemeCase {
            case: "SPIFFE carrying the longest domain the member admits",
            scheme: "SPIFFE",
            domain: Some(longest),
            refusal: None,
        },
        SchemeCase {
            case: "NONE carrying no domain at all",
            scheme: "NONE",
            domain: None,
            refusal: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let name = format!("Pair{index}");
        let (status, body) = create(&router, &name, row.scheme, row.domain.as_deref()).await;
        let Some(expected) = row.refusal else {
            assert_eq!(
                status,
                200,
                "case {:?}: expected the combination to be served, got {status} with body {body}",
                row.case
            );
            continue;
        };
        assert_eq!(
            status, VALUE_REFUSAL_STATUS,
            "case {:?}: expected HTTP {VALUE_REFUSAL_STATUS}, got {status} with body {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {:?} with body {body}",
            row.case,
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            expected,
            "case {:?}: expected the sentence {expected:?}, got {:?}",
            row.case,
            element(&body, "Message")
        );
        // Nothing was created for a refused combination, so the refusal is a refusal of the
        // whole request rather than wording over a provider that exists.
        let read_params = vec![param("WorkloadIdentityProviderArn", &provider_arn(&name))];
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityProvider",
            &borrowed(&read_params),
        )
        .await;
        assert_eq!(
            status,
            NO_SUCH_ENTITY_STATUS,
            "case {:?}: expected the refused create to write nothing, got {status}: {read}",
            row.case
        );
    }
}

/// RULE: a `DeletionTaskId` that names no deletion of a workload identity provider is refused
/// `NoSuchEntity` (HTTP 404) with the one fixed sentence stating both conditions, whatever the
/// token looks like.
#[tokio::test]
async fn a_deletion_task_that_names_nothing_is_refused_with_both_conditions_stated() {
    let router = router();

    // A deletion the account DOES hold, so a row can miss a held token by a character and the
    // suite can show the refusals left it readable.
    let name = "Retired";
    let (status, body) = create(&router, name, "SPIFFE", Some("retired.example.com")).await;
    assert_eq!(
        status, 200,
        "the fixture create must be served, got {status} with body {body}"
    );
    let params = vec![param("WorkloadIdentityProviderArn", &provider_arn(name))];
    let (status, body) = call(
        &router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture delete must be served, got {status} with body {body}"
    );
    let held = element(&body, "DeletionTaskId");
    assert!(
        !held.is_empty(),
        "the fixture delete must answer a DeletionTaskId, got {body}"
    );

    // The rows span how a token fails to name a held deletion and the shapes
    // `DeletionTaskIdType` admits (@length 1..1000): a token of the shape this service mints
    // that it never minted, a held token short of its last character, a held token with a tail,
    // another deletion family's shape, and the shortest and longest values the member admits.
    let rows = [
        (
            "a uuid nothing was minted for",
            "00000000-0000-0000-0000-000000000000".to_string(),
        ),
        ("a held token cut short", held[..held.len() - 1].to_string()),
        ("a held token with a tail", format!("{held}0")),
        (
            "another deletion family's shape",
            "task/aws-service-role/svc.amazonaws.com/AWSServiceRoleForSvc/\
             11111111-2222-3333-4444-555555555555"
                .to_string(),
        ),
        ("the shortest value the member admits", "x".to_string()),
        ("the longest value the member admits", "z".repeat(1000)),
    ];
    for (case, token) in &rows {
        let params = vec![param("DeletionTaskId", token)];
        let (status, body) = call(
            &router,
            "GetWorkloadIdentityProviderDeletionStatus",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {:?} with body {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            NO_SUCH_DELETION_TASK,
            "case {case:?}: expected the sentence {NO_SUCH_DELETION_TASK:?}, got {:?}",
            element(&body, "Message")
        );
        // The sentence carries no part of the token the request supplied, so two tokens that
        // name no deletion cannot be told apart by the message.
        let message = element(&body, "Message");
        for part in token.split('/').filter(|part| part.len() > 4) {
            assert!(
                !message.contains(part),
                "case {case:?}: the refusal must name no part of the token, got {message:?} \
                 carrying {part:?}"
            );
        }
    }

    // The token the submit DID answer still reports its deletion, so the rows above were
    // refused for naming no deletion rather than because nothing is readable.
    let params = vec![param("DeletionTaskId", &held)];
    let (status, body) = call(
        &router,
        "GetWorkloadIdentityProviderDeletionStatus",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the submitted deletion to still be readable, got {status}: {body}"
    );
    assert!(
        !element(&body, "Status").is_empty(),
        "expected the held deletion to report a status, got {body}"
    );
}
