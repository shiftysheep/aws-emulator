// SPDX-License-Identifier: CC0-1.0

//! The bounds a request member carries for ITSELF, where they are narrower than the bounds
//! of the shape that member targets.
//!
//! A numeric member of this API is bounded twice over. The shape it targets carries the
//! widest value the unit can take — `DimensionCentimeters`, `DistanceMeters` and
//! `DurationSeconds` are all `0..4294967295` — and the member itself narrows that to what
//! the API accepts there: a vehicle height to 5000 centimetres, an auto-circle distance to
//! 200000 metres, a stop's service time to the week this service documents as its maximum.
//! The service boundary validates a value against the constraints of the SHAPE, so a
//! member whose own bound is narrower reaches a handler unchecked and the handler is where
//! that bound is applied — BEFORE anything is computed from the value, because a request
//! outside it is refused rather than answered.
//!
//! Two sentences state such a bound, and which one is used follows the bound's own source:
//! a maximum the MODEL declares on the member is stated the way every modelled bound of
//! this service is ([`super::must_not_be_greater_than`]), while a maximum the service
//! documents for a member the model leaves wide is stated as the cap it is
//! ([`super::must_be_less_than_or_equal_to`]).

use super::{check_range, must_be_less_than_or_equal_to, TRAVEL_MODE_OPTIONS_MEMBER};

/// The maximum a vehicle's `Height` and `Width` declare for themselves, in centimetres, and
/// the one its `Length` declares — `@range` on the members of every truck option block of
/// this service (`smithy_query(query="shape", shape="RoadSnapTruckOptions,RouteTruckOptions,
/// IsolineTruckOptions,RouteMatrixTruckOptions,WaypointOptimizationTruckOptions")`:
/// `Height`, `HeightAboveFirstAxle` and `Width` `0..5000`, `Length` `0..30000`), against the
/// `0..4294967295` of the `DimensionCentimeters` they target.
pub const MAX_VEHICLE_HEIGHT_CM: i64 = 5_000;
pub const MAX_VEHICLE_WIDTH_CM: i64 = 5_000;
pub const MAX_VEHICLE_LENGTH_CM: i64 = 30_000;

/// The longest service time a waypoint optimization accepts at one stop, in seconds: the
/// maximum this service documents for the `DurationSeconds` a stop states as the time spent
/// there (seven days), which the `0..4294967295` the model declares on `DurationSeconds`
/// does not carry. A phase of a driver's work-rest schedule is bounded by that schedule's
/// own rules instead ([`super::rest_cycles`]).
pub const MAX_STATED_DURATION_S: i64 = 604_800;

/// The dimensions of a truck as one request stated them, in centimetres.
///
/// `height_above_first_axle` is `None` for an operation whose own truck block does not
/// declare the member; every block declares the other three.
#[derive(Debug, Clone, Copy, Default)]
pub struct TruckDimensionsCm {
    pub height: i64,
    pub height_above_first_axle: Option<i64>,
    pub length: i64,
    pub width: i64,
}

/// The first truck dimension outside the range its own member declares, as the member's
/// full request path and the sentence stating the bound it broke — the `(member, message)`
/// pair a `ValidationException` is built from, as
/// [`super::check_travel_mode_options`] hands one back.
///
/// The dimensions are checked in the order the model declares them, so a request that
/// breaks several is answered for the first of them.
pub fn check_truck_dimensions(dimensions: TruckDimensionsCm) -> Result<(), (String, String)> {
    let declared = [
        ("Height", Some(dimensions.height), MAX_VEHICLE_HEIGHT_CM),
        (
            "HeightAboveFirstAxle",
            dimensions.height_above_first_axle,
            MAX_VEHICLE_HEIGHT_CM,
        ),
        ("Length", Some(dimensions.length), MAX_VEHICLE_LENGTH_CM),
        ("Width", Some(dimensions.width), MAX_VEHICLE_WIDTH_CM),
    ];
    for (name, stated, maximum) in declared {
        let Some(value) = stated else {
            continue;
        };
        let member = format!("{TRAVEL_MODE_OPTIONS_MEMBER}.Truck.{name}");
        if let Err(message) = check_range(&member, (0.0, maximum as f64), value as f64) {
            return Err((member, message));
        }
    }
    Ok(())
}

/// A service time a request stated against the maximum this service documents for it, by
/// the member's own request path.
///
/// The modelled range of the shape the member targets is the boundary's to enforce and is
/// the wider bound; this is the cap the service states for the member itself.
pub fn check_stated_duration(member: &str, seconds: i64) -> Result<(), String> {
    if seconds > MAX_STATED_DURATION_S {
        return Err(must_be_less_than_or_equal_to(member, MAX_STATED_DURATION_S));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the dimensions a request stated, and the member and maximum the refusal
    /// must name, or `None` where every dimension is inside its own bound.
    type Row = (&'static str, TruckDimensionsCm, Option<(&'static str, i64)>);

    /// A dimension on its own maximum is inside the range; the first one past it is named
    /// with the bound it broke, and the member named is the one at fault.
    #[test]
    fn a_truck_dimension_is_checked_against_its_own_maximum() {
        let cases: [Row; 6] = [
            ("every dimension unset", TruckDimensionsCm::default(), None),
            (
                "every dimension on its maximum",
                TruckDimensionsCm {
                    height: MAX_VEHICLE_HEIGHT_CM,
                    height_above_first_axle: Some(MAX_VEHICLE_HEIGHT_CM),
                    length: MAX_VEHICLE_LENGTH_CM,
                    width: MAX_VEHICLE_WIDTH_CM,
                },
                None,
            ),
            (
                "a height past its maximum",
                TruckDimensionsCm {
                    height: MAX_VEHICLE_HEIGHT_CM + 1,
                    ..TruckDimensionsCm::default()
                },
                Some(("Height", MAX_VEHICLE_HEIGHT_CM)),
            ),
            (
                "a height above the first axle past its maximum",
                TruckDimensionsCm {
                    height_above_first_axle: Some(MAX_VEHICLE_HEIGHT_CM + 1),
                    ..TruckDimensionsCm::default()
                },
                Some(("HeightAboveFirstAxle", MAX_VEHICLE_HEIGHT_CM)),
            ),
            (
                "a length past its maximum",
                TruckDimensionsCm {
                    length: MAX_VEHICLE_LENGTH_CM + 1,
                    ..TruckDimensionsCm::default()
                },
                Some(("Length", MAX_VEHICLE_LENGTH_CM)),
            ),
            (
                "a width past its maximum",
                TruckDimensionsCm {
                    width: MAX_VEHICLE_WIDTH_CM + 1,
                    ..TruckDimensionsCm::default()
                },
                Some(("Width", MAX_VEHICLE_WIDTH_CM)),
            ),
        ];

        for (case, dimensions, offending) in cases {
            let checked = check_truck_dimensions(dimensions);
            let Some((name, maximum)) = offending else {
                assert!(
                    checked.is_ok(),
                    "case {case:?}: expected the dimensions to be accepted, got {checked:?}"
                );
                continue;
            };
            let expected = (
                format!("{TRAVEL_MODE_OPTIONS_MEMBER}.Truck.{name}"),
                format!("'{TRAVEL_MODE_OPTIONS_MEMBER}.Truck.{name}' must not be greater than {maximum}"),
            );
            assert_eq!(
                checked,
                Err(expected.clone()),
                "case {case:?}: expected {expected:?}, got {checked:?}"
            );
        }
    }

    /// A duration on the documented maximum is accepted and one past it is refused, by a
    /// sentence that names the member and the cap and quotes no part of the value.
    #[test]
    fn a_stated_duration_is_checked_against_the_documented_maximum() {
        let cases: [(&str, i64, bool); 5] = [
            ("no duration at all", 0, true),
            ("a duration inside the cap", 3_600, true),
            ("a duration on the cap", MAX_STATED_DURATION_S, true),
            ("a duration one second past the cap", MAX_STATED_DURATION_S + 1, false),
            ("a duration far past the cap", 4_294_967_295, false),
        ];

        for (case, seconds, accepted) in cases {
            let checked = check_stated_duration("Waypoints[3].ServiceDuration", seconds);
            assert_eq!(
                checked.is_ok(),
                accepted,
                "case {case:?}: expected accepted={accepted}, got {checked:?}"
            );
            if !accepted {
                assert_eq!(
                    checked,
                    Err(format!(
                        "'Waypoints[3].ServiceDuration' must be less than or equal to {MAX_STATED_DURATION_S}."
                    )),
                    "case {case:?}: unexpected sentence"
                );
            }
        }
    }
}
