// SPDX-License-Identifier: CC0-1.0

//! The rules a driver work-rest schedule's own durations are held to.
//!
//! A `WaypointOptimizationRestCycles` is a SHORT cycle nested inside a LONG one: "A rest
//! needs to be taken after the short work duration. The short cycle can be repeated until
//! you hit the long work duration, at which point the long rest duration should be taken
//! before restarting" (`smithy_query(query="shape",
//! shape="WaypointOptimizationRestCycleDurations")`). Two kinds of rule follow from that,
//! neither of them carried by the `DurationSeconds` the four phases target — its range is
//! the whole unsigned 32-bit span, so none of this reaches the service boundary:
//!
//! * each phase is held to the floor the service states for THAT phase and to the ceiling it
//!   states for every phase ([`REST_CYCLE_PHASES`], [`MAX_REST_CYCLE_DURATION_S`]) — the
//!   phases of the long cycle are the longest spans of the schedule and carry the longest
//!   floor, the short cycle's rest carries a shorter one, and a phase the service states no
//!   floor of its own for keeps the model's; and
//! * a short phase that is not strictly shorter than the long phase it repeats inside
//!   describes no schedule at all — the short cycle could never repeat before the long one
//!   came due — so each short phase is compared against its own long counterpart, wherever
//!   that counterpart is a span at all: a comparison against a long phase that is itself
//!   outside its own bounds states nothing, so that phase's own broken rule is what such a
//!   schedule is answered for.
//!
//! Every broken rule is reported: the checks accumulate `(member, sentence)` pairs rather
//! than stopping at the first, so one refusal's `fieldList` names every rule the schedule
//! broke, each entry naming the member whose OWN rule failed — a phase inside its bounds is
//! never named for a phase that is not. The bound rule of a phase is stated before the
//! comparison rule of that same phase, the order the two sentences read in.

use super::{must_be_greater_than_or_equal_to, must_be_less_than_member, must_be_less_than_or_equal_to};

/// The shortest phase the service schedules in a LONG cycle, in seconds — the floor each of
/// that cycle's two phases carries for itself, which the `0` minimum of the
/// `DurationSeconds` they target does not carry.
pub const MIN_LONG_CYCLE_PHASE_S: i64 = 600;

/// The shortest REST the service schedules in a short cycle, in seconds: the break that
/// closes a short cycle is a span of its own, under the floor of the long cycle's phases
/// because the short cycle repeats inside the long one.
pub const MIN_SHORT_CYCLE_REST_S: i64 = 300;

/// The floor the model itself puts under a phase (`DurationSeconds` `@range` min `0`): the
/// floor of the short cycle's WORK phase, the one phase this service states no narrower one
/// for — that phase is bounded above by the long cycle's work phase instead.
pub const MIN_MODELLED_DURATION_S: i64 = 0;

/// The longest rest-cycle phase a waypoint optimization accepts, in seconds: the ceiling the
/// service applies to every phase of a driver work-rest schedule, narrower than the
/// `4294967295` the model declares on the `DurationSeconds` the phases target.
pub const MAX_REST_CYCLE_DURATION_S: i64 = 2_147_483_647;

/// The request path of the schedule itself; every phase is named under it.
const REST_CYCLES_MEMBER: &str = "Driver.RestCycles";

/// Every phase of a work-rest schedule, as the cycle and the member that name it and the
/// floor the service states for it — in the order a refusal enumerates them in, which is the
/// order `WaypointOptimizationRestCycles` and `WaypointOptimizationRestCycleDurations`
/// declare their members in.
pub const REST_CYCLE_PHASES: [(&str, &str, i64); 4] = [
    ("LongCycle", "RestDuration", MIN_LONG_CYCLE_PHASE_S),
    ("LongCycle", "WorkDuration", MIN_LONG_CYCLE_PHASE_S),
    ("ShortCycle", "RestDuration", MIN_SHORT_CYCLE_REST_S),
    ("ShortCycle", "WorkDuration", MIN_MODELLED_DURATION_S),
];

/// The two phases of one cycle, as the request stated them, in seconds and in the order
/// `WaypointOptimizationRestCycleDurations` declares them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestCycleDurationsS {
    pub rest: i64,
    pub work: i64,
}

impl RestCycleDurationsS {
    /// The phases of this cycle in the order the model declares them.
    fn phases(self) -> [i64; 2] {
        [self.rest, self.work]
    }
}

/// The member path of one phase of one cycle, as a refusal names it.
fn phase_member(cycle: &str, phase: &str) -> String {
    format!("{REST_CYCLES_MEMBER}.{cycle}.{phase}")
}

/// The floor the service states for the phase `phase` of the cycle `cycle`.
fn phase_floor(cycle: &str, phase: &str) -> i64 {
    REST_CYCLE_PHASES
        .into_iter()
        .find(|(declared_cycle, declared_phase, _)| *declared_cycle == cycle && *declared_phase == phase)
        .map(|(_, _, floor)| floor)
        .unwrap_or(MIN_MODELLED_DURATION_S)
}

/// Every rule the stated schedule breaks, as the `(member, sentence)` pairs a
/// `ValidationException`'s `fieldList` is built from — empty for a schedule that breaks
/// none.
///
/// The long cycle's phases are checked against their own bounds, then the short cycle's
/// phases against theirs and against the long phase each of them repeats inside.
pub fn check_rest_cycles(
    long: RestCycleDurationsS,
    short: RestCycleDurationsS,
) -> Vec<(String, String)> {
    let mut broken: Vec<(String, String)> = Vec::new();
    let mut long_in_bounds = [true; 2];
    for (index, seconds) in long.phases().into_iter().enumerate() {
        let (cycle, phase, _) = REST_CYCLE_PHASES[index];
        let violation = check_phase_bounds(cycle, phase, seconds);
        long_in_bounds[index] = violation.is_none();
        broken.extend(violation);
    }
    for (index, (stated, outer)) in short.phases().into_iter().zip(long.phases()).enumerate() {
        let (cycle, phase, _) = REST_CYCLE_PHASES[index + 2];
        let member = phase_member(cycle, phase);
        broken.extend(check_phase_bounds(cycle, phase, stated));
        // The comparison is against the long phase the short one repeats inside, so it says
        // nothing about a long phase that is itself outside its bounds: such a request is
        // answered for that phase's own broken rule, and the comparison is left for a
        // schedule whose outer phase is a span at all.
        if long_in_bounds[index] && stated >= outer {
            let outer_member = phase_member(REST_CYCLE_PHASES[index].0, phase);
            broken.push((
                member.clone(),
                must_be_less_than_member(&member, &outer_member),
            ));
        }
    }
    broken
}

/// The bound rule of one phase: the sentence for the bound the stated value broke, or
/// nothing where it broke neither.
fn check_phase_bounds(cycle: &str, phase: &str, seconds: i64) -> Option<(String, String)> {
    let member = phase_member(cycle, phase);
    let floor = phase_floor(cycle, phase);
    if seconds < floor {
        return Some((member.clone(), must_be_greater_than_or_equal_to(&member, floor)));
    }
    if seconds > MAX_REST_CYCLE_DURATION_S {
        return Some((
            member.clone(),
            must_be_less_than_or_equal_to(&member, MAX_REST_CYCLE_DURATION_S),
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One broken rule: the member named and the sentence stating the rule.
    type BrokenRule = (String, String);

    /// One row: the case, the long cycle, the short cycle and the rules the schedule breaks.
    type Row = (&'static str, RestCycleDurationsS, RestCycleDurationsS, Vec<BrokenRule>);

    /// A schedule inside every bound, for a row to vary one phase of.
    const LEGAL: (RestCycleDurationsS, RestCycleDurationsS) = (
        RestCycleDurationsS {
            rest: 39_600,
            work: 36_000,
        },
        RestCycleDurationsS {
            rest: 900,
            work: 1_800,
        },
    );

    /// The sentence a broken floor reads as, for the member at `member`.
    fn at_least(member: &str, floor: i64) -> BrokenRule {
        (
            member.to_string(),
            format!("'{member}' must be greater than or equal to {floor}."),
        )
    }

    /// The sentence a broken ceiling reads as.
    fn at_most(member: &str) -> BrokenRule {
        (
            member.to_string(),
            format!("'{member}' must be less than or equal to {MAX_REST_CYCLE_DURATION_S}."),
        )
    }

    /// The sentence the comparison between the two cycles reads as.
    fn shorter_than_long(phase: &str) -> BrokenRule {
        let member = format!("Driver.RestCycles.ShortCycle.{phase}");
        (
            member.clone(),
            format!("'{member}' must be less than 'Driver.RestCycles.LongCycle.{phase}'."),
        )
    }

    /// Each phase is held to the floor stated for IT and to the ceiling stated for every
    /// phase, under its own member path; a value ON either bound is inside it.
    #[test]
    fn every_phase_is_held_to_its_own_bounds() {
        let cases: [Row; 11] = [
            ("a schedule inside every bound", LEGAL.0, LEGAL.1, vec![]),
            (
                "a long rest one second below its floor",
                RestCycleDurationsS {
                    rest: MIN_LONG_CYCLE_PHASE_S - 1,
                    ..LEGAL.0
                },
                LEGAL.1,
                vec![at_least(
                    "Driver.RestCycles.LongCycle.RestDuration",
                    MIN_LONG_CYCLE_PHASE_S,
                )],
            ),
            (
                "a long rest on its floor, with a short rest between the two floors",
                RestCycleDurationsS {
                    rest: MIN_LONG_CYCLE_PHASE_S,
                    ..LEGAL.0
                },
                RestCycleDurationsS {
                    rest: MIN_SHORT_CYCLE_REST_S,
                    ..LEGAL.1
                },
                vec![],
            ),
            (
                "a short rest one second below its own floor",
                LEGAL.0,
                RestCycleDurationsS {
                    rest: MIN_SHORT_CYCLE_REST_S - 1,
                    ..LEGAL.1
                },
                vec![at_least(
                    "Driver.RestCycles.ShortCycle.RestDuration",
                    MIN_SHORT_CYCLE_REST_S,
                )],
            ),
            (
                "a long work phase left at the default of zero",
                RestCycleDurationsS {
                    work: 0,
                    ..LEGAL.0
                },
                LEGAL.1,
                vec![at_least(
                    "Driver.RestCycles.LongCycle.WorkDuration",
                    MIN_LONG_CYCLE_PHASE_S,
                )],
            ),
            (
                "a short rest between its own floor and the long cycle's",
                LEGAL.0,
                RestCycleDurationsS {
                    rest: MIN_LONG_CYCLE_PHASE_S - 1,
                    ..LEGAL.1
                },
                vec![],
            ),
            (
                "a short work phase left at the default of zero",
                LEGAL.0,
                RestCycleDurationsS {
                    work: 0,
                    ..LEGAL.1
                },
                vec![],
            ),
            (
                "a long rest on the ceiling, with a short rest inside it",
                RestCycleDurationsS {
                    rest: MAX_REST_CYCLE_DURATION_S,
                    ..LEGAL.0
                },
                LEGAL.1,
                vec![],
            ),
            (
                "a long rest one second past the ceiling",
                RestCycleDurationsS {
                    rest: MAX_REST_CYCLE_DURATION_S + 1,
                    ..LEGAL.0
                },
                LEGAL.1,
                vec![at_most("Driver.RestCycles.LongCycle.RestDuration")],
            ),
            (
                "a short work phase past the ceiling",
                LEGAL.0,
                RestCycleDurationsS {
                    work: MAX_REST_CYCLE_DURATION_S + 1,
                    ..LEGAL.1
                },
                vec![
                    at_most("Driver.RestCycles.ShortCycle.WorkDuration"),
                    shorter_than_long("WorkDuration"),
                ],
            ),
            (
                "a schedule whose phases are all far past the ceiling",
                RestCycleDurationsS {
                    rest: 4_294_967_295,
                    work: 4_294_967_295,
                },
                RestCycleDurationsS {
                    rest: 3_000_000_000,
                    work: 3_000_000_000,
                },
                vec![
                    at_most("Driver.RestCycles.LongCycle.RestDuration"),
                    at_most("Driver.RestCycles.LongCycle.WorkDuration"),
                    at_most("Driver.RestCycles.ShortCycle.RestDuration"),
                    at_most("Driver.RestCycles.ShortCycle.WorkDuration"),
                ],
            ),
        ];

        for (case, long, short, expected) in cases {
            let broken = check_rest_cycles(long, short);
            assert_eq!(
                broken, expected,
                "case {case:?}: expected {expected:?}, got {broken:?}"
            );
        }
    }

    /// A short phase must be STRICTLY shorter than the long phase it repeats inside, and the
    /// comparison is reported against the short phase — the member whose own rule failed.
    #[test]
    fn a_short_phase_must_be_strictly_shorter_than_its_long_phase() {
        let cases: [(&str, i64, i64, bool); 6] = [
            ("a short rest well inside the long one", 900, 39_600, false),
            ("a short rest one second inside the long one", 39_599, 39_600, false),
            ("a short rest equal to the long one", 39_600, 39_600, true),
            ("a short rest one second past the long one", 39_601, 39_600, true),
            (
                "a short rest far past the long one",
                MAX_REST_CYCLE_DURATION_S,
                600,
                true,
            ),
            (
                "a short rest past a long rest that is itself below its floor",
                900,
                0,
                false,
            ),
        ];

        for (case, short_rest, long_rest, compared) in cases {
            let broken = check_rest_cycles(
                RestCycleDurationsS {
                    rest: long_rest,
                    work: 36_000,
                },
                RestCycleDurationsS {
                    rest: short_rest,
                    work: 1_800,
                },
            );
            let expected: Vec<BrokenRule> = if compared {
                vec![shorter_than_long("RestDuration")]
            } else if long_rest < MIN_LONG_CYCLE_PHASE_S {
                vec![at_least(
                    "Driver.RestCycles.LongCycle.RestDuration",
                    MIN_LONG_CYCLE_PHASE_S,
                )]
            } else {
                vec![]
            };
            assert_eq!(
                broken, expected,
                "case {case:?}: expected {expected:?}, got {broken:?}"
            );
        }
    }
}
