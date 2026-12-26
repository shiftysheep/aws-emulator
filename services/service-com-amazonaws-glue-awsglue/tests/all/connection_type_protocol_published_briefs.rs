// SPDX-License-Identifier: CC0-1.0

//! What a connection-type brief publishes for a connector the catalog publishes BY THE PROTOCOL
//! its connector speaks, beside one it publishes under a vendor id of its own.
//!
//! The rule under test: every member of a brief is the catalog's own record of that type, and a
//! connector the catalog publishes by the protocol its connector speaks — an application read by
//! calling its provider's own API with the key that provider issues — is published that way
//! throughout: filed under the protocol's own category token, under no vendor id of its own, with
//! the logo asset the catalog publishes for that connector, which is named for the type. A
//! connector published under a vendor id keeps that id and the category its product is filed
//! under, and resolves to the shared default asset unless the catalog publishes one of its own
//! for it. The description is the published text the catalog records for the type where it holds
//! one, and its own entry line over the display name where it does not — never a sentence
//! composed from the way the source is reached.
//!
//! The rows differ along what the rule generalises over: whether the connector is published by
//! its protocol or under a vendor id, whether the catalog holds published text for it, whether
//! its name carries a hyphen, and whether it resolves to an asset of its own or the shared
//! default one — spanning the connectors the recorded listing was filed about (`ADYEN`,
//! `AIRSHIP`) and connectors it did not cite.
//!
//! Members read: `ConnectionTypeBrief$Vendor`, `$Categories`, `$Description`, `$DisplayName` and
//! `$LogoUrl` (`smithy_query shape=ConnectionTypeBrief`), over `ListConnectionTypes` and
//! `DescribeConnectionType`, so a listing and a read of one type cannot disagree.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use service_com_amazonaws_glue_awsglue::state::is_published_by_protocol;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The category token the catalog files a connector published by its protocol under.
const CATEGORY_REST: &str = "REST";

/// The asset every type the catalog publishes no logo of its own for resolves to.
const DEFAULT_LOGO_ASSET: &str = "DEFAULTLOGO.svg";

/// What the catalog publishes as the `Description` of a type.
enum PublishedText {
    /// The catalog's own entry line over the name the type is displayed under.
    CatalogEntry,
    /// The published account of the product, which the catalog records per type.
    VendorText(&'static str),
}

/// One row: a connection type and the publication the catalog holds for it.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type published.
    connection_type: &'static str,
    /// The name the catalog displays it under.
    display_name: &'static str,
    /// The vendor id its connector is published under, or `None` where the catalog publishes the
    /// connector by the protocol it speaks instead.
    vendor: Option<&'static str>,
    /// The category tokens it is filed under.
    categories: &'static [&'static str],
    /// The description the catalog publishes for it.
    description: PublishedText,
    /// The last segment of the address its logo is published at.
    logo_asset: &'static str,
}

/// The publication table. `ADYEN` and `AIRSHIP` are the two connectors the recorded listing was
/// filed about; every other row is a type it did not cite.
const ROWS: &[Row] = &[
    Row {
        case: "a payment platform read with the key its provider issues, whose published text \
               the catalog records",
        connection_type: "ADYEN",
        display_name: "Adyen",
        vendor: None,
        categories: &[CATEGORY_REST],
        description: PublishedText::VendorText("Connects to the Adyen payment platform."),
        logo_asset: "ADYEN.svg",
    },
    Row {
        case: "a messaging platform read with the token its provider issues, whose published \
               text the catalog records",
        connection_type: "AIRSHIP",
        display_name: "Airship",
        vendor: None,
        categories: &[CATEGORY_REST],
        description: PublishedText::VendorText(
            "Airship REST API (v3) connector for audience and messaging configuration objects: \
             lists, segments, named users, schedules, and channels.",
        ),
        logo_asset: "AIRSHIP.svg",
    },
    Row {
        case: "an application read with the account's own key pair, published by its protocol",
        connection_type: "AMPLITUDE",
        display_name: "Amplitude",
        vendor: None,
        categories: &[CATEGORY_REST],
        description: PublishedText::CatalogEntry,
        logo_asset: "AMPLITUDE.svg",
    },
    Row {
        case: "a model provider read with the key its provider issues",
        connection_type: "ANTHROPIC",
        display_name: "Anthropic",
        vendor: None,
        categories: &[CATEGORY_REST],
        description: PublishedText::CatalogEntry,
        logo_asset: "ANTHROPIC.svg",
    },
    Row {
        case: "a connector published by its protocol whose name carries a hyphen",
        connection_type: "AMPLITUDE-EXPERIMENT",
        display_name: "Amplitude Experiment",
        vendor: None,
        categories: &[CATEGORY_REST],
        description: PublishedText::CatalogEntry,
        logo_asset: "AMPLITUDE-EXPERIMENT.svg",
    },
    Row {
        case: "another connector published by its protocol, from the far end of the set",
        connection_type: "TYPEFORM",
        display_name: "Typeform",
        vendor: None,
        categories: &[CATEGORY_REST],
        description: PublishedText::CatalogEntry,
        logo_asset: "TYPEFORM.svg",
    },
    Row {
        case: "an application published under the vendor id its own vendor publishes it as, \
               whose published text the catalog records",
        connection_type: "ADOBEANALYTICS",
        display_name: "Adobe Analytics",
        vendor: Some("ADOBEANALYTICS"),
        categories: &["SAAS"],
        description: PublishedText::VendorText(
            "Adobe Analytics is a business intelligence solution for combining and analyzing \
             data from any digital point in the customer journey.",
        ),
        logo_asset: DEFAULT_LOGO_ASSET,
    },
    Row {
        case: "another application published under its vendor's id, described by the catalog's \
               own entry line",
        connection_type: "DATADOG",
        display_name: "Datadog",
        vendor: Some("DATADOG"),
        categories: &["SAAS"],
        description: PublishedText::CatalogEntry,
        logo_asset: DEFAULT_LOGO_ASSET,
    },
    Row {
        case: "a store published as a database under this service's own vendor id, with a logo \
               of its own",
        connection_type: "BIGQUERY",
        display_name: "Google BigQuery",
        vendor: Some("AWS"),
        categories: &["DATABASE"],
        description: PublishedText::VendorText("Connect to Google BigQuery."),
        logo_asset: "BIGQUERY.svg",
    },
    Row {
        case: "a relational engine published under this service's own vendor id, resolving to \
               the shared default asset",
        connection_type: "MYSQL",
        display_name: "MySQL",
        vendor: Some("AWS"),
        categories: &["DATABASE"],
        description: PublishedText::CatalogEntry,
        logo_asset: DEFAULT_LOGO_ASSET,
    },
];

/// Every brief the listing publishes, keyed by the type it is about: the listing pages, so the
/// pages are walked to exhaustion rather than one page being asked for and trusted. The walk is
/// BOUNDED by far more calls than the catalog holds types, so a listing that handed out
/// continuation tokens for ever is reported as the failure it is instead of hanging.
async fn briefs_of(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut briefs: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    for _ in 0..(CONNECTION_TYPE_VALUES.len() + 16) {
        let mut request = json!({ "MaxResults": 100 });
        if let Some(token) = token.as_deref() {
            request["NextToken"] = json!(token);
        }
        let page = ok(router, "ListConnectionTypes", &request).await;
        for brief in page["ConnectionTypes"]
            .as_array()
            .unwrap_or_else(|| panic!("every answer must report a ConnectionTypes list, got {page}"))
        {
            let Some(connection_type) = brief["ConnectionType"].as_str() else {
                continue;
            };
            briefs.insert(connection_type.to_string(), brief.clone());
        }
        token = page["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return briefs;
        }
    }
    panic!("the walk over the listing must terminate")
}

/// The brief of one type, which the listing must publish.
fn brief_of<'briefs>(
    briefs: &'briefs BTreeMap<String, Value>,
    case: &str,
    connection_type: &str,
) -> &'briefs Value {
    briefs.get(connection_type).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a brief for {connection_type}, got {:?}",
            briefs.keys().collect::<Vec<&String>>()
        )
    })
}

/// The description the row expects, composed the way the catalog composes it.
fn expected_description(row: &Row) -> String {
    match row.description {
        PublishedText::CatalogEntry => format!("Connection Type for {}", row.display_name),
        PublishedText::VendorText(published) => published.to_string(),
    }
}

/// What every member of a published document must carry for the row's type.
fn assert_published(case: &str, row: &Row, published: &Value) {
    assert_eq!(
        published.get("DisplayName").and_then(Value::as_str),
        Some(row.display_name),
        "case {case:?}: expected the display name {:?}, got {published}",
        row.display_name
    );
    assert_eq!(
        published.get("Vendor").and_then(Value::as_str),
        row.vendor,
        "case {case:?}: expected the vendor id {:?}, got {published}",
        row.vendor
    );
    assert_eq!(
        string_list(published, "Categories"),
        row.categories
            .iter()
            .map(|category| (*category).to_string())
            .collect::<Vec<String>>(),
        "case {case:?}: expected the category tokens {:?}, got {published}",
        row.categories
    );
    let expected = expected_description(row);
    assert_eq!(
        published.get("Description").and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected the published text {expected:?}, got {published}"
    );
    let logo = published
        .get("LogoUrl")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let expected_path = format!("/connection-types/{}", row.logo_asset);
    assert!(
        logo.ends_with(&expected_path),
        "case {case:?}: expected the logo published at {expected_path}, got {logo:?}"
    );
}

/// Each row's brief carries the catalog's own publication of that type, the logo asset the
/// catalog publishes for it among them.
#[tokio::test]
async fn each_brief_publishes_the_catalog_data_recorded_for_its_type() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for row in ROWS {
        let brief = brief_of(&briefs, row.case, row.connection_type);
        assert_published(row.case, row, brief);
    }
}

/// And a read of ONE type publishes the same data the listing does, so the two reads of a
/// connection type cannot disagree about what the catalog holds for it.
#[tokio::test]
async fn a_read_of_one_type_publishes_what_the_listing_publishes() {
    let router = emulator();

    for row in ROWS {
        let described = ok(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": row.connection_type }),
        )
        .await;
        assert_published(row.case, row, &described);
    }
}

/// And the rule holds for EVERY type the listing publishes an entry for: a connector published
/// by the protocol its connector speaks carries no vendor id and the logo asset named for the
/// type, and every other type publishes a vendor id — so no type can be filed under the protocol
/// token while still being published under a vendor of its own.
#[tokio::test]
async fn every_connector_published_by_its_protocol_is_published_the_same_way() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for (connection_type, brief) in &briefs {
        let case = connection_type;
        let filed_under_protocol =
            string_list(brief, "Categories") == vec![CATEGORY_REST.to_string()];
        assert_eq!(
            filed_under_protocol,
            is_published_by_protocol(connection_type),
            "case {case}: the published categories and the catalog's own record of how the type \
             is published must agree, got {brief}"
        );
        let logo = brief
            .get("LogoUrl")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if filed_under_protocol {
            assert!(
                brief.get("Vendor").is_none(),
                "case {case}: a connector published by its protocol publishes no vendor id, got \
                 {brief}"
            );
            let expected_path = format!("/connection-types/{connection_type}.svg");
            assert!(
                logo.ends_with(&expected_path),
                "case {case}: expected the logo published at {expected_path}, got {logo:?}"
            );
        } else {
            assert!(
                brief.get("Vendor").and_then(Value::as_str).is_some(),
                "case {case}: a connector published under a vendor id publishes that id, got \
                 {brief}"
            );
        }
        assert!(
            logo.ends_with(".svg"),
            "case {case}: every logo is published as the catalog's own asset, got {logo:?}"
        );
    }
}
