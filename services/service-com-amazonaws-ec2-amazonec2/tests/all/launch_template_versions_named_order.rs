// SPDX-License-Identifier: CC0-1.0

//! WHICH ROW a described launch template version lands in, and what that row carries — driven
//! end to end over the wire the service speaks (`ec2Query`) through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! RULE under test: `DescribeLaunchTemplateVersions` answers a request that NAMES the versions
//! it asks for (`Versions`, on the wire `LaunchTemplateVersion.N`) ITEM FOR ITEM — each named
//! version is reported at the position its own entry holds, a version named twice reported
//! once at the first of them — while a request that names none enumerates the template's
//! versions newest first; and whichever row a version lands in, that row carries THAT
//! version's own number, its own `defaultVersion` flag (true for exactly the version the
//! template's `DefaultVersionNumber` names) and its own stored launch parameters. SOURCE: the
//! recorded answers of this operation, which carry a named pair in the order the request named
//! it and an enumerated page newest first.
//!
//! Each row is a distinct input along what the rule generalises over: how the request selects
//! versions (numbers oldest first, the same numbers newest first, numbers out of order, a
//! number repeated, either alias, an alias beside a number, an alias beside the number it
//! resolves to, every version at once, and no version at all), and — in the second test — the
//! page size that cuts a named selection.
//!
//! Nothing here waits on the wall clock, and nothing reaches into the state struct: a response
//! that is not computed from persisted state cannot pass.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, indexed};
use super::wire::{child, child_text, document};

/// The Region every call here is signed for. A launch template carries no Region member, so
/// the Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// An AMI id of the right FORM for the launch parameters every version carries: a launch
/// template stores its parameters without resolving them, so which image it names is not the
/// subject.
const SOME_AMI: &str = "ami-00000000000000001";

/// The instance type version `n` carries, so a reported row is told apart by its own stored
/// launch parameters as well as by its number. Index 0 is version 1.
const INSTANCE_TYPES: [&str; 5] = ["t3.nano", "t3.micro", "t3.small", "t3.medium", "t3.large"];

/// How many versions the template every test here builds holds.
const VERSIONS_HELD: i64 = 5;

/// The version the template's default is MOVED onto, so `defaultVersion` is neither the oldest
/// nor the newest version and a row that carried another version's flag is visible.
const DEFAULT_VERSION: i64 = 3;

/// A `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One `LaunchTemplateData.<member>` parameter.
fn data(member: &str, value: &str) -> (String, String) {
    p(&format!("LaunchTemplateData.{member}"), value)
}

/// One call that has to succeed, as the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One reported row: the version it names, whether it is flagged as the template's default,
/// and the instance type its own launch parameters carry.
#[derive(Debug, PartialEq, Eq)]
struct ReportedRow {
    number: i64,
    default_version: Option<String>,
    instance_type: Option<String>,
}

/// Every row a `DescribeLaunchTemplateVersions` body carries, in the order the body carries
/// them. A reported version is the element with a `versionNumber` child of its own, so nothing
/// is read out of a shape that merely shares a member name.
fn reported_rows(case: &str, body: &str) -> Vec<ReportedRow> {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child(*node, "versionNumber").is_some())
        .map(|node| ReportedRow {
            number: child_text(node, "versionNumber")
                .and_then(|number| number.parse::<i64>().ok())
                .unwrap_or_default(),
            default_version: child_text(node, "defaultVersion"),
            instance_type: child(node, "launchTemplateData")
                .and_then(|stored| child_text(stored, "instanceType")),
        })
        .collect()
}

/// The row version `number` must be reported as, wherever the request puts it.
fn wanted(number: i64) -> ReportedRow {
    ReportedRow {
        number,
        default_version: Some(if number == DEFAULT_VERSION { "true" } else { "false" }.to_string()),
        instance_type: INSTANCE_TYPES
            .get(usize::try_from(number - 1).unwrap_or_default())
            .map(|instance_type| (*instance_type).to_string()),
    }
}

/// One template named `name` holding [`VERSIONS_HELD`] versions — version `n` carrying the
/// instance type of its own number — with its default version moved onto [`DEFAULT_VERSION`].
/// Answers the id it was minted with.
async fn template_with_versions(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            data("ImageId", SOME_AMI),
            data("InstanceType", INSTANCE_TYPES[0]),
        ],
    )
    .await;
    let launch_template_id = element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the id it minted: {body}"));
    for number in 2..=VERSIONS_HELD {
        let index = usize::try_from(number - 1).unwrap_or_default();
        ok(
            case,
            router,
            "CreateLaunchTemplateVersion",
            &[
                p("LaunchTemplateId", &launch_template_id),
                data("InstanceType", INSTANCE_TYPES[index]),
            ],
        )
        .await;
    }
    ok(
        case,
        router,
        "ModifyLaunchTemplate",
        &[
            p("LaunchTemplateId", &launch_template_id),
            p("SetDefaultVersion", &DEFAULT_VERSION.to_string()),
        ],
    )
    .await;
    launch_template_id
}

/// `DescribeLaunchTemplateVersions` for one template, naming `named` as its `Versions`.
async fn describe(
    case: &str,
    router: &MultiServiceRouter,
    launch_template_id: &str,
    named: &[&str],
    extra: &[(String, String)],
) -> String {
    let mut params = vec![p("LaunchTemplateId", launch_template_id)];
    params.extend(indexed("LaunchTemplateVersion", named));
    params.extend(extra.iter().cloned());
    ok(case, router, "DescribeLaunchTemplateVersions", &params).await
}

/// One selection row: what it covers, the `Versions` entries the request names, and the
/// version numbers the answer must carry in that order.
struct SelectionRow {
    case: &'static str,
    named: &'static [&'static str],
    expected: &'static [i64],
}

/// The selections the rule spans, each with the order its answer must come in.
const SELECTIONS: [SelectionRow; 10] = [
    SelectionRow {
        case: "three numbers named oldest first",
        named: &["1", "2", "3"],
        expected: &[1, 2, 3],
    },
    SelectionRow {
        case: "the same three numbers named newest first",
        named: &["3", "2", "1"],
        expected: &[3, 2, 1],
    },
    SelectionRow {
        case: "numbers named in neither order",
        named: &["4", "1", "5"],
        expected: &[4, 1, 5],
    },
    SelectionRow {
        case: "a number named twice is reported once, at the first entry that named it",
        named: &["5", "2", "5"],
        expected: &[5, 2],
    },
    SelectionRow {
        case: "the aliases, the default named first",
        named: &["$Default", "$Latest"],
        expected: &[DEFAULT_VERSION, VERSIONS_HELD],
    },
    SelectionRow {
        case: "the aliases, the latest named first",
        named: &["$Latest", "$Default"],
        expected: &[VERSIONS_HELD, DEFAULT_VERSION],
    },
    SelectionRow {
        case: "a number beside an alias",
        named: &["2", "$Latest"],
        expected: &[2, VERSIONS_HELD],
    },
    SelectionRow {
        case: "an alias beside the number it resolves to names one version",
        named: &["$Default", "3"],
        expected: &[DEFAULT_VERSION],
    },
    SelectionRow {
        case: "every version held, named oldest first",
        named: &["1", "2", "3", "4", "5"],
        expected: &[1, 2, 3, 4, 5],
    },
    SelectionRow {
        case: "no version named enumerates the template newest first",
        named: &[],
        expected: &[5, 4, 3, 2, 1],
    },
];

/// RULE: each row of the answer is the version the request named at that position — carrying
/// that version's own number, default flag and launch parameters — and a request that names no
/// version enumerates the template newest first.
#[tokio::test]
async fn each_row_is_the_version_the_request_named_at_that_position() {
    let (router, _engine) = super::ec2_query::emulator();
    let launch_template_id = template_with_versions("setup", &router, "named.order").await;

    for row in &SELECTIONS {
        let case = row.case;
        let body = describe(case, &router, &launch_template_id, row.named, &[]).await;
        let reported = reported_rows(case, &body);
        let expected: Vec<ReportedRow> = row.expected.iter().map(|number| wanted(*number)).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the rows {expected:?} in that order, got {reported:?} in \
             body {body}"
        );

        // A read changes nothing: the same request answers the same rows in the same order.
        let again = describe(case, &router, &launch_template_id, row.named, &[]).await;
        assert_eq!(
            reported_rows(case, &again),
            reported,
            "case {case:?}: two reads of one template must answer the same rows in the same \
             order, got body {again}"
        );
    }
}

/// RULE across a PAGE BOUNDARY: a page carries at most `MaxResults` rows and its token resumes
/// the same order, so a walk of the pages reports every selected version once, in the order
/// the request named them.
///
/// The rows are the page sizes that cut a named selection at every position, including one
/// page size past the versions it names.
#[tokio::test]
async fn a_token_resumes_the_order_the_request_named() {
    let (router, _engine) = super::ec2_query::emulator();
    let launch_template_id = template_with_versions("setup", &router, "named.paged").await;
    let named: [&str; 4] = ["4", "1", "5", "2"];
    let expected: Vec<i64> = vec![4, 1, 5, 2];

    for page_size in 1..=named.len() + 1 {
        let case = format!("{} versions named, MaxResults={page_size}", named.len());
        let mut walked: Vec<i64> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut extra = vec![p("MaxResults", &page_size.to_string())];
            if let Some(cursor) = &token {
                extra.push(p("NextToken", cursor));
            }
            let body = describe(&case, &router, &launch_template_id, &named, &extra).await;
            let reported: Vec<i64> = reported_rows(&case, &body)
                .into_iter()
                .map(|row| row.number)
                .collect();
            assert!(
                reported.len() <= page_size,
                "case {case:?}: a page carries at most {page_size} versions, got {reported:?} \
                 in body {body}"
            );
            walked.extend(reported);
            token = element(&body, "nextToken");
            pages += 1;
            assert!(
                pages <= named.len() + 1,
                "case {case:?}: the walk must terminate, got {walked:?} so far"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, expected,
            "case {case:?}: walking the pages must report every named version once, in the \
             order the request named them, got {walked:?}"
        );
    }
}
