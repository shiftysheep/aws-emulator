// SPDX-License-Identifier: CC0-1.0

//! How this service SHAPES the refusal of a `nextToken` none of its paginated reads
//! issued, end to end over HTTP, for every paginated read it has.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: a request this service refuses over the value of one of its
//! members is answered with the error shape the SERVICE models for that failure, carrying
//! every member that shape marks `@required` — so a `nextToken` a paginated read never
//! issued is 400 `ValidationException` with a `message`, a `reason` from
//! `ValidationExceptionReason` and a `fieldList` naming the member at fault. It holds for
//! EVERY paginated read of the service, not only for the ones whose own `errors` list
//! repeats the shape, and a read still serves the tokens it does hand out.
//!
//! The table spans what the rule generalises over: the operation (every paginated read
//! this service has, including the one whose own `errors` list omits the shape), the
//! scope a read is taken in, and the FORM of the token sent (a word, an id in a character
//! class no id is minted in, a dotted number, a signed number, a pair with an unmodelled
//! prefix, and a token another read of the same service issued).

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::{active_workspace, call, emulator, Answer, CLOCK_DEADLINE, POLL_INTERVAL};

/// The `ValidationExceptionReason` value this service states for a member whose value it
/// could not honour, beside that shape's whole value set. Source:
/// `smithy_query(query="shape", shape="ValidationExceptionReason")` — `values:
/// ["UNKNOWN_OPERATION", "CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "OTHER"]`. Spelled
/// out here so a `reason` outside the modelled set fails.
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";
const VALIDATION_EXCEPTION_REASONS: [&str; 4] = [
    "UNKNOWN_OPERATION",
    "CANNOT_PARSE",
    "FIELD_VALIDATION_FAILED",
    "OTHER",
];

/// The input member every paginated read of this service carries its resume point in, and
/// so the member a refused token is named at. Source: each read's own `paginated` trait
/// (`smithy_query(query="operation", operation="ListWorkspaces")` and its siblings) —
/// `inputToken: "nextToken"`.
const NEXT_TOKEN: &str = "nextToken";

/// Tokens no read of this service hands out, as `(the form of the token, the token sent)`:
/// none is a workspace id, a decimal record id, a supported Grafana version or a
/// `<userType>-<ssoId>` pair.
const UNISSUED_TOKENS: [(&str, &str); 5] = [
    ("a word", "not-a-token"),
    (
        "hex digits outside the lower-case range ids are minted in",
        "g-ABCDEF0123",
    ),
    ("a dotted number that is no supported version", "12.0.1"),
    ("a signed number", "-1"),
    (
        "a pair whose prefix is not a modelled userType",
        "SSO_ADMIN-alice",
    ),
];

/// A well-formed `WorkspaceId` nothing ever minted: it satisfies the member's own
/// `@pattern` (`smithy_query(query="operation", operation="DescribeWorkspace")` —
/// `^g-[0-9a-f]{10}$`), so the request walk admits it and the handler is the one that
/// finds it names no workspace.
const UNMINTED_WORKSPACE_ID: &str = "g-0123456789";

/// A well-formed service-account id nothing ever minted: the ids this service mints for
/// its sub-records are decimal counter values (`ServiceAccountSummary$id`), so a decimal
/// outside the ones handed out is resolved by the handler and found missing.
const UNMINTED_RECORD_ID: &str = "987654321";

/// How long a fixture service-account token lives: long enough that no case in this suite
/// can see it expire, and well inside `secondsToLive`'s published range.
const TOKEN_SECONDS_TO_LIVE: u32 = 3600;

/// One paginated read, as a client reaches it: the operation's name, the request URI,
/// already carrying the query parameters its scope needs, and whether `maxResults` CUTS its
/// answer into pages.
struct Read {
    operation: &'static str,
    uri: String,
    /// `false` for a read that answers the whole set it serves in one page whatever
    /// `maxResults` it is given, and so hands out no token at all (`ListVersions`).
    cuts_pages: bool,
}

impl Read {
    /// The same read, asked to resume at `token`.
    fn resuming_at(&self, token: &str) -> String {
        let separator = if self.uri.contains('?') { '&' } else { '?' };
        format!("{}{separator}{NEXT_TOKEN}={token}", self.uri)
    }

    /// The same read, asked for a page of one record.
    fn first_page_of_one(&self) -> String {
        let separator = if self.uri.contains('?') { '&' } else { '?' };
        format!("{}{separator}maxResults=1", self.uri)
    }
}

/// Every paginated read of this service, against the fixtures a real request to it names.
///
/// Source: the operations carrying a `paginated` trait in `smithy_query(query="digest")` —
/// `ListWorkspaces`, `ListVersions`, `ListWorkspaceServiceAccounts`,
/// `ListWorkspaceServiceAccountTokens` and `ListPermissions` — each at the URI its own
/// `@http` trait binds it to.
fn paginated_reads(fixtures: &Fixtures) -> Vec<Read> {
    let workspace_id = &fixtures.workspace_id;
    let service_account_id = &fixtures.service_account_id;
    vec![
        Read {
            operation: "ListWorkspaces",
            uri: "/workspaces".to_string(),
            cuts_pages: true,
        },
        Read {
            operation: "ListVersions",
            uri: "/versions".to_string(),
            cuts_pages: false,
        },
        // The same read in its other scope: the versions one workspace can upgrade to.
        Read {
            operation: "ListVersions",
            uri: format!("/versions?workspace-id={workspace_id}"),
            cuts_pages: false,
        },
        Read {
            operation: "ListWorkspaceServiceAccounts",
            uri: format!("/workspaces/{workspace_id}/serviceaccounts"),
            cuts_pages: true,
        },
        Read {
            operation: "ListWorkspaceServiceAccountTokens",
            uri: format!("/workspaces/{workspace_id}/serviceaccounts/{service_account_id}/tokens"),
            cuts_pages: true,
        },
        Read {
            operation: "ListPermissions",
            uri: format!("/workspaces/{workspace_id}/permissions"),
            cuts_pages: true,
        },
    ]
}

/// The `fieldList` entries an answer carries, as `(name, message)` rows.
fn field_list(answer: &Answer) -> Vec<(String, String)> {
    answer.body["fieldList"]
        .as_array()
        .map(|fields| {
            fields
                .iter()
                .map(|field| {
                    let at = |member: &str| field[member].as_str().unwrap_or_default().to_string();
                    (at("name"), at("message"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Assert that `answer` is this service's MODELLED refusal of `token` by `operation`: the
/// status and code the model gives the shape, the two members it marks `@required`, and a
/// field list naming the member at fault.
fn assert_modelled_refusal(case: &str, operation: &str, token: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answer.body
    );
    let message = answer.message();
    assert!(
        message.contains(operation) && message.contains(token),
        "case {case:?}: the message must state which read was called and the token it was \
         sent, got {message:?}"
    );
    let reason = answer.body["reason"].as_str().unwrap_or_default();
    assert!(
        VALIDATION_EXCEPTION_REASONS.contains(&reason),
        "case {case:?}: reason must be a modelled ValidationExceptionReason, got {:?}",
        answer.body
    );
    assert_eq!(
        reason, FIELD_VALIDATION_FAILED,
        "case {case:?}: a member whose value could not be honoured is \
         {FIELD_VALIDATION_FAILED}, got {:?}",
        answer.body
    );
    let fields = field_list(answer);
    assert!(
        fields
            .iter()
            .any(|(name, detail)| name == NEXT_TOKEN && !detail.is_empty()),
        "case {case:?}: the refusal must name {NEXT_TOKEN} in its fieldList with a message, \
         got {fields:?}"
    );
}

/// The records every paginated read of this service is called against here: two
/// workspaces, two service accounts on the first, two tokens on the first account and two
/// identities holding a role in it — so each read has a second record to leave behind and
/// hands out a token of its own.
struct Fixtures {
    workspace_id: String,
    service_account_id: String,
}

/// The versions `ListVersions` publishes, read from the service itself rather than
/// written out here: this suite is about pagination, so it takes the catalogue as given
/// and only needs to know its order and size.
async fn published_versions(router: &MultiServiceRouter) -> Vec<String> {
    let answer = call(router, "GET", "/versions", None).await;
    assert_eq!(
        answer.status, 200,
        "ListVersions must publish its catalogue, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["grafanaVersions"]
        .as_array()
        .unwrap_or_else(|| panic!("ListVersions must answer a version list: {:?}", answer.body))
        .iter()
        .map(|version| version.as_str().unwrap_or_default().to_string())
        .collect()
}

async fn create_workspace(router: &MultiServiceRouter, version: &str) -> String {
    // The create is ACCEPTED, so the fixture workspace is left to settle: a change to a
    // workspace whose own create is still in flight — the service account and token this
    // suite hangs its listings off are changes to it — is refused as a conflict.
    active_workspace(
        router,
        json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "CUSTOMER_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
            "grafanaVersion": version,
        }),
    )
    .await
}

async fn create_service_account(
    router: &MultiServiceRouter,
    workspace_id: &str,
    name: &str,
) -> String {
    let account = call(
        router,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts"),
        Some(json!({"name": name, "grafanaRole": "ADMIN"})),
    )
    .await;
    assert_eq!(
        account.status, 200,
        "the fixture service account {name:?} must be created, got {} with {:?}",
        account.status, account.body
    );
    account.body["id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "CreateWorkspaceServiceAccount must answer an id: {:?}",
                account.body
            )
        })
        .to_string()
}

async fn create_account_token(
    router: &MultiServiceRouter,
    workspace_id: &str,
    service_account_id: &str,
    name: &str,
) {
    let created = call(
        router,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts/{service_account_id}/tokens"),
        Some(json!({"name": name, "secondsToLive": TOKEN_SECONDS_TO_LIVE})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the fixture service-account token {name:?} must be created, got {} with {:?}",
        created.status, created.body
    );
}

async fn grant_roles(router: &MultiServiceRouter, workspace_id: &str) {
    let granted = call(
        router,
        "PATCH",
        &format!("/workspaces/{workspace_id}/permissions"),
        Some(json!({
            "updateInstructionBatch": [{
                "action": "ADD",
                "role": "EDITOR",
                "users": [
                    {"id": "11111111-2222-3333-4444-555555555555", "type": "SSO_USER"},
                    {"id": "66666666-7777-8888-9999-aaaaaaaaaaaa", "type": "SSO_GROUP"},
                ],
            }],
        })),
    )
    .await;
    assert_eq!(
        granted.status, 200,
        "the fixture roles must be granted, got {} with {:?}",
        granted.status, granted.body
    );
}

async fn fixtures(router: &MultiServiceRouter) -> Fixtures {
    // The workspace runs the OLDEST published version, so the workspace-scoped
    // `ListVersions` — the versions it "can be upgraded to" — reports every other
    // published version and has a set of its own to page.
    let published = published_versions(router).await;
    assert!(
        published.len() >= 3,
        "a workspace-scoped ListVersions can only page an upgrade set of two or more, so this \
         suite needs a catalogue of at least three versions, got {published:?}"
    );
    let oldest = published
        .first()
        .expect("the catalogue checked above is not empty");

    let workspace_id = create_workspace(router, oldest).await;
    // A second workspace, so ListWorkspaces itself has a page to leave behind.
    create_workspace(router, oldest).await;
    let service_account_id = create_service_account(router, &workspace_id, "pagination-one").await;
    create_service_account(router, &workspace_id, "pagination-two").await;
    create_account_token(router, &workspace_id, &service_account_id, "token-one").await;
    create_account_token(router, &workspace_id, &service_account_id, "token-two").await;
    grant_roles(router, &workspace_id).await;
    Fixtures {
        workspace_id,
        service_account_id,
    }
}

/// THE RULE: every paginated read refuses a token it never issued with this service's own
/// modelled `ValidationException` — the status and code the model gives the shape, its
/// `@required` `message` and `reason`, and a `fieldList` naming `nextToken`.
#[tokio::test]
async fn every_paginated_read_refuses_an_unissued_token_with_the_modelled_shape() {
    let router = emulator();
    let fixtures = fixtures(&router).await;

    for (form, token) in UNISSUED_TOKENS {
        for read in paginated_reads(&fixtures) {
            let case = format!("{} sent {form}", read.operation);
            let answer = call(&router, "GET", &read.resuming_at(token), None).await;
            assert_modelled_refusal(&case, read.operation, token, &answer);
        }
    }
}

/// THE RULE from the other side: each read that CUTS its answer into pages serves the token
/// it issued, so the refusal is a judgement about the token rather than a blanket refusal of
/// pagination; a read that hands out no token at all answers its whole set in one page
/// instead of a truncated one.
#[tokio::test]
async fn every_paginated_read_serves_the_token_it_issued() {
    let router = emulator();
    let fixtures = fixtures(&router).await;

    for read in paginated_reads(&fixtures) {
        let case = read.operation;
        let first = call(&router, "GET", &read.first_page_of_one(), None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: a page of one must be served, got {} with {:?}",
            first.status, first.body
        );
        if !read.cuts_pages {
            // A read that cuts no pages owes no position: it served everything, so there is
            // nothing for a later page to resume at.
            assert!(
                first.body[NEXT_TOKEN].is_null(),
                "case {case:?}: a read that answers its whole set must carry no {NEXT_TOKEN}, \
                 got {:?}",
                first.body
            );
            continue;
        }
        let token = first.body[NEXT_TOKEN]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a page that left a record behind must carry a {NEXT_TOKEN}: \
                     {:?}",
                    first.body
                )
            })
            .to_string();

        let resumed = call(&router, "GET", &read.resuming_at(&token), None).await;
        assert_eq!(
            resumed.status, 200,
            "case {case:?}: a read must serve the token it issued ({token:?}), got {} with {:?}",
            resumed.status, resumed.body
        );
    }
}

/// THE RULE across the reads: a token one read issued is not a token another read issues,
/// and the read that did not issue it refuses it with the same modelled shape. The
/// workspace id `ListWorkspaces` resumes at is the one token form no other read of this
/// service hands out.
#[tokio::test]
async fn a_token_from_another_read_is_refused_with_the_modelled_shape() {
    let router = emulator();
    let fixtures = fixtures(&router).await;

    let first = call(&router, "GET", "/workspaces?maxResults=1", None).await;
    assert_eq!(
        first.status, 200,
        "the first page of ListWorkspaces must be served, got {} with {:?}",
        first.status, first.body
    );
    let workspace_token = first.body[NEXT_TOKEN]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "a page that left a workspace behind must carry a {NEXT_TOKEN}: {:?}",
                first.body
            )
        })
        .to_string();

    for read in paginated_reads(&fixtures) {
        let case = format!("a ListWorkspaces token sent to {}", read.operation);
        let answer = call(&router, "GET", &read.resuming_at(&workspace_token), None).await;
        if read.operation == "ListWorkspaces" {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: ListWorkspaces must serve its own token, got {} with {:?}",
                answer.status, answer.body
            );
            let listed: Vec<&str> = answer.body["workspaces"]
                .as_array()
                .unwrap_or_else(|| panic!("workspaces is a required member: {:?}", answer.body))
                .iter()
                .map(|workspace| workspace["id"].as_str().unwrap_or_default())
                .collect();
            assert!(
                listed.contains(&workspace_token.as_str()),
                "case {case:?}: the resumed page must start at the workspace its token named, \
                 got {listed:?}"
            );
        } else {
            assert_modelled_refusal(&case, read.operation, &workspace_token, &answer);
        }
    }
}

/// The reads of this service taken IN THE SCOPE of a record, pointed at a scope that does
/// not exist: the same catalogue as [`paginated_reads`], less the two a caller takes
/// against no record at all (`/workspaces` and the unscoped `/versions`).
fn scoped_reads(workspace_id: &str, service_account_id: &str) -> Vec<Read> {
    let fixtures = Fixtures {
        workspace_id: workspace_id.to_string(),
        service_account_id: service_account_id.to_string(),
    };
    paginated_reads(&fixtures)
        .into_iter()
        .filter(|read| read.uri.contains(workspace_id))
        .collect()
}

/// A workspace id that names no workspace because the removal the clock owed it has
/// fallen due: create one, delete it, and look again until the read reports it gone.
///
/// The loop waits for the CONDITION a read reports, never for a span of time.
async fn removed_workspace_id(router: &MultiServiceRouter, version: &str) -> String {
    let id = create_workspace(router, version).await;
    let deleted = call(router, "DELETE", &format!("/workspaces/{id}"), None).await;
    assert_eq!(
        deleted.status, 202,
        "the delete of the fixture workspace must be accepted, got {} with {:?}",
        deleted.status, deleted.body
    );

    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.status == 404 {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "the deleted fixture workspace never left the store, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE from the ORDER the refusal is taken in: refusing a `nextToken` the read never
/// issued is a judgement about the REQUEST alone — it consults nothing the store holds —
/// so every paginated read takes it BEFORE it resolves the record its scope names. A
/// request carrying both an unissued token and a scope that does not exist is therefore
/// the token's 400 `ValidationException`, identically for every read, and not the 404 one
/// of them would answer for the scope alone.
///
/// The table spans what the rule generalises over: the operation (every scoped paginated
/// read this service has), HOW the scope goes missing (an id nothing ever minted, a
/// workspace whose accepted deletion has fallen due, and a sub-record of a workspace that
/// does exist), and the form of the token sent.
#[tokio::test]
async fn an_unissued_token_is_refused_before_the_scope_is_resolved() {
    let router = emulator();
    let fixtures = fixtures(&router).await;
    let published = published_versions(&router).await;
    let oldest = published
        .first()
        .expect("ListVersions publishes a non-empty catalogue")
        .clone();
    let removed = removed_workspace_id(&router, &oldest).await;

    // (how the scope is missing, the reads taken in it)
    let scopes: Vec<(&str, Vec<Read>)> = vec![
        (
            "a workspace id nothing ever minted",
            scoped_reads(UNMINTED_WORKSPACE_ID, UNMINTED_RECORD_ID),
        ),
        (
            "a workspace whose accepted deletion has fallen due",
            scoped_reads(&removed, UNMINTED_RECORD_ID),
        ),
        (
            "a service account id nothing ever minted, on a workspace that exists",
            vec![Read {
                operation: "ListWorkspaceServiceAccountTokens",
                uri: format!(
                    "/workspaces/{}/serviceaccounts/{UNMINTED_RECORD_ID}/tokens",
                    fixtures.workspace_id
                ),
                cuts_pages: true,
            }],
        ),
    ];

    for (scope, reads) in &scopes {
        assert!(
            !reads.is_empty(),
            "case {scope:?}: the scope must carry at least one paginated read"
        );
        for read in reads {
            // The control: with no token, this very request IS the scope's own 404, so
            // the cases below are about which refusal wins and not about a read that
            // would have been served anyway.
            let case = format!("{} against {scope}", read.operation);
            let alone = call(&router, "GET", &read.uri, None).await;
            assert_eq!(
                alone.status, 404,
                "case {case:?}: a read of a scope that does not exist is 404, got {} with {:?}",
                alone.status, alone.body
            );
            assert_eq!(
                alone.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {:?}",
                alone.body
            );

            for (form, token) in UNISSUED_TOKENS {
                let case = format!("{} sent {form} against {scope}", read.operation);
                let answer = call(&router, "GET", &read.resuming_at(token), None).await;
                assert_modelled_refusal(&case, read.operation, token, &answer);
            }
        }
    }
}
