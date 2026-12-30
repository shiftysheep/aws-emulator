// SPDX-License-Identifier: CC0-1.0

//! `GetBundles` — the monthly PRICE each published plan is reported at.
//!
//! The rule under test: a published catalog's per-row figures are the service's
//! own reference data, so every reported plan carries the figure published for
//! THAT `bundleId` — per family, per size and per column — rather than a figure
//! computed from another row by a markup, a per-vCPU or per-GB rate, or the
//! licence schedule of another family's column. `Bundle$price` is "The price in US
//! dollars (`5.0`) of the bundle" and `Bundle$bundleId` is "The bundle ID
//! (`micro_x_x`)"
//! (`smithy_query(query="shape",shape="Bundle",model_path="services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json")`),
//! so the id is what a price belongs to; and because the catalog is reference data
//! and not per-account state, reading it — or creating an instance on a plan of it
//! — leaves every published figure where it was.
//!
//! The cases are tables spanning what the rule generalises over: both plan
//! families, every column each family is published in (dual-stack Linux/Unix,
//! dual-stack Windows and the IPv6-only column of each platform), the smallest and
//! the largest size of a family, a whole-dollar figure and a figure with cents, and
//! the separate Lightsail for Research catalog the `appCategory` parameter selects.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.GetBundles` and an `awsJson1_1` body, so the
//! modelled-constraint walk, the handler and the paging walk are exercised rather
//! than bypassed.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::instance_lifecycle::Emulator;

/// One published plan and the monthly price the catalog reports it at.
///
/// SOURCE, per row. Every general-purpose row and the whole memory-optimized
/// Linux/Unix column are figures a recorded `GetBundles` answer reports and the
/// emulator is replayed against: the general-purpose family's four columns
/// (`nano_3_0` at $5, which is also the figure the modelled `Bundle$price`
/// documentation shows, through `16xlarge_3_0` at $1,764, the Windows column's
/// `nano_win_3_0` at $9.50 and `4xlarge_win_3_0` at $574, and the IPv6-only
/// columns' `nano_ipv6_3_0` at $3.50 and `16xlarge_win_ipv6_3_0` at $2,500), and
/// the memory-optimized family's own `m_large_1_0` at $74, `m_2xlarge_1_0` at
/// $294, `m_8xlarge_1_0` at $1,174, `m_12xlarge_1_0` at $1,764 and
/// `m_16xlarge_1_0` at $2,344. Of that family's Windows column the recorded
/// figures run from `m_large_win_1_0` at $134 to `m_16xlarge_win_1_0` at $4,204,
/// and of its IPv6-only column the recorded figure is `m_large_ipv6_1_0` at $70;
/// the figures the IPv6-only column's larger sizes carry are not recorded anywhere
/// this crate can read and are deliberately left out, so a recording that reports
/// them lands as a correction rather than as a failure against a test that pinned
/// locally authored data.
///
/// The rows are published figures, not a run's values: a price is the same for
/// every caller and every call.
const PUBLISHED_PRICES: &[(&str, f64)] = &[
    // The general-purpose family: its two dual-stack columns and the IPv6-only
    // column of each platform, at the smallest and the largest published size.
    ("nano_3_0", 5.0),
    ("large_3_0", 44.0),
    ("16xlarge_3_0", 1_764.0),
    ("nano_win_3_0", 9.5),
    ("4xlarge_win_3_0", 574.0),
    ("nano_ipv6_3_0", 3.5),
    ("16xlarge_win_ipv6_3_0", 2_500.0),
    // The memory-optimized family, whose figures are its own and not its
    // namesakes' in the family above.
    ("m_large_1_0", 74.0),
    ("m_2xlarge_1_0", 294.0),
    ("m_8xlarge_1_0", 1_174.0),
    ("m_12xlarge_1_0", 1_764.0),
    ("m_16xlarge_1_0", 2_344.0),
    ("m_large_win_1_0", 134.0),
    ("m_xlarge_win_1_0", 264.0),
    ("m_2xlarge_win_1_0", 524.0),
    ("m_4xlarge_win_1_0", 1_044.0),
    ("m_8xlarge_win_1_0", 2_104.0),
    ("m_12xlarge_win_1_0", 3_164.0),
    ("m_16xlarge_win_1_0", 4_204.0),
    // Its IPv6-only column: the plan published without a public IPv4 address,
    // priced in that column's own figure.
    ("m_large_ipv6_1_0", 70.0),
];

/// The Lightsail for Research plan the separate catalog publishes, with the
/// `appCategory` value that selects it — `GetBundles$appCategory` is documented
/// "Returns a list of bundles that are specific to Lightsail for Research. You must
/// use this parameter to view Lightsail for Research bundles".
///
/// SOURCE: the Research plan this crate's catalog publishes, `app_standard_xl_1_0`
/// at $84 a month — a CHOSEN figure, as that catalog's own doc comment records:
/// Lightsail for Research bills a virtual computer by the hour and publishes no
/// monthly price, so the row carries the figure of the instance plan with the same
/// hardware. What this suite pins about it is that the separate catalog reports its
/// own row's figure, whatever that figure is set to.
const RESEARCH_CATEGORY: &str = "LfR";
const RESEARCH_PLAN: (&str, f64) = ("app_standard_xl_1_0", 84.0);

/// The sizes both plan families publish, smallest first: the sizes at which one
/// family's figures can be checked against the other's.
const SHARED_SIZES: &[&str] = &[
    "large", "xlarge", "2xlarge", "4xlarge", "8xlarge", "12xlarge", "16xlarge",
];

/// Whether a reported dollar figure is `expected`, to the cent.
fn is_price(reported: Option<f64>, expected: f64) -> bool {
    reported.is_some_and(|price| (price - expected).abs() < 0.005)
}

/// Every bundle the paged walk from `request` reports, in page order.
async fn walk(emulator: &Emulator, request: Value) -> Vec<Value> {
    let mut reported = Vec::new();
    let mut token: Option<String> = None;
    // A bound on the walk, so a token that never clears fails the case instead of
    // looping for ever.
    for _ in 0..32 {
        let mut body = request.clone();
        if let Some(token) = &token {
            body["pageToken"] = json!(token);
        }
        let answered = emulator.ok("GetBundles", body).await;
        let page = answered["bundles"]
            .as_array()
            .unwrap_or_else(|| panic!("case {request:?}: expected a bundles array, got {answered:?}"))
            .clone();
        reported.extend(page);
        token = answered["nextPageToken"].as_str().map(str::to_string);
        if token.is_none() {
            return reported;
        }
    }
    panic!("case {request:?}: the paged walk did not finish");
}

/// The price of every reported plan, by `bundleId`.
fn prices(reported: &[Value]) -> BTreeMap<String, f64> {
    reported
        .iter()
        .filter_map(|bundle| {
            let id = bundle["bundleId"].as_str()?.to_string();
            Some((id, bundle["price"].as_f64()?))
        })
        .collect()
}

/// The plan `bundle_id` is published as, or a panic naming the case.
fn bundle_of<'a>(reported: &'a [Value], bundle_id: &str) -> &'a Value {
    reported
        .iter()
        .find(|bundle| bundle["bundleId"].as_str() == Some(bundle_id))
        .unwrap_or_else(|| panic!("case {bundle_id}: expected the catalog to publish this plan"))
}

/// The price `bundle_id` is published at, or a panic naming the case.
fn price_of(reported: &[Value], bundle_id: &str) -> f64 {
    let bundle = bundle_of(reported, bundle_id);
    bundle["price"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {bundle_id}: expected a price, got {bundle:?}"))
}

/// A whole-number member of the plan `bundle_id`, or a panic naming the case.
fn int_of(reported: &[Value], bundle_id: &str, member: &str) -> i64 {
    let bundle = bundle_of(reported, bundle_id);
    bundle[member]
        .as_i64()
        .unwrap_or_else(|| panic!("case {bundle_id}: expected an integer {member}, got {bundle:?}"))
}

/// The RAM the plan `bundle_id` publishes, in GB, or a panic naming the case.
fn gb_of(reported: &[Value], bundle_id: &str) -> f64 {
    let bundle = bundle_of(reported, bundle_id);
    bundle["ramSizeInGb"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {bundle_id}: expected a ramSizeInGb, got {bundle:?}"))
}

/// RULE: every published plan is reported at the figure published for its own
/// `bundleId`, in every slice of the catalog that reports it.
#[tokio::test]
async fn every_published_plan_is_reported_at_its_own_published_price() {
    let emulator = Emulator::new();

    // Rows: the default slice and the one that includes retired plans — the
    // published figure of a plan does not depend on which slice reports it.
    for request in [json!({}), json!({"includeInactive": true})] {
        let reported = walk(&emulator, request.clone()).await;

        for (bundle_id, want) in PUBLISHED_PRICES {
            let got = price_of(&reported, bundle_id);
            assert!(
                is_price(Some(got), *want),
                "case {bundle_id} with {request:?}: expected the published price {want}, got {got}"
            );
        }
    }

    // The Research catalog is a separate one the request's category selects, with
    // its own plan and its own figure.
    let research = walk(&emulator, json!({"appCategory": RESEARCH_CATEGORY})).await;
    let (research_id, research_price) = RESEARCH_PLAN;
    let got = price_of(&research, research_id);
    assert!(
        is_price(Some(got), research_price),
        "case {research_id}: expected the published price {research_price}, got {got}"
    );
}

/// The gaps between one family's Windows column and its Linux/Unix column, in
/// cents: per published row, per vCPU of the row, and per GB of its RAM — the
/// three ways a column could be computed from another instead of published.
struct LicenceGaps {
    family: &'static str,
    by_row: BTreeSet<i64>,
    per_vcpu: BTreeSet<i64>,
    per_gb: BTreeSet<i64>,
}

/// RULE: a column's figure is published per row, so no single markup, per-vCPU
/// rate or per-GB rate over another column reproduces it — and the licence a
/// family's Windows column adds is that family's own, not the one the other
/// family's column adds at the same size and vCPU count.
#[tokio::test]
async fn a_windows_column_is_published_per_row_and_per_family() {
    let emulator = Emulator::new();
    let reported = walk(&emulator, json!({"includeInactive": true})).await;

    // In cents, so each set holds exact values.
    let cents = |dollars: f64| (dollars * 100.0).round() as i64;

    let mut gaps_by_family: Vec<LicenceGaps> = Vec::new();
    for (family, prefix, generation) in [
        ("the general-purpose family", "", "3_0"),
        ("the memory-optimized family", "m_", "1_0"),
    ] {
        let mut gaps = LicenceGaps {
            family,
            by_row: BTreeSet::new(),
            per_vcpu: BTreeSet::new(),
            per_gb: BTreeSet::new(),
        };
        for size in SHARED_SIZES {
            let linux_id = format!("{prefix}{size}_{generation}");
            let windows_id = format!("{prefix}{size}_win_{generation}");
            let gap = cents(price_of(&reported, &windows_id) - price_of(&reported, &linux_id));
            let cpu_count = int_of(&reported, &windows_id, "cpuCount");
            let ram_gb = gb_of(&reported, &windows_id);
            assert!(
                gap > 0,
                "case {windows_id}: a Windows plan carries a licence, so its published figure is \
                 above its Linux/Unix row's, got a gap of {gap} cents"
            );
            gaps.by_row.insert(gap);
            gaps.per_vcpu.insert(gap / cpu_count);
            gaps.per_gb.insert((gap as f64 / ram_gb).round() as i64);
        }
        gaps_by_family.push(gaps);
    }

    for LicenceGaps {
        family,
        by_row,
        per_vcpu,
        per_gb,
    } in &gaps_by_family
    {
        assert!(
            by_row.len() > 1,
            "case {family}: its Windows figures are published per row, so the gap to the \
             Linux/Unix column differs between sizes, got {by_row:?}"
        );
        assert!(
            per_vcpu.len() > 1,
            "case {family}: no per-vCPU rate over the Linux/Unix column reproduces its Windows \
             column, got {per_vcpu:?}"
        );
        assert!(
            per_gb.len() > 1,
            "case {family}: no per-GB-of-RAM rate reproduces its Windows column either, got \
             {per_gb:?}"
        );
    }

    // At `large` the two families publish the same vCPU count, SSD size and power
    // and differ only in RAM, yet their Windows columns add different licences —
    // so one family's Windows figure is not the other's schedule re-applied.
    let general_purpose_gap = cents(price_of(&reported, "large_win_3_0") - price_of(&reported, "large_3_0"));
    let memory_gap = cents(price_of(&reported, "m_large_win_1_0") - price_of(&reported, "m_large_1_0"));
    assert_eq!(
        int_of(&reported, "large_win_3_0", "cpuCount"),
        int_of(&reported, "m_large_win_1_0", "cpuCount"),
        "case the shared size: the two families publish it at the same vCPU count"
    );
    assert_ne!(
        general_purpose_gap, memory_gap,
        "case the shared size: each family's Windows column is published at its own figures, so \
         the licence it adds is not the other family's at the same vCPU count, got \
         {general_purpose_gap} and {memory_gap} cents"
    );
}

/// RULE: the catalog is reference data, so reading it — and creating an instance on
/// a plan of it — leaves every published figure where it was: a later caller reads
/// the same prices.
#[tokio::test]
async fn reading_the_catalog_or_creating_an_instance_leaves_the_published_prices_alone() {
    let emulator = Emulator::new();

    let first = prices(&walk(&emulator, json!({})).await);
    let again = prices(&walk(&emulator, json!({})).await);
    assert_eq!(
        first, again,
        "case a second read: the published figures are the same for every caller"
    );

    // Rows: a plan of each family, each paired with a blueprint of its own
    // platform — a create consumes a plan of the catalog without repricing it.
    for (index, (bundle_id, blueprint_id)) in [
        ("m_large_1_0", "amazon_linux_2023"),
        ("large_win_3_0", "windows_server_2022"),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("published-price-reader-{index}");
        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [name],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": blueprint_id,
                    "bundleId": bundle_id,
                }),
            )
            .await;

        let after = prices(&walk(&emulator, json!({})).await);
        assert_eq!(
            first, after,
            "case a create on {bundle_id}: the published figures are unchanged by it"
        );
    }
}
