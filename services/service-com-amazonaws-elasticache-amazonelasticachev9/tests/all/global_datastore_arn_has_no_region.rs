// SPDX-License-Identifier: CC0-1.0

//! The ARN of a Global datastore: a GLOBAL resource's, with no Region in it.
//!
//! RULE: a Global datastore spans Regions, so it is a global resource and the Region field of
//! its ARN is EMPTY — `arn:<partition>:elasticache::<account>:globalreplicationgroup:<id>` — the
//! way every global AWS resource's ARN is written. The value is the datastore's own, so the
//! create and every later read report the same one, and it is the value the tagging operations
//! resolve the datastore BY: a client that takes the ARN out of the create and tags with it
//! reaches the datastore it just made.
//!
//! The rows span what the rule generalises over: the Region the create is ADDRESSED to (which
//! decides the prefix of the generated id and nothing about the ARN) and the suffix the id
//! carries. A regional resource of the same service is read beside them, because the rule is
//! that the Region field is empty for this kind and filled for the others — a test that only
//! looked at the datastore would pass an emulator that dropped the Region everywhere.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts,
//! and nothing sleeps for a span: the primary the datastore is built around is settled through
//! the store the handlers read.

use crate::harness::{params, settle_pending_changes, Emulator, Reply};

/// One row: where the create is addressed and what it names.
struct Row {
    case: &'static str,
    /// The Region the two creates are addressed to.
    region: &'static str,
    /// The primary replication group the datastore is built around.
    primary: &'static str,
    /// `GlobalReplicationGroupIdSuffix`.
    suffix: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a datastore created in the suite's own Region",
        region: "us-east-1",
        primary: "global-arn-primary-east",
        suffix: "arn-east",
    },
    Row {
        case: "a datastore created in another Region",
        region: "eu-west-1",
        primary: "global-arn-primary-west",
        suffix: "arn-west",
    },
    Row {
        case: "another suffix in the same Region",
        region: "eu-west-1",
        primary: "global-arn-primary-west-two",
        suffix: "arn-west-again",
    },
];

/// Create the primary of `row` in its Region and settle it at `available`, which is the state a
/// datastore can be built around.
async fn create_primary(emulator: &Emulator, row: &Row) {
    let created = emulator
        .call_in(
            row.region,
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", row.primary),
                ("ReplicationGroupDescription", "a primary of this suite"),
                // A Global datastore is not offered on the burstable node families, so
                // every primary of this suite runs one that carries it.
                ("CacheNodeType", "cache.m5.large"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the primary must be creatable, got {} {}",
        row.case, created.status, created.body
    );
    settle_pending_changes(emulator);
}

/// Mint the Global datastore of `row`.
async fn create_datastore(emulator: &Emulator, row: &Row) -> Reply {
    emulator
        .call_in(
            row.region,
            "CreateGlobalReplicationGroup",
            &params(&[
                ("GlobalReplicationGroupIdSuffix", row.suffix),
                ("PrimaryReplicationGroupId", row.primary),
            ]),
        )
        .await
}

#[tokio::test]
async fn a_global_datastores_arn_carries_no_region_and_is_what_tagging_resolves() {
    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();

    for row in ROWS {
        create_primary(&emulator, row).await;
        let created = create_datastore(&emulator, row).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateGlobalReplicationGroup must answer 200, got {} {}",
            row.case, created.status, created.body
        );
        let id = created
            .text("GlobalReplicationGroupId")
            .unwrap_or_default()
            .to_string();
        let arn = created.text("ARN").unwrap_or_default().to_string();
        assert_eq!(
            arn,
            format!("arn:aws:elasticache::{account}:globalreplicationgroup:{id}"),
            "case {:?}: expected the ARN of a global resource, got {arn:?} in {}",
            row.case,
            created.body
        );
        // The Region field is the fourth, and it is empty: stated over the ARN's own fields so
        // the row says WHICH part of the form carries nothing, not merely that one spelling
        // matched.
        let fields: Vec<&str> = arn.split(':').collect();
        assert_eq!(
            fields.len(),
            7,
            "case {:?}: an ARN has seven fields, got {arn:?}",
            row.case
        );
        assert_eq!(
            fields[3], "",
            "case {:?}: the Region field of a global resource's ARN is empty, got {:?} in {arn:?}",
            row.case, fields[3]
        );

        // The same value comes back from the read, so a client that stored the ARN and one that
        // reads the datastore back agree about it.
        let described = emulator
            .call_in(
                row.region,
                "DescribeGlobalReplicationGroups",
                &params(&[("GlobalReplicationGroupId", id.as_str())]),
            )
            .await;
        assert_eq!(
            (described.status, described.text("ARN")),
            (200, Some(arn.as_str())),
            "case {:?}: the read must report the same ARN, got {}",
            row.case,
            described.body
        );

        // And the ARN is what the tagging operations resolve the datastore by: a tag written
        // through it reads back through it.
        let tagged = emulator
            .call_in(
                row.region,
                "AddTagsToResource",
                &params(&[
                    ("ResourceName", arn.as_str()),
                    ("Tags.member.1.Key", "team"),
                    ("Tags.member.1.Value", "orders"),
                ]),
            )
            .await;
        assert_eq!(
            tagged.status, 200,
            "case {:?}: the datastore's own ARN must be a resource the tagging operations \
             resolve, got {} {}",
            row.case, tagged.status, tagged.body
        );
        let listed = emulator
            .call_in(
                row.region,
                "ListTagsForResource",
                &params(&[("ResourceName", arn.as_str())]),
            )
            .await;
        assert_eq!(
            (listed.status, listed.text("Key"), listed.text("Value")),
            (200, Some("team"), Some("orders")),
            "case {:?}: the tag written through the ARN must read back through it, got {}",
            row.case,
            listed.body
        );
    }
}

#[tokio::test]
async fn a_regional_resource_of_this_service_still_names_its_region() {
    let emulator = Emulator::new();
    // The other half of the rule: only the GLOBAL kind drops the Region. A replication group
    // lives in one Region and its ARN names it, so an emulator that dropped the field
    // everywhere fails here.
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", "regional-arn-group"),
                ("ReplicationGroupDescription", "a regional resource"),
                ("CacheNodeType", "cache.t3.micro"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the replication group must be creatable, got {} {}",
        created.status, created.body
    );
    let arn = created.text("ARN").unwrap_or_default();
    assert_eq!(
        arn,
        format!(
            "arn:aws:elasticache:{}:{}:replicationgroup:regional-arn-group",
            crate::harness::REGION,
            ::engine::emulator_account_id()
        ),
        "a regional resource's ARN must name its Region, got {arn:?} in {}",
        created.body
    );
}
