// SPDX-License-Identifier: CC0-1.0

//! `GetBlueprints` — the APPLICATION block of the published instance-image
//! catalog: which images it holds and at which position each of them is
//! reported.
//!
//! The rule under test, from
//! `smithy_query(query="operation",operation="GetBlueprints")` — "Returns the
//! list of available instance images, or blueprints. You can use a blueprint to
//! create a new instance already running a specific operating system, as well as
//! a preinstalled app or development stack" — with `Blueprint$type`
//! (`smithy_query(query="shape",shape="BlueprintType")`, `os | app`): the catalog
//! is the service's own published set, so it reports EVERY image the service
//! offers, in the published order, and the answer's Nth entry is the service's
//! Nth image. An application image the service offers is therefore a row of it,
//! at the position the service publishes it, and the images published after it
//! are reported after it — a client that reads the list positionally, or that
//! checks whether a blueprintId is offered, reads the image the service publishes
//! there.
//!
//! The sibling suite `blueprint_published_positions.rs` pins the operating-system
//! block's positions and the membership rule; this suite carries the same rule
//! over the application block, which that one only asserts the `type` of. Its
//! harness, paged catalog walk and member readers are reused rather than copied.

use serde_json::{json, Value};

use crate::instance_lifecycle::Emulator;
use crate::published_catalog_row_set::FIRST_PARTY_IMAGE_IDS;
use crate::published_catalog_text_and_links::{blueprint_catalog, image_of, listing, text};

/// How many operating-system rows the default answer opens with: the published
/// order's Windows block and Linux/Unix block, after which every row is an
/// application image.
///
/// SOURCE: the positions a recorded `GetBlueprints` answer reports (the table in
/// `blueprint_published_positions.rs`, whose last operating system is
/// `centos_stream_9`).
const OPERATING_SYSTEM_ROWS: usize = 16;

/// The application images the published order holds, in that order: the image
/// offered under a page of the AWS product site opens the block, and the
/// Marketplace-listed stacks follow it.
///
/// SOURCE: the blueprint ids a recorded `GetBlueprints` answer reports after the
/// last operating system — the first of them the `app` row published under its
/// own group with a page of the AWS product site, which a replay reported at the
/// first position of this block.
const APPLICATION_BLOCK: &[&str] = &[
    "openclaw_ls_1_0",
    "wordpress",
    "wordpress_ls_1_0",
    "wordpress_multisite",
    "lamp_8_bitnami",
    "nodejs",
    "joomla",
    "drupal",
    "magento",
    "mean",
    "ghost_bitnami",
    "redmine",
    "nginx",
    "django",
    "gitlab",
    "prestashop",
    "cpanel_whm_almalinux",
    "plesk_ubuntu_18_0_35",
];

/// The retired operating-system rows, which only an answer that asks for the
/// inactive entries reports: they sit inside the operating-system block, so they
/// push the application block down by their count in that answer.
///
/// SOURCE: the rows the catalog publishes inactive (`Blueprint$isActive`,
/// "Inactive blueprints are listed to support customers with existing instances
/// but are not necessarily available for launch of new instances").
const RETIRED_ROWS: &[&str] = &["ubuntu_18_04", "debian_10"];

/// One member of the application image that opens the block, and the value the
/// catalog publishes for it.
///
/// SOURCE: the members a replay of a recorded `GetBlueprints` answer reports for
/// this row — `group`, `type`, `platform`, `minPower`, the product's own name, the
/// release of the application it installs and the agreement document published for
/// it — together with the page that answer reports for the position it occupies.
const PUBLISHED_MEMBERS: &[(&str, &str)] = &[
    ("blueprintId", "openclaw_ls_1_0"),
    ("group", "openclaw_ls"),
    ("type", "app"),
    ("platform", "LINUX_UNIX"),
    ("name", "OpenClaw"),
    ("version", "2026.9.6"),
    ("productUrl", "https://aws.amazon.com/lightsail/features/#topic-0"),
    (
        "licenseUrl",
        "https://d25b4yjpexuuj4.cloudfront.net/eula/product/lightsail/lightsail-eula.txt",
    ),
];

/// `Blueprint$minPower` of an application image: the power of the 2 GB plan, the
/// floor an image that installs an application beside the operating system is
/// offered on. Written out here rather than read off the crate, so this suite
/// pins it.
const APPLICATION_MIN_POWER: i64 = 1_000;

/// The ids a `GetBlueprints` walk over `request` reports, in the order it
/// reports them.
async fn reported_ids(emulator: &Emulator, request: Value) -> Vec<String> {
    listing(emulator, "GetBlueprints", "blueprints", request)
        .await
        .iter()
        .map(|image| text(image, "blueprintId"))
        .collect()
}

/// RULE: every application image the service publishes is reported, in the
/// published order, at the position that follows the operating-system block —
/// the answer's Nth entry is the service's Nth image, whichever answer is asked
/// for.
#[tokio::test]
async fn every_published_application_image_is_reported_at_its_published_position() {
    let emulator = Emulator::new();

    // The rows differ along what the rule generalises over: the answer a client
    // picks a launch from, the same answer with the flag spelled out, and the
    // answer that asks for the retired entries too — whose two inactive
    // operating-system rows shift the whole application block down by their
    // count, since they are published inside the block above it.
    let cases: &[(&str, Value, usize)] = &[
        ("the default answer", json!({}), OPERATING_SYSTEM_ROWS),
        (
            "includeInactive=false",
            json!({"includeInactive": false}),
            OPERATING_SYSTEM_ROWS,
        ),
        (
            "includeInactive=true",
            json!({"includeInactive": true}),
            OPERATING_SYSTEM_ROWS + RETIRED_ROWS.len(),
        ),
    ];

    for (case, request, first_application) in cases {
        let reported = reported_ids(&emulator, request.clone()).await;
        for (offset, blueprint_id) in APPLICATION_BLOCK.iter().enumerate() {
            let position = first_application + offset;
            assert_eq!(
                reported.get(position).map(String::as_str),
                Some(*blueprint_id),
                "case {case} position {position}: expected the published image \
                 {blueprint_id:?}, got the ids {reported:?}"
            );
        }
        assert_eq!(
            reported.len(),
            first_application + APPLICATION_BLOCK.len(),
            "case {case}: expected the application block to close the published order, got the \
             ids {reported:?}"
        );
        // And the block holds application images only, whichever answer reports
        // it: an operating-system row is published above it.
        let catalog = listing(&emulator, "GetBlueprints", "blueprints", request.clone()).await;
        for (position, image) in catalog.iter().enumerate().skip(*first_application) {
            assert_eq!(
                text(image, "type"),
                "app",
                "case {case} position {position}: every row of the application block is an \
                 application image, got {image:?}"
            );
        }
    }
}

/// RULE: the row that opens the application block is the image the service
/// publishes there — each of its members the value published for THAT image, and
/// the licence link the agreement document published for it rather than one read
/// off a page that is not a listing.
#[tokio::test]
async fn the_image_opening_the_application_block_reports_its_published_members() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;
    let reported = image_of(&catalog, "openclaw_ls_1_0");

    for (member, published) in PUBLISHED_MEMBERS {
        assert_eq!(
            text(&reported, member).as_str(),
            *published,
            "case {member}: expected the value published for this image, {published:?}, got \
             {reported:?}"
        );
    }
    assert_eq!(
        reported["minPower"].as_i64(),
        Some(APPLICATION_MIN_POWER),
        "case minPower: expected the plan floor an application image is offered on, \
         {APPLICATION_MIN_POWER}, got {reported:?}"
    );
    assert_eq!(
        reported["isActive"].as_bool(),
        Some(true),
        "case isActive: expected an image a new instance can be launched from, got {reported:?}"
    );
    // The page it reports is the first-party image set's: the rows of that set
    // report it and no other row of the catalog does, since a Marketplace-listed
    // image carries its own listing instead.
    let sharing: Vec<String> = catalog
        .iter()
        .filter(|image| image["productUrl"] == reported["productUrl"])
        .map(|image| text(image, "blueprintId"))
        .collect();
    assert!(
        sharing.contains(&"openclaw_ls_1_0".to_string())
            && sharing
                .iter()
                .all(|blueprint_id| FIRST_PARTY_IMAGE_IDS.contains(&blueprint_id.as_str())),
        "case productUrl: the page of the AWS product site is the first-party image set's, so \
         only the images this service publishes itself ({FIRST_PARTY_IMAGE_IDS:?}) report it, got \
         the images {sharing:?}"
    );
}

/// RULE: an image the catalog publishes resolves wherever an id resolves, so the
/// application image that opens the block can be launched and the instance reads
/// back carrying it — the catalog is the set a launch is checked against, not a
/// list that only reads.
#[tokio::test]
async fn the_application_image_opening_the_block_can_be_launched_and_reads_back() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;
    let published = image_of(&catalog, "openclaw_ls_1_0");

    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": ["from-the-application-block"],
                "availabilityZone": "us-east-1a",
                "blueprintId": "openclaw_ls_1_0",
                // A plan at or above this image's published floor.
                "bundleId": "small_3_0",
            }),
        )
        .await;
    let instance = emulator
        .ok(
            "GetInstance",
            json!({"instanceName": "from-the-application-block"}),
        )
        .await["instance"]
        .clone();

    assert_eq!(
        text(&instance, "blueprintId"),
        "openclaw_ls_1_0",
        "case openclaw_ls_1_0: expected the instance to run the requested image, got {instance:?}"
    );
    assert_eq!(
        text(&instance, "blueprintName"),
        text(&published, "name"),
        "case openclaw_ls_1_0: expected the instance to report the name the catalog publishes for \
         this image, got {instance:?}"
    );
}
