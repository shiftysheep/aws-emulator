// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ROW SETS this service's published read-only catalogues serve:
//! which rows a report carries, and in which order.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on, so the assertions read the
//! XML the emulator itself answered with.
//!
//! The rule under test: a published catalogue reports the rows the service publishes, in the
//! order it publishes them, and nothing else — a report that narrows nothing carries the
//! whole published set, so a row of another API's catalogue, a row the service does not
//! publish, or a row out of the published order is a divergence a client reading the
//! catalogue to choose from it acts on. The two catalogues below are read as that rule's
//! cases:
//!
//! * the Aurora Serverless v2 PLATFORM report, whose rows are the platform releases of every
//!   cluster engine of this front door that runs on the platform, GROUPED by engine in the
//!   order the report publishes the engines, newest release first within a group, each
//!   release in use and each publishing the platform's own capacity floor;
//! * the MariaDB Audit Plugin option, whose settings are published as ONE table — the same
//!   settings in the same order for every engine that publishes the option, each setting
//!   once.
//!
//! The tables span what the rule generalises over: the engine asked for (each published
//! engine and no engine at all), the capacity member a bound is carried on, and both engines
//! that publish the audit option.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, subtrees, text};

/// The platform report under test.
const PLATFORM_ACTION: &str = "DescribeServerlessV2PlatformVersions";

/// The option-catalogue report under test.
const OPTIONS_ACTION: &str = "DescribeOptionGroupOptions";

/// The engines whose platform releases the report publishes, in the order it groups them: the
/// two Aurora engines this operation's `Engine` member names
/// (`smithy_query(query="doc",shape="DescribeServerlessV2PlatformVersionsMessage",member="Engine")`)
/// and the document and graph engines of the sibling control planes this one front door also
/// answers for, whose serverless clusters run a platform version this door reports for them.
const PLATFORM_ENGINES: [&str; 4] = ["aurora-postgresql", "aurora-mysql", "docdb", "neptune"];

/// The engines whose releases publish the AURORA capacity window, which is the window the
/// platform release itself publishes rather than the engine's own.
const AURORA_ENGINES: [&str; 2] = ["aurora-postgresql", "aurora-mysql"];

/// `Status` for a platform version that "is in use".
const STATUS_ENABLED: &str = "enabled";

/// The option whose published settings the order rule is read on, and the engines that
/// publish it.
const AUDIT_OPTION: &str = "MARIADB_AUDIT_PLUGIN";
const AUDIT_OPTION_ENGINES: [(&str, &str); 2] = [("mysql", "8.0"), ("mariadb", "10.11")];

/// One reported platform row, reduced to what this suite reads.
#[derive(Debug, Clone, PartialEq)]
struct PlatformRow {
    engine: String,
    version: String,
    status: String,
    min_capacity: String,
}

/// Every platform row a response body carries, in the order it carries them.
fn platform_rows(case: &str, body: &str) -> Vec<PlatformRow> {
    let Some(list) = subtrees(body, "ServerlessV2PlatformVersions").first().cloned() else {
        return Vec::new();
    };
    subtrees(&list, "member")
        .into_iter()
        .map(|entry| {
            let support = subtrees(&entry, "ServerlessV2FeaturesSupport")
                .first()
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every row reports its capacity window, got {entry}")
                });
            PlatformRow {
                engine: text(&entry, "Engine"),
                version: text(&entry, "ServerlessV2PlatformVersion"),
                status: text(&entry, "Status"),
                min_capacity: text(&support, "MinCapacity"),
            }
        })
        .collect()
}

/// The platform report, narrowed to `engine` where one is named.
async fn platform_report(
    router: &MultiServiceRouter,
    case: &str,
    engine: Option<&str>,
) -> Vec<PlatformRow> {
    let mut request: Vec<(&str, String)> = vec![("MaxRecords", "200".to_string())];
    if let Some(engine) = engine {
        request.push(("Engine", engine.to_string()));
    }
    let body = expect_ok(case, call(router, PLATFORM_ACTION, &request).await);
    platform_rows(case, &body)
}

#[tokio::test]
async fn the_platform_report_publishes_every_release_of_each_published_engine() {
    let router = emulator();
    let whole = platform_report(&router, "every platform version", None).await;
    assert!(
        !whole.is_empty(),
        "case \"every platform version\": the report must publish platform versions"
    );

    // The engines, in the order the report groups them: exactly the ones the member names,
    // each once as a contiguous run.
    let mut grouped: Vec<String> = Vec::new();
    for row in &whole {
        if grouped.last() != Some(&row.engine) {
            assert!(
                !grouped.contains(&row.engine),
                "case \"every platform version\": an engine's rows are one run, got \
                 {whole:?}"
            );
            grouped.push(row.engine.clone());
        }
    }
    assert_eq!(
        grouped,
        PLATFORM_ENGINES.map(str::to_string).to_vec(),
        "case \"every platform version\": the report publishes every engine that runs on the \
         platform, in the order it groups them, got {grouped:?}"
    );

    for engine in PLATFORM_ENGINES {
        let rows: Vec<&PlatformRow> = whole.iter().filter(|row| row.engine == engine).collect();
        assert!(
            rows.len() > 1,
            "case {engine:?}: the platform has more than one release, got {rows:?}"
        );
        // Newest release first, once each.
        let numbers: Vec<u32> = rows
            .iter()
            .map(|row| {
                row.version.parse::<u32>().unwrap_or_else(|_| {
                    panic!("case {engine:?}: a platform version is a whole number, got {row:?}")
                })
            })
            .collect();
        let mut newest_first = numbers.clone();
        newest_first.sort_unstable();
        newest_first.dedup();
        newest_first.reverse();
        assert_eq!(
            numbers, newest_first,
            "case {engine:?}: the releases are served newest first, once each, got {numbers:?}"
        );
        // A report that narrows nothing carries the versions in USE, and every release the
        // platform still runs is one of them — so each row is `enabled` and the report is the
        // same as the one `IncludeAll` asks for.
        for row in &rows {
            assert_eq!(
                row.status, STATUS_ENABLED,
                "case {engine:?}: a release a request that narrows nothing reports is in use, \
                 got {row:?}"
            );
        }
        // Each release publishes the PLATFORM's capacity floor, which is one floor for every
        // release of an engine rather than a per-release figure.
        let floors: Vec<&str> = rows.iter().map(|row| row.min_capacity.as_str()).collect();
        assert!(
            floors.windows(2).all(|pair| pair[0] == pair[1]),
            "case {engine:?}: every release publishes the platform's own capacity floor, got \
             {floors:?}"
        );

        // And the narrowed report is that engine's run of the whole report, unchanged.
        let narrowed = platform_report(&router, engine, Some(engine)).await;
        let expected: Vec<PlatformRow> = rows.into_iter().cloned().collect();
        assert_eq!(
            narrowed, expected,
            "case {engine:?}: a narrowed report is the engine's own rows of the whole report"
        );
    }

    // Every engine runs on ONE platform: each publishes the same releases.
    let releases = |engine: &str| -> Vec<String> {
        whole
            .iter()
            .filter(|row| row.engine == engine)
            .map(|row| row.version.clone())
            .collect()
    };
    for engine in PLATFORM_ENGINES {
        assert_eq!(
            releases(engine),
            releases(PLATFORM_ENGINES[0]),
            "case {engine:?}: the platform sits under the engine, so each engine publishes the \
             same releases"
        );
    }
}

#[tokio::test]
async fn every_aurora_release_publishes_the_platforms_own_capacity_floor() {
    let router = emulator();
    let whole = platform_report(&router, "every platform version", None).await;

    // The Aurora engines run on the platform's own capacity window, so every one of their
    // rows publishes the same floor — whichever engine and whichever release.
    let floors: Vec<&str> = whole
        .iter()
        .filter(|row| AURORA_ENGINES.contains(&row.engine.as_str()))
        .map(|row| row.min_capacity.as_str())
        .collect();
    assert!(
        floors.len() > 1 && floors.windows(2).all(|pair| pair[0] == pair[1]),
        "case \"every Aurora release\": the capacity floor belongs to the platform rather than \
         to one of its releases, got {floors:?}"
    );
}

#[tokio::test]
async fn an_option_publishes_one_setting_table_to_every_engine_that_carries_it() {
    let router = emulator();

    let mut per_engine: Vec<Vec<String>> = Vec::new();
    for (engine_name, major_engine_version) in AUDIT_OPTION_ENGINES {
        let case = format!("{engine_name} {major_engine_version}");
        let body = expect_ok(
            &case,
            call(
                &router,
                OPTIONS_ACTION,
                &[
                    ("EngineName", engine_name.to_string()),
                    ("MajorEngineVersion", major_engine_version.to_string()),
                ],
            )
            .await,
        );
        let option = subtrees(&body, "OptionGroupOption")
            .into_iter()
            .find(|entry| text(entry, "Name") == AUDIT_OPTION)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the engine publishes {AUDIT_OPTION}, got {body}")
            });
        let names: Vec<String> = subtrees(&option, "OptionGroupOptionSetting")
            .into_iter()
            .map(|setting| text(&setting, "SettingName"))
            .collect();
        assert!(
            names.len() > 1,
            "case {case:?}: the option publishes its settings, got {names:?}"
        );
        let mut once_each = names.clone();
        once_each.sort();
        once_each.dedup();
        assert_eq!(
            once_each.len(),
            names.len(),
            "case {case:?}: the option publishes each setting once, got {names:?}"
        );
        // Every setting of this option is a setting OF the audit plugin, named for it.
        for name in &names {
            assert!(
                name.starts_with("SERVER_AUDIT"),
                "case {case:?}: a setting of the audit plugin is named for it, got {name:?}"
            );
        }
        per_engine.push(names);
    }

    assert_eq!(
        per_engine[0], per_engine[1],
        "case \"both engines\": one option publishes one setting table, in one order, \
         whichever engine publishes the option"
    );
}
