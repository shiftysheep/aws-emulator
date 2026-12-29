// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the EVENT HOLD half of an object version's Object Lock retention: the
//! `EventHold` and `EventHoldDuration` members a `Retention` container carries, what the two
//! readers of a version report for them, and the date the hold derives.
//!
//! Every assertion drives a real HTTP request through the router (the harness is
//! [`super::bucket_lifecycle`]'s, and the retention helpers are
//! [`super::object_retention`]'s), so what is pinned is the wire behaviour — status, payload,
//! headers, error code and message — and not any handler's internals.
//!
//! The rules under test, with their sources:
//!
//! * A retention's period is stated either as the `Mode`/`RetainUntilDate` pair or — where the
//!   container names an event hold — as the mode alone, the hold's own duration being where
//!   that period ends: "set to `ON` to enable an event hold or `OFF` to disable it" with a
//!   duration that "specifies how long the object remains protected after the event hold is
//!   released" (`ObjectLockRetention$EventHold` / `$EventHoldDuration`). So a container naming
//!   a mode and an enabled hold is served, and the date it derives follows the clock while the
//!   hold is on and is FIXED at the release instant plus that duration once a call releases
//!   it.
//! * A duration is stated in ONE unit, each with its own published range: `Days`, where "the
//!   minimum value is 1 and the maximum value is 36,500", and `Years`, where "the maximum
//!   value is 100" (`EventHoldDuration$Days` / `$Years`). A count AT the maximum is served; a
//!   count past it is the refused ARGUMENT — HTTP 400 `InvalidArgument` naming that unit's
//!   maximum — and leaves the hold the version carries exactly as it was.
//! * The members read back through `GetObjectRetention` and through the
//!   `x-amz-object-lock-event-hold*` headers of a read, and a duration is "only returned when
//!   the event hold is enabled" (`GetObjectOutput$ObjectLockEventHoldDurationDays`), in the one
//!   unit it was stated in.
//! * The same pairing holds for the write that states its own Object Lock in HEADERS
//!   (`PutObjectRequest$ObjectLockEventHold` beside `$ObjectLockMode`), which is the other
//!   place a hold is placed from.
//!
//! The rows differ along what those rules generalise over: the unit the duration is stated in,
//! the count it names (a small one, each published maximum, and counts past it), the mode the
//! period runs in, and whether the hold is placed through the document or through the headers.

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use service_com_amazonaws_s3_amazons3::state::{
    content_md5, COMPLIANCE_RETENTION_MODE, EVENT_HOLD_OFF_STATUS, EVENT_HOLD_ON_STATUS,
    GOVERNANCE_RETENTION_MODE, INVALID_ARGUMENT_CODE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, Answer};
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_encryption::head_object;
use super::object_legal_hold::lock_enabled_bucket;
use super::object_retention::{get_object_retention, now_seconds, object, put_object_retention};

/// Seconds in one day, the unit a `Days` count is in.
const ONE_DAY: i64 = 24 * 60 * 60;

/// How many days a duration of one YEAR runs for: the API publishes no calendar for the unit,
/// so a year is this many days wherever it falls — the same count the service derives a
/// default retention period's date through.
const DAYS_PER_YEAR: i64 = 365;

/// The largest count a duration stated in DAYS may name: "the minimum value is 1 and the
/// maximum value is 36,500" (`EventHoldDuration$Days`).
const MAX_DAYS: i64 = 36_500;

/// The largest count a duration stated in YEARS may name: "the minimum value is 1 and the
/// maximum value is 100" (`EventHoldDuration$Years`).
const MAX_YEARS: i64 = 100;

/// The bytes a write that states its own Object Lock stores, with the integrity header such a
/// write needs beside it: "the `Content-MD5` or `x-amz-sdk-checksum-algorithm` header is
/// required for any request to upload an object with a retention period configured using Amazon
/// S3 Object Lock" (`PutObjectRequest$ContentMD5`).
const PAYLOAD: &[u8] = b"event-hold-payload";

/// That header, computed from [`PAYLOAD`] rather than written out, so the two cannot drift.
fn payload_integrity_header() -> (&'static str, &'static str) {
    static DIGEST: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    (
        "content-md5",
        DIGEST.get_or_init(|| content_md5(PAYLOAD)).as_str(),
    )
}

/// The unit a duration is stated in: the two members `EventHoldDuration` publishes
/// (`smithy_query(query="shape",shape="EventHoldDuration")` reports `Days` and `Years`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    /// `Days`.
    Days,
    /// `Years`.
    Years,
}

impl Unit {
    /// The element a count of this unit is carried in inside an `EventHoldDuration` container.
    fn element(self) -> &'static str {
        match self {
            Self::Days => "Days",
            Self::Years => "Years",
        }
    }

    /// How many SECONDS `count` of this unit runs for — the span the derived
    /// `RetainUntilDate` lies at the end of.
    fn seconds(self, count: i64) -> i64 {
        match self {
            Self::Days => count * ONE_DAY,
            Self::Years => count * DAYS_PER_YEAR * ONE_DAY,
        }
    }

    /// The `Days` and `Years` a read must report for an ENABLED hold of `count` of this unit:
    /// exactly one of the pair, because that is the unit the call named.
    fn reported(self, count: i64) -> (Option<String>, Option<String>) {
        match self {
            Self::Days => (Some(count.to_string()), None),
            Self::Years => (None, Some(count.to_string())),
        }
    }
}

/// The `Retention` container a case puts: the members it names and nothing else.
fn retention_payload(
    mode: Option<&str>,
    event_hold: Option<&str>,
    duration: Option<(Unit, i64)>,
) -> String {
    let mut body = String::from("<Retention xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">");
    if let Some(mode) = mode {
        body.push_str(&format!("<Mode>{mode}</Mode>"));
    }
    if let Some(status) = event_hold {
        body.push_str(&format!("<EventHold>{status}</EventHold>"));
    }
    if let Some((unit, count)) = duration {
        body.push_str(&format!(
            "<EventHoldDuration><{0}>{count}</{0}></EventHoldDuration>",
            unit.element()
        ));
    }
    body.push_str("</Retention>");
    body
}

/// The epoch seconds a reported `RetainUntilDate` names, read back through the same
/// `date-time` format it is carried in — so a row compares INSTANTS rather than two renderings
/// of one.
fn epoch_seconds(rendered: &str) -> i64 {
    DateTime::from_str(rendered, Format::DateTime)
        .unwrap_or_else(|error| {
            panic!(
                "the reported RetainUntilDate {rendered:?} must be an ISO8601 date-time, got \
                 {error}"
            )
        })
        .secs()
}

/// The `RetainUntilDate` an answer reports, in epoch seconds, failing the case when it carries
/// none.
fn reported_retain_until(case: &str, answer: &Answer) -> i64 {
    let rendered = answer.element("RetainUntilDate").unwrap_or_else(|| {
        panic!(
            "case {case:?}: the answer must report a RetainUntilDate, got body {:?}",
            text(answer)
        )
    });
    epoch_seconds(&rendered)
}

/// Assert that `reported` is the end of a `span`-second period measured from an instant inside
/// the window the call was made in — `before` and `after` being the clock either side of it.
///
/// The window is whatever the host took to answer, so a slower machine only widens it: what is
/// pinned is that the date is a span counted from the call, never how fast the call was.
fn assert_span_from_the_call(case: &str, reported: i64, before: i64, after: i64, span: i64) {
    assert!(
        reported >= before + span && reported <= after + span,
        "case {case:?}: the reported date must be {span} seconds past the instant of the call, \
         so inside [{}, {}], got {reported}",
        before + span,
        after + span
    );
}

/// A bucket that locks objects, with one version written into it for the case to act on.
async fn held_version(router: &MultiServiceRouter, bucket: &str, key: &str) {
    lock_enabled_bucket(router, bucket).await;
    object(router, bucket, key).await;
}

/// Place `payload` on `bucket`/`key`, failing the case unless the service accepted it.
async fn given_retention(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    payload: &str,
) -> Answer {
    let placed = put_object_retention(router, bucket, key, "", &[], payload).await;
    assert_eq!(
        placed.status, 200,
        "case {case:?}: the retention {payload:?} must be served, got {} with body {:?}",
        placed.status,
        text(&placed)
    );
    placed
}

/// One row of the placement table: the case, the key it acts on, the mode the period runs in,
/// and the duration the hold runs for.
struct Row {
    case: &'static str,
    key: &'static str,
    mode: &'static str,
    unit: Unit,
    count: i64,
}

/// Every hold whose placement must be served and read back.
///
/// The rows differ along what the rule generalises over: the unit the duration is stated in
/// (both the model publishes), the count it names — a small one and each unit's own published
/// maximum, which is the last count that is still inside the range — and the mode the period
/// around the hold runs in (both `ObjectLockRetentionMode` values).
fn placement_rows() -> Vec<Row> {
    vec![
        Row {
            case: "governance, a hold of two days",
            key: "contract-days.txt",
            mode: GOVERNANCE_RETENTION_MODE,
            unit: Unit::Days,
            count: 2,
        },
        Row {
            case: "governance, a hold of one year",
            key: "contract-years.txt",
            mode: GOVERNANCE_RETENTION_MODE,
            unit: Unit::Years,
            count: 1,
        },
        Row {
            case: "compliance, a hold of thirty days",
            key: "sealed/thirty-days.bin",
            mode: COMPLIANCE_RETENTION_MODE,
            unit: Unit::Days,
            count: 30,
        },
        Row {
            case: "governance, a hold at the published maximum in days",
            key: "max-days.bin",
            mode: GOVERNANCE_RETENTION_MODE,
            unit: Unit::Days,
            count: MAX_DAYS,
        },
        Row {
            case: "compliance, a hold at the published maximum in years",
            key: "max-years.bin",
            mode: COMPLIANCE_RETENTION_MODE,
            unit: Unit::Years,
            count: MAX_YEARS,
        },
    ]
}

#[tokio::test]
async fn an_event_hold_stated_with_a_mode_is_placed_and_read_back_by_both_readers() {
    let router = router();
    let bucket = "event-hold-placement";
    lock_enabled_bucket(&router, bucket).await;

    // The table must span both units a duration can be stated in, so it cannot quietly stop
    // covering one the model publishes.
    let units: Vec<Unit> = placement_rows().iter().map(|row| row.unit).collect();
    assert!(
        units.contains(&Unit::Days) && units.contains(&Unit::Years),
        "the table must cover both units an EventHoldDuration can be stated in, got {units:?}"
    );

    for row in placement_rows() {
        let Row {
            case,
            key,
            mode,
            unit,
            count,
        } = row;
        object(&router, bucket, key).await;

        // A container naming a mode and an enabled hold states its whole period: the hold's
        // duration is where that period ends, so no `RetainUntilDate` is owed.
        given_retention(
            case,
            &router,
            bucket,
            key,
            &retention_payload(Some(mode), Some(EVENT_HOLD_ON_STATUS), Some((unit, count))),
        )
        .await;

        let (expected_days, expected_years) = unit.reported(count);
        let span = unit.seconds(count);

        let before = now_seconds();
        let read = get_object_retention(&router, bucket, key, "", &[]).await;
        let after = now_seconds();
        assert_eq!(
            read.status, 200,
            "case {case:?}: the retention must be reported, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            (
                read.element("Mode"),
                read.element("EventHold"),
                read.element("Days"),
                read.element("Years"),
            ),
            (
                Some(mode.to_string()),
                Some(EVENT_HOLD_ON_STATUS.to_string()),
                expected_days.clone(),
                expected_years.clone(),
            ),
            "case {case:?}: the subresource must report the mode, the hold and its duration in \
             the unit it was stated in, got body {:?}",
            text(&read)
        );
        // The date the hold derives: the end of its duration counted from the read, because a
        // hold that has not been released keeps protecting the version.
        assert_span_from_the_call(case, reported_retain_until(case, &read), before, after, span);

        // The headers of a read report the same hold.
        let before = now_seconds();
        let head = head_object(&router, bucket, key).await;
        let after = now_seconds();
        assert_eq!(
            (
                head.header("x-amz-object-lock-mode"),
                head.header("x-amz-object-lock-event-hold"),
                head.header("x-amz-object-lock-event-hold-duration-days"),
                head.header("x-amz-object-lock-event-hold-duration-years"),
            ),
            (
                Some(mode.to_string()),
                Some(EVENT_HOLD_ON_STATUS.to_string()),
                expected_days,
                expected_years,
            ),
            "case {case:?}: the read's headers must report the same hold the subresource does, \
             got {:?}",
            head.header("x-amz-object-lock-event-hold")
        );
        let rendered = head
            .header("x-amz-object-lock-retain-until-date")
            .unwrap_or_else(|| {
                panic!("case {case:?}: a held version's read must report its retain-until date")
            });
        assert_span_from_the_call(case, epoch_seconds(&rendered), before, after, span);
    }
}

#[tokio::test]
async fn releasing_an_event_hold_fixes_the_date_at_the_release_plus_its_duration() {
    let router = router();

    // Both units and both modes, so the release is pinned over the whole published catalog
    // rather than on one spelling of it.
    let rows = [
        (
            "a hold of two days released",
            "event-hold-release-days",
            GOVERNANCE_RETENTION_MODE,
            Unit::Days,
            2,
        ),
        (
            "a hold of one year released",
            "event-hold-release-years",
            COMPLIANCE_RETENTION_MODE,
            Unit::Years,
            1,
        ),
    ];

    for (case, bucket, mode, unit, count) in rows {
        let key = "contract.txt";
        held_version(&router, bucket, key).await;
        given_retention(
            case,
            &router,
            bucket,
            key,
            &retention_payload(Some(mode), Some(EVENT_HOLD_ON_STATUS), Some((unit, count))),
        )
        .await;

        // "Set to OFF to disable it": the hold is released, and what the version stays
        // protected for is the duration counted from THAT instant.
        let span = unit.seconds(count);
        let before = now_seconds();
        given_retention(
            case,
            &router,
            bucket,
            key,
            &retention_payload(Some(mode), Some(EVENT_HOLD_OFF_STATUS), None),
        )
        .await;
        let after = now_seconds();

        let read = get_object_retention(&router, bucket, key, "", &[]).await;
        assert_eq!(
            (
                read.element("Mode"),
                read.element("EventHold"),
                read.element("Days"),
                read.element("Years"),
            ),
            (
                Some(mode.to_string()),
                Some(EVENT_HOLD_OFF_STATUS.to_string()),
                None,
                None,
            ),
            "case {case:?}: a released hold must report OFF and no duration at all, got body \
             {:?}",
            text(&read)
        );
        let fixed = reported_retain_until(case, &read);
        assert_span_from_the_call(case, fixed, before, after, span);

        // FIXED: the date no longer follows the clock, so every later read of the version —
        // through either reader — reports that same instant.
        let again = get_object_retention(&router, bucket, key, "", &[]).await;
        assert_eq!(
            reported_retain_until(case, &again),
            fixed,
            "case {case:?}: the released hold's date must stand still, got body {:?}",
            text(&again)
        );
        let head = head_object(&router, bucket, key).await;
        let rendered = head
            .header("x-amz-object-lock-retain-until-date")
            .unwrap_or_else(|| panic!("case {case:?}: the read must report a retain-until date"));
        assert_eq!(
            epoch_seconds(&rendered),
            fixed,
            "case {case:?}: both readers must report one date for the version"
        );
        assert_eq!(
            (
                head.header("x-amz-object-lock-event-hold"),
                head.header("x-amz-object-lock-event-hold-duration-days"),
                head.header("x-amz-object-lock-event-hold-duration-years"),
            ),
            (Some(EVENT_HOLD_OFF_STATUS.to_string()), None, None),
            "case {case:?}: a released hold reports no duration, got body {:?}",
            text(&head)
        );
    }
}

/// One row of the refusal table: the case, the unit and count the container names, and the
/// sentence that unit's own maximum is reported in.
type RefusalRow = (&'static str, Unit, i64, &'static str);

/// Every duration past the maximum its unit publishes, with the sentence S3 refuses it in —
/// fixed text apart from the maximum, which is the one the unit the request named publishes
/// (`EventHoldDuration$Days`: "the maximum value is 36,500"; `$Years`: "the maximum value is
/// 100").
///
/// The rows differ along the unit and how far past the bound the count is: one unit past each
/// maximum, and far past it.
fn refusal_rows() -> Vec<RefusalRow> {
    vec![
        (
            "one day past the maximum in days",
            Unit::Days,
            MAX_DAYS + 1,
            "Event hold duration must be at most 36500 days.",
        ),
        (
            "far past the maximum in days",
            Unit::Days,
            500_000,
            "Event hold duration must be at most 36500 days.",
        ),
        (
            "one year past the maximum in years",
            Unit::Years,
            MAX_YEARS + 1,
            "Event hold duration must be at most 100 years.",
        ),
        (
            "far past the maximum in years",
            Unit::Years,
            4_000,
            "Event hold duration must be at most 100 years.",
        ),
    ]
}

#[tokio::test]
async fn an_event_hold_duration_past_its_maximum_is_refused_and_leaves_the_hold_alone() {
    let router = router();
    let bucket = "event-hold-maximum";
    let key = "contract.txt";
    held_version(&router, bucket, key).await;

    // A hold IS in force before each refusal, so what a refused call leaves behind can be read:
    // it writes nothing, so this hold is still the one the version carries.
    let in_force = (Unit::Days, 2);
    given_retention(
        "the hold in force",
        &router,
        bucket,
        key,
        &retention_payload(
            Some(GOVERNANCE_RETENTION_MODE),
            Some(EVENT_HOLD_ON_STATUS),
            Some(in_force),
        ),
    )
    .await;

    for (case, unit, count, message) in refusal_rows() {
        let refused = put_object_retention(
            &router,
            bucket,
            key,
            "",
            &[],
            &retention_payload(
                Some(GOVERNANCE_RETENTION_MODE),
                Some(EVENT_HOLD_ON_STATUS),
                Some((unit, count)),
            ),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_ARGUMENT_CODE,
            "case {case:?}: a count the member cannot carry is the refused argument, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {case:?}: expected the sentence naming that unit's maximum, got {:?}",
            refused.error_message()
        );

        // Nothing was written: the hold the version carried before the refusal is still the
        // one it carries.
        let (expected_days, expected_years) = in_force.0.reported(in_force.1);
        let read = get_object_retention(&router, bucket, key, "", &[]).await;
        assert_eq!(
            (
                read.element("EventHold"),
                read.element("Days"),
                read.element("Years"),
            ),
            (
                Some(EVENT_HOLD_ON_STATUS.to_string()),
                expected_days,
                expected_years
            ),
            "case {case:?}: a refused duration must leave the stored one untouched, got body \
             {:?}",
            text(&read)
        );
    }
}

#[tokio::test]
async fn a_write_that_names_an_event_hold_and_a_mode_needs_no_retain_until_date() {
    let router = router();
    let bucket = "event-hold-on-write";
    lock_enabled_bucket(&router, bucket).await;

    // The same pairing the `Retention` document states, in the headers the write states its own
    // Object Lock in — both units, so the rule is pinned over the whole published catalog.
    let rows = [
        (
            "a write holding its object for three days",
            "written-days.bin",
            GOVERNANCE_RETENTION_MODE,
            Unit::Days,
            3,
        ),
        (
            "a write holding its object for two years",
            "written-years.bin",
            COMPLIANCE_RETENTION_MODE,
            Unit::Years,
            2,
        ),
    ];

    for (case, key, mode, unit, count) in rows {
        let (days_header, years_header) = match unit {
            Unit::Days => (Some(count.to_string()), None),
            Unit::Years => (None, Some(count.to_string())),
        };
        let mut headers = vec![
            payload_integrity_header(),
            ("x-amz-object-lock-mode", mode),
            ("x-amz-object-lock-event-hold", EVENT_HOLD_ON_STATUS),
        ];
        let count_text = count.to_string();
        headers.push(match unit {
            Unit::Days => (
                "x-amz-object-lock-event-hold-duration-days",
                count_text.as_str(),
            ),
            Unit::Years => (
                "x-amz-object-lock-event-hold-duration-years",
                count_text.as_str(),
            ),
        });

        let written = put_object(&router, bucket, key, PAYLOAD, &headers).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: a write naming a mode and an enabled hold states its whole period, \
             got {} with body {:?}",
            written.status,
            text(&written)
        );

        // An ENABLED hold keeps protecting the version, so the date it derives is measured from
        // the instant it is LOOKED AT: the window to compare against is the one this READ was
        // made in, not the one the write was made in.
        let before = now_seconds();
        let head = head_object(&router, bucket, key).await;
        let after = now_seconds();
        assert_eq!(
            (
                head.header("x-amz-object-lock-mode"),
                head.header("x-amz-object-lock-event-hold"),
                head.header("x-amz-object-lock-event-hold-duration-days"),
                head.header("x-amz-object-lock-event-hold-duration-years"),
            ),
            (
                Some(mode.to_string()),
                Some(EVENT_HOLD_ON_STATUS.to_string()),
                days_header,
                years_header,
            ),
            "case {case:?}: the version must carry the hold the write named, got body {:?}",
            text(&head)
        );
        // The period the write placed ends where its hold does, counted from this read.
        let rendered = head
            .header("x-amz-object-lock-retain-until-date")
            .unwrap_or_else(|| {
                panic!("case {case:?}: the held version must report a retain-until date")
            });
        assert_span_from_the_call(
            case,
            epoch_seconds(&rendered),
            before,
            after,
            unit.seconds(count),
        );
    }

    // And the same bound on the duration: a count past the maximum its unit publishes is the
    // refused argument here too, so the write stores nothing.
    let refused = put_object(
        &router,
        bucket,
        "past-the-maximum.bin",
        PAYLOAD,
        &[
            payload_integrity_header(),
            ("x-amz-object-lock-mode", GOVERNANCE_RETENTION_MODE),
            ("x-amz-object-lock-event-hold", EVENT_HOLD_ON_STATUS),
            ("x-amz-object-lock-event-hold-duration-days", "36501"),
        ],
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, INVALID_ARGUMENT_CODE.to_string()),
        "a write whose hold runs past the published maximum is the refused argument, got body \
         {:?}",
        text(&refused)
    );
    assert_eq!(
        refused.error_message(),
        "Event hold duration must be at most 36500 days.",
        "the refusal must name that unit's own maximum, got {:?}",
        refused.error_message()
    );
    let missing = head_object(&router, bucket, "past-the-maximum.bin").await;
    assert_eq!(
        missing.status, 404,
        "the refused write must store nothing, got {} ",
        missing.status
    );
}
