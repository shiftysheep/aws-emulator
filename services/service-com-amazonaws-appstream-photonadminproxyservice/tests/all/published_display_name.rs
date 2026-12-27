// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the text a published image is DISPLAYED under
//! (`Image$DisplayName`, "The image name to display").
//!
//! The rule under test: the name to display for a published image is the display text the
//! catalog publishes with that image, carried per image and never rendered from the name
//! the image is addressed by. AWS publishes its operating-system base images under their
//! own names and displays them by those names; the image it ships applications on is
//! published under a dated name of its own and displayed under the catalog's display text
//! for it, which carries no publication date. Because the text is published with the image,
//! it is the same for every publication of that image, in every Region, and whichever form
//! of the read reports it.
//!
//! Every case drives the real awsJson1_1 front door through the shared
//! [`Emulator`](crate::stack_fleet_lifecycle::Emulator) harness, over a TABLE of rows: the
//! Region the request is signed for, the form of the read, and every row of the catalog.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::images::{describe, is_sample_image, published_display_name, published_image_arn, walk};
use crate::stack_fleet_lifecycle::Emulator;

/// The `DisplayName` one reported image states.
fn displayed(case: &str, image: &Value) -> String {
    image["DisplayName"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: every image states a DisplayName, got {image}"))
        .to_string()
}

/// The `Name` one reported image states.
fn name_of(case: &str, image: &Value) -> String {
    image["Name"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: every image states a Name, got {image}"))
        .to_string()
}

#[tokio::test]
async fn every_published_image_reports_the_display_text_its_catalog_entry_publishes() {
    // Rows: the Region the request is signed for, and within each of them every row of the
    // catalog — the families, their accelerated lines, their publications and the image
    // that ships applications. The catalog is published to every Region, so the display
    // text of a row does not vary with the Region the read is signed for.
    let mut sample_texts: BTreeSet<String> = BTreeSet::new();
    let mut base_images = 0_usize;
    let mut sample_rows = 0_usize;
    for region in ["us-west-2", "eu-west-1", "ap-southeast-2"] {
        let emulator = Emulator::in_region(region);
        let images = walk(&emulator, "the whole catalog", json!({})).await;
        assert!(
            images.len() > 1,
            "case {region:?}: the catalog publishes base images, got {}",
            images.len()
        );
        for image in &images {
            let case = format!("{region} {}", name_of(region, image));
            let name = name_of(&case, image);
            let text = displayed(&case, image);
            // `Image$DisplayName` is a String of @length min 1
            // (`smithy_query(query="shape", shape="Image")`), so a row never states an
            // empty one.
            assert!(
                !text.is_empty(),
                "case {case:?}: expected a display text of at least one character, got \
                 {image}"
            );
            assert_eq!(
                text,
                published_display_name(&name),
                "case {case:?}: expected the display text the catalog publishes for the \
                 image, got {text:?}"
            );
            if is_sample_image(&name) {
                sample_rows += 1;
                sample_texts.insert(text.clone());
                assert_ne!(
                    text, name,
                    "case {case:?}: the display text is published with the image and is not \
                     the dated name it is addressed by, got {text:?}"
                );
                assert!(
                    !text.chars().any(|character| character.is_ascii_digit()),
                    "case {case:?}: the published display text carries no publication date, \
                     got {text:?}"
                );
            } else {
                base_images += 1;
            }
        }
    }
    assert!(
        base_images > 0,
        "case \"the published catalog\": the catalog publishes operating-system base \
         images, got none"
    );
    assert!(
        sample_rows > 1,
        "case \"the published catalog\": more than one publication of the image that ships \
         applications is published, got {sample_rows}"
    );
    assert_eq!(
        sample_texts.len(),
        1,
        "case \"the published display text\": every publication of one published image is \
         displayed under the one text its catalog entry publishes, got {sample_texts:?}"
    );
}

#[tokio::test]
async fn every_form_of_the_read_reports_the_published_display_text() {
    let region = "us-east-1";
    let emulator = Emulator::in_region(region);

    // The row whose display text differs from its name, picked from the catalog rather
    // than written down, so the case follows the catalog the emulator ships.
    let catalog = walk(&emulator, "the whole catalog", json!({})).await;
    let sample = catalog
        .iter()
        .map(|image| name_of("the whole catalog", image))
        .find(|name| is_sample_image(name))
        .expect("the catalog publishes the image that ships applications");
    let base = catalog
        .iter()
        .map(|image| name_of("the whole catalog", image))
        .find(|name| !is_sample_image(name))
        .expect("the catalog publishes operating-system base images");

    // Rows: each of those two images addressed by every form of this read that can select
    // one image — by name, by the ARN the catalog reports and by the visibility a published
    // image carries. The display text belongs to the record, so every form reports it.
    for name in [sample, base] {
        let expected = published_display_name(&name);
        let rows: Vec<(String, Value)> = vec![
            (format!("Names [{name:?}]"), json!({ "Names": [name.clone()] })),
            (
                format!("Arns [{name:?}]"),
                json!({ "Arns": [published_image_arn(region, &name)] }),
            ),
            (
                format!("Names [{name:?}] of PUBLIC"),
                json!({ "Names": [name.clone()], "Type": "PUBLIC" }),
            ),
        ];
        for (case, request) in rows {
            let (images, _) = describe(&emulator, &case, request).await;
            assert_eq!(
                images.len(),
                1,
                "case {case:?}: expected exactly the image addressed, got {images:?}"
            );
            assert_eq!(
                displayed(&case, &images[0]),
                expected,
                "case {case:?}: expected the display text {expected:?} the catalog \
                 publishes, got {:?}",
                images[0]
            );
        }
    }
}
