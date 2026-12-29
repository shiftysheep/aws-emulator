// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows `kendra`, `lex`, `license-manager`, `logs` and `lookoutvision`
//! publish under the codes this catalog did not answer, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers ONE row per quota code
//! AWS publishes for that service, and every member of that row is the one published UNDER THAT
//! CODE — the `QuotaName`, the `Value`, the `Unit`, the `Adjustable` and `GlobalQuota` flags,
//! the window, the `AWS/Usage` series the usage is read from and the `Description`, the last
//! served letter for letter, spacing and closing stop included. A code AWS publishes that
//! resolves to no row makes a limit a client cannot discover, so it reads as unlimited or as
//! nonexistent; a flipped `Adjustable` tells a client an increase can be asked for where AWS
//! refuses one outright; a re-worded or absent sentence reads as a changed quota definition to
//! a client that renders or diffs the catalog.
//!
//! The rows below span what the rule generalises over rather than one recorded response: five
//! service codes; limits from 2 to 200 000; counted planes beside rates published over a
//! one-second window; metered rows beside unmetered ones; rows published both ways round on
//! `Adjustable`; sentences in each service's own voice — a maximum, a total, a sentence with no
//! closing stop, one naming the service's own product and one naming a throttled call; and five
//! CLASS rules asserted over every row of their class rather than row by row (this service's
//! created-per-account totals, its per-scope instance planes, the concurrently-running planes
//! of an account, the planes that name the service's own product, and the whole API-throttle
//! class of `logs`).
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each of
//! the five service codes — AWS's published default-quota data for the code (what `aws
//! service-quotas list-aws-default-service-quotas --service-code <code>` reports) — for which
//! `QuotaCode` publishes which quota and for the name, limit, unit, adjustability, window,
//! usage series and sentence it states, which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members
//! and for the `@length 0..350` bound asserted on every served sentence. A row whose own
//! sentence no source available here states carries the wording of its CLASS, which is a choice
//! of the catalog rather than a published fact, so this suite pins every other member of such a
//! row and asserts only that bound on its text.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, served_facts, Metric, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The five catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["kendra", "lex", "license-manager", "logs", "lookoutvision"];

/// The `AWS/Usage` display name Amazon CloudWatch Logs's call counts are published under: the
/// service's own short name, which is the `Service` dimension the recorded default-quota
/// listing of `logs` carries on every metered throttle row.
const LOGS_USAGE: &str = "Logs";

/// The `AWS/Usage` `CallCount` series one of that service's throttled operations is metered by.
const fn logs_calls(api_name: &'static str) -> Metric {
    call_count(LOGS_USAGE, api_name)
}

/// The rows this suite pins.
const ROWS: &[PublishedRow] = &[
    // kendra — the collapsed result items a query expands, whose published sentence carries NO
    // closing stop, beside the developer-edition indexes of an account, worded by what may be
    // CREATED there, and three planes whose own sentences no source available here states: the
    // featured documents of a featured-results set, the sort configurations of a query and the
    // data sources of a developer-edition index (a hard limit of that edition).
    published_row("kendra", "L-25C6FEE8", "Collapsed results to expand", 20.0)
        .describe("The maximum number of collapsed result items to expand"),
    published_row("kendra", "L-51C776DF", "Developer edition indexes", 10.0).describe(
        "The maximum number of developer edition indexes that can be created per account.",
    ),
    published_row(
        "kendra",
        "L-2BF8365C",
        "Featured documents per featured results set",
        4.0,
    ),
    published_row("kendra", "L-543AB3EE", "Sort configurations", 3.0),
    published_row("kendra", "L-7BC65C3F", "Data sources (developer edition)", 5.0).fixed(),
    // lex — the slots of one intent, a hard limit of the bot definition whose sentence words
    // the plane by what may be CREATED per intent in the account's Region, beside three planes
    // whose own sentences no source available here states: the sample utterances of a slot
    // (the one of the four AWS publishes as adjustable), the total sample-utterance characters
    // of a bot locale and the channel associations of a bot alias.
    published_row("lex", "L-311093B9", "Slots per intent (V2)", 100.0)
        .fixed()
        .describe(
            "The maximum number of slots that you can create per intent in this account in the \
             current Region.",
        ),
    published_row("lex", "L-77D6C60C", "Sample utterances per slot (V2)", 10.0),
    published_row(
        "lex",
        "L-606F3490",
        "Total characters in sample utterances per bot locale (V2)",
        200_000.0,
    )
    .fixed(),
    published_row(
        "lex",
        "L-DA28F59B",
        "Bot channel associations per bot alias (V2)",
        10.0,
    )
    .fixed(),
    // license-manager — the instances one license asset group aggregates for an ACCOUNT, and
    // the account's own rulesets and groups, both published as hard limits worded by what may
    // be created per account; the per-account tracking plane is a row of the class asserted
    // below.
    published_row(
        "license-manager",
        "L-252E35E9",
        "Number of instances aggregated per license asset group per account",
        10_000.0,
    )
    .describe(
        "Total number of instances each license asset group can aggregate usage data for each \
         account.",
    ),
    published_row(
        "license-manager",
        "L-9FC671A7",
        "Custom license asset rulesets per account",
        25.0,
    )
    .fixed()
    .describe("Total number of custom license asset rulesets that can be created per account."),
    published_row(
        "license-manager",
        "L-D603D41E",
        "License asset groups per account",
        25.0,
    )
    .fixed()
    .describe("Total number of license asset groups that can be created per account."),
    published_row(
        "license-manager",
        "L-46604BA1",
        "Number of instances tracked per license asset group per organization per region",
        25_000.0,
    )
    .describe(
        "Total number of instances each license asset group can track and evaluate for each \
         organization in a region.",
    ),
    published_row(
        "license-manager",
        "L-F6FC7130",
        "Number of instances tracked per license asset group per account per region",
        5_000.0,
    ),
    // logs — two SUSTAINED throttle rates, each over the one-second window and metered by its
    // own operation's call count, beside the BURST plane of a third operation, which publishes
    // no window and no series and names its call in the operation's own spelling, and the log
    // groups one Live Tail session may scan, whose sentence carries no closing stop.
    published_row(
        "logs",
        "L-3E4C85B1",
        "ListTagsLogGroup throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(logs_calls("ListTagsLogGroup"))
    .describe(
        "The maximum number of list-tags-log-group calls per second per account/per region",
    ),
    published_row(
        "logs",
        "L-363FC8B0",
        "DeleteMetricFilter throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(logs_calls("DeleteMetricFilter"))
    .describe("The maximum number of delete-metric-filter calls per second per account/per region"),
    published_row(
        "logs",
        "L-AF821D83",
        "DescribeImportTasks throttle limit in transactions per second in a burst",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of DescribeImportTasks calls per second per account/per region in a \
         burst",
    ),
    published_row(
        "logs",
        "L-4A1D48B1",
        "Log groups scanned per Live Tail session",
        10.0,
    )
    .fixed()
    .describe("The maximum number of log groups that can be scanned per Live Tail session"),
    // lookoutvision — the models that may run AT ONCE in an account, the rate of the rest of
    // the API with the anomaly detection left out (published over the one-second window) and
    // the models one project may hold, whose own sentence no source available here states.
    published_row("lookoutvision", "L-82DA2ABD", "Maximum number of running models", 2.0).describe(
        "The maximum number of concurrently running Amazon Lookout for Vision models per AWS \
         account.",
    ),
    published_row(
        "lookoutvision",
        "L-6C6DBBAE",
        "Maximum number of API requests per second, excluding DetectAnomalies",
        5.0,
    )
    .period(1, "SECOND"),
    published_row(
        "lookoutvision",
        "L-1B1011CA",
        "Maximum number of models per project",
        100.0,
    )
    .describe("The maximum number of Amazon Lookout for Vision models per project."),
    published_row(
        "lookoutvision",
        "L-A2F581AB",
        "Maximum number of concurrent model packaging jobs",
        3.0,
    )
    .describe(
        "The maximum number of concurrently running Amazon Lookout for Vision model packaging \
         jobs per AWS account.",
    ),
    published_row(
        "lookoutvision",
        "L-D146B80F",
        "Maximum number of images in a test dataset",
        4000.0,
    )
    .fixed()
    .describe("The maximum number of images that you can have in a test dataset."),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it and the sentence published under it letter for letter, through the listing
/// and through the single default read alike, and under one code of its service only.
#[tokio::test]
async fn every_row_answers_the_members_published_under_its_code() {
    let engine = emulator();

    // Two Regions, because these are facts of the published catalog rather than of one
    // Region's view of it.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in ROWS.iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });

                let wanted = row.expected_facts();
                assert_eq!(
                    served_facts(listed),
                    wanted,
                    "case {case}: expected {wanted}, got {listed}"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {listed}"
                );

                // A sentence a source available here states is pinned verbatim, spacing and
                // closing stop included; one the catalog words from the row's class is pinned
                // only to the modelled bound, because its text is a choice of the catalog.
                let served = listed["Description"].as_str().unwrap_or_default();
                if let Some(sentence) = pinned_sentence(row) {
                    assert_eq!(
                        served, sentence,
                        "case {case}: expected the text published under this code {sentence:?}, \
                         got {listed}"
                    );
                }
                assert!(
                    (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                    "case {case}: a published sentence fits the modelled bound, got {} characters",
                    served.chars().count()
                );

                // The quota is published under this one code of its service...
                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                // ...and the single default read answers the record the listing carries.
                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
            }
        }
    }
}

/// The license-manager planes published as a TOTAL that may be CREATED per account:
/// `(QuotaCode, the counted phrase its sentence states)`.
const CREATED_PER_ACCOUNT_PLANES: &[(&str, &str)] = &[
    ("L-9FC671A7", "custom license asset rulesets"),
    ("L-D603D41E", "license asset groups"),
];

/// RULE over a CLASS rather than a row: the planes this service publishes as a total that may
/// be created per account are one sentence with the counted phrase swapped, and AWS publishes
/// each of them as a HARD limit — so a client reading either row is told no increase can be
/// asked for, and neither row can quietly carry the other's text or adjustability.
#[tokio::test]
async fn the_created_per_account_class_is_published_once_per_plane() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, "license-manager").await;

    for (quota_code, counted) in CREATED_PER_ACCOUNT_PLANES {
        let case = format!("license-manager/{quota_code} {counted}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        assert_eq!(
            (quota["Description"].clone(), quota["Adjustable"].clone()),
            (
                json!(format!(
                    "Total number of {counted} that can be created per account."
                )),
                json!(false),
            ),
            "case {case}: expected this class's sentence for the plane and a hard limit, got \
             {quota}"
        );
    }
}

/// The license-manager instance planes of one license asset group, each with the scope it is
/// counted on: `(QuotaCode, what the group does with the instances, the scope, the limit)`.
///
/// AGGREGATING usage data and TRACKING AND EVALUATING instances are two classes of this
/// service, each published once per scope, which is why the scope rather than the sentence is
/// what differs between two rows of one class.
const INSTANCE_PLANES: &[(&str, &str, &str, f64)] = &[
    ("L-30F617EC", "aggregate", "organization", 50_000.0),
    ("L-252E35E9", "aggregate", "account", 10_000.0),
    ("L-46604BA1", "track", "organization", 25_000.0),
    ("L-F6FC7130", "track", "account", 5_000.0),
];

/// RULE over a CLASS rather than a row: each per-scope instance plane of a license asset group
/// publishes its class's sentence around its OWN scope and its own limit, so the account plane
/// never reports the organization plane's limit or text and the aggregation plane never
/// reports the tracking plane's.
#[tokio::test]
async fn each_instance_plane_is_published_for_its_own_scope() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");
    let catalog = default_quotas_by_code(&caller, "license-manager").await;

    for (quota_code, verb, scope, limit) in INSTANCE_PLANES {
        let case = format!("license-manager/{quota_code} {verb} {scope}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        let sentence = if *verb == "aggregate" {
            format!(
                "Total number of instances each license asset group can aggregate usage data \
                 for each {scope}."
            )
        } else {
            format!(
                "Total number of instances each license asset group can track and evaluate for \
                 each {scope} in a region."
            )
        };
        assert_eq!(
            (quota["Description"].clone(), quota["Value"].clone()),
            (json!(sentence), json!(limit)),
            "case {case}: expected this class's sentence for the scope and its own limit, got \
             {quota}"
        );
    }
}

/// The lookoutvision planes counted on what runs AT ONCE in an account:
/// `(QuotaCode, the counted phrase its sentence states, the limit)`.
const CONCURRENTLY_RUNNING_PLANES: &[(&str, &str, f64)] = &[
    ("L-82DA2ABD", "models", 2.0),
    ("L-A2F581AB", "model packaging jobs", 3.0),
];

/// RULE over a CLASS rather than a row: the planes this service publishes for what runs at once
/// in an account are one sentence — naming the service's own product before the counted
/// resource — with the resource and the limit swapped.
#[tokio::test]
async fn the_concurrently_running_class_is_published_once_per_resource() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalog = default_quotas_by_code(&caller, "lookoutvision").await;

    for (quota_code, counted, limit) in CONCURRENTLY_RUNNING_PLANES {
        let case = format!("lookoutvision/{quota_code} {counted}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        assert_eq!(
            (
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Adjustable"].clone(),
            ),
            (
                json!(format!(
                    "The maximum number of concurrently running Amazon Lookout for Vision \
                     {counted} per AWS account."
                )),
                json!(limit),
                json!(true),
            ),
            "case {case}: expected this class's sentence for the resource, got {quota}"
        );
    }
}

/// The lookoutvision planes whose sentence names the service's own product before the resource
/// counted: `(QuotaCode, the counted phrase its sentence states, the limit)`.
const PRODUCT_NAMED_PLANES: &[(&str, &str, f64)] = &[
    ("L-64685F61", "projects per AWS account", 100.0),
    ("L-1B1011CA", "models per project", 100.0),
];

/// RULE over a CLASS rather than a row: this service describes a counted plane by naming its
/// own product before the resource counted, so the plane of an account and the plane of a
/// project are one sentence with the counted phrase swapped.
#[tokio::test]
async fn the_product_named_class_is_published_once_per_plane() {
    let engine = emulator();
    let caller = client(&engine, "eu-north-1");
    let catalog = default_quotas_by_code(&caller, "lookoutvision").await;

    for (quota_code, counted, limit) in PRODUCT_NAMED_PLANES {
        let case = format!("lookoutvision/{quota_code} {counted}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        assert_eq!(
            (quota["Description"].clone(), quota["Value"].clone()),
            (
                json!(format!(
                    "The maximum number of Amazon Lookout for Vision {counted}."
                )),
                json!(limit),
            ),
            "case {case}: expected this class's sentence for the plane, got {quota}"
        );
    }
}

/// An operation name hyphenated the way this catalog's throttle sentences word a call: the
/// name with a hyphen before each word, in lower case. The rule
/// `src/state/quota_rows/logs.rs::hyphenated` implements, restated here so the suite fails if
/// the implementation drifts from it.
fn hyphenated(api_name: &str) -> String {
    let mut hyphenated = String::with_capacity(api_name.len() + 4);
    for (index, letter) in api_name.char_indices() {
        if index > 0 && letter.is_ascii_uppercase() {
            hyphenated.push('-');
        }
        hyphenated.extend(letter.to_lowercase());
    }
    hyphenated
}

/// RULE over the WHOLE throttle class of `logs` rather than row by row: every row named
/// `<Operation> throttle limit in transactions per second[ in a burst]` is published as a HARD
/// limit, describes the calls of THAT operation per second per account/per region (with the
/// burst clause where it bounds a burst, and with the call named either hyphenated or in the
/// operation's own spelling, the two forms the recorded listing states), and — where it bounds
/// a sustained rate — is published over the one-second window and metered by that operation's
/// own `AWS/Usage` `CallCount` series. A row of the class carrying a neighbouring operation's
/// text or series would pace a client against the wrong call.
#[tokio::test]
async fn every_throttle_row_describes_and_meters_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalog = default_quotas_by_code(&caller, "logs").await;

    let mut asserted = 0_usize;
    for (code, quota) in &catalog {
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        let Some(operation) = name.strip_suffix(" throttle limit in transactions per second") else {
            // The burst plane of an operation, or a counted plane of this catalog, handled
            // below or not of this class at all.
            let Some(operation) =
                name.strip_suffix(" throttle limit in transactions per second in a burst")
            else {
                continue;
            };
            let case = format!("logs/{code} {operation} burst");
            let served = quota["Description"].as_str().unwrap_or_default();
            assert!(
                [hyphenated(operation), operation.to_string()].iter().any(|call| {
                    served
                        == format!(
                            "The maximum number of {call} calls per second per account/per \
                             region in a burst"
                        )
                }),
                "case {case}: a burst row describes its own operation's calls, got {served:?}"
            );
            assert_eq!(
                quota["Adjustable"],
                json!(false),
                "case {case}: this class is published as a hard limit, got {quota}"
            );
            asserted += 1;
            continue;
        };

        let case = format!("logs/{code} {operation}");
        let served = quota["Description"].as_str().unwrap_or_default();
        assert!(
            [hyphenated(operation), operation.to_string()]
                .iter()
                .any(|call| {
                    served
                        == format!(
                            "The maximum number of {call} calls per second per account/per region"
                        )
                }),
            "case {case}: a throttle row describes its own operation's calls, got {served:?}"
        );
        assert_eq!(
            (
                quota["Adjustable"].clone(),
                quota["Period"].clone(),
                quota["UsageMetric"].clone(),
            ),
            (
                json!(false),
                json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                json!({
                    "MetricNamespace": "AWS/Usage",
                    "MetricName": "CallCount",
                    "MetricStatisticRecommendation": "Sum",
                    "MetricDimensions": {
                        "Service": LOGS_USAGE,
                        "Class": "None",
                        "Resource": operation,
                        "Type": "API",
                    },
                }),
            ),
            "case {case}: a sustained throttle row is published over the one-second window and \
             metered by its own call count, got {quota}"
        );
        asserted += 1;
    }
    assert!(
        asserted >= 6,
        "expected the whole throttle class of this catalog, got {asserted} rows"
    );
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: std::collections::BTreeSet<&str> =
        ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        ROWS.iter().any(|row| row.period.is_some()) && ROWS.iter().any(|row| row.metric.is_some()),
        "expected a row published over a window and a metered row"
    );

    let limits: std::collections::BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&2) && limits.contains(&200_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let cited = ROWS
        .iter()
        .filter(|row| pinned_sentence(row).is_some())
        .count();
    assert!(
        cited >= 12 && cited < ROWS.len(),
        "expected rows whose own sentence is sourced beside rows worded from their class, got \
         {cited} of {}",
        ROWS.len()
    );
}
