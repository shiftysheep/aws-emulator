// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListAvailableMeteredProducts`.
//!
//! The rules under test:
//!
//! * the listing reports the products this service publishes for metering — every
//!   published row exactly once, each carrying the four members
//!   `MeteredProductSummary` declares, inside the constraints the model states for them;
//! * an application a vendor publishes beside another one of its applications is its own
//!   family, with its own licence port and its own release line, so two of them that share a
//!   vendor and number their releases alike are still two families on two ports;
//! * paging hands back every row exactly once in at most `maxResults` per page, in one
//!   stable order, and stops handing back a token at the end; a token that names no row is
//!   a 400 `ValidationException`, and a `maxResults` outside the modelled range is refused
//!   by the boundary validator;
//! * the catalog is the service's own: it is the same for every caller and no call changes
//!   it, so reading it twice — and reading it after a caller has created resources of its
//!   own — answers identically.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::Value;

use crate::farm_queue_job::{error_code, string_at, Emulator};

/// Collection path of the available metered products, from
/// `smithy_query(query="operation", operation="ListAvailableMeteredProducts")`:
/// `GET /2023-10-12/metered-products`.
const PRODUCTS_PATH: &str = "/2023-10-12/metered-products";

/// Modelled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from
/// `smithy_query(query="operation", operation="ListAvailableMeteredProducts")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// Modelled `@range` bounds of `PortNumber`, the target of `MeteredProductSummary$port`,
/// and the `@length` bounds of `BoundedString`, the target of its `family` and `vendor`,
/// from `smithy_query(query="shape", shape="MeteredProductSummary")`.
const MIN_PORT: i64 = 1024;
const MAX_PORT: i64 = 65535;
const MAX_BOUNDED_STRING: usize = 64;

/// The prefix every published `family` carries: a family is the application name under it,
/// not the bare application name.
const FAMILY_PREFIX: &str = "product-";

/// One group of applications one vendor publishes beside each other: each of them as
/// (application, vendor, licence port), and a release every one of them offers.
type SideBySide = (
    &'static [(&'static str, &'static str, i64)],
    &'static [&'static str],
);

/// Every row this service publishes for metering, in the order it publishes them: the
/// product id, the family it reports, the vendor that publishes the application, and the
/// licence-server port its licence client dials. Stated here BY VALUE rather than read out
/// of the crate's own catalog, so this suite disagrees with a wrong row instead of
/// repeating it, and spans what the catalog generalises over: five vendors, a release
/// numbered by its vendor as a plain number, as a `<major>.<minor>` number and as a year,
/// families offered for one release and for several, eleven ports, and a publication order
/// that is not the alphabetical order of the product ids.
///
/// Source: the applications, releases and licence-server ports AWS Deadline Cloud publishes
/// for usage-based licensing (the catalog `crate::state::AVAILABLE_METERED_PRODUCT_FAMILIES`
/// cites), which the model does not state — `MeteredProductSummary` fixes only each row's
/// four members and their constraints
/// (`smithy_query(query="shape", shape="MeteredProductSummary")`).
const PUBLISHED: &[(&str, &str, &str, i64)] = &[
    ("nuke-13", "product-nuke", "foundry", 6101),
    ("nuke-14", "product-nuke", "foundry", 6101),
    ("nuke-15", "product-nuke", "foundry", 6101),
    ("nuke-16", "product-nuke", "foundry", 6101),
    ("nuke-17", "product-nuke", "foundry", 6101),
    ("maya-2023", "product-maya", "autodesk", 2702),
    ("maya-2024", "product-maya", "autodesk", 2702),
    ("maya-2025", "product-maya", "autodesk", 2702),
    ("maya-2026", "product-maya", "autodesk", 2702),
    ("maya-2027", "product-maya", "autodesk", 2702),
    ("arnold-7.1", "product-arnold", "autodesk", 2701),
    ("arnold-7.2", "product-arnold", "autodesk", 2701),
    ("arnold-7.3", "product-arnold", "autodesk", 2701),
    ("arnold-7.4", "product-arnold", "autodesk", 2701),
    ("houdini-19.5", "product-houdini", "sidefx", 1715),
    ("houdini-20.0", "product-houdini", "sidefx", 1715),
    ("houdini-20.5", "product-houdini", "sidefx", 1715),
    ("houdini-21.0", "product-houdini", "sidefx", 1715),
    ("houdini-22.0", "product-houdini", "sidefx", 1715),
    ("karma-19.5", "product-karma", "sidefx", 1716),
    ("karma-20.0", "product-karma", "sidefx", 1716),
    ("karma-20.5", "product-karma", "sidefx", 1716),
    ("karma-21.0", "product-karma", "sidefx", 1716),
    ("karma-22.0", "product-karma", "sidefx", 1716),
    ("mantra-19.5", "product-mantra", "sidefx", 1717),
    ("mantra-20.0", "product-mantra", "sidefx", 1717),
    ("mantra-20.5", "product-mantra", "sidefx", 1717),
    ("mantra-21.0", "product-mantra", "sidefx", 1717),
    ("mantra-22.0", "product-mantra", "sidefx", 1717),
    ("3dsmax-2025", "product-3dsmax", "autodesk", 2704),
    ("3dsmax-2026", "product-3dsmax", "autodesk", 2704),
    ("redshift-2025", "product-redshift", "maxon", 7054),
    ("redshift-2026", "product-redshift", "maxon", 7054),
    ("redshift-2027", "product-redshift", "maxon", 7054),
    ("cinema4d-2025", "product-cinema4d", "maxon", 7057),
    ("cinema4d-2026", "product-cinema4d", "maxon", 7057),
    ("cinema4d-2027", "product-cinema4d", "maxon", 7057),
    ("redgiant-2025", "product-redgiant", "maxon", 7055),
    ("vray-7", "product-vray", "chaos", 30304),
];

/// The `meteredProducts` array of a successful answer.
fn products_of(case: &str, body: &Value) -> Vec<Value> {
    body["meteredProducts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a meteredProducts list in {body}"))
        .clone()
}

/// Does `product_id` satisfy the modelled `MeteredProductId` pattern
/// `^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$`?
fn is_product_id(product_id: &str) -> bool {
    let Some((family, release)) = product_id.split_once('-') else {
        return false;
    };
    (1..=32).contains(&family.len())
        && family.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && (1..=32).contains(&release.len())
        && release
            .chars()
            .all(|c| c == '.' || c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Walk every page of the listing at `max_results` and return the product ids in the order
/// they were handed back.
async fn page_all(emulator: &Emulator, case: &str, max_results: i64) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
            None => format!("?maxResults={max_results}"),
        };
        let (status, body) = emulator.get(&format!("{PRODUCTS_PATH}{query}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListAvailableMeteredProducts to answer 200, got {status} with {body}"
        );
        let page = products_of(case, &body);
        assert!(
            page.len() as i64 <= max_results,
            "case {case:?}: expected at most {max_results} products on a page, got {}",
            page.len()
        );
        for item in &page {
            seen.push(string_at(item, "productId"));
        }
        pages += 1;
        assert!(
            pages <= seen.len() + 2,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn the_listing_reports_every_published_product_with_its_published_members() {
    let emulator = Emulator::new();

    let (status, body) = emulator.get(PRODUCTS_PATH).await;
    assert_eq!(
        status, 200,
        "expected ListAvailableMeteredProducts to answer 200, got {status} with {body}"
    );
    let items = products_of("the published catalog", &body);
    assert!(
        !items.is_empty(),
        "expected the service to publish at least one metered product, got {body}"
    );

    // The rule: the listing reports the catalog this service publishes — every row of it,
    // exactly once and in published order, and no row it does not publish.
    let reported: Vec<(String, String, String, i64)> = items
        .iter()
        .map(|item| {
            (
                string_at(item, "productId"),
                string_at(item, "family"),
                string_at(item, "vendor"),
                item.get("port").and_then(Value::as_i64).unwrap_or_default(),
            )
        })
        .collect();
    let want: Vec<(String, String, String, i64)> = PUBLISHED
        .iter()
        .map(|(product_id, family, vendor, port)| {
            (
                (*product_id).to_string(),
                (*family).to_string(),
                (*vendor).to_string(),
                *port,
            )
        })
        .collect();
    assert_eq!(
        reported, want,
        "expected every published product with its published family, vendor and port, got {reported:?}"
    );

    // Every row carries the four members `MeteredProductSummary` declares, inside the
    // constraints the model states for them.
    for item in &items {
        let case = string_at(item, "productId");
        assert!(
            is_product_id(&case),
            "case {case:?}: expected a productId matching ^[0-9a-z]{{1,32}}-[.0-9a-z]{{1,32}}$, got {item}"
        );
        let family = string_at(item, "family");
        let vendor = string_at(item, "vendor");
        for (member, value) in [("family", &family), ("vendor", &vendor)] {
            assert!(
                (1..=MAX_BOUNDED_STRING).contains(&value.len()),
                "case {case:?}: expected {member} within 1..{MAX_BOUNDED_STRING} characters, got {value:?}"
            );
        }
        // The family is the application the id names, under the published prefix.
        let application = family.strip_prefix(FAMILY_PREFIX).unwrap_or_else(|| {
            panic!("case {case:?}: expected a family under the published prefix, got {family:?}")
        });
        assert!(
            case.starts_with(&format!("{application}-")),
            "case {case:?}: expected the id to name its application {application:?}, got {item}"
        );
        let port = item.get("port").and_then(Value::as_i64);
        assert!(
            port.is_some_and(|port| (MIN_PORT..=MAX_PORT).contains(&port)),
            "case {case:?}: expected a port within {MIN_PORT}..{MAX_PORT}, got {item}"
        );
    }

    assert!(
        body.get("nextToken").is_none(),
        "expected no nextToken once the catalog is exhausted, got {body}"
    );
}

#[tokio::test]
async fn every_release_of_an_application_is_listed_under_its_family_and_its_one_port() {
    let emulator = Emulator::new();

    let (status, body) = emulator.get(PRODUCTS_PATH).await;
    assert_eq!(
        status, 200,
        "expected ListAvailableMeteredProducts to answer 200, got {status} with {body}"
    );
    let items = products_of("the published catalog", &body);

    // The rule: a row is one RELEASE of one application, and the family it groups by and the
    // port it configures are the application's — so every release of one application is
    // listed under one family name, one vendor and one port, whichever release it is.
    let mut families: Vec<(String, String, i64)> = Vec::new();
    for item in &items {
        let case = string_at(item, "productId");
        let family = string_at(item, "family");
        let vendor = string_at(item, "vendor");
        let port = item.get("port").and_then(Value::as_i64).unwrap_or_default();
        match families.iter().find(|(known, _, _)| *known == family) {
            Some((_, known_vendor, known_port)) => assert_eq!(
                (vendor.as_str(), port),
                (known_vendor.as_str(), *known_port),
                "case {case:?}: expected every release of {family:?} to report one vendor and \
                 one licence port, got {:?}",
                (vendor.as_str(), port)
            ),
            None => families.push((family, vendor, port)),
        }
    }
    assert!(
        families.len() > 1,
        "expected the catalog to publish more than one family, got {families:?}"
    );

    // The rule: a release is published as its vendor numbers it, so an application numbered
    // `<major>.<minor>` is listed per minor release and its major line alone is no product.
    // The rows are a dotted release line, a yearly one, and the major line of each.
    let listed: Vec<String> = items
        .iter()
        .map(|item| string_at(item, "productId"))
        .collect();
    let expected: &[(&str, bool)] = &[
        ("arnold-7.1", true),
        ("arnold-7.4", true),
        ("arnold-7", false),
        ("houdini-20.0", true),
        ("houdini-22.0", true),
        ("houdini-20", false),
        ("karma-20.0", true),
        ("karma-22.0", true),
        ("karma-20", false),
        ("mantra-19.5", true),
        ("mantra-21.0", true),
        ("mantra-21", false),
        ("maya-2027", true),
        ("maya-20", false),
        // The releases of each family are the ones the service offers for it, so a release
        // short of its line is published and one outside it is not — including an older
        // numbering a vendor has left behind (Maxon numbers Redshift and Cinema 4D by year).
        ("3dsmax-2026", true),
        ("3dsmax-2024", false),
        ("redshift-2025", true),
        ("redshift-2027", true),
        ("redshift-3.5", false),
        ("cinema4d-2027", true),
        ("cinema4d-2024", false),
        ("redgiant-2025", true),
        ("redgiant-2026", false),
        ("vray-7", true),
        ("vray-6", false),
    ];
    for (product_id, want) in expected {
        let found = listed.iter().any(|listed| listed == product_id);
        assert_eq!(
            found, *want,
            "case {product_id:?}: expected the listing to {} this release, got {listed:?}",
            if *want { "carry" } else { "omit" }
        );
    }
}

#[tokio::test]
async fn applications_published_side_by_side_are_separate_families_on_separate_ports() {
    let emulator = Emulator::new();

    let (status, body) = emulator.get(PRODUCTS_PATH).await;
    assert_eq!(
        status, 200,
        "expected ListAvailableMeteredProducts to answer 200, got {status} with {body}"
    );
    let items = products_of("the published catalog", &body);

    // The rule: an application a vendor publishes beside another one of its applications is
    // its own family — its own licence port and its own release line — so a client that
    // discovers one of them never configures another's port for it. The rows are the groups
    // of applications one vendor publishes beside each other (a host application and each
    // renderer published with it, and the renderers one vendor licenses on neighbouring
    // ports), looked up by release numbers every application of the group publishes, so a
    // listing that confused two of them would report the other's port.
    let groups: &[SideBySide] = &[
        (
            &[
                ("houdini", "sidefx", 1715),
                ("karma", "sidefx", 1716),
                ("mantra", "sidefx", 1717),
            ],
            &["19.5", "20.0", "20.5", "21.0", "22.0"],
        ),
        (
            &[
                ("redshift", "maxon", 7054),
                ("redgiant", "maxon", 7055),
                ("cinema4d", "maxon", 7057),
            ],
            &["2025"],
        ),
        (
            &[("maya", "autodesk", 2702), ("3dsmax", "autodesk", 2704)],
            &["2025", "2026"],
        ),
    ];

    for (side_by_side, shared_releases) in groups {
        let mut ports: Vec<i64> = Vec::new();
        for (application, vendor, port) in *side_by_side {
            for release in *shared_releases {
                let case = format!("{application}-{release}");
                let row = items
                    .iter()
                    .find(|item| string_at(item, "productId") == case)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected the listing to publish this release, got {body}")
                    });
                assert_eq!(
                    (
                        string_at(row, "family"),
                        string_at(row, "vendor"),
                        row.get("port").and_then(Value::as_i64).unwrap_or_default(),
                    ),
                    (
                        format!("{FAMILY_PREFIX}{application}"),
                        (*vendor).to_string(),
                        *port
                    ),
                    "case {case:?}: expected its own family on port {port}, got {row}"
                );
            }
            assert!(
                !ports.contains(port),
                "case {application:?}: expected its own licence port, got {port} twice"
            );
            ports.push(*port);
        }
    }
}

#[tokio::test]
async fn paging_hands_back_every_product_exactly_once_in_one_order() {
    let emulator = Emulator::new();

    let (_, body) = emulator.get(PRODUCTS_PATH).await;
    let default_order: Vec<String> = products_of("the default page", &body)
        .iter()
        .map(|item| string_at(item, "productId"))
        .collect();
    let mut want = default_order.clone();
    want.sort();

    // The rule: paging returns every published row exactly once, in at most `maxResults`
    // per page, and stops handing back a token at the end. The rows are page sizes that
    // divide the catalog evenly, unevenly and exceed it, plus both published bounds of
    // `maxResults`.
    let catalog = default_order.len() as i64;
    for max_results in [MIN_MAX_RESULTS, 2, 3, catalog, catalog + 1, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every published product exactly once, got {seen:?}"
        );
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged listing {default_order:?}, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_token_or_page_size_outside_the_contract_is_refused() {
    let emulator = Emulator::new();

    // The rule: `maxResults` stays inside its modelled range, so a value outside it is a
    // 400 `ValidationException` rather than a page. The values AT the published bounds are
    // walked by the paging table above.
    let sizes: Vec<(&str, i64)> = vec![
        ("one below the modelled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modelled maximum", MAX_MAX_RESULTS + 1),
    ];
    for (case, max_results) in &sizes {
        let (status, body) = emulator
            .get(&format!("{PRODUCTS_PATH}?maxResults={max_results}"))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }

    // The rule: a `nextToken` that names no row of the catalog is a client error, not an
    // empty page. The rows are tokens of the forms a caller can get wrong: one shaped like
    // a product id the catalog does not publish, one that is not a product id at all, and
    // one that is empty.
    let tokens: Vec<(&str, &str)> = vec![
        ("a product id the catalog does not publish", "maya-1998"),
        ("a token of no product id's shape", "not-a-token"),
        ("an empty token", ""),
    ];
    for (case, token) in &tokens {
        let (status, body) = emulator
            .get(&format!("{PRODUCTS_PATH}?nextToken={token}"))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }
}

#[tokio::test]
async fn the_catalog_is_the_service_s_own_and_no_call_changes_it() {
    let emulator = Emulator::new();

    let (status, first) = emulator.get(PRODUCTS_PATH).await;
    assert_eq!(
        status, 200,
        "expected ListAvailableMeteredProducts to answer 200, got {status} with {first}"
    );

    // The rule: what a license endpoint CAN meter is the service's own published catalog,
    // so it answers the same whatever the caller has created. The rows are the states this
    // emulator can be in: read again straight away, read as another caller, and read after
    // this caller has created resources of its own.
    let (_, again) = emulator.get(PRODUCTS_PATH).await;
    assert_eq!(
        again, first,
        "case \"read twice\": expected the same catalog, got {again}"
    );

    let (status, as_other) = emulator
        .call_as("AKIDEXAMPLE2", "GET", PRODUCTS_PATH, None, None)
        .await;
    assert_eq!(
        status, 200,
        "case \"another caller\": expected a 200, got {status} with {as_other}"
    );
    assert_eq!(
        as_other, first,
        "case \"another caller\": expected the same catalog, got {as_other}"
    );

    let farm_id = emulator.farm("Licensing farm").await;
    emulator.queue(&farm_id, "Licensing queue").await;
    let (_, after_creates) = emulator.get(PRODUCTS_PATH).await;
    assert_eq!(
        after_creates, first,
        "case \"after this caller created resources\": expected the same catalog, got {after_creates}"
    );
}
