// SPDX-License-Identifier: CC0-1.0

//! The schema-version catalog over the wire: `ListSchemaVersions` -> `GetSchemaVersion`.
//!
//! RULE: a schema version is PUBLISHED data this service holds — no operation of its surface
//! creates, updates or deletes one — so `ListSchemaVersions` (GET `/schema-versions/{Type}`,
//! `@readonly`) reports the rows the collection its `Type` label names holds, SCOPED by every
//! filter the request carried (`SchemaIdFilter`, `NamespaceFilter`, `VisibilityFilter`,
//! `SemanticVersionFilter`, with `$latest` selecting the highest version each schema id is
//! published at), paged at `MaxResults` with a `NextToken` that resumes where the page
//! stopped; and `GetSchemaVersion` (GET `/schema-versions/{Type}/{SchemaVersionedId}`,
//! `@readonly`) reports exactly the row that collection publishes under the versioned id,
//! resolving `$latest` to its highest published version and answering the modelled
//! `ResourceNotFoundException` (HTTP 404) for a versioned id the collection publishes no row
//! for.
//!
//! The recorded units this was derived from
//! (`iot-managed-integrations.schema-version-latest-matches-highest-listed-version`,
//! `…-list-filters-scope-items`, `…-unlisted-version-not-found`) are single rows of the
//! tables below. The rows differ along what the rule generalises over: which filter is sent
//! and with what value, how many filters at once, the page size at both modelled bounds and
//! inside them, the type collection the request names, and the form of the versioned id a read
//! resolves (an exact version, `$latest`, a version the catalog does not publish, and one
//! published only under the other type).
//!
//! Every case drives the real restJson1 request path (`MultiServiceRouter::dispatch`), so the
//! routes, statuses, bodies and modelled errors asserted here are the ones a client sees. The
//! expectations are taken from the list itself rather than from a transcribed table, so the
//! two operations are asserted against one another: what the list reports is what the read
//! must serve, and what it does not report must not resolve.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::state::{
    LATEST_VERSION_SELECTOR, SCHEMA_VERSION_NOT_AVAILABLE_MESSAGE, SCHEMA_VERSION_PAGE_LIMIT,
};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::label;

/// The region the test's requests are signed for.
const REGION: &str = "us-east-1";

/// The `SchemaVersionType` values, which are the whole enum
/// (`smithy_query(query="shape",shape="SchemaVersionType")` -> capability | definition). Each
/// is one collection, named by the `@httpLabel` of both operations.
const TYPES: [&str; 2] = ["capability", "definition"];

/// The `SchemaVersionVisibility` values
/// (`smithy_query(query="shape",shape="SchemaVersionVisibility")` -> PUBLIC | PRIVATE).
const PUBLIC: &str = "PUBLIC";
/// See [`PUBLIC`].
const PRIVATE: &str = "PRIVATE";

/// The `SchemaVersionFormat` values
/// (`smithy_query(query="shape",shape="SchemaVersionFormat")` -> AWS | ZCL | CONNECTOR).
const FORMATS: [&str; 3] = ["AWS", "ZCL", "CONNECTOR"];

/// The wire error codes the model's `@httpError` shapes are rendered under.
const VALIDATION: &str = "ValidationException";
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The `@range` bounds of `MaxResults`
/// (`smithy_query(query="operation",operation="ListSchemaVersions")` -> range 1..1000).
const MAX_RESULTS_BOUNDS: (i64, i64) = (1, 1000);

/// One HTTP answer, reduced to what the assertions read.
struct Reply {
    status: u16,
    /// The restJson1 error code, from `x-amzn-errortype`.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    fn member(&self, name: &str) -> Option<&Value> {
        self.body.get(name).filter(|value| !value.is_null())
    }

    fn string(&self, name: &str) -> Option<&str> {
        self.member(name).and_then(Value::as_str)
    }

    /// The reason an error body carries, on the member the model declares for it.
    fn message(&self) -> &str {
        self.string("Message")
            .or_else(|| self.string("message"))
            .unwrap_or_default()
    }

    /// The `Items` of a list answer.
    fn items(&self) -> Vec<Value> {
        self.member("Items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

/// One reported schema version, as the assertions compare them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Row {
    schema_id: String,
    schema_type: String,
    namespace: String,
    semantic_version: String,
    visibility: String,
    description: String,
}

impl Row {
    /// The row a list item or a read answer reports, with every member the shape declares.
    fn of(value: &Value) -> Self {
        let member = |name: &str| {
            value
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        Self {
            schema_id: member("SchemaId"),
            schema_type: member("Type"),
            namespace: member("Namespace"),
            semantic_version: member("SemanticVersion"),
            visibility: member("Visibility"),
            description: member("Description"),
        }
    }

    /// This row's `SchemaVersionedId`, as a read names it.
    fn versioned_id(&self) -> String {
        format!("{}@{}", self.schema_id, self.semantic_version)
    }
}

/// A router holding one `iotmanagedintegrations` service over a fresh shared engine: the same
/// assembly `core/router` performs, with one service mounted.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// Send one GET, signed for [`REGION`], and reduce the answer. The `Authorization` credential
/// scope is what routes the request to this service and names its region.
async fn get(router: &MultiServiceRouter, path_and_query: &str) -> Reply {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://iotmanagedintegrations.{REGION}.amazonaws.com{path_and_query}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTESTTEST/20260101/{REGION}/\
                 iotmanagedintegrations/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::new())
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        error_type,
        body,
    }
}

/// `ListSchemaVersions` for `schema_type` with the raw `query` (empty for none).
async fn list(router: &MultiServiceRouter, schema_type: &str, query: &str) -> Reply {
    get(router, &format!("/schema-versions/{schema_type}{query}")).await
}

/// `GetSchemaVersion` for `versioned_id`. `SchemaVersionedId` is a NON-greedy `@httpLabel`, so
/// it fills ONE path segment and every byte outside the unreserved set — the `@` it always
/// carries and the `$` of `$latest` — is percent-encoded, which is what an SDK puts on the
/// wire.
async fn read(
    router: &MultiServiceRouter,
    schema_type: &str,
    versioned_id: &str,
    format: Option<&str>,
) -> Reply {
    let query = format.map_or_else(String::new, |format| format!("?Format={format}"));
    get(
        router,
        &format!(
            "/schema-versions/{schema_type}/{}{query}",
            label(versioned_id)
        ),
    )
    .await
}

/// Assert one answer is a 200 list and answer the rows it reported, in order.
fn listed(case: &str, reply: &Reply) -> Vec<Row> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200, got {} with body {:?}",
        reply.status, reply.body
    );
    reply.items().iter().map(Row::of).collect()
}

/// Assert one answer is the modelled refusal `status`/`code` carrying a reason.
fn assert_refused(case: &str, reply: &Reply, status: u16, code: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some(code),
        "case {case:?}: expected the modelled {code} code, got {:?}",
        reply.error_type
    );
    assert!(
        !reply.message().is_empty(),
        "case {case:?}: expected the modelled Message member to carry a reason, got body {:?}",
        reply.body
    );
}

/// Every row one collection publishes, walked through the token chain so the whole collection
/// is read however large it is.
async fn whole_collection(router: &MultiServiceRouter, schema_type: &str) -> Vec<Row> {
    let case = format!("{schema_type}/whole collection");
    let mut rows = Vec::new();
    let mut query = String::new();
    loop {
        let reply = list(router, schema_type, &query).await;
        rows.extend(listed(&case, &reply));
        match reply.string("NextToken") {
            None => break,
            Some(token) => query = format!("?NextToken={token}"),
        }
    }
    rows
}

/// RULE: each collection reports the rows published under the `Type` its label names, every
/// reported row carries each member the shape declares, and no row of the other collection
/// appears in it.
#[tokio::test]
async fn each_type_reports_its_own_published_collection() {
    let router = emulator();

    for schema_type in TYPES {
        let case = format!("ListSchemaVersions/{schema_type}");
        let rows = whole_collection(&router, schema_type).await;
        assert!(
            !rows.is_empty(),
            "case {case:?}: expected the published collection to carry rows, got none"
        );

        for row in &rows {
            assert_eq!(
                row.schema_type, schema_type,
                "case {case:?}: expected every item to carry Type {schema_type:?}, got {row:?}"
            );
            assert_eq!(
                row.visibility, PUBLIC,
                "case {case:?}: expected a published row to be {PUBLIC}, got {row:?}"
            );
            assert!(
                !row.schema_id.is_empty()
                    && !row.namespace.is_empty()
                    && !row.semantic_version.is_empty()
                    && !row.description.is_empty(),
                "case {case:?}: expected every declared member to be reported, got {row:?}"
            );
            assert!(
                row.schema_id.starts_with(&format!("{}.", row.namespace)),
                "case {case:?}: expected the id to carry its namespace, got {row:?}"
            );
        }

        // One row per (id, version): a repeated row would make the read of it ambiguous.
        let distinct: BTreeSet<String> = rows.iter().map(Row::versioned_id).collect();
        assert_eq!(
            distinct.len(),
            rows.len(),
            "case {case:?}: expected each schema id and version once, got {rows:?}"
        );

        // A schema id is published at as many versions as the catalog publishes it at, so the
        // collection carries several rows for at least one of its ids — which is what makes
        // `$latest` a choice rather than the only row there is.
        let ids: BTreeSet<&str> = rows.iter().map(|row| row.schema_id.as_str()).collect();
        assert!(
            ids.len() < rows.len(),
            "case {case:?}: expected at least one schema id published at several versions, got \
             {rows:?}"
        );
    }
}

/// RULE: every filter SCOPES the collection — the items a filtered list reports are exactly
/// the items of the unfiltered collection that carry the value the filter named, in the same
/// order — and a filter matching nothing answers an empty page rather than a refusal.
#[tokio::test]
async fn every_filter_scopes_the_reported_items() {
    let router = emulator();

    for schema_type in TYPES {
        let published = whole_collection(&router, schema_type).await;
        let first = published.first().expect("a published row").clone();
        let namespaces: BTreeSet<&str> = published
            .iter()
            .map(|row| row.namespace.as_str())
            .collect();
        let versions: BTreeSet<&str> = published
            .iter()
            .map(|row| row.semantic_version.as_str())
            .collect();

        // Each row is (the query the request carries, the predicate a reported item must
        // satisfy). The rows differ along WHICH filter is sent, its value, and how many
        // filters apply at once.
        type Predicate = Box<dyn Fn(&Row) -> bool>;
        let mut cases: Vec<(String, Predicate)> = vec![
            (String::new(), Box::new(|_: &Row| true)),
            (
                format!("?SchemaIdFilter={}", first.schema_id),
                Box::new({
                    let schema_id = first.schema_id.clone();
                    move |row: &Row| row.schema_id == schema_id
                }),
            ),
            (
                format!("?VisibilityFilter={PUBLIC}"),
                Box::new(|row: &Row| row.visibility == PUBLIC),
            ),
            (
                format!("?VisibilityFilter={PRIVATE}"),
                Box::new(|row: &Row| row.visibility == PRIVATE),
            ),
            (
                format!(
                    "?SchemaIdFilter={}&NamespaceFilter={}&SemanticVersionFilter={}",
                    first.schema_id, first.namespace, first.semantic_version
                ),
                Box::new({
                    let wanted = first.clone();
                    move |row: &Row| *row == wanted
                }),
            ),
            (
                // A schema id the catalog publishes in no collection.
                "?SchemaIdFilter=none.NoSuchSchema".to_string(),
                Box::new(|_: &Row| false),
            ),
            (
                // A namespace the catalog publishes nothing in.
                "?NamespaceFilter=nobody".to_string(),
                Box::new(|_: &Row| false),
            ),
            (
                // A version no row is published at.
                "?SemanticVersionFilter=99.0".to_string(),
                Box::new(|_: &Row| false),
            ),
        ];
        for namespace in namespaces {
            let wanted = namespace.to_string();
            cases.push((
                format!("?NamespaceFilter={namespace}"),
                Box::new(move |row: &Row| row.namespace == wanted),
            ));
        }
        for version in versions {
            let wanted = version.to_string();
            cases.push((
                format!("?SemanticVersionFilter={version}"),
                Box::new(move |row: &Row| row.semantic_version == wanted),
            ));
        }

        for (query, matches) in cases {
            let case = format!("{schema_type}{query}");
            let reply = list(&router, schema_type, &query).await;
            let reported = listed(&case, &reply);
            let expected: Vec<Row> = published
                .iter()
                .filter(|row| matches(row))
                .cloned()
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected exactly the rows the filter names, got {reported:?}"
            );
        }
    }
}

/// RULE: `SemanticVersionFilter=$latest` scopes the collection to the HIGHEST version each
/// schema id is published at — one row per published id — which is the same version
/// `GetSchemaVersion` resolves `$latest` to.
#[tokio::test]
async fn the_latest_filter_reports_one_highest_version_per_schema_id() {
    let router = emulator();

    for schema_type in TYPES {
        let case = format!("{schema_type}?SemanticVersionFilter={LATEST_VERSION_SELECTOR}");
        let published = whole_collection(&router, schema_type).await;
        let reply = list(
            &router,
            schema_type,
            &format!("?SemanticVersionFilter={}", label(LATEST_VERSION_SELECTOR)),
        )
        .await;
        let reported = listed(&case, &reply);

        let ids: BTreeSet<&str> = published.iter().map(|row| row.schema_id.as_str()).collect();
        assert_eq!(
            reported.len(),
            ids.len(),
            "case {case:?}: expected one row per published schema id ({}), got {reported:?}",
            ids.len()
        );
        for row in &reported {
            let highest = highest_listed(&published, &row.schema_id);
            assert_eq!(
                row.semantic_version, highest,
                "case {case:?}: expected {:?} at its highest published version {highest:?}, got \
                 {:?}",
                row.schema_id, row.semantic_version
            );
        }
    }
}

/// The highest version `schema_id` is listed at, compared by numeric component as a version is
/// (`SchemaVersionVersion` is `^(\d+\.\d+(\.\d+)?|\$latest)$`).
fn highest_listed(rows: &[Row], schema_id: &str) -> String {
    rows.iter()
        .filter(|row| row.schema_id == schema_id)
        .map(|row| row.semantic_version.clone())
        .max_by_key(|version| components(version))
        .unwrap_or_default()
}

/// One version's `(major, minor, patch)`.
fn components(version: &str) -> (u64, u64, u64) {
    let mut parts = version.split('.').map(|part| part.parse().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// RULE: a page carries at most `MaxResults` items and the `NextToken` it answers with resumes
/// exactly where it stopped, so the token chain reports every row of the collection exactly
/// once and the last page carries no token.
#[tokio::test]
async fn the_token_chain_reports_every_row_exactly_once() {
    let router = emulator();

    for schema_type in TYPES {
        let published = whole_collection(&router, schema_type).await;
        let (min_results, max_results) = MAX_RESULTS_BOUNDS;

        // Each row is one page size: both modelled bounds, sizes inside them, and the
        // default page an absent `MaxResults` takes.
        let page_sizes = [
            Some(min_results),
            Some(2),
            Some(3),
            Some(max_results),
            Some(i64::try_from(published.len()).unwrap_or(max_results)),
            None,
        ];

        for page_size in page_sizes {
            let case = format!("{schema_type}/MaxResults={page_size:?}");
            let bound = page_size
                .and_then(|size| usize::try_from(size).ok())
                .unwrap_or(SCHEMA_VERSION_PAGE_LIMIT)
                .min(SCHEMA_VERSION_PAGE_LIMIT);
            let mut seen: Vec<Row> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let mut query = page_size.map_or_else(String::new, |size| {
                    format!("?MaxResults={size}")
                });
                if let Some(token) = &token {
                    query.push(if query.is_empty() { '?' } else { '&' });
                    query.push_str(&format!("NextToken={token}"));
                }
                let reply = list(&router, schema_type, &query).await;
                let page = listed(&case, &reply);
                assert!(
                    page.len() <= bound,
                    "case {case:?}: expected at most {bound} items per page, got {}",
                    page.len()
                );
                seen.extend(page);
                pages += 1;
                assert!(
                    pages <= published.len() + 1,
                    "case {case:?}: the token chain did not end after {pages} pages"
                );
                match reply.string("NextToken") {
                    None => break,
                    Some(next) => token = Some(next.to_string()),
                }
            }
            assert_eq!(
                seen, published,
                "case {case:?}: expected the chain to report the whole collection in order, got \
                 {seen:?}"
            );
        }
    }
}

/// RULE: a `NextToken` this service never issued is the modelled `ValidationException` (HTTP
/// 400) rather than an empty page.
#[tokio::test]
async fn an_unissued_next_token_is_refused() {
    let router = emulator();

    // Each row is one token shape the service cannot have issued: the wrong length, a
    // non-hex cursor, and a cursor past the last published row.
    let cases = ["abc", "zzzzzzzzzzzzzzzz", "00000000000000ff"];

    for token in cases {
        let case = format!("capability?NextToken={token}");
        let reply = list(&router, "capability", &format!("?NextToken={token}")).await;
        assert_refused(&case, &reply, 400, VALIDATION);
    }
}

/// RULE: the read serves exactly the row the collection publishes under the versioned id — the
/// same members the list reports for it, plus the schema document — and `$latest` resolves to
/// the highest version that id is published at.
#[tokio::test]
async fn a_read_serves_the_row_the_list_reports() {
    let router = emulator();

    for schema_type in TYPES {
        let published = whole_collection(&router, schema_type).await;

        for row in &published {
            // Each listed row is read back at the exact version it is published at, and
            // through `$latest`, which resolves to the highest version of its id.
            let case = format!("{schema_type}/{}", row.versioned_id());
            let reply = read(&router, schema_type, &row.versioned_id(), None).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected HTTP 200, got {} with body {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                Row::of(&reply.body),
                *row,
                "case {case:?}: expected the read to report the row the list reports, got {:?}",
                reply.body
            );
            let schema = reply.member("Schema").cloned().unwrap_or(Value::Null);
            assert_eq!(
                schema.get("id").and_then(Value::as_str),
                Some(row.versioned_id().as_str()),
                "case {case:?}: expected the schema document to name the versioned id, got \
                 {schema:?}"
            );
            assert_eq!(
                schema.get("version").and_then(Value::as_str),
                Some(row.semantic_version.as_str()),
                "case {case:?}: expected the schema document to carry the resolved version, got \
                 {schema:?}"
            );

            let latest_id = format!("{}@{LATEST_VERSION_SELECTOR}", row.schema_id);
            let case = format!("{schema_type}/{latest_id}");
            let reply = read(&router, schema_type, &latest_id, None).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected HTTP 200, got {} with body {:?}",
                reply.status, reply.body
            );
            let highest = highest_listed(&published, &row.schema_id);
            assert_eq!(
                reply.string("SemanticVersion"),
                Some(highest.as_str()),
                "case {case:?}: expected the highest listed version {highest:?}, got {:?}",
                reply.body
            );
            assert_ne!(
                reply.string("SemanticVersion"),
                Some(LATEST_VERSION_SELECTOR),
                "case {case:?}: expected the version it resolved to rather than the selector, \
                 got {:?}",
                reply.body
            );
        }
    }
}

/// RULE: a versioned id the collection publishes no row for is the modelled
/// `ResourceNotFoundException` (HTTP 404) stating that the requested schema is not available —
/// whether the version is one the catalog never published, or one published only under the
/// OTHER type.
#[tokio::test]
async fn a_version_the_collection_does_not_publish_is_not_found() {
    let router = emulator();

    let capabilities = whole_collection(&router, "capability").await;
    let definitions = whole_collection(&router, "definition").await;
    let listed_ids: BTreeSet<String> = capabilities.iter().map(Row::versioned_id).collect();
    let known = capabilities.first().expect("a published capability").clone();

    // Each row is one versioned id the capability collection publishes no row for: an
    // unpublished version of a published id, an unpublished patch of it, an id the catalog
    // publishes nowhere, and every id published only under the definition type.
    let mut cases = vec![
        format!("{}@99.0", known.schema_id),
        format!("{}@{}.1", known.schema_id, known.semantic_version),
        "none.NoSuchSchema@1.0".to_string(),
    ];
    cases.extend(
        definitions
            .iter()
            .map(Row::versioned_id)
            .filter(|id| !listed_ids.contains(id)),
    );

    for versioned_id in cases {
        let case = format!("capability/{versioned_id}");
        assert!(
            !listed_ids.contains(&versioned_id),
            "case {case:?}: this case must name a versioned id the list does not report"
        );
        let reply = read(&router, "capability", &versioned_id, None).await;
        assert_refused(&case, &reply, 404, NOT_FOUND);
        assert_eq!(
            reply.message(),
            SCHEMA_VERSION_NOT_AVAILABLE_MESSAGE,
            "case {case:?}: expected the refusal to read \
             {SCHEMA_VERSION_NOT_AVAILABLE_MESSAGE:?}, got {:?}",
            reply.body
        );
        assert!(
            reply.member("ResourceId").is_none() && reply.member("ResourceType").is_none(),
            "case {case:?}: expected a body carrying the reason alone, got {:?}",
            reply.body
        );
    }
}

/// RULE: `Format` names which FORM of the schema the caller wants, so a published row is
/// served for the format it is published in and for a request that names none, and a format it
/// is not published in resolves nothing.
#[tokio::test]
async fn a_read_serves_the_format_the_row_is_published_in() {
    let router = emulator();

    let published = whole_collection(&router, "capability").await;
    let row = published.first().expect("a published capability").clone();

    for format in FORMATS {
        let case = format!("capability/{}?Format={format}", row.versioned_id());
        let reply = read(&router, "capability", &row.versioned_id(), Some(format)).await;
        if format == "AWS" {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected HTTP 200 for the format the row is published in, got {} \
                 with body {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                Row::of(&reply.body),
                row,
                "case {case:?}: expected the published row, got {:?}",
                reply.body
            );
        } else {
            assert_refused(&case, &reply, 404, NOT_FOUND);
        }
    }
}
