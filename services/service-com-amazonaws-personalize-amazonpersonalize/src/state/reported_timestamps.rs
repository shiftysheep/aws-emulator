// SPDX-License-Identifier: CC0-1.0

//! The resolution this service reports a modelled timestamp at.
//!
//! RULE: every `Date` member of this service's outputs is an epoch-seconds timestamp with
//! no format override, and such a value is reported at no finer than millisecond
//! resolution — so the sub-millisecond remainder of whatever instant the host clock handed
//! out is not part of the value.
//!
//! The first half below are the rows of the helper every output builder funnels through
//! ([`super::timestamp_of`]). The second half drives the same rule OVER THE WIRE, through
//! every `Describe*` and `List*` of this crate that reports a timestamp, over records the
//! suite seeds with sub-millisecond remainders of its own choosing — so what each read
//! reports is checked against the instant its record was stored with, rather than against
//! whatever resolution the host clock happened to hand the creates
//! (`tests/all/list_schemas.rs` drives the wire rule over created resources).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Number, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::export::{dataset_export_job_arn, DatasetExportJobRecord};
use super::pipeline::{
    campaign_arn, dataset_import_job_arn, filter_arn, solution_arn, solution_version_arn,
    version_id, CampaignRecord, DatasetImportJobRecord, FilterRecord, SolutionRecord,
    SolutionUpdateRecord, SolutionVersionRecord, DEFAULT_IMPORT_MODE, DEFAULT_MIN_PROVISIONED_TPS,
    DEFAULT_TRAINING_MODE, MANUAL_TRAINING_TYPE, RECIPES,
};
use super::trackers::{event_tracker_arn, EventTrackerRecord};
use super::{
    dataset_arn, dataset_group_arn, schema_arn, service_state, timestamp_of, DatasetGroupRecord,
    DatasetRecord, DatasetUpdateRecord, SchemaRecord,
};
use crate::ops::types::{SolutionConfig, SolutionUpdateConfig};

/// The most fractional digits an epoch-seconds timestamp of this service may carry: the
/// three of a millisecond.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// The number of fractional digits `rendered` spells, trailing zeros ignored.
fn fractional_digits(rendered: &str, case: &str) -> usize {
    assert!(
        !rendered.contains(['e', 'E']),
        "case {case:?}: expected a plain decimal epoch-seconds number, got {rendered:?}"
    );
    rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.trim_end_matches('0').len())
}

/// `timestamp_of` floors the instant to the millisecond, whatever remainder the clock
/// handed out, and the value it builds renders as epoch seconds with at most the three
/// fractional digits of a millisecond.
#[test]
fn a_reported_timestamp_drops_the_sub_millisecond_remainder_of_its_instant() {
    // The remainders span the class: none at all, a single nanosecond, either side of one
    // millisecond, a microsecond-resolution remainder (what the host clock actually hands
    // out), and the largest remainder a second can hold.
    let remainders: &[(&str, u32)] = &[
        ("a whole second", 0),
        ("one nanosecond", 1),
        ("just under a millisecond", 999_999),
        ("exactly one millisecond", 1_000_000),
        ("just over a millisecond", 1_000_001),
        ("a microsecond-resolution remainder", 457_174_800),
        ("the largest sub-second remainder", 999_999_999),
    ];
    // The whole seconds span the epoch itself, a recent instant and a far future one, so
    // the flooring cannot depend on the magnitude of the value.
    for whole_seconds in [0_u64, 1_700_000_000, 1_796_923_903, 4_102_444_800] {
        for (case, nanos) in remainders {
            let case = format!("{case} at {whole_seconds}s");
            let reported =
                timestamp_of(SystemTime::UNIX_EPOCH + Duration::new(whole_seconds, *nanos));
            let expected_nanos = nanos / 1_000_000 * 1_000_000;
            assert_eq!(
                (reported.secs(), reported.subsec_nanos()),
                (
                    i64::try_from(whole_seconds).expect("the case's instant fits an i64"),
                    expected_nanos
                ),
                "case {case:?}: expected the instant floored to the millisecond, got {reported:?}"
            );
            let rendered = reported
                .fmt(::aws_smithy_types::date_time::Format::EpochSeconds)
                .expect("an epoch-seconds timestamp renders");
            let digits = fractional_digits(&rendered, &case);
            assert!(
                digits <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected at most {MAX_FRACTIONAL_DIGITS} fractional digits, got \
                 {digits} in {rendered:?}"
            );
        }
    }
}

/// An instant whose remainder is below a millisecond is reported as the whole second it
/// falls in, never rounded up into the next one.
#[test]
fn a_timestamp_before_the_epochs_first_millisecond_reports_the_whole_second() {
    let within_the_first_millisecond =
        timestamp_of(SystemTime::UNIX_EPOCH + Duration::new(1_234, 999_999));
    assert_eq!(
        (
            within_the_first_millisecond.secs(),
            within_the_first_millisecond.subsec_nanos()
        ),
        (1_234, 0),
        "case \"a remainder under one millisecond\": expected the whole second, got \
         {within_the_first_millisecond:?}"
    );
}

// ---------------------------------------------------------------------------
// The same rule over the wire, for every record this store holds
// ---------------------------------------------------------------------------
//
// The suite seeds the store DIRECTLY, giving each record an instant whose sub-second
// remainder it chooses, and drives the reads through the production router: what each read
// reports is then checked against the instant its own record was stored with, which a suite
// that creates its resources through the wire cannot do (the create stamps whatever
// resolution the host clock hands out).

/// The whole second every seeded record shares, so the remainder is the only thing that
/// distinguishes one record's instant from another's.
const BASE_SECONDS: u64 = 1_796_923_903;

/// The region the seeded ARNs and the requests' SigV4 credential scope name.
const REGION: &str = super::DEFAULT_REGION;

/// A sub-second remainder a seeded record carries, and the millisecond a read of that
/// record must report its instant floored to.
#[derive(Debug, Clone, Copy)]
struct Remainder {
    /// The nanoseconds past [`BASE_SECONDS`] the record was stored at.
    nanos: u32,
}

impl Remainder {
    /// The instant a record carrying this remainder was stored at.
    fn at(self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::new(BASE_SECONDS, self.nanos)
    }

    /// The millisecond the rule reports that instant at: the remainder FLOORED, so a
    /// remainder just under a millisecond reports the millisecond below it rather than
    /// rounding up into the next one.
    fn millis(self) -> u32 {
        self.nanos / 1_000_000
    }
}

// The remainders span the class the rule generalises over: a single nanosecond, either
// side of exactly one millisecond, a microsecond-resolution remainder of the kind a host
// clock hands out, and the largest remainder a second can hold.
const ONE_NANOSECOND: Remainder = Remainder { nanos: 1 };
const UNDER_A_MILLISECOND: Remainder = Remainder { nanos: 999_999 };
const ONE_MILLISECOND: Remainder = Remainder { nanos: 1_000_000 };
const JUST_OVER_A_MILLISECOND: Remainder = Remainder { nanos: 1_000_001 };
const A_MICROSECOND_REMAINDER: Remainder = Remainder {
    nanos: 457_174_800,
};
const THE_LARGEST_REMAINDER: Remainder = Remainder {
    nanos: 999_999_999,
};

/// The name every seeded resource of one kind is created under.
const SEEDED: &str = "reported-timestamps";

/// Call one operation of this service through the production router, returning the HTTP
/// status and the parsed response.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                 /personalize/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Every `*DateTime` member `value` carries, however deeply nested, as `(path, number)`.
fn reported(value: &Value, path: &str, found: &mut Vec<(String, Number)>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let child = format!("{path}.{name}");
                if name.ends_with("DateTime") && !member.is_null() {
                    match member {
                        Value::Number(number) => found.push((child.clone(), number.clone())),
                        other => {
                            panic!("expected {child} to be an epoch-seconds number, got {other:?}")
                        }
                    }
                }
                reported(member, &child, found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                reported(item, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// The `(whole seconds, milliseconds)` an epoch-seconds number on the wire spells, which
/// it can only do when the number carries no digit finer than a millisecond.
fn seconds_and_millis(number: &Number, case: &str) -> (u64, u32) {
    let rendered = number.to_string();
    let digits = fractional_digits(&rendered, case);
    assert!(
        digits <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: expected at most {MAX_FRACTIONAL_DIGITS} fractional digits, got {digits} \
         in {rendered:?}"
    );
    let (whole, fraction) = rendered
        .split_once('.')
        .unwrap_or((rendered.as_str(), "000"));
    let seconds = whole
        .parse::<u64>()
        .unwrap_or_else(|_| panic!("case {case:?}: expected epoch seconds, got {rendered:?}"));
    // The fraction is the leading digits of the millisecond, so `.45` is 450 ms.
    let millis = format!("{fraction:0<3}")
        .parse::<u32>()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a decimal fraction, got {rendered:?}"));
    (seconds, millis)
}

/// A router over a shared engine holding one record of every kind this service reports a
/// timestamp for, each stored at an instant whose remainder is the row's own.
fn seeded_router() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite drives unsigned requests, so signature verification is off; the
    // `Authorization` header is still what routes the request and names the region.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));

    let group_arn = dataset_group_arn(REGION, SEEDED);
    let schema = schema_arn(REGION, SEEDED);
    let dataset = dataset_arn(REGION, SEEDED, "INTERACTIONS");
    let solution = solution_arn(REGION, SEEDED);
    let version = solution_version_arn(REGION, SEEDED, &version_id(1));
    let recipe = RECIPES[0].arn.to_string();

    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();

        state.schemas.insert(
            schema.clone(),
            SchemaRecord {
                name: SEEDED.to_string(),
                schema_arn: schema.clone(),
                schema: "{\"type\":\"record\",\"name\":\"Interactions\",\"fields\":[]}".to_string(),
                domain: None,
                creation_date_time: A_MICROSECOND_REMAINDER.at(),
                last_updated_date_time: THE_LARGEST_REMAINDER.at(),
                tags: Vec::new(),
            },
        );

        state.dataset_groups.insert(
            group_arn.clone(),
            DatasetGroupRecord {
                name: SEEDED.to_string(),
                dataset_group_arn: group_arn.clone(),
                region: REGION.to_string(),
                role_arn: None,
                kms_key_arn: None,
                domain: None,
                creation_date_time: ONE_NANOSECOND.at(),
                last_updated_date_time: JUST_OVER_A_MILLISECOND.at(),
                active_at: ONE_NANOSECOND.at(),
                tags: Vec::new(),
            },
        );

        state.datasets.insert(
            dataset.clone(),
            DatasetRecord {
                name: SEEDED.to_string(),
                dataset_arn: dataset.clone(),
                dataset_group_arn: group_arn.clone(),
                dataset_type: "INTERACTIONS".to_string(),
                schema_arn: schema.clone(),
                tracking_id: None,
                creation_date_time: UNDER_A_MILLISECOND.at(),
                last_updated_date_time: ONE_MILLISECOND.at(),
                active_at: UNDER_A_MILLISECOND.at(),
                tags: Vec::new(),
                imported: Vec::new(),
                // A dataset whose schema was replaced, so its describe carries the NESTED
                // timestamps of a `latestDatasetUpdate` too.
                latest_update: Some(DatasetUpdateRecord {
                    schema_arn: schema.clone(),
                    creation_date_time: A_MICROSECOND_REMAINDER.at(),
                    last_updated_date_time: THE_LARGEST_REMAINDER.at(),
                    active_at: A_MICROSECOND_REMAINDER.at(),
                }),
            },
        );

        let tracker = event_tracker_arn(REGION, SEEDED);
        state.event_trackers.insert(
            tracker.clone(),
            EventTrackerRecord {
                name: SEEDED.to_string(),
                event_tracker_arn: tracker,
                tracking_id: "reported-timestamps-tracking-id".to_string(),
                dataset_group_arn: group_arn.clone(),
                creation_date_time: THE_LARGEST_REMAINDER.at(),
                last_updated_date_time: A_MICROSECOND_REMAINDER.at(),
                active_at: THE_LARGEST_REMAINDER.at(),
                tags: Vec::new(),
            },
        );

        let import_job = dataset_import_job_arn(REGION, SEEDED);
        state.dataset_import_jobs.insert(
            import_job.clone(),
            DatasetImportJobRecord {
                job_name: SEEDED.to_string(),
                dataset_import_job_arn: import_job,
                dataset_arn: dataset.clone(),
                data_location: Some("s3://personalize-emulator/reported-timestamps/".to_string()),
                role_arn: None,
                import_mode: DEFAULT_IMPORT_MODE.to_string(),
                publish_attribution_metrics_to_s3: false,
                imported_rows: 0,
                creation_date_time: ONE_MILLISECOND.at(),
                last_updated_date_time: A_MICROSECOND_REMAINDER.at(),
                active_at: ONE_MILLISECOND.at(),
                failure_reason: None,
                tags: Vec::new(),
            },
        );

        let export_job = dataset_export_job_arn(REGION, SEEDED);
        state.dataset_export_jobs.insert(
            export_job.clone(),
            DatasetExportJobRecord {
                job_name: SEEDED.to_string(),
                dataset_export_job_arn: export_job,
                dataset_arn: dataset.clone(),
                ingestion_mode: "BULK".to_string(),
                role_arn: format!("arn:aws:iam::000000000000:role/{SEEDED}"),
                destination_path: "s3://personalize-emulator/reported-timestamps-export/"
                    .to_string(),
                kms_key_arn: None,
                creation_date_time: JUST_OVER_A_MILLISECOND.at(),
                last_updated_date_time: THE_LARGEST_REMAINDER.at(),
                active_at: JUST_OVER_A_MILLISECOND.at(),
                failure_reason: None,
                tags: Vec::new(),
            },
        );

        state.solutions.insert(
            solution.clone(),
            SolutionRecord {
                name: SEEDED.to_string(),
                solution_arn: solution.clone(),
                dataset_group_arn: group_arn.clone(),
                region: REGION.to_string(),
                perform_hpo: false,
                perform_auto_ml: false,
                perform_auto_training: None,
                perform_incremental_update: None,
                recipe_arn: recipe.clone(),
                auto_ml_result: false,
                event_type: None,
                solution_config: SolutionConfig::default(),
                creation_date_time: A_MICROSECOND_REMAINDER.at(),
                last_updated_date_time: UNDER_A_MILLISECOND.at(),
                active_at: A_MICROSECOND_REMAINDER.at(),
                versions_created: 1,
                // A solution an `UpdateSolution` changed, so its describe carries the
                // nested timestamps of a `latestSolutionUpdate` too.
                latest_update: Some(SolutionUpdateRecord {
                    solution_update_config: SolutionUpdateConfig::default(),
                    perform_auto_training: None,
                    perform_incremental_update: None,
                    creation_date_time: THE_LARGEST_REMAINDER.at(),
                    last_updated_date_time: JUST_OVER_A_MILLISECOND.at(),
                    active_at: THE_LARGEST_REMAINDER.at(),
                }),
                tags: Vec::new(),
            },
        );

        state.solution_versions.insert(
            version.clone(),
            SolutionVersionRecord {
                name: None,
                solution_version_arn: version.clone(),
                solution_arn: solution.clone(),
                dataset_group_arn: group_arn.clone(),
                recipe_arn: recipe,
                perform_hpo: false,
                perform_auto_ml: false,
                perform_incremental_update: None,
                event_type: None,
                solution_config: SolutionConfig::default(),
                training_mode: DEFAULT_TRAINING_MODE.to_string(),
                training_type: MANUAL_TRAINING_TYPE.to_string(),
                creation_date_time: THE_LARGEST_REMAINDER.at(),
                last_updated_date_time: ONE_NANOSECOND.at(),
                active_at: THE_LARGEST_REMAINDER.at(),
                failure_reason: None,
                trained: super::training::TrainedCatalog::default(),
                stopped_at: None,
                tags: Vec::new(),
            },
        );

        let campaign = campaign_arn(REGION, SEEDED);
        state.campaigns.insert(
            campaign.clone(),
            CampaignRecord {
                name: SEEDED.to_string(),
                campaign_arn: campaign,
                solution_version_arn: version,
                min_provisioned_tps: DEFAULT_MIN_PROVISIONED_TPS,
                campaign_config: None,
                catalog_entries: 0,
                creation_date_time: ONE_MILLISECOND.at(),
                last_updated_date_time: THE_LARGEST_REMAINDER.at(),
                active_at: ONE_MILLISECOND.at(),
                tags: Vec::new(),
            },
        );

        let filter = filter_arn(REGION, SEEDED);
        state.filters.insert(
            filter.clone(),
            FilterRecord {
                name: SEEDED.to_string(),
                filter_arn: filter,
                dataset_group_arn: group_arn,
                filter_expression: "INCLUDE ItemID WHERE Items.GENRE IN (\"comedy\")".to_string(),
                creation_date_time: A_MICROSECOND_REMAINDER.at(),
                last_updated_date_time: JUST_OVER_A_MILLISECOND.at(),
                active_at: A_MICROSECOND_REMAINDER.at(),
                tags: Vec::new(),
            },
        );
    }

    (engine, router)
}

/// Every read of this service reports each stored instant as epoch seconds floored to the
/// millisecond: the whole second the record was stored in, and the millisecond its
/// sub-second remainder falls in — never a digit finer than that, whatever remainder the
/// record carries.
///
/// One row per implemented `Describe*`/`List*` that reports a timestamp, and the millisecond
/// of every `*DateTime` the row's response must carry, nested members included.
#[tokio::test]
async fn every_read_reports_its_records_instants_floored_to_the_millisecond() {
    let (_engine, router) = seeded_router();

    let group = dataset_group_arn(REGION, SEEDED);
    let schema = schema_arn(REGION, SEEDED);
    let dataset = dataset_arn(REGION, SEEDED, "INTERACTIONS");
    let solution = solution_arn(REGION, SEEDED);
    let version = solution_version_arn(REGION, SEEDED, &version_id(1));

    // The expected millisecond of each reported member, as the record's own remainder
    // floors to it — so the row states the rule rather than a number read off a run.
    let schema_pair = vec![A_MICROSECOND_REMAINDER, THE_LARGEST_REMAINDER];
    let group_pair = vec![ONE_NANOSECOND, JUST_OVER_A_MILLISECOND];
    let dataset_pair = vec![UNDER_A_MILLISECOND, ONE_MILLISECOND];
    let tracker_pair = vec![THE_LARGEST_REMAINDER, A_MICROSECOND_REMAINDER];
    let import_pair = vec![ONE_MILLISECOND, A_MICROSECOND_REMAINDER];
    let export_pair = vec![JUST_OVER_A_MILLISECOND, THE_LARGEST_REMAINDER];
    let dataset_export_job = dataset_export_job_arn(REGION, SEEDED);
    let solution_pair = vec![A_MICROSECOND_REMAINDER, UNDER_A_MILLISECOND];
    let solution_update_pair = vec![THE_LARGEST_REMAINDER, JUST_OVER_A_MILLISECOND];
    let version_pair = vec![THE_LARGEST_REMAINDER, ONE_NANOSECOND];
    let campaign_pair = vec![ONE_MILLISECOND, THE_LARGEST_REMAINDER];
    let filter_pair = vec![A_MICROSECOND_REMAINDER, JUST_OVER_A_MILLISECOND];

    let rows: Vec<(&str, &str, Value, Vec<Remainder>)> = vec![
        // The issue's own step, and the describe of the same record.
        (
            "ListSchemas",
            "ListSchemas",
            json!({}),
            schema_pair.clone(),
        ),
        (
            "DescribeSchema",
            "DescribeSchema",
            json!({ "schemaArn": schema }),
            schema_pair,
        ),
        (
            "ListDatasetGroups",
            "ListDatasetGroups",
            json!({}),
            group_pair.clone(),
        ),
        (
            "DescribeDatasetGroup",
            "DescribeDatasetGroup",
            json!({ "datasetGroupArn": group }),
            group_pair,
        ),
        (
            "ListDatasets",
            "ListDatasets",
            json!({}),
            dataset_pair.clone(),
        ),
        (
            "DescribeDataset",
            "DescribeDataset",
            json!({ "datasetArn": &dataset }),
            // The dataset's own pair and its `latestDatasetUpdate`'s.
            [
                dataset_pair,
                vec![A_MICROSECOND_REMAINDER, THE_LARGEST_REMAINDER],
            ]
            .concat(),
        ),
        (
            "ListEventTrackers",
            "ListEventTrackers",
            json!({}),
            tracker_pair.clone(),
        ),
        (
            "DescribeEventTracker",
            "DescribeEventTracker",
            json!({ "eventTrackerArn": event_tracker_arn(REGION, SEEDED) }),
            tracker_pair,
        ),
        (
            "ListDatasetImportJobs",
            "ListDatasetImportJobs",
            json!({}),
            import_pair.clone(),
        ),
        (
            "DescribeDatasetImportJob",
            "DescribeDatasetImportJob",
            json!({ "datasetImportJobArn": dataset_import_job_arn(REGION, SEEDED) }),
            import_pair,
        ),
        (
            "DescribeDatasetExportJob",
            "DescribeDatasetExportJob",
            json!({ "datasetExportJobArn": dataset_export_job }),
            export_pair.clone(),
        ),
        (
            "ListDatasetExportJobs",
            "ListDatasetExportJobs",
            json!({}),
            export_pair.clone(),
        ),
        // "Returns a list of dataset export jobs that use the given dataset": the same
        // summary, reached through the listing's own filter rather than the whole account.
        (
            "ListDatasetExportJobs of a dataset",
            "ListDatasetExportJobs",
            json!({ "datasetArn": dataset }),
            export_pair,
        ),
        (
            "DescribeSolution",
            "DescribeSolution",
            json!({ "solutionArn": solution }),
            // The solution's own pair, its `latestSolutionVersion`'s and its
            // `latestSolutionUpdate`'s.
            [solution_pair, version_pair.clone(), solution_update_pair].concat(),
        ),
        (
            "ListSolutionVersions",
            "ListSolutionVersions",
            json!({}),
            version_pair.clone(),
        ),
        (
            "DescribeSolutionVersion",
            "DescribeSolutionVersion",
            json!({ "solutionVersionArn": version }),
            version_pair,
        ),
        (
            "DescribeCampaign",
            "DescribeCampaign",
            json!({ "campaignArn": campaign_arn(REGION, SEEDED) }),
            campaign_pair,
        ),
        (
            "DescribeFilter",
            "DescribeFilter",
            json!({ "filterArn": filter_arn(REGION, SEEDED) }),
            filter_pair,
        ),
    ];

    for (case, operation, request, remainders) in rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer HTTP 200, got {status} {body:?}"
        );

        let mut found: Vec<(String, Number)> = Vec::new();
        reported(&body, "$", &mut found);
        assert!(
            !found.is_empty(),
            "case {case:?}: expected the response to report a timestamp, got {body:?}"
        );

        let mut actual: Vec<(u64, u32)> = found
            .iter()
            .map(|(path, number)| seconds_and_millis(number, &format!("{case} {path}")))
            .collect();
        actual.sort_unstable();
        let mut expected: Vec<(u64, u32)> = remainders
            .iter()
            .map(|remainder| (BASE_SECONDS, remainder.millis()))
            .collect();
        expected.sort_unstable();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected each stored instant reported as its whole second and the \
             millisecond its remainder falls in, got {found:?}"
        );
    }
}
