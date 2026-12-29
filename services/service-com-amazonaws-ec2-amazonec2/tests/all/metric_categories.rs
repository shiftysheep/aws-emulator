// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the metric category slice: `CreateMetricCategory` and
//! `DescribeMetricCategories`, driven over the wire the service actually speaks — `ec2Query`,
//! through the crate's shared [`super::ec2_query`] harness.
//!
//! The rules under test are:
//!
//! 1. `CreateMetricCategory` MINTS A CATEGORY FROM THE REQUEST and
//!    `DescribeMetricCategories` REPORTS THE STORE: the metric names round-trip in the order
//!    the request listed them ("the two names for a measurement are separate entries, and you
//!    can include both"), the tags round-trip, and the id is the service's own;
//! 2. `DescribeMetricCategories` NARROWS: by `MetricCategoryIds`, and by every filter name it
//!    answers — `metric-name`, which selects a category holding ANY of the named metrics,
//!    plus the tag filter family — with values ORed inside one entry and entries ANDed with
//!    each other, and a filter name it does not answer refused;
//! 3. an id that names no metric category of the account is refused with
//!    `InvalidMetricCategoryId.NotFound`, whatever the id looks like, while an account that
//!    simply holds no category is reported as holding none;
//! 4. "if you specify IDs, you can't specify `MaxResults` or `NextToken`"
//!    (`DescribeMetricCategoriesRequest$MetricCategoryIds`): either pair is refused with
//!    `InvalidParameterCombination`, and a request that names its categories is answered with
//!    EVERY one of them and no page token, more ids than one page holds included;
//! 5. the report PAGES: `MaxResults` bounds a page, `NextToken` resumes it, and walking the
//!    pages visits every category exactly once;
//! 6. one `ClientToken` names one category, a token replayed with a DIFFERENT request is
//!    refused, and `DryRun` answers `DryRunOperation` without storing anything;
//! 7. the create holds the request to every bound the crate publishes — a value AT the bound
//!    is stored, one PAST it is refused — and a category with no metric in it is refused as a
//!    missing parameter.
//!
//! Each table row is a distinct input along what the rule generalises over — how many metric
//! names a category holds and how long one is, which filter selects, how many values one
//! entry carries, which page size, which shape of unknown id. The recorded units this slice
//! was filed from are ONE row each of the tables in
//! [`metric_names_and_tags_round_trip_through_the_describe`] and
//! [`naming_ids_refuses_a_page_size_or_a_page_token`].

use ec2::state::{
    MAX_METRICS_PER_METRIC_CATEGORY, MAX_METRIC_CATEGORIES_PAGE_SIZE,
    MAX_METRIC_CATEGORY_METRIC_NAME_CHARS, METRIC_CATEGORY_TAGGABLE_RESOURCE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, filters, indexed,
    tag_specification};

/// The Region every call here is signed for. A metric category's modelled shape names no
/// Region, so the Region only selects the envelope.
const REGION: &str = "us-west-2";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One row of the create table: `(case, the metric names the request lists, the tags it
/// assigns)`.
type CreateRow<'a> = (&'a str, Vec<&'a str>, Vec<(&'a str, &'a str)>);

/// One row of a describe table: `(case, the describe parameters, the ids it must select)`.
type SelectorRow = (&'static str, Params, Vec<String>);

/// One row of a refusal table: `(case, the request parameters, the message it is refused
/// with)`.
type RefusalRow = (&'static str, Params, &'static str);

/// One row of a bound table: `(case, the request parameters that sit one past a bound)`.
type BoundRow = (&'static str, Params);

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

async fn create(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "CreateMetricCategory", params).await
}

async fn describe(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "DescribeMetricCategories", params).await
}

/// The `Metric.N` form fields for the metric names a create asks for.
fn metrics(names: &[&str]) -> Params {
    indexed("Metric", names)
}

/// A `MetricCategoryId` is `mc-` followed by 8 or 17 lowercase hex digits, the short and the
/// long EC2 id form.
fn is_metric_category_id(candidate: &str) -> bool {
    let Some(suffix) = candidate.strip_prefix("mc-") else {
        return false;
    };
    matches!(suffix.len(), 8 | 17)
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The inner text of the first `<name …>…</name>` element, whose own tag MAY carry
/// attributes. Read from the tag's own closing bracket, so a read scoped to such a block
/// finds the block rather than the first element of that name in the whole document.
fn block_of<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let at = body.find(&open)?;
    let opened = body[at..].find('>')? + at + 1;
    let end = body[opened..].find(&close)? + opened;
    body.get(opened..end)
}

/// The metric names one reported category carries, in the order the answer lists them.
fn reported_metrics(body: &str) -> Vec<String> {
    block_of(body, "metricSet").map_or_else(Vec::new, |set| elements(set, "item"))
}

/// The `(key, value)` tags one reported category carries, in the order the answer lists them.
fn reported_tags(body: &str) -> Vec<(String, String)> {
    let Some(set) = block_of(body, "tagSet") else {
        return Vec::new();
    };
    elements(set, "key")
        .into_iter()
        .zip(elements(set, "value"))
        .collect()
}

/// Create one category and answer the id it was minted with, failing the case when the create
/// did not succeed or did not report an id of this service's own.
async fn created_id(router: &MultiServiceRouter, case: &str, params: &[(String, String)]) -> String {
    let (status, body) = create(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateMetricCategory, got {status} with body \
         {body}"
    );
    let id = element(&body, "metricCategoryId").unwrap_or_default();
    assert!(
        is_metric_category_id(&id),
        "case {case:?}: expected a minted metric category id, got {id:?} in {body}"
    );
    id
}

/// The ids a describe answer reports, in the order it reports them.
fn reported_ids(body: &str) -> Vec<String> {
    elements(body, "metricCategoryId")
}

/// Rule 1: every member the create sets round-trips through `DescribeMetricCategories`, in
/// the order the request listed the metric names, under an id the service minted.
///
/// The rows differ along what the rule generalises over: how MANY names a category holds, how
/// long one is, which characters it carries (a CloudWatch metric name and the OpenTelemetry
/// name of the same measurement are separate entries, and both may be given), and how many
/// tags come with it.
#[tokio::test]
async fn metric_names_and_tags_round_trip_through_the_describe() {
    let router = emulator();
    let long_name = "m".repeat(MAX_METRIC_CATEGORY_METRIC_NAME_CHARS);
    let rows: Vec<CreateRow<'_>> = vec![
        ("one metric name, no tag", vec!["CPUUtilization"], Vec::new()),
        (
            "the CloudWatch and OpenTelemetry names of one measurement",
            vec!["CPUUtilization", "system.cpu.utilization"],
            vec![("Name", "both-names")],
        ),
        (
            "several names and several tags",
            vec![
                "mem_used_percent",
                "disk_used_percent",
                "netstat_tcp_established",
            ],
            vec![("Name", "fleet"), ("Owner", "platform"), ("Tier", "gold")],
        ),
        (
            "a name at the longest this emulator stores",
            vec![long_name.as_str()],
            Vec::new(),
        ),
    ];

    for (case, names, tags) in rows {
        let mut params = metrics(&names);
        params.extend(tag_specification(METRIC_CATEGORY_TAGGABLE_RESOURCE, &tags));
        let (status, created) = create(&router, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateMetricCategory, got {status} with \
             body {created}"
        );
        let id = element(&created, "metricCategoryId").unwrap_or_default();
        assert!(
            is_metric_category_id(&id),
            "case {case:?}: expected a minted metric category id, got {id:?} in {created}"
        );
        let expected_names: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            reported_metrics(&created),
            expected_names,
            "case {case:?}: expected the create to report the metric names it was given, got \
             {created}"
        );

        // The store, read back through the operation that reports it: what the create
        // answered has to be what a later reader sees.
        let (status, described) = describe(&router, &indexed("MetricCategoryId", &[&id])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeMetricCategories, got {status} with \
             body {described}"
        );
        assert_eq!(
            reported_ids(&described),
            vec![id.clone()],
            "case {case:?}: expected the describe to report only the category just created, \
             got {described}"
        );
        assert_eq!(
            reported_metrics(&described),
            expected_names,
            "case {case:?}: expected the describe to report the stored metric names, got \
             {described}"
        );
        let expected_tags: Vec<(String, String)> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let mut described_tags = reported_tags(&described);
        described_tags.sort();
        let mut expected_sorted = expected_tags.clone();
        expected_sorted.sort();
        assert_eq!(
            described_tags, expected_sorted,
            "case {case:?}: expected the describe to report the tags the create assigned, got \
             {described}"
        );
    }
}

/// Rule 2: the describe narrows by the ids it is given and by every filter name it answers,
/// with values ORed inside one entry and entries ANDed with each other — and a name it does
/// not answer is refused rather than read as "no results".
#[tokio::test]
async fn the_describe_narrows_by_ids_and_by_the_filters_it_answers() {
    let router = emulator();

    let mut cpu = metrics(&["CPUUtilization", "system.cpu.utilization"]);
    cpu.extend(tag_specification(
        METRIC_CATEGORY_TAGGABLE_RESOURCE,
        &[("Name", "cpu"), ("Tier", "gold")],
    ));
    let cpu_id = created_id(&router, "the cpu category", &cpu).await;

    let mut memory = metrics(&["mem_used_percent"]);
    memory.extend(tag_specification(
        METRIC_CATEGORY_TAGGABLE_RESOURCE,
        &[("Name", "memory")],
    ));
    let memory_id = created_id(&router, "the memory category", &memory).await;

    let disk_id = created_id(
        &router,
        "the disk category",
        &metrics(&["disk_used_percent", "CPUUtilization"]),
    )
    .await;

    let rows: Vec<SelectorRow> = vec![
        ("no narrowing at all", Vec::new(), {
            let mut all = vec![cpu_id.clone(), memory_id.clone(), disk_id.clone()];
            all.sort();
            all
        }),
        (
            "one id",
            indexed("MetricCategoryId", &[&memory_id]),
            vec![memory_id.clone()],
        ),
        ("two ids", indexed("MetricCategoryId", &[&disk_id, &cpu_id]), {
            let mut both = vec![cpu_id.clone(), disk_id.clone()];
            both.sort();
            both
        }),
        (
            "metric-name selects every category holding that metric",
            filters(&[("metric-name", &["CPUUtilization"])]),
            {
                let mut both = vec![cpu_id.clone(), disk_id.clone()];
                both.sort();
                both
            },
        ),
        (
            "two values of one entry are ORed",
            filters(&[("metric-name", &["mem_used_percent", "disk_used_percent"])]),
            {
                let mut both = vec![memory_id.clone(), disk_id.clone()];
                both.sort();
                both
            },
        ),
        (
            "a metric no category holds selects nothing",
            filters(&[("metric-name", &["nothing_holds_this"])]),
            Vec::new(),
        ),
        (
            "two entries are ANDed",
            filters(&[
                ("metric-name", &["CPUUtilization"]),
                ("tag:Name", &["cpu"]),
            ]),
            vec![cpu_id.clone()],
        ),
        (
            "the tag-key filter of a taggable resource",
            filters(&[("tag-key", &["Tier"])]),
            vec![cpu_id.clone()],
        ),
        (
            "a filter whose value matches nothing stored",
            filters(&[("tag:Name", &["nobody"])]),
            Vec::new(),
        ),
    ];

    for (case, params, expected) in rows {
        let (status, body) = describe(&router, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeMetricCategories, got {status} with \
             body {body}"
        );
        let mut reported = reported_ids(&body);
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the describe to report {expected:?}, got {reported:?} in \
             {body}"
        );
    }

    for name in ["metricName", "metric-names", "MetricName", "tag:"] {
        let (status, body) = describe(&router, &filters(&[(name, &["CPUUtilization"])])).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected an undocumented filter name to be refused, got {status} \
             with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {name:?}: expected InvalidParameterValue, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The filter '{name}' is invalid"),
            "case {name:?}: expected the filter refusal to name the filter, got {body}"
        );
    }
}

/// Rule 3: an id that names no metric category of the account is refused, whatever it looks
/// like — while an account that holds no category at all reports an empty set rather than a
/// failure.
#[tokio::test]
async fn an_unknown_metric_category_id_is_refused_whatever_it_looks_like() {
    let router = emulator();

    let (status, body) = describe(&router, &[]).await;
    assert_eq!(
        status, 200,
        "an account holding no metric category is an answer, got {status} with body {body}"
    );
    assert!(
        reported_ids(&body).is_empty(),
        "an account holding no metric category reports none, got {body}"
    );

    // One stored category, so the refusals below are about resolving the id and not about an
    // empty store.
    let held = created_id(&router, "the held category", &metrics(&["CPUUtilization"])).await;

    let rows = [
        ("the long id form, never minted", "mc-0123456789abcdef0"),
        ("the short id form, never minted", "mc-12345678"),
        ("another resource's id space", "tmf-0123456789abcdef0"),
        ("no id shape at all", "metric-category"),
        ("an empty value", ""),
    ];
    for (case, candidate) in rows {
        let (status, body) = describe(&router, &indexed("MetricCategoryId", &[candidate])).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {candidate:?}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidMetricCategoryId.NotFound",
            "case {case:?}: expected InvalidMetricCategoryId.NotFound for {candidate:?}, got \
             {body}"
        );
        // The category the account DOES hold is untouched by a refused read.
        let (status, after) = describe(&router, &indexed("MetricCategoryId", &[&held])).await;
        assert_eq!(
            (status, reported_ids(&after)),
            (200, vec![held.clone()]),
            "case {case:?}: expected the stored category to still be reported, got {after}"
        );
    }
}

/// Rule 4: "if you specify IDs, you can't specify `MaxResults` or `NextToken`" — either pair
/// is refused, with the sentence EC2 refuses a pair of parameters with.
#[tokio::test]
async fn naming_ids_refuses_a_page_size_or_a_page_token() {
    let router = emulator();
    let mut ids = Vec::new();
    for index in 0..6 {
        ids.push(
            created_id(
                &router,
                "a category to page over",
                &metrics(&[&format!("metric_{index}")]),
            )
            .await,
        );
    }
    ids.sort();

    // A token this service itself minted, so the refusal below is about the COMBINATION and
    // not about the token's shape.
    let (status, first_page) = describe(&router, &[p("MaxResults", "5")]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from a paged DescribeMetricCategories, got {status} with body \
         {first_page}"
    );
    let token = element(&first_page, "nextToken").unwrap_or_default();
    assert!(
        !token.is_empty(),
        "expected a page token while a category follows the page, got {first_page}"
    );

    let rows: Vec<RefusalRow> = vec![
        (
            "one id and a page size",
            vec![p("MetricCategoryId.1", ids[0].clone()), p("MaxResults", "5")],
            "The parameter MetricCategoryIds cannot be used with the parameter MaxResults",
        ),
        (
            "two ids and the largest page size",
            vec![
                p("MetricCategoryId.1", ids[0].clone()),
                p("MetricCategoryId.2", ids[1].clone()),
                p("MaxResults", MAX_METRIC_CATEGORIES_PAGE_SIZE.to_string()),
            ],
            "The parameter MetricCategoryIds cannot be used with the parameter MaxResults",
        ),
        (
            "one id and a page token",
            vec![
                p("MetricCategoryId.1", ids[0].clone()),
                p("NextToken", token.clone()),
            ],
            "The parameter MetricCategoryIds cannot be used with the parameter NextToken",
        ),
    ];

    for (case, params, expected) in rows {
        let (status, body) = describe(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterCombination",
            "case {case:?}: expected InvalidParameterCombination, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the refusal to name both parameters, got {body}"
        );
    }
}

/// Rule 4, the other half: a request that names its categories is answered with EVERY one of
/// them and with no page token — more ids than one page holds included, because the pair that
/// would let a caller send such a token back is refused.
#[tokio::test]
async fn naming_ids_reports_every_one_of_them_rather_than_a_page() {
    let router = emulator();
    let mut held = Vec::new();
    for index in 0..=MAX_METRIC_CATEGORIES_PAGE_SIZE {
        held.push(
            created_id(
                &router,
                "a category named by id",
                &metrics(&[&format!("metric_{index}")]),
            )
            .await,
        );
    }
    held.sort();
    let named: Vec<&str> = held.iter().map(String::as_str).collect();

    let (status, body) = describe(&router, &indexed("MetricCategoryId", &named)).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 for a describe naming every category, got {status} with body {body}"
    );
    assert_eq!(
        reported_ids(&body),
        held,
        "expected every named category to be reported, {} of them",
        held.len()
    );
    assert_eq!(
        element(&body, "nextToken"),
        None,
        "expected no page token for a request that named its categories, got {body}"
    );
}

/// Rule 5: the report pages in id order — `MaxResults` bounds a page, `NextToken` resumes it,
/// and walking the pages visits every category exactly once.
///
/// Paging is what a request that names NO id gets: a request that names its categories cannot
/// be given a page size or a page token at all, so it is answered with every category it
/// named and with no token — asserted in
/// [`naming_ids_reports_every_one_of_them_rather_than_a_page`].
#[tokio::test]
async fn the_report_pages_in_id_order() {
    let router = emulator();
    let mut expected = Vec::new();
    for index in 0..12 {
        expected.push(
            created_id(
                &router,
                "a category to page over",
                &metrics(&[&format!("metric_{index}")]),
            )
            .await,
        );
    }
    expected.sort();

    for page_size in [5usize, 7, MAX_METRIC_CATEGORIES_PAGE_SIZE] {
        let case = format!("a page size of {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut params = vec![p("MaxResults", page_size.to_string())];
            if let Some(resume) = token.as_deref() {
                params.push(p("NextToken", resume));
            }
            let (status, body) = describe(&router, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            let page = reported_ids(&body);
            assert!(
                page.len() <= page_size,
                "case {case:?}: expected at most {page_size} categories in a page, got {} in \
                 {body}",
                page.len()
            );
            walked.extend(page);
            token = element(&body, "nextToken").filter(|value| !value.is_empty());
            if token.is_none() {
                break;
            }
            assert!(
                walked.len() <= expected.len(),
                "case {case:?}: the walk reported more categories than the account holds: \
                 {walked:?}"
            );
        }
        assert_eq!(
            walked, expected,
            "case {case:?}: expected the walk to visit every category once, in id order"
        );
    }
}

/// Rule 6: one `ClientToken` names one category; the same token with a DIFFERENT request is
/// refused; and `DryRun` reports what the request would have done without storing anything.
#[tokio::test]
async fn one_client_token_names_one_category_and_dry_run_writes_nothing() {
    let router = emulator();

    let mut request = metrics(&["CPUUtilization", "system.cpu.utilization"]);
    request.push(p("ClientToken", "a-token-of-this-caller"));
    let first = created_id(&router, "the first create", &request).await;
    let replay = created_id(&router, "the same request again", &request).await;
    assert_eq!(
        first, replay,
        "expected one client token to name one metric category, got {first} and {replay}"
    );

    // A token replayed with a different request names a category the caller did not ask for.
    let mut changed = metrics(&["mem_used_percent"]);
    changed.push(p("ClientToken", "a-token-of-this-caller"));
    let (status, body) = create(&router, &changed).await;
    assert_eq!(
        status, 400,
        "expected a token replayed with a different request to be refused, got {status} with \
         body {body}"
    );
    assert_eq!(
        error_code(&body),
        "IdempotentParameterMismatch",
        "expected IdempotentParameterMismatch, got {body}"
    );

    // Two creates carrying NO token are two categories.
    let plain = metrics(&["disk_used_percent"]);
    let one = created_id(&router, "an untokened create", &plain).await;
    let two = created_id(&router, "an untokened create again", &plain).await;
    assert_ne!(
        one, two,
        "expected a create carrying no client token to mint a new category every time"
    );

    let before = reported_ids(&describe(&router, &[]).await.1);
    let mut dry = metrics(&["netstat_tcp_established"]);
    dry.push(p("DryRun", "true"));
    let (status, body) = create(&router, &dry).await;
    assert_eq!(
        status, 412,
        "expected DryRun to answer DryRunOperation, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "expected DryRunOperation, got {body}"
    );
    assert_eq!(
        reported_ids(&describe(&router, &[]).await.1),
        before,
        "expected a dry run to store nothing"
    );
}

/// Rule 7: the create holds the request to every bound this crate publishes — a request AT a
/// bound is stored and one PAST it is refused — and a category with no metric in it is
/// refused as a missing parameter.
#[tokio::test]
async fn the_create_holds_the_request_to_the_bounds_it_publishes() {
    let router = emulator();

    let (status, body) = create(&router, &[]).await;
    assert_eq!(
        status, 400,
        "expected a create naming no metric to be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "MissingParameter",
        "expected MissingParameter, got {body}"
    );
    assert_eq!(
        error_message(&body),
        ec2::state::missing_required_parameter_message("Metrics"),
        "expected the refusal to name the parameter the request left out, got {body}"
    );

    // AT each bound: stored, and reported with everything the request named.
    let at_the_count_bound: Vec<String> = (0..MAX_METRICS_PER_METRIC_CATEGORY)
        .map(|index| format!("metric_{index}"))
        .collect();
    let names: Vec<&str> = at_the_count_bound.iter().map(String::as_str).collect();
    let id = created_id(&router, "as many metrics as the store holds", &metrics(&names)).await;
    let (_, described) = describe(&router, &indexed("MetricCategoryId", &[&id])).await;
    assert_eq!(
        reported_metrics(&described),
        at_the_count_bound,
        "expected a category at the metric-count bound to report every name, got {described}"
    );

    // One PAST each bound: refused, and nothing stored for it.
    let before = reported_ids(&describe(&router, &[]).await.1);
    let past_the_count_bound: Vec<String> = (0..=MAX_METRICS_PER_METRIC_CATEGORY)
        .map(|index| format!("metric_{index}"))
        .collect();
    let too_many: Vec<&str> = past_the_count_bound.iter().map(String::as_str).collect();
    let long_name = "m".repeat(MAX_METRIC_CATEGORY_METRIC_NAME_CHARS + 1);
    let rows: Vec<BoundRow> = vec![
        ("one metric name too many", metrics(&too_many)),
        ("a metric name one character too long", metrics(&[&long_name])),
        ("a client token one character too long", {
            let mut params = metrics(&["CPUUtilization"]);
            params.push(p("ClientToken", "t".repeat(
                ec2::state::MAX_CLIENT_TOKEN_CHARS + 1,
            )));
            params
        }),
    ];
    for (case, params) in rows {
        let (status, body) = create(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got {body}"
        );
        assert_eq!(
            reported_ids(&describe(&router, &[]).await.1),
            before,
            "case {case:?}: expected a refused create to store nothing"
        );
    }
}
