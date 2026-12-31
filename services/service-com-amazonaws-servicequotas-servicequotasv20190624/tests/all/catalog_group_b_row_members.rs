// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `ec2fastlaunch`, `elemental-inference`, `emr-containers`,
//! `entityresolution`, `evidently`, `evs`, `fargate` and `frauddetector` whose published
//! members these catalogs used to drop or mis-key, over the wire.
//!
//! THE RULE: the row `ListAWSDefaultServiceQuotas` serves under a `QuotaCode` carries the
//! `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and
//! `Description` of the quota AWS publishes UNDER THAT CODE — never a neighbouring quota's
//! identity or limit, never a usage dimension pair that names no series, and never a row
//! served without the sentence that says what the number bounds.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! eight service codes; counted account planes beside per-resource planes, per-API throttle
//! and launch rates, and vCPU counts; the `None` unit beside `Count`; adjustable rows beside
//! hard limits; limits from 1 to 600,000,000; rows metered by an API's call count beside rows
//! metered by a resource count — under the `None` usage class and under a CAPACITY class —
//! beside rows metered by nothing; rows published over a five-minute window beside rows
//! published over none; and a quota whose code used to answer with its SIBLING plane's
//! identity and limit.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the eight
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, usage dimensions and sentence it states — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`,
//! `classed_resource_count`) is the one `quota_workflow.rs` owns, so this suite keeps no
//! second copy of it.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, classed_resource_count, client, codes_publishing, default_quotas_by_code, emulator,
    pinned_sentence, published_row, resource_count, served_facts, PublishedRow,
    DESCRIPTION_MAX_LENGTH,
};

/// The eight catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "ec2fastlaunch",
    "elemental-inference",
    "emr-containers",
    "entityresolution",
    "evidently",
    "evs",
    "fargate",
    "frauddetector",
];

/// The `AWS/Usage` display names these services publish their usage under, which are the
/// `Service` dimension of every metered row below — the dimension VALUE a client puts in the
/// query that reads the usage, never the `ServiceCode`.
const EMR_CONTAINERS_USAGE: &str = "EMR Containers";
const EVS_USAGE: &str = "Amazon Elastic VMware Service";
const FARGATE_USAGE: &str = "Fargate";

/// The window the `AWS/Usage` resource counts of a plane are published over, which a metered
/// counted plane carries so a client can window the statistic it reads usage with.
const RESOURCE_COUNT_WINDOW: (i64, &str) = (5, "MINUTE");

/// The rows this suite pins: the quota each of these codes publishes.
///
/// `describe` states the sentence a source available here words under that code; a row whose
/// own sentence no such source states carries the sentence of its class and pins nothing
/// about its text beyond the modelled bound (which
/// [`every_row_of_these_catalogs_publishes_a_sentence`] asserts over the whole catalog).
fn rows() -> Vec<PublishedRow> {
    vec![
        // ec2fastlaunch — the pre-provisioning concurrency plane of the feature, with the
        // sentence published under its code: the feature, what the number bounds and the
        // guide page that documents it.
        published_row(
            "ec2fastlaunch",
            "L-DC79B53E",
            "Parallel instance launches",
            40.0,
        )
        .describe(
            "A setting that you configure for the EC2 Fast Launch feature that defines the \
             maximum number of Windows instances it can launch at the same time to create \
             pre-provisioned snapshots in the owner\u{2019}s account in the current Region. For more \
             information, see \
             https://docs.aws.amazon.com/AWSEC2/latest/WindowsGuide/win-ami-config-fast-launch.html",
        ),
        // elemental-inference — one row of this service's BURST class, in the `Count` unit
        // this service publishes a plane in and as a hard limit, beside the OUTPUT plane of
        // one feed.
        published_row(
            "elemental-inference",
            "L-108A9B78",
            "Request rate for CreateFeed, in a burst",
            30.0,
        )
        .fixed()
        .unit("Count")
        .describe(
            "The maximum number of CreateFeed requests that you can send in one burst in this \
             account in the current AWS Region.",
        ),
        published_row(
            "elemental-inference",
            "L-BD07C863",
            "Total outputs per feed",
            30.0,
        )
        .fixed()
        .unit("Count"),
        // emr-containers — the BURST allowance of the job submission, the plane whose code
        // used to answer with the SUSTAINED row's name and rate, beside the sustained rate of
        // the managed-endpoint creation: each metered by its own operation's call count and
        // published over no window of its own.
        published_row(
            "emr-containers",
            "L-7A243F80",
            "StartJobRun API throttle burst quota",
            25.0,
        )
        .describe(
            "The maximum number of StartJobRun API requests allowed to be processed in one burst \
             in this account in the current Region.",
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "StartJobRun")),
        published_row(
            "emr-containers",
            "L-0E144DD3",
            "CreateManagedEndpoint API throttle rate quota",
            1.0,
        )
        .describe(
            "The maximum number of CreateManagedEndpoint API requests can be processed per \
             second in this account in the current Region.",
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "CreateManagedEndpoint")),
        // entityresolution — the record volume of ONE machine-learning matching workflow, the
        // largest limit pinned here, beside the concurrency of a matching job, published as a
        // hard limit.
        published_row(
            "entityresolution",
            "L-6CABAEA7",
            "Records per machine learning-based matching workflow",
            600_000_000.0,
        )
        .describe(
            "The maximum number of records that can be processed by a machine learning-based \
             matching workflow in this account in AWS Regions of ap-northeast-1, \
             ap-southeast-1, ap-southeast-2, ca-central-1, eu-central-1, eu-west-1, us-east-1, \
             us-east-2, us-west-2.",
        ),
        published_row("entityresolution", "L-6FC8FD6D", "Concurrent matching jobs", 1.0)
            .fixed()
            .describe(
                "The maximum number of matching workflows that can be processed concurrently in \
                 the current AWS Region.",
            ),
        // evidently — the BURST allowance of the batch feature evaluation, which used to be
        // served at the sustained request rate of this service's event ingestion, beside the
        // FEATURE plane of one project.
        published_row(
            "evidently",
            "L-ECD3E408",
            "Rate of BatchEvaluateFeature requests",
            50.0,
        )
        .describe(
            "The maximum number of BatchEvaluateFeature requests per second (RPS) that you can \
             send in one burst in this account in the current Region.",
        ),
        published_row("evidently", "L-E6200B63", "Features per project", 100.0)
            .describe("The maximum number of features you can have per project."),
        // evs — the hosts ONE environment may hold and the environments the account may hold,
        // each metered by that plane's own resource count over the window those counts are
        // published on, with the sentence published under its own code.
        published_row("evs", "L-96A49955", "Host count per EVS environment", 5.0)
            .describe(
                "Maximum number of Hosts that can be provisioned within a single EVS environment",
            )
            .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
            .metered(resource_count(EVS_USAGE, "Host")),
        published_row("evs", "L-27E780D9", "Environment count per AWS account", 3.0)
            .describe(
                "The maximum number of EVS environments that can be created in this account in \
                 the current Region.",
            )
            .period(RESOURCE_COUNT_WINDOW.0, RESOURCE_COUNT_WINDOW.1)
            .metered(resource_count(EVS_USAGE, "Environment")),
        // fargate — the vCPU planes of the two capacity models, each metered by the count of
        // the vCPUs THEMSELVES within that capacity class, beside one launch-rate plane.
        published_row(
            "fargate",
            "L-36FBB829",
            "Fargate Spot vCPU resource count",
            6.0,
        )
        .describe(
            "The number of Fargate vCPUs running concurrently as Fargate Spot in this account in \
             the current Region.",
        )
        .metered(classed_resource_count(
            FARGATE_USAGE,
            "Standard/Spot",
            "vCPU",
        )),
        published_row(
            "fargate",
            "L-3032A538",
            "Fargate On-Demand vCPU resource count",
            6.0,
        )
        .metered(classed_resource_count(
            FARGATE_USAGE,
            "Standard/OnDemand",
            "vCPU",
        )),
        published_row(
            "fargate",
            "L-F6E37E82",
            "Fargate Spot Burst Launch Rate",
            100.0,
        ),
        // frauddetector — the account's VARIABLE plane and the models ONE detector version
        // may hold, both published as hard limits with the sentence of their class. The
        // rule-engine rows this service already published are pinned by
        // `catalog_group_k_bindings.rs`, which owns them.
        published_row("frauddetector", "L-6A39223B", "Variables per account", 5000.0)
            .fixed()
            .describe("Maximum number of variables per account."),
        published_row(
            "frauddetector",
            "L-A9872AF8",
            "Models including external models per detector version",
            10.0,
        )
        .fixed()
        .describe("Maximum number of models including external models per detector version."),
    ]
}

/// The planes these catalogs publish under NO code of their own: a quota whose code a sourced
/// binding took answers that code no longer, and no neighbouring row borrows its name.
const UNPUBLISHED: &[(&str, &str)] = &[(
    "emr-containers",
    "StartJobRun API throttle rate quota",
)];

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing, the single default read and the applied
/// read alike — and it is published under that one code only.
#[tokio::test]
async fn every_published_quota_of_group_b_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| &row.service_code == service_code) {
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
                    "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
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
                if let Some(sentence) = pinned_sentence(row) {
                    assert_eq!(
                        listed["Description"],
                        json!(sentence),
                        "case {case}: expected the text published under this code {sentence:?}, \
                         got {listed}"
                    );
                    assert!(
                        sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                        "case {case}: a published text fits the modelled bound, got {} characters",
                        sentence.chars().count()
                    );
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing carries, \
                     got {single}"
                );

                // And the APPLIED read resolves the same quota at the same default, because the
                // value in force for a code with no increase behind it is the published default
                // of THAT code.
                let applied = caller
                    .ok(
                        "GetServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    (
                        applied["QuotaCode"].clone(),
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Unit"].clone(),
                    ),
                    (
                        json!(row.quota_code),
                        json!(row.quota_name),
                        json!(row.value),
                        json!(row.unit),
                    ),
                    "case {case}: the applied read resolves the same quota at its published \
                     default, got {applied}"
                );
            }
        }
    }
}

/// RULE over the WHOLE catalog of each of these services rather than the pinned rows: every
/// row these services publish carries the sentence that says what its number bounds, within
/// the modelled bound — a served row with no sentence makes a quota AWS describes look
/// undescribed.
#[tokio::test]
async fn every_row_of_these_catalogs_publishes_a_sentence() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    let mut described = 0_usize;
    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            let sentence = quota["Description"].as_str().unwrap_or_default();
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count()),
                "case {case}: a published quota carries the sentence of the quota under its code, \
                 within the modelled bound, got {quota}"
            );
            described += 1;
        }
    }

    assert!(
        described >= 30,
        "expected the rule asserted over the whole of these catalogs, got {described} rows"
    );
}

/// RULE: a measured row names the series its usage is really published in — the `Resource`
/// dimension is the resource the count is OF and the `Class` the capacity class it is counted
/// within — so a client reading utilisation queries a dimension set that exists.
#[tokio::test]
async fn a_measured_row_names_the_dimension_pair_its_usage_is_published_under() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    // Rows: the vCPU plane of each Fargate capacity model, which is counted per CAPACITY
    // CLASS, beside an EVS plane counted under no class at all.
    for (service_code, quota_code, class, resource) in [
        ("fargate", "L-36FBB829", "Standard/Spot", "vCPU"),
        ("fargate", "L-3032A538", "Standard/OnDemand", "vCPU"),
        ("evs", "L-96A49955", "None", "Host"),
        ("evs", "L-27E780D9", "None", "Environment"),
    ] {
        let case = format!("{service_code}/{quota_code}");
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let quota = catalog
            .get(quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
        let dimensions = &quota["UsageMetric"]["MetricDimensions"];
        assert_eq!(
            (
                dimensions["Class"].clone(),
                dimensions["Resource"].clone(),
                dimensions["Type"].clone(),
            ),
            (json!(class), json!(resource), json!("Resource")),
            "case {case}: expected the dimension set the usage of this plane is published under, \
             got {quota}"
        );
    }
}

/// RULE: a plane whose code a sourced binding took answers no row at all — it never goes on
/// answering the code it moved off, and no neighbouring row borrows its name.
#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    for (service_code, quota_name) in UNPUBLISHED {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let holders = codes_publishing(&catalog, quota_name);
        assert!(
            holders.is_empty(),
            "case {service_code} {quota_name:?}: a plane with no code of its own is published \
             under no row, got {holders:?}"
        );
    }
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly drop
/// out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let table = rows();
    let mut services: Vec<&str> = table.iter().map(|row| row.service_code).collect();
    services.sort_unstable();
    services.dedup();
    let mut names: Vec<&str> = table.iter().map(|row| row.quota_name).collect();
    names.sort_unstable();
    names.dedup();
    let mut units: Vec<&str> = table.iter().map(|row| row.unit).collect();
    units.sort_unstable();
    units.dedup();
    let classes: Vec<&str> = table
        .iter()
        .filter_map(|row| row.metric.as_ref())
        .map(|metric| metric.class)
        .collect();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert_eq!(
        names.len(),
        table.len(),
        "expected each pinned row to name its own quota, got {names:?}"
    );
    assert!(
        units.len() == 2
            && classes.contains(&"None")
            && classes.iter().any(|class| class.starts_with("Standard/"))
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| row.metric.is_none())
            && table
                .iter()
                .any(|row| row.period == Some(RESOURCE_COUNT_WINDOW))
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.value <= 1.0)
            && table.iter().any(|row| row.value >= 600_000_000.0),
        "expected the table to span the published row classes, got {} units and {} measured rows \
         over {} rows",
        units.len(),
        classes.len(),
        table.len()
    );
}

/// The sentence every pinned row of these catalogs is served with fits the modelled bound,
/// whether or not a source available here words it — read off the served records rather than
/// off the table, so a sentence the catalog derives is bounded too.
#[tokio::test]
async fn a_served_sentence_fits_the_modelled_bound() {
    let engine = emulator();
    let caller = client(&engine, "ca-central-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let quota = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        let sentence = quota["Description"].as_str().unwrap_or_default();
        assert!(
            (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count()),
            "case {case}: expected a sentence within the modelled bound, got {}",
            Value::from(sentence)
        );
    }
}
