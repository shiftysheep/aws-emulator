// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeServerlessV2PlatformVersions`, the Aurora Serverless v2
//! PLATFORM-version report.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly
//! as the production router mounts it (`crate::db_instances::emulator`), each request is a
//! real awsQuery form POST carrying the SigV4 credential scope the router keys on, and
//! every assertion reads the XML the emulator answered with.
//!
//! The rules under test are stated over TABLES and over the report's OWN entries rather
//! than over one recorded request:
//!
//! 1. Every entry is a platform version of an engine that runs Aurora Serverless v2: a
//!    whole-number version, a status of `enabled` or `disabled`, a capacity window whose
//!    floor is 0 or half an ACU and whose ceiling is one of the two the model publishes,
//!    and a description naming the version. Each engine publishes the same platform
//!    versions, NEWEST first, with a window that never narrows as the version rises, and
//!    exactly one of them is the default.
//! 2. `Engine`, `ServerlessV2PlatformVersion`, `DefaultOnly` and `IncludeAll` NARROW that
//!    report, and the table spans each of them alone, together, and four
//!    combinations that select nothing (a retired version without `IncludeAll`, an engine that
//!    runs no Serverless v2 platform, a version no entry carries, and `DefaultOnly` beside a
//!    retired version).
//! 3. The default platform version is the one a NEW DB cluster of that engine runs on, so
//!    the report and `DBCluster$ServerlessV2PlatformVersion` cannot disagree — asserted by
//!    creating a Serverless v2 cluster of each engine and reading it back.
//! 4. `MaxRecords` holds the bounds its own member publishes, the `Marker` walks every
//!    entry exactly once, and a `Marker` no prior page issued is refused.
//! 5. A request this report cannot serve is refused rather than answered with an empty or
//!    unfiltered report: a `Filters` it does not support, and an `Engine` that names no
//!    engine of the published vocabulary.
//! 6. The report is a READ: two identical calls answer identically.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, expect_error, expect_ok, optional_text, subtrees, text,
};
use service_com_amazonaws_rds_amazonrdsv19::state::{
    invalid_marker_message, unresolved_engine_name_message,
};

/// The operation under test.
const ACTION: &str = "DescribeServerlessV2PlatformVersions";

/// The engines that run on the Aurora Serverless v2 platform, as this operation's own
/// `Engine` member publishes them ("Valid Values: aurora-mysql, aurora-postgresql" —
/// `smithy_query(query="doc",shape="DescribeServerlessV2PlatformVersionsMessage",
/// member="Engine")`).
const SERVERLESS_V2_ENGINES: [&str; 2] = ["aurora-mysql", "aurora-postgresql"];

/// EVERY cluster engine this report publishes platform versions for: the two Aurora engines
/// above and the graph engine, which runs its own serverless form on the same
/// service-managed platform and whose clusters this same front door creates and reports a
/// `ServerlessV2PlatformVersion` for. The report's own entries are stated against this list;
/// the rows that create an AURORA cluster stay with the list above.
const PLATFORM_ENGINES: [&str; 3] = ["aurora-mysql", "aurora-postgresql", "neptune"];

/// The two values `Status` publishes: "`enabled` - The platform version is in use.
/// `disabled` - The platform version is not in use."
/// (`smithy_query(query="doc",shape="ServerlessV2PlatformVersionInfo",member="Status")`).
const STATUS_ENABLED: &str = "enabled";
const STATUS_DISABLED: &str = "disabled";

/// The capacity FLOORS a platform version may publish, in Aurora Capacity Units:
/// `ServerlessV2FeaturesSupport$MinCapacity` is 0 for a platform that "supports the
/// automatic pause/resume feature of Aurora Serverless v2", and otherwise the half-ACU
/// floor Serverless v2 capacity is configured in ("You can specify ACU values in half-step
/// increments", `ServerlessV2ScalingConfiguration$MinCapacity`).
const PUBLISHED_FLOORS: [f64; 2] = [0.0, 0.5];

/// The capacity CEILINGS a platform version may publish:
/// `ServerlessV2FeaturesSupport$MaxCapacity` — "depending on the engine version, the
/// maximum capacity for an Aurora Serverless v2 cluster might be `256` or `128`" — plus the
/// raised ceiling the CURRENT platform release publishes, which is the kind of per-platform
/// difference that member exists to report ("any Aurora Serverless v2 properties or limits
/// that differ between Aurora engine versions and platform versions").
const PUBLISHED_CEILINGS: [f64; 3] = [128.0, 256.0, 384.0];

/// The Query API code this front door answers a value a member does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The code the refusal channel answers a request this report cannot serve at all with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One reported `<ServerlessV2PlatformVersionInfo>`.
#[derive(Debug, Clone)]
struct Platform {
    engine: String,
    version: String,
    description: String,
    status: String,
    is_default: bool,
    min_capacity: f64,
    max_capacity: f64,
}

impl Platform {
    /// The `(Engine, ServerlessV2PlatformVersion)` pair this entry names.
    fn pair(&self) -> (String, String) {
        (self.engine.clone(), self.version.clone())
    }
}

/// A reported capacity as a number of Aurora Capacity Units.
fn acus(case: &str, member: &str, value: &str) -> f64 {
    value
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number, got {value:?}"))
}

/// Whether two capacities are the same number of ACUs; capacities are published in
/// half-step increments, so no tolerance beyond the wire's own rounding is needed.
fn same_capacity(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

/// Every platform version a response body reported, in the order it was reported.
fn reported(xml: &str) -> Vec<Platform> {
    let Some(list) = subtrees(xml, "ServerlessV2PlatformVersions").first().cloned() else {
        return Vec::new();
    };
    subtrees(&list, "member")
        .into_iter()
        .map(|entry| {
            let version = text(&entry, "ServerlessV2PlatformVersion");
            let case = format!("{} {version}", text(&entry, "Engine"));
            let support = subtrees(&entry, "ServerlessV2FeaturesSupport")
                .first()
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every entry reports its Serverless v2 limits")
                });
            Platform {
                engine: text(&entry, "Engine"),
                version,
                description: text(&entry, "ServerlessV2PlatformVersionDescription"),
                status: text(&entry, "Status"),
                is_default: text(&entry, "IsDefault") == "true",
                min_capacity: acus(&case, "MinCapacity", &text(&support, "MinCapacity")),
                max_capacity: acus(&case, "MaxCapacity", &text(&support, "MaxCapacity")),
            }
        })
        .collect()
}

/// One `DescribeServerlessV2PlatformVersions` call: the entries it reported and the
/// `Marker` it carried.
async fn describe(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(&str, String)],
) -> (Vec<Platform>, Option<String>) {
    let body = expect_ok(case, call(router, ACTION, params).await);
    (reported(&body), optional_text(&body, "Marker"))
}

/// The whole report, walked one page of `page_size` at a time: a page the report issued a
/// `Marker` for carries entries, no page exceeds `MaxRecords`, and the walk terminates.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    page_size: usize,
    extra: &[(&str, String)],
) -> Vec<Platform> {
    let mut seen: Vec<Platform> = Vec::new();
    let mut marker: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut params: Vec<(&str, String)> = vec![("MaxRecords", page_size.to_string())];
        params.extend(extra.iter().cloned());
        if let Some(marker) = &marker {
            params.push(("Marker", marker.clone()));
        }
        let (page, next) = describe(router, case, &params).await;
        assert!(
            !page.is_empty(),
            "case {case:?}: a page the report issued a Marker for must carry entries"
        );
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page must hold at most MaxRecords={page_size} entries, got {}",
            page.len()
        );
        seen.extend(page);
        pages += 1;
        assert!(
            pages < 100,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match next {
            Some(next) => marker = Some(next),
            None => break,
        }
    }
    seen
}

/// Every platform version the report publishes, retired ones included: `IncludeAll`
/// "specifies whether to ALSO include platform versions which are no longer in use", so
/// this is the whole catalogue every narrowing below is stated against.
async fn whole_catalogue(router: &MultiServiceRouter) -> Vec<Platform> {
    walk(
        router,
        "every platform version",
        1,
        &[("IncludeAll", "true".to_string())],
    )
    .await
}

#[tokio::test]
async fn every_entry_is_a_platform_version_of_an_engine_that_runs_serverless_v2() {
    let router = emulator();
    let catalogue = whole_catalogue(&router).await;
    assert!(
        !catalogue.is_empty(),
        "case \"every platform version\": the report must publish platform versions"
    );

    for entry in &catalogue {
        let case = format!("{} {}", entry.engine, entry.version);
        assert!(
            PLATFORM_ENGINES.contains(&entry.engine.as_str()),
            "case {case:?}: expected one of the engines {PLATFORM_ENGINES:?}, got {:?}",
            entry.engine
        );
        assert!(
            entry.version.parse::<u32>().is_ok_and(|number| number > 0),
            "case {case:?}: a platform version is a whole number, got {:?}",
            entry.version
        );
        assert!(
            [STATUS_ENABLED, STATUS_DISABLED].contains(&entry.status.as_str()),
            "case {case:?}: expected the status {STATUS_ENABLED:?} or {STATUS_DISABLED:?}, \
             got {:?}",
            entry.status
        );
        assert!(
            PUBLISHED_FLOORS
                .iter()
                .any(|floor| same_capacity(*floor, entry.min_capacity)),
            "case {case:?}: expected a floor among {PUBLISHED_FLOORS:?} ACUs, got {}",
            entry.min_capacity
        );
        assert!(
            PUBLISHED_CEILINGS
                .iter()
                .any(|ceiling| same_capacity(*ceiling, entry.max_capacity)),
            "case {case:?}: expected a ceiling among {PUBLISHED_CEILINGS:?} ACUs, got {}",
            entry.max_capacity
        );
        assert!(
            entry.min_capacity <= entry.max_capacity,
            "case {case:?}: the floor must not exceed the ceiling, got {} and {}",
            entry.min_capacity,
            entry.max_capacity
        );
        assert!(
            entry.description.contains(&entry.version),
            "case {case:?}: the description must name the platform version it describes, \
             got {:?}",
            entry.description
        );
        if entry.is_default {
            assert_eq!(
                entry.status, STATUS_ENABLED,
                "case {case:?}: the version new clusters run on is in use, got {:?}",
                entry.status
            );
        }
    }

    // Per engine: exactly one default, versions NEWEST first, and a capacity window that never
    // narrows as the version rises — a later platform version carries at least the capacity
    // of an earlier one.
    for engine in PLATFORM_ENGINES {
        let versions: Vec<&Platform> = catalogue
            .iter()
            .filter(|entry| entry.engine == engine)
            .collect();
        assert!(
            versions.len() > 1,
            "case {engine:?}: the report must publish more than one platform version, got {}",
            versions.len()
        );
        let defaults: Vec<&str> = versions
            .iter()
            .filter(|entry| entry.is_default)
            .map(|entry| entry.version.as_str())
            .collect();
        assert_eq!(
            defaults.len(),
            1,
            "case {engine:?}: exactly one platform version is the default, got {defaults:?}"
        );
        let numbers: Vec<u32> = versions
            .iter()
            .filter_map(|entry| entry.version.parse::<u32>().ok())
            .collect();
        let mut descending = numbers.clone();
        descending.sort_unstable();
        descending.dedup();
        descending.reverse();
        assert_eq!(
            numbers, descending,
            "case {engine:?}: the report serves an engine's platform versions once each, \
             newest first, got {numbers:?}"
        );
        for pair in versions.windows(2) {
            let [later, earlier] = pair else { continue };
            let case = format!("{engine} {} after {}", later.version, earlier.version);
            assert!(
                later.max_capacity >= earlier.max_capacity
                    && later.min_capacity <= earlier.min_capacity,
                "case {case:?}: a later platform version's capacity window must not be \
                 narrower, got {}..{} after {}..{}",
                later.min_capacity,
                later.max_capacity,
                earlier.min_capacity,
                earlier.max_capacity
            );
        }
    }

    // The platform sits UNDER the engine, so each engine publishes the same platform
    // versions.
    let per_engine: Vec<Vec<String>> = PLATFORM_ENGINES
        .iter()
        .map(|engine| {
            catalogue
                .iter()
                .filter(|entry| entry.engine == *engine)
                .map(|entry| entry.version.clone())
                .collect()
        })
        .collect();
    for engine_versions in &per_engine {
        assert_eq!(
            engine_versions, &per_engine[0],
            "case \"every engine\": every engine on the Serverless v2 platform publishes \
             the same platform versions, got {per_engine:?}"
        );
    }
}

/// One narrowing of the report, and whether it selects anything at all.
struct Narrowing {
    case: &'static str,
    /// `Engine`, when the request names one.
    engine: Option<&'static str>,
    /// Whether the request names a platform version, and which one: the default, a retired
    /// one, or one no entry carries.
    version: VersionAsked,
    default_only: Option<bool>,
    include_all: Option<bool>,
    selects: bool,
}

/// Which `ServerlessV2PlatformVersion` a row sends, resolved against the report itself so
/// no row restates a particular release.
#[derive(Clone, Copy)]
enum VersionAsked {
    /// The member is left out.
    None,
    /// The version new DB clusters run on.
    Default,
    /// A version the service has moved past, which only `IncludeAll` reports.
    Retired,
    /// A whole-number version the catalogue carries for no engine.
    Unpublished,
}

/// A whole-number platform version this report publishes for no engine, which is what the
/// `Unpublished` row asks for.
const UNPUBLISHED_VERSION: &str = "9999";

const NARROWINGS: &[Narrowing] = &[
    Narrowing {
        case: "no narrowing at all, which reports the versions in use",
        engine: None,
        version: VersionAsked::None,
        default_only: None,
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "an engine alone",
        engine: Some("aurora-mysql"),
        version: VersionAsked::None,
        default_only: None,
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "the other engine, with every version",
        engine: Some("aurora-postgresql"),
        version: VersionAsked::None,
        default_only: None,
        include_all: Some(true),
        selects: true,
    },
    Narrowing {
        case: "a version alone",
        engine: None,
        version: VersionAsked::Default,
        default_only: None,
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "an engine and a version together",
        engine: Some("aurora-postgresql"),
        version: VersionAsked::Default,
        default_only: None,
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "the default versions of every engine",
        engine: None,
        version: VersionAsked::None,
        default_only: Some(true),
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "the default version of one engine",
        engine: Some("aurora-mysql"),
        version: VersionAsked::None,
        default_only: Some(true),
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "DefaultOnly asked for as false, which narrows nothing",
        engine: None,
        version: VersionAsked::None,
        default_only: Some(false),
        include_all: None,
        selects: true,
    },
    Narrowing {
        case: "a retired version with IncludeAll",
        engine: None,
        version: VersionAsked::Retired,
        default_only: None,
        include_all: Some(true),
        selects: true,
    },
    Narrowing {
        case: "a retired version without IncludeAll",
        engine: None,
        version: VersionAsked::Retired,
        default_only: None,
        include_all: None,
        selects: false,
    },
    Narrowing {
        case: "an engine that runs no Serverless v2 platform",
        engine: Some("mysql"),
        version: VersionAsked::None,
        default_only: None,
        include_all: Some(true),
        selects: false,
    },
    Narrowing {
        case: "a version the catalogue carries for no engine",
        engine: None,
        version: VersionAsked::Unpublished,
        default_only: None,
        include_all: Some(true),
        selects: false,
    },
    Narrowing {
        case: "DefaultOnly beside a retired version, which selects nothing",
        engine: Some("aurora-mysql"),
        version: VersionAsked::Retired,
        default_only: Some(true),
        include_all: Some(true),
        selects: false,
    },
];

#[tokio::test]
async fn the_members_narrow_the_report() {
    let router = emulator();
    let catalogue = whole_catalogue(&router).await;
    let default_version = catalogue
        .iter()
        .find(|entry| entry.is_default)
        .map(|entry| entry.version.clone())
        .expect("the report publishes a default platform version");
    let retired_version = catalogue
        .iter()
        .find(|entry| entry.status == STATUS_DISABLED)
        .map(|entry| entry.version.clone())
        .expect("the report publishes a platform version that is no longer in use");

    for row in NARROWINGS {
        let asked = match row.version {
            VersionAsked::None => None,
            VersionAsked::Default => Some(default_version.clone()),
            VersionAsked::Retired => Some(retired_version.clone()),
            VersionAsked::Unpublished => Some(UNPUBLISHED_VERSION.to_string()),
        };
        let mut params: Vec<(&str, String)> = Vec::new();
        if let Some(engine) = row.engine {
            params.push(("Engine", engine.to_string()));
        }
        if let Some(version) = &asked {
            params.push(("ServerlessV2PlatformVersion", version.clone()));
        }
        if let Some(default_only) = row.default_only {
            params.push(("DefaultOnly", default_only.to_string()));
        }
        if let Some(include_all) = row.include_all {
            params.push(("IncludeAll", include_all.to_string()));
        }

        // The expectation is the WHOLE catalogue under the same rule: the entries whose
        // engine and version the request named, keeping only the defaults where
        // `DefaultOnly` asked for them, and only the versions in use unless `IncludeAll`
        // asked for the rest — in the report's own order.
        let expected: Vec<(String, String)> = catalogue
            .iter()
            .filter(|entry| {
                row.engine
                    .is_none_or(|engine| entry.engine.eq_ignore_ascii_case(engine))
                    && asked
                        .as_deref()
                        .is_none_or(|version| entry.version == version)
                    && (row.default_only != Some(true) || entry.is_default)
                    && (row.include_all == Some(true) || entry.status == STATUS_ENABLED)
            })
            .map(Platform::pair)
            .collect();
        assert_eq!(
            !expected.is_empty(),
            row.selects,
            "case {:?}: the table says this request selects {}, but the catalogue matches \
             {expected:?}",
            row.case,
            row.selects
        );

        let (page, marker) = describe(&router, row.case, &params).await;
        let seen: Vec<(String, String)> = page.iter().map(Platform::pair).collect();
        assert_eq!(
            seen, expected,
            "case {:?}: the narrowed report must be the catalogue's matching entries, in \
             its order",
            row.case
        );
        assert_eq!(
            marker, None,
            "case {:?}: a narrowed report that fits in one page must carry no Marker, got \
             {marker:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_new_serverless_v2_cluster_runs_the_default_platform_version() {
    let router = emulator();

    for engine in SERVERLESS_V2_ENGINES {
        // The default this report publishes for the engine: the version a new DB cluster
        // runs on, read from the service rather than restated here.
        let (defaults, _marker) = describe(
            &router,
            engine,
            &[
                ("Engine", engine.to_string()),
                ("DefaultOnly", "true".to_string()),
            ],
        )
        .await;
        let expected = match defaults.as_slice() {
            [entry] => entry.clone(),
            other => panic!("case {engine:?}: expected one default platform version, got {other:?}"),
        };

        let identifier = format!("emu-sv2-platform-{}", engine.replace('-', ""));
        let created = expect_ok(
            engine,
            call(
                &router,
                "CreateDBCluster",
                &[
                    ("DBClusterIdentifier", identifier.clone()),
                    ("Engine", engine.to_string()),
                    ("MasterUsername", "emuadmin".to_string()),
                    ("MasterUserPassword", "a-strong-password".to_string()),
                    ("ServerlessV2ScalingConfiguration.MinCapacity", "0.5".to_string()),
                    ("ServerlessV2ScalingConfiguration.MaxCapacity", "8".to_string()),
                ],
            )
            .await,
        );
        let on_create = optional_text(&created, "ServerlessV2PlatformVersion");
        assert_eq!(
            on_create.as_deref(),
            Some(expected.version.as_str()),
            "case {engine:?}: a cluster created with Serverless v2 capacity runs on the \
             default platform version {:?}, got {on_create:?}",
            expected.version
        );

        // Read back through the cluster report: the platform version a caller reads off a
        // cluster is the one this report publishes as the engine's default.
        let read = expect_ok(
            engine,
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier.clone())],
            )
            .await,
        );
        let stored = optional_text(&read, "ServerlessV2PlatformVersion");
        assert_eq!(
            stored.as_deref(),
            Some(expected.version.as_str()),
            "case {engine:?}: the cluster report must agree with the platform report about \
             the version a new cluster runs on, got {stored:?}"
        );
        assert_eq!(
            expected.status, STATUS_ENABLED,
            "case {engine:?}: the platform version a new cluster runs on is in use, got {:?}",
            expected.status
        );
    }
}

#[tokio::test]
async fn max_records_is_bounded_and_the_marker_resumes_the_report() {
    let router = emulator();

    // "The maximum number of records to include in the response … Default: 20 Constraints:
    // Minimum 1, maximum 200" — each published bound, and one step past each. The member
    // carries no modelled range, so the bound is this handler's to enforce, under the
    // `InvalidParameterValue` this front door answers a value a member does not accept
    // with.
    for (case, value, status) in [
        ("one below the published minimum", "0", 400),
        ("the published minimum", "1", 200),
        ("the published maximum", "200", 200),
        ("one above the published maximum", "201", 400),
    ] {
        let response = call(&router, ACTION, &[("MaxRecords", value.to_string())]).await;
        if status == 200 {
            let body = expect_ok(case, response);
            assert!(
                !reported(&body).is_empty(),
                "case {case:?}: a page inside the published bounds carries entries, got {body}"
            );
        } else {
            let body = expect_error(case, response, status, INVALID_PARAMETER_VALUE);
            let message = text(&body, "Message");
            assert!(
                message.contains("MaxRecords") && message.contains("200"),
                "case {case:?}: the refusal must name the member and its bounds, got \
                 {message:?}"
            );
        }
    }

    // The `Marker` walks the report exactly once, whatever the page size: one entry a page
    // and the whole report in one page answer the same entries in the same order.
    let by_ones = whole_catalogue(&router)
        .await
        .iter()
        .map(Platform::pair)
        .collect::<Vec<_>>();
    let in_one_page = walk(
        &router,
        "every platform version in one page",
        200,
        &[("IncludeAll", "true".to_string())],
    )
    .await
    .iter()
    .map(Platform::pair)
    .collect::<Vec<_>>();
    assert_eq!(
        by_ones, in_one_page,
        "case \"paging\": the Marker must walk every entry exactly once, in the report's \
         order"
    );

    // A `Marker` no prior page issued is refused rather than resynchronised onto a page the
    // caller cannot place.
    let body = expect_error(
        "a Marker no prior page issued",
        call(&router, ACTION, &[("Marker", "not-a-marker-this-report-issued")]).await,
        400,
        INVALID_PARAMETER_VALUE,
    );
    let message = text(&body, "Message");
    assert_eq!(
        message,
        invalid_marker_message(),
        "case \"a Marker no prior page issued\": expected this front door's invalid-marker \
         sentence, got {message:?}"
    );
}

#[tokio::test]
async fn a_request_this_report_cannot_serve_is_refused() {
    let router = emulator();

    // `Filters`: "This parameter isn't currently supported." Refusing it is what keeps a
    // caller from reading an unfiltered report as a filtered one.
    let body = expect_error(
        "a filter this report does not support",
        call(
            &router,
            ACTION,
            &[
                ("Filters.Filter.1.Name", "engine".to_string()),
                ("Filters.Filter.1.Values.Value.1", "aurora-mysql".to_string()),
            ],
        )
        .await,
        400,
        VALIDATION_EXCEPTION,
    );
    assert!(
        text(&body, "Message").contains("Filters"),
        "case \"a filter this report does not support\": the refusal must name the member, \
         got {body}"
    );

    // `Engine` RESOLVES an engine family, so a value that names no engine of the published
    // vocabulary is refused rather than answered with an empty report — a published name
    // spelled in another case included, since the vocabulary publishes each name in lower
    // case.
    for (case, value) in [
        ("a value that is no engine", "not-a-real-engine"),
        ("a near miss on a published name", "aurora_postgresql"),
        ("a published name in another case", "Aurora-MySQL"),
    ] {
        let body = expect_error(
            case,
            call(&router, ACTION, &[("Engine", value)]).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&body, "Message");
        assert_eq!(
            message,
            unresolved_engine_name_message(value),
            "case {case:?}: expected this front door's unresolved-engine sentence, got \
             {message:?}"
        );
        assert!(
            reported(&body).is_empty(),
            "case {case:?}: a refusal carries no platform version at all, got {body}"
        );
    }
}

#[tokio::test]
async fn the_report_is_a_read_and_answers_the_same_twice() {
    let router = emulator();

    let params: Vec<(&str, String)> = vec![("IncludeAll", "true".to_string())];
    let first = expect_ok("the first read", call(&router, ACTION, &params).await);
    let second = expect_ok("the second read", call(&router, ACTION, &params).await);
    // Everything the report carries about each entry, bar the per-response request id the
    // envelope stamps: the entries, their order, and every member each one reports.
    let members = |body: &str| {
        reported(body)
            .into_iter()
            .map(|entry| {
                (
                    entry.engine,
                    entry.version,
                    entry.description,
                    entry.status,
                    entry.is_default,
                    entry.min_capacity.to_string(),
                    entry.max_capacity.to_string(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        members(&first),
        members(&second),
        "case \"two reads\": a report must not change what a later caller sees"
    );
}

/// The report serves each engine's platform versions NEWEST first, and that order is a
/// property of the REPORT rather than of one request: it holds whichever engine is asked
/// for, whether or not the versions no longer in use are included, and across a paged walk.
///
/// A client reads this report to learn which platform version to adopt next, so the newest
/// release of a platform is the first row of that platform's entries; the cases below differ
/// along what the rule generalises over — the engine asked for, whether retired versions are
/// in the report, and the page size the report is read through.
#[tokio::test]
async fn each_engines_platform_versions_are_served_newest_first() {
    let router = emulator();

    /// One reading of the report: the case it stands for, the engine asked for (`None` for
    /// every engine), whether retired versions are asked for, and the page size the report is
    /// walked with (`MaxRecords` admits "Minimum 1, maximum 200").
    struct Reading {
        case: &'static str,
        engine: Option<&'static str>,
        include_all: bool,
        page_size: usize,
    }

    let readings = [
        Reading {
            case: "every engine, the versions in use, in one page",
            engine: None,
            include_all: false,
            page_size: 200,
        },
        Reading {
            case: "every engine, retired versions included, in one page",
            engine: None,
            include_all: true,
            page_size: 200,
        },
        Reading {
            case: "one engine, retired versions included, one entry per page",
            engine: Some(SERVERLESS_V2_ENGINES[1]),
            include_all: true,
            page_size: 1,
        },
        Reading {
            case: "the other engine, the versions in use, two entries per page",
            engine: Some(SERVERLESS_V2_ENGINES[0]),
            include_all: false,
            page_size: 2,
        },
    ];

    for reading in readings {
        let mut extra: Vec<(&str, String)> = Vec::new();
        if let Some(engine) = reading.engine {
            extra.push(("Engine", engine.to_string()));
        }
        if reading.include_all {
            extra.push(("IncludeAll", "true".to_string()));
        }
        let entries = walk(&router, reading.case, reading.page_size, &extra).await;
        assert!(
            !entries.is_empty(),
            "case {:?}: the report publishes platform versions, got none",
            reading.case
        );

        for engine in PLATFORM_ENGINES {
            let numbers: Vec<u32> = entries
                .iter()
                .filter(|entry| entry.engine == engine)
                .map(|entry| {
                    entry.version.parse::<u32>().unwrap_or_else(|_| {
                        panic!(
                            "case {:?}: a platform version is a whole number, got {:?}",
                            reading.case, entry.version
                        )
                    })
                })
                .collect();
            if numbers.is_empty() {
                continue;
            }
            let mut newest_first = numbers.clone();
            newest_first.sort_unstable();
            newest_first.dedup();
            newest_first.reverse();
            assert_eq!(
                numbers, newest_first,
                "case {:?}: {engine}'s platform versions are served newest first, once each, \
                 got {numbers:?}",
                reading.case
            );
        }
    }
}
