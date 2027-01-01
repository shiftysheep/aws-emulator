// SPDX-License-Identifier: CC0-1.0

//! What a listing of this API tells a caller about WHERE ITS NEXT PAGE RESUMES, across every
//! listing that pages on a cursor.
//!
//! The rule under test, for the listings paged by the `Marker`/`NextMarker` pair:
//! **a truncated page issues as `NextMarker` the id of the LAST record it served, and the page
//! fetched with that marker resumes STRICTLY AFTER that record — so a caller can reconcile the
//! cursor it is handed against the page it just read, and a cursor it builds from the last row
//! it was shown is not re-served. A marker names a RECORD of the listing's own order and not a
//! position its value merely sorts at, so a value the listing never issued identifies no page of
//! it and is refused `InvalidInput` (HTTP 400) with the fixed sentence for that class.**
//!
//! And for the listings paged by an opaque `NextToken`: **a token the listing never minted is
//! refused with the error CODE alone — the `InvalidInput` SHAPE's documentation sentence is not
//! a message the service sends, so the refusal carries no `Message` element at all.**
//!
//! The rows span what those rules generalise over rather than one operation: the four listings
//! that page on `Marker` (the account-wide hosted zones, the hosted zones of one reusable
//! delegation set, the health checks and the reusable delegation sets themselves), the id form
//! each of them is spelled in (a `/hostedzone/`-prefixed id, a `/delegationset/`-prefixed one, a
//! bare `UUID`), the three listings that page on a token, and HOW a cursor departs from the ones
//! a listing issues (a value no id resembles, an id-shaped value nothing holds, a value at the
//! member's own length maximum, values sorting below and above every id of the listing, and the
//! id of a record the request's own filter leaves out).
//!
//! Every test drives the service through the real router, using the SAME harness the other
//! listing suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collections::create_collection;
use crate::health_checks::create_health_check;
use crate::hosted_zone_records::{call, router, Reply};
use crate::reusable_delegation_sets::create_set;
use crate::vpc_associations::{bare_zone_id, create_zone};

/// The wire error code this service states every input-level refusal under.
const INVALID_INPUT: &str = "InvalidInput";

/// The whole sentence a marker a listing never issued is refused with: FIXED TEXT for the class,
/// naming neither the marker the request carried nor the listing it was sent to.
const UNISSUED_MARKER_MESSAGE: &str = "The specified marker is not valid.";

/// The published maximum of `PageMarker`, which every `Marker` member targets
/// (`smithy_query(query="shape",shape="PageMarker")`: `len 0..64`) — the longest marker the
/// request boundary admits, and so the longest one a LISTING ever judges.
const MARKER_MAX_LEN: usize = 64;

/// How many records each listing below is populated with: enough for a page of one to be
/// truncated twice, so the walk has a middle page as well as a first and a last.
const POPULATION: usize = 3;

/// One listing paged by `Marker`/`NextMarker`: where it is bound, the filter the request carries
/// with every page, and the element its records' ids arrive in.
struct MarkeredListing {
    case: &'static str,
    path: &'static str,
    /// The query the listing is scoped by, carried on every page (`delegationsetid=…`), or the
    /// empty string for an unscoped listing.
    scope: String,
    id_element: &'static str,
}

impl MarkeredListing {
    /// One page of this listing: the scope it is always read under, plus `extra`.
    async fn page(&self, router: &MultiServiceRouter, extra: &str) -> Reply {
        let query: Vec<&str> = [self.scope.as_str(), extra]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let uri = if query.is_empty() {
            self.path.to_string()
        } else {
            format!("{}?{}", self.path, query.join("&"))
        };
        call(router, "GET", &uri, "").await
    }

    /// The ids this listing reports, in the order it reports them, each reduced to the BARE id
    /// its markers are spelled in: a response hands a hosted zone and a delegation set back
    /// under its `/<collection>/<id>` path, and the cursor is the last segment of it.
    fn ids(&self, reply: &Reply) -> Vec<String> {
        reply
            .all(self.id_element)
            .iter()
            .map(|id| id.split('/').next_back().unwrap_or(id).to_string())
            .collect()
    }
}

/// The four listings of this API that page on `Marker`, each populated with [`POPULATION`]
/// records of its own, on one router.
async fn markered_listings(router: &MultiServiceRouter, run: &str) -> Vec<MarkeredListing> {
    // The zones of one reusable delegation set, which is also the listing a marker naming a
    // zone OUTSIDE that set is judged against.
    let set = create_set(router, &format!("{run}-cursor-set"), None).await;
    assert_eq!(
        set.status, 201,
        "creating the delegation set: expected 201, got {} with body {}",
        set.status, set.body
    );
    let set_id = set
        .first("DelegationSet/Id")
        .unwrap_or_else(|| panic!("the created set must carry an Id; body {}", set.body))
        .split('/')
        .next_back()
        .expect("an id has a last segment")
        .to_string();

    for index in 0..POPULATION {
        let in_set = create_zone(
            router,
            &format!("{run}-in-set-{index}.example.com"),
            &format!("{run}-in-set-{index}"),
            &format!("<DelegationSetId>{set_id}</DelegationSetId>"),
        )
        .await;
        assert_eq!(
            in_set.status, 201,
            "creating a zone in the delegation set: expected 201, got {} with body {}",
            in_set.status, in_set.body
        );
        // A zone OUTSIDE the set, so the account-wide listing holds more zones than the
        // scoped one and a marker of one listing is not a marker of the other.
        let outside = create_zone(
            router,
            &format!("{run}-outside-{index}.example.com"),
            &format!("{run}-outside-{index}"),
            "",
        )
        .await;
        assert_eq!(
            outside.status, 201,
            "creating a zone outside the delegation set: expected 201, got {} with body {}",
            outside.status, outside.body
        );
        let check = create_health_check(
            router,
            &format!("{run}-cursor-check-{index}"),
            "<Type>HTTP</Type><IPAddress>8.8.8.10</IPAddress><Port>80</Port>",
        )
        .await;
        assert_eq!(
            check.status, 201,
            "creating a health check: expected 201, got {} with body {}",
            check.status, check.body
        );
        let another_set = create_set(router, &format!("{run}-cursor-set-{index}"), None).await;
        assert_eq!(
            another_set.status, 201,
            "creating a reusable delegation set: expected 201, got {} with body {}",
            another_set.status, another_set.body
        );
    }

    vec![
        MarkeredListing {
            case: "the hosted zones of the account",
            path: "/2013-04-01/hostedzone",
            scope: String::new(),
            id_element: "HostedZone/Id",
        },
        MarkeredListing {
            case: "the hosted zones of one reusable delegation set",
            path: "/2013-04-01/hostedzone",
            scope: format!("delegationsetid={set_id}"),
            id_element: "HostedZone/Id",
        },
        MarkeredListing {
            case: "the health checks of the account",
            path: "/2013-04-01/healthcheck",
            scope: String::new(),
            id_element: "HealthCheck/Id",
        },
        MarkeredListing {
            case: "the reusable delegation sets of the account",
            path: "/2013-04-01/delegationset",
            scope: String::new(),
            id_element: "DelegationSet/Id",
        },
    ]
}

#[tokio::test]
async fn a_truncated_page_issues_the_id_of_the_record_it_last_served() {
    let router = router();
    let listings = markered_listings(&router, "issued").await;

    for listing in &listings {
        let whole = listing.page(&router, "").await;
        assert_eq!(
            whole.status, 200,
            "case {:?}: expected 200, got {} with body {}",
            listing.case, whole.status, whole.body
        );
        let all = listing.ids(&whole);
        assert!(
            all.len() >= POPULATION,
            "case {:?}: the suite needs several records to page over, got {all:?}",
            listing.case
        );

        // One record per page: every page but the last is truncated, so every marker the
        // listing issues is read — and each one must name the record on the page that issued
        // it, not a record the caller has not been shown.
        let mut walked: Vec<String> = Vec::new();
        let mut marker: Option<String> = None;
        let mut pages = 0;
        loop {
            let extra = match &marker {
                Some(resume) => format!("maxitems=1&marker={resume}"),
                None => "maxitems=1".to_string(),
            };
            let page = listing.page(&router, &extra).await;
            assert_eq!(
                page.status, 200,
                "case {:?} ({extra}): expected 200, got {} with body {}",
                listing.case, page.status, page.body
            );
            let served = listing.ids(&page);
            walked.extend(served.clone());
            pages += 1;
            assert!(
                pages <= all.len() + 2,
                "case {:?}: paging did not terminate",
                listing.case
            );
            let truncated = page.first("IsTruncated") == Some("true");
            let issued = page.first("NextMarker").map(str::to_string);
            assert_eq!(
                issued.is_some(),
                truncated,
                "case {:?} ({extra}): a marker is issued exactly when the listing is \
                 truncated; body {}",
                listing.case,
                page.body
            );
            let Some(issued) = issued else {
                break;
            };
            assert_eq!(
                Some(issued.as_str()),
                served.last().map(String::as_str),
                "case {:?} ({extra}): the marker must name the LAST record this page served, \
                 got {served:?}; body {}",
                listing.case,
                page.body
            );
            marker = Some(issued);
        }
        assert_eq!(
            walked, all,
            "case {:?}: paging must cover the listing exactly once, in order",
            listing.case
        );

        // The resume is EXCLUSIVE at every position, read directly rather than through the
        // walk: the page fetched with a record's own id holds the record AFTER it.
        for (index, id) in all.iter().enumerate() {
            let page = listing.page(&router, &format!("maxitems=1&marker={id}")).await;
            let served = listing.ids(&page);
            assert_eq!(
                served,
                all.get(index + 1).cloned().into_iter().collect::<Vec<String>>(),
                "case {:?} (marker={id}): the page must hold the record AFTER the marker; \
                 body {}",
                listing.case,
                page.body
            );
        }
    }
}

#[tokio::test]
async fn a_marker_a_listing_never_issued_is_refused() {
    let router = router();
    let listings = markered_listings(&router, "unissued").await;
    // The id of a zone the delegation-set-scoped listing leaves out: a marker of ANOTHER
    // listing of the same resource, which this one holds no record under.
    let outside = create_zone(
        &router,
        "unissued-other-listing.example.com",
        "unissued-other-listing",
        "",
    )
    .await;
    let outside = bare_zone_id(&outside);

    for listing in &listings {
        let before = listing.ids(&listing.page(&router, "").await);
        assert!(
            !before.is_empty(),
            "case {:?}: the suite needs records for an unissued marker to be judged against",
            listing.case
        );
        // The rows differ in HOW the marker departs from the ones this listing issues, and in
        // where its value would sort among them: below every id of the listing, above every
        // one, and at a value no id resembles.
        let mut markers = vec![
            ("a marker no id of this listing resembles", "not-a-marker".to_string()),
            (
                "an id-shaped value nothing in the account holds",
                "11111111-2222-3333-4444-555555555555".to_string(),
            ),
            (
                "a marker at the member's own length maximum",
                "m".repeat(MARKER_MAX_LEN),
            ),
            (
                "a value below every id of this listing",
                "0000000000000000".to_string(),
            ),
            (
                "a value above every id of this listing",
                "zzzzzzzzzzzzzzzz".to_string(),
            ),
        ];
        if !listing.scope.is_empty() {
            markers.push((
                "the id of a record this listing's own filter leaves out",
                outside.clone(),
            ));
        }
        for (case, marker) in markers {
            let refused = listing.page(&router, &format!("marker={marker}")).await;
            assert_eq!(
                refused.status, 400,
                "case {:?} ({case}): expected 400, got {} with body {}",
                listing.case, refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                INVALID_INPUT,
                "case {:?} ({case}): expected {INVALID_INPUT}, got {:?}; body {}",
                listing.case,
                refused.error_code(),
                refused.body
            );
            assert_eq!(
                refused.first("Error/Message"),
                Some(UNISSUED_MARKER_MESSAGE),
                "case {:?} ({case}): expected the fixed sentence for the class, got {:?}; body {}",
                listing.case,
                refused.first("Error/Message"),
                refused.body
            );
        }
        // A marker this listing DID issue still serves its page, so the refusal is about the
        // cursor and not about carrying one at all — and the refused reads changed nothing:
        // the listing still reports exactly what it did.
        let first = listing.page(&router, "maxitems=1").await;
        let issued = first
            .first("NextMarker")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: a truncated page must issue a marker; body {}",
                    listing.case, first.body
                )
            })
            .to_string();
        let resumed = listing.page(&router, &format!("marker={issued}")).await;
        assert_eq!(
            resumed.status, 200,
            "case {:?}: a marker this listing issued must still be served, got {} with body {}",
            listing.case, resumed.status, resumed.body
        );
        let after = listing.ids(&listing.page(&router, "").await);
        assert_eq!(
            after, before,
            "case {:?}: reading a page must leave the listing untouched",
            listing.case
        );
    }
}

#[tokio::test]
async fn a_pagination_token_a_listing_never_minted_is_refused_with_the_code_alone() {
    // The token-paged listings of this API, and a token none of them minted. The rows differ
    // along the listing and along HOW the token departs from the ones it mints (a value no
    // token resembles, one carrying a character no token does, and one of the right shape for
    // another listing's cursor).
    let router = router();
    let created = create_collection(&router, "token-refusals", "token-refusals").await;
    assert_eq!(
        created.status, 201,
        "creating the CIDR collection: expected 201, got {} with body {}",
        created.status, created.body
    );
    let collection = created
        .first("Collection/Id")
        .unwrap_or_else(|| {
            panic!(
                "the created collection must carry an Id; body {}",
                created.body
            )
        })
        .to_string();

    // Each listing reads its own cursor, so each one gets the tokens IT never mints: the
    // collections resume at a collection id, the locations at a location name, and the blocks
    // at a location and a block joined by a separator.
    let rows: [(&str, String, &str); 7] = [
        (
            "the CIDR collections of the account",
            "/2013-04-01/cidrcollection?nexttoken=not-a-token".to_string(),
            "a token no collection id resembles",
        ),
        (
            "the CIDR collections of the account",
            "/2013-04-01/cidrcollection?nexttoken=%2F11111111-2222-3333-4444-555555555555"
                .to_string(),
            "a token carrying a character no id does",
        ),
        (
            "the CIDR collections of the account",
            "/2013-04-01/cidrcollection?nexttoken=11111111-2222-3333-4444-555555555555"
                .to_string(),
            "an id-shaped token the account holds no collection under",
        ),
        (
            "the locations of one CIDR collection",
            format!("/2013-04-01/cidrcollection/{collection}?nexttoken=%2Fnot-a-location"),
            "a token carrying a character no location name does",
        ),
        (
            "the locations of one CIDR collection",
            format!("/2013-04-01/cidrcollection/{collection}?nexttoken=a%20b"),
            "a token carrying a space, which no location name does",
        ),
        (
            "the CIDR blocks of one collection",
            format!("/2013-04-01/cidrcollection/{collection}/cidrblocks?nexttoken=not-a-token"),
            "a token carrying neither half of a block cursor",
        ),
        (
            "the CIDR blocks of one collection",
            format!("/2013-04-01/cidrcollection/{collection}/cidrblocks?nexttoken=%7C10.0.0.0%2F8"),
            "a token whose location half is empty",
        ),
    ];
    for (case, uri, token_case) in &rows {
        let refused = call(&router, "GET", uri, "").await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} ({token_case}): expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            INVALID_INPUT,
            "case {case:?} ({token_case}): expected {INVALID_INPUT}, got {:?}; body {}",
            refused.error_code(),
            refused.body
        );
        // The error CODE is the whole of what the service says about a token that
        // identifies no page: no `Message` element at all.
        assert_eq!(
            refused.first("Error/Message"),
            None,
            "case {case:?} ({token_case}): the refusal must carry no Message; body {}",
            refused.body
        );
    }
}
