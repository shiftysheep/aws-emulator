// SPDX-License-Identifier: CC0-1.0

//! What `DescribeServerlessV2PlatformVersions` publishes ABOUT each platform release: the
//! description it carries and the capacity ceiling that description names.
//!
//! THE RULE: `ServerlessV2PlatformVersionInfo$ServerlessV2PlatformVersionDescription` is "the
//! description of the serverless platform", and a platform release is published by its LIMITS:
//! the description names the capacity ceiling the version scales a cluster up to and, where
//! the release published a performance improvement over the release before it, that
//! improvement together with the version it is measured against. The ceiling it names is the
//! row's OWN `ServerlessV2FeaturesSupport$MaxCapacity`, the member documented to report "any
//! Aurora Serverless v2 properties or limits that differ between Aurora engine versions and
//! platform versions"
//! (`smithy_query(query="shape",shape="ServerlessV2PlatformVersionInfo,ServerlessV2FeaturesSupport")`),
//! so a caller reading the sentence and a caller reading the member cannot disagree about the
//! window the platform scales in — and a later platform release never names a lower ceiling
//! than an earlier one.
//!
//! The rows below are every platform version the report publishes, for every engine that runs
//! on the platform and with retired versions included, so the table spans what the rule
//! generalises over: the release that published no improvement over the one before it, the
//! releases that did, the earlier ceiling and the raised one. Each assertion is stated against
//! the row's own reported members rather than against one recorded response.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and every
//! assertion reads the XML the emulator answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, subtrees, text};

/// The operation under test.
const ACTION: &str = "DescribeServerlessV2PlatformVersions";

/// The engines that run on the Aurora Serverless v2 platform, as this operation's own
/// `Engine` member publishes them ("Valid Values: aurora-mysql, aurora-postgresql" —
/// `smithy_query(query="doc",shape="DescribeServerlessV2PlatformVersionsMessage",
/// member="Engine")`).
const SERVERLESS_V2_ENGINES: [&str; 2] = ["aurora-mysql", "aurora-postgresql"];

/// One reported platform version, reduced to what this suite reads: the version, the
/// sentence that describes it and the capacity ceiling the row publishes.
#[derive(Debug, Clone)]
struct Described {
    engine: String,
    version: String,
    description: String,
    max_capacity: f64,
}

impl Described {
    /// The case name an assertion failure names this row by.
    fn case(&self) -> String {
        format!("{} platform version {}", self.engine, self.version)
    }
}

/// Every platform version one engine publishes, retired ones included: `IncludeAll`
/// "specifies whether to also include platform versions which are no longer in use", so this
/// is the whole published set of releases the rule is stated over.
async fn published(router: &MultiServiceRouter, engine: &str) -> Vec<Described> {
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
                    panic!("case {case:?}: every entry reports its Serverless v2 limits")
                });
            let reported = text(&support, "MaxCapacity");
            let max_capacity = reported.parse::<f64>().unwrap_or_else(|_| {
                panic!("case {case:?}: expected a number of ACUs, got {reported:?}")
            });
            Described {
                engine: text(&entry, "Engine"),
                version,
                description: text(&entry, "ServerlessV2PlatformVersionDescription"),
                max_capacity,
            }
        })
        .collect()
}

/// The opening of the sentence a release of `version` scaling to `ceiling` ACUs is described
/// by: the ceiling, written as the whole number of Aurora Capacity Units the published limits
/// are.
fn names_its_ceiling(version: &str, ceiling: f64) -> String {
    format!("Version {version} offering scaling up to {ceiling:.0} ACUs")
}

/// The clause a release that published a performance improvement over `previous` carries after
/// its ceiling, and the only text a description may carry past the ceiling it names.
fn improvement_over(previous: u32) -> String {
    format!(", and performance improvement up to 30% compared to version {previous}")
}

#[tokio::test]
async fn every_platform_release_is_described_by_the_ceiling_it_publishes() {
    let router = emulator();
    for engine in SERVERLESS_V2_ENGINES {
        let releases = published(&router, engine).await;
        assert!(
            !releases.is_empty(),
            "case {engine:?}: the report must publish platform versions"
        );
        for release in &releases {
            let case = release.case();
            let opening = names_its_ceiling(&release.version, release.max_capacity);
            assert!(
                release.description.starts_with(&opening),
                "case {case:?}: expected a description opening {opening:?}, got {:?}",
                release.description
            );
            // Past the ceiling, a release carries its published performance improvement over
            // the release before it, and nothing else.
            let rest = &release.description[opening.len()..];
            let number = release
                .version
                .parse::<u32>()
                .unwrap_or_else(|_| panic!("case {case:?}: a platform version is a whole number"));
            let allowed = ["".to_string(), improvement_over(number.saturating_sub(1))];
            assert!(
                allowed.contains(&rest.to_string()),
                "case {case:?}: expected the description to end with one of {allowed:?}, \
                 got {rest:?}"
            );
            // The first release has nothing before it to improve on.
            assert!(
                number > 1 || rest.is_empty(),
                "case {case:?}: the first release improves on no earlier version, got {:?}",
                release.description
            );
        }
    }
}

#[tokio::test]
async fn a_later_platform_release_never_names_a_lower_ceiling() {
    let router = emulator();
    for engine in SERVERLESS_V2_ENGINES {
        let mut releases = published(&router, engine).await;
        releases.sort_by_key(|release| release.version.parse::<u32>().unwrap_or_default());
        let mut highest = 0.0f64;
        for release in &releases {
            let case = release.case();
            assert!(
                release.max_capacity >= highest,
                "case {case:?}: a later release must publish at least the ceiling of an \
                 earlier one ({highest} ACUs), got {}",
                release.max_capacity
            );
            highest = release.max_capacity;
        }
        // The newest release reaches further than the oldest one: the platform raised the
        // ceiling, which is the per-platform difference `ServerlessV2FeaturesSupport` reports.
        let oldest = releases
            .first()
            .unwrap_or_else(|| panic!("case {engine:?}: the report must publish a release"));
        let newest = releases
            .last()
            .unwrap_or_else(|| panic!("case {engine:?}: the report must publish a release"));
        assert!(
            newest.max_capacity > oldest.max_capacity,
            "case {engine:?}: expected the newest release ({} ACUs) to reach past the oldest \
             ({} ACUs)",
            newest.max_capacity,
            oldest.max_capacity
        );
    }
}

#[tokio::test]
async fn both_engines_are_described_the_same_way_for_the_same_release() {
    let router = emulator();
    let mut by_engine: Vec<Vec<Described>> = Vec::new();
    for engine in SERVERLESS_V2_ENGINES {
        by_engine.push(published(&router, engine).await);
    }
    let described = |releases: &[Described]| {
        let mut rows: Vec<(String, String, String)> = releases
            .iter()
            .map(|release| {
                (
                    release.version.clone(),
                    release.description.clone(),
                    format!("{:.1}", release.max_capacity),
                )
            })
            .collect();
        rows.sort();
        rows
    };
    let first = described(&by_engine[0]);
    for (engine, releases) in SERVERLESS_V2_ENGINES.iter().zip(by_engine.iter()).skip(1) {
        assert_eq!(
            described(releases),
            first,
            "case {engine:?}: the platform sits under the engine, so every engine that runs \
             on it publishes the same releases, described the same way"
        );
    }
}
