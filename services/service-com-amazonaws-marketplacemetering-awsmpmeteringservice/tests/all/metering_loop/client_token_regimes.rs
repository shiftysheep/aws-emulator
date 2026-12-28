// SPDX-License-Identifier: CC0-1.0

//! `MeterUsage`'s TWO duplicate-validation regimes, and the `ClientToken` that selects
//! between them.
//!
//! The model states both and says which applies when. Reporting without a token is
//! validated by the instant reported — "The Timestamp request parameter is rounded down
//! to the hour and used to enforce this once-per-hour rule for idempotency". Reporting
//! WITH one is validated by that token alone — "The Timestamp request parameter is not
//! rounded down to the hour and is not used for duplicate validation. Requests with
//! duplicate Timestamps are aggregated as long as the ClientToken is unique."
//!
//! So the rule driven here is: a request carrying a `ClientToken` the ledger has not seen
//! meters usage of its own, however much the hour it reports already holds, while a
//! request carrying none still gets one report per (dimension, hour). The rows differ
//! along what that generalises over — how many reports share the hour, whether they
//! repeat each other's quantity or instant, which member spells the quantity, and whether
//! they carry allocations — rather than along the shape of any one recorded request.
//!
//! And a token the ledger HAS seen is compared against the request it stands for member by
//! member, on the values that request passed — "Passing the same value to a later call to
//! an operation requires that you also pass the same value for all other parameters ... If
//! you retry the operation with the same `ClientToken`, but with different parameters, the
//! retry fails with an `IdempotencyConflictException` error" — normalizing only what the
//! model says carries no meaning of its own, the quantity by value and the allocations as a
//! set. The reported instant is not one of those: in the regime a `ClientToken` selects it
//! "is not rounded down to the hour", so a retry re-stamped to ANY other second conflicts.
//! The last table here drives that by how far the instant moves (one second, minutes, to
//! either end of its hour, into the next or previous hour), beside the wire order of a
//! set-valued member and which member spells a quantity.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::USAGE_BUCKET_SECS;

use super::*;

/// One report of a row: how far into the shared hour its `Timestamp` falls, the quantity
/// fragment that spells its quantity, and the allocations it splits that quantity into.
struct Report {
    /// Seconds into the hour the report's `Timestamp` names.
    at: i64,
    /// The quantity members, as [`meter_usage_request`] merges them.
    quantity: Value,
    /// `UsageAllocations`, for a report that splits its quantity.
    allocations: Option<Value>,
}

impl Report {
    /// A report spelling `quantity` in the whole-number member and splitting nothing.
    fn whole(at: i64, quantity: i64) -> Self {
        Self {
            at,
            quantity: json!({"UsageQuantity": quantity}),
            allocations: None,
        }
    }
}

/// One row: the dimension every report of the row meters, and the reports it sends into
/// one hour, in order.
struct Row {
    case: &'static str,
    dimension: &'static str,
    reports: Vec<Report>,
}

/// The reports-in-one-hour table. Every row sends more than one report into a SINGLE
/// hour, each under a `ClientToken` of its own, and differs from the others along what
/// the token regime generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a second report of the hour, with another quantity",
            dimension: DIMENSIONS[0],
            reports: vec![Report::whole(120, 10), Report::whole(1_800, 4)],
        },
        Row {
            case: "a second report repeating the first report's instant and quantity",
            dimension: DIMENSIONS[1],
            reports: vec![Report::whole(900, 7), Report::whole(900, 7)],
        },
        Row {
            case: "three reports spread across the hour",
            dimension: DIMENSIONS[2],
            // The last second of the hour is still in it: the bucket is [start, start+3600).
            reports: vec![
                Report::whole(0, 1),
                Report::whole(1_805, 2),
                Report::whole(3_599, 3),
            ],
        },
        Row {
            case: "the same quantity respelled in the decimal member at the same instant",
            dimension: DIMENSIONS[0],
            reports: vec![
                Report::whole(600, 5),
                Report {
                    at: 600,
                    quantity: json!({"UsageQuantityAsDecimal": "5.000"}),
                    allocations: None,
                },
            ],
        },
        Row {
            case: "reports that split their quantity into allocations",
            dimension: DIMENSIONS[1],
            reports: vec![
                Report {
                    at: 60,
                    quantity: json!({"UsageQuantity": 6}),
                    allocations: Some(json!([
                        {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "blue"}]},
                        {"AllocatedUsageQuantity": 4, "Tags": [{"Key": "team", "Value": "green"}]},
                    ])),
                },
                Report {
                    at: 180,
                    quantity: json!({"UsageQuantity": 6}),
                    allocations: Some(json!([
                        {"AllocatedUsageQuantity": 6, "Tags": [{"Key": "team", "Value": "blue"}]},
                    ])),
                },
            ],
        },
        Row {
            case: "reports of no usage at all",
            dimension: DIMENSIONS[2],
            // `UsageQuantity` is `range 0..2147483647`, so zero is a quantity like any other.
            reports: vec![Report::whole(10, 0), Report::whole(20, 0)],
        },
    ]
}

/// The start of the hour before the current one: every instant in it is in the past and
/// no more than two hours old, which `MeterUsage`'s six-hour backdating window admits
/// whatever second of whatever hour the suite runs in.
fn shared_hour_start() -> i64 {
    let now = now_secs();
    now - now.rem_euclid(USAGE_BUCKET_SECS) - USAGE_BUCKET_SECS
}

/// A fresh idempotency token — what the model requires of a caller reporting several
/// times in one hour, and what it notes the latest SDKs and CLI insert by themselves.
fn fresh_token(index: usize) -> String {
    format!("3f9ab1c4-0000-4000-8000-{index:012}")
}

/// The `MeterUsage` request one report sends, under its own `ClientToken`.
fn request_for(dimension: &str, report: &Report, hour_start: i64, index: usize) -> Value {
    let mut body = meter_usage_request(dimension, hour_start + report.at, &report.quantity);
    body["ClientToken"] = json!(fresh_token(index));
    if let Some(allocations) = &report.allocations {
        body["UsageAllocations"] = allocations.clone();
    }
    body
}

/// A `ClientToken` the ledger has not seen meters usage of its own: every report of the
/// hour is stored under its own `MeteringRecordId`, none is refused as a duplicate, and
/// none collapses into an earlier record.
#[tokio::test]
async fn a_unique_client_token_meters_usage_the_reported_hour_already_holds() {
    for row in rows() {
        // A store of its own per row, so the hour is free when the row begins and the
        // ledger holds exactly what the row reported.
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();
        let mut ids: Vec<String> = Vec::new();

        for (index, report) in row.reports.iter().enumerate() {
            let case = format!("{} (report {})", row.case, index + 1);
            let request = request_for(row.dimension, report, hour_start, index);
            let answer = ok_call(&router, "MeterUsage", &request).await;
            let id = metering_record_id(&case, &answer);
            assert!(
                !ids.contains(&id),
                "case {case:?}: a report under a fresh ClientToken takes a record of its own, \
                 but it replayed {id} out of {ids:?}"
            );
            ids.push(id);
            assert_eq!(
                ledger_len(&engine),
                index + 1,
                "case {case:?}: every report so far is in the ledger, got {} record(s)",
                ledger_len(&engine)
            );
        }

        // What the ledger holds is what the row reported: one record per report, each with
        // the id the response named, the instant and quantity it carried — and all of them
        // in ONE hour, which is what makes the row about the regime at all.
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        for (index, report) in row.reports.iter().enumerate() {
            let case = format!("{} (report {})", row.case, index + 1);
            let stored = &state.metering_records[index];
            assert_eq!(
                (
                    stored.metering_record_id.as_str(),
                    stored.dimension.as_str(),
                    stored.quantity,
                    stored.timestamp_secs,
                ),
                (
                    ids[index].as_str(),
                    row.dimension,
                    fragment_quantity(&report.quantity),
                    hour_start + report.at,
                ),
                "case {case:?}: the stored record must be the usage this report named, got \
                 {stored:?}"
            );
            assert_eq!(
                stored.timestamp_secs.div_euclid(USAGE_BUCKET_SECS),
                hour_start.div_euclid(USAGE_BUCKET_SECS),
                "case {case:?}: every report of the row falls in one hour, got {}",
                stored.timestamp_secs
            );
        }
    }
}

/// The other regime is untouched: a report carrying NO `ClientToken` is still validated
/// by the hour it reports, whichever regime wrote the record already there.
#[tokio::test]
async fn a_report_carrying_no_client_token_is_still_one_per_hour() {
    // The rows differ along what the token-less report says about the metered hour.
    let rows: &[(&str, i64, Option<&str>)] = &[
        (
            "the quantity the hour was metered with",
            9,
            None,
        ),
        (
            "another quantity for the metered hour",
            4,
            Some("DuplicateRequestException"),
        ),
    ];

    for (case, quantity, refusal) in rows {
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();

        // The hour is metered first by a report that DOES carry a token.
        let mut metered = meter_usage_request(DIMENSIONS[0], hour_start + 30, &json!({"UsageQuantity": 9}));
        metered["ClientToken"] = json!(fresh_token(0));
        let first = ok_call(&router, "MeterUsage", &metered).await;
        let stored_id = metering_record_id(case, &first);

        let token_less =
            meter_usage_request(DIMENSIONS[0], hour_start + 2_400, &json!({"UsageQuantity": quantity}));
        match refusal {
            Some(code) => {
                expect_error(&router, case, "MeterUsage", &token_less, 400, code).await;
            }
            None => {
                let replay = ok_call(&router, "MeterUsage", &token_less).await;
                assert_eq!(
                    metering_record_id(case, &replay),
                    stored_id,
                    "case {case:?}: a token-less report of a metered hour replays its record, \
                     got {replay}"
                );
            }
        }
        assert_eq!(
            ledger_len(&engine),
            1,
            "case {case:?}: a token-less report meters nothing further in a metered hour, got {} \
             record(s)",
            ledger_len(&engine)
        );
    }
}

/// One row of the retry-identity table: the report a `ClientToken` is first seen on, and
/// the retry it is presented with.
struct RetryRow {
    case: &'static str,
    dimension: &'static str,
    /// The members the first report carries beside the product, dimension and instant.
    first: Value,
    /// Seconds into [`shared_hour_start`] the first report's `Timestamp` names.
    at: i64,
    /// The members the retry spells differently, merged over the first report. A member
    /// the patch names `null` is one the retry leaves out.
    patch: Value,
    /// Whether the retry passed a different VALUE for some other parameter — the instant
    /// to the second, the quantity by value, the allocations as a set.
    conflicts: bool,
}

/// The retry-identity table. Every row reports once under a token of its own and then
/// retries under the same token, differing from the others along what the comparison
/// generalises over: how far the re-stamped instant moves (one second, minutes, to either
/// end of its hour, one second past each end, a whole hour), the wire order of the
/// allocation list and of the tags inside one allocation, which buckets the quantity is
/// split into, and which member spells a quantity.
fn retry_rows(hour_start: i64) -> Vec<RetryRow> {
    // Two allocations, named by their tags, splitting a quantity of 4.
    let split = json!([
        {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
        {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "red"}]},
    ]);
    vec![
        RetryRow {
            case: "the instant re-stamped later in the hour it reported",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 10}),
            at: 120,
            patch: json!({"Timestamp": hour_start + 3_000}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant re-stamped one second later",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 10}),
            at: 120,
            patch: json!({"Timestamp": hour_start + 121}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant re-stamped one second earlier",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 10}),
            at: 120,
            patch: json!({"Timestamp": hour_start + 119}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant re-stamped at the first second of that hour",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 7}),
            at: 1_500,
            patch: json!({"Timestamp": hour_start}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant re-stamped at the last second of that hour",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 7}),
            at: 1_500,
            // The bucket is [start, start + 3600), so its last second is still in it.
            patch: json!({"Timestamp": hour_start + USAGE_BUCKET_SECS - 1}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant re-stamped to the very second it already reported",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 7}),
            at: 1_500,
            patch: json!({"Timestamp": hour_start + 1_500}),
            conflicts: false,
        },
        RetryRow {
            case: "the instant one second before that hour",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 2}),
            at: 0,
            patch: json!({"Timestamp": hour_start - 1}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant one second past that hour",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 2}),
            at: USAGE_BUCKET_SECS - 1,
            patch: json!({"Timestamp": hour_start + USAGE_BUCKET_SECS}),
            conflicts: true,
        },
        RetryRow {
            case: "the same second of a whole hour earlier",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 5}),
            at: 600,
            patch: json!({"Timestamp": hour_start - USAGE_BUCKET_SECS + 600}),
            conflicts: true,
        },
        RetryRow {
            case: "the same allocation buckets listed in reverse order",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 240,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "red"}]},
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
            ]}),
            conflicts: false,
        },
        RetryRow {
            case: "the same three allocation buckets rotated",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 6, "UsageAllocations": [
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
                {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "red"}]},
                {"AllocatedUsageQuantity": 3},
            ]}),
            at: 300,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 3},
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
                {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "red"}]},
            ]}),
            conflicts: false,
        },
        RetryRow {
            case: "the tags of one allocation listed in another order",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 4, "UsageAllocations": [
                {"AllocatedUsageQuantity": 4, "Tags": [
                    {"Key": "team", "Value": "blue"},
                    {"Key": "env", "Value": "prod"},
                ]},
            ]}),
            at: 360,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 4, "Tags": [
                    {"Key": "env", "Value": "prod"},
                    {"Key": "team", "Value": "blue"},
                ]},
            ]}),
            conflicts: false,
        },
        RetryRow {
            case: "the same buckets holding each other's share",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 420,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "blue"}]},
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "red"}]},
            ]}),
            conflicts: true,
        },
        RetryRow {
            case: "the same quantity split into other buckets",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 480,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 4, "Tags": [{"Key": "team", "Value": "blue"}]},
            ]}),
            conflicts: true,
        },
        RetryRow {
            case: "another quantity for the same hour",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 4}),
            at: 540,
            patch: json!({"UsageQuantity": 5}),
            conflicts: true,
        },
        RetryRow {
            case: "the quantity and its shares respelled in the decimal member",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 600,
            patch: json!({
                "UsageQuantity": null,
                "UsageQuantityAsDecimal": "4.000",
                "UsageAllocations": [
                    {"AllocatedUsageQuantityAsDecimal": "1.0", "Tags": [{"Key": "team", "Value": "blue"}]},
                    {"AllocatedUsageQuantityAsDecimal": "3.00", "Tags": [{"Key": "team", "Value": "red"}]},
                ],
            }),
            conflicts: false,
        },
    ]
}

/// The retry a row sends: the first report with the row's members spelled differently.
/// A member the patch names `null` is one the retry leaves OUT, so a row can move a
/// quantity from one member of its pair to the other.
fn retried(first: &Value, patch: &Value) -> Value {
    let mut retry = first.clone();
    let members = retry.as_object_mut().expect("a request is a JSON object");
    for (member, value) in patch.as_object().expect("a patch is a JSON object") {
        if value.is_null() {
            members.remove(member);
        } else {
            members.insert(member.clone(), value.clone());
        }
    }
    retry
}

/// What a `ClientToken` stands for is the request it was first seen on, compared member by
/// member on the values that request passed: the instant to the second — in this regime
/// "The Timestamp request parameter is not rounded down to the hour" — the quantity by
/// value, and the allocations as the set of tagged buckets they split it into. A retry
/// passing the same value for every other parameter replays the stored `MeteringRecordId`;
/// one that passes a different value for any of them is the 409
/// `IdempotencyConflictException`. Either way the retry writes nothing.
#[tokio::test]
async fn a_reused_client_token_is_compared_against_the_request_it_stands_for() {
    let hour_start = shared_hour_start();

    for (index, row) in retry_rows(hour_start).iter().enumerate() {
        // A store of its own per row, so the row's own report is all the ledger holds.
        let (router, engine) = seeded();
        let case = row.case;

        let mut first = meter_usage_request(row.dimension, hour_start + row.at, &row.first);
        if let Some(allocations) = row.first.get("UsageAllocations") {
            first["UsageAllocations"] = allocations.clone();
        }
        first["ClientToken"] = json!(fresh_token(index));
        let stored = ok_call(&router, "MeterUsage", &first).await;
        let stored_id = metering_record_id(case, &stored);

        let retry = retried(&first, &row.patch);
        if row.conflicts {
            expect_error(
                &router,
                case,
                "MeterUsage",
                &retry,
                409,
                "IdempotencyConflictException",
            )
            .await;
        } else {
            let replay = ok_call(&router, "MeterUsage", &retry).await;
            assert_eq!(
                metering_record_id(case, &replay),
                stored_id,
                "case {case:?}: a retry passing the same value for every other parameter \
                 replays {stored_id}, got {replay}"
            );
        }

        // Neither answer metered anything further, and the record the ledger holds is the
        // one the FIRST report stored — a replay reports it rather than re-metering it.
        assert_eq!(
            ledger_len(&engine),
            1,
            "case {case:?}: the retry must store no further record, got {} record(s)",
            ledger_len(&engine)
        );
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        let only = &state.metering_records[0];
        assert_eq!(
            (only.metering_record_id.as_str(), only.timestamp_secs),
            (stored_id.as_str(), hour_start + row.at),
            "case {case:?}: the ledger still holds the first report's record, got {only:?}"
        );
    }
}

/// And a token is still a token: reusing one is judged against the usage it stands for,
/// not against the hour — a retry that reports other usage conflicts (HTTP 409) even
/// where the hour has room for the report, whether what it changed is the quantity or the
/// instant, and only a retry repeating the very same report replays its record.
#[tokio::test]
async fn a_reused_client_token_is_judged_against_the_usage_it_stands_for() {
    let (router, engine) = seeded();
    let hour_start = shared_hour_start();

    let request = {
        let mut body =
            meter_usage_request(DIMENSIONS[0], hour_start + 45, &json!({"UsageQuantity": 3}));
        body["ClientToken"] = json!(fresh_token(0));
        body
    };
    let first = ok_call(&router, "MeterUsage", &request).await;
    let stored_id = metering_record_id("the first report", &first);

    // The rows differ along what the retry changes about the usage reported.
    let rows: &[(&str, &str, Value)] = &[
        ("nothing changed", "replays", json!({})),
        (
            "another quantity in the same hour",
            "conflicts",
            json!({"UsageQuantity": 8}),
        ),
        (
            // A different value for the `Timestamp` parameter, which this regime does not
            // round down: a different report.
            "another instant in the same hour",
            "conflicts",
            json!({"Timestamp": hour_start + 2_000}),
        ),
        (
            "an instant in another hour",
            "conflicts",
            json!({"Timestamp": hour_start + 45 - USAGE_BUCKET_SECS}),
        ),
    ];

    for (case, expectation, patch) in rows {
        let mut retry = request.clone();
        for (member, value) in patch.as_object().expect("a patch is a JSON object") {
            retry[member] = value.clone();
        }
        if *expectation == "conflicts" {
            expect_error(
                &router,
                case,
                "MeterUsage",
                &retry,
                409,
                "IdempotencyConflictException",
            )
            .await;
        } else {
            let replay = ok_call(&router, "MeterUsage", &retry).await;
            assert_eq!(
                metering_record_id(case, &replay),
                stored_id,
                "case {case:?}: a token seen before replays its stored record, got {replay}"
            );
        }
        assert_eq!(
            ledger_len(&engine),
            1,
            "case {case:?}: a reused token stores no further record, got {} record(s)",
            ledger_len(&engine)
        );
    }
}

/// One row of the already-metered-hour table: the report that meters the hour first, and
/// the further reports the token regime adds to that SAME hour afterwards.
struct HourRow {
    case: &'static str,
    dimension: &'static str,
    first: Report,
    later: Vec<Report>,
}

/// The already-metered-hour table. Every row meters one hour and then adds further
/// records to it under fresh tokens, differing from the others along what the index rule
/// generalises over: how many records join the hour, where in the hour they fall, whether
/// they repeat the first report's quantity, which member spells it, and whether they split
/// it into allocations.
fn hour_rows() -> Vec<HourRow> {
    vec![
        HourRow {
            case: "a later report of the hour, with another quantity",
            dimension: DIMENSIONS[0],
            first: Report::whole(120, 10),
            later: vec![Report::whole(1_800, 4)],
        },
        HourRow {
            case: "a later report repeating the first report's quantity",
            dimension: DIMENSIONS[1],
            first: Report::whole(900, 7),
            later: vec![Report::whole(1_200, 7)],
        },
        HourRow {
            case: "three later reports spread across the hour",
            dimension: DIMENSIONS[2],
            // The last second of the hour is still in it: the bucket is [start, start+3600).
            later: vec![
                Report::whole(1_805, 2),
                Report::whole(2_400, 3),
                Report::whole(3_599, 8),
            ],
            first: Report::whole(0, 1),
        },
        HourRow {
            case: "a later report respelling the first quantity in the decimal member",
            dimension: DIMENSIONS[0],
            first: Report::whole(600, 5),
            later: vec![Report {
                at: 1_500,
                quantity: json!({"UsageQuantityAsDecimal": "5.000"}),
                allocations: None,
            }],
        },
        HourRow {
            case: "a later report splitting another quantity into allocations",
            dimension: DIMENSIONS[1],
            first: Report::whole(60, 6),
            later: vec![Report {
                at: 180,
                quantity: json!({"UsageQuantity": 3}),
                allocations: Some(json!([
                    {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
                    {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "green"}]},
                ])),
            }],
        },
        HourRow {
            case: "an hour first metered by a report that split its quantity",
            dimension: DIMENSIONS[2],
            first: Report {
                at: 240,
                quantity: json!({"UsageQuantity": 9}),
                allocations: Some(json!([
                    {"AllocatedUsageQuantity": 9, "Tags": [{"Key": "env", "Value": "prod"}]},
                ])),
            },
            later: vec![Report::whole(2_000, 2)],
        },
    ]
}

/// A token-less report of `dimension` in the hour starting at `hour_start`, spelling
/// `quantity` — the regime the hour index answers, whichever regime wrote the records the
/// hour holds.
fn token_less_report(dimension: &str, hour_start: i64, at: i64, quantity: &Value) -> Value {
    meter_usage_request(dimension, hour_start + at, quantity)
}

/// What the once-per-hour rule replays for an hour is the record that hour was FIRST
/// metered with. A later record of the same hour — which only the `ClientToken` regime can
/// add, the hour being no de-duplication key there — joins the ledger without repointing
/// what the hour answers, because `MeterUsage` states "You can't modify values after
/// they're recorded".
///
/// So after the hour has taken further records, a token-less report of the quantity it was
/// recorded with still replays the FIRST record's id, and a token-less report of a quantity
/// only a LATER record carries is a duplicate of that hour rather than a replay of that
/// later record.
#[tokio::test]
async fn a_later_report_of_a_metered_hour_does_not_repoint_what_it_replays() {
    for row in hour_rows() {
        // A store of its own per row, so the hour is free when the row begins.
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();
        let case = row.case;

        let first = request_for(row.dimension, &row.first, hour_start, 0);
        let answer = ok_call(&router, "MeterUsage", &first).await;
        let first_id = metering_record_id(case, &answer);

        for (index, report) in row.later.iter().enumerate() {
            let later_case = format!("{case} (later report {})", index + 1);
            let request = request_for(row.dimension, report, hour_start, index + 1);
            let later = ok_call(&router, "MeterUsage", &request).await;
            assert_ne!(
                metering_record_id(&later_case, &later),
                first_id,
                "case {later_case:?}: a report under a fresh ClientToken takes a record of its \
                 own, got {later}"
            );
        }
        let metered = 1 + row.later.len();
        assert_eq!(
            ledger_len(&engine),
            metered,
            "case {case:?}: the hour holds every report the row sent, got {} record(s)",
            ledger_len(&engine)
        );

        // The hour still replays the record it was FIRST metered with.
        let probe = token_less_report(row.dimension, hour_start, 2_900, &row.first.quantity);
        let replay = ok_call(&router, "MeterUsage", &probe).await;
        assert_eq!(
            metering_record_id(case, &replay),
            first_id,
            "case {case:?}: a token-less report of the metered hour replays the record it was \
             first metered with ({first_id}), got {replay}"
        );

        // And the quantity it is compared against is that record's: a quantity only a
        // later record of the hour carries is a duplicate, never a replay of it.
        for (index, report) in row.later.iter().enumerate() {
            if fragment_quantity(&report.quantity) == fragment_quantity(&row.first.quantity) {
                continue;
            }
            let later_case = format!("{case} (the quantity of later report {})", index + 1);
            let other = token_less_report(row.dimension, hour_start, 3_000, &report.quantity);
            expect_error(
                &router,
                &later_case,
                "MeterUsage",
                &other,
                400,
                "DuplicateRequestException",
            )
            .await;
        }

        assert_eq!(
            ledger_len(&engine),
            metered,
            "case {case:?}: a token-less report meters nothing further in a metered hour, got {} \
             record(s)",
            ledger_len(&engine)
        );
    }
}

/// The `ClientToken` whose ledger entry the rows below evict.
const FORGOTTEN_TOKEN: &str = "6c1e5f40-0000-4000-8000-00000000f0f0";

/// The quantity the forgotten-token rows report, in the whole-number member.
const FORGOTTEN_TOKEN_QUANTITY: i64 = 9;

/// Make the `ClientToken` ledger forget `token` the way its own cap does: recording
/// `MAX_IDEMPOTENCY_TOKENS` further distinct tokens evicts the oldest entries, the one
/// recorded before them included.
///
/// Driven through the state API the handler writes with, because reaching the cap over
/// HTTP would mean thousands of calls.
fn forget_client_token(engine: &engine::InMemoryEngine, token: &str) {
    let state = engine.state::<MeteringState>();
    let mut state = state.lock();
    for index in 0..MAX_IDEMPOTENCY_TOKENS {
        state.idempotency.record(
            format!("evicting-{index:08}"),
            IdempotencyEntry {
                request_fingerprint: index as u64,
                metering_record_id: format!("record-{index}"),
            },
        );
    }
    assert!(
        state.idempotency.get(token).is_none(),
        "case {token:?}: past the cap of {MAX_IDEMPOTENCY_TOKENS} entries the oldest token is \
         forgotten"
    );
}

/// The forgotten-token table: what the retry respells about the report it repeats.
fn forgotten_token_rows(hour_start: i64) -> Vec<(&'static str, Value)> {
    vec![
        ("the identical request", json!({})),
        (
            "the instant re-stamped later in the same hour",
            json!({"Timestamp": hour_start + 2_500}),
        ),
        (
            "the quantity respelled in the decimal member",
            json!({"UsageQuantity": null, "UsageQuantityAsDecimal": "9.00"}),
        ),
    ]
}

/// A `ClientToken` the ledger has FORGOTTEN — evicted at its cap, which is
/// indistinguishable from an idempotency window that has passed — is a token the ledger
/// has not seen, so the retry carrying it reports usage of its own: a request carrying a
/// token is validated by that token alone, and "The Timestamp request parameter is not
/// rounded down to the hour and is not used for duplicate validation. Requests with
/// duplicate Timestamps are aggregated as long as the ClientToken is unique."
///
/// What such a retry does NOT do is change what the hour already holds: the record it adds
/// leaves the once-per-hour rule replaying the record the hour was first metered with.
#[tokio::test]
async fn a_retry_whose_client_token_was_forgotten_reports_usage_of_its_own() {
    let hour_start = shared_hour_start();

    for (case, patch) in forgotten_token_rows(hour_start) {
        // A store of its own per row, so the ledger holds exactly this row's reports.
        let (router, engine) = seeded();

        let mut request = meter_usage_request(
            DIMENSIONS[0],
            hour_start + 45,
            &json!({"UsageQuantity": FORGOTTEN_TOKEN_QUANTITY}),
        );
        request["ClientToken"] = json!(FORGOTTEN_TOKEN);
        let first = ok_call(&router, "MeterUsage", &request).await;
        let first_id = metering_record_id(case, &first);

        forget_client_token(&engine, FORGOTTEN_TOKEN);

        let retry = retried(&request, &patch);
        let answer = ok_call(&router, "MeterUsage", &retry).await;
        let retry_id = metering_record_id(case, &answer);
        assert_ne!(
            retry_id, first_id,
            "case {case:?}: a token the ledger no longer holds reports usage of its own, but it \
             replayed {first_id}"
        );
        assert_eq!(
            ledger_len(&engine),
            2,
            "case {case:?}: the retry's own record joins the hour, got {} record(s)",
            ledger_len(&engine)
        );

        // The hour it reported still answers with the record it was FIRST metered with:
        // the retry's record was appended, not written over the index entry.
        let token_less = token_less_report(
            DIMENSIONS[0],
            hour_start,
            3_100,
            &json!({"UsageQuantity": FORGOTTEN_TOKEN_QUANTITY}),
        );
        let replay = ok_call(&router, "MeterUsage", &token_less).await;
        assert_eq!(
            metering_record_id(case, &replay),
            first_id,
            "case {case:?}: the metered hour still replays {first_id}, got {replay}"
        );
        assert_eq!(
            ledger_len(&engine),
            2,
            "case {case:?}: a token-less report meters nothing further in a metered hour, got {} \
             record(s)",
            ledger_len(&engine)
        );
    }
}

/// One record of the ledger-cap table below, appended through the state API the handlers
/// write with — reaching the ledger's cap over HTTP would mean tens of thousands of calls.
fn append_record(
    state: &mut MeteringState,
    dimension: &str,
    timestamp_secs: i64,
    quantity: i32,
) -> String {
    let metering_record_id = state.mint_metering_record_id();
    state.record_usage(MeteringRecord {
        metering_record_id: metering_record_id.clone(),
        product_code: PRODUCT.to_string(),
        license_arn: None,
        customer_identifier: String::new(),
        customer_aws_account_id: Some(caller_account()),
        dimension: dimension.to_string(),
        quantity: Quantity::from_whole(quantity),
        timestamp_secs,
        usage_allocations: Vec::new(),
        created_at: SystemTime::now(),
    });
    metering_record_id
}

/// One state the hour's de-duplication entry passes through as the ledger's cap drops the
/// records that hour holds: how many further records the cap must take to reach it, and the
/// record the entry must name there, with the quantity that record was recorded with.
struct CapRow<'a> {
    case: &'static str,
    further: usize,
    expected: Option<(&'a str, i32)>,
}

/// An hour the token regime gave more than one record outlives the first of them: when the
/// ledger's cap drops that record, the hour's de-duplication entry moves on to the OLDEST
/// record the ledger still holds for it, and is dropped only once the hour holds none — so
/// the index neither outlives a record nor forgets an hour the ledger still has one for.
#[tokio::test]
async fn an_evicted_record_hands_its_hour_to_the_oldest_record_left_in_it() {
    let (_router, engine) = seeded();
    let state = engine.state::<MeteringState>();
    let mut state = state.lock();

    // Two records in ONE hour — what a second `ClientToken` reporting that hour appends —
    // and then filler records in hours of their own until the ledger is exactly full.
    let shared_hour_secs = 0;
    let first = append_record(&mut state, DIMENSIONS[0], shared_hour_secs, 11);
    let second = append_record(&mut state, DIMENSIONS[0], shared_hour_secs + 1_800, 22);
    for hour in 1..=(MAX_METERING_RECORDS - 2) {
        append_record(
            &mut state,
            DIMENSIONS[0],
            i64::try_from(hour).expect("a filler hour fits in an i64") * USAGE_BUCKET_SECS,
            1,
        );
    }

    // The rows are the states the hour's entry passes through as the cap drops the records
    // it holds, oldest first: the record it was first metered with, the one left after
    // that record is evicted, and nothing once the hour is empty.
    let rows = [
        CapRow {
            case: "the hour is full of records",
            further: 0,
            expected: Some((first.as_str(), 11)),
        },
        CapRow {
            case: "the first record of the hour evicted",
            further: 1,
            expected: Some((second.as_str(), 22)),
        },
        CapRow {
            case: "every record of the hour evicted",
            further: 1,
            expected: None,
        },
    ];

    // The hour each further filler record takes, so no two of them share a key.
    let mut next_hour = MAX_METERING_RECORDS - 1;
    for CapRow {
        case,
        further,
        expected,
    } in rows
    {
        for _ in 0..further {
            append_record(
                &mut state,
                DIMENSIONS[0],
                i64::try_from(next_hour).expect("a filler hour fits in an i64") * USAGE_BUCKET_SECS,
                1,
            );
            next_hour += 1;
        }
        let entry = state
            .dedup_entry_in_hour(
                PRODUCT,
                "",
                CustomerIdentity::new(None, Some(&caller_account())),
                DIMENSIONS[0],
                shared_hour_secs,
            )
            .cloned();
        let actual = entry
            .as_ref()
            .map(|entry| (entry.metering_record_id.as_str(), entry.quantity));
        let expected = expected.map(|(id, quantity)| (id, Quantity::from_whole(quantity)));
        assert_eq!(
            actual, expected,
            "case {case:?}: the hour's entry must name the oldest record the ledger still holds \
             for it, got {entry:?}"
        );
        assert_eq!(
            state.metering_records.len(),
            MAX_METERING_RECORDS,
            "case {case:?}: the ledger stays capped at {MAX_METERING_RECORDS}, got {}",
            state.metering_records.len()
        );
    }
}

/// One stored record, as the two metering operations write them.
fn stored_record(
    license_arn: Option<&str>,
    customer_identifier: &str,
    customer_aws_account_id: Option<&str>,
    dimension: &str,
    timestamp_secs: i64,
) -> MeteringRecord {
    MeteringRecord {
        metering_record_id: format!("record-{dimension}-{timestamp_secs}"),
        product_code: PRODUCT.to_string(),
        license_arn: license_arn.map(ToString::to_string),
        customer_identifier: customer_identifier.to_string(),
        customer_aws_account_id: customer_aws_account_id.map(ToString::to_string),
        dimension: dimension.to_string(),
        quantity: Quantity::from_whole(1),
        timestamp_secs,
        usage_allocations: Vec::new(),
        created_at: SystemTime::now(),
    }
}

/// The two spellings of one de-duplication key stay in step: a record ANSWERS for exactly the keys
/// it is INDEXED under, so the comparison the eviction walk takes over a record's members
/// (`MeteringRecord::occupies`) and the keys `record_usage` writes the record's entry under
/// (`MeteringRecord::dedup_keys`) cannot drift apart.
///
/// The records span what a key is built from: the agreement the usage was metered under (none, and
/// one of two licenses), the forms the buyer is named by (the legacy identifier, the account id,
/// both), the dimension, and the hour the reported instant falls in (two instants of one hour, and
/// another hour).
#[test]
fn a_record_answers_for_exactly_the_keys_it_is_indexed_under() {
    let account = caller_account();
    let hour = 1_765_000_000 - 1_765_000_000 % USAGE_BUCKET_SECS;
    let records = [
        (
            "no agreement, named by its account id",
            stored_record(None, "", Some(&account), DIMENSIONS[0], hour + 10),
        ),
        (
            "no agreement, the same hour and dimension, named by both forms",
            stored_record(
                None,
                CUSTOMER_BY_IDENTIFIER,
                Some(&account),
                DIMENSIONS[0],
                hour + 2_000,
            ),
        ),
        (
            "no agreement, named by its legacy identifier alone",
            stored_record(None, CUSTOMER_BY_IDENTIFIER, None, DIMENSIONS[1], hour + 30),
        ),
        (
            "metered under an agreement",
            stored_record(
                Some("arn:aws:license-manager:us-east-1:315241236658:license/l-6f2b9a"),
                "",
                Some(&account),
                DIMENSIONS[0],
                hour + 10,
            ),
        ),
        (
            "metered under another agreement, in another hour",
            stored_record(
                Some("arn:aws:license-manager:us-east-1:408211309955:license/l-91ccde"),
                "",
                Some(&account),
                DIMENSIONS[2],
                hour - USAGE_BUCKET_SECS,
            ),
        ),
    ];

    // Every key any of these records is indexed under, so each record is asked about its own keys
    // and about every other record's.
    let keys: Vec<_> = records
        .iter()
        .flat_map(|(_, record)| record.dedup_keys())
        .collect();

    for (case, record) in &records {
        let own: Vec<_> = record.dedup_keys().collect();
        assert!(
            !own.is_empty(),
            "case {case:?}: a record that names its buyer is indexed under at least one key"
        );
        for key in &keys {
            let indexed = own.contains(key);
            assert_eq!(
                record.occupies(key),
                indexed,
                "case {case:?}: the record must answer for {key:?} exactly where it is indexed \
                 under it ({indexed}), got {}",
                record.occupies(key)
            );
        }
    }
}

/// The same two spellings of the HOUR key stay in step: a record answers for exactly the hour keys
/// it is indexed under, so the walk an eviction takes over a record's members
/// (`MeteringRecord::occupies_hour`) and the keys `record_usage` writes the hour's entry under
/// (`MeteringRecord::hour_keys`) cannot drift apart either.
///
/// The records span what an hour key is built from, the same ground the instant-keyed spelling is
/// driven over: two instants of ONE hour are one key here, and another hour is another key.
#[test]
fn a_record_answers_for_exactly_the_hours_it_is_indexed_under() {
    let account = caller_account();
    let hour = 1_765_000_000 - 1_765_000_000 % USAGE_BUCKET_SECS;
    let records = [
        (
            "no agreement, named by its account id",
            stored_record(None, "", Some(&account), DIMENSIONS[0], hour + 10),
        ),
        (
            "no agreement, the same hour and dimension, named by both forms",
            stored_record(
                None,
                CUSTOMER_BY_IDENTIFIER,
                Some(&account),
                DIMENSIONS[0],
                hour + 2_000,
            ),
        ),
        (
            "no agreement, named by its legacy identifier alone",
            stored_record(None, CUSTOMER_BY_IDENTIFIER, None, DIMENSIONS[1], hour + 30),
        ),
        (
            "metered under an agreement",
            stored_record(
                Some("arn:aws:license-manager:us-east-1:315241236658:license/l-6f2b9a"),
                "",
                Some(&account),
                DIMENSIONS[0],
                hour + 10,
            ),
        ),
        (
            "metered under another agreement, in another hour",
            stored_record(
                Some("arn:aws:license-manager:us-east-1:408211309955:license/l-91ccde"),
                "",
                Some(&account),
                DIMENSIONS[2],
                hour - USAGE_BUCKET_SECS,
            ),
        ),
    ];

    let keys: Vec<_> = records
        .iter()
        .flat_map(|(_, record)| record.hour_keys())
        .collect();

    for (case, record) in &records {
        let own: Vec<_> = record.hour_keys().collect();
        assert!(
            !own.is_empty(),
            "case {case:?}: a record that names its buyer is indexed under at least one hour key"
        );
        for key in &keys {
            let indexed = own.contains(key);
            assert_eq!(
                record.occupies_hour(key),
                indexed,
                "case {case:?}: the record must answer for the hour {key:?} exactly where it is \
                 indexed under it ({indexed}), got {}",
                record.occupies_hour(key)
            );
        }
        // The hour key is the record's own key with its instant rounded down to the hour.
        let instant_keys: Vec<_> = record.dedup_keys().collect();
        for (hour_key, instant_key) in own.iter().zip(&instant_keys) {
            assert_eq!(
                (
                    &hour_key.0,
                    &hour_key.1,
                    &hour_key.2,
                    &hour_key.3,
                    hour_key.4
                ),
                (
                    &instant_key.0,
                    &instant_key.1,
                    &instant_key.2,
                    &instant_key.3,
                    instant_key.4 - instant_key.4.rem_euclid(USAGE_BUCKET_SECS)
                ),
                "case {case:?}: the hour key is the instant key rounded down to the hour, got \
                 {hour_key:?} against {instant_key:?}"
            );
        }
    }
}

/// One row of the backdated-report table: the report that meters the hour, the further reports the
/// token regime adds to that SAME hour afterwards — placed BEFORE the first one in the hour as
/// readily as after it — and where in the hour the token-less probe falls.
struct BackdatedRow {
    case: &'static str,
    dimension: &'static str,
    first: Report,
    later: Vec<Report>,
    /// Seconds into the hour the token-less probe of the metered hour names.
    probe_at: i64,
}

/// The backdated-report table. Every row meters one hour and then adds further records to it under
/// fresh tokens, differing from the others along what the hour rule generalises over: where in the
/// hour each further record falls relative to the record the hour was metered with (earlier by
/// seconds, at the hour's first second, both sides of it, every one of them earlier), how many
/// join, whether they repeat the first quantity, which member spells it, whether they split it —
/// and where the probe itself falls, before or after everything the hour holds.
fn backdated_rows() -> Vec<BackdatedRow> {
    vec![
        BackdatedRow {
            case: "one report backdated inside the metered hour",
            dimension: DIMENSIONS[0],
            first: Report::whole(2_000, 10),
            later: vec![Report::whole(100, 4)],
            probe_at: 2_900,
        },
        BackdatedRow {
            case: "a report backdated to the first second of the hour, probed at that second",
            dimension: DIMENSIONS[1],
            first: Report::whole(1_800, 7),
            // The first second of the hour sorts before every other key in it.
            later: vec![Report::whole(0, 3)],
            probe_at: 0,
        },
        BackdatedRow {
            case: "reports on both sides of the record the hour was metered with",
            dimension: DIMENSIONS[2],
            first: Report::whole(1_200, 5),
            later: vec![
                Report::whole(30, 2),
                Report::whole(600, 3),
                // The last second of the hour is still in it: the bucket is [start, start+3600).
                Report::whole(3_599, 8),
            ],
            probe_at: 2_500,
        },
        BackdatedRow {
            case: "a backdated report respelling the first quantity in the decimal member",
            dimension: DIMENSIONS[0],
            first: Report::whole(2_400, 6),
            later: vec![Report {
                at: 90,
                quantity: json!({"UsageQuantityAsDecimal": "6.000"}),
                allocations: None,
            }],
            probe_at: 1_000,
        },
        BackdatedRow {
            case: "a backdated report splitting another quantity into allocations",
            dimension: DIMENSIONS[1],
            first: Report::whole(2_700, 9),
            later: vec![Report {
                at: 150,
                quantity: json!({"UsageQuantity": 4}),
                allocations: Some(json!([
                    {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
                    {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "green"}]},
                ])),
            }],
            probe_at: 3_300,
        },
        BackdatedRow {
            case: "an hour metered at its last second, every further report earlier",
            dimension: DIMENSIONS[2],
            first: Report::whole(3_599, 1),
            later: vec![Report::whole(10, 2), Report::whole(1_500, 3)],
            probe_at: 0,
        },
    ]
}

/// What the once-per-hour rule replays for an hour is the record that hour was FIRST METERED with,
/// whatever second of the hour a further record of it reports: a record is recorded as it arrives
/// and `MeterUsage` states "You can't modify values after they're recorded", so a further record —
/// which only the `ClientToken` regime can add, the hour being no de-duplication key there — joins
/// the ledger without repointing what the hour answers, backdated inside the hour as readily as
/// stamped later in it.
///
/// So after the hour has taken backdated records, a token-less report of the quantity the hour was
/// metered with still replays the FIRST record's id — it is not refused as a duplicate — and a
/// token-less report of a quantity only a backdated record carries is a duplicate of that hour
/// rather than a replay of that record.
#[tokio::test]
async fn a_backdated_report_of_a_metered_hour_does_not_repoint_what_it_replays() {
    for row in backdated_rows() {
        // A store of its own per row, so the hour is free when the row begins.
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();
        let case = row.case;

        // The hour is metered by a token-less report, the regime the rule belongs to.
        let first = token_less_report(row.dimension, hour_start, row.first.at, &row.first.quantity);
        let answer = ok_call(&router, "MeterUsage", &first).await;
        let first_id = metering_record_id(case, &answer);

        let mut later_ids: Vec<String> = Vec::new();
        for (index, report) in row.later.iter().enumerate() {
            let later_case = format!("{case} (further report {})", index + 1);
            let request = request_for(row.dimension, report, hour_start, index + 1);
            let later = ok_call(&router, "MeterUsage", &request).await;
            let later_id = metering_record_id(&later_case, &later);
            assert_ne!(
                later_id, first_id,
                "case {later_case:?}: a report under a fresh ClientToken takes a record of its \
                 own, got {later}"
            );
            assert!(
                !later_ids.contains(&later_id),
                "case {later_case:?}: every further report takes a record of its own, but it \
                 replayed {later_id} out of {later_ids:?}"
            );
            later_ids.push(later_id);
        }
        let metered = 1 + row.later.len();
        assert_eq!(
            ledger_len(&engine),
            metered,
            "case {case:?}: the hour holds every report the row sent, got {} record(s)",
            ledger_len(&engine)
        );

        // The hour still replays the record it was FIRST metered with, whichever second of the
        // hour the probe names.
        let probe = token_less_report(
            row.dimension,
            hour_start,
            row.probe_at,
            &row.first.quantity,
        );
        let replay = ok_call(&router, "MeterUsage", &probe).await;
        assert_eq!(
            metering_record_id(case, &replay),
            first_id,
            "case {case:?}: a token-less report of the metered hour replays the record it was \
             first metered with ({first_id}), got {replay}"
        );

        // And the quantity it is compared against is that record's: a quantity only a backdated
        // record of the hour carries is a duplicate, never a replay of it.
        for (index, report) in row.later.iter().enumerate() {
            if fragment_quantity(&report.quantity) == fragment_quantity(&row.first.quantity) {
                continue;
            }
            let later_case = format!("{case} (the quantity of further report {})", index + 1);
            let other = token_less_report(
                row.dimension,
                hour_start,
                3_000 + i64::try_from(index).expect("a report index fits in an i64"),
                &report.quantity,
            );
            expect_error(
                &router,
                &later_case,
                "MeterUsage",
                &other,
                400,
                "DuplicateRequestException",
            )
            .await;
        }

        assert_eq!(
            ledger_len(&engine),
            metered,
            "case {case:?}: a token-less report meters nothing further in a metered hour, got {} \
             record(s)",
            ledger_len(&engine)
        );
    }
}
