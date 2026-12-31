// SPDX-License-Identifier: CC0-1.0

//! WHICH (prefix, display name) pairs a service-last-accessed report enumerates around the
//! prefixes one product publishes several of, read end to end over the awsQuery wire.
//!
//! RULE: a service-last-accessed report enumerates one entry per published prefix
//! access-advisor data COVERS, ascending by namespace, each under the display name that data
//! publishes for the prefix — so the entry at a position is the (prefix, name) pair AWS reports
//! there, a prefix the data does not cover is enumerated nowhere while it still NAMES a service
//! a read taking a `ServiceNamespace` accepts, and an entry carried for an uncovered prefix (or
//! a covered one left out) pushes every later entry of the report one place along.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: whether the data
//! covers the prefix, whether the prefix is a product's own or one of the several a product
//! publishes (a machine-learning capability reported in its own right, a data-plane capability
//! reported in its own right too, a facade that acts on another service's resources, a prefix a
//! service was renamed to whose data is reported under the prefix it was published under first,
//! a shell whose commands are reported under the prefixes of the services they reach),
//! how the display name
//! relates to the prefix (a name the prefix spells, a name carrying a second name in
//! parentheses, a name of the product that owns the capability), and where in the ascending
//! order the row sits — three neighbourhoods of it, not one.
//!
//! What the sibling suites own and this one does not repeat: the whole covered subset and the
//! App*/A* neighbourhood (`tests/all/access_advisor_covered_services.rs`,
//! `tests/all/access_advisor_service_names.rs`), the positions read across several page sizes
//! and through a `Marker` (`tests/all/access_advisor_reported_membership.rs`), the acceptance of
//! an uncovered prefix by the read that reports on ONE service
//! (`tests/all/access_advisor_catalog_coverage.rs`) and the report's job lifecycle and paging
//! (`tests/all/service_last_accessed_details.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`, `elements`, `await_completed_report`,
//! `read_report_page`) is the one `tests/all/user_lifecycle.rs` owns and every suite in this
//! crate shares.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{
    await_completed_report, call, element, elements, read_report_page, router,
};

/// A grant reaching every service, so the report about the principal carrying it enumerates
/// every service access-advisor data covers.
const EVERY_ACTION: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#;

/// `maxItemsType` admits a thousand, which the whole enumeration fits inside — so one read
/// carries it all and a position in the page is a position in the report.
const WHOLE_REPORT: usize = 1_000;

/// `(the published prefix, the display name it is published under, whether a report enumerates
/// an entry for it)`.
///
/// SOURCE: the catalog this crate serves the report from (`state::PUBLISHED_SERVICES`, whose own
/// source is the Service Authorization Reference that
/// `ServiceLastAccessed$ServiceNamespace` points at, as access-advisor data reports those
/// prefixes). The rows span the three neighbourhoods this suite is about — the clean-room
/// collaboration product's two prefixes, the content-delivery and resource-API prefixes beside
/// them, the development product's own prefix beside its two capability prefixes, and the
/// big-data and search prefixes — and both sides of the covered subset in each, including rows
/// the report's own evidence never cited (`cloudformation`, `codestar-connections`, `es`), and
/// the capability prefix the data does not cover beside the two of the same family it does
/// (`codeguru-security`).
const CATALOG_ROWS: &[(&str, &str, bool)] = &[
    ("chime", "Amazon Chime", true),
    ("cleanrooms", "AWS Clean Rooms", true),
    ("cleanrooms-ml", "AWS Clean Rooms ML", true),
    ("cloud9", "AWS Cloud9", true),
    ("cloudcontrolapi", "AWS Cloud Control API", false),
    ("cloudformation", "AWS CloudFormation", true),
    ("cloudfront", "Amazon CloudFront", true),
    ("cloudfront-keyvaluestore", "Amazon CloudFront KeyValueStore", true),
    ("cloudshell", "AWS CloudShell", false),
    ("cloudtrail", "AWS CloudTrail", true),
    ("codecatalyst", "Amazon CodeCatalyst", true),
    ("codecommit", "AWS CodeCommit", true),
    ("codeconnections", "AWS CodeConnections", true),
    ("codeguru-security", "Amazon CodeGuru Security", false),
    ("codepipeline", "AWS CodePipeline", true),
    ("codestar", "AWS CodeStar", true),
    ("codestar-connections", "AWS CodeStar Connections", true),
    ("codewhisperer", "Amazon CodeWhisperer", true),
    ("emr-containers", "Amazon EMR on EKS (EMR Containers)", true),
    ("emr-serverless", "Amazon EMR Serverless", true),
    ("entityresolution", "AWS Entity Resolution", false),
    ("es", "Amazon OpenSearch Service", true),
];

/// Runs of prefixes whose entries are CONSECUTIVE in the report, in this order.
///
/// Each run straddles the place a prefix the data does not cover sits in the published order —
/// the resource-API facade and the browser shell in the first (beside the key-value capability
/// the data DOES cover), the prefix one service was renamed to in the second, the two capability
/// prefixes of one development product around its own prefix in the third, and the row between
/// the big-data and search prefixes in the fourth — so an entry enumerated for an uncovered
/// prefix, or one missing for a covered prefix, is caught here as the one-place shift it is
/// rather than being read as the service at the next position.
const CONSECUTIVE_RUNS: &[&[&str]] = &[
    &[
        "chime",
        "cleanrooms",
        "cleanrooms-ml",
        "cloud9",
        "clouddirectory",
        "cloudformation",
        "cloudfront",
        "cloudfront-keyvaluestore",
        "cloudhsm",
        "cloudsearch",
        "cloudtrail",
        "cloudwatch",
        "codeartifact",
    ],
    &[
        "codebuild",
        "codecatalyst",
        "codecommit",
        "codeconnections",
        "codedeploy",
        "codeguru-profiler",
    ],
    &[
        "codeguru-reviewer",
        "codepipeline",
        "codestar",
        "codestar-connections",
        "codestar-notifications",
        "codewhisperer",
        "cognito-identity",
    ],
    &["emr-containers", "emr-serverless", "es", "events"],
];

/// Create the principal the report is about, holding [`EVERY_ACTION`], and answer its ARN.
async fn principal(router: &MultiServiceRouter, user_name: &str) -> String {
    let (status, body) = call(router, "CreateUser", &[("UserName", user_name)]).await;
    assert_eq!(status, 200, "CreateUser must succeed, got {status}: {body}");
    let arn = element(&body, "Arn");
    let (status, body) = call(
        router,
        "PutUserPolicy",
        &[
            ("UserName", user_name),
            ("PolicyName", "reaches-everything"),
            ("PolicyDocument", EVERY_ACTION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "PutUserPolicy must succeed, got {status}: {body}"
    );
    arn
}

/// The whole report about `arn`, once the generation the clock owes it is due: the namespace and
/// the display name of every entry, in the order the report enumerates them.
async fn whole_report(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> (Vec<String>, Vec<String>) {
    let (status, body) = call(router, "GenerateServiceLastAccessedDetails", &[("Arn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GenerateServiceLastAccessedDetails must succeed, got {status}: {body}"
    );
    let job_id = element(&body, "JobId");
    await_completed_report(router, case, &job_id).await;
    let page = read_report_page(router, case, &job_id, Some(WHOLE_REPORT), None).await;
    assert!(
        !page.is_truncated,
        "case {case:?}: the whole enumeration must fit in one page of {WHOLE_REPORT}"
    );
    (page.namespaces, page.names)
}

/// RULE, row by row: a prefix the data covers is enumerated exactly once, under the display name
/// the data publishes for it and at the position that prefix has in the covered subset; a prefix
/// it does not cover is enumerated nowhere while still naming a service the catalog publishes.
#[tokio::test]
async fn each_catalog_row_is_reported_exactly_where_and_as_the_data_publishes_it() {
    let router = router();
    let arn = principal(&router, "advisor-catalog-rows").await;
    let (namespaces, names) = whole_report(&router, "the catalog rows", &arn).await;
    let covered: Vec<&str> = state::last_accessed_services()
        .map(|service| service.service_namespace)
        .collect();

    for (namespace, service_name, reported) in CATALOG_ROWS {
        let published = state::published_service(namespace).unwrap_or_else(|| {
            panic!("case {namespace:?}: the catalog must publish this prefix")
        });
        assert_eq!(
            published.service_name, *service_name,
            "case {namespace:?}: expected the published name {service_name:?}, got {:?}",
            published.service_name
        );

        let positions: Vec<usize> = namespaces
            .iter()
            .enumerate()
            .filter(|(_, enumerated)| *enumerated == namespace)
            .map(|(at, _)| at)
            .collect();
        if !reported {
            assert!(
                positions.is_empty(),
                "case {namespace:?}: a prefix the data does not cover is enumerated nowhere, got \
                 it at {positions:?} of {} entries",
                namespaces.len()
            );
            continue;
        }

        assert_eq!(
            positions.len(),
            1,
            "case {namespace:?}: expected the report to enumerate it exactly once, got it at \
             {positions:?}"
        );
        let at = positions[0];
        assert_eq!(
            names[at], *service_name,
            "case {namespace:?}: expected the published display name {service_name:?}, got {:?}",
            names[at]
        );
        let expected = covered
            .iter()
            .position(|enumerated| enumerated == namespace)
            .unwrap_or_else(|| panic!("case {namespace:?}: the catalog must cover this prefix"));
        assert_eq!(
            at, expected,
            "case {namespace:?}: expected it at the covered subset's position {expected}, got {at}"
        );
    }
}

/// RULE, positionally: the entries of a run straddling a prefix the data does not cover are
/// CONSECUTIVE and ascending, so a client reading the report by position finds the service AWS
/// reports there rather than its neighbour.
#[tokio::test]
async fn the_runs_straddling_an_uncovered_prefix_are_consecutive_and_ascending() {
    let router = router();
    let arn = principal(&router, "advisor-catalog-runs").await;
    let (namespaces, _) = whole_report(&router, "the straddling runs", &arn).await;

    for run in CONSECUTIVE_RUNS {
        let case = format!("the run from {:?}", run[0]);
        let first = namespaces
            .iter()
            .position(|enumerated| enumerated == run[0])
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the report must enumerate {:?}, got {} entries",
                    run[0],
                    namespaces.len()
                )
            });
        let found: Vec<&str> = namespaces
            .iter()
            .skip(first)
            .take(run.len())
            .map(String::as_str)
            .collect();
        assert_eq!(
            found, *run,
            "case {case:?}: expected the consecutive run {run:?}, got {found:?}"
        );
    }

    // One ascending enumeration, each prefix once: the order the positions above are decided by
    // ("by default, the list is sorted by service namespace").
    for pair in namespaces.windows(2) {
        assert!(
            pair[0] < pair[1],
            "case \"the whole enumeration\": expected ascending namespaces, got {:?} before {:?}",
            pair[0],
            pair[1]
        );
    }
}

/// RULE, the other half for an uncovered prefix: it still NAMES a service, so the read that takes
/// a LIST of namespaces accepts it and answers for the namespace asked about.
#[tokio::test]
async fn an_uncovered_prefix_is_still_a_namespace_a_read_accepts() {
    let router = router();
    let arn = principal(&router, "advisor-catalog-uncovered").await;

    for (namespace, _, reported) in CATALOG_ROWS {
        if *reported {
            continue;
        }
        let (status, body) = call(
            &router,
            "ListPoliciesGrantingServiceAccess",
            &[
                ("Arn", arn.as_str()),
                ("ServiceNamespaces.member.1", namespace),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {namespace:?}: a read naming the prefix must accept it, got {status}: {body}"
        );
        assert_eq!(
            elements(&body, "ServiceNamespace"),
            vec![(*namespace).to_string()],
            "case {namespace:?}: expected the namespace asked about, got {body}"
        );
    }
}
