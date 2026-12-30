// SPDX-License-Identifier: CC0-1.0

//! `GetBlueprints` and `GetBundles` — WHICH rows the published catalogs hold, and
//! the values each row carries.
//!
//! The rule under test, from
//! `smithy_query(query="operation",operation="GetBlueprints")` ("Returns the list
//! of available instance images, or blueprints") and
//! `smithy_query(query="operation",operation="GetBundles")` ("Returns the bundles
//! that you can apply to an Amazon Lightsail instance when you create it"): a
//! published catalog answers with EVERY row the service offers, and every member of
//! a row is the value published for that row. Two consequences this suite pins,
//! which a catalog assembled from fewer rows or from one row's values re-used
//! breaks:
//!
//! * an image the service publishes ITSELF is a row of its own — beside the
//!   vendor-packaged image of the same product, not in place of it — carrying the
//!   group, release, plan floor and links published for it; and
//! * a plan is a row of its own in every column of the plan table its family is
//!   priced in, carrying that column's own monthly price,
//!   `publicIpv4AddressCount` and `supportedPlatforms` — so a family priced in an
//!   IPv6-only column is reported there and not left out of the answer.
//!
//! And the copy a row reports is the published text for that image, blocks and all:
//! an image whose listing publishes the AWS software and drivers it ships with
//! reports that block, where an image whose listing does not publish it reports
//! none.
//!
//! Each case is a TABLE spanning what the rule generalises over — both image sets a
//! product can be published in, both plan families, every column each family is
//! priced in, the smallest and the largest size of a family, and an image whose
//! copy carries the drivers block beside one whose copy does not — and every case
//! goes through the front door a client uses (`POST /` with `X-Amz-Target:
//! Lightsail_20161128.<operation>` and an `awsJson1_1` body), so the handler and
//! the paging walk are exercised rather than bypassed.
//!
//! The harness, the paged walk and the member readers are the sibling suites'
//! (`published_catalog_text_and_links.rs`, `blueprint_plan_compatibility.rs`),
//! reused rather than copied.

use serde_json::{json, Value};

use crate::blueprint_plan_compatibility::plan_catalog;
use crate::instance_lifecycle::Emulator;
use crate::published_catalog_reference_data::plan_of;
use crate::published_catalog_text_and_links::{blueprint_catalog, image_of, text};

/// The two values of the modelled `InstancePlatform` enum
/// (`smithy_query(query="shape",shape="InstancePlatform")`), written out here
/// rather than read off the crate so this suite pins them.
const LINUX_UNIX: &str = "LINUX_UNIX";
const WINDOWS: &str = "WINDOWS";

// ---------------------------------------------------------------------------
// GetBlueprints — the images this service publishes itself
// ---------------------------------------------------------------------------

/// One image this service publishes ITSELF, with the members published for it.
///
/// SOURCE: the rows a recorded `GetBlueprints` answer reports for the images
/// offered under a page of the AWS product site — their ids, groups, names,
/// releases, plan floors and the service's own agreement document.
struct FirstPartyImage {
    blueprint_id: &'static str,
    /// `Blueprint$group`, the family this image is grouped under.
    group: &'static str,
    /// `Blueprint$name`, the product's own name.
    name: &'static str,
    /// `Blueprint$version`, the release of the application this image installs.
    version: &'static str,
    /// `Blueprint$minPower`, the floor published for THIS image.
    min_power: i64,
    /// A plan at or above that floor, which a create from the image can name.
    launches_on: &'static str,
}

/// The rows differ along what the rule generalises over: a product published only
/// as a first-party image and a product ALSO published as a vendor's packaged
/// image, a floor the class carries and a floor of `0`, and two different
/// application releases.
const FIRST_PARTY_IMAGES: &[FirstPartyImage] = &[
    FirstPartyImage {
        blueprint_id: "openclaw_ls_1_0",
        group: "openclaw_ls",
        name: "OpenClaw",
        version: "2026.9.6",
        min_power: 1_000,
        launches_on: "small_3_0",
    },
    FirstPartyImage {
        blueprint_id: "wordpress_ls_1_0",
        group: "wordpress_ls",
        name: "WordPress",
        version: "7.1",
        min_power: 0,
        launches_on: "nano_3_0",
    },
];

/// The ids of the images this service publishes ITSELF, which the sibling suites
/// read to say which rows may report the first-party image set's page and the
/// service's own agreement document.
///
/// SOURCE: the rows a recorded `GetBlueprints` answer reports under a page of the
/// AWS product site — [`FIRST_PARTY_IMAGES`]' own ids, named here as the row set
/// rather than as a shape an id might happen to match.
pub(crate) const FIRST_PARTY_IMAGE_IDS: &[&str] = &["openclaw_ls_1_0", "wordpress_ls_1_0"];

/// The page of the AWS product site the first-party image set is offered under,
/// and the agreement document published for it.
///
/// SOURCE: the `productUrl` and `licenseUrl` a recorded `GetBlueprints` answer
/// reports for those rows.
const FIRST_PARTY_PRODUCT_URL: &str = "https://aws.amazon.com/lightsail/features/#topic-0";
const FIRST_PARTY_LICENSE_URL: &str =
    "https://d25b4yjpexuuj4.cloudfront.net/eula/product/lightsail/lightsail-eula.txt";

/// A product published in BOTH image sets: the vendor-packaged row and the
/// first-party row, which the catalog reports as two rows.
///
/// SOURCE: the two rows a recorded `GetBlueprints` answer reports for that
/// product.
const PACKAGED_AND_FIRST_PARTY: (&str, &str) = ("wordpress", "wordpress_ls_1_0");

/// RULE: an image this service publishes itself is a row of the catalog, with the
/// group, name, release, plan floor and links published for THAT row.
#[tokio::test]
async fn an_image_this_service_publishes_itself_is_a_row_with_its_own_published_members() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;

    for want in FIRST_PARTY_IMAGES {
        let case = want.blueprint_id;
        let reported = image_of(&catalog, case);

        for (member, expected) in [
            ("group", want.group),
            ("name", want.name),
            ("version", want.version),
            ("type", "app"),
            ("platform", LINUX_UNIX),
            ("productUrl", FIRST_PARTY_PRODUCT_URL),
            ("licenseUrl", FIRST_PARTY_LICENSE_URL),
        ] {
            let got = text(&reported, member);
            assert_eq!(
                got, expected,
                "case {case}: expected the {member} published for this image, {expected:?}, got \
                 {got:?}"
            );
        }
        assert_eq!(
            reported["minPower"].as_i64(),
            Some(want.min_power),
            "case {case}: expected the plan floor published for this image, {}, got {reported:?}",
            want.min_power
        );
        assert_eq!(
            reported["isActive"].as_bool(),
            Some(true),
            "case {case}: expected an image a new instance can be launched from, got {reported:?}"
        );
    }
}

/// RULE: a product published in both image sets is TWO rows — the vendor-packaged
/// image and the first-party one — each with its own group, release and links, so
/// neither stands in for the other.
#[tokio::test]
async fn a_product_published_in_both_image_sets_is_two_rows_with_their_own_members() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;

    let (packaged_id, first_party_id) = PACKAGED_AND_FIRST_PARTY;
    let packaged = image_of(&catalog, packaged_id);
    let first_party = image_of(&catalog, first_party_id);
    let case = format!("{packaged_id} against {first_party_id}");

    for member in ["group", "version", "description", "productUrl", "licenseUrl"] {
        assert_ne!(
            text(&packaged, member),
            text(&first_party, member),
            "case {case}: each row carries the {member} published for it, got {packaged:?} \
             against {first_party:?}"
        );
    }
    // The packaged row is offered through a vendor's Marketplace listing and the
    // first-party row under the service's own page and agreement: which set a row
    // belongs to is what its links say.
    assert!(
        text(&packaged, "productUrl").contains("marketplace/pp/"),
        "case {case}: expected the packaged image to be offered through its Marketplace listing, \
         got {packaged:?}"
    );
    assert_eq!(
        text(&first_party, "productUrl"),
        FIRST_PARTY_PRODUCT_URL,
        "case {case}: expected the first-party image under the product site's page, got \
         {first_party:?}"
    );
}

/// RULE: a row of the catalog is an image a create resolves, so a first-party image
/// can be launched and the instance reads back carrying that image and the name the
/// catalog publishes for it.
#[tokio::test]
async fn a_first_party_image_can_be_launched_and_reads_back_as_that_image() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;

    for (index, want) in FIRST_PARTY_IMAGES.iter().enumerate() {
        let case = want.blueprint_id;
        let published = image_of(&catalog, case);
        let instance_name = format!("first-party-image-reader-{index}");

        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [instance_name],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": case,
                    "bundleId": want.launches_on,
                }),
            )
            .await;
        let instance = emulator
            .ok("GetInstance", json!({"instanceName": instance_name}))
            .await["instance"]
            .clone();

        assert_eq!(
            text(&instance, "blueprintId"),
            case,
            "case {case}: expected the instance to run the requested image, got {instance:?}"
        );
        assert_eq!(
            text(&instance, "blueprintName"),
            text(&published, "name"),
            "case {case}: expected the name the catalog publishes for this image, got {instance:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// GetBlueprints — the blocks a Windows image's published copy carries
// ---------------------------------------------------------------------------

/// The block the catalog publishes about the AWS software and drivers a Windows
/// image ships with.
///
/// SOURCE: the `description` a recorded `GetBlueprints` answer reports for the
/// images that preinstall a database engine on a Windows Server image. Restated
/// here rather than read off the crate, so this suite pins the published text.
const DRIVERS_BLOCK: &str = "This blueprint comes with following software and drivers including AWS \
                             Systems Manager, AWS CloudFormation, AWS Tools for Windows \
                             PowerShell, Network drivers, and Storage drivers.";

/// One Windows image, the closing sentence its published copy ends on and whether
/// that copy carries the drivers block.
///
/// The rows span the class in both directions: the two images whose copy a recorded
/// answer reports the block for, and a bare operating-system release of the same
/// platform whose copy it does not — so the block is a fact about the row rather
/// than one applied to every Windows image.
const WINDOWS_COPY: &[(&str, &str, bool)] = &[
    (
        "windows_server_2022_sql_2022_express",
        "Learn more about Windows 2022 w/ SQL 2022 on the AWS Marketplace.",
        true,
    ),
    (
        "windows_server_2022_sql_2019_express",
        "Learn more about Windows 2022 w/ SQL 2019 on the AWS Marketplace.",
        true,
    ),
    (
        "windows_server_2022",
        "Learn more about Windows Server 2022 on the AWS Marketplace.",
        false,
    ),
];

/// RULE: the copy a row reports is the text published for that image, block for
/// block — the drivers block where the image's listing publishes it, and the
/// closing sentence naming the listing THIS image is offered under.
#[tokio::test]
async fn a_windows_image_reports_the_blocks_its_published_copy_carries() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;

    for (blueprint_id, closes_with, carries_drivers_block) in WINDOWS_COPY {
        let reported = image_of(&catalog, blueprint_id);
        let description = text(&reported, "description");

        assert!(
            description.ends_with(closes_with),
            "case {blueprint_id}: expected the published copy to close {closes_with:?}, got \
             {description:?}"
        );
        assert_eq!(
            description.contains(DRIVERS_BLOCK),
            *carries_drivers_block,
            "case {blueprint_id}: expected the drivers block to be carried={carries_drivers_block}, \
             got {description:?}"
        );
        if *carries_drivers_block {
            // The blocks are joined as the catalog serves them: the drivers block
            // runs straight into the closing sentence, with no separator between.
            assert!(
                description.contains(&format!("{DRIVERS_BLOCK}Learn more about ")),
                "case {blueprint_id}: expected the published blocks joined as the catalog serves \
                 them, got {description:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// GetBundles — every column a family is priced in
// ---------------------------------------------------------------------------

/// One column of the plan table, as a row of the answer carries it: the token its
/// ids carry between the size and the generation, the platform it supports and the
/// public IPv4 address count it includes.
///
/// `Bundle$publicIpv4AddressCount` is "an integer that indicates the public ipv4
/// address count included in the bundle, the value is either 0 or 1"
/// (`smithy_query(query="shape",shape="Bundle")`), so the addressing is a column of
/// its own and not a flag on one row.
struct Column {
    token: Option<&'static str>,
    platform: &'static str,
    public_ipv4_address_count: i64,
}

/// One plan, in one column of its family, at the monthly figure published for it.
///
/// SOURCE: the rows a recorded `GetBundles` answer reports. The rows differ along
/// what the rule generalises over: both families, every column each family is
/// priced in, the smallest and the largest size of a family, and the two platforms.
struct PlanRow {
    bundle_id: &'static str,
    price: f64,
    column: Column,
}

const PLAN_ROWS: &[PlanRow] = &[
    // The general-purpose family, in each of the four columns the table prices it
    // in, at the smallest and the largest published size.
    PlanRow {
        bundle_id: "nano_3_0",
        price: 5.0,
        column: Column {
            token: None,
            platform: LINUX_UNIX,
            public_ipv4_address_count: 1,
        },
    },
    PlanRow {
        bundle_id: "16xlarge_win_3_0",
        price: 2_504.0,
        column: Column {
            token: Some("win"),
            platform: WINDOWS,
            public_ipv4_address_count: 1,
        },
    },
    PlanRow {
        bundle_id: "nano_ipv6_3_0",
        price: 3.5,
        column: Column {
            token: Some("ipv6"),
            platform: LINUX_UNIX,
            public_ipv4_address_count: 0,
        },
    },
    PlanRow {
        bundle_id: "16xlarge_win_ipv6_3_0",
        price: 2_500.0,
        column: Column {
            token: Some("win_ipv6"),
            platform: WINDOWS,
            public_ipv4_address_count: 0,
        },
    },
    // The memory-optimized family, in each of the three columns the table prices
    // IT in — its IPv6-only column included, which a client filtering for a plan
    // without a public IPv4 address reads.
    PlanRow {
        bundle_id: "m_large_1_0",
        price: 74.0,
        column: Column {
            token: None,
            platform: LINUX_UNIX,
            public_ipv4_address_count: 1,
        },
    },
    PlanRow {
        bundle_id: "m_16xlarge_win_1_0",
        price: 4_204.0,
        column: Column {
            token: Some("win"),
            platform: WINDOWS,
            public_ipv4_address_count: 1,
        },
    },
    PlanRow {
        bundle_id: "m_large_ipv6_1_0",
        price: 70.0,
        column: Column {
            token: Some("ipv6"),
            platform: LINUX_UNIX,
            public_ipv4_address_count: 0,
        },
    },
];

/// The plan `bundle_id`, read with the sibling suite's lookup, or a panic naming
/// the case and what the catalog did hold.
fn require_plan(reported: &[Value], bundle_id: &str) -> Value {
    plan_of(reported, bundle_id).unwrap_or_else(|| {
        let ids: Vec<String> = reported
            .iter()
            .map(|bundle| text(bundle, "bundleId"))
            .collect();
        panic!("case {bundle_id}: expected the catalog to publish this plan, got {ids:?}")
    })
}

/// RULE: a plan is reported in every column of the plan table its family is priced
/// in, carrying that column's own monthly price, platform and public IPv4 address
/// count.
#[tokio::test]
async fn a_plan_is_reported_in_every_column_its_family_is_priced_in() {
    let emulator = Emulator::new();
    let reported = plan_catalog(&emulator).await;

    for row in PLAN_ROWS {
        let case = row.bundle_id;
        let bundle = require_plan(&reported, case);

        let price = bundle["price"].as_f64();
        assert!(
            price.is_some_and(|price| (price - row.price).abs() < 0.005),
            "case {case}: expected this column's published monthly price {}, got {price:?}",
            row.price
        );
        assert_eq!(
            bundle["supportedPlatforms"],
            json!([row.column.platform]),
            "case {case}: expected exactly the platform this column is sold on, got {bundle:?}"
        );
        assert_eq!(
            bundle["publicIpv4AddressCount"].as_i64(),
            Some(row.column.public_ipv4_address_count),
            "case {case}: expected the address count of this column, {}, got {bundle:?}",
            row.column.public_ipv4_address_count
        );
        // The id the ANSWER reports for this row carries the column's own token
        // between the size and the generation, which is what tells the columns of a
        // size apart.
        let reported_id = text(&bundle, "bundleId");
        match row.column.token {
            Some(token) => assert!(
                reported_id.contains(&format!("_{token}_")),
                "case {case}: expected the reported id of this column to carry its token \
                 {token:?}, got {reported_id:?}"
            ),
            None => assert!(
                !reported_id.contains("_win_") && !reported_id.contains("_ipv6_"),
                "case {case}: expected the dual-stack Linux/Unix id to carry no column token, \
                 got {reported_id:?}"
            ),
        }
    }
}

/// RULE: a column the table prices a family in is reported for EVERY size of that
/// family, so a client filtering the answer for an IPv6-only plan finds one at each
/// published size rather than a list that ends before the column.
#[tokio::test]
async fn an_ipv6_only_column_is_reported_for_every_size_of_the_family_it_prices() {
    let emulator = Emulator::new();
    let reported = plan_catalog(&emulator).await;

    // The sizes the memory-optimized family publishes, smallest first: the family
    // whose IPv6-only column this rule is read over.
    const MEMORY_SIZES: &[&str] = &[
        "large", "xlarge", "2xlarge", "4xlarge", "8xlarge", "12xlarge", "16xlarge",
    ];

    let ipv6_only: Vec<String> = reported
        .iter()
        .filter(|bundle| bundle["publicIpv4AddressCount"].as_i64() == Some(0))
        .map(|bundle| text(bundle, "bundleId"))
        .collect();
    assert!(
        !ipv6_only.is_empty(),
        "case publicIpv4AddressCount=0: expected the catalog to publish IPv6-only plans"
    );

    for size in MEMORY_SIZES {
        let case = format!("m_{size}_ipv6_1_0");
        assert!(
            ipv6_only.contains(&case),
            "case {case}: a client selecting an IPv6-only plan of this family must find this \
             size, got {ipv6_only:?}"
        );
        // And the IPv6-only row is the dual-stack row's hardware without the
        // address, at its own price: the two differ in the address count and the
        // price and in nothing else the size publishes.
        let dual_stack = require_plan(&reported, &format!("m_{size}_1_0"));
        let without_address = require_plan(&reported, &case);
        for member in [
            "cpuCount",
            "ramSizeInGb",
            "diskSizeInGb",
            "transferPerMonthInGb",
            "power",
            "instanceType",
            "name",
            "supportedPlatforms",
        ] {
            assert_eq!(
                dual_stack[member], without_address[member],
                "case {case}: the two addressing columns of a size share the size's {member}, \
                 got {dual_stack:?} against {without_address:?}"
            );
        }
        let dual_price = dual_stack["price"].as_f64().unwrap_or_default();
        let ipv6_price = without_address["price"].as_f64().unwrap_or_default();
        assert!(
            ipv6_price < dual_price,
            "case {case}: a plan published without a public IPv4 address costs less than the \
             dual-stack plan of the size, got {ipv6_price} against {dual_price}"
        );
    }
}

/// RULE: a plan the catalog reports can be created from — so an IPv6-only plan is
/// an offer a client can act on, not a row that only reads.
#[tokio::test]
async fn an_instance_can_be_created_on_an_ipv6_only_plan_of_each_family() {
    let emulator = Emulator::new();

    // Rows: the IPv6-only column of each family the table prices one in.
    for (index, bundle_id) in ["medium_ipv6_3_0", "m_large_ipv6_1_0"].iter().enumerate() {
        let instance_name = format!("ipv6-only-plan-reader-{index}");
        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [instance_name],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": "amazon_linux_2023",
                    "bundleId": bundle_id,
                }),
            )
            .await;
        let instance = emulator
            .ok("GetInstance", json!({"instanceName": instance_name}))
            .await["instance"]
            .clone();
        assert_eq!(
            text(&instance, "bundleId"),
            *bundle_id,
            "case {bundle_id}: expected the instance to run on the requested plan, got {instance:?}"
        );
    }
}
