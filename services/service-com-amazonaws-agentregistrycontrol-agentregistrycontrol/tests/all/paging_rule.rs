// SPDX-License-Identifier: CC0-1.0

//! The paging rule every paginated listing of this service follows, driven through all four
//! of them over the real router.
//!
//! The rule under test: **a paginated list of this service answers at most the `maxResults`
//! entries the request asked for — the model's own maximum when it asks for none — in the
//! order its collection is keyed in, hands out an opaque `nextToken` naming the last entry of
//! the page exactly when the collection holds more, resumes at that entry and nowhere else,
//! and refuses a token it did not issue for the collection being listed with one
//! `ValidationException` wording rather than silently answering a first page.** The four
//! listings (`ListRegistries`, `ListPublishers`, `ListPublisherAssociations`,
//! `ListRegistryRecords`) share one implementation of that rule, so every assertion here is
//! made over a TABLE whose rows are the four operations and, for the pages, the page size the
//! request asks for.
//!
//! Nothing here waits a fixed time: the statuses this service's creates reach are clock-owed,
//! so every wait polls the CONDITION until it holds or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region in the test's SigV4 credential scope.
const REGION: &str = "us-west-2";

/// A signed-looking request, so the router resolves this service's signing name
/// (`agent-registry`). The signature itself is never checked: the test router runs with
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// How long a wait for a transition the clock owes may take before the test gives up.
/// Generous on purpose: the wait is on the CONDITION, so a loaded host only polls more times.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How many entries each collection holds while the pages are walked. Three is the smallest
/// count that lets a page of two leave something behind and still end on a page that owes no
/// token.
const ENTRIES: usize = 3;

/// The `ValidationExceptionReason` a token this service did not issue is refused with, and the
/// member of the refusal that names the field it could not read
/// (`smithy_query(query="shape", shape="ValidationException")`).
const CANNOT_PARSE: &str = "CannotParse";

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    body: Value,
    /// The wire error code (`x-amzn-errortype`), present only on a failure.
    error_code: Option<String>,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"]
            .as_str()
            .or_else(|| self.body["Message"].as_str())
            .unwrap_or_default()
    }

    /// The `nextToken` the answer carries, or `None` when it owes none.
    fn token(&self) -> Option<String> {
        self.body["nextToken"].as_str().map(str::to_string)
    }
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://agent-registry-control.{REGION}.amazonaws.com{path}"
        ))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.rsplit('#').next().unwrap_or(value).to_string());
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        body,
        error_code,
    }
}

/// The unreserved characters of RFC 3986: every other byte of a URI path segment or query
/// value travels percent-encoded, which is what an identifier given in the ARN form the model
/// allows (one carrying `:` and `/`) needs in order to arrive as ONE value.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Percent-encode one URI path segment or query value the way an SDK encodes a non-greedy
/// `@httpLabel`, so an ARN (which carries `:` and `/`) survives the trip.
fn encode_label(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// A token of the FORM this service issues — the scope it was issued for and a cursor,
/// hex-encoded with the same crate the service encodes it with — so a refusal can be driven
/// with a token issued for ANOTHER scope rather than only with a value that is no token at
/// all.
fn page_token(scope: &str, cursor: &str) -> String {
    hex::encode(format!("{scope}/{cursor}"))
}

/// Poll a read until it reports `wanted` in its `status`, or give up at the deadline.
async fn reaching(router: &MultiServiceRouter, case: &str, path: &str, wanted: &str) {
    let deadline = Instant::now() + TRANSITION_DEADLINE;
    loop {
        let got = call(router, "GET", path, None).await;
        if got.str_field("status") == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {path} never reported {wanted}, last answer {} {:?}",
            got.status,
            got.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a registry and wait for the creation the clock owes. Returns its registry id.
///
/// `approve_submissions` adds the one `AutoApprovalRule` the model declares, which approves a
/// record on submission (`smithy_query(query="shape", shape="ApprovalConfiguration")`), so the
/// records of the registry whose associations are listed can reach `APPROVED` without a
/// curator.
async fn ready_registry(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    approve_submissions: bool,
) -> String {
    let mut request = json!({ "name": name });
    if approve_submissions {
        request["approvalConfiguration"] = json!({ "autoApprovalRules": ["APPROVE_ALL"] });
    }
    let created = call(router, "POST", "/registries", Some(request)).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202 for {name:?}, got {} {:?}",
        created.status, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();
    reaching(
        router,
        case,
        &format!("/registries/{}", encode_label(&registry_id)),
        "READY",
    )
    .await;
    registry_id
}

/// Create a record, take it through the registry's approval workflow and wait for each
/// transition the clock owes. Returns its ARN.
async fn approved_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    name: &str,
) -> String {
    let created = call(
        router,
        "POST",
        &format!("/registries/{}/records", encode_label(registry_id)),
        Some(json!({
            "name": name,
            "recordType": "CUSTOM",
            "descriptors": { "custom": { "data": "{\"anything\":true}" } },
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistryRecord answers 202 for {name:?}, got {} {:?}",
        created.status, created.body
    );
    let record_arn = created.str_field("recordArn").to_string();
    let record_path = format!(
        "/registries/{}/records/{}",
        encode_label(registry_id),
        encode_label(id_of(&record_arn))
    );
    reaching(router, case, &record_path, "DRAFT").await;
    let submitted = call(
        router,
        "POST",
        &format!("{record_path}/submit-for-approval"),
        None,
    )
    .await;
    assert_eq!(
        submitted.status, 202,
        "case {case:?}: SubmitRegistryRecordForApproval answers 202 for {name:?}, got {} {:?}",
        submitted.status, submitted.body
    );
    reaching(router, case, &record_path, "APPROVED").await;
    record_arn
}

/// Create a publisher and wait for the domain verification the clock owes. Returns its ARN.
async fn active_publisher(router: &MultiServiceRouter, case: &str, domain: &str) -> String {
    let created = call(
        router,
        "POST",
        "/publishers",
        Some(json!({ "value": { "domain": domain } })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreatePublisher answers 201 for {domain:?}, got {} {:?}",
        created.status, created.body
    );
    let publisher_arn = created.str_field("publisherArn").to_string();
    reaching(
        router,
        case,
        &format!("/publishers/{}", encode_label(&publisher_arn)),
        "ACTIVE",
    )
    .await;
    publisher_arn
}

/// One paginated listing of this service: how a page of it is asked for and where its answer
/// carries the entries and the key each is paged by.
#[derive(Clone, Copy, Debug)]
enum Listing {
    Registries,
    Publishers,
    Associations,
    Records,
}

/// Every paginated operation of this service, which is every former copy of the paging rule.
const LISTINGS: [Listing; 4] = [
    Listing::Registries,
    Listing::Publishers,
    Listing::Associations,
    Listing::Records,
];

impl Listing {
    fn operation(self) -> &'static str {
        match self {
            Listing::Registries => "ListRegistries",
            Listing::Publishers => "ListPublishers",
            Listing::Associations => "ListPublisherAssociations",
            Listing::Records => "ListRegistryRecords",
        }
    }

    /// The output member the entries arrive in (`smithy_query(query="operation", …)`).
    fn items_member(self) -> &'static str {
        match self {
            Listing::Registries => "registries",
            Listing::Publishers | Listing::Associations => "items",
            Listing::Records => "registryRecords",
        }
    }

    /// How a token refusal of this listing names the scope the token would have had to be
    /// issued for: a collection of the account, or the one registry whose records are listed.
    fn scope_noun(self) -> &'static str {
        match self {
            Listing::Records => "registry",
            _ => "collection",
        }
    }

    /// The key this listing's collection is keyed by, read off one reported entry: the pages
    /// run in this key's order and the resume token names the page's last one.
    fn key_of(self, entry: &Value) -> String {
        let key = match self {
            Listing::Registries => &entry["registryId"],
            Listing::Publishers => &entry["value"]["domain"],
            Listing::Associations => &entry["recordArn"],
            Listing::Records => &entry["recordId"],
        };
        key.as_str().unwrap_or_default().to_string()
    }

    /// A token of the form this service issues, but for a DIFFERENT scope of its own, so it
    /// resumes nothing in this listing.
    fn token_from_elsewhere(self, registry_id: &str) -> String {
        match self {
            Listing::Registries => page_token("publishers", "example.com"),
            Listing::Publishers => page_token("registries", "abcdefghijkl"),
            Listing::Associations => page_token(registry_id, "abcdefghijkl"),
            Listing::Records => page_token("registries", "abcdefghijkl"),
        }
    }

    /// Ask this listing for one page.
    async fn page(
        self,
        router: &MultiServiceRouter,
        registry_id: &str,
        max_results: Option<usize>,
        token: Option<&str>,
    ) -> Reply {
        match self {
            Listing::Registries | Listing::Records => {
                let mut body = json!({});
                if let Some(max_results) = max_results {
                    body["maxResults"] = json!(max_results);
                }
                if let Some(token) = token {
                    body["nextToken"] = json!(token);
                }
                let path = match self {
                    Listing::Records => {
                        format!("/registries/{}/records-list", encode_label(registry_id))
                    }
                    _ => "/registries-list".to_string(),
                };
                call(router, "POST", &path, Some(body)).await
            }
            Listing::Publishers | Listing::Associations => {
                let collection = match self {
                    Listing::Publishers => "publishers",
                    _ => "associations",
                };
                let mut query: Vec<String> = Vec::new();
                if let Some(max_results) = max_results {
                    query.push(format!("maxResults={max_results}"));
                }
                if let Some(token) = token {
                    query.push(format!("nextToken={}", encode_label(token)));
                }
                let path = match query.is_empty() {
                    true => format!("/{collection}"),
                    false => format!("/{collection}?{}", query.join("&")),
                };
                call(router, "GET", &path, None).await
            }
        }
    }

    /// The entries one answer of this listing reports, as the keys they are paged by.
    fn keys(self, reply: &Reply) -> Vec<String> {
        reply.body[self.items_member()]
            .as_array()
            .map(|entries| entries.iter().map(|entry| self.key_of(entry)).collect())
            .unwrap_or_default()
    }
}

/// One router holding [`ENTRIES`] entries in each of the four collections: the registries of
/// the account (the records' registry among them), the publishers, the associations that bind
/// the records to a publisher, and the records of one registry. Returns the router and the id
/// of the registry whose records are listed.
async fn populated_router(case: &str) -> (MultiServiceRouter, String) {
    let router = router();
    let registry_id = ready_registry(&router, case, "paging-records", true).await;
    for index in 1..ENTRIES {
        ready_registry(&router, case, &format!("paging-registry-{index}"), false).await;
    }
    let publisher = active_publisher(&router, case, "pager.example").await;
    for index in 1..ENTRIES {
        active_publisher(&router, case, &format!("pager-{index}.example")).await;
    }
    for index in 0..ENTRIES {
        let record_arn =
            approved_record(&router, case, &registry_id, &format!("paging-record-{index}")).await;
        let associated = call(
            &router,
            "POST",
            "/associations",
            Some(json!({ "recordArn": record_arn, "publisherArn": publisher })),
        )
        .await;
        assert_eq!(
            associated.status, 201,
            "case {case:?}: AssociatePublisher answers 201 for record {index}, got {} {:?}",
            associated.status, associated.body
        );
    }
    (router, registry_id)
}

#[tokio::test]
async fn every_paginated_listing_cuts_at_max_results_and_resumes_where_it_stopped() {
    let case = "pages";
    let (router, registry_id) = populated_router(case).await;

    // Rows are the four listings crossed with the page size the request asks for: one entry
    // per page, a page that holds more than one but less than the collection, a page exactly
    // the size of the collection, and one larger than it.
    for listing in LISTINGS {
        for page_size in 1..=ENTRIES + 1 {
            let row = format!("{}/maxResults {page_size}", listing.operation());
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let reply = listing
                    .page(&router, &registry_id, Some(page_size), token.as_deref())
                    .await;
                assert_eq!(
                    reply.status, 200,
                    "case {row:?}: a listing is a read that answers 200, got {} {:?}",
                    reply.status, reply.body
                );
                let keys = listing.keys(&reply);
                assert!(
                    keys.len() <= page_size,
                    "case {row:?}: a page carries at most the maxResults asked for, got {keys:?}"
                );
                walked.extend(keys.iter().cloned());
                pages += 1;
                assert!(
                    pages <= ENTRIES + 1,
                    "case {row:?}: paging terminates, got {pages} pages holding {walked:?}"
                );
                match reply.token() {
                    Some(next) => {
                        assert_eq!(
                            keys.len(),
                            page_size,
                            "case {row:?}: a token is owed only by a full page, got {keys:?}"
                        );
                        token = Some(next);
                    }
                    None => break,
                }
            }

            assert_eq!(
                walked.len(),
                ENTRIES,
                "case {row:?}: the pages together are the whole collection, got {walked:?}"
            );
            assert!(
                walked.windows(2).all(|pair| pair[0] < pair[1]),
                "case {row:?}: the pages run in the collection's key order and repeat nothing, \
                 got {walked:?}"
            );
            let expected_pages = ENTRIES.div_ceil(page_size);
            assert_eq!(
                pages, expected_pages,
                "case {row:?}: expected {expected_pages} pages, got {pages} holding {walked:?}"
            );
        }

        // A request that names no `maxResults` pages at the model's own maximum, which is
        // more than this collection holds, so one page carries it all and owes no token.
        let whole = listing.page(&router, &registry_id, None, None).await;
        let keys = listing.keys(&whole);
        assert_eq!(
            (keys.len(), whole.token()),
            (ENTRIES, None),
            "case {}: an absent maxResults answers the whole collection in one page, got {:?}",
            listing.operation(),
            whole.body
        );
    }
}

#[tokio::test]
async fn every_paginated_listing_refuses_a_token_it_did_not_issue() {
    let case = "token refusals";
    let (router, registry_id) = populated_router(case).await;

    for listing in LISTINGS {
        // Rows differ along WHAT makes the token unusable: a value that is no token of this
        // service at all, and one of exactly the form this service issues but for another of
        // its own scopes.
        let rows: Vec<(&str, String)> = vec![
            ("not a token at all", "notatoken".to_string()),
            (
                "a token issued for another scope",
                listing.token_from_elsewhere(&registry_id),
            ),
        ];
        for (row, token) in rows {
            let refused = listing
                .page(&router, &registry_id, Some(1), Some(&token))
                .await;
            let row = format!("{}/{row}", listing.operation());
            assert_eq!(
                (refused.status, refused.error_code.as_deref()),
                (400, Some("ValidationException")),
                "case {row:?}: expected the modelled 400 ValidationException, got {} {:?} {:?}",
                refused.status,
                refused.error_code,
                refused.body
            );
            assert_eq!(
                refused.message(),
                format!(
                    "nextToken is not a pagination token this service issued for this {}",
                    listing.scope_noun()
                ),
                "case {row:?}: expected the shared token refusal wording, got {:?}",
                refused.body
            );
            assert_eq!(
                refused.str_field("reason"),
                CANNOT_PARSE,
                "case {row:?}: a token that cannot be read carries {CANNOT_PARSE}, got {:?}",
                refused.body
            );
            assert_eq!(
                refused.body["fieldList"][0]["name"].as_str(),
                Some("nextToken"),
                "case {row:?}: the refusal names the field it could not read, got {:?}",
                refused.body
            );
            assert!(
                refused.body[listing.items_member()].is_null(),
                "case {row:?}: no page is reported beside a refusal, got {:?}",
                refused.body
            );
        }

        // The refusal is the same for a token whose cursor is empty, which is a token of this
        // service's own form that names no entry to resume after.
        let empty_cursor = match listing {
            Listing::Records => page_token(&registry_id, ""),
            Listing::Registries => page_token("registries", ""),
            Listing::Publishers => page_token("publishers", ""),
            Listing::Associations => page_token("associations", ""),
        };
        let refused = listing
            .page(&router, &registry_id, Some(1), Some(&empty_cursor))
            .await;
        assert_eq!(
            (refused.status, refused.str_field("reason")),
            (400, CANNOT_PARSE),
            "case {}/an empty cursor: expected the shared token refusal, got {} {:?}",
            listing.operation(),
            refused.status,
            refused.body
        );
    }
}
