// SPDX-License-Identifier: CC0-1.0

//! The page-cut rule EVERY paginated read of this service shares, driven through one
//! listing from each place that used to state it.
//!
//! RULE: a paginated read walks its records in their own total order, skips every record
//! ordered BEFORE the position its `nextToken` named — so a page starts at the first
//! record AT OR AFTER that position, and a record that left the sequence between two
//! pages does not cut the listing short — cuts the page at the size it resolved, and owes
//! the token naming the first record it did not serve, with no token at all once it served
//! the last.
//!
//! `crate::state::cut_page` is this crate's one statement of that loop; each listing
//! states only how its records are ordered, how a position is rendered as a token and
//! which projection a page carries. This suite drives the shared path through one listing
//! from each place that used to hold a copy of the loop: `ListWorkspaces` (the copy
//! inlined in its handler), `ListPermissions` (the copy in the permissions module) and
//! `ListWorkspaceServiceAccounts` (the decimal-id copy).
//!
//! `ListVersions` is not among them for the page CUT: it answers the whole set it serves in
//! one page whatever `maxResults` it is given (`list_versions`). It is still driven here for
//! the RESUME half of the rule, which it does share — a page resumes at the first version at
//! or after the position its token named, including one whose own version has left the
//! served set.
//!
//! The rows differ along what the rule generalises over: which listing is asked, how its
//! records are ORDERED (the byte order of a workspace id, an identity's type-then-id
//! order, the numeric order of a decimal counter, the component-wise numeric order of a
//! Grafana version), how a position is rendered as a token, the page size asked for, and
//! where in the sequence a page resumes — including a position whose own record has left
//! the sequence meanwhile.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host every request here names; its first label is the route key this
/// service claims.
const HOST: &str = "grafana.us-east-1.amazonaws.com";

/// How many records each listing of this suite pages over, where the suite stores them
/// itself: enough to cut into several pages at every size asked for below.
const RECORD_COUNT: usize = 4;

/// The identities this suite grants a role to, as `(userType, SsoId)`.
///
/// The ids are of the form `User$id` documents for an `SsoId`
/// (`smithy_query(query="doc", shape="User", member="id")`: "Pattern:
/// `^([0-9a-fA-F]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$`")
/// — a UUID, with the directory-prefixed form among them. Both `UserType` values
/// (`smithy_query(query="shape", shape="UserType")` — `values: ["SSO_USER", "SSO_GROUP"]`)
/// are here, because a permission listing pages in the order of the identity's TYPE and
/// then its id.
const IDENTITIES: [(&str, &str); RECORD_COUNT] = [
    ("SSO_USER", "11111111-2222-3333-4444-555555555555"),
    ("SSO_GROUP", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
    ("SSO_USER", "0123456789-abcdef01-2345-6789-abcd-ef0123456789"),
    ("SSO_GROUP", "99999999-8888-7777-6666-555555555555"),
];

/// The roles the fixture grants, one per identity. Source:
/// `smithy_query(query="shape", shape="Role")` — `values: ["ADMIN", "EDITOR", "VIEWER"]`.
const ROLES: [&str; RECORD_COUNT] = ["ADMIN", "EDITOR", "VIEWER", "ADMIN"];

/// The oldest Grafana version this emulator supports, which a workspace can be pinned to
/// so that `ListVersions` scoped to it serves the NEWER ones. Source: the catalogue
/// `GET /versions` publishes, which this suite reads back and asserts this is the first of.
const OLDEST_VERSION: &str = "9.4";

/// How long a case waits for a state the clock owes a workspace before giving up, and how
/// often it looks again. Generous: it bounds the condition a case polls for, never the
/// speed of the host, and nothing asserts on how long it took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise the service, not SigV4: the requests carry no signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", HOST);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {path} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A workspace, optionally pinned to `grafana_version`. Answers its id; the create is
/// ACCEPTED, so the caller waits for the status the clock owes it before changing it.
async fn create_workspace(router: &MultiServiceRouter, grafana_version: Option<&str>) -> String {
    let mut body = json!({
        "accountAccessType": "CURRENT_ACCOUNT",
        "permissionType": "SERVICE_MANAGED",
        "authenticationProviders": ["AWS_SSO"],
    });
    if let Some(version) = grafana_version {
        body["grafanaVersion"] = json!(version);
    }
    let created = call(router, "POST", "/workspaces", Some(body)).await;
    assert_eq!(
        created.status, 202,
        "the workspace this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    created.body["workspace"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWorkspace must answer an id, got {:?}", created.body))
        .to_string()
}

/// Look again at the workspace `id` until it reports `ACTIVE`, or the deadline passes: a
/// workspace whose create is still in flight refuses a further change, so a case that goes
/// on to change one waits for the status it rests in first.
async fn await_active(router: &MultiServiceRouter, id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = call(router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"].as_str() == Some("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "workspace {id} never reached ACTIVE, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A service account on `workspace_id`.
async fn create_service_account(router: &MultiServiceRouter, workspace_id: &str, name: &str) {
    let created = call(
        router,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts"),
        Some(json!({"name": name, "grafanaRole": "ADMIN"})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the service account {name:?} this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
}

/// Apply one `UpdateInstruction` to `workspace_id`'s permissions.
async fn update_permissions(
    router: &MultiServiceRouter,
    workspace_id: &str,
    action: &str,
    role: &str,
    user_type: &str,
    id: &str,
) {
    let applied = call(
        router,
        "PATCH",
        &format!("/workspaces/{workspace_id}/permissions"),
        Some(json!({
            "updateInstructionBatch": [{
                "action": action,
                "role": role,
                "users": [{"id": id, "type": user_type}],
            }],
        })),
    )
    .await;
    assert_eq!(
        applied.status, 200,
        "the {action} of {role} for {user_type} {id} must be applied, got {} with {:?}",
        applied.status, applied.body
    );
    assert_eq!(
        applied.body["errors"],
        json!([]),
        "an applied batch reports no error, got {:?}",
        applied.body
    );
}

/// One paginated read under test: where it is served, which output member carries its
/// page, and how it renders a position as a token — the only parts of the shared rule a
/// listing states itself.
struct Listing {
    case: &'static str,
    path: String,
    items: &'static str,
    token_of: fn(&Value) -> String,
}

/// The id of a listed record, which is the token that resumes at it for every listing
/// whose records carry one.
fn id_token(item: &Value) -> String {
    item["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a listed record must carry an id, got {item:?}"))
        .to_string()
}

/// The token that resumes a permission listing at `item`: the identity's `UserType` and
/// its `SsoId`, the position that listing orders by.
fn identity_token(item: &Value) -> String {
    let at = |member: &str| {
        item["user"][member]
            .as_str()
            .unwrap_or_else(|| panic!("a listed entry must carry user.{member}, got {item:?}"))
    };
    format!("{}-{}", at("type"), at("id"))
}

/// The token that resumes a version listing at `item`: the version itself.
fn version_token(item: &Value) -> String {
    item.as_str()
        .unwrap_or_else(|| panic!("a listed version must be a string, got {item:?}"))
        .to_string()
}

impl Listing {
    /// One page of this listing, as `(the answer, the records it reported, its
    /// nextToken)`.
    async fn page(
        &self,
        router: &MultiServiceRouter,
        max_results: Option<usize>,
        next_token: Option<&str>,
    ) -> (Answer, Vec<Value>, Option<String>) {
        let mut query: Vec<String> = Vec::new();
        if let Some(max_results) = max_results {
            query.push(format!("maxResults={max_results}"));
        }
        if let Some(token) = next_token {
            query.push(format!("nextToken={token}"));
        }
        let separator = if self.path.contains('?') { '&' } else { '?' };
        let path = if query.is_empty() {
            self.path.clone()
        } else {
            format!("{}{separator}{}", self.path, query.join("&"))
        };
        let answer = call(router, "GET", &path, None).await;
        let records = answer.body[self.items]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let token = answer.body["nextToken"].as_str().map(str::to_string);
        (answer, records, token)
    }
}

/// The emulator every listing of the first case is served from, with its records stored.
async fn fixture() -> (MultiServiceRouter, Vec<Listing>) {
    let router = emulator();

    // RECORD_COUNT workspaces, so `ListWorkspaces` has a sequence to page over.
    let mut workspaces: Vec<String> = Vec::new();
    for _ in 0..RECORD_COUNT {
        workspaces.push(create_workspace(&router, None).await);
    }
    for id in &workspaces {
        await_active(&router, id).await;
    }

    // The service accounts and the permission records hang off the FIRST of them.
    let host = workspaces[0].clone();
    for index in 0..RECORD_COUNT {
        create_service_account(&router, &host, &format!("account-{index}")).await;
    }
    for ((user_type, id), role) in IDENTITIES.iter().zip(ROLES) {
        update_permissions(&router, &host, "ADD", role, user_type, id).await;
    }

    let listings = vec![
        Listing {
            case: "ListWorkspaces",
            path: "/workspaces".to_string(),
            items: "workspaces",
            token_of: id_token,
        },
        Listing {
            case: "ListPermissions",
            path: format!("/workspaces/{host}/permissions"),
            items: "permissions",
            token_of: identity_token,
        },
        Listing {
            case: "ListWorkspaceServiceAccounts",
            path: format!("/workspaces/{host}/serviceaccounts"),
            items: "serviceAccounts",
            token_of: id_token,
        },
    ];
    (router, listings)
}

/// Every listing cuts its page the one shared way: walking the tokens enumerates its
/// sequence exactly once at any page size, each page holds at most what was asked for, and
/// the token owed is the one naming the first record the page did not serve — none once
/// the last is served.
#[tokio::test]
async fn every_listing_cuts_its_page_by_the_one_shared_rule() {
    let (router, listings) = fixture().await;
    for listing in &listings {
        let case = listing.case;

        let (answer, whole, token) = listing.page(&router, None, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: an unpaged listing must answer HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            token, None,
            "case {case:?}: a page holding everything owes no nextToken, got {token:?}"
        );
        assert!(
            whole.len() >= RECORD_COUNT,
            "case {case:?}: expected at least {RECORD_COUNT} records to page over, got \
             {whole:?}"
        );

        for size in [1usize, 2, 3, whole.len(), whole.len() + 1] {
            let mut walked: Vec<Value> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let (answer, page, next) = listing.page(&router, Some(size), token.as_deref()).await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?} maxResults={size} page {pages}: expected HTTP 200, got {} \
                     with {:?}",
                    answer.status, answer.body
                );
                assert!(
                    page.len() <= size,
                    "case {case:?} maxResults={size} page {pages}: a page holds at most {size} \
                     records, got {page:?}"
                );
                walked.extend(page);
                pages += 1;
                assert!(
                    pages <= whole.len() + 1,
                    "case {case:?} maxResults={size}: paging did not terminate after {pages} \
                     pages, walked {walked:?}"
                );
                // The token owed names the first record not yet served, and it is owed
                // exactly while records remain.
                let owed = whole.get(walked.len()).map(listing.token_of);
                assert_eq!(
                    next, owed,
                    "case {case:?} maxResults={size} page {pages}: expected the token of the \
                     first unserved record, got {next:?}"
                );
                match next {
                    None => break,
                    Some(cursor) => token = Some(cursor),
                }
            }
            assert_eq!(
                walked, whole,
                "case {case:?} maxResults={size}: walking every page must enumerate the \
                 sequence once, in the order it is served"
            );
        }

        // A token resumes AT the record it names, whatever its position: the page served
        // from it is exactly the tail of the sequence from there.
        for start in 0..whole.len() {
            let cursor = (listing.token_of)(&whole[start]);
            let (answer, tail, token) = listing.page(&router, None, Some(&cursor)).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?} nextToken={cursor:?}: expected HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                tail.as_slice(),
                &whole[start..],
                "case {case:?} nextToken={cursor:?}: a page must resume at the record the \
                 token names, got {tail:?}"
            );
            assert_eq!(
                token, None,
                "case {case:?} nextToken={cursor:?}: the last page owes no nextToken, got \
                 {token:?}"
            );
        }
    }
}

/// A token whose own record has left the sequence still serves a page: every listing
/// resumes at the first record AT OR AFTER the position the token named, so a record that
/// went away between two pages does not cut the listing short.
#[tokio::test]
async fn a_token_whose_record_left_the_sequence_resumes_at_the_next_record() {
    // ListPermissions: the identity the token names has had its role revoked.
    {
        let router = emulator();
        let workspace = create_workspace(&router, None).await;
        await_active(&router, &workspace).await;
        for ((user_type, id), role) in IDENTITIES.iter().zip(ROLES) {
            update_permissions(&router, &workspace, "ADD", role, user_type, id).await;
        }
        let listing = Listing {
            case: "ListPermissions",
            path: format!("/workspaces/{workspace}/permissions"),
            items: "permissions",
            token_of: identity_token,
        };
        let case = listing.case;
        let (_, whole, _) = listing.page(&router, None, None).await;
        let at = whole.len() / 2;
        let cursor = identity_token(&whole[at]);
        let role = whole[at]["role"]
            .as_str()
            .unwrap_or_else(|| panic!("a listed entry must carry a role, got {:?}", whole[at]))
            .to_string();
        let user_type = whole[at]["user"]["type"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let id = whole[at]["user"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        update_permissions(&router, &workspace, "REVOKE", &role, &user_type, &id).await;

        let (answer, tail, token) = listing.page(&router, None, Some(&cursor)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} nextToken={cursor:?} (role revoked): expected HTTP 200, got {} with \
             {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            tail.as_slice(),
            &whole[at + 1..],
            "case {case:?} nextToken={cursor:?} (role revoked): a page must resume at the first \
             entry after the position the token named, got {tail:?}"
        );
        assert_eq!(
            token, None,
            "case {case:?} nextToken={cursor:?} (role revoked): the last page owes no nextToken, \
             got {token:?}"
        );
    }

    // ListWorkspaces: the workspace the token names has been deleted.
    {
        let router = emulator();
        let mut created: Vec<String> = Vec::new();
        for _ in 0..RECORD_COUNT {
            created.push(create_workspace(&router, None).await);
        }
        for id in &created {
            await_active(&router, id).await;
        }
        let listing = Listing {
            case: "ListWorkspaces",
            path: "/workspaces".to_string(),
            items: "workspaces",
            token_of: id_token,
        };
        let case = listing.case;
        let (_, whole, _) = listing.page(&router, None, None).await;
        let at = whole.len() / 2;
        let cursor = id_token(&whole[at]);
        let deleted = call(&router, "DELETE", &format!("/workspaces/{cursor}"), None).await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?}: the workspace {cursor:?} this case removes must be deleted, got {} \
             with {:?}",
            deleted.status, deleted.body
        );
        // The delete is ACCEPTED, so the record leaves the listing once the clock owes its
        // removal: look again until it is gone.
        let deadline = Instant::now() + SETTLE_DEADLINE;
        let remaining = loop {
            let (_, remaining, _) = listing.page(&router, None, None).await;
            if !remaining.iter().any(|item| id_token(item) == cursor) {
                break remaining;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: workspace {cursor:?} never left the listing, last read \
                 {remaining:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };

        let (answer, tail, token) = listing.page(&router, None, Some(&cursor)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} nextToken={cursor:?} (workspace deleted): expected HTTP 200, got {} \
             with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            tail.as_slice(),
            &remaining[at..],
            "case {case:?} nextToken={cursor:?} (workspace deleted): a page must resume at the \
             first workspace after the position the token named, got {tail:?}"
        );
        assert_eq!(
            token, None,
            "case {case:?} nextToken={cursor:?} (workspace deleted): the last page owes no \
             nextToken, got {token:?}"
        );
    }

    // ListVersions: the version the token names is not in the set this call serves — the
    // workspace runs it, so its upgrade targets start after it. Its order is the NUMERIC
    // order of the version's components, not the byte order of its text.
    {
        let router = emulator();
        let catalog_listing = Listing {
            case: "ListVersions",
            path: "/versions".to_string(),
            items: "grafanaVersions",
            token_of: version_token,
        };
        let (_, catalog, _) = catalog_listing.page(&router, None, None).await;
        let catalog: Vec<String> = catalog.iter().map(version_token).collect();
        assert_eq!(
            catalog.first().map(String::as_str),
            Some(OLDEST_VERSION),
            "the catalogue must be served oldest first, got {catalog:?}"
        );

        let workspace = create_workspace(&router, Some(OLDEST_VERSION)).await;
        await_active(&router, &workspace).await;
        let listing = Listing {
            case: "ListVersions",
            path: format!("/versions?workspace-id={workspace}"),
            items: "grafanaVersions",
            token_of: version_token,
        };
        let case = listing.case;
        let (answer, tail, token) = listing.page(&router, None, Some(OLDEST_VERSION)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} nextToken={OLDEST_VERSION:?} (version not in the set): expected HTTP \
             200, got {} with {:?}",
            answer.status, answer.body
        );
        let served: Vec<String> = tail.iter().map(version_token).collect();
        assert_eq!(
            served.as_slice(),
            &catalog[1..],
            "case {case:?} nextToken={OLDEST_VERSION:?} (version not in the set): a page must \
             resume at the first version after the position the token named, got {served:?}"
        );
        assert_eq!(
            token, None,
            "case {case:?} nextToken={OLDEST_VERSION:?}: the last page owes no nextToken, got \
             {token:?}"
        );
    }
}
