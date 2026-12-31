// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for tags made on a replication group reaching its MEMBER CLUSTERS.
//!
//! RULE: a replication group's tags are its member clusters' tags — which is why the `Tags`
//! a create carries are answered by `ListTagsForResource` on each member cluster's ARN — so a
//! tag change made through the group's ARN follows onto every member: a key
//! `AddTagsToResource` adds appears on the members (the tags they already carry stay), and a
//! key `RemoveTagsFromResource` takes off leaves them (the others stay). Nothing else travels
//! that way: the member's own tags and the tags of other resources are left where they are.
//!
//! The rows span what the rule generalises over: the number of member clusters and how the
//! group is partitioned (one shard with replicas, and several shards), the tag change made
//! (an add that is new, an add that re-values a key the resource already carries, and a
//! remove) and the tag set each member carries beside the group's.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, through the three tagging operations a client uses, and the ARNs are the ones the
//! service itself minted. Nothing sleeps for a span: a group is waited for by LOOKING AGAIN
//! at its status.

use crate::harness::{params, poll_replication_group_available, Emulator, Reply};
use crate::resource_tags::{add_tags, list_tags, remove_tags};

/// The tags, as `(Key, Value)` pairs, that `reply` reports.
fn reported_tags(reply: &Reply) -> Vec<(String, String)> {
    let keys = reply.all("Tag/Key");
    let values = reply.all("Tag/Value");
    keys.into_iter()
        .zip(values)
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// Assert `arn` carries exactly `expected`, in that order.
async fn assert_tags(emulator: &Emulator, case: &str, what: &str, arn: &str, expected: &[(&str, &str)]) {
    let reply = list_tags(emulator, arn).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?} ({what}): ListTagsForResource must answer 200, got {} {}",
        reply.status, reply.body
    );
    let actual = reported_tags(&reply);
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    assert_eq!(
        actual, expected,
        "case {case:?} ({what}): expected tags {expected:?}, got {actual:?} in {}",
        reply.body
    );
}

/// One topology row: the case, the group's id, the members the create carries beside the
/// shared ones, and the member cluster ids the group is made of.
struct TopologyRow {
    case: &'static str,
    id: &'static str,
    extra: &'static [(&'static str, &'static str)],
    members: &'static [&'static str],
}

/// The topologies a replication group's members are minted in: a cluster mode disabled group
/// numbers its members after the group, and a cluster mode enabled one numbers them per shard.
const TOPOLOGY_ROWS: &[TopologyRow] = &[
    TopologyRow {
        case: "a group of one primary",
        id: "tagfan-single",
        extra: &[("NumCacheClusters", "1")],
        members: &["tagfan-single-001"],
    },
    TopologyRow {
        case: "a group of a primary and a replica",
        id: "tagfan-replica",
        extra: &[("NumCacheClusters", "2")],
        members: &["tagfan-replica-001", "tagfan-replica-002"],
    },
    TopologyRow {
        case: "a group whose keyspace is partitioned across shards",
        id: "tagfan-sharded",
        extra: &[("NumNodeGroups", "2"), ("ReplicasPerNodeGroup", "1")],
        members: &[
            "tagfan-sharded-0001-001",
            "tagfan-sharded-0001-002",
            "tagfan-sharded-0002-001",
            "tagfan-sharded-0002-002",
        ],
    },
];

/// The ARN `DescribeCacheClusters` reports for the member cluster `id`.
async fn member_arn(emulator: &Emulator, case: &str, id: &str) -> String {
    let read = emulator
        .call(
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", id)]),
        )
        .await;
    read.text("ARN")
        .unwrap_or_else(|| {
            panic!("case {case:?}: the member cluster {id} must report an ARN, got {}", read.body)
        })
        .to_string()
}

#[tokio::test]
async fn a_tag_change_on_the_group_follows_onto_every_member_cluster() {
    let emulator = Emulator::new();

    for row in TOPOLOGY_ROWS {
        let case = row.case;
        // The group is created with tags of its own, which is the state every change below
        // is made against.
        let mut request = params(&[
            ("ReplicationGroupId", row.id),
            ("ReplicationGroupDescription", "a tag fan-out row"),
            ("CacheNodeType", "cache.t3.micro"),
            ("Engine", "redis"),
            ("Tags.Tag.1.Key", "costcenter"),
            ("Tags.Tag.1.Value", "finance"),
            ("Tags.Tag.2.Key", "team"),
            ("Tags.Tag.2.Value", "caching"),
        ]);
        request.extend(params(row.extra));
        let created = emulator.call("CreateReplicationGroup", &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must answer 200, got {} {}",
            created.status, created.body
        );
        let group_arn = created
            .text("ARN")
            .unwrap_or_else(|| panic!("case {case:?}: the create must report an ARN"))
            .to_string();
        poll_replication_group_available(&emulator, case, row.id).await;

        // The create's own tags are on the group and on every member.
        let at_create = [("costcenter", "finance"), ("team", "caching")];
        assert_tags(&emulator, case, "the group at create", &group_arn, &at_create).await;
        let mut members = Vec::new();
        for id in row.members {
            let arn = member_arn(&emulator, case, id).await;
            assert_tags(&emulator, case, id, &arn, &at_create).await;
            members.push((*id, arn));
        }

        // A key ADDED on the group's ARN reaches every member, and the tags they already
        // carry stay.
        let added = add_tags(&emulator, &group_arn, &[("project", Some("atlas"))]).await;
        assert_eq!(
            added.status, 200,
            "case {case:?}: AddTagsToResource must answer 200, got {} {}",
            added.status, added.body
        );
        let after_add = [
            ("costcenter", "finance"),
            ("team", "caching"),
            ("project", "atlas"),
        ];
        assert_tags(&emulator, case, "the group after the add", &group_arn, &after_add).await;
        for (id, arn) in &members {
            assert_tags(&emulator, case, id, arn, &after_add).await;
        }

        // A key RE-VALUED on the group's ARN is re-valued on every member, in place.
        let revalued = add_tags(&emulator, &group_arn, &[("team", Some("platform"))]).await;
        assert_eq!(
            revalued.status, 200,
            "case {case:?}: the re-valuing add must answer 200, got {} {}",
            revalued.status, revalued.body
        );
        let after_revalue = [
            ("costcenter", "finance"),
            ("team", "platform"),
            ("project", "atlas"),
        ];
        for (id, arn) in &members {
            assert_tags(&emulator, case, id, arn, &after_revalue).await;
        }

        // A key REMOVED on the group's ARN leaves every member, and the others stay.
        let removed = remove_tags(&emulator, &group_arn, &["costcenter"]).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: RemoveTagsFromResource must answer 200, got {} {}",
            removed.status, removed.body
        );
        let after_remove = [("team", "platform"), ("project", "atlas")];
        assert_tags(
            &emulator,
            case,
            "the group after the remove",
            &group_arn,
            &after_remove,
        )
        .await;
        for (id, arn) in &members {
            assert_tags(&emulator, case, id, arn, &after_remove).await;
        }
    }
}

#[tokio::test]
async fn a_members_own_tags_are_not_swept_away_by_the_groups() {
    // The CHANGE follows, not the group's whole tag set: a tag a caller put on the member's
    // own ARN is still there after a change made through the group, and a resource outside
    // the group is untouched by either.
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", "tagfan-own"),
                ("ReplicationGroupDescription", "a group with a tagged member"),
                ("CacheNodeType", "cache.t3.micro"),
                ("Engine", "redis"),
                ("NumCacheClusters", "1"),
                ("Tags.Tag.1.Key", "costcenter"),
                ("Tags.Tag.1.Value", "finance"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the group must be created, got {} {}",
        created.status, created.body
    );
    let group_arn = created
        .text("ARN")
        .expect("the create must report an ARN")
        .to_string();
    poll_replication_group_available(&emulator, "a tagged member", "tagfan-own").await;
    let member = member_arn(&emulator, "a tagged member", "tagfan-own-001").await;

    // A standalone cluster of its own, to show the fan-out reaches the group's members only.
    let standalone = emulator
        .call(
            "CreateCacheCluster",
            &crate::harness::cluster_create_params("tagfan-outsider", &[("NumCacheNodes", "1")]),
        )
        .await;
    assert_eq!(
        standalone.status, 200,
        "the standalone cluster must be created, got {} {}",
        standalone.status, standalone.body
    );
    let outsider = standalone
        .text("ARN")
        .expect("the cluster create must report an ARN")
        .to_string();

    let tagged = add_tags(&emulator, &member, &[("owner", Some("the member"))]).await;
    assert_eq!(
        tagged.status, 200,
        "the member's own tag must be accepted, got {} {}",
        tagged.status, tagged.body
    );

    let added = add_tags(&emulator, &group_arn, &[("project", Some("atlas"))]).await;
    assert_eq!(
        added.status, 200,
        "the group's tag must be accepted, got {} {}",
        added.status, added.body
    );
    assert_tags(
        &emulator,
        "a tagged member",
        "the member cluster",
        &member,
        &[
            ("costcenter", "finance"),
            ("owner", "the member"),
            ("project", "atlas"),
        ],
    )
    .await;
    assert_tags(
        &emulator,
        "a tagged member",
        "the standalone cluster",
        &outsider,
        &[],
    )
    .await;

    // The removal is the same: it takes the key off the members and leaves everything else.
    let removed = remove_tags(&emulator, &group_arn, &["costcenter"]).await;
    assert_eq!(
        removed.status, 200,
        "the removal must be accepted, got {} {}",
        removed.status, removed.body
    );
    assert_tags(
        &emulator,
        "a tagged member",
        "the member cluster",
        &member,
        &[("owner", "the member"), ("project", "atlas")],
    )
    .await;
}
