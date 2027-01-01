// SPDX-License-Identifier: CC0-1.0

//! The rules a `Driver.RestCycles` work-rest schedule is held to on OptimizeWaypoints.
//!
//! The model declares each of the four phases as a `DurationSeconds` over the whole
//! unsigned 32-bit span (`smithy_query(query="shape",
//! shape="WaypointOptimizationRestCycleDurations")`), so nothing in that range is refused at
//! the service boundary and the schedule's own rules are the operation's to apply:
//!
//! * every phase is held to the floor the service states for THAT phase and to the ceiling it
//!   states for every phase ([`LONG_CYCLE_FLOOR_S`], [`SHORT_REST_FLOOR_S`],
//!   [`MAX_PHASE_S`]); and
//! * a short phase must be strictly shorter than the long phase it repeats inside, since
//!   "a rest needs to be taken after the short work duration. The short cycle can be
//!   repeated until you hit the long work duration" — a short cycle as long as the long one
//!   could never repeat.
//!
//! Each rule is reported under the phase whose OWN rule failed, every broken rule in one
//! refusal, and a schedule that breaks none falls through to the answer. A comparison
//! against a long phase that is itself outside its bounds says nothing, so such a schedule is
//! answered for that phase's own broken rule.
//!
//! The tables span what the rules generalise over rather than one request: the phase (all
//! four), the cycle (both), the bound (each floor and the ceiling), the value's place
//! relative to it (inside, ON it, one past it, far past it), and the number of rules one
//! phase breaks (one, two).

use serde_json::{json, Value};

use crate::routing::{post, routes_service, OPTIMIZE};

/// Two positions on this service's network, near enough one another to be routed.
const FROM: [f64; 2] = [-123.1, 49.28];
const TO: [f64; 2] = [-123.12, 49.26];

/// The floor each phase of the LONG cycle carries, in seconds.
const LONG_CYCLE_FLOOR_S: i64 = 600;

/// The floor the SHORT cycle's rest carries, in seconds — under the long cycle's, because the
/// short cycle repeats inside the long one.
const SHORT_REST_FLOOR_S: i64 = 300;

/// The ceiling every phase carries, in seconds.
const MAX_PHASE_S: i64 = 2_147_483_647;

/// The upper bound of the modelled `DurationSeconds` range, which is wider than the ceiling
/// above — a value between the two is inside the model and outside the service's own rule.
const MAX_MODELLED_DURATION_S: i64 = 4_294_967_295;

/// A schedule every rule admits, for a row to vary one phase of: `(rest, work)` per cycle.
const LEGAL_LONG: (i64, i64) = (39_600, 36_000);
const LEGAL_SHORT: (i64, i64) = (900, 1_800);

/// One cycle's two phases as a row states them: `(RestDuration, WorkDuration)` in seconds.
type Cycle = (i64, i64);

/// One broken rule, as a refusal's `fieldList` carries it: the member named and the sentence.
type BrokenRule = (String, String);

/// One refused row: the case, the long cycle, the short cycle and the rules the schedule
/// breaks, in the order the refusal names them.
type RefusedRow = (&'static str, Cycle, Cycle, Vec<BrokenRule>);

/// One served row: the case and the two cycles of a schedule every rule admits.
type ServedRow = (&'static str, Cycle, Cycle);

/// An optimization over two stops whose driver states the given schedule.
fn optimize_with_cycles(long: Cycle, short: Cycle) -> Value {
    json!({
        "Origin": FROM,
        "Destination": TO,
        "Driver": {
            "RestCycles": {
                "LongCycle": { "RestDuration": long.0, "WorkDuration": long.1 },
                "ShortCycle": { "RestDuration": short.0, "WorkDuration": short.1 },
            }
        },
    })
}

/// `'<member>' must be greater than or equal to <floor>.`
fn at_least(member: &str, floor: i64) -> BrokenRule {
    (
        member.to_string(),
        format!("'{member}' must be greater than or equal to {floor}."),
    )
}

/// `'<member>' must be less than or equal to <maximum>.`
fn at_most(member: &str) -> BrokenRule {
    (
        member.to_string(),
        format!("'{member}' must be less than or equal to {MAX_PHASE_S}."),
    )
}

/// `'<short phase>' must be less than '<long phase>'.` — the comparison between the two
/// cycles, reported against the short phase.
fn shorter_than_long(phase: &str) -> BrokenRule {
    let member = format!("Driver.RestCycles.ShortCycle.{phase}");
    (
        member.clone(),
        format!("'{member}' must be less than 'Driver.RestCycles.LongCycle.{phase}'."),
    )
}

/// The full member path of one phase of one cycle.
fn phase(cycle: &str, phase: &str) -> String {
    format!("Driver.RestCycles.{cycle}.{phase}")
}

/// Assert that `body` is refused with the modelled `ValidationException` naming exactly
/// `broken`, in order, with the refusal's own `message` the first of those sentences.
async fn assert_refused(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    body: Value,
    broken: &[BrokenRule],
) {
    let (status, answer, _) = post(router, OPTIMIZE, &body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a 400 refusal, got {status} with {answer:?}"
    );
    assert_eq!(
        answer["__type"].as_str(),
        Some("ValidationException"),
        "case {case:?}: a refused request is the modelled ValidationException, got {answer:?}"
    );
    assert_eq!(
        answer["reason"].as_str(),
        Some("FieldValidationFailed"),
        "case {case:?}: a broken field rule is reported as FieldValidationFailed, got {answer:?}"
    );
    let fields = answer["fieldList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: fieldList is required, got {answer:?}"));
    let reported: Vec<BrokenRule> = fields
        .iter()
        .map(|field| {
            (
                field["name"].as_str().unwrap_or_default().to_string(),
                field["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        reported,
        broken.to_vec(),
        "case {case:?}: expected one entry per broken rule, got {fields:?}"
    );
    assert_eq!(
        answer["message"].as_str(),
        Some(broken[0].1.as_str()),
        "case {case:?}: the message is the first broken rule's sentence, got {:?}",
        answer["message"]
    );
}

/// A phase outside the bounds the service accepts for it is refused under its own member
/// path and against the bound it broke; a phase ON either bound is inside it.
#[tokio::test]
async fn a_phase_outside_its_bounds_is_refused_under_its_own_member() {
    let router = routes_service();
    let cases: Vec<RefusedRow> = vec![
        (
            "a long rest one second below its floor",
            (LONG_CYCLE_FLOOR_S - 1, LEGAL_LONG.1),
            LEGAL_SHORT,
            vec![at_least(
                &phase("LongCycle", "RestDuration"),
                LONG_CYCLE_FLOOR_S,
            )],
        ),
        (
            "a long work phase left at the default of zero",
            (LEGAL_LONG.0, 0),
            LEGAL_SHORT,
            vec![at_least(
                &phase("LongCycle", "WorkDuration"),
                LONG_CYCLE_FLOOR_S,
            )],
        ),
        (
            "a short rest one second below its own floor",
            LEGAL_LONG,
            (SHORT_REST_FLOOR_S - 1, LEGAL_SHORT.1),
            vec![at_least(
                &phase("ShortCycle", "RestDuration"),
                SHORT_REST_FLOOR_S,
            )],
        ),
        (
            "a short rest left at the default of zero",
            LEGAL_LONG,
            (0, LEGAL_SHORT.1),
            vec![at_least(
                &phase("ShortCycle", "RestDuration"),
                SHORT_REST_FLOOR_S,
            )],
        ),
        (
            "a long rest one second past the ceiling",
            (MAX_PHASE_S + 1, LEGAL_LONG.1),
            LEGAL_SHORT,
            vec![at_most(&phase("LongCycle", "RestDuration"))],
        ),
        (
            "a long work phase at the modelled maximum, past the ceiling",
            (LEGAL_LONG.0, MAX_MODELLED_DURATION_S),
            LEGAL_SHORT,
            vec![at_most(&phase("LongCycle", "WorkDuration"))],
        ),
        (
            "a short rest past the ceiling, and so not below the long rest",
            LEGAL_LONG,
            (MAX_PHASE_S + 1, LEGAL_SHORT.1),
            vec![
                at_most(&phase("ShortCycle", "RestDuration")),
                shorter_than_long("RestDuration"),
            ],
        ),
        (
            "a short work phase past the ceiling, and so not below the long work phase",
            LEGAL_LONG,
            (LEGAL_SHORT.0, MAX_PHASE_S + 1),
            vec![
                at_most(&phase("ShortCycle", "WorkDuration")),
                shorter_than_long("WorkDuration"),
            ],
        ),
        (
            "every phase of both cycles below the floor it carries",
            (0, 0),
            (0, 0),
            vec![
                at_least(&phase("LongCycle", "RestDuration"), LONG_CYCLE_FLOOR_S),
                at_least(&phase("LongCycle", "WorkDuration"), LONG_CYCLE_FLOOR_S),
                at_least(&phase("ShortCycle", "RestDuration"), SHORT_REST_FLOOR_S),
            ],
        ),
        (
            "a short rest above a long rest that is itself below its floor",
            (LONG_CYCLE_FLOOR_S - 1, LEGAL_LONG.1),
            LEGAL_SHORT,
            vec![at_least(
                &phase("LongCycle", "RestDuration"),
                LONG_CYCLE_FLOOR_S,
            )],
        ),
    ];

    for (case, long, short, broken) in cases {
        assert_refused(&router, case, optimize_with_cycles(long, short), &broken).await;
    }
}

/// A short phase must be STRICTLY shorter than the long phase it repeats inside, and the
/// comparison is reported against the short phase alone — the member whose rule failed —
/// whether or not the long phase is the one with the unusual value.
#[tokio::test]
async fn a_short_phase_must_be_strictly_shorter_than_its_long_phase() {
    let router = routes_service();
    let cases: Vec<RefusedRow> = vec![
        (
            "a short rest equal to the long rest",
            LEGAL_LONG,
            (LEGAL_LONG.0, LEGAL_SHORT.1),
            vec![shorter_than_long("RestDuration")],
        ),
        (
            "a short rest one second past the long rest",
            LEGAL_LONG,
            (LEGAL_LONG.0 + 1, LEGAL_SHORT.1),
            vec![shorter_than_long("RestDuration")],
        ),
        (
            "a short work phase equal to the long work phase",
            LEGAL_LONG,
            (LEGAL_SHORT.0, LEGAL_LONG.1),
            vec![shorter_than_long("WorkDuration")],
        ),
        (
            "a short work phase past the long work phase, both inside their bounds",
            (LEGAL_LONG.0, LONG_CYCLE_FLOOR_S),
            (LEGAL_SHORT.0, LONG_CYCLE_FLOOR_S + 1),
            vec![shorter_than_long("WorkDuration")],
        ),
        (
            "both short phases as long as their long phases",
            LEGAL_LONG,
            LEGAL_LONG,
            vec![
                shorter_than_long("RestDuration"),
                shorter_than_long("WorkDuration"),
            ],
        ),
        (
            "a long rest on the ceiling with a short rest as long as it",
            (MAX_PHASE_S, LEGAL_LONG.1),
            (MAX_PHASE_S, LEGAL_SHORT.1),
            vec![shorter_than_long("RestDuration")],
        ),
    ];

    for (case, long, short, broken) in cases {
        assert_refused(&router, case, optimize_with_cycles(long, short), &broken).await;
    }
}

/// A schedule every rule admits is ANSWERED: the operation computes the sequence and
/// reports every `@required` member of its response plus the pricing bucket header, whatever
/// the size of the phases — including values far past the cap a stop's service time carries,
/// which is a different member's rule.
#[tokio::test]
async fn a_conforming_schedule_is_served() {
    let router = routes_service();
    let cases: [ServedRow; 6] = [
        ("a schedule of plausible driving spans", LEGAL_LONG, LEGAL_SHORT),
        (
            "every phase on the floor it carries, bar the compared ones",
            (LONG_CYCLE_FLOOR_S + 1, LONG_CYCLE_FLOOR_S + 1),
            (SHORT_REST_FLOOR_S, LONG_CYCLE_FLOOR_S),
        ),
        (
            "a short rest between its own floor and the long cycle's",
            LEGAL_LONG,
            (LONG_CYCLE_FLOOR_S - 1, LEGAL_SHORT.1),
        ),
        (
            "a short work phase left at the default of zero",
            LEGAL_LONG,
            (LEGAL_SHORT.0, 0),
        ),
        (
            "phases a week long and longer",
            (1_209_600, 1_000_000),
            (700_000, 650_000),
        ),
        (
            "a long cycle on the ceiling with a short cycle just inside it",
            (MAX_PHASE_S, MAX_PHASE_S),
            (MAX_PHASE_S - 1, MAX_PHASE_S - 1),
        ),
    ];

    for (case, long, short) in cases {
        let (status, answer, pricing_bucket) =
            post(&router, OPTIMIZE, &optimize_with_cycles(long, short)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a conforming schedule must be served, got {status} with {answer:?}"
        );
        for member in [
            "Connections",
            "Distance",
            "Duration",
            "ImpedingWaypoints",
            "OptimizedWaypoints",
            "TimeBreakdown",
        ] {
            assert!(
                !answer[member].is_null(),
                "case {case:?}: the required member {member:?} must be reported, got {answer:?}"
            );
        }
        assert!(
            pricing_bucket.is_some_and(|bucket| !bucket.is_empty()),
            "case {case:?}: the pricing bucket header must be reported, got none with {answer:?}"
        );
        let stops = answer["OptimizedWaypoints"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: OptimizedWaypoints is required"));
        assert_eq!(
            stops.len(),
            2,
            "case {case:?}: the origin and the destination are both sequenced, got {stops:?}"
        );
    }
}
