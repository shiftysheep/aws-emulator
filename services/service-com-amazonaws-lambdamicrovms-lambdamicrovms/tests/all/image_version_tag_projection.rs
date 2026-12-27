// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what ONE row of a MicroVM image's version listing projects for the
//! version it describes, driven over the same router the emulator boots.
//!
//! RULE: a row is the projection of ONE stored version record, so each of the two members
//! a client reads ownership and launch eligibility from comes from that version alone:
//! `tags` are "Key-value pairs associated with the version" — the pairs recorded for THAT
//! version when it was minted, the member left out entirely for a version that was given
//! none — and `status` is "the availability status of the version"
//! (`smithy_query(query="shape", shape="MicrovmImageVersionSummary")`). Neither member
//! moves because something happened to ANOTHER version of the image: building a further
//! generation and publishing a generation's availability each write the record they are
//! about, so rows of one listing differ from one another exactly as the versions they
//! describe do, and each row agrees with that version's own read.
//!
//! Each test states that rule and exercises it over a SET of inputs: the rows of the table
//! are the writes an image takes — a further build, a publication of each generation, in
//! each availability — and after every one of them every generation is asserted. The wire
//! harness (`emulator`, `call`, `image_body`, `poll_until`, …) is the one
//! `microvm_lifecycle` owns, the version read and the publication are
//! `base_image_release_as_of`'s, the version listing is `image_version_listing`'s, and the
//! tag-set assertions over an image's own read paths are `image_version_tag_isolation`'s
//! concern.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    FIRST_IMAGE_VERSION, VERSION_STATUS_ACTIVE, VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{
    get_version, poll_until_updatable, update_image, update_version_status,
};
use crate::image_version_availability_scope::poll_until_built;
use crate::image_version_listing::list_versions;
use crate::microvm_lifecycle::{call, emulator, image_body};
use crate::resource_tagging::tag_map;

/// What one generation's row and read must report: its availability, and the pairs
/// recorded for it (`Value::Null` for a generation that was given none, which is the
/// member left out of the body).
type Expectation<'a> = (&'a str, &'a str, Value);

/// One row of the table below: what a failing assertion calls it, the publication it makes
/// (the version addressed and the availability published, `None` for the row that only
/// asserts what the builds left), and what every generation must report afterwards.
type ProjectionRow<'a> = (&'a str, Option<(&'a str, &'a str)>, Vec<Expectation<'a>>);

/// Assert that every generation in `expectations` reports the availability and the pairs
/// that row expects — through the version's own read AND through its listing row, which
/// must be the same projection of the same record.
async fn assert_generations(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    expectations: &[Expectation<'_>],
) {
    let (status, listing) = list_versions(router, identifier, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the version listing of {identifier} got {status} {listing}"
    );
    let rows = listing["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is a list, got {listing}"))
        .clone();

    for (image_version, expected_status, expected_tags) in expectations {
        let (status, read) = get_version(router, identifier, image_version).await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading version {image_version} got {status} {read}"
        );
        assert_eq!(
            read["status"].as_str(),
            Some(*expected_status),
            "case {case:?}: version {image_version} reports the availability published for it \
             ({expected_status}), got {:?}",
            read["status"]
        );
        assert_eq!(
            read["tags"], *expected_tags,
            "case {case:?}: version {image_version} reports the pairs recorded for it \
             ({expected_tags}), got {:?}",
            read["tags"]
        );
        if expected_tags.is_null() {
            // Left OUT of the body, which indexing alone cannot tell from a written null.
            assert!(
                read.get("tags").is_none(),
                "case {case:?}: a version given no pair leaves the member unwritten, got {read}"
            );
        }

        let row = rows
            .iter()
            .find(|row| row["imageVersion"] == json!(image_version))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing holds a row for version {image_version}")
            });
        assert_eq!(
            row, &read,
            "case {case:?}: the row for version {image_version} is that version's own record, \
             got {row} and {read}"
        );
    }
}

/// RULE: each row of a version listing projects the record of the version it describes, so
/// a further build and a status publication move the availability and the pairs of the
/// version they are about and of no other — rows of one image therefore carry different
/// availabilities and different tag sets from one another.
#[tokio::test]
async fn each_row_projects_the_availability_and_pairs_of_its_own_version() {
    let router = emulator();

    let setup = "an image created with pairs, then given a second generation";
    let name = "row-projection";
    // The create carries pairs, so the generation it mints has them recorded for it; the
    // update carries no `tags` input at all, so the generation it mints was given none.
    let created_pairs = tag_map(&[("team", "platform"), ("tier", "gold")]);
    let (status, created) = call(
        &router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(
            name,
            json!({"tags": created_pairs.clone()}),
        )),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {setup:?}: creating {name:?} expected 201, got {status} {created}"
    );
    let first = created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string();
    poll_until_built(&router, setup, name, &first).await;

    poll_until_updatable(&router, name, setup).await;
    let (status, updated) = update_image(&router, name, name, json!({})).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: minting a second generation expected 200, got {status} {updated}"
    );
    let second = updated["imageVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_ne!(
        second, first,
        "case {setup:?}: the update mints a further generation, got {updated}"
    );
    poll_until_built(&router, setup, name, &second).await;

    // Rows are the writes the image then takes — each a publication addressed at ONE
    // generation — with what BOTH generations must report afterwards. The first row is the
    // state the two builds alone left: the generation the create minted keeps its pairs and
    // its availability while a further generation is built on top of it.
    let rows: Vec<ProjectionRow<'_>> = vec![
        (
            "both generations built, nothing published",
            None,
            vec![
                (first.as_str(), VERSION_STATUS_ACTIVE, created_pairs.clone()),
                (second.as_str(), VERSION_STATUS_ACTIVE, Value::Null),
            ],
        ),
        (
            "the generation the create minted is blocked",
            Some((first.as_str(), VERSION_STATUS_INACTIVE)),
            vec![
                (
                    first.as_str(),
                    VERSION_STATUS_INACTIVE,
                    created_pairs.clone(),
                ),
                (second.as_str(), VERSION_STATUS_ACTIVE, Value::Null),
            ],
        ),
        (
            "the generation the update minted is blocked too",
            Some((second.as_str(), VERSION_STATUS_INACTIVE)),
            vec![
                (
                    first.as_str(),
                    VERSION_STATUS_INACTIVE,
                    created_pairs.clone(),
                ),
                (second.as_str(), VERSION_STATUS_INACTIVE, Value::Null),
            ],
        ),
        (
            "the generation the create minted is published active again",
            Some((first.as_str(), VERSION_STATUS_ACTIVE)),
            vec![
                (first.as_str(), VERSION_STATUS_ACTIVE, created_pairs.clone()),
                (second.as_str(), VERSION_STATUS_INACTIVE, Value::Null),
            ],
        ),
        (
            "both generations are launchable at once",
            Some((second.as_str(), VERSION_STATUS_ACTIVE)),
            vec![
                (first.as_str(), VERSION_STATUS_ACTIVE, created_pairs.clone()),
                (second.as_str(), VERSION_STATUS_ACTIVE, Value::Null),
            ],
        ),
    ];

    for (case, published, expectations) in rows {
        if let Some((image_version, status_asked)) = published {
            let (status, answer) =
                update_version_status(&router, name, image_version, status_asked).await;
            assert_eq!(
                status, 200,
                "case {case:?}: publishing {status_asked} for {image_version} expected 200, got \
                 {status} {answer}"
            );
            // The publication answers with the same projection of the same record, so it
            // reports that version's own pairs too.
            let expected_tags = expectations
                .iter()
                .find(|(version, _, _)| *version == image_version)
                .map(|(_, _, tags)| tags.clone())
                .unwrap_or(Value::Null);
            assert_eq!(
                answer["tags"], expected_tags,
                "case {case:?}: the publication reports version {image_version}'s own pairs \
                 ({expected_tags}), got {:?}",
                answer["tags"]
            );
        }
        assert_generations(&router, case, name, &expectations).await;
    }
}
