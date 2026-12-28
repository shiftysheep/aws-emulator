// SPDX-License-Identifier: CC0-1.0

//! The GRID of a `BatchGetFrameMetricData` series — how many time steps it holds, and
//! which of them carry a value — end to end over HTTP through the router this service
//! mounts in production.
//!
//! The two rules every case here asserts:
//!
//! * A series holds one time step per aggregation window that CLOSES INSIDE the requested
//!   period — a step is a whole window, and a window the period stops part-way through has
//!   not closed inside it, so the
//!   series runs from the window the period STARTS in through the LAST window closing at or
//!   before its end,
//!   consecutive steps are one resolution apart, and a period whose start sits on the aligned
//!   grid holds exactly its length over the resolution. The steps are the
//!   aggregation windows
//!   of the reported resolution aligned to UTC, each reported as the instant it begins, so a
//!   period whose bounds are not themselves window-aligned still reports on whole windows,
//!   and a period too short for one whole window to close inside it reports no step at all.
//! * A BATCH is answered entry by entry: one datum per requested frame metric, in the
//!   order the request asked about them, each echoing the metric it answers for and each
//!   carrying one value position per reported step.
//! * A step the group holds no metric data for keeps its position in
//!   `frameMetricData[].values` — the list is read index by index against `endTimes` — and
//!   carries NO value there. `AggregatedRelativeTotalTime` is the named frame's count
//!   "relative to the root frame", so a step whose profiles hold no frame of that name — a
//!   frame they never sampled, or no profile at all — has no value to report, while a step
//!   that holds the frame and recorded nothing for it in the states asked about scores
//!   zero.
//!
//! The emulator, the HTTP plumbing and the response reducers are the shared
//! [`crate::profiling_group_lifecycle`] and [`crate::frame_metric_data`] harnesses, not a
//! fork of them, and a profile is placed at a chosen instant through the one shared
//! [`crate::profile_times::place_receipts`].

use crate::frame_metric_data::{
    assert_value, datum, datum_count, end_times, frame_metric, frame_metric_data, iso, profile_of,
    series_steps, unprocessed_end_times, window_start,
};
use crate::interval_validation::create_group;
use crate::profile_times::place_receipts;
use crate::profiling_group_lifecycle::Harness;

/// 2020-06-01T00:00:00Z. A whole number of days past the epoch, so an aggregation window
/// aligned to UTC starts here for every one of the three resolutions, and long enough ago
/// that the aggregation every window owes has fallen due.
const DAY_START: i64 = 1_590_969_600;

/// One day in seconds.
const DAY: i64 = 24 * 60 * 60;

/// One hour in seconds.
const HOUR: i64 = 60 * 60;

/// Five minutes in seconds — the service's finest aggregation period, and so the finest
/// resolution a series is reported at.
const FIVE_MINUTES: i64 = 5 * 60;

/// How the period of a request is named: a request names it with 1 or 2 of `startTime`,
/// `endTime` and `period`, and the count of steps is about the period itself rather than
/// about which members named it.
#[derive(Debug, Clone, Copy)]
enum Naming {
    /// `startTime` and `endTime`.
    Bounds,
    /// `startTime` and `period`.
    StartAndLength,
    /// `endTime` and `period`.
    EndAndLength,
}

/// One row of the step-count table: the resolution asked for, where the period sits
/// relative to an aligned window of that resolution, how long it is, and how it is named.
struct GridCase {
    label: &'static str,
    /// `targetResolution` as sent, or `None` to send none — the series is then reported at
    /// the service's finest aggregation period.
    requested: Option<&'static str>,
    /// The reported resolution's length in seconds.
    step: i64,
    /// How far past an aligned window of that resolution the period starts. Always shorter
    /// than one step, so the window holding the start is the one beginning at
    /// [`DAY_START`].
    offset: i64,
    /// The period's length in seconds.
    length: i64,
    naming: Naming,
}

/// The step-count table. Rows differ along what the rule generalises over: the resolution
/// (each of the three the model's `AggregationPeriod` declares, and none asked for), how
/// far the period's bounds sit from an aligned window (on it, a little past it, nearly a
/// whole step past it), how long the period is (one step, several, the longest the
/// operation reports over, a length that is not a whole number of steps, and a length too
/// short to close one step), and which members named the period.
fn grid_cases() -> Vec<GridCase> {
    vec![
        GridCase {
            label: "five-minute steps over an aligned hour",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: HOUR,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "five-minute steps over an hour whose bounds are not window-aligned",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 100,
            length: HOUR,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "five-minute steps over an hour starting one second before a window",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: FIVE_MINUTES - 1,
            length: HOUR,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "five-minute steps over exactly one step, unaligned",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 120,
            length: FIVE_MINUTES,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "five-minute steps over the longest period, unaligned",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 61,
            length: DAY,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "hourly steps over an unaligned day",
            requested: Some("PT1H"),
            step: HOUR,
            offset: 1_234,
            length: DAY,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "daily steps over an unaligned day",
            requested: Some("P1D"),
            step: DAY,
            offset: 3_601,
            length: DAY,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "no resolution asked for steps by five minutes",
            requested: None,
            step: FIVE_MINUTES,
            offset: 7,
            length: 2 * HOUR,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "a period that is not a whole number of steps covers the whole ones",
            requested: Some("PT1H"),
            step: HOUR,
            offset: 0,
            length: 3 * HOUR + 10 * 60,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "a period shorter than one step closes no window at all",
            requested: Some("PT1H"),
            step: HOUR,
            offset: 0,
            length: 10 * 60,
            naming: Naming::Bounds,
        },
        GridCase {
            label: "a period named by its start and its length",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 42,
            length: HOUR,
            naming: Naming::StartAndLength,
        },
        GridCase {
            label: "a period named by its end and its length",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 42,
            length: HOUR,
            naming: Naming::EndAndLength,
        },
    ]
}

/// The query one row sends: the period as the row names it, and the resolution it asks
/// for. A length is spelled as the ISO 8601 duration the modelled `period` carries.
fn query_of(case: &GridCase) -> String {
    let start = DAY_START + case.offset;
    let end = start + case.length;
    let mut query = match case.naming {
        Naming::Bounds => format!("?startTime={}&endTime={}", iso(start), iso(end)),
        Naming::StartAndLength => {
            format!("?startTime={}&period=PT{}S", iso(start), case.length)
        }
        Naming::EndAndLength => format!("?endTime={}&period=PT{}S", iso(end), case.length),
    };
    if let Some(requested) = case.requested {
        query.push_str(&format!("&targetResolution={requested}"));
    }
    query
}

/// A group holding one profile, received inside the window that starts at [`DAY_START`],
/// recording four `RUNNABLE` samples under frame `A` and one under `B`.
async fn group_with_a_profile(harness: &Harness, name: &str, received_at: i64) {
    create_group(harness, name).await;
    let body = serde_json::to_vec(&profile_of(
        serde_json::json!({ "A": { "RUNNABLE": 4 }, "B": { "RUNNABLE": 1 } }),
    ))
    .expect("a serializable document");
    let posted = harness
        .post_agent_profile(name, "application/json", None, body)
        .await;
    assert_eq!(
        posted.status,
        204,
        "posting a profile to {name} must succeed, got {} {}",
        posted.status,
        String::from_utf8_lossy(&posted.body)
    );
    place_receipts(harness, name, &[received_at]);
}

#[tokio::test]
async fn a_series_holds_every_window_closing_inside_the_period() {
    let harness = Harness::new();

    for (index, case) in grid_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-grid-{index}");
        group_with_a_profile(&harness, &name, DAY_START + 30).await;

        let answer = frame_metric_data(
            &harness,
            &name,
            &query_of(&case),
            &[frame_metric("A", &["RUNNABLE"])],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        // The windows closing inside the period, from the one its start falls in — which is
        // the one beginning at `DAY_START`, every row's offset being shorter than its step —
        // through the last one closing at or before its end, each
        // reported as the instant it begins.
        let start = DAY_START + case.offset;
        let expected: Vec<i64> = series_steps(start, start + case.length, case.step);
        let reported = end_times(&answer);
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {label:?}: expected {} steps for a {}s period at {}s steps, got {}: \
             {reported:?}",
            expected.len(),
            case.length,
            case.step,
            reported.len()
        );
        assert_eq!(
            reported, expected,
            "case {label:?}: expected the aligned windows {expected:?}, got {reported:?}"
        );

        // The values are read index by index against the end times, so there is exactly
        // one position per reported step.
        let (_, values) = datum(&answer, 0);
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: expected one position per reported step, got {} for {}: \
             {values:?}",
            values.len(),
            reported.len()
        );
    }
}

/// One row of the alignment table: which step of a multi-step series the group's one
/// profile sits in, the metric asked about it, and the value that step must carry.
struct AlignmentCase {
    label: &'static str,
    step_index: usize,
    frame_name: &'static str,
    thread_states: &'static [&'static str],
    /// The value the step holding the profile must carry, or `None` when that step holds
    /// no metric data for this metric either.
    expected: Option<f64>,
}

/// The alignment table. Rows differ along which step of the series holds the profile (the
/// first, one in the middle, the last of them) and along what metric data that step has: a
/// frame the profile does not hold leaves every step without data, while a thread state it
/// never recorded is still data for the frame it does hold — the share zero.
fn alignment_cases() -> Vec<AlignmentCase> {
    vec![
        AlignmentCase {
            label: "the profile sits in the first step",
            step_index: 0,
            frame_name: "A",
            thread_states: &["RUNNABLE"],
            expected: Some(0.8),
        },
        AlignmentCase {
            label: "the profile sits in a middle step",
            step_index: 5,
            frame_name: "A",
            thread_states: &["RUNNABLE"],
            expected: Some(0.8),
        },
        AlignmentCase {
            label: "the profile sits in the last step",
            step_index: 11,
            frame_name: "A",
            thread_states: &["RUNNABLE"],
            expected: Some(0.8),
        },
        AlignmentCase {
            label: "a frame the profile does not hold leaves every step without data",
            step_index: 5,
            frame_name: "NotInTheProfile",
            thread_states: &["RUNNABLE"],
            expected: None,
        },
        AlignmentCase {
            label: "a thread state the profile never recorded scores its step zero",
            step_index: 5,
            frame_name: "A",
            thread_states: &["TERMINATED"],
            expected: Some(0.0),
        },
    ]
}

#[tokio::test]
async fn only_a_step_with_metric_data_carries_a_value() {
    let harness = Harness::new();
    // An hour at the finest resolution, starting part-way through a window: the twelve
    // five-minute windows that hour holds whole, the first of them the window `DAY_START`
    // begins.
    let start = DAY_START + 100;
    let steps = series_steps(start, start + HOUR, FIVE_MINUTES).len();

    for (index, case) in alignment_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-alignment-{index}");
        let received_at =
            DAY_START + i64::try_from(case.step_index).expect("a step index") * FIVE_MINUTES + 30;
        group_with_a_profile(&harness, &name, received_at).await;

        let requested = frame_metric(case.frame_name, case.thread_states);
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution=PT5M",
                iso(start),
                iso(start + HOUR)
            ),
            std::slice::from_ref(&requested),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        assert_eq!(
            reported.len(),
            steps,
            "case {label:?}: expected {steps} steps of the hour, got {}: {reported:?}",
            reported.len()
        );
        let (_, values) = datum(&answer, 0);
        assert_eq!(
            values.len(),
            steps,
            "case {label:?}: expected one position per step, got {}: {values:?}",
            values.len()
        );
        // The profile's own step carries the metric's value; every other step holds no
        // profile at all, so it keeps its position and carries no value.
        assert_eq!(
            reported.get(case.step_index).copied(),
            Some(DAY_START + i64::try_from(case.step_index).expect("a step index") * FIVE_MINUTES),
            "case {label:?}: the profile's step must be the window holding its receipt, \
             got {reported:?}"
        );
        for step in 0..steps {
            let expected = if step == case.step_index {
                case.expected
            } else {
                None
            };
            assert_value(&values, step, expected, label);
        }
    }
}

/// One row of the covered-window table: how a failure names it, the resolution asked for and
/// its length in seconds, where the period starts relative to the aligned window [`DAY_START`]
/// opens, and how long the period is.
struct CoveredCase {
    label: &'static str,
    resolution: &'static str,
    step: i64,
    offset: i64,
    length: i64,
}

/// The covered-window rows. Each pairs a resolution with a period placed inside its windows,
/// so the table spans where the period's start sits in its window (on the boundary, just past
/// it, one second short of the next one), the period's length against the resolution (shorter
/// than one window, exactly one window, several, the longest the
/// operation reports
/// over), and each of the three resolutions the model's `AggregationPeriod` declares.
fn covered_cases() -> Vec<CoveredCase> {
    vec![
        CoveredCase {
            label: "twenty minutes aligned to the five-minute windows",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
        },
        CoveredCase {
            label: "twenty minutes starting just past a five-minute boundary",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 90,
            length: 20 * 60,
        },
        CoveredCase {
            label: "twenty minutes starting one second short of a five-minute boundary",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: FIVE_MINUTES - 1,
            length: 20 * 60,
        },
        CoveredCase {
            label: "a period shorter than one five-minute window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 10,
            length: 30,
        },
        CoveredCase {
            label: "a window-long period straddling two five-minute windows",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 120,
            length: FIVE_MINUTES,
        },
        CoveredCase {
            label: "the longest period, aligned to the five-minute windows",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: DAY,
        },
        CoveredCase {
            label: "the longest period, one second past the boundary",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 1,
            length: DAY,
        },
        CoveredCase {
            label: "two hours aligned to the hourly windows",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            length: 2 * HOUR,
        },
        CoveredCase {
            label: "two hours starting just past an hourly boundary",
            resolution: "PT1H",
            step: HOUR,
            offset: 1_234,
            length: 2 * HOUR,
        },
        CoveredCase {
            label: "a day aligned to the daily window",
            resolution: "P1D",
            step: DAY,
            offset: 0,
            length: DAY,
        },
        CoveredCase {
            label: "a day starting just past the daily boundary",
            resolution: "P1D",
            step: DAY,
            offset: HOUR + 1,
            length: DAY,
        },
    ]
}

/// A series reports exactly the aligned windows of its resolution the
/// requested period TOUCHES: the first is the window the period's start sits in, the last is
/// the window its end sits in, each is one window past the one before it, and
/// the window after the last — which the period does not reach into at all — is no step,
/// whether or not the period's bounds are themselves aligned to the resolution.
#[tokio::test]
async fn a_series_reports_every_aligned_window_closing_inside_the_period() {
    let harness = Harness::new();

    for (index, case) in covered_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("covered-windows-{index}");
        create_group(&harness, &name).await;

        let start = DAY_START + case.offset;
        let end = start + case.length;
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution={}",
                iso(start),
                iso(end),
                case.resolution
            ),
            &[frame_metric("A", &["RUNNABLE"])],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let expected = series_steps(start, end, case.step);
        let reported = end_times(&answer);
        assert_eq!(
            reported, expected,
            "case {label:?}: expected the windows {expected:?}, got {reported:?}"
        );
        let gaps: Vec<i64> = reported.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            gaps.iter().all(|gap| *gap == case.step),
            "case {label:?}: every step must be {} seconds past the one before it, got \
             {gaps:?}",
            case.step
        );
        let (_, values) = datum(&answer, 0);
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: expected one value position per step, got {} for {}: {values:?}",
            values.len(),
            reported.len()
        );
        let first_window = window_start(start, case.step);
        assert_eq!(
            reported.first().copied(),
            Some(first_window),
            "case {label:?}: the first step must be the window the start sits in, got \
             {reported:?}"
        );
        let last = reported
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {label:?}: a series holds at least one step"));
        assert!(
            last <= end,
            "case {label:?}: every step must OPEN at or before the period's end {end}, \
             got {reported:?}"
        );
        assert!(
            last + case.step > end,
            "case {label:?}: the period reaches into the window after the last step, so it \
             is a step too, got {reported:?} for a period ending at {end}"
        );
    }
}

/// RULE, written out as literal instants rather than through the predictor above: a period of
/// twenty minutes whose bounds are aligned to the five-minute resolution reports FIVE steps,
/// each 300 seconds past the one before it — the window its start opens, the three after
/// it and the one its end opens — so the series
/// holds the period over the resolution plus one, its first instant the requested start and
/// its last the requested end.
#[tokio::test]
async fn an_aligned_twenty_minute_period_reports_four_five_minute_steps() {
    const WORK_GROUP: &str = "covered-windows-literal";
    let harness = Harness::new();
    create_group(&harness, WORK_GROUP).await;

    let start = DAY_START;
    let end = DAY_START + 20 * 60;
    let answer = frame_metric_data(
        &harness,
        WORK_GROUP,
        &format!(
            "?startTime={}&endTime={}&targetResolution=PT5M",
            iso(start),
            iso(end)
        ),
        &[frame_metric("A", &["RUNNABLE"])],
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "expected 200, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let reported = end_times(&answer);
    assert_eq!(
        reported,
        vec![
            DAY_START,
            DAY_START + 300,
            DAY_START + 600,
            DAY_START + 900,
            DAY_START + 1_200,
        ],
        "expected the four five-minute windows the twenty-minute period is made of and the one \
         opening at its end, got {reported:?}"
    );
    let gaps: Vec<i64> = reported.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(
        gaps,
        vec![300, 300, 300, 300],
        "expected five steps 300 seconds apart, got the gaps {gaps:?} over {reported:?}"
    );
    assert_eq!(
        reported.last().copied(),
        Some(end),
        "the last step must be the window opening at the period's end, got \
         {reported:?}"
    );
    assert!(
        reported.contains(&end),
        "the window opening at the period's end keeps a step of the series, got \
         {reported:?}"
    );
    let (_, values) = datum(&answer, 0);
    assert_eq!(
        values.len(),
        reported.len(),
        "expected one value position per step, got {} for {}: {values:?}",
        values.len(),
        reported.len()
    );
}

/// The group the batch cases below read, and when its one profile was received: inside the
/// window that begins at [`DAY_START`] at every resolution those cases report at, so the
/// step that window opens is the one carrying each datum's value.
const BATCH_GROUP: &str = "series-batch";
const BATCH_PROFILE_AT: i64 = DAY_START + 130;

/// The root frame's own count, per thread state, in the call graph that profile records —
/// the denominator every value of a batch is relative to.
const BATCH_ROOT_RUNNABLE: f64 = 100.0;
const BATCH_ROOT_WALL_TIME: f64 = 200.0;

/// The call graph the batch group's one profile records, in the shape an agent profile
/// records one: a frame states its own counts in `counts` keyed by thread state and the
/// frames it calls under `children`, so the root frame's `counts` is the time the whole
/// profile recorded.
///
/// `shop.Checkout.handle` calls `shop.Checkout.priceCart`, and `shop.Inventory.reserve`
/// records a count in one thread state only — so a batch can ask about a frame the profile
/// holds, a frame it holds but recorded nothing for in the states asked about, and a frame
/// it does not hold at all.
fn batch_callgraph() -> serde_json::Value {
    serde_json::json!({
        "counts": { "RUNNABLE": BATCH_ROOT_RUNNABLE, "WALL_TIME": BATCH_ROOT_WALL_TIME },
        "children": {
            "shop.Checkout.handle": {
                "counts": { "RUNNABLE": 80, "WALL_TIME": 50 },
                "children": {
                    "shop.Checkout.priceCart": { "counts": { "RUNNABLE": 10, "WALL_TIME": 30 } }
                }
            },
            "shop.Inventory.reserve": { "counts": { "RUNNABLE": 5 } }
        }
    })
}

/// One requested frame metric of a batch: the frame it names, the thread states it asks
/// about, and the value the step holding the group's one profile must carry for it —
/// `None` where that step holds no metric data for the metric at all.
struct BatchMetric {
    frame_name: &'static str,
    thread_states: &'static [&'static str],
    expected: Option<f64>,
}

/// One row of the batch table: the metrics a request asks about, in the order it asks.
struct BatchCase {
    label: &'static str,
    metrics: Vec<BatchMetric>,
}

/// The batch table. Rows differ along what the rule generalises over: how many metrics one
/// request asks about, whether they name distinct frames or one frame in several
/// thread-state sets, whether the same metric is asked about twice, the ORDER the states
/// are named in, and whether a named frame is one the profile holds, one it holds but
/// recorded nothing for in the states asked about, or one it does not hold at all.
///
/// Every expected value is the named frame's own recorded count over the ROOT frame's
/// count, both over the states the metric asks about, written out from
/// [`batch_callgraph`]'s numbers.
fn batch_cases() -> Vec<BatchCase> {
    vec![
        BatchCase {
            label: "a batch of one",
            metrics: vec![BatchMetric {
                frame_name: "shop.Checkout.handle",
                thread_states: &["RUNNABLE"],
                expected: Some(80.0 / BATCH_ROOT_RUNNABLE),
            }],
        },
        BatchCase {
            label: "a mixed batch of three over two thread states",
            metrics: vec![
                BatchMetric {
                    frame_name: "shop.Checkout.handle",
                    thread_states: &["RUNNABLE"],
                    expected: Some(80.0 / BATCH_ROOT_RUNNABLE),
                },
                BatchMetric {
                    frame_name: "shop.Inventory.reserve",
                    thread_states: &["RUNNABLE"],
                    expected: Some(5.0 / BATCH_ROOT_RUNNABLE),
                },
                BatchMetric {
                    frame_name: "shop.Checkout.priceCart",
                    thread_states: &["WALL_TIME"],
                    expected: Some(30.0 / BATCH_ROOT_WALL_TIME),
                },
            ],
        },
        BatchCase {
            label: "one frame asked about in four thread-state sets",
            metrics: vec![
                BatchMetric {
                    frame_name: "shop.Checkout.handle",
                    thread_states: &["RUNNABLE"],
                    expected: Some(80.0 / BATCH_ROOT_RUNNABLE),
                },
                BatchMetric {
                    frame_name: "shop.Checkout.handle",
                    thread_states: &["WALL_TIME"],
                    expected: Some(50.0 / BATCH_ROOT_WALL_TIME),
                },
                BatchMetric {
                    frame_name: "shop.Checkout.handle",
                    thread_states: &["RUNNABLE", "WALL_TIME"],
                    expected: Some(
                        (80.0 + 50.0) / (BATCH_ROOT_RUNNABLE + BATCH_ROOT_WALL_TIME),
                    ),
                },
                // The same two states named the other way round: the states a metric asks
                // about are the ones its counts are taken over, not an order.
                BatchMetric {
                    frame_name: "shop.Checkout.handle",
                    thread_states: &["WALL_TIME", "RUNNABLE"],
                    expected: Some(
                        (80.0 + 50.0) / (BATCH_ROOT_RUNNABLE + BATCH_ROOT_WALL_TIME),
                    ),
                },
            ],
        },
        BatchCase {
            label: "the same metric asked about twice keeps both positions",
            metrics: vec![
                BatchMetric {
                    frame_name: "shop.Checkout.priceCart",
                    thread_states: &["RUNNABLE"],
                    expected: Some(10.0 / BATCH_ROOT_RUNNABLE),
                },
                BatchMetric {
                    frame_name: "shop.Checkout.priceCart",
                    thread_states: &["RUNNABLE"],
                    expected: Some(10.0 / BATCH_ROOT_RUNNABLE),
                },
            ],
        },
        BatchCase {
            label: "a frame held with no count in the state asked about, beside one not held",
            metrics: vec![
                // The profile holds this frame, so the step has metric data for it; it
                // recorded nothing in this state, which is the share zero.
                BatchMetric {
                    frame_name: "shop.Inventory.reserve",
                    thread_states: &["WALL_TIME"],
                    expected: Some(0.0),
                },
                // No frame of this name anywhere in the profile: no metric data at all, so
                // the position is kept and carries no value.
                BatchMetric {
                    frame_name: "shop.Absent.frame",
                    thread_states: &["RUNNABLE"],
                    expected: None,
                },
                // A state no frame of the profile recorded, the root frame included.
                BatchMetric {
                    frame_name: "shop.Checkout.handle",
                    thread_states: &["BLOCKED"],
                    expected: Some(0.0),
                },
            ],
        },
    ]
}

/// One row of the batch period table: the period a request names, the resolution it asks
/// the series at, and how many steps the series must hold — written out as a literal
/// beside the predictor the other assertions use.
struct BatchPeriodCase {
    label: &'static str,
    resolution: &'static str,
    /// That resolution's length in seconds.
    step: i64,
    start: i64,
    end: i64,
    steps: usize,
}

/// The batch period table. Rows differ along the resolution, how long the period is in
/// steps, whether its bounds are themselves aligned to the resolution, and whether its
/// length is a whole number of steps.
///
/// Each row's step count is the whole windows the period TOUCHES — so an
/// aligned twenty-minute period at the five-minute resolution holds FIVE steps, the four
/// five-minute stretches its length is made of and the one its end opens, an hour whose
/// bounds sit mid-window holds the twelve windows it closes from the window its start
/// sits in plus the one its end sits in, and a period reaching part-way into a second window
/// holds both.
fn batch_period_cases() -> Vec<BatchPeriodCase> {
    vec![
        BatchPeriodCase {
            label: "an aligned twenty-minute period at five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            start: DAY_START,
            end: DAY_START + 20 * 60,
            steps: 5,
        },
        BatchPeriodCase {
            label: "an aligned hour of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            start: DAY_START,
            end: DAY_START + HOUR,
            steps: 13,
        },
        BatchPeriodCase {
            label: "an hour of five-minute steps whose bounds sit mid-window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            start: DAY_START + 100,
            end: DAY_START + 100 + HOUR,
            steps: 13,
        },
        BatchPeriodCase {
            label: "a period opening in one five-minute window and ending inside the next",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            start: DAY_START + 30,
            end: DAY_START + FIVE_MINUTES + 90,
            steps: 2,
        },
        BatchPeriodCase {
            label: "two aligned hours at hourly steps",
            resolution: "PT1H",
            step: HOUR,
            start: DAY_START,
            end: DAY_START + 2 * HOUR,
            steps: 3,
        },
    ]
}

/// Every entry of a batch is answered, in request order and index-aligned with a series
/// that holds one step per aggregation window the requested period TOUCHES — so a
/// period whose start sits on the aligned grid reports its length over the
/// resolution plus one.
#[tokio::test]
async fn every_entry_of_a_batch_is_answered_against_the_series_steps() {
    let harness = Harness::new();
    create_group(&harness, BATCH_GROUP).await;
    let body =
        serde_json::to_vec(&profile_of(batch_callgraph())).expect("a serializable document");
    let posted = harness
        .post_agent_profile(BATCH_GROUP, "application/json", None, body)
        .await;
    assert_eq!(
        posted.status,
        204,
        "posting the profile must succeed, got {} {}",
        posted.status,
        String::from_utf8_lossy(&posted.body)
    );
    place_receipts(&harness, BATCH_GROUP, &[BATCH_PROFILE_AT]);

    for period in batch_period_cases() {
        for batch in batch_cases() {
            let label = format!("{} over {}", batch.label, period.label);
            let requested: Vec<serde_json::Value> = batch
                .metrics
                .iter()
                .map(|metric| frame_metric(metric.frame_name, metric.thread_states))
                .collect();
            let answer = frame_metric_data(
                &harness,
                BATCH_GROUP,
                &format!(
                    "?startTime={}&endTime={}&targetResolution={}",
                    iso(period.start),
                    iso(period.end),
                    period.resolution
                ),
                &requested,
            )
            .await;
            assert_eq!(
                answer.status,
                200,
                "case {label:?}: expected 200, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );

            // The series: one step per window the period touches, each reported as
            // the instant it begins.
            let reported = end_times(&answer);
            let expected_steps = series_steps(period.start, period.end, period.step);
            assert_eq!(
                reported, expected_steps,
                "case {label:?}: expected the windows {expected_steps:?}, got {reported:?}"
            );
            assert_eq!(
                reported.len(),
                period.steps,
                "case {label:?}: expected {} steps, got {}: {reported:?}",
                period.steps,
                reported.len()
            );
            // The last step is the LAST window closing at or before the period's end: a
            // window the period stops part-way through has not closed inside it, and neither
            // has the window opening on an aligned end.
            assert_eq!(
                reported.last().copied(),
                Some(
                    (period.start.div_euclid(period.step) * period.step)
                        + (i64::try_from(period.steps).expect("a small step count") - 1)
                            * period.step
                ),
                "case {label:?}: the last step must be the last window closing at or before \
                 the period's end, got {reported:?}"
            );
            assert!(
                unprocessed_end_times(&answer).is_empty(),
                "case {label:?}: every window of the period has been aggregated, so no step \
                 is an unprocessed instance, got {:?}",
                unprocessed_end_times(&answer)
            );

            // The batch: one datum per requested metric, in request order, each echoing the
            // metric it answers for and index-aligned with the steps above.
            assert_eq!(
                datum_count(&answer),
                requested.len(),
                "case {label:?}: expected one datum per requested metric, got {}",
                datum_count(&answer)
            );
            let holding_window =
                BATCH_PROFILE_AT.div_euclid(period.step) * period.step;
            let holding = reported
                .iter()
                .position(|at| *at == holding_window)
                .unwrap_or_else(|| {
                    panic!(
                        "case {label:?}: the window {holding_window} holding the profile must \
                         be a step, got {reported:?}"
                    )
                });
            for (index, metric) in batch.metrics.iter().enumerate() {
                let (answered_for, values) = datum(&answer, index);
                assert_eq!(
                    answered_for, requested[index],
                    "case {label:?}: datum {index} must answer for the metric asked about at \
                     that position, expected {:?}, got {answered_for:?}",
                    requested[index]
                );
                assert_eq!(
                    values.len(),
                    reported.len(),
                    "case {label:?}: datum {index} must carry one position per step, got {} \
                     for {}: {values:?}",
                    values.len(),
                    reported.len()
                );
                assert_value(
                    &values,
                    holding,
                    metric.expected,
                    &format!("{label}: datum {index} at the step holding the profile"),
                );
                assert!(
                    values
                        .iter()
                        .enumerate()
                        .all(|(position, value)| position == holding || value.is_none()),
                    "case {label:?}: no step other than {holding} holds a profile, so no \
                     other position of datum {index} carries a value, got {values:?}"
                );
            }
        }
    }
}

/// One row of the cardinality table: the resolution asked for, its length in seconds, where
/// the period starts relative to the aligned window [`DAY_START`] opens, and how long the
/// period is.
struct CardinalityCase {
    label: &'static str,
    resolution: &'static str,
    step: i64,
    offset: i64,
    length: i64,
}

/// The cardinality rows: each resolution the model's `AggregationPeriod` declares, against
/// periods of one step, several, the longest the operation reports over, a length that is
/// not a whole number of steps and one shorter than a step — with an aligned start, and
/// one that is not aligned.
fn cardinality_cases() -> Vec<CardinalityCase> {
    vec![
        CardinalityCase {
            label: "one day of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: DAY,
        },
        CardinalityCase {
            label: "an aligned hour of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: HOUR,
        },
        CardinalityCase {
            label: "an aligned twenty minutes of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
        },
        CardinalityCase {
            label: "exactly one five-minute step",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: FIVE_MINUTES,
        },
        CardinalityCase {
            label: "one day of hourly steps",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            length: DAY,
        },
        CardinalityCase {
            label: "two aligned hours of hourly steps",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            length: 2 * HOUR,
        },
        CardinalityCase {
            label: "one daily step",
            resolution: "P1D",
            step: DAY,
            offset: 0,
            length: DAY,
        },
        CardinalityCase {
            label: "an hour of five-minute steps starting mid-window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 100,
            length: HOUR,
        },
        CardinalityCase {
            label: "a period that is not a whole number of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 17 * 60,
        },
        CardinalityCase {
            label: "a period shorter than one five-minute step",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 42,
        },
    ]
}

/// RULE: the series holds the aggregation windows of the reported resolution the requested
/// period TOUCHES — one step per window from the one the period starts in
/// through the one its END sits in — so a period whose start sits on the
/// aligned grid holds its length over the resolution PLUS ONE, and NO
/// step of any series OPENS past the instant the period ends, aligned bounds or not. The
/// values are read index
/// by index against the steps, so they carry exactly as many positions.
#[tokio::test]
async fn the_series_holds_the_period_over_the_resolution() {
    let harness = Harness::new();

    for (index, case) in cardinality_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-cardinality-{index}");
        create_group(&harness, &name).await;

        let start = DAY_START + case.offset;
        let end = start + case.length;
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution={}",
                iso(start),
                iso(end),
                case.resolution
            ),
            &[frame_metric("A", &["RUNNABLE"])],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        let first = start.div_euclid(case.step) * case.step;
        let last = end.div_euclid(case.step) * case.step;
        // The windows of the resolution the period REACHES INTO, counted from the window the
        // period starts in through the one its end sits in — one of them for a period shorter
        // than a step.
        let covered = (last - first).div_euclid(case.step) + 1;
        let expected = usize::try_from(covered).expect("a small step count");
        assert_eq!(
            reported.len(),
            expected,
            "case {label:?}: expected {expected} steps for a {}s period at {}s steps, got \
             {}: {reported:?}",
            case.length,
            case.step,
            reported.len()
        );
        if case.offset == 0 && case.length % case.step == 0 {
            // An aligned period of whole steps: its length over the resolution plus the step
            // its end bound opens.
            let documented =
                usize::try_from(case.length / case.step + 1).expect("a small count");
            assert_eq!(
                reported.len(),
                documented,
                "case {label:?}: an aligned period holds its length over the \
                 resolution plus one, expected {documented}, got {}: {reported:?}",
                reported.len()
            );
        }
        assert!(
            reported.iter().all(|at| *at <= end),
            "case {label:?}: no step may open past the period's end \
             {end}, got {reported:?}"
        );
        assert_eq!(
            reported.first().copied(),
            Some(first),
            "case {label:?}: the first step must be the window the start sits in, got \
             {reported:?}"
        );
        let gaps: Vec<i64> = reported.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            gaps.iter().all(|gap| *gap == case.step),
            "case {label:?}: every step must be {} seconds past the one before it, got \
             {gaps:?}",
            case.step
        );

        let (_, values) = datum(&answer, 0);
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: the values are read index by index against the steps, so there \
             must be one position per step, got {} for {}: {values:?}",
            values.len(),
            reported.len()
        );
    }
}

/// One row of the upper-bound table: the resolution asked for, where the period starts
/// relative to an aligned window of that resolution, and how many whole windows of it the
/// period's length holds.
struct BoundaryCase {
    label: &'static str,
    /// `targetResolution` as sent, or `None` to send none — the series is then reported at
    /// the service's finest aggregation period.
    requested: Option<&'static str>,
    /// The reported resolution's length in seconds.
    step: i64,
    /// How far past the aligned window beginning at [`DAY_START`] the period starts.
    /// Always shorter than one step, so the window holding the start is that one.
    offset: i64,
    /// How many whole windows of the resolution the period's length holds: the series holds
    /// one step per window the period TOUCHES, which is that many plus the one its end bound
    /// opens for a period
    /// whose length is a whole number of windows — the window its start sits in, every
    /// one after it the period still holds whole, and the window its end sits in — whether or
    /// not its bounds sit on the
    /// aligned grid.
    windows: i64,
}

/// The upper-bound table. Rows differ along what the rule generalises over: the resolution
/// (each of the three the model's `AggregationPeriod` declares, and none asked for),
/// whether the period's bounds are themselves aligned to that resolution — so the last step
/// opens exactly on the period's own end, or opens inside the window it ends
/// part-way through — and how many windows the period's length holds,
/// from one up to the longest period the operation reports over.
fn boundary_cases() -> Vec<BoundaryCase> {
    vec![
        BoundaryCase {
            label: "five-minute steps over an aligned hour",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            windows: 12,
        },
        BoundaryCase {
            label: "five-minute steps over an hour whose bounds are not window-aligned",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 137,
            windows: 12,
        },
        BoundaryCase {
            label: "five-minute steps over a half hour starting just short of a window",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: FIVE_MINUTES - 1,
            windows: 6,
        },
        BoundaryCase {
            label: "hourly steps over the longest period, aligned",
            requested: Some("PT1H"),
            step: HOUR,
            offset: 0,
            windows: 24,
        },
        BoundaryCase {
            label: "hourly steps over twenty-three unaligned hours",
            requested: Some("PT1H"),
            step: HOUR,
            offset: HOUR - 1,
            windows: 23,
        },
        BoundaryCase {
            label: "daily steps over an aligned day",
            requested: Some("P1D"),
            step: DAY,
            offset: 0,
            windows: 1,
        },
        BoundaryCase {
            label: "daily steps over an unaligned day",
            requested: Some("P1D"),
            step: DAY,
            offset: HOUR,
            windows: 1,
        },
        BoundaryCase {
            label: "no resolution asked for steps by five minutes",
            requested: None,
            step: FIVE_MINUTES,
            offset: 7,
            windows: 3,
        },
    ]
}

/// The frame the profile stored inside the series' LAST step records.
const INSIDE_FRAME: &str = "Inside";

/// The frame the profile stored at the first instant PAST the series' last step records.
const PAST_FRAME: &str = "Past";

/// The frame both profiles record beside the one they are named for, so the root frame of
/// each document records more than the named frame alone.
const OTHER_FRAME: &str = "Other";

/// The share `AggregatedRelativeTotalTime` reports for a frame credited four of the five
/// `RUNNABLE` samples a document records: the named frame's count over the root frame's.
const INSIDE_SHARE: f64 = 0.8;

/// A document recording four `RUNNABLE` samples under `frame` and one under
/// [`OTHER_FRAME`], so a metric asking about `frame` scores [`INSIDE_SHARE`] and one asking
/// about any other name has no metric data at all.
fn profile_recording(frame: &str) -> Vec<u8> {
    let mut callgraph = serde_json::Map::new();
    callgraph.insert(frame.to_string(), serde_json::json!({ "RUNNABLE": 4 }));
    callgraph.insert(OTHER_FRAME.to_string(), serde_json::json!({ "RUNNABLE": 1 }));
    serde_json::to_vec(&profile_of(serde_json::Value::Object(callgraph)))
        .expect("a serializable document")
}

/// A group holding two profiles: one received at `inside_at`, inside the series' last step,
/// recording [`INSIDE_FRAME`], and one received at `boundary` — the first
/// instant the series does not report on — recording [`PAST_FRAME`].
async fn group_across_the_boundary(
    harness: &Harness,
    name: &str,
    inside_at: i64,
    boundary: i64,
) {
    create_group(harness, name).await;
    for frame in [INSIDE_FRAME, PAST_FRAME] {
        let posted = harness
            .post_agent_profile(name, "application/json", None, profile_recording(frame))
            .await;
        assert_eq!(
            posted.status,
            204,
            "posting the {frame} profile to {name} must succeed, got {} {}",
            posted.status,
            String::from_utf8_lossy(&posted.body)
        );
    }
    place_receipts(harness, name, &[inside_at, boundary]);
}

/// RULE: the series holds the windows the requested period TOUCHES and stops there —
/// its last step is the aggregation window the period's end sits in,
/// and the window beginning where THAT one ends is no step, however a request names the period
/// and whatever its resolution. So nothing past the series' last window is
/// reported,
/// as a step
/// or as an unprocessed instance, and the data a group holds there is reported in no value
/// position; every requested metric's `values` carry exactly one position per reported step,
/// because the two lists are read index by index.
#[tokio::test]
async fn the_window_past_the_series_last_step_opens_no_step() {
    let harness = Harness::new();

    for (index, case) in boundary_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-boundary-{index}");
        let start = DAY_START + case.offset;
        let end = start + case.windows * case.step;
        // The steps of the series, predicted by the one shared reading of the rule, and the
        // window that begins where the last of them ends: the first instant the series must
        // not report.
        let covered = series_steps(start, end, case.step);
        let boundary = covered.last().copied().expect("a reported step") + case.step;
        // Inside the last step of the series: the step whose value proves the series reports
        // the last window the period closes.
        let inside_at = start.max(boundary - case.step) + 30;
        group_across_the_boundary(&harness, &name, inside_at, boundary).await;

        let mut query = format!("?startTime={}&endTime={}", iso(start), iso(end));
        if let Some(requested) = case.requested {
            query.push_str(&format!("&targetResolution={requested}"));
        }
        let metrics = [
            frame_metric(INSIDE_FRAME, &["RUNNABLE"]),
            frame_metric(PAST_FRAME, &["RUNNABLE"]),
        ];
        let answer = frame_metric_data(&harness, &name, &query, &metrics).await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        assert_eq!(
            reported, covered,
            "case {label:?}: expected the steps {covered:?}, got {reported:?}"
        );
        // A period reports the windows it REACHES INTO: the window its start sits in,
        // every window after it the period still holds whole, and the one its end sits in —
        // which, for a period whose length is a whole number of windows, is that many plus
        // one however its bounds sit.
        let steps = usize::try_from(case.windows).expect("a small step count") + 1;
        assert_eq!(
            reported.len(),
            steps,
            "case {label:?}: a period of {} whole windows of {} seconds holds {steps} steps, \
             got {}: {reported:?}",
            case.windows,
            case.step,
            reported.len()
        );
        assert!(
            reported.iter().all(|at| *at <= end),
            "case {label:?}: no step may open past the period's end \
             {end}, got {reported:?}"
        );
        assert!(
            !reported.contains(&boundary),
            "case {label:?}: the period reaches into no part of the window beginning at \
             {boundary}, so it is no step, got {reported:?}"
        );

        let unprocessed = unprocessed_end_times(&answer);
        let past: Vec<i64> = unprocessed
            .values()
            .flatten()
            .copied()
            .filter(|at| *at >= boundary)
            .collect();
        assert!(
            past.is_empty(),
            "case {label:?}: no instance at or past {boundary} may be reported, got {past:?} \
             in {unprocessed:?}"
        );

        assert_eq!(
            datum_count(&answer),
            metrics.len(),
            "case {label:?}: expected one datum per requested metric, got {}",
            datum_count(&answer)
        );
        for (position, metric) in metrics.iter().enumerate() {
            let (echoed, values) = datum(&answer, position);
            assert_eq!(
                &echoed, metric,
                "case {label:?}: datum {position} must answer for the metric asked about, \
                 got {echoed:?}"
            );
            assert_eq!(
                values.len(),
                reported.len(),
                "case {label:?}: metric {position} is read index by index against the steps, \
                 so it carries one position per step, got {} for {}: {values:?}",
                values.len(),
                reported.len()
            );
            for step in 0..values.len() {
                // The profile stored inside the series' last step scores that step; the
                // profile stored at the boundary past it belongs to no step of the series,
                // so the metric asking about ITS frame has no data anywhere.
                let expected = (position == 0 && step + 1 == reported.len()).then_some(INSIDE_SHARE);
                assert_value(
                    &values,
                    step,
                    expected,
                    &format!("{label} / metric {position} / step {step}"),
                );
            }
        }
    }
}

/// One row of the exclusive-end table: the resolution asked for, where the period sits
/// relative to an aligned window of that resolution, how long it is, and how the request
/// names it.
struct ExclusiveEndCase {
    label: &'static str,
    /// `targetResolution` as sent, or `None` to send none — the series is then reported at
    /// the service's finest aggregation period.
    requested: Option<&'static str>,
    /// The reported resolution's length in seconds.
    step: i64,
    /// How far past the aligned window beginning at [`DAY_START`] the period starts.
    offset: i64,
    /// The period's length in seconds.
    length: i64,
    naming: Naming,
}

/// The exclusive-end table. Rows differ along what the rule generalises over: each
/// resolution the model's `AggregationPeriod` declares and the request that names none, how
/// long the period is (one step, the four five-minute steps twenty minutes holds, several,
/// the longest the operation reports over, a length that is not a whole number of steps, and
/// a length shorter than one step), where its bounds sit relative to an
/// aligned window
/// (on it, just past it, one second short of the next one), and which two members named it.
fn exclusive_end_cases() -> Vec<ExclusiveEndCase> {
    vec![
        ExclusiveEndCase {
            label: "twenty aligned minutes at five-minute steps",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "one aligned five-minute step",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: FIVE_MINUTES,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "an aligned hour of five-minute steps",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: HOUR,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "twenty minutes starting just past a five-minute boundary",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 90,
            length: 20 * 60,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "twenty minutes starting one second short of a five-minute boundary",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: FIVE_MINUTES - 1,
            length: 20 * 60,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "a period shorter than one five-minute step",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 30,
            length: 45,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "a period that is not a whole number of five-minute steps",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: 17 * 60,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "the longest period at five-minute steps",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: DAY,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "the longest period at hourly steps, unaligned",
            requested: Some("PT1H"),
            step: HOUR,
            offset: 1_234,
            length: DAY,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "two aligned hours at hourly steps",
            requested: Some("PT1H"),
            step: HOUR,
            offset: 0,
            length: 2 * HOUR,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "an aligned day at daily steps",
            requested: Some("P1D"),
            step: DAY,
            offset: 0,
            length: DAY,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "no resolution asked for steps by five minutes",
            requested: None,
            step: FIVE_MINUTES,
            offset: 7,
            length: 2 * HOUR,
            naming: Naming::Bounds,
        },
        ExclusiveEndCase {
            label: "twenty minutes named by its start and its length",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
            naming: Naming::StartAndLength,
        },
        ExclusiveEndCase {
            label: "twenty minutes named by its end and its length",
            requested: Some("PT5M"),
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
            naming: Naming::EndAndLength,
        },
    ]
}

/// The query one exclusive-end row sends: the period as the row names it, and the
/// resolution it asks for. A length is spelled as the ISO 8601 duration the modelled
/// `period` carries.
fn exclusive_end_query(case: &ExclusiveEndCase, start: i64, end: i64) -> String {
    let mut query = match case.naming {
        Naming::Bounds => format!("?startTime={}&endTime={}", iso(start), iso(end)),
        Naming::StartAndLength => format!("?startTime={}&period=PT{}S", iso(start), case.length),
        Naming::EndAndLength => format!("?endTime={}&period=PT{}S", iso(end), case.length),
    };
    if let Some(requested) = case.requested {
        query.push_str(&format!("&targetResolution={requested}"));
    }
    query
}

/// RULE, asserted as a COUNT over the class rather than through the predictor: a series
/// holds one step per aggregation window the period TOUCHES — from the window the
/// period starts in through the window its END sits in: so its
/// length is the period over the resolution plus one for a period whose start sits on the
/// aligned grid, its last instant the window the period's end sits in, and every requested
/// metric carries exactly that many value positions.
///
/// A series one step shorter would drop the bucket the caller's own end bound names: a
/// consumer
/// zipping `endTimes` with the values positionally, or sizing its series from the period and
/// the resolution it asked for, reads a series that stops one resolution short of the window
/// it asked about — which is a missing bucket at the right edge of a
/// chart.
#[tokio::test]
async fn a_series_stops_at_the_last_window_the_period_closes() {
    let harness = Harness::new();
    let metrics = [
        frame_metric("Held", &["RUNNABLE"]),
        frame_metric("NotHeld", &["RUNNABLE"]),
    ];

    for (index, case) in exclusive_end_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-exclusive-{index}");
        create_group(&harness, &name).await;

        let start = DAY_START + case.offset;
        let end = start + case.length;
        let answer = frame_metric_data(
            &harness,
            &name,
            &exclusive_end_query(&case, start, end),
            &metrics,
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        // The count the rule fixes: the windows of the resolution the period REACHES INTO,
        // counted from the window the period starts in through the one its end sits in — one
        // of them for a period shorter than a window.
        let first = window_start(start, case.step);
        let last_window = window_start(end, case.step);
        let expected_count =
            usize::try_from((last_window - first).div_euclid(case.step) + 1)
                .expect("a small step count");
        assert_eq!(
            reported.len(),
            expected_count,
            "case {label:?}: expected {expected_count} steps for a {}s period at {}s steps, \
             got {}: {reported:?}",
            case.length,
            case.step,
            reported.len()
        );
        assert_eq!(
            reported.first().copied(),
            Some(first),
            "case {label:?}: the first step must be the window the period starts in, got \
             {reported:?}"
        );
        let last = reported
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {label:?}: a series holds at least one step"));
        assert_eq!(
            last, last_window,
            "case {label:?}: the last step must be the window the period's end sits in, got \
             {reported:?}"
        );
        assert!(
            last <= end && last + case.step > end,
            "case {label:?}: the last step must open at or before the period's end {end} \
             with the window after it opening past that end, got {last}"
        );
        let gaps: Vec<i64> = reported.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            gaps.iter().all(|gap| *gap == case.step),
            "case {label:?}: every step must be {} seconds past the one before it, got {gaps:?}",
            case.step
        );

        assert_eq!(
            datum_count(&answer),
            metrics.len(),
            "case {label:?}: expected one datum per requested metric, got {}",
            datum_count(&answer)
        );
        for position in 0..metrics.len() {
            let (_, values) = datum(&answer, position);
            assert_eq!(
                values.len(),
                reported.len(),
                "case {label:?}: datum {position} must carry one position per step, got {} for \
                 {}: {values:?}",
                values.len(),
                reported.len()
            );
        }
    }
}

/// One row of the final-step table: the resolution asked for, its length in seconds, where
/// the period starts and how long it is, and how far into the last window the period holds
/// whole the group's one profile sits.
struct FinalStepCase {
    label: &'static str,
    resolution: &'static str,
    step: i64,
    offset: i64,
    length: i64,
    /// How far past the final step's own instant the profile was received.
    into_final_step: i64,
}

/// The final-step rows. They differ along the resolution, whether the period's bounds are
/// aligned to it — so the final step closes exactly on the period's own end, or one
/// resolution before the window it ends part-way through — and where in that final window
/// the data sits.
fn final_step_cases() -> Vec<FinalStepCase> {
    vec![
        FinalStepCase {
            label: "data stamped at the end of an aligned twenty-minute period",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
            into_final_step: 0,
        },
        FinalStepCase {
            label: "data in the last five-minute window an unaligned period closes",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 17 * 60,
            into_final_step: 15,
        },
        FinalStepCase {
            label: "data stamped at the end of an aligned two-hour period",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            length: 2 * HOUR,
            into_final_step: 0,
        },
        FinalStepCase {
            label: "data in the last hourly window an unaligned period closes",
            resolution: "PT1H",
            step: HOUR,
            offset: 600,
            length: 2 * HOUR,
            into_final_step: 42,
        },
    ]
}

/// The LAST step of a series is a step like any other: it reports the data of its own
/// aggregation window — the last window closing at or before the period's end — at the last
/// position of
/// the series and of every requested metric's values. A series stopping one step short would
/// report that window's data nowhere.
#[tokio::test]
async fn the_last_step_of_a_series_reports_its_own_window() {
    let harness = Harness::new();

    for (index, case) in final_step_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-final-step-{index}");
        let start = DAY_START + case.offset;
        let end = start + case.length;
        // The window the series' LAST step opens: the last window closing at or before the
        // period's end, which for an aligned end is the window one resolution before it.
        let final_step = series_steps(start, end, case.step)
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {label:?}: this period closes a window"));
        // The group's one profile sits in that window.
        group_with_a_profile(&harness, &name, final_step + case.into_final_step).await;

        let requested = frame_metric("A", &["RUNNABLE"]);
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution={}",
                iso(start),
                iso(end),
                case.resolution
            ),
            std::slice::from_ref(&requested),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        assert_eq!(
            reported.last().copied(),
            Some(final_step),
            "case {label:?}: the series must run through the last window closing at or before \
             the period's end, got {reported:?}"
        );
        let (metric, values) = datum(&answer, 0);
        assert_eq!(
            metric, requested,
            "case {label:?}: the datum must name the metric it was asked for, got {metric:?}"
        );
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: expected one position per step, got {} for {}: {values:?}",
            values.len(),
            reported.len()
        );
        // `AggregatedRelativeTotalTime` is the named frame's count over the root frame's:
        // four of the five samples the profile this harness stores records.
        assert_value(
            &values,
            values.len() - 1,
            Some(0.8),
            &format!("{label}: the last step of the series"),
        );
        assert!(
            values[..values.len() - 1]
                .iter()
                .all(|value| value.is_none()),
            "case {label:?}: no other step holds a profile, got {values:?}"
        );
    }
}

/// One row of the aligned-count table: the resolution asked for, its length in seconds, and
/// how many whole windows of it the period holds.
struct AlignedCountCase {
    label: &'static str,
    resolution: &'static str,
    /// That resolution's length in seconds.
    step: i64,
    /// How many whole windows of the resolution the period spans.
    windows: i64,
}

/// The aligned-count rows: each resolution the model's `AggregationPeriod` declares, over
/// periods of one window, a handful, and the longest the operation reports over. Every
/// row's period is aligned to its resolution, which is the class where the end bound
/// decides the count.
///
/// `windows` counts the whole windows of the resolution the period's length is made of — the
/// 288 five-minute stretches of a day among them, and the same
/// arithmetic at the periods and resolutions nothing spells out. The series reports
/// an instant per window it reaches into, which is every window it is made of AND the one its
/// end bound opens, so its length is that count plus one.
///
/// THE MODEL'S OWN EXAMPLE illustrates the SPACING with that count:
/// `BatchGetFrameMetricDataResponse`'s
/// `endTimes` doc says "if the `period` is one day (`PT24H`), and the `resolution` is five
/// minutes (`PT5M`), then there are 288 `endTimes` in the list that are each five minutes
/// appart" (`smithy_query(query="doc", shape="BatchGetFrameMetricDataResponse",
/// member="endTimes")`), and a day over five minutes is 288 — the whole windows the period is
/// made of. The series carries one instant more than that, because both bounds the caller
/// named keep a position: the served answer for an aligned twenty-minute period at
/// `PT5M` is five
/// instants five minutes apart whose first is the requested `startTime` and whose last is
/// the requested `endTime`. The first instant being `startTime` is also
/// what rules out reading the instants as the ends of each window: that reading would open
/// the series one resolution past `startTime`.
fn aligned_count_cases() -> Vec<AlignedCountCase> {
    vec![
        AlignedCountCase {
            label: "one day of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            windows: DAY / FIVE_MINUTES,
        },
        AlignedCountCase {
            label: "one hour of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            windows: HOUR / FIVE_MINUTES,
        },
        AlignedCountCase {
            label: "twenty minutes of five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            windows: 4,
        },
        AlignedCountCase {
            label: "one five-minute step",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            windows: 1,
        },
        AlignedCountCase {
            label: "one day of hourly steps",
            resolution: "PT1H",
            step: HOUR,
            windows: DAY / HOUR,
        },
        AlignedCountCase {
            label: "six hours of hourly steps",
            resolution: "PT1H",
            step: HOUR,
            windows: 6,
        },
        AlignedCountCase {
            label: "one hourly step",
            resolution: "PT1H",
            step: HOUR,
            windows: 1,
        },
        AlignedCountCase {
            label: "one daily step",
            resolution: "P1D",
            step: DAY,
            windows: 1,
        },
    ]
}

/// RULE: the series holds one step per aggregation window the requested period reaches into,
/// so for a period whose bounds are aligned to its resolution its length is exactly
/// `(endTime - startTime) / resolution + 1`
/// — the window OPENING at the period's end keeps a step, the last one is stamped at the
/// requested end, and every step carries a value position of its own.
/// The count the `endTimes` doc illustrates is the one before that last step; see
/// [`aligned_count_cases`] for the arithmetic.
#[tokio::test]
async fn an_aligned_period_holds_its_length_over_the_resolution() {
    let harness = Harness::new();

    for (index, case) in aligned_count_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-aligned-count-{index}");
        create_group(&harness, &name).await;

        let start = DAY_START;
        let end = start + case.windows * case.step;
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution={}",
                iso(start),
                iso(end),
                case.resolution
            ),
            &[frame_metric("A", &["RUNNABLE"])],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        let expected_count =
            usize::try_from((end - start) / case.step + 1).expect("a small count");
        assert_eq!(
            reported.len(),
            expected_count,
            "case {label:?}: expected the period over the resolution plus one, \
             {expected_count} steps, got {}: {reported:?}",
            reported.len()
        );
        let expected: Vec<i64> = (0..=case.windows).map(|k| start + k * case.step).collect();
        assert_eq!(
            reported, expected,
            "case {label:?}: expected the windows {expected:?}, got {reported:?}"
        );
        assert!(
            reported.contains(&end),
            "case {label:?}: the window OPENING at the period's end {end} keeps a step of the \
             series, got {reported:?}"
        );
        assert_eq!(
            reported.last().copied(),
            Some(end),
            "case {label:?}: the last step must be the window opening at the \
             period's end, got {reported:?}"
        );
        assert!(
            unprocessed_end_times(&answer)
                .values()
                .flatten()
                .all(|at| *at <= end),
            "case {label:?}: no instance whose window opens past the period's end may be \
             reported, got {:?}",
            unprocessed_end_times(&answer)
        );
        let (_, values) = datum(&answer, 0);
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: the values are read index by index against the steps, so there \
             must be one position per step, got {} for {}: {values:?}",
            values.len(),
            reported.len()
        );
    }
}

/// One row of the boundary-instant table: the resolution asked for, how far past an aligned
/// window of it the period starts, and how long the period is.
struct BoundaryInstantCase {
    label: &'static str,
    /// `targetResolution` as sent. SOURCE: the values the model's `AggregationPeriod`
    /// declares — `PT5M`, `PT1H` and `P1D`
    /// (`smithy_query(query="shape", shape="AggregationPeriod")`).
    resolution: &'static str,
    /// That resolution's length in seconds.
    step: i64,
    /// How far past the aligned window beginning at [`DAY_START`] the period starts.
    offset: i64,
    /// The period's length in seconds.
    length: i64,
}

/// The boundary-instant rows: each resolution the model declares, over periods of one step, a
/// handful of steps and the longest the operation reports over (one day, as the `period`
/// member's own doc fixes it), with bounds on the aligned grid and bounds that sit
/// mid-window.
fn boundary_instant_cases() -> Vec<BoundaryInstantCase> {
    vec![
        BoundaryInstantCase {
            label: "twenty aligned minutes at five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: 20 * 60,
        },
        BoundaryInstantCase {
            label: "one aligned five-minute step",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: FIVE_MINUTES,
        },
        BoundaryInstantCase {
            label: "the longest period at five-minute steps",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            length: DAY,
        },
        BoundaryInstantCase {
            label: "twenty minutes whose bounds sit mid-window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 137,
            length: 20 * 60,
        },
        BoundaryInstantCase {
            label: "two aligned hours at hourly steps",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            length: 2 * HOUR,
        },
        BoundaryInstantCase {
            label: "the longest period at hourly steps",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            length: DAY,
        },
        BoundaryInstantCase {
            label: "a day whose bounds sit mid-window at hourly steps",
            resolution: "PT1H",
            step: HOUR,
            offset: 1_234,
            length: DAY,
        },
        BoundaryInstantCase {
            label: "one aligned daily step",
            resolution: "P1D",
            step: DAY,
            offset: 0,
            length: DAY,
        },
    ]
}

/// RULE: the series reports on the windows the period REACHES INTO — the window its
/// start sits in, every one after it the period still holds whole, and the window its end
/// sits in — so a
/// period whose bounds are aligned to the reported resolution holds
/// `(endTime - startTime) / resolution + 1` instants, the last of them AT the
/// instant the period ends on, which carries its own data at the series' last position.
#[tokio::test]
async fn a_series_stops_at_the_last_window_it_closes() {
    let harness = Harness::new();

    for (index, case) in boundary_instant_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-boundary-instant-{index}");
        let start = DAY_START + case.offset;
        let end = start + case.length;
        let first = window_start(start, case.step);
        // The series' last step: the window the period's END sits in. The
        // group's one profile is received at the instant that window opens, which
        // for a period aligned to the resolution is the period's own
        // end instant.
        let last = series_steps(start, end, case.step)
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {label:?}: this period touches a window"));
        group_with_a_profile(&harness, &name, last).await;

        let requested = frame_metric("A", &["RUNNABLE"]);
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution={}",
                iso(start),
                iso(end),
                case.resolution
            ),
            std::slice::from_ref(&requested),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        // One instant per window of the resolution the period reaches into, counted from the
        // window the period starts in through the one its end sits in.
        let reported = end_times(&answer);
        let expected_count =
            usize::try_from((window_start(end, case.step) - first).div_euclid(case.step) + 1)
                .expect("a small step count");
        assert_eq!(
            reported.len(),
            expected_count,
            "case {label:?}: expected {expected_count} instants for a {}s period at {}s steps, \
             got {}: {reported:?}",
            case.length,
            case.step,
            reported.len()
        );
        assert_eq!(
            reported,
            series_steps(start, end, case.step),
            "case {label:?}: expected the windows the period touches, got {reported:?}"
        );
        assert_eq!(
            reported.first().copied(),
            Some(first),
            "case {label:?}: the first instant must be the window the period starts in, got \
             {reported:?}"
        );
        assert_eq!(
            reported.last().copied(),
            Some(last),
            "case {label:?}: the last instant must be the window the period's end sits in, \
             got {reported:?}"
        );
        if case.offset == 0 {
            // Both bounds on the aligned grid: the period over the resolution plus the window
            // its end bound opens.
            let aligned_count =
                usize::try_from(case.length / case.step + 1).expect("a small step count");
            assert_eq!(
                reported.len(),
                aligned_count,
                "case {label:?}: an aligned period holds its length over the \
                 resolution plus one, expected {aligned_count}, got {}: {reported:?}",
                reported.len()
            );
            assert_eq!(
                reported.last().copied(),
                Some(end),
                "case {label:?}: an aligned period's last instant is its \
                 end instant, got {reported:?}"
            );
        }
        let gaps: Vec<i64> = reported.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            gaps.iter().all(|gap| *gap == case.step),
            "case {label:?}: consecutive instants must be {} seconds apart, got {gaps:?}",
            case.step
        );
        assert!(
            reported.iter().all(|at| *at <= end),
            "case {label:?}: no instant's window may open past the period's end {end}, got \
             {reported:?}"
        );
        assert!(
            unprocessed_end_times(&answer).is_empty(),
            "case {label:?}: every window of the period has been aggregated, so no step is an \
             unprocessed instance, got {:?}",
            unprocessed_end_times(&answer)
        );

        // The window the period's end sits in is reported, not dropped: the data
        // stored in it is the value at the last position, which is the position a client
        // reading `endTimes[len - 1]` plots.
        let (metric, values) = datum(&answer, 0);
        assert_eq!(
            metric, requested,
            "case {label:?}: the datum must answer for the metric asked about, got {metric:?}"
        );
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: the values are read index by index against the instants, so there \
             must be one position per instant, got {} for {}: {values:?}",
            values.len(),
            reported.len()
        );
        // `AggregatedRelativeTotalTime` is the named frame's count over the root frame's:
        // four of the five samples the profile this harness stores records.
        assert_value(
            &values,
            values.len() - 1,
            Some(0.8),
            &format!("{label}: the last position of the series"),
        );
        assert!(
            values[..values.len() - 1]
                .iter()
                .all(|value| value.is_none()),
            "case {label:?}: no other step holds a profile, got {values:?}"
        );
    }
}

/// One row of the whole-step table: the resolution asked for, how far past an aligned window
/// of it the period starts, and how many whole windows of it the period's length is.
struct WholeStepCase {
    label: &'static str,
    /// `targetResolution` as sent. SOURCE: the values the model's `AggregationPeriod`
    /// declares — `PT5M`, `PT1H` and `P1D`
    /// (`smithy_query(query="shape", shape="AggregationPeriod")`).
    resolution: &'static str,
    /// That resolution's length in seconds.
    step: i64,
    /// How far past the aligned window beginning at [`DAY_START`] the period starts. Always
    /// shorter than one step, so the window holding the start is that one.
    offset: i64,
    /// How many whole windows of the resolution the period's length is.
    windows: i64,
}

/// The whole-step rows: a period whose LENGTH is a whole number of resolution steps, over
/// each resolution the model declares, each length from one step up to a day, and each kind
/// of placement against the aligned grid — on
/// it, one second past it, part-way through a window and one second short of the next one.
///
/// `windows` is the length in whole steps; the series the operation answers with holds
/// those windows and the one its end bound sits in, counting from the one its start sits in.
/// The day at the
/// five-minute resolution is the period the `endTimes` doc illustrates its "288 `endTimes`"
/// with: the series the service serves over such a day holds those 288
/// windows and one more, wherever its bounds sit — see [`aligned_count_cases`] in this suite
/// for the
/// arithmetic.
fn whole_step_cases() -> Vec<WholeStepCase> {
    vec![
        WholeStepCase {
            label: "the documented day of five-minute steps, aligned",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 0,
            windows: DAY / FIVE_MINUTES,
        },
        WholeStepCase {
            label: "the documented day of five-minute steps, starting mid-window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 137,
            windows: DAY / FIVE_MINUTES,
        },
        WholeStepCase {
            label: "an hour of five-minute steps starting mid-window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 100,
            windows: HOUR / FIVE_MINUTES,
        },
        WholeStepCase {
            label: "an hour of five-minute steps starting one second past a window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 1,
            windows: HOUR / FIVE_MINUTES,
        },
        WholeStepCase {
            label: "an hour of five-minute steps starting one second short of a window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: FIVE_MINUTES - 1,
            windows: HOUR / FIVE_MINUTES,
        },
        WholeStepCase {
            label: "one five-minute step, starting mid-window",
            resolution: "PT5M",
            step: FIVE_MINUTES,
            offset: 61,
            windows: 1,
        },
        WholeStepCase {
            label: "a day of hourly steps, aligned",
            resolution: "PT1H",
            step: HOUR,
            offset: 0,
            windows: DAY / HOUR,
        },
        WholeStepCase {
            label: "six hourly steps starting mid-window",
            resolution: "PT1H",
            step: HOUR,
            offset: 1_234,
            windows: 6,
        },
        WholeStepCase {
            label: "one daily step starting mid-window",
            resolution: "P1D",
            step: DAY,
            offset: HOUR + 1,
            windows: 1,
        },
    ]
}

/// RULE, over the class the recorded answers belong to: a period whose LENGTH is a whole
/// number of resolution steps holds `(endTime - startTime) / resolution + 1` steps,
/// wherever its bounds sit relative to the aligned grid — because a step is a whole
/// aggregation window the period REACHES INTO, and a period of that length reaches into that
/// many plus the one its end instant sits in, counting from the window its start sits in. So
/// the window the period's own
/// end OPENS is a step, the window it ends part-way through is a step, and a
/// client plotting the bound it asked about is handed the point for it.
#[tokio::test]
async fn a_period_of_whole_steps_holds_its_length_over_the_resolution() {
    let harness = Harness::new();

    for (index, case) in whole_step_cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("series-whole-steps-{index}");
        create_group(&harness, &name).await;

        let start = DAY_START + case.offset;
        let length = case.windows * case.step;
        let end = start + length;
        let answer = frame_metric_data(
            &harness,
            &name,
            &format!(
                "?startTime={}&endTime={}&targetResolution={}",
                iso(start),
                iso(end),
                case.resolution
            ),
            &[frame_metric("A", &["RUNNABLE"])],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {label:?}: expected 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let reported = end_times(&answer);
        // A whole number of steps: that many windows close inside the period and one more
        // holds its end instant, wherever its bounds sit relative to the aligned grid.
        let expected_count = usize::try_from(case.windows).expect("a small step count") + 1;
        assert_eq!(
            reported.len(),
            expected_count,
            "case {label:?}: a {length}s period at {}s steps holds {expected_count} steps, got \
             {}: {reported:?}",
            case.step,
            reported.len()
        );
        let first = window_start(start, case.step);
        let expected: Vec<i64> = (0..=case.windows)
            .map(|k| first + k * case.step)
            .collect();
        assert_eq!(
            reported, expected,
            "case {label:?}: expected the windows {expected:?}, got {reported:?}"
        );
        assert!(
            reported.iter().all(|at| *at <= end),
            "case {label:?}: every step must OPEN at or before the period's end {end}, got \
             {reported:?}"
        );
        // The window the period's end sits in, and the one after it opening past that end.
        let last = first + case.windows * case.step;
        assert_eq!(
            reported.last().copied(),
            Some(last),
            "case {label:?}: the last step is the window the period's end sits in, \
             got {reported:?} for a period ending at {end}"
        );
        assert!(
            last + case.step > end,
            "case {label:?}: the period reaches into the window at {}, so it would be a step \
             too, got {reported:?} for a period ending at {end}",
            last + case.step
        );
        let (_, values) = datum(&answer, 0);
        assert_eq!(
            values.len(),
            reported.len(),
            "case {label:?}: the values are read index by index against the steps, so there \
             must be one position per step, got {} for {}: {values:?}",
            values.len(),
            reported.len()
        );
    }
}
