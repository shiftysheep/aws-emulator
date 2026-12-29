// SPDX-License-Identifier: CC0-1.0

//! The model's own EXAMPLE of a mapper segment as the completeness check of what this
//! service answers for one.
//!
//! RULE under test: every member the service's own model fills in its example of
//! `ListNetworkMigrationMapperSegments` — the ids of the run, the execution, the definition
//! and the segment, the kind of grouping it is, the names it carries, the logical name the
//! infrastructure code gives it, the checksum of its artifact and the S3 location that
//! artifact sits at, and the instants it was created and last updated at — the listing fills
//! too, so a client written against the documented example finds nothing it showed missing.
//!
//! Source of the member list below:
//! `smithy_query(query="operation",operation="ListNetworkMigrationMapperSegments")` reports
//! one example for this operation, and the segment its output carries fills exactly those
//! members (`scopeTags`, `targetAccount` and `referencedSegments` it does not, which is what a
//! segment nothing has scoped, targeted or linked reports).
//!
//! The run is driven through the router's `dispatch` with the object store MOUNTED beside this
//! service, which is what makes a segment carry an artifact at all; the mapped-run and listing
//! helpers are the ones `network_migration_mapper_segment_artifacts.rs` defines.

use serde_json::Value;

use crate::inventory_import::Imports;
use crate::network_migration_mapper_segment_artifacts::{
    definition_request, mapped_run, member, segments,
};

/// Every member path the model's example of the listing fills for its one segment, a nested
/// structure's members written `<structure>.<member>`.
const EXAMPLE_MEMBERS: [&str; 15] = [
    "jobID",
    "networkMigrationExecutionID",
    "networkMigrationDefinitionID",
    "segmentID",
    "segmentType",
    "name",
    "description",
    "logicalID",
    "checksum.encryptionAlgorithm",
    "checksum.hash",
    "outputS3Configuration.s3Bucket",
    "outputS3Configuration.s3BucketOwner",
    "outputS3Configuration.s3Key",
    "createdAt",
    "updatedAt",
];

/// The member of `item` the path names.
fn member_at<'a>(item: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(item, |value, name| &value[name])
}

/// RULE: a listed mapper segment fills every member the model's own example of the listing
/// fills.
#[tokio::test]
async fn a_listed_segment_fills_every_member_the_models_example_fills() {
    let case = "the model's example of a mapper segment";
    let emulator = Imports::new().await;
    let request = definition_request(
        "mapper-segment-model-example",
        &["dvs-edge"],
        &[("10.52.0.0/18", "10.60.0.0/18")],
    );
    let (definition_id, execution_id) = mapped_run(&emulator, case, &request).await;

    let listed = segments(&emulator, case, &definition_id, &execution_id).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: the run translated one grouping, got {listed:?}"
    );
    let item = &listed[0];
    for path in EXAMPLE_MEMBERS {
        let reported = member_at(item, path);
        assert!(
            !reported.is_null(),
            "case {case:?}: the listing must fill {path:?}, the member the model's own example \
             fills, got {item:?}"
        );
    }
    // The example shows a segment reporting the very execution and definition it belongs to, so
    // the members are read against the run this listing was driven with rather than merely
    // being present.
    assert_eq!(
        (
            member(case, item, "networkMigrationDefinitionID"),
            member(case, item, "networkMigrationExecutionID"),
        ),
        (definition_id.as_str(), execution_id.as_str()),
        "case {case:?}: the segment must name the execution and the definition it belongs to, \
         got {item:?}"
    );
    // The logical name the example writes as `logical-id1` is one a client keys infrastructure
    // code off, so it is read back in the modelled `LogicalID` form rather than merely present.
    let logical = member(case, item, "logicalID");
    assert!(
        logical.starts_with(|character: char| character.is_ascii_alphabetic())
            && logical
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
            && (1..=255).contains(&logical.chars().count()),
        "case {case:?}: expected a logicalID in the modelled form (@length 1..255, @pattern \
         ^[a-zA-Z][a-zA-Z0-9-]*$), got {logical:?}"
    );
}
