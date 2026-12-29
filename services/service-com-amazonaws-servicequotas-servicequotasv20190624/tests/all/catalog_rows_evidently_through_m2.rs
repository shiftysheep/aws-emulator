// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `evidently`, `inspector2`, `kendra`, `kendra-ranking`,
//! `kinesisanalytics`, `lex`, `license-manager`, `logs`, `lookoutvision` and `m2`, over the
//! wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one row per quota code
//! AWS publishes for that service, and each member of the row is the one published UNDER THAT
//! CODE — the `QuotaName`, the `Value`, the `Unit`, the `Adjustable` flag, the window, the
//! `AWS/Usage` series the usage is read from and the `Description`, the last served letter for
//! letter, spacing included, because a client that snapshots or diffs the catalog compares the
//! sentence verbatim. A row that normalises, re-words or omits the published sentence reads as
//! a changed quota definition; a flipped `Adjustable` tells a client the wrong thing about
//! whether an increase can be asked for at all; a wrong `Service` dimension makes the usage
//! series resolve no datapoints.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes; limits from 1 to 50 000; counted planes beside sizes published in
//! `Megabytes` and rates published over a one-second window; metered rows beside unmetered
//! ones; rows published both ways round on `Adjustable`; sentences in each service's own voice
//! — a maximum, a total, a sentence that is the quota's own name, a sentence carrying a
//! published double space and one carrying a parenthetical alternative; and two CLASS rules
//! asserted over every row of their class rather than row by row (this service's API throttle
//! sentences, and the service that describes a quota by naming it).
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! of the ten service codes — AWS's published default-quota data for the code (what `aws
//! service-quotas list-aws-default-service-quotas --service-code <code>` reports) — for which
//! `QuotaCode` publishes which quota and for the name, limit, unit, adjustability, window,
//! usage series and sentence it states, which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members
//! and for the `@length 0..350` bound asserted on every served sentence. A row whose own
//! sentence no source available here states carries the wording of its CLASS, which is a
//! choice of the catalog rather than a published fact, so this suite pins every other member
//! of such a row and asserts only that bound on its text.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, served_facts, Metric, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The ten catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "evidently",
    "inspector2",
    "kendra",
    "kendra-ranking",
    "kinesisanalytics",
    "lex",
    "license-manager",
    "logs",
    "lookoutvision",
    "m2",
];

/// The `AWS/Usage` display name Amazon CloudWatch Logs's call counts are published under: the
/// service's own short name, which is the `Service` dimension the recorded default-quota
/// listing of `logs` carries on its metered throttle row — not the two-word display name the
/// integrated-service inventory reports for the code, and never the `ServiceCode`.
const LOGS_USAGE: &str = "Logs";

/// The `AWS/Usage` `CallCount` series one of this service's throttled operations is metered
/// by.
const fn logs_calls(api_name: &'static str) -> Metric {
    call_count(LOGS_USAGE, api_name)
}

/// The rows this suite pins.
const ROWS: &[PublishedRow] = &[
    // evidently — the running-experiment plane of a project, whose published sentence carries
    // TWO spaces before the simultaneity clause.
    published_row(
        "evidently",
        "L-738C873C",
        "Running experiments per project",
        50.0,
    )
    .describe(
        "The maximum number of running experiments that you can have per project  at the same \
         time.",
    ),
    // inspector2 — a hard limit of the account, whose sentence words the plane as ALLOWED per
    // account rather than as one a caller may have.
    published_row(
        "inspector2",
        "L-3CFEE10A",
        "Number of Suppression Rules",
        500.0,
    )
    .fixed()
    .describe("The maximum number of Suppression Rules allowed per account."),
    // kendra — two query planes, the extracted-text SIZE (published in megabytes and as a HARD
    // limit of ingestion) and the user-group list of a query attribute, beside the thesauri of
    // an index, whose own sentence no source available here states, and the developer-edition
    // indexes of the account (whose sentence `published_rows_kendra_through_lookoutvision.rs`
    // pins).
    published_row(
        "kendra",
        "L-740FA277",
        "Spell correction query suggestions",
        1.0,
    )
    .describe(
        "The maximum number of spell-corrected query suggestions to return in a Query API call.",
    ),
    published_row(
        "kendra",
        "L-31DA7514",
        "Query suggestions max additional response attributes in API",
        5.0,
    )
    .describe(
        "The maximum number of additional fields/attributes to include in the response for \
         query suggestions per GetQuerySuggestions API call.",
    ),
    published_row("kendra", "L-962D0B14", "Extracted text size", 5.0)
        .unit("Megabytes")
        .fixed()
        .describe("The maximum extracted text size, in MB, from a file that can be ingested."),
    published_row(
        "kendra",
        "L-78CBE960",
        "Query attributes user group list size",
        10.0,
    )
    .describe("The maximum user group list size per query attribute."),
    published_row("kendra", "L-408FF1D0", "Thesauri", 1.0).fixed(),
    published_row("kendra", "L-51C776DF", "Developer edition indexes", 10.0),
    // kendra-ranking — the unique documents of a Rescore request, whose sentence states what
    // the limit counts in the ALTERNATIVE: unique documents or unique groups.
    published_row(
        "kendra-ranking",
        "L-B524EEB2",
        "Maximum unique documents per Rescore request",
        25.0,
    )
    .fixed()
    .describe("The maximum number of unique documents (or unique groups) per Rescore request."),
    // kinesisanalytics — the applications of the account beside the input-stream plane of the
    // SQL runtime, which AWS publishes as a HARD limit, and the processing units of each
    // runtime, whose sentences name the runtime the limit belongs to.
    published_row("kinesisanalytics", "L-3729A2EF", "Application count", 100.0)
        .describe("The maximum number of applications per account per Region."),
    published_row(
        "kinesisanalytics",
        "L-59171AE6",
        "Input Parallelism in input streams for SQL applications",
        64.0,
    )
    .fixed()
    .describe("The maximum number of in-application input streams for SQL applications."),
    published_row(
        "kinesisanalytics",
        "L-90BEDB9D",
        "SQL Kinesis Processing Units (KPUs)",
        8.0,
    )
    .describe(
        "The maximum number of Kinesis Processing Units (KPUs) that your SQL application can \
         use.",
    ),
    published_row(
        "kinesisanalytics",
        "L-3A88E041",
        "Apache Flink Kinesis Processing Units (KPUs)",
        64.0,
    )
    .describe(
        "The maximum number of Kinesis Processing Units (KPUs) that your Apache Flink \
         application can use.",
    ),
    // lex — the three planes published in the CREATE voice, one of which (the sample utterances
    // of an intent) AWS publishes as adjustable where the rest of a bot definition is a hard
    // limit, beside two planes whose own sentences no source available here states.
    published_row("lex", "L-9030FC28", "Slots per bot locale (V2)", 2000.0)
        .fixed()
        .describe(
            "The maximum number of slots that you can create per locale per bot in this account \
             in the current Region.",
        ),
    published_row(
        "lex",
        "L-ED50DA7C",
        "Sample utterances per intent (V2)",
        1500.0,
    )
    .describe(
        "The maximum number of sample utterances that you can create per intent in this account \
         in the current Region.",
    ),
    published_row("lex", "L-BCD96794", "Versions per bot (V2)", 100.0)
        .fixed()
        .describe(
            "The maximum number of versions that you can create per bot in this account in the \
             current Region.",
        ),
    published_row(
        "lex",
        "L-52297D95",
        "Values and synonyms per custom slot type (V2)",
        10_000.0,
    )
    .fixed(),
    published_row("lex", "L-3D56827F", "Custom slot types per bot locale (V2)", 100.0).fixed(),
    // license-manager — the three sentences this service publishes as a TOTAL rather than a
    // maximum, the rules of a ruleset being a hard limit, beside three planes whose sentences
    // `published_rows_kendra_through_lookoutvision.rs` pins beside the rest of their classes.
    published_row(
        "license-manager",
        "L-30F617EC",
        "Number of instances aggregated per license asset group per organization",
        50_000.0,
    )
    .describe(
        "Total number of instances each license asset group can aggregate usage data for each \
         organization.",
    ),
    published_row("license-manager", "L-CDB75D7A", "License configurations", 25.0)
        .describe("Total number of license configurations that can be created in an account."),
    published_row(
        "license-manager",
        "L-A6872F54",
        "Rules per custom license asset ruleset",
        5.0,
    )
    .fixed()
    .describe("Total number of rules per custom license asset ruleset."),
    published_row(
        "license-manager",
        "L-9FC671A7",
        "Custom license asset rulesets per account",
        25.0,
    )
    .fixed(),
    published_row(
        "license-manager",
        "L-46604BA1",
        "Number of instances tracked per license asset group per organization per region",
        25_000.0,
    ),
    published_row(
        "license-manager",
        "L-D603D41E",
        "License asset groups per account",
        25.0,
    )
    .fixed()
    .describe("Total number of license asset groups that can be created per account."),
    // logs — the BURST plane of one operation, which publishes no window and no series, beside
    // the sustained rate of another, metered by that operation's own call count under the
    // service's AWS/Usage name; both are published as HARD limits, and the Live Tail session
    // plane is a counted plane of a session rather than a throttled call.
    published_row(
        "logs",
        "L-FB8CE9B0",
        "PutBearerTokenAuthentication throttle limit in transactions per second in a burst",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of put-bearer-token-authentication calls per second per account/per \
         region in a burst",
    ),
    published_row(
        "logs",
        "L-9D43025B",
        "DescribeSubscriptionFilters throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(logs_calls("DescribeSubscriptionFilters"))
    .describe(
        "The maximum number of describe-subscription-filters calls per second per account/per \
         region",
    ),
    published_row(
        "logs",
        "L-F738B5C5",
        "DeleteDataProtectionPolicy throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(logs_calls("DeleteDataProtectionPolicy")),
    published_row(
        "logs",
        "L-4A1D48B1",
        "Log groups scanned per Live Tail session",
        10.0,
    )
    .fixed(),
    // lookoutvision — the projects of the account, whose sentence names the service's own
    // product name, and the detection RATE over the one-second window it is published over,
    // beside the dataset-size planes, which AWS publishes as hard limits.
    published_row("lookoutvision", "L-64685F61", "Maximum number of projects", 100.0).describe(
        "The maximum number of Amazon Lookout for Vision projects per AWS account.",
    ),
    published_row(
        "lookoutvision",
        "L-9A58AC7A",
        "Maximum number of DetectAnomalies API requests per second",
        10.0,
    )
    .period(1, "SECOND")
    .describe(
        "The maximum number of DetectAnomalies API requests that you can make, per second, in \
         this AWS account in the current AWS Region.",
    ),
    published_row(
        "lookoutvision",
        "L-A2F581AB",
        "Maximum number of concurrent model packaging jobs",
        3.0,
    ),
    published_row(
        "lookoutvision",
        "L-D146B80F",
        "Maximum number of images in a test dataset",
        4000.0,
    )
    .fixed(),
    published_row(
        "lookoutvision",
        "L-C19F11D8",
        "Maximum number of images in a trial detection dataset",
        2000.0,
    )
    .fixed(),
    // m2 — the two filesystem planes of an environment and the three planes of the account, one
    // of them a hard limit; every one of them describes the quota by naming it (the class rule
    // below).
    published_row(
        "m2",
        "L-5D943D0B",
        "Max number of EFS filesystems per environment",
        1.0,
    )
    .describe("Max number of EFS filesystems per environment"),
    published_row(
        "m2",
        "L-C1C41257",
        "Max number of FSX filesystems per environment",
        1.0,
    )
    .describe("Max number of FSX filesystems per environment"),
    published_row("m2", "L-6851C542", "Max Environments Per AWS Account", 20.0)
        .describe("Max Environments Per AWS Account"),
    published_row(
        "m2",
        "L-536F13DF",
        "Max DataTransferEndpoints Per AWS Account",
        10.0,
    )
    .fixed()
    .describe("Max DataTransferEndpoints Per AWS Account"),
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
                    served.chars().count() <= DESCRIPTION_MAX_LENGTH,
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

/// The operations whose throttle rows the CLASS rule below is asserted over, with the
/// hyphenated name this service's sentences word their calls by and whether the row is the
/// BURST plane of the operation.
///
/// SOURCE: the recorded default-quota listing of `logs`, which publishes the burst plane of
/// the bearer-token authentication and the sustained rate of the subscription-filter read in
/// exactly this form; the rest of the class is published the same way around its own
/// operation's name.
const LOGS_THROTTLED_CALLS: &[(&str, &str, bool)] = &[
    ("PutBearerTokenAuthentication", "put-bearer-token-authentication", true),
    ("DescribeSubscriptionFilters", "describe-subscription-filters", false),
    ("DeleteDataProtectionPolicy", "delete-data-protection-policy", false),
    ("DeleteSubscriptionFilter", "delete-subscription-filter", false),
];

/// RULE over a CLASS rather than a row: every API throttle row of this service publishes the
/// same sentence around its OWN operation's hyphenated name — the calls per second the account
/// may make in the Region, with the burst clause where the row bounds a burst — so two rows of
/// the class cannot drift apart, and a row of it never carries a neighbouring operation's text.
#[tokio::test]
async fn the_api_throttle_class_words_every_operation_the_same_way() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, "logs").await;

    let mut asserted = 0_usize;
    for (api_name, hyphenated, in_a_burst) in LOGS_THROTTLED_CALLS {
        let burst = if *in_a_burst { " in a burst" } else { "" };
        let name = format!("{api_name} throttle limit in transactions per second{burst}");
        let (code, quota) = catalog
            .iter()
            .find(|(_, quota)| quota["QuotaName"] == json!(name))
            .unwrap_or_else(|| panic!("case logs/{api_name}: expected the row named {name:?}"));
        let case = format!("logs/{code}");
        assert_eq!(
            (quota["Description"].clone(), quota["Adjustable"].clone()),
            (
                json!(format!(
                    "The maximum number of {hyphenated} calls per second per account/per \
                     region{burst}"
                )),
                json!(false),
            ),
            "case {case}: expected this class's sentence for {api_name} and a hard limit, got \
             {quota}"
        );
        asserted += 1;
    }
    assert_eq!(
        asserted,
        LOGS_THROTTLED_CALLS.len(),
        "expected every throttled operation of the table to be asserted"
    );
}

/// RULE over a CLASS rather than a row: `m2` describes a quota by NAMING it, so every row of
/// that catalog publishes its own `QuotaName` as its `Description`, letter for letter — a row
/// carrying a sentence worded for it would describe the quota in a voice this service does not
/// publish.
#[tokio::test]
async fn the_mainframe_modernization_catalog_describes_a_quota_by_naming_it() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");
    let catalog = default_quotas_by_code(&caller, "m2").await;

    assert!(
        catalog.len() >= 6,
        "expected the whole published catalog of this code, got {} rows",
        catalog.len()
    );
    for (code, quota) in &catalog {
        assert_eq!(
            quota["Description"],
            quota["QuotaName"],
            "case m2/{code}: this service's sentence is the quota's own name, got {quota}"
        );
    }
}

/// RULE: the `Service` dimension of a metered row is the name `AWS/Usage` publishes the
/// service under, so a usage-versus-quota query built from this row resolves datapoints —
/// never the inventory's display name for the code and never the `ServiceCode`.
#[tokio::test]
async fn a_metered_row_names_the_service_as_aws_usage_publishes_it() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalog = default_quotas_by_code(&caller, "logs").await;

    let mut metered = 0_usize;
    for (code, quota) in &catalog {
        let Some(dimensions) = quota["UsageMetric"]["MetricDimensions"].as_object() else {
            continue;
        };
        let case = format!("logs/{code}");
        assert_eq!(
            dimensions.get("Service"),
            Some(&json!(LOGS_USAGE)),
            "case {case}: expected the AWS/Usage name of this service, got {quota}"
        );
        metered += 1;
    }
    assert!(
        metered >= 3,
        "expected the metered throttle rows of this catalog, got {metered}"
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

    let units: std::collections::BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 2 && units.contains("Megabytes"),
        "expected a measured row beside the unitless counts, got {units:?}"
    );
    assert!(
        ROWS.iter().any(|row| row.period.is_some()) && ROWS.iter().any(|row| row.metric.is_some()),
        "expected a row published over a window and a metered row"
    );

    let limits: std::collections::BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&1) && limits.contains(&50_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let cited = ROWS
        .iter()
        .filter(|row| pinned_sentence(row).is_some())
        .count();
    assert!(
        cited >= 20 && cited < ROWS.len(),
        "expected rows whose own sentence is sourced beside rows worded from their class, got \
         {cited} of {}",
        ROWS.len()
    );
}
