// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for three member COMBINATIONS `CreateReplicationGroup` judges.
//!
//! RULE 1 — an `AuthToken` is access control by password, and `TransitEncryptionMode`
//! `preferred` is the migration step in which a client may still connect in clear text, so
//! the two cannot hold together: such a create is refused `InvalidParameterCombination`
//! (HTTP 400) and nothing is created. The same token in the `required` mode is served, and a
//! token that breaks the password rule is still the bad VALUE it is.
//!
//! RULE 2 — cluster mode IS a cache parameter group's `cluster-enabled` parameter, and a
//! group's parameters are its FAMILY's: a create that names a parameter group is refused
//! `InvalidParameterCombination` when that group is of another family than the engine
//! version it asks for, and — for a group of the right family — when the group does not turn
//! cluster mode on while the create asks for it. The identical create is served once the
//! parameter it names is set, and the member clusters then report that group.
//!
//! RULE 3 — `TransitEncryptionEnabled` is optional with no `@required` and no `@default`, so
//! a create that leaves it out is NOT refused for it: a request at the shape bounds reaches
//! the resources it names, and a `CacheSubnetGroupName` the account holds no group for is
//! answered with the modelled `CacheSubnetGroupNotFoundFault`.
//!
//! The tables span what each rule generalises over: the transit mode and the token's length
//! and letter case, the parameter group's family and the value it holds for the cluster-mode
//! parameter, and the counts a request may ask for at each end of their published bounds.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. The expected sentences are written out here on purpose: a test that built them
//! from the same constant the handler reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, poll_replication_group_available, Emulator, Reply};

/// How ElastiCache refuses the migration transit mode on a cache with access control.
const PREFERRED_WITH_ACCESS_CONTROL: &str =
    "Transit encryption preferred is not supported with access control enabled clusters.";

/// How ElastiCache refuses a password that breaks the `AuthToken` rule.
const INVALID_AUTH_TOKEN: &str = "Invalid AuthToken provided.";

/// How ElastiCache refuses a cluster mode enabled create whose parameter group does not turn
/// cluster mode on.
const CLUSTER_ENABLED_MUST_BE_YES: &str = "The cluster-enabled parameter must also be set to 'yes'.";

/// A password that satisfies every documented `AuthToken` constraint: printable ASCII, at
/// least 16 and at most 128 characters, none of them reserved.
const GOOD_TOKEN: &str = "a-password-of-the-right-length";

/// `CreateReplicationGroup` for `id` with `extra` beside the members every such create needs.
async fn create_group(emulator: &Emulator, id: &str, extra: &[(&str, &str)]) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a combination row"),
        ("CacheNodeType", "cache.t4g.micro"),
        ("Engine", "valkey"),
    ]);
    pairs.extend(params(extra));
    emulator.call("CreateReplicationGroup", &pairs).await
}

/// Assert the account holds no replication group under `id`.
async fn assert_no_group(emulator: &Emulator, case: &str, id: &str) {
    let read = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    assert_eq!(
        read.error_code(),
        "ReplicationGroupNotFoundFault",
        "case {case:?}: a refused create must store no group under {id}, got {}",
        read.body
    );
}

/// What one access-control row expects of its create.
enum TokenOutcome {
    /// The group is created, reporting this `TransitEncryptionMode`.
    Served(&'static str),
    /// 400 `InvalidParameterCombination` carrying [`PREFERRED_WITH_ACCESS_CONTROL`].
    Combination,
    /// 400 `InvalidParameterValue` carrying [`INVALID_AUTH_TOKEN`].
    BadToken,
}

/// One access-control row: the case name, the pairs the create carries beside the shared
/// ones, and what the service must answer.
type TokenRow = (&'static str, &'static [(&'static str, &'static str)], TokenOutcome);

#[tokio::test]
async fn the_migration_transit_mode_and_a_password_cannot_hold_together() {
    let emulator = Emulator::new();
    // The axis: the mode the request names (in either letter case — "this value is stored as
    // a lowercase string", so a mode named in any case IS that mode) and the password beside
    // it, including none at all and one the password rule refuses.
    let rows: &[TokenRow] = &[
        (
            "the migration mode with a password",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "preferred"),
                ("AuthToken", GOOD_TOKEN),
            ],
            TokenOutcome::Combination,
        ),
        (
            "that same mode shouted, with a password",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "PREFERRED"),
                ("AuthToken", GOOD_TOKEN),
            ],
            TokenOutcome::Combination,
        ),
        (
            "the migration mode with a password too short to be one",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "preferred"),
                ("AuthToken", "short"),
            ],
            TokenOutcome::Combination,
        ),
        (
            "the migration mode with no password at all",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "preferred"),
            ],
            TokenOutcome::Served("preferred"),
        ),
        (
            "the required mode with a password",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "required"),
                ("AuthToken", GOOD_TOKEN),
            ],
            TokenOutcome::Served("required"),
        ),
        (
            "the required mode with a password too short to be one",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "required"),
                ("AuthToken", "short"),
            ],
            TokenOutcome::BadToken,
        ),
        (
            "no mode named, with a password",
            &[
                ("TransitEncryptionEnabled", "true"),
                ("AuthToken", GOOD_TOKEN),
            ],
            TokenOutcome::Served("required"),
        ),
    ];

    for (index, (case, extra, outcome)) in rows.iter().enumerate() {
        let id = format!("token-mode-{index}");
        let answered = create_group(&emulator, &id, extra).await;
        match outcome {
            TokenOutcome::Served(mode) => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: this combination must be served, got {} {}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.text("TransitEncryptionMode"),
                    Some(*mode),
                    "case {case:?}: the group must report TransitEncryptionMode {mode}, got {}",
                    answered.body
                );
            }
            TokenOutcome::Combination => {
                assert_refusal(
                    case,
                    &answered,
                    400,
                    "InvalidParameterCombination",
                    PREFERRED_WITH_ACCESS_CONTROL,
                );
                assert_no_group(&emulator, case, &id).await;
            }
            TokenOutcome::BadToken => {
                assert_refusal(case, &answered, 400, "InvalidParameterValue", INVALID_AUTH_TOKEN);
                assert_no_group(&emulator, case, &id).await;
            }
        }
    }
}

/// `CreateCacheParameterGroup` for `name` of `family`.
async fn create_parameter_group(emulator: &Emulator, name: &str, family: &str) {
    let created = emulator
        .call(
            "CreateCacheParameterGroup",
            &params(&[
                ("CacheParameterGroupName", name),
                ("CacheParameterGroupFamily", family),
                ("Description", "a parameter group of this suite"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the parameter group {name} of family {family} must be created, got {} {}",
        created.status, created.body
    );
}

/// Set `cluster-enabled` to `value` on the parameter group `name`.
async fn set_cluster_enabled(emulator: &Emulator, name: &str, value: &str) {
    let modified = emulator
        .call(
            "ModifyCacheParameterGroup",
            &params(&[
                ("CacheParameterGroupName", name),
                (
                    "ParameterNameValues.ParameterNameValue.1.ParameterName",
                    "cluster-enabled",
                ),
                (
                    "ParameterNameValues.ParameterNameValue.1.ParameterValue",
                    value,
                ),
            ]),
        )
        .await;
    assert_eq!(
        modified.status, 200,
        "cluster-enabled must be settable to {value} on {name}, got {} {}",
        modified.status, modified.body
    );
}

#[tokio::test]
async fn a_cluster_mode_group_needs_a_parameter_group_of_its_family_that_turns_cluster_mode_on() {
    let emulator = Emulator::new();
    // Two groups of the account's own: one of the family the creates below ask for, one of
    // the family one line below it. Neither has the cluster-mode parameter set yet.
    create_parameter_group(&emulator, "shape-valkey8", "valkey8").await;
    create_parameter_group(&emulator, "shape-valkey7", "valkey7").await;

    // The group of ANOTHER family is refused for its family, whatever it holds for the
    // cluster-mode parameter: a group of the wrong line carries the wrong parameters.
    let case = "a parameter group of the line below the engine version";
    let refused = create_group(
        &emulator,
        "shape-family",
        &[
            ("EngineVersion", "8.0"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "1"),
            ("CacheParameterGroupName", "shape-valkey7"),
        ],
    )
    .await;
    assert_refusal(
        case,
        &refused,
        400,
        "InvalidParameterCombination",
        "Expected a parameter group of family valkey8 but found one of family valkey7",
    );
    assert_no_group(&emulator, case, "shape-family").await;

    // The group of the RIGHT family is refused while it does not turn cluster mode on.
    let case = "a parameter group of the right family with cluster mode off";
    let refused = create_group(
        &emulator,
        "shape-cluster-off",
        &[
            ("EngineVersion", "8.0"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "1"),
            ("CacheParameterGroupName", "shape-valkey8"),
        ],
    )
    .await;
    assert_refusal(
        case,
        &refused,
        400,
        "InvalidParameterCombination",
        CLUSTER_ENABLED_MUST_BE_YES,
    );
    assert_no_group(&emulator, case, "shape-cluster-off").await;

    // The partitioned keyspace asks for cluster mode just as `ClusterMode` does, so the
    // same group is refused for it.
    let case = "the same group with the keyspace partitioned instead";
    let refused = create_group(
        &emulator,
        "shape-cluster-shards",
        &[
            ("EngineVersion", "8.0"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "0"),
            ("CacheParameterGroupName", "shape-valkey8"),
        ],
    )
    .await;
    assert_refusal(
        case,
        &refused,
        400,
        "InvalidParameterCombination",
        CLUSTER_ENABLED_MUST_BE_YES,
    );
    assert_no_group(&emulator, case, "shape-cluster-shards").await;

    // A create that does NOT ask for cluster mode is served with that same group: the rule
    // is about the mode the request asks for, not about the group.
    let case = "the same group on a create that does not ask for cluster mode";
    let served = create_group(
        &emulator,
        "shape-cluster-disabled",
        &[
            ("EngineVersion", "8.0"),
            ("NumCacheClusters", "1"),
            ("CacheParameterGroupName", "shape-valkey8"),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: the create must be served, got {} {}",
        served.status, served.body
    );

    // Once the parameter is SET, the identical cluster mode create is served and the member
    // cluster reports that parameter group.
    set_cluster_enabled(&emulator, "shape-valkey8", "yes").await;
    let case = "the same group once cluster-enabled is set to yes";
    let served = create_group(
        &emulator,
        "shape-cluster-on",
        &[
            ("EngineVersion", "8.0"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "1"),
            ("CacheParameterGroupName", "shape-valkey8"),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: the create must be served once the parameter is set, got {} {}",
        served.status, served.body
    );
    assert_eq!(
        served.text("ClusterEnabled"),
        Some("true"),
        "case {case:?}: the group must report cluster mode on, got {}",
        served.body
    );
    poll_replication_group_available(&emulator, case, "shape-cluster-on").await;
    let member = emulator
        .call(
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", "shape-cluster-on-0001-001")]),
        )
        .await;
    assert_eq!(
        member.text("CacheParameterGroup/CacheParameterGroupName"),
        Some("shape-valkey8"),
        "case {case:?}: the member cluster must report the group the create named, got {}",
        member.body
    );
}

#[tokio::test]
async fn a_create_without_the_transit_encryption_choice_reaches_the_resources_it_names() {
    let emulator = Emulator::new();
    // The axis: the counts a request may ask for, at each end of their published bounds
    // ("the maximum permitted value for NumCacheClusters is 6", "valid values are 0 to 5"
    // for the replicas of a node group) — each of them with NO `TransitEncryptionEnabled`,
    // so what answers is the subnet group the request names rather than that member.
    let rows: &[(&str, &[(&str, &str)])] = &[
        ("six cache clusters", &[("NumCacheClusters", "6")]),
        ("one cache cluster", &[("NumCacheClusters", "1")]),
        (
            "five replicas in one shard",
            &[
                ("ClusterMode", "enabled"),
                ("NumNodeGroups", "1"),
                ("ReplicasPerNodeGroup", "5"),
            ],
        ),
        (
            "no replicas in one shard",
            &[
                ("ClusterMode", "enabled"),
                ("NumNodeGroups", "1"),
                ("ReplicasPerNodeGroup", "0"),
            ],
        ),
    ];

    for (index, (case, counts)) in rows.iter().enumerate() {
        let id = format!("no-choice-{index}");
        let mut extra = counts.to_vec();
        extra.push(("CacheSubnetGroupName", "no-such-subnet-group"));
        let answered = create_group(&emulator, &id, &extra).await;
        assert_refusal(
            case,
            &answered,
            400,
            "CacheSubnetGroupNotFoundFault",
            "Cache subnet group 'no-such-subnet-group' does not exist.",
        );
        assert_no_group(&emulator, case, &id).await;
    }

    // A count OUTSIDE those bounds is still refused by the count rule, ahead of the subnet
    // group: the bound is what that request breaks.
    for (case, counts) in [
        ("seven cache clusters", &[("NumCacheClusters", "7")][..]),
        (
            "six replicas in one shard",
            &[
                ("ClusterMode", "enabled"),
                ("NumNodeGroups", "1"),
                ("ReplicasPerNodeGroup", "6"),
            ][..],
        ),
    ] {
        let mut extra = counts.to_vec();
        extra.push(("CacheSubnetGroupName", "no-such-subnet-group"));
        let answered = create_group(&emulator, "out-of-bounds", &extra).await;
        assert_refusal(
            case,
            &answered,
            400,
            "InvalidParameterValue",
            "The number of replicas per node group must be within 0 and 5.",
        );
    }

    // And the create is served once the subnet group it names exists, so the refusals above
    // are that resource speaking rather than the missing member.
    let subnets = emulator.account_subnets().await;
    let mut group = params(&[
        ("CacheSubnetGroupName", "no-choice-subnets"),
        ("CacheSubnetGroupDescription", "the combination suite"),
    ]);
    for (index, subnet) in subnets.iter().take(2).enumerate() {
        group.push((
            format!("SubnetIds.SubnetIdentifier.{}", index + 1),
            subnet.id.clone(),
        ));
    }
    let created = emulator.call("CreateCacheSubnetGroup", &group).await;
    assert_eq!(
        created.status, 200,
        "the subnet group must be created, got {} {}",
        created.status, created.body
    );
    let served = create_group(
        &emulator,
        "no-choice-served",
        &[
            ("NumCacheClusters", "6"),
            ("CacheSubnetGroupName", "no-choice-subnets"),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "the same create must be served once the subnet group exists, got {} {}",
        served.status, served.body
    );
    assert_eq!(
        served.text("TransitEncryptionEnabled"),
        Some("false"),
        "a create that states no choice must report the published default, got {}",
        served.body
    );
}
