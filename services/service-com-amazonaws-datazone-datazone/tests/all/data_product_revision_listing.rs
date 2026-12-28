// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListDataProductRevisions`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response body as evidence, so a handler that answered
//! from a hardcoded value instead of from the store would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. The listing reports EVERY revision the store holds for the addressed data product,
//!    newest first, each carrying the product's own identity (`id`, `domainId`), that
//!    revision's number and the principal and instant that recorded it — the same
//!    `createdBy` and `createdAt` `GetDataProduct` reads back at that revision.
//! 2. A page holds at most `maxResults` revisions, and following the `nextToken` a page
//!    ends with walks the whole history exactly once, in that one order.
//! 3. Reporting changes nothing: the same call answered twice answers the same thing, and
//!    the product is still at the revision it was at.
//! 4. The prerequisites are refused with the operation's own modelled errors: an
//!    identifier no domain of this store serves with `AccessDeniedException`, a data
//!    product the domain does not hold with `ResourceNotFoundException`, and a
//!    `nextToken` this service never issued or a `maxResults` outside the modelled range
//!    with `ValidationException`.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::sync::Arc;

use service_com_amazonaws_datazone_datazone::state::{
    service_state, DataProductRevisionRecord, DATA_PRODUCT_STATUS_CREATED,
};

/// The `ResourceNotFoundException` message DataZone answers for a data product it cannot
/// find (`crate::state::ResourceKind::DataProduct`).
const DATA_PRODUCT_NOT_FOUND: &str = "Requested dataProduct cannot be found in domain";

/// The instant the fixture's seeded revisions are recorded at, in epoch milliseconds, and
/// how far apart it spaces them. A fixed, deterministic value: nothing here asserts on the
/// wall clock, only that the instant a revision was recorded at is reported back.
const SEEDED_AT_MS: i64 = 1_767_225_600_000;
const SEEDED_SPACING_MS: i64 = 1_000;

/// The DataZone user the fixture attributes a seeded revision to — a user profile id that
/// is NOT the one this emulator authenticates the caller as, so a listing that reported the
/// calling principal instead of the principal the revision records would fail here.
const SEEDED_USER: &str = "a1b2c3d4-0000-4000-8000-00000000000f";

/// Record one further revision of the stored data product `product` of `domain`, numbered
/// `number`, as though a call had recorded it at a known instant and under a known user.
///
/// A FIXTURE seam, the way [`crate::harness::park_domain_unavailable`] is one: this emulator
/// attributes every revision a wire call records to the one user it authenticates the caller
/// as, so no sequence of wire calls leaves a history whose revisions were recorded by another
/// principal — which is what a listing reporting the CALLER instead of the recorded creator
/// would otherwise pass. The wire call itself is exercised in
/// [`crate::data_product_revisions`]. Nothing is asserted from the store — every case still
/// makes its assertion on the HTTP answer alone.
fn record_revision(
    engine: &Arc<engine::InMemoryEngine>,
    domain: &str,
    product: &str,
    number: u32,
) {
    let state = service_state(&**engine).expect("the DataZone store is reachable");
    let mut store = state.lock();
    let stored = store
        .domains
        .get_mut(domain)
        .and_then(|domain| domain.data_products.get_mut(product))
        .expect("the fixture's data product is stored");
    let first = stored
        .first_revision()
        .expect("a created data product is its own first revision")
        .clone();
    stored.revisions.insert(
        number,
        DataProductRevisionRecord {
            revision: number,
            name: format!("{} r{number}", first.name),
            created_by: SEEDED_USER.to_string(),
            created_at_ms: SEEDED_AT_MS + i64::from(number) * SEEDED_SPACING_MS,
            status: DATA_PRODUCT_STATUS_CREATED.to_string(),
            client_token: None,
            ..first
        },
    );
}

/// A stored data product with `extra` revisions recorded on top of the one
/// `CreateDataProduct` records, so it has `extra + 1` revisions in all. Answers its id.
async fn product_with_revisions(
    dz: &Emulator,
    engine: &Arc<engine::InMemoryEngine>,
    domain: &str,
    project: &str,
    name: &str,
    extra: u32,
) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/data-products"),
            Some(json!({ "name": name, "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the data product {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");
    for number in 2..=extra + 1 {
        record_revision(engine, domain, &id, number);
    }
    id
}

/// Where the revisions of one data product live:
/// `GET /v2/domains/{domainIdentifier}/data-products/{identifier}/revisions`
/// (smithy_query operation="ListDataProductRevisions").
fn revisions_uri(domain: &str, product: &str) -> String {
    format!("/v2/domains/{domain}/data-products/{product}/revisions")
}

/// Every revision the answer reported, in the order it reported them: the `revision`, `id`,
/// `domainId` and `createdBy` as strings plus the raw `createdAt`.
fn reported(answer: &Answer) -> Vec<(String, String, String, String, Option<Value>)> {
    let member = |item: &Value, name: &str| {
        item.get(name)
            .and_then(Value::as_str)
            .unwrap_or("<absent>")
            .to_string()
    };
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            (
                member(item, "revision"),
                member(item, "id"),
                member(item, "domainId"),
                member(item, "createdBy"),
                item.get("createdAt").cloned(),
            )
        })
        .collect()
}

/// Just the revision numbers the answer reported, in order.
fn numbers(answer: &Answer) -> Vec<String> {
    reported(answer)
        .into_iter()
        .map(|(revision, ..)| revision)
        .collect()
}

#[tokio::test]
async fn the_listing_reports_every_recorded_revision_newest_first() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("product-revision-listing-domain").await;
    let project = dz.project(&domain, "product revision owner").await;

    // The rows differ along what the rule generalises over: HOW MANY revisions the product
    // has, from the single revision a create records up to a history several revisions
    // deep.
    for extra in [0u32, 1, 2, 7] {
        let label = format!("a data product with {} revision(s)", extra + 1);
        let id = product_with_revisions(
            &dz,
            &engine,
            &domain,
            &project,
            &format!("product-{extra}"),
            extra,
        )
        .await;
        let answer = dz.call("GET", &revisions_uri(&domain, &id), None).await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        // Newest first, every recorded number exactly once, and nothing invented.
        let expected: Vec<String> = (1..=extra + 1).rev().map(|n| n.to_string()).collect();
        assert_eq!(
            numbers(&answer),
            expected,
            "case {label:?}: expected the revisions {expected:?} newest first, got {:?}",
            answer.body
        );
        // The whole history fits one page, so there is nothing to resume from.
        assert_eq!(
            answer.body.get("nextToken"),
            None,
            "case {label:?}: the whole history fits one page, so no token is offered, got {:?}",
            answer.body.get("nextToken")
        );
        // Each reported revision carries the product's identity and the creation the store
        // recorded for THAT revision, as the product's own reader reads it back.
        for (revision, reported_id, reported_domain, created_by, created_at) in reported(&answer) {
            assert_eq!(
                (reported_id.as_str(), reported_domain.as_str()),
                (id.as_str(), domain.as_str()),
                "case {label:?} revision {revision}: expected the product's own identity, got \
                 {:?}",
                answer.body
            );
            let read = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{domain}/data-products/{id}?revision={revision}"),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {label:?} revision {revision}: the listed revision must be readable, got \
                 {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                (created_by.as_str(), created_at.as_ref()),
                (read.s("createdBy").as_str(), read.body.get("createdAt")),
                "case {label:?} revision {revision}: the listed creator and instant must be the \
                 ones the product reads back, got {:?}",
                read.body
            );
        }
    }
}

#[tokio::test]
async fn following_the_token_walks_the_whole_history_once_per_page_size() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("product-revision-paging-domain").await;
    let project = dz.project(&domain, "product revision owner").await;
    // Eight revisions: more than the small page sizes below, fewer than the modelled
    // `maxResults` ceiling of 50, so one unpaged call still reports them all.
    const EXTRA: u32 = 7;
    let id = product_with_revisions(&dz, &engine, &domain, &project, "paged product", EXTRA).await;
    let whole: Vec<String> = (1..=EXTRA + 1).rev().map(|n| n.to_string()).collect();

    // Each row is a page size: inside the history, exactly its length, past it, and each
    // published bound of the modelled 1..50 range.
    for page_size in [1usize, 2, 3, 5, 8, 9, 50] {
        let mut token: Option<String> = None;
        let mut seen: Vec<String> = Vec::new();
        let mut pages = 0;
        loop {
            pages += 1;
            assert!(
                pages <= whole.len() + 1,
                "case maxResults={page_size}: paging did not terminate after {pages} pages, saw \
                 {seen:?}"
            );
            let query = match &token {
                Some(t) => format!("?maxResults={page_size}&nextToken={t}"),
                None => format!("?maxResults={page_size}"),
            };
            let answer = dz
                .call("GET", &format!("{}{query}", revisions_uri(&domain, &id)), None)
                .await;
            assert_eq!(
                answer.status, 200,
                "case maxResults={page_size} page {pages}: expected 200, got {} {:?}",
                answer.status, answer.body
            );
            let page = numbers(&answer);
            assert!(
                page.len() <= page_size,
                "case maxResults={page_size} page {pages}: a page must not exceed maxResults, \
                 got {page:?}"
            );
            seen.extend(page);
            token = answer
                .body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, whole,
            "case maxResults={page_size}: paging must report the whole history once, newest \
             first, got {seen:?}"
        );
    }

    // A request naming no maxResults gets the whole history, which is smaller than the
    // modelled ceiling.
    let unpaged = dz.call("GET", &revisions_uri(&domain, &id), None).await;
    assert_eq!(
        numbers(&unpaged),
        whole,
        "case \"no maxResults\": expected the whole history, got {:?}",
        unpaged.body
    );
}

#[tokio::test]
async fn listing_the_revisions_changes_nothing_a_later_caller_sees() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("product-revision-read-only-domain").await;
    let project = dz.project(&domain, "product revision owner").await;
    let id = product_with_revisions(&dz, &engine, &domain, &project, "stable product", 2).await;
    let uri = revisions_uri(&domain, &id);

    let first = dz.call("GET", &uri, None).await;
    let second = dz.call("GET", &uri, None).await;
    assert_eq!(
        reported(&first),
        reported(&second),
        "case \"two reads in a row\": a reporting call must answer the same thing twice, got {:?} \
         then {:?}",
        first.body,
        second.body
    );
    // And the product is still at the revision it was at: no read moved it on.
    let read = dz
        .call("GET", &format!("/v2/domains/{domain}/data-products/{id}"), None)
        .await;
    assert_eq!(
        read.s("revision"),
        "3",
        "case \"the product after two listings\": expected revision 3, got {:?}",
        read.body
    );
}

#[tokio::test]
async fn the_preconditions_the_listing_needs_are_refused_with_the_modelled_errors() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz
        .available_domain("product-revision-refusal-domain")
        .await;
    let project = dz.project(&domain, "product revision owner").await;
    let id = product_with_revisions(&dz, &engine, &domain, &project, "refusal product", 1).await;

    // Each row: the request, and the refusal it earns.
    let rows = vec![
        (
            // A permission is held ON a domain, so the caller holds none on an identifier
            // the store serves no domain for: authorization decides the listing before any
            // lookup.
            "a domain nothing created",
            revisions_uri("dzd_0000000000", &id),
            403,
            "AccessDeniedException",
        ),
        (
            "a data product the domain does not hold",
            revisions_uri(&domain, "nosuchdataproduct"),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a nextToken this service never issued",
            format!("{}?nextToken=notatoken", revisions_uri(&domain, &id)),
            400,
            "ValidationException",
        ),
        // One past each published bound of the modelled `maxResults` range (1..50).
        (
            "maxResults below the modelled range",
            format!("{}?maxResults=0", revisions_uri(&domain, &id)),
            400,
            "ValidationException",
        ),
        (
            "maxResults above the modelled range",
            format!("{}?maxResults=51", revisions_uri(&domain, &id)),
            400,
            "ValidationException",
        ),
    ];
    for (label, uri, status, code) in rows {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, code),
            "case {label:?}: expected {status} {code}, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // A product this domain does not hold is reported with the service's own fixed
    // sentence for that kind, which names the kind and never the identifier asked for.
    let missed = dz
        .call("GET", &revisions_uri(&domain, "nosuchdataproduct"), None)
        .await;
    assert_eq!(
        missed.s("message"),
        DATA_PRODUCT_NOT_FOUND,
        "case \"a data product the domain does not hold\": expected the service's own sentence, \
         got {:?}",
        missed.body
    );

    // The refusals left the history exactly as it was.
    let listed = dz.call("GET", &revisions_uri(&domain, &id), None).await;
    assert_eq!(
        numbers(&listed),
        vec!["2".to_string(), "1".to_string()],
        "the refused calls must not have changed the stored history, got {:?}",
        listed.body
    );
}
