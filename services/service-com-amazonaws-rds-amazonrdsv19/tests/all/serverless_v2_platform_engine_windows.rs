// SPDX-License-Identifier: CC0-1.0

//! Which ENGINES `DescribeServerlessV2PlatformVersions` publishes platform versions for, and
//! the capacity window each engine's rows carry.
//!
//! THE RULE: the serverless platform sits UNDER the database engine, so every engine of this
//! front door whose clusters run a serverless form publishes the platform's releases — and
//! each row reports the capacity window THAT ENGINE publishes
//! (`ServerlessV2FeaturesSupport` reports the "properties or limits that differ between …
//! engine versions and platform versions",
//! `smithy_query(query="shape",shape="ServerlessV2PlatformVersionInfo,ServerlessV2FeaturesSupport")`),
//! described in that engine's own capacity units. An engine whose window belongs to its own
//! catalog carries that one window on every release it runs on; an engine whose window is the
//! PLATFORM RELEASE's own (the Aurora engines, whose published ceiling the platform raised)
//! carries the release's.
//!
//! The table below is every engine the report publishes, with where its window comes from and
//! how its capacity is named, so it spans what the rule generalises over: a window that moves
//! per platform release and two that do not, measured in three different capacity units. The
//! windows of the engines of the SIBLING control planes this door answers for are read from
//! those engines' own catalogs rather than restated here, so the suite fails if a view of the
//! door drifts from the catalog it publishes.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and every
//! assertion reads the XML the emulator answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// The operation under test.
const ACTION: &str = "DescribeServerlessV2PlatformVersions";

/// How a reported row's capacity window is published.
#[derive(Clone, Copy)]
enum Window {
    /// The window is the PLATFORM RELEASE's own, so it may differ from one release to the
    /// next: the floor every Aurora release publishes, and a ceiling that never narrows as the
    /// version rises.
    PerRelease { floor: f64 },
    /// The window is the ENGINE's own, carried unchanged on every release it runs on.
    PerEngine { floor: f64, ceiling: f64 },
}

/// One engine the report publishes platform versions for.
struct PlatformEngine {
    /// `ServerlessV2PlatformVersionInfo$Engine`.
    engine: &'static str,
    /// The unit a description of one of its releases states the ceiling in.
    capacity_unit: &'static str,
    /// Where the window its rows carry comes from.
    window: Window,
}

/// The engines under test, with the window and the capacity unit each publishes.
///
/// The Aurora floor is the platform's own: Aurora Serverless v2 capacity reaches 0 ACUs, which
/// is how `ServerlessV2FeaturesSupport$MinCapacity` reports the automatic pause/resume feature.
/// The document and graph engines publish a window of their own, read from the shared catalog
/// each engine's facts live in.
const PLATFORM_ENGINES: &[PlatformEngine] = &[
    PlatformEngine {
        engine: "aurora-postgresql",
        capacity_unit: "ACUs",
        window: Window::PerRelease { floor: 0.0 },
    },
    PlatformEngine {
        engine: "aurora-mysql",
        capacity_unit: "ACUs",
        window: Window::PerRelease { floor: 0.0 },
    },
    PlatformEngine {
        engine: ::service_common::docdb_engine_catalog::ENGINE,
        capacity_unit: ::service_common::docdb_engine_catalog::SERVERLESS_CAPACITY_UNIT,
        window: Window::PerEngine {
            floor: ::service_common::docdb_engine_catalog::SERVERLESS_CAPACITY_WINDOW.0,
            ceiling: ::service_common::docdb_engine_catalog::SERVERLESS_CAPACITY_WINDOW.1,
        },
    },
    PlatformEngine {
        engine: "neptune",
        capacity_unit: "NCUs",
        window: Window::PerEngine {
            floor: ::service_common::neptune_engine_catalog::SERVERLESS_CAPACITY_WINDOW.0,
            ceiling: ::service_common::neptune_engine_catalog::SERVERLESS_CAPACITY_WINDOW.1,
        },
    },
];

/// One reported `<ServerlessV2PlatformVersionInfo>`, reduced to what this suite reads.
#[derive(Debug, Clone)]
struct Reported {
    engine: String,
    version: String,
    description: String,
    min_capacity: f64,
    max_capacity: f64,
    is_default: bool,
}

/// A reported capacity as a number.
fn capacity(case: &str, member: &str, value: &str) -> f64 {
    value
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number, got {value:?}"))
}

/// Whether two capacities are the same: capacities are published in half-step increments, so
/// no tolerance beyond the wire's own rounding is needed.
fn same(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

/// Every platform version the report publishes for `engine`, retired releases included,
/// followed to the end through its `Marker`.
async fn published(router: &MultiServiceRouter, engine: &str) -> Vec<Reported> {
    let mut collected: Vec<Reported> = Vec::new();
    let mut marker: Option<String> = None;
    for _ in 0..64 {
        let mut params: Vec<(&str, String)> = vec![
            ("Engine", engine.to_string()),
            ("IncludeAll", "true".to_string()),
        ];
        if let Some(marker) = &marker {
            params.push(("Marker", marker.clone()));
        }
        let body = expect_ok(engine, call(router, ACTION, &params).await);
        let rows = subtrees(&body, "ServerlessV2PlatformVersions")
            .first()
            .cloned()
            .unwrap_or_default();
        collected.extend(subtrees(&rows, "member").into_iter().map(|entry| {
            let version = text(&entry, "ServerlessV2PlatformVersion");
            let case = format!("{engine} platform version {version}");
            let support = subtrees(&entry, "ServerlessV2FeaturesSupport")
                .first()
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every entry reports its serverless capacity window")
                });
            Reported {
                engine: text(&entry, "Engine"),
                version,
                description: text(&entry, "ServerlessV2PlatformVersionDescription"),
                min_capacity: capacity(&case, "MinCapacity", &text(&support, "MinCapacity")),
                max_capacity: capacity(&case, "MaxCapacity", &text(&support, "MaxCapacity")),
                is_default: text(&entry, "IsDefault") == "true",
            }
        }));
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return collected;
        }
    }
    panic!("case {engine:?}: the platform-version report never finished paging");
}

#[tokio::test]
async fn every_serverless_engine_publishes_the_platform_in_its_own_capacity_units() {
    let router = emulator();

    for row in PLATFORM_ENGINES {
        let releases = published(&router, row.engine).await;
        assert!(
            !releases.is_empty(),
            "case {:?}: an engine that runs a serverless form publishes the platform's \
             releases, got none",
            row.engine
        );

        let mut defaults = 0;
        for release in &releases {
            let case = format!("{} platform version {}", row.engine, release.version);
            assert_eq!(
                release.engine, row.engine,
                "case {case:?}: expected the row to be attributed to the engine it was asked \
                 for, got {:?}",
                release.engine
            );
            // The description names the ceiling the row itself publishes, in the engine's own
            // capacity units — so a caller reading the sentence and a caller reading the member
            // cannot disagree about the window.
            let names_its_ceiling = format!(
                "Version {} offering scaling up to {:.0} {}",
                release.version, release.max_capacity, row.capacity_unit
            );
            assert!(
                release.description.starts_with(&names_its_ceiling),
                "case {case:?}: expected a description opening {names_its_ceiling:?}, got {:?}",
                release.description
            );
            match row.window {
                Window::PerRelease { floor } => assert!(
                    same(release.min_capacity, floor),
                    "case {case:?}: expected the platform's own floor of {floor} \
                     {}, got {}",
                    row.capacity_unit,
                    release.min_capacity
                ),
                Window::PerEngine { floor, ceiling } => {
                    assert!(
                        same(release.min_capacity, floor) && same(release.max_capacity, ceiling),
                        "case {case:?}: expected the window {floor}..{ceiling} {} the engine's \
                         own catalog publishes, got {}..{}",
                        row.capacity_unit,
                        release.min_capacity,
                        release.max_capacity
                    );
                }
            }
            if release.is_default {
                defaults += 1;
            }
        }
        assert_eq!(
            defaults, 1,
            "case {:?}: exactly one platform version of an engine is the default a new cluster \
             runs on, got {defaults}",
            row.engine
        );
    }
}

#[tokio::test]
async fn the_platform_sits_under_every_engine_that_runs_it() {
    let router = emulator();

    // Every engine runs the SAME platform releases, newest first: the platform sits under the
    // engine, so what an engine publishes is the platform's own release list.
    let mut per_engine: Vec<(String, Vec<String>)> = Vec::new();
    for row in PLATFORM_ENGINES {
        let versions: Vec<String> = published(&router, row.engine)
            .await
            .into_iter()
            .map(|release| release.version)
            .collect();
        per_engine.push((row.engine.to_string(), versions));
    }
    let (first_engine, first_versions) = per_engine
        .first()
        .cloned()
        .expect("the report publishes at least one engine");
    for (engine, versions) in &per_engine {
        assert_eq!(
            versions, &first_versions,
            "case {engine:?}: the platform sits under the engine, so every engine that runs on \
             it publishes the same releases as {first_engine:?}"
        );
    }

    // The unnarrowed report carries each engine's rows, grouped: the rows of one engine are
    // adjacent, in the order the engines are published.
    let whole = {
        let mut collected: Vec<Reported> = Vec::new();
        let mut marker: Option<String> = None;
        for _ in 0..64 {
            let mut params: Vec<(&str, String)> = vec![
                ("IncludeAll", "true".to_string()),
                ("MaxRecords", "5".to_string()),
            ];
            if let Some(marker) = &marker {
                params.push(("Marker", marker.clone()));
            }
            let body = expect_ok("every engine", call(&router, ACTION, &params).await);
            let rows = subtrees(&body, "ServerlessV2PlatformVersions")
                .first()
                .cloned()
                .unwrap_or_default();
            collected.extend(subtrees(&rows, "member").into_iter().map(|entry| Reported {
                engine: text(&entry, "Engine"),
                version: text(&entry, "ServerlessV2PlatformVersion"),
                description: text(&entry, "ServerlessV2PlatformVersionDescription"),
                min_capacity: 0.0,
                max_capacity: 0.0,
                is_default: false,
            }));
            marker = optional_text(&body, "Marker");
            if marker.is_none() {
                break;
            }
        }
        collected
    };
    let order: Vec<String> = {
        let mut seen: Vec<String> = Vec::new();
        for entry in &whole {
            if seen.last() != Some(&entry.engine) {
                assert!(
                    !seen.contains(&entry.engine),
                    "case \"every engine\": expected one engine's releases to be adjacent, got \
                     {:?} again after {seen:?}",
                    entry.engine
                );
                seen.push(entry.engine.clone());
            }
        }
        seen
    };
    assert_eq!(
        order,
        PLATFORM_ENGINES
            .iter()
            .map(|row| row.engine.to_string())
            .collect::<Vec<_>>(),
        "case \"every engine\": expected the report to publish every serverless engine's \
         releases, in the catalogue's own order"
    );
}
