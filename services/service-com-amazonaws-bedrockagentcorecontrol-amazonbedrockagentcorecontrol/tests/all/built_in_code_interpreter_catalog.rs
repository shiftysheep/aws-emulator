// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how `ListCodeInterpreters` reports the sandbox the SERVICE
//! provides (`aws.codeinterpreter.v1`), which every account holds without anything having
//! created one.
//!
//! The rule under test: the built-in sandbox is a CATALOG entry, not a resource of the
//! account. Its row carries the name and the description the service publishes for the tool
//! — values of the service's own catalog, never derived from the id the tool answers to —
//! and no lifecycle instant at all, because nothing created it and nothing updates it, so
//! there is no `createdAt` or `lastUpdatedAt` to report. A sandbox the ACCOUNT created is
//! the other half of the rule: its row carries the name and description ITS create supplied
//! and both instants off the record that create wrote. A client telling the built-in apart
//! from the account's own sandboxes — a console, a catalog view, a "pick a sandbox" flow —
//! reads exactly those members.
//!
//! The rows span what the rule generalises over: every value `ResourceType` takes plus the
//! unfiltered listing, a created sandbox carrying a description and one carrying none, and
//! page sizes that put the catalog entry on a page of its own.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what `CreateCodeInterpreter` writes is what the listing reads.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::system_tools::{router, text, SERVICE_OWNED_ACCOUNT};

/// The region every request in this suite signs for.
const REGION: &str = "eu-central-1";

/// The reserved id of the sandbox the service provides: the first alternative of
/// `CodeInterpreterId`'s pattern `^(aws\.codeinterpreter\.v1|[a-zA-Z][a-zA-Z0-9_]{0,47}-\
/// [a-zA-Z0-9]{10})$` (`smithy_query(query="operation", operation="GetCodeInterpreter")`),
/// which no create can mint.
const RESERVED_ID: &str = "aws.codeinterpreter.v1";

/// The name and the description AWS publishes for the built-in sandbox, as its own
/// inventory reports them.
const PUBLISHED_NAME: &str = "AgentCore Code Interpreter";
const PUBLISHED_DESCRIPTION: &str = "AWS built-in code interpreter sandbox for secure code execution";

/// The members of `CodeInterpreterSummary` that report a resource's lifecycle
/// (`smithy_query(query="shape", shape="CodeInterpreterSummary")`).
const LIFECYCLE_MEMBERS: [&str; 2] = ["createdAt", "lastUpdatedAt"];

/// A SigV4 `Authorization` header for this service, which is what the router routes on and
/// what the handlers read the ARN's Region from.
fn authorization() -> String {
    let key = crate::authorized_signing_identity::AUTHORIZED_KEY_ID;
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `ListCodeInterpreters`: `POST /code-interpreters`, with the `type` filter and page size
/// the model binds to the query string (`smithy_query(query="operation",
/// operation="ListCodeInterpreters")`).
async fn list_interpreters(
    router: &MultiServiceRouter,
    kind: Option<&str>,
    max_results: Option<i64>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(kind) = kind {
        query.push(format!("type={kind}"));
    }
    if let Some(max) = max_results {
        query.push(format!("maxResults={max}"));
    }
    let uri = if query.is_empty() {
        "/code-interpreters".to_string()
    } else {
        format!("/code-interpreters?{}", query.join("&"))
    };
    send(router, "POST", &uri, Some(&json!({}))).await
}

/// `CreateCodeInterpreter`: `PUT /code-interpreters`. Hands back the minted id.
async fn create_interpreter(
    router: &MultiServiceRouter,
    name: &str,
    description: Option<&str>,
) -> String {
    let mut body = json!({
        "name": name,
        "networkConfiguration": {"networkMode": "SANDBOX"},
    });
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    let (status, created) = send(router, "PUT", "/code-interpreters", Some(&body)).await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateCodeInterpreter, got {status} ({created})"
    );
    text(&created, "codeInterpreterId")
}

/// The row of `codeInterpreterSummaries` naming `id`, if the listing reports one.
fn summary(listing: &Value, id: &str) -> Option<Value> {
    listing
        .get("codeInterpreterSummaries")?
        .as_array()?
        .iter()
        .find(|entry| text(entry, "codeInterpreterId") == id)
        .cloned()
}

/// RULE: the built-in sandbox's row is the service's catalog copy — the published name and
/// description, the service-owned ARN, status `READY` — and carries no lifecycle instant,
/// while a sandbox the account created carries the create's own values and both instants.
#[tokio::test]
async fn the_built_in_sandbox_is_listed_as_a_catalog_entry_without_lifecycle_instants() {
    let router = router();
    let described = create_interpreter(&router, "catalogDescribed", Some("a sandbox of its own")).await;
    let bare = create_interpreter(&router, "catalogBare", None).await;

    // (case, the `type` filter, whether the built-in is listed, whether the created ones are)
    let rows = [
        ("no type filter", None, true, true),
        ("type=SYSTEM", Some("SYSTEM"), true, false),
        ("type=CUSTOM", Some("CUSTOM"), false, true),
    ];

    for (case, kind, lists_built_in, lists_created) in rows {
        let (status, listed) = list_interpreters(&router, kind, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListCodeInterpreters, got {status} ({listed})"
        );

        let built_in = summary(&listed, RESERVED_ID);
        assert_eq!(
            built_in.is_some(),
            lists_built_in,
            "case {case:?}: expected the built-in sandbox listed={lists_built_in}, got {listed}"
        );
        if let Some(entry) = built_in {
            assert_eq!(
                (
                    text(&entry, "name"),
                    text(&entry, "description"),
                    text(&entry, "status"),
                    text(&entry, "codeInterpreterArn"),
                ),
                (
                    PUBLISHED_NAME.to_string(),
                    PUBLISHED_DESCRIPTION.to_string(),
                    "READY".to_string(),
                    format!(
                        "arn:aws:bedrock-agentcore:{REGION}:{SERVICE_OWNED_ACCOUNT}:\
                         code-interpreter/{RESERVED_ID}"
                    ),
                ),
                "case {case:?}: expected the catalog copy the service publishes for the \
                 built-in sandbox, got {entry}"
            );
            assert!(
                !text(&entry, "name").contains("codeinterpreter"),
                "case {case:?}: the built-in's name is the service's own, not its id spelled \
                 differently, got {}",
                text(&entry, "name")
            );
            for member in LIFECYCLE_MEMBERS {
                assert!(
                    entry[member].is_null(),
                    "case {case:?}: a sandbox nothing created reports no {member}, got {}",
                    entry[member]
                );
            }
        }

        for (created_case, id, description) in [
            ("the created sandbox carrying a description", &described, Some("a sandbox of its own")),
            ("the created sandbox carrying none", &bare, None),
        ] {
            let own = summary(&listed, id);
            assert_eq!(
                own.is_some(),
                lists_created,
                "case {case:?}, {created_case}: expected it listed={lists_created}, got {listed}"
            );
            let Some(entry) = own else {
                continue;
            };
            assert_eq!(
                text(&entry, "description"),
                description.unwrap_or_default(),
                "case {case:?}, {created_case}: expected the description the create carried, \
                 got {entry}"
            );
            for member in LIFECYCLE_MEMBERS {
                assert!(
                    entry[member].is_string(),
                    "case {case:?}, {created_case}: a sandbox this account created reports \
                     {member}, got {entry}"
                );
            }
        }
    }
}

/// The same rule holds however the listing is paged: the catalog entry carries the
/// published values and no instants on a page of its own as in the whole listing, and
/// repeating the listing does not give it any.
#[tokio::test]
async fn the_catalog_entry_is_the_same_however_the_listing_is_paged() {
    let router = router();
    create_interpreter(&router, "pagedSandbox", None).await;

    for max_results in [1, 2, 100] {
        let case = format!("maxResults={max_results}");
        // The built-in's reserved id sorts before a minted id's letters only for some
        // names, so the SYSTEM filter is what puts it on a page of its own deterministically.
        let (status, listed) = list_interpreters(&router, Some("SYSTEM"), Some(max_results)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListCodeInterpreters, got {status} ({listed})"
        );
        let entry = summary(&listed, RESERVED_ID)
            .unwrap_or_else(|| panic!("case {case:?}: the listing reported no {RESERVED_ID} ({listed})"));
        assert_eq!(
            (text(&entry, "name"), text(&entry, "description")),
            (PUBLISHED_NAME.to_string(), PUBLISHED_DESCRIPTION.to_string()),
            "case {case:?}: expected the published catalog copy, got {entry}"
        );
        for member in LIFECYCLE_MEMBERS {
            assert!(
                entry[member].is_null(),
                "case {case:?}: a sandbox nothing created reports no {member}, got {}",
                entry[member]
            );
        }
    }
}
