// SPDX-License-Identifier: CC0-1.0

//! WHETHER a replication group reports a durability setting at all.
//!
//! RULE: `ReplicationGroup$Durability` ("the durability setting of the replication group") and
//! `ReplicationGroup$EffectiveDurability` are optional members with no default, so a group reports
//! them only once a durability setting EXISTS on it: a create that asked for none makes none, and
//! every read of such a group leaves both members out — member presence is what tells a client
//! whether durability was ever configured, and a read that invents one round-trips into a modify
//! that changes a setting the user never chose. Once a request names `Durability`, the group
//! reports that value and the `EffectiveDurability` it resolves to: the service resolves the
//! `default` setting ("the service determines the effective durability based on the engine version,
//! cluster mode, and other parameters") and every other setting stands for itself.
//!
//! The rows span what the rule generalises over: every value `Durability` accepts
//! (`DURABILITY_VALUES`, the modelled enumeration) plus the create that names none, read
//! back through the create's own answer and through `DescribeReplicationGroups`, and set both ON
//! THE CREATE and by a later `ModifyReplicationGroup` of a group that had none.
//!
//! Every group here is created on the shape a durability setting is offered on — cluster mode
//! enabled, on a node type that carries it — because that is what a create naming the member is
//! held to ([`crate::durability_eligibility`] is that rule's own suite).
//!
//! Every assertion goes over the wire through the production router; nothing reaches into the
//! service's state. Nothing sleeps for a span: a group is waited for by LOOKING AGAIN at its
//! status.

use service_com_amazonaws_elasticache_amazonelasticachev9::ops::types::DURABILITY_VALUES;
use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, poll_replication_group_available, Emulator, Reply};

/// A node type a durability setting is offered on, from `CacheNodeType`'s catalogue: the
/// Graviton memory- and general-purpose families carry it, and every group of this suite runs
/// one so that the member under test can be set at all.
const DURABILITY_NODE_TYPE: &str = "cache.m7g.large";

/// What a group must report for the two members: `None` for a group no durability setting has been
/// made on, and the pair `(Durability, EffectiveDurability)` once one has.
type Reported = Option<(String, String)>;

/// The `EffectiveDurability` the setting `durability` resolves to: `default` is the service's to
/// resolve, and every other setting is its own effective one.
fn effective(durability: &str) -> String {
    match durability == state::DURABILITY_DEFAULT {
        true => state::EFFECTIVE_DURABILITY_ASYNC.to_string(),
        false => durability.to_string(),
    }
}

/// What the read `reply` reports under the two members.
fn reported(reply: &Reply) -> Reported {
    match (
        reply.text("ReplicationGroup/Durability"),
        reply.text("ReplicationGroup/EffectiveDurability"),
    ) {
        (None, None) => None,
        (durability, effective_durability) => Some((
            durability.unwrap_or_default().to_string(),
            effective_durability.unwrap_or_default().to_string(),
        )),
    }
}

/// Create one replication group with `extra` beside the required members, and answer the create's
/// own reply.
async fn create_group(emulator: &Emulator, case: &str, id: &str, extra: &[(&str, &str)]) -> Reply {
    let mut request = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a group of this suite"),
        ("CacheNodeType", DURABILITY_NODE_TYPE),
        ("Engine", "redis"),
        ("ClusterMode", "enabled"),
        ("NumCacheClusters", "1"),
    ]);
    request.extend(params(extra));
    let created = emulator.call("CreateReplicationGroup", &request).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateReplicationGroup must answer 200, got {} {}",
        created.status, created.body
    );
    created
}

#[tokio::test]
async fn a_group_reports_a_durability_setting_only_once_one_has_been_made() {
    let emulator = Emulator::new();

    // The create that asks for NO durability setting, and one create per value the modelled
    // enumeration accepts.
    let mut rows: Vec<(String, String, Option<&str>)> = vec![(
        "a create that names no durability setting".to_string(),
        "durability-none".to_string(),
        None,
    )];
    for value in DURABILITY_VALUES {
        rows.push((
            format!("a create naming Durability={value}"),
            format!("durability-{value}"),
            Some(*value),
        ));
    }

    for (case, id, durability) in &rows {
        let extra: Vec<(&str, &str)> = durability
            .map(|value| vec![("Durability", value)])
            .unwrap_or_default();
        let created = create_group(&emulator, case, id, &extra).await;
        let expected: Reported = durability.map(|value| (value.to_string(), effective(value)));

        // The create's own answer, and every later read of the group, report the same thing.
        assert_eq!(
            reported(&created),
            expected,
            "case {case:?}: CreateReplicationGroup must report {expected:?}, got {}",
            created.body
        );
        let settled = poll_replication_group_available(&emulator, case, id).await;
        assert_eq!(
            reported(&settled),
            expected,
            "case {case:?}: DescribeReplicationGroups must report {expected:?}, got {}",
            settled.body
        );
    }
}

#[tokio::test]
async fn a_modify_makes_the_setting_a_group_had_none_of() {
    let emulator = Emulator::new();
    let case = "a group created with no durability setting, then modified";
    let id = "durability-modified";
    create_group(&emulator, case, id, &[]).await;
    let settled = poll_replication_group_available(&emulator, case, id).await;
    assert_eq!(
        reported(&settled),
        None,
        "case {case:?}: a group created with no durability setting reports neither member, got {}",
        settled.body
    );

    // Every value a modify may name, in turn: the group reports the setting it was last given and
    // the effective durability that setting resolves to.
    for value in DURABILITY_VALUES {
        let modified = emulator
            .call(
                "ModifyReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", id),
                    ("ApplyImmediately", "true"),
                    ("Durability", value),
                ]),
            )
            .await;
        assert_eq!(
            modified.status, 200,
            "case {case:?}: ModifyReplicationGroup(Durability={value}) must answer 200, got {} {}",
            modified.status, modified.body
        );
        let expected = Some((value.to_string(), effective(value)));
        assert_eq!(
            reported(&modified),
            expected,
            "case {case:?}: the modify must report {expected:?} for Durability={value}, got {}",
            modified.body
        );
        let read = poll_replication_group_available(&emulator, case, id).await;
        assert_eq!(
            reported(&read),
            expected,
            "case {case:?}: a read after the modify must report {expected:?}, got {}",
            read.body
        );
    }
}
