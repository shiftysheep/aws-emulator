// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two gates a replication group's ENGINE puts on a request.
//!
//! RULE 1 — a replication group replicates, so the engine it runs has to be one that
//! replicates: `CreateReplicationGroup` "is valid for Valkey and Redis OSS only", and a
//! request naming a cache engine this service DOES run which has no replication is refused
//! as the parameter COMBINATION it is (`InvalidParameterCombination`), with the sentence
//! that states the capability and nothing of the engine the request named. A value naming
//! no cache engine at all stays the bad parameter VALUE it is.
//!
//! RULE 2 — `TransitEncryptionEnabled` is a `BooleanOptional` with no `@required` and no
//! modelled `@default`, and the only default its documentation publishes is "Default:
//! false". An omitted value is therefore that default on every engine line this operation
//! serves — the service makes no demand of its own here — and a stated value is what the
//! group reports.
//!
//! The tests are tables: the rows span the engine value and its letter case, where the
//! engine comes from (the request's own member and the primary cluster the group is built
//! around), the engine version named, and whether the choice is stated and which way — so
//! no single recorded request is what makes them pass.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, with the shared `harness` request builder and XML reader. The expected sentences
//! are written out here on purpose: a test that built them from the same constant the
//! handler reads would pass whatever that constant said.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{
    assert_refusal, params, poll_replication_group_available, poll_until, Emulator, Reply, REGION,
    TEST_NODE_TYPE,
};

/// How ElastiCache refuses a replication group asked to run an engine that does not
/// replicate: wholly fixed text, with nothing of the engine the request named.
const ENGINE_WITHOUT_REPLICATION: &str = "Specified engine does not support replication.";

/// The `TransitEncryptionEnabled` a group reports when the request states none: the one
/// default the member publishes.
const DEFAULTED_TRANSIT_ENCRYPTION: &str = "false";

/// What one engine row expects of the create it sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EngineOutcome {
    /// The group is created.
    Served,
    /// The engine is one this service runs and it has no replication.
    WithoutReplication,
    /// The value names no cache engine at all.
    NotAnEngine,
}

/// One engine row: the `Engine` the create sends, the pairs it sends beside it, and what
/// the service must answer.
struct EngineRow {
    case: &'static str,
    engine: &'static str,
    extra: &'static [(&'static str, &'static str)],
    outcome: EngineOutcome,
}

/// The rows span what the rule generalises over: which engine is named, in which letter
/// case ("this value is stored as a lowercase string", so a name in another case is the
/// same engine), and whether the value names a cache engine of this service at all. The
/// engines come from `Engine`'s own prose — a cluster runs "either Memcached, Valkey or
/// Redis OSS" (`smithy_query(query="doc", shape="CreateCacheClusterMessage",
/// member="Engine")`), of which `CreateReplicationGroup` takes the two that replicate.
const ENGINE_ROWS: &[EngineRow] = &[
    EngineRow {
        case: "the engine this service runs that has no replication",
        engine: "memcached",
        extra: &[],
        outcome: EngineOutcome::WithoutReplication,
    },
    EngineRow {
        case: "that same engine shouted",
        engine: "MEMCACHED",
        extra: &[],
        outcome: EngineOutcome::WithoutReplication,
    },
    EngineRow {
        case: "that same engine in mixed case, with encryption asked for",
        engine: "MemCached",
        extra: &[("TransitEncryptionEnabled", "true")],
        outcome: EngineOutcome::WithoutReplication,
    },
    EngineRow {
        case: "a database engine that is no cache engine",
        engine: "mysql",
        extra: &[],
        outcome: EngineOutcome::NotAnEngine,
    },
    EngineRow {
        case: "a value that names nothing at all",
        engine: "notarealengine",
        extra: &[],
        outcome: EngineOutcome::NotAnEngine,
    },
    EngineRow {
        case: "the default engine of this service",
        engine: "redis",
        extra: &[],
        outcome: EngineOutcome::Served,
    },
    EngineRow {
        case: "that engine in mixed case",
        engine: "ReDiS",
        extra: &[],
        outcome: EngineOutcome::Served,
    },
    EngineRow {
        case: "the other engine that replicates, with the choice stated",
        engine: "valkey",
        extra: &[("TransitEncryptionEnabled", "false")],
        outcome: EngineOutcome::Served,
    },
];

/// `CreateReplicationGroup` for `id` with `extra` beside the members every such create
/// needs.
async fn create_group(emulator: &Emulator, id: &str, extra: &[(&str, &str)]) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a group the engine rule judges"),
        ("CacheNodeType", TEST_NODE_TYPE),
    ]);
    pairs.extend(params(extra));
    emulator.call("CreateReplicationGroup", &pairs).await
}

/// Assert the account holds no replication group under `id`: a refused create must store
/// nothing at all.
async fn assert_no_group(emulator: &Emulator, case: &str, id: &str) {
    let read = emulator
        .call("DescribeReplicationGroups", &params(&[("ReplicationGroupId", id)]))
        .await;
    assert_eq!(
        read.error_code(),
        "ReplicationGroupNotFoundFault",
        "case {case:?}: a refused create must store no group under {id}, got {}",
        read.body
    );
}

#[tokio::test]
async fn an_engine_that_does_not_replicate_states_the_capability_rule() {
    let emulator = Emulator::new();

    for (index, row) in ENGINE_ROWS.iter().enumerate() {
        let case = row.case;
        let id = format!("engine-row-{index}");
        let mut extra = vec![("Engine", row.engine)];
        extra.extend_from_slice(row.extra);
        let answered = create_group(&emulator, &id, &extra).await;

        match row.outcome {
            EngineOutcome::WithoutReplication => {
                assert_refusal(
                    case,
                    &answered,
                    400,
                    "InvalidParameterCombination",
                    ENGINE_WITHOUT_REPLICATION,
                );
                assert_no_group(&emulator, case, &id).await;
            }
            EngineOutcome::NotAnEngine => {
                assert_eq!(
                    (answered.status, answered.error_code()),
                    (400, "InvalidParameterValue"),
                    "case {case:?}: expected 400 InvalidParameterValue, got {} {}",
                    answered.status,
                    answered.body
                );
                assert_ne!(
                    answered.error_message(),
                    ENGINE_WITHOUT_REPLICATION,
                    "case {case:?}: a value that names no engine is not the capability rule, got \
                     {}",
                    answered.body
                );
                assert_no_group(&emulator, case, &id).await;
            }
            EngineOutcome::Served => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: an engine that replicates must be served, got {} {}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.text("Engine"),
                    Some(row.engine.to_ascii_lowercase().as_str()),
                    "case {case:?}: the group must run the engine it named, got {}",
                    answered.body
                );
            }
        }
    }
}

#[tokio::test]
async fn a_modify_to_an_engine_that_does_not_replicate_states_the_same_rule() {
    let emulator = Emulator::new();
    let created = create_group(&emulator, "engine-modify-rg", &[("Engine", "redis")]).await;
    assert_eq!(
        created.status, 200,
        "the group to modify must be created, got {} {}",
        created.status, created.body
    );
    poll_replication_group_available(&emulator, "the group to modify", "engine-modify-rg").await;

    // The same engine values the create judges, judged by the modify: the member is the
    // same member, so the rule is the same rule.
    for (case, engine) in [
        ("memcached", "memcached"),
        ("that engine shouted", "MEMCACHED"),
    ] {
        let refused = emulator
            .call(
                "ModifyReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", "engine-modify-rg"),
                    ("Engine", engine),
                    ("ApplyImmediately", "true"),
                ]),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "InvalidParameterCombination",
            ENGINE_WITHOUT_REPLICATION,
        );
    }

    // The engine that DOES replicate is accepted on the same surface, so the refusals
    // above are the capability rule speaking rather than the modify refusing every engine.
    let accepted = emulator
        .call(
            "ModifyReplicationGroup",
            &params(&[
                ("ReplicationGroupId", "engine-modify-rg"),
                ("Engine", "valkey"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "an engine that replicates must be accepted by the modify, got {} {}",
        accepted.status, accepted.body
    );
}

/// One in-transit encryption row: the pairs the create sends beyond the identifier, and the
/// `TransitEncryptionEnabled` the group it creates must report.
struct ChoiceRow {
    case: &'static str,
    extra: &'static [(&'static str, &'static str)],
    /// The value the created group reports under `TransitEncryptionEnabled` — the stated
    /// one, or the member's published default where the request states none.
    served_as: &'static str,
}

/// The rows span what the rule generalises over: which engine line the group would run, in
/// which letter case, which version of it (the versions `DescribeCacheEngineVersions`
/// offers, from `state::CACHE_ENGINE_VERSIONS`), and whether the choice is stated and which
/// way.
const CHOICE_ROWS: &[ChoiceRow] = &[
    ChoiceRow {
        case: "the engine line whose default the member publishes",
        extra: &[("Engine", "redis")],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "that line in mixed case",
        extra: &[("Engine", "ReDiS")],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "no engine named at all, so the service default",
        extra: &[],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "the other engine line, no version named",
        extra: &[("Engine", "valkey")],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "that line at a recent version",
        extra: &[("Engine", "valkey"), ("EngineVersion", "8.2")],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "that line at its oldest offered version",
        extra: &[("Engine", "valkey"), ("EngineVersion", "7.2")],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "that line named in mixed case",
        extra: &[("Engine", "VaLkEy")],
        served_as: DEFAULTED_TRANSIT_ENCRYPTION,
    },
    ChoiceRow {
        case: "that line with the choice stated as off",
        extra: &[
            ("Engine", "valkey"),
            ("EngineVersion", "8.2"),
            ("TransitEncryptionEnabled", "false"),
        ],
        served_as: "false",
    },
    ChoiceRow {
        case: "that line with the choice stated as on",
        extra: &[
            ("Engine", "valkey"),
            ("EngineVersion", "8.2"),
            ("TransitEncryptionEnabled", "true"),
        ],
        served_as: "true",
    },
];

#[tokio::test]
async fn an_unstated_in_transit_encryption_choice_is_the_published_default() {
    let emulator = Emulator::new();

    for (index, row) in CHOICE_ROWS.iter().enumerate() {
        let case = row.case;
        let id = format!("choice-row-{index}");
        let answered = create_group(&emulator, &id, row.extra).await;

        assert_eq!(
            answered.status, 200,
            "case {case:?}: a create that states the choice or leaves it out must be served, got \
             {} {}",
            answered.status, answered.body
        );
        // And the group really holds it: read back through the describe.
        let read = emulator
            .call(
                "DescribeReplicationGroups",
                &params(&[("ReplicationGroupId", id.as_str())]),
            )
            .await;
        assert_eq!(
            read.text("TransitEncryptionEnabled"),
            Some(row.served_as),
            "case {case:?}: the group must report TransitEncryptionEnabled {}, got {}",
            row.served_as,
            read.body
        );
    }
}

#[tokio::test]
async fn a_group_that_inherits_its_engine_needs_no_choice_either() {
    let emulator = Emulator::new();
    // A cache cluster on the other engine line, which a create can be built around: the
    // group then runs that line without the request naming it.
    let cluster = emulator
        .call(
            "CreateCacheCluster",
            &crate::harness::cluster_create_params(
                "choice-primary",
                &[("Engine", "valkey"), ("NumCacheNodes", "1")],
            ),
        )
        .await;
    assert_eq!(
        cluster.status, 200,
        "the primary cluster must be created, got {} {}",
        cluster.status, cluster.body
    );
    // "must already exist and have a status of available": reached by looking again rather
    // than by waiting a fixed time.
    poll_until(
        &emulator,
        REGION,
        "the primary cluster",
        "the cluster settling at available",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", "choice-primary")]),
        |reply| reply.text("CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
    )
    .await;

    let served = create_group(
        &emulator,
        "inherited-choice-rg",
        &[("PrimaryClusterId", "choice-primary")],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a group that inherits the engine from its primary cluster must be served, got {} {}",
        served.status, served.body
    );
    assert_eq!(
        served.text("Engine"),
        Some(state::ENGINE_VALKEY),
        "the group must run the engine it inherited, got {}",
        served.body
    );
    assert_eq!(
        served.text("TransitEncryptionEnabled"),
        Some(DEFAULTED_TRANSIT_ENCRYPTION),
        "a group that inherits the engine from its primary cluster must report the published \
         default, got {}",
        served.body
    );
}
