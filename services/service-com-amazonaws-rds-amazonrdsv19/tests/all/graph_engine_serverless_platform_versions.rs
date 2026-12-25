// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH ENGINES `DescribeServerlessV2PlatformVersions` publishes a
//! serverless platform version for, and for the capacity window each published version
//! carries.
//!
//! One awsQuery front door serves three control planes (`src/service.rs`), so a client
//! compiled against the Amazon Neptune API signs for `rds` and is answered here. The rules
//! pinned below, each stated over a TABLE rather than over one recorded request:
//!
//! * a cluster engine runs on the serverless platform exactly where its engine versions
//!   publish a serverless capacity window, so the platform report publishes platform versions
//!   for every such engine — the two Aurora engines and the graph engine alike — and none at
//!   all for an engine whose versions publish no window;
//! * the window a platform version publishes for an engine
//!   (`ServerlessV2FeaturesSupport$MinCapacity` / `$MaxCapacity`, "any Aurora Serverless v2
//!   properties or limits that differ between Aurora engine versions and platform versions")
//!   is the window that engine's own versions publish, where the engine publishes one window
//!   whatever the platform — so for the graph engine the ceiling a caller reads off the
//!   platform report is the ceiling its clusters are really configured up to: a create AT it
//!   is served and reports that platform version, and one past it is refused.
//!
//! The rows differ along what the rules generalise over: the ENGINE (every cluster engine of
//! this door, plus DB-instance engines that run no cluster at all), the capacity MEMBER a
//! value is carried on, and HOW FAR a capacity is from the published ceiling (at it, inside
//! it, one half-step past it and twice it).
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so each assertion
//! reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees, text};

/// The platform report under test.
const ACTION: &str = "DescribeServerlessV2PlatformVersions";

/// The graph engine, whose serverless clusters scale in its own capacity units.
const GRAPH_ENGINE: &str = "neptune";

/// `Status` for a platform version that "is in use".
const STATUS_ENABLED: &str = "enabled";

/// The Query API's own code for a member value this front door will not serve.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The increment a capacity value is specified in: "You can specify ACU values in half-step
/// increments, such as 8, 8.5, 9, and so on"
/// (`smithy_query(query="shape",shape="ServerlessV2ScalingConfiguration")`, member
/// `MinCapacity`), which the graph engine's own model states in the same words for its
/// capacity units. It is the smallest step past a published ceiling.
const CAPACITY_STEP: f64 = 0.5;

/// The DB subnet group the graph engine's clusters name, created before any of them.
const SUBNET_GROUP: &str = "emu-gsp-subnets";

/// One capacity as a request spells it and as the report answers it: a double always carries
/// a fractional part (`128.0`, never `128`).
fn capacity(value: f64) -> String {
    format!("{value:?}")
}

/// One reported platform version, reduced to what these suites read.
#[derive(Debug, Clone)]
struct PlatformRow {
    engine: String,
    version: String,
    status: String,
    is_default: bool,
    min_capacity: f64,
    max_capacity: f64,
}

/// A reported capacity member as a number.
fn reported_capacity(case: &str, member: &str, value: &str) -> f64 {
    value
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number, got {value:?}"))
}

/// Every platform version the report publishes for `engine`, retired ones included.
async fn published(router: &MultiServiceRouter, engine: &str) -> Vec<PlatformRow> {
    let body = expect_ok(
        engine,
        call(
            router,
            ACTION,
            &[
                ("Engine", engine.to_string()),
                ("IncludeAll", "true".to_string()),
                ("MaxRecords", "200".to_string()),
            ],
        )
        .await,
    );
    let Some(list) = subtrees(&body, "ServerlessV2PlatformVersions").first().cloned() else {
        return Vec::new();
    };
    subtrees(&list, "member")
        .into_iter()
        .map(|entry| {
            let version = text(&entry, "ServerlessV2PlatformVersion");
            let case = format!("{engine} platform version {version}");
            let support = subtrees(&entry, "ServerlessV2FeaturesSupport")
                .first()
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every entry reports its serverless capacity window")
                });
            PlatformRow {
                engine: text(&entry, "Engine"),
                version,
                status: text(&entry, "Status"),
                is_default: text(&entry, "IsDefault") == "true",
                min_capacity: reported_capacity(
                    &case,
                    "MinCapacity",
                    &text(&support, "MinCapacity"),
                ),
                max_capacity: reported_capacity(
                    &case,
                    "MaxCapacity",
                    &text(&support, "MaxCapacity"),
                ),
            }
        })
        .collect()
}

/// The capacity window `engine`'s own ENGINE VERSIONS publish — the widest of the windows
/// its published versions report in `ServerlessV2FeaturesSupport` — and `None` for an engine
/// whose versions publish none at all, which is an engine that runs no serverless capacity.
///
/// Every version of the engine is read, over the report's own `Marker`, so the window is the
/// catalogue's rather than one version's.
async fn engine_version_window(router: &MultiServiceRouter, engine: &str) -> Option<(f64, f64)> {
    let mut window: Option<(f64, f64)> = None;
    let mut marker: Option<String> = None;
    for page in 0..20 {
        let case = format!("{engine} engine versions, page {page}");
        let mut params: Vec<(&str, String)> = vec![
            ("Engine", engine.to_string()),
            ("MaxRecords", "100".to_string()),
        ];
        if let Some(from) = &marker {
            params.push(("Marker", from.clone()));
        }
        let body = expect_ok(&case, call(router, "DescribeDBEngineVersions", &params).await);
        for support in subtrees(&body, "ServerlessV2FeaturesSupport") {
            let floor = reported_capacity(&case, "MinCapacity", &text(&support, "MinCapacity"));
            let ceiling = reported_capacity(&case, "MaxCapacity", &text(&support, "MaxCapacity"));
            window = Some(match window {
                None => (floor, ceiling),
                Some((low, high)) => (low.min(floor), high.max(ceiling)),
            });
        }
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return window;
        }
    }
    panic!("case {engine:?}: the engine-version report did not finish paging");
}

/// The engines the first rule is spanned over: every cluster engine this front door serves —
/// the two Aurora engines, the graph engine and the document engine — and two DB-instance
/// engines that run no cluster at all, so the table carries engines on both sides of the
/// rule rather than only the ones that publish a platform version.
const ENGINES: [&str; 6] = [
    "aurora-mysql",
    "aurora-postgresql",
    GRAPH_ENGINE,
    "docdb",
    "mysql",
    "postgres",
];

#[tokio::test]
async fn an_engine_publishes_platform_versions_exactly_where_its_versions_publish_capacity() {
    let router = emulator();
    let mut publishing = 0usize;

    for engine in ENGINES {
        let window = engine_version_window(&router, engine).await;
        let rows = published(&router, engine).await;
        assert_eq!(
            !rows.is_empty(),
            window.is_some(),
            "case {engine:?}: an engine publishes platform versions exactly where its \
             versions publish a serverless capacity window ({window:?}), got {} row(s)",
            rows.len()
        );
        let Some((floor, ceiling)) = window else {
            continue;
        };
        publishing += 1;

        for row in &rows {
            let case = format!("{engine} platform version {}", row.version);
            assert_eq!(
                row.engine, engine,
                "case {case:?}: a narrowed report carries that engine's rows only, got {:?}",
                row.engine
            );
            assert!(
                row.min_capacity < row.max_capacity,
                "case {case:?}: a published window has room in it, got {}..{}",
                row.min_capacity,
                row.max_capacity
            );
        }

        // Exactly one row is the engine's default — "the version used for new DB clusters" —
        // and it is one the report publishes as in use.
        let defaults: Vec<&PlatformRow> = rows.iter().filter(|row| row.is_default).collect();
        let [default] = defaults.as_slice() else {
            panic!("case {engine:?}: expected exactly one default platform version, got {defaults:?}")
        };
        assert_eq!(
            default.status, STATUS_ENABLED,
            "case {engine:?}: the version new clusters run on is in use, got {:?}",
            default.status
        );
        // The platform never publishes a window NARROWER than the engine's own versions do:
        // the member exists to report where a platform release raised a published limit.
        assert!(
            default.min_capacity <= floor && default.max_capacity >= ceiling,
            "case {engine:?}: the default platform version must publish at least the window \
             the engine's versions do ({floor}..{ceiling}), got {}..{}",
            default.min_capacity,
            default.max_capacity
        );
    }

    assert!(
        publishing > 1,
        "expected several engines of this front door to run serverless capacity, got \
         {publishing}"
    );
}

/// `CreateDBSubnetGroup` with the two subnets a group must name.
async fn create_subnet_group(router: &MultiServiceRouter) {
    expect_ok(
        "the subnet group the graph engine's clusters name",
        call(
            router,
            "CreateDBSubnetGroup",
            &[
                ("DBSubnetGroupName", SUBNET_GROUP),
                ("DBSubnetGroupDescription", "graph serverless platform"),
                ("SubnetIds.SubnetIdentifier.1", "subnet-0123456789abcdef0"),
                ("SubnetIds.SubnetIdentifier.2", "subnet-0fedcba987654321f"),
            ],
        )
        .await,
    );
}

/// `CreateDBCluster` for a graph-engine serverless cluster scaling between `min` and `max`.
async fn create_graph_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    min: f64,
    max: f64,
) -> (u16, String) {
    call(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier.to_string()),
            ("Engine", GRAPH_ENGINE.to_string()),
            ("DBSubnetGroupName", SUBNET_GROUP.to_string()),
            (
                "ServerlessV2ScalingConfiguration.MinCapacity",
                capacity(min),
            ),
            (
                "ServerlessV2ScalingConfiguration.MaxCapacity",
                capacity(max),
            ),
        ],
    )
    .await
}

#[tokio::test]
async fn the_graph_engines_default_platform_version_publishes_the_window_its_clusters_scale_in() {
    let router = emulator();
    create_subnet_group(&router).await;

    // The default row, read from the service rather than restated here.
    let rows = published(&router, GRAPH_ENGINE).await;
    let defaults: Vec<&PlatformRow> = rows.iter().filter(|row| row.is_default).collect();
    let [default] = defaults.as_slice() else {
        panic!("expected exactly one default platform version for the graph engine, got {defaults:?}")
    };
    // The floor is NOT zero: a zero floor is how a platform version reports the automatic
    // pause/resume feature, which this engine's serverless clusters do not have.
    assert!(
        default.min_capacity > 0.0 && default.min_capacity < default.max_capacity,
        "expected a published window with a floor above zero, got {}..{}",
        default.min_capacity,
        default.max_capacity
    );
    // The window is the one the engine's own versions publish: the two reports answer out of
    // one catalogue, so a caller reading either reads the same limits.
    assert_eq!(
        Some((default.min_capacity, default.max_capacity)),
        engine_version_window(&router, GRAPH_ENGINE).await,
        "the platform report and the engine-version report must publish one window"
    );

    // Every capacity range inside the published window is served, and the cluster it creates
    // runs on the platform version the report calls the default. The rows span the window:
    // both of its bounds, a range of half-steps inside it, and a range that is a single
    // value at the ceiling.
    let (floor, ceiling) = (default.min_capacity, default.max_capacity);
    let served: [(&str, f64, f64); 3] = [
        ("both bounds of the published window", floor, ceiling),
        ("half-steps inside the window", 2.5, 40.5),
        ("a single value at the ceiling", ceiling, ceiling),
    ];
    for (index, (case, min, max)) in served.into_iter().enumerate() {
        let identifier = format!("emu-gsp-ok-{index}");
        let created = expect_ok(case, create_graph_cluster(&router, &identifier, min, max).await);
        assert_eq!(
            optional_text(&created, "ServerlessV2PlatformVersion").as_deref(),
            Some(default.version.as_str()),
            "case {case:?}: a serverless cluster runs on the default platform version {:?}, \
             got {created}",
            default.version
        );
        // ROUND TRIP: the cluster report reads the record back and must agree with both the
        // create and the platform report.
        let read = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier.as_str())],
            )
            .await,
        );
        assert_eq!(
            optional_text(&read, "ServerlessV2PlatformVersion").as_deref(),
            Some(default.version.as_str()),
            "case {case:?}: the cluster report must name the same platform version, got {read}"
        );
        let configured = subtrees(&read, "ServerlessV2ScalingConfiguration")
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the cluster reports its scaling range"));
        assert_eq!(
            (
                text(&configured, "MinCapacity"),
                text(&configured, "MaxCapacity")
            ),
            (capacity(min), capacity(max)),
            "case {case:?}: the cluster must report the range it was created with, got {read}"
        );
    }

    // A capacity past the published ceiling is refused on either member, and the refused
    // create leaves nothing behind.
    for (index, (why, value)) in [
        ("one half-step past the ceiling", ceiling + CAPACITY_STEP),
        ("twice the ceiling", ceiling * 2.0),
    ]
    .into_iter()
    .enumerate()
    {
        for member in ["MinCapacity", "MaxCapacity"] {
            let case = format!("{why} on {member}");
            let identifier = format!("emu-gsp-past-{index}-{}", member.to_lowercase());
            let (min, max) = match member {
                // A floor above the ceiling is a refusal of its own, so the floor under test
                // is carried with a ceiling it does not exceed.
                "MinCapacity" => (value, value),
                _ => (floor, value),
            };
            expect_error(
                &case,
                create_graph_cluster(&router, &identifier, min, max).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            expect_error(
                &format!("{case}: nothing was created"),
                call(
                    &router,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", identifier.as_str())],
                )
                .await,
                404,
                "DBClusterNotFoundFault",
            );
        }
    }
}
