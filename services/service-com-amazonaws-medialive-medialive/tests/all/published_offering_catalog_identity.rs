// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY and the PRICE of a reserved-resource offering, end to end over
//! the restJson1 wire: the `OfferingId` a configuration's offering is reported
//! under, and the `UsagePrice` it is reported at.
//!
//! The rule this suite asserts: an offering is an entry of the catalog the
//! SERVICE publishes per region, so the two members nothing in the model derives
//! — the opaque `OfferingId` ("Unique offering ID, e.g. '87654321'") and the
//! recurring `UsagePrice` ("Recurring usage charge for each reserved resource,
//! e.g. '157.0'") — are the published catalog's own data for that configuration
//! wherever the catalog discloses them, the same on every call, in every region
//! and in every process, and every reader of the catalog answers from the same
//! entry: a client that read an offering id off the service lists, describes and
//! purchases the same reserved configuration by it.
//!
//! The rows are TABLES over the configurations the catalog discloses an id and a
//! charge for, and over configurations it discloses neither for — which are
//! reported under the id their place in the catalog names — spanning the kinds of
//! reserved resource, the resolutions and both published lease terms, read
//! through `ListOfferings`, `DescribeOffering` and `PurchaseOffering`.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::reservation_purchase::{purchase, reservation};
use crate::wire::{call, call_in_region, error_code, medialive, DEFAULT_REGION};

/// The collection URI `ListOfferings` is bound to and the item URI
/// `DescribeOffering` is bound to (`smithy_query(query="operation",
/// operation="ListOfferings,DescribeOffering")`: GET /prod/offerings and GET
/// /prod/offerings/{OfferingId}).
const OFFERINGS: &str = "/prod/offerings";

/// A second region, so the suite reads the catalog through two regional
/// endpoints.
const OTHER_REGION: &str = "eu-central-1";

/// The configurations the recordings of this catalog disclose an `OfferingId`
/// and a `UsagePrice` for: the filters that pin the configuration (each a
/// member of `ReservationResourceSpecification`, which
/// `smithy_query(query="shape", shape="ReservationResourceSpecification")`
/// declares, plus the `Duration` of the lease), the id the catalog publishes
/// that configuration's offering under, and the charge it is published at.
///
/// Published data rather than a per-run value: an offering is not a resource a
/// caller creates, so its id and its charge are the same on every call and for
/// every account, which is what makes it safe to spell them out here. The rows
/// span two kinds of reserved resource, three resolutions and both published
/// lease terms.
const PUBLISHED_ROWS: [(&str, &str, &str, f64); 3] = [
    (
        "a single pipeline UHD AVC input at the lowest band, leased for a year",
        "resourceType=INPUT&codec=AVC&resolution=UHD&maximumBitrate=MAX_10_MBPS\
         &channelClass=SINGLE_PIPELINE&duration=12",
        "304736645",
        0.2071,
    ),
    (
        "a standard AVC FHD multiplex, leased for a year",
        "resourceType=MULTIPLEX&codec=AVC&resolution=FHD&channelClass=STANDARD&duration=12",
        "304741391",
        2.025,
    ),
    (
        "a standard AVC HD multiplex, leased for three years",
        "resourceType=MULTIPLEX&codec=AVC&resolution=HD&channelClass=STANDARD&duration=36",
        "304735075",
        1.1475,
    ),
];

/// Configurations no recording of the catalog discloses an id for — so each is
/// reported under the id its place in the catalog names, which is still the
/// same id on every call, in every region and in every process, and still
/// resolves through every reader.
///
/// The rows are the kinds of reserved resource the table above does not cover,
/// plus a configuration of a kind it does cover whose own values differ from the
/// published row's.
const DERIVED_ROWS: [(&str, &str); 4] = [
    (
        "a standard HD HEVC output at 60 fps and enhanced VQ",
        "resourceType=OUTPUT&codec=HEVC&resolution=HD&maximumBitrate=MAX_20_MBPS\
         &channelClass=STANDARD&maximumFramerate=MAX_60_FPS&videoQuality=ENHANCED&duration=12",
    ),
    (
        "a standard SD MPEG2 channel carrying advanced audio",
        "resourceType=CHANNEL&codec=MPEG2&resolution=SD&maximumBitrate=MAX_10_MBPS\
         &channelClass=STANDARD&specialFeature=ADVANCED_AUDIO&duration=36",
    ),
    (
        "a standard UHD AVC input at the lowest band",
        "resourceType=INPUT&codec=AVC&resolution=UHD&maximumBitrate=MAX_10_MBPS\
         &channelClass=STANDARD&duration=12",
    ),
    (
        "a single pipeline AVC HD multiplex",
        "resourceType=MULTIPLEX&codec=AVC&resolution=HD&channelClass=SINGLE_PIPELINE&duration=12",
    ),
];

/// The offerings `filters` admits, read through `ListOfferings` in `region`.
async fn offerings(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    filters: &str,
) -> Vec<Value> {
    let uri = format!("{OFFERINGS}?{filters}");
    let (status, body) = call_in_region(router, region, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GET {uri} to answer 200, got {status}: {body}"
    );
    body["offerings"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an offerings list, got {body}"))
}

/// The ONE offering `filters` admits — every row of this suite's tables pins a
/// single configuration and a single term.
async fn offering(router: &MultiServiceRouter, case: &str, region: &str, filters: &str) -> Value {
    let admitted = offerings(router, case, region, filters).await;
    assert_eq!(
        admitted.len(),
        1,
        "case {case:?}: expected the filters to pin one entry, got {}",
        admitted.len()
    );
    admitted[0].clone()
}

/// One offering read back through `DescribeOffering`, and the status that read
/// answered with.
async fn described(
    router: &MultiServiceRouter,
    region: &str,
    offering_id: &str,
) -> (u16, Value) {
    let uri = format!("{OFFERINGS}/{}", offering_id);
    call_in_region(router, region, "GET", &uri, None).await
}

/// The `offeringId` and `usagePrice` one reported offering carries.
fn identity(offering: &Value) -> (String, f64) {
    (
        offering["offeringId"].as_str().unwrap_or_default().to_string(),
        offering["usagePrice"].as_f64().unwrap_or_default(),
    )
}

/// Rule: a configuration the catalog publishes an id and a charge for is
/// reported under them — by every reader, in every region and in a second
/// process.
///
/// The rows are the configurations the recordings of this catalog disclose.
#[tokio::test]
async fn a_published_offering_is_reported_under_the_id_and_charge_the_catalog_publishes() {
    let here = medialive();
    let elsewhere = medialive();

    for (case, filters, published_id, published_price) in PUBLISHED_ROWS {
        let listed = offering(&here, case, DEFAULT_REGION, filters).await;
        assert_eq!(
            identity(&listed),
            (published_id.to_string(), published_price),
            "case {case:?}: expected the id and charge the catalog publishes, got {listed}"
        );
        assert_eq!(
            listed["arn"],
            json!(format!(
                "arn:aws:medialive:{DEFAULT_REGION}::offering:{published_id}"
            )),
            "case {case:?}: expected the ARN to name the published id, got {:?}",
            listed["arn"]
        );

        // The id the listing reported is the id the item reader answers to, and
        // it reports the same entry.
        let (status, read) = described(&here, DEFAULT_REGION, published_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeOffering {published_id} to answer 200, got {status}: \
             {read}"
        );
        for member in [
            "offeringId",
            "arn",
            "usagePrice",
            "fixedPrice",
            "currencyCode",
            "offeringDescription",
            "resourceSpecification",
            "duration",
            "durationUnits",
            "offeringType",
            "region",
        ] {
            assert_eq!(
                read.get(member),
                listed.get(member),
                "case {case:?}: expected DescribeOffering to report the listed {member}, got {:?} \
                 against {:?}",
                read.get(member),
                listed.get(member)
            );
        }

        // Reference data: the same id and charge in a second region and in a
        // second process, so nothing about them is minted per call or per start.
        for (where_read, router, region) in [
            ("another region", &here, OTHER_REGION),
            ("another emulator", &elsewhere, DEFAULT_REGION),
        ] {
            let read = offering(router, case, region, filters).await;
            assert_eq!(
                identity(&read),
                (published_id.to_string(), published_price),
                "case {case:?}: expected {where_read} to report the published id and charge, got \
                 {read}"
            );
        }

        // The id a client read off the service is the id a purchase takes, and
        // the reservation it mints is for that offering at that charge.
        let (status, answered) =
            purchase(&here, DEFAULT_REGION, published_id, json!({ "count": 1 })).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected PurchaseOffering {published_id} to answer 201, got {status}: \
             {answered}"
        );
        let bought = reservation(case, &answered);
        assert_eq!(
            bought["offeringId"],
            json!(published_id),
            "case {case:?}: expected the reservation to name the offering bought, got {:?}",
            bought["offeringId"]
        );
        assert_eq!(
            bought["usagePrice"].as_f64(),
            Some(published_price),
            "case {case:?}: expected the reservation to carry the published charge, got {:?}",
            bought["usagePrice"]
        );
    }
}

/// Rule: a configuration the catalog discloses no id for is reported under the
/// id its place in the catalog names — never under another configuration's
/// published id — and that id resolves through every reader just the same.
///
/// The rows are configurations the reports of this catalog do not quote.
#[tokio::test]
async fn an_undisclosed_configuration_is_reported_under_the_id_its_place_names() {
    let here = medialive();
    let elsewhere = medialive();
    let published: Vec<&str> = PUBLISHED_ROWS.iter().map(|(_, _, id, _)| *id).collect();

    for (case, filters) in DERIVED_ROWS {
        let listed = offering(&here, case, DEFAULT_REGION, filters).await;
        let (id, price) = identity(&listed);
        assert!(
            !published.contains(&id.as_str()),
            "case {case:?}: expected a configuration the catalog discloses no id for not to be \
             reported under another's published id, got {id:?}"
        );
        assert!(
            id.chars().all(|digit| digit.is_ascii_digit()) && !id.is_empty(),
            "case {case:?}: expected a numeric offering id, got {id:?}"
        );
        assert!(
            price > 0.0,
            "case {case:?}: expected a recurring charge for the reserved resource, got {price}"
        );
        // A charge is in the currency's own places, which is what lets a
        // published charge be reported at all.
        let places = (price * 10_000.0).round() / 10_000.0;
        assert_eq!(
            places, price,
            "case {case:?}: expected a charge in the places the catalog publishes, got {price}"
        );

        let (status, read) = described(&here, DEFAULT_REGION, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeOffering {id} to answer 200, got {status}: {read}"
        );
        assert_eq!(
            identity(&read),
            (id.clone(), price),
            "case {case:?}: expected the item reader to answer from the same entry, got {read}"
        );
        for (where_read, router, region) in [
            ("another region", &here, OTHER_REGION),
            ("another emulator", &elsewhere, DEFAULT_REGION),
        ] {
            let elsewhere_listed = offering(router, case, region, filters).await;
            assert_eq!(
                identity(&elsewhere_listed),
                (id.clone(), price),
                "case {case:?}: expected {where_read} to report the same id and charge, got \
                 {elsewhere_listed}"
            );
        }
    }
}

/// Rule: an offering id names ONE configuration, so a value that is not the id
/// an entry is reported under names no offering at all — including the id that
/// entry's place in the catalog would otherwise have named, which the catalog
/// never handed out for a configuration it publishes an id of its own for.
///
/// The rows are values that resemble an id of this catalog without being one.
#[tokio::test]
async fn a_value_the_catalog_does_not_hold_names_no_offering() {
    let router = medialive();

    // The value a published entry's own place in the catalog would have named.
    // It is read off the listing rather than written here: the catalog leases a
    // configuration for each published term in turn, so the entry right after
    // the published one is the same configuration under the next term, and its
    // positional id is one past the value the published entry's place names.
    let case = "the published input and the entry after it";
    let pair = offerings(
        &router,
        case,
        DEFAULT_REGION,
        "resourceType=INPUT&codec=AVC&resolution=UHD&maximumBitrate=MAX_10_MBPS\
         &channelClass=SINGLE_PIPELINE",
    )
    .await;
    let listed: Vec<String> = pair
        .iter()
        .map(|offering| offering["offeringId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        listed.first().map(String::as_str),
        Some(PUBLISHED_ROWS[0].2),
        "case {case:?}: expected the published entry to be the first of its configuration's \
         terms, got {listed:?}"
    );
    let after: u64 = listed
        .get(1)
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected an entry after it, got {listed:?}"));
    let shadowed = (after - 1).to_string();

    for (case, asked_for) in [
        ("a published id with a padding zero", "0304736645".to_string()),
        ("a published id one digit short", "30473664".to_string()),
        ("a published id one digit on", "3047366450".to_string()),
        ("an id the catalog does not hold", "999999999".to_string()),
        ("the positional id a published entry does not answer to", shadowed.clone()),
    ] {
        let (status, body) = described(&router, DEFAULT_REGION, &asked_for).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected a value the catalog does not hold to name no offering, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "NotFoundException",
            "case {case:?}: expected the modelled not-found error, got {body}"
        );
    }

    // And as a page token, which is the id a page resumes at: a value the
    // catalog never handed out continues no walk.
    for (case, asked_for) in [
        ("a published id with a padding zero", "0304736645".to_string()),
        ("an id the catalog does not hold", "999999999".to_string()),
        ("the positional id a published entry does not answer to", shadowed),
    ] {
        let uri = format!("{OFFERINGS}?nextToken={asked_for}");
        let (status, body) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a token the catalog never handed out to be refused, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "BadRequestException",
            "case {case:?}: expected the modelled bad-request error, got {body}"
        );
    }
}
