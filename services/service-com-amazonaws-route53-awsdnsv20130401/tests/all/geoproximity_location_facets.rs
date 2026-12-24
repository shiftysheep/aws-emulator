// SPDX-License-Identifier: CC0-1.0

//! What a GEOPROXIMITY location a change writes has to be, and what the zone
//! holds of it afterwards.
//!
//! A geoproximity location names ONE place — "only one of `LocalZoneGroup`,
//! `Coordinates`, or `Amazon Web ServicesRegion` is allowed per request at a
//! time" (`GeoProximityLocation`) — and each of the three ways of naming it is
//! held to what that member may carry before the batch is applied:
//!
//! * a COORDINATE is a position on the Earth, and the schema type each of the
//!   pair is declared with bounds it to the degrees that position has
//!   (`Latitude` "-90 - 90", `Longitude` "-180 - 180"). A value outside it never
//!   reaches the handler: the request body is validated against the service's
//!   schema while it is parsed, so the refusal is the schema violation itself —
//!   `InvalidInput`, with the parse failure naming the facet, the value, the
//!   expression and the schema type;
//! * a REGION is one the service directs traffic to, the model's own Region set,
//!   whichever member names it (`Region` for latency routing,
//!   `GeoProximityLocation$AWSRegion` for geoproximity), and one outside that
//!   set is a Region the service looks up and does not find —
//!   `InvalidChangeBatch`, and nothing is written;
//! * the BIAS is part of every geoproximity location the zone holds: a location
//!   nothing has biased routes from its region as it stands, which is a bias of
//!   zero, and that is what a client reads back.
//!
//! The suite drives the service through the real router with the harness
//! `hosted_zone_records` owns and writes its changes with the builder
//! `record_set_validation` owns, so what is asserted is the HTTP/restXml
//! behaviour a Route 53 client sees.

use crate::hosted_zone_records::{call, create_zone_ok, router, Reply};
use crate::record_name_canonical_form::count_named;
use crate::record_set_validation::{change, message, submit, Rrset};

/// The zone every table below works inside.
const ZONE: &str = "example.com";

/// One `<GeoProximityLocation>` naming a point by its coordinates.
fn at(latitude: &str, longitude: &str) -> String {
    format!(
        "<GeoProximityLocation><Coordinates><Latitude>{latitude}</Latitude>\
         <Longitude>{longitude}</Longitude></Coordinates></GeoProximityLocation>"
    )
}

/// One geoproximity record set at `name`, told from its siblings by
/// `identifier`, routing from `location`.
fn geoproximity(name: &str, identifier: &str, location: &str) -> Rrset {
    Rrset::new(name, "A")
        .set_identifier(identifier)
        .routing(location)
        .ttl(60)
        .values(&["192.0.2.30"])
}

/// One coordinate element, with the schema type it is declared with and the
/// expression that type publishes.
struct Coordinate {
    /// The member of `Coordinates` the value is written in.
    element: &'static str,
    /// The schema type the element is declared with, which the violation names.
    schema_type: &'static str,
    /// The expression the violation quotes, as the service publishes it.
    pattern: &'static str,
    /// Values the type admits, spanning its range and the forms it is written
    /// in.
    accepted: &'static [&'static str],
    /// Values outside it that break its PATTERN: past the bound, too precise,
    /// and not a number at all.
    refused: &'static [&'static str],
    /// Values past the type's LENGTH bound, which a schema validator asks before
    /// the pattern, with the bound they are past.
    too_long: &'static [&'static str],
    /// The most characters the type admits, from the member's own `@length`.
    max_length: usize,
}

/// The two coordinates of a geoproximity location.
///
/// Each row's accepted and refused values span what the rule generalises over:
/// the two ENDS of the coordinate's range and the whole degree that names it,
/// the number of fractional digits, the sign, a value just past the bound, one
/// far past it, and a value that is no number at all. The bound itself
/// (`Latitude` "-90 - 90", `Longitude` "-180 - 180") comes from the member's own
/// documentation
/// (`smithy_query(query="doc",shape="Coordinates",member="Latitude")`), and the
/// LENGTH bound each `too_long` row is past is that member's own `@length`
/// (`smithy_query(query="shape",shape="Coordinates")`: 6 characters for a
/// latitude, 7 for a longitude) — the facet a schema validator asks before the
/// pattern, so a value past it is reported as the length violation it is.
const COORDINATES: &[Coordinate] = &[
    Coordinate {
        element: "Latitude",
        schema_type: "Latitude",
        pattern: r"[-+]?(90|[0-8]{0,1}[0-9](\.[0-9]{0,2})?)",
        accepted: &["90", "-90", "+90", "0", "-0", "7", "89", "89.9", "89.99", "-12.5"],
        refused: &["90.0", "90.00", "90.01", "91", "100", "89.999", "-90.5", "north"],
        too_long: &["-89.999", "-100.001"],
        max_length: 6,
    },
    Coordinate {
        element: "Longitude",
        schema_type: "Longitude",
        pattern: r"[-+]?(180|1[0-7][0-9](\.[0-9]{0,2})?|[0-9]{1,2}(\.[0-9]{0,2})?)",
        accepted: &["180", "-180", "+180", "0", "4.9", "120.25", "-179.99", "99"],
        refused: &["180.0", "180.01", "181", "1000", "120.255", "-180.5", "east"],
        too_long: &["-120.255", "-1800.001"],
        max_length: 7,
    },
];

#[tokio::test]
async fn a_coordinate_outside_its_schema_type_is_refused_as_a_schema_violation() {
    // The rule: each coordinate of a geoproximity location is held to the
    // schema type it is declared with, which bounds it to the degrees that
    // coordinate has, and a value outside it is refused 400 `InvalidInput` with
    // the parse failure naming the facet, the value in full, the expression and
    // the type — before the batch is applied, so nothing is written.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "geo-coordinate-facets").await;

    for coordinate in COORDINATES {
        let element = coordinate.element;
        for (index, value) in coordinate.accepted.iter().enumerate() {
            let location = match element {
                "Latitude" => at(value, "0"),
                _ => at("0", value),
            };
            let name = format!("ok-{}-{index}.{ZONE}", element.to_lowercase());
            let record = geoproximity(&name, "one", &location);
            let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
            assert_eq!(
                reply.status,
                200,
                "case {element} {value:?}: a coordinate inside the type must be accepted, got \
                 {} with body {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                count_named(&router, &zone_id, &record.canonical()).await,
                1,
                "case {element} {value:?}: the record set must be listed"
            );
        }

        for (index, value) in coordinate.refused.iter().enumerate() {
            let location = match element {
                "Latitude" => at(value, "0"),
                _ => at("0", value),
            };
            let name = format!("bad-{}-{index}.{ZONE}", element.to_lowercase());
            let record = geoproximity(&name, "one", &location);
            let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
            assert_eq!(
                reply.status, 400,
                "case {element} {value:?}: expected 400, got {} with body {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code(),
                "InvalidInput",
                "case {element} {value:?}: expected InvalidInput, got {}",
                reply.body
            );
            let got = message(&reply);
            let expected = format!(
                "cvc-pattern-valid: Value '{value}' is not facet-valid with respect to pattern \
                 '{}' for type '{}'.",
                coordinate.pattern, coordinate.schema_type
            );
            assert!(
                got.starts_with("Invalid XML ;") && got.contains(&expected),
                "case {element} {value:?}: expected the parse failure to state {expected:?}, got \
                 {got:?}"
            );
            assert_eq!(
                count_named(&router, &zone_id, &record.canonical()).await,
                0,
                "case {element} {value:?}: the refused batch must write nothing"
            );
        }

        // Past the type's LENGTH bound the length facet answers, which a schema
        // validator asks before the pattern.
        for (index, value) in coordinate.too_long.iter().enumerate() {
            let location = match element {
                "Latitude" => at(value, "0"),
                _ => at("0", value),
            };
            let name = format!("long-{}-{index}.{ZONE}", element.to_lowercase());
            let record = geoproximity(&name, "one", &location);
            let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
            assert_eq!(
                reply.status, 400,
                "case {element} {value:?}: expected 400, got {} with body {}",
                reply.status, reply.body
            );
            let got = message(&reply);
            let expected = format!(
                "cvc-maxLength-valid: Value '{value}' with length = '{}' is not facet-valid with \
                 respect to maxLength '{}' for type '{}'.",
                value.chars().count(),
                coordinate.max_length,
                coordinate.schema_type
            );
            assert!(
                got.starts_with("Invalid XML ;") && got.contains(&expected),
                "case {element} {value:?}: expected the parse failure to state {expected:?}, got \
                 {got:?}"
            );
            assert_eq!(
                count_named(&router, &zone_id, &record.canonical()).await,
                0,
                "case {element} {value:?}: the refused batch must write nothing"
            );
        }
    }
}

/// One record set naming a Region, by the member that names it.
struct RegionCase {
    label: &'static str,
    /// The routing-policy element(s), with `{region}` where the Region goes.
    routing: &'static str,
    /// The whole refusal message an unknown Region in THIS member is reported
    /// with, with `{region}` where the Region goes: the message is the only place
    /// the service says which element of the change batch was rejected, so each
    /// member names its own.
    refusal: &'static str,
}

/// The two members a record set directs traffic to a Region by.
const REGION_MEMBERS: &[RegionCase] = &[
    RegionCase {
        label: "a latency record set",
        routing: "<Region>{region}</Region>",
        refusal: "[Cannot find region '{region}'. No changes made.]",
    },
    RegionCase {
        label: "a geoproximity record set",
        routing: "<GeoProximityLocation><AWSRegion>{region}</AWSRegion></GeoProximityLocation>",
        refusal: "[Cannot find GeoProximityLocation with AWSRegion = {region}. No changes made.]",
    },
];

/// Regions the service directs traffic to, from the model's own Region set
/// (`smithy_query(query="shape",shape="ResourceRecordSetRegion")`): one the
/// recorded cases cite and two they do not.
const KNOWN_REGIONS: &[&str] = &["us-west-2", "ap-southeast-4", "eusc-de-east-1"];

/// Values outside that set: a Region code of no partition, a numbered Region
/// that does not exist, and a known Region spelled in another case, since a
/// Region code is published in one spelling.
const UNKNOWN_REGIONS: &[&str] = &["xx-fake-1", "us-west-9", "US-WEST-2"];

#[tokio::test]
async fn a_region_a_record_set_directs_traffic_to_must_be_one_the_service_has() {
    // The rule: a Region a record set directs traffic to is one of the Regions
    // this service routes to, whichever member names it, and a value outside
    // that set is refused with `InvalidChangeBatch` naming the Region that was
    // looked up and the element of the change it was read from, leaving the zone
    // alone.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "geo-region-membership").await;

    for (member, case) in REGION_MEMBERS.iter().enumerate() {
        for (index, region) in KNOWN_REGIONS.iter().enumerate() {
            let record = Rrset::new(&format!("r{member}-{index}.{ZONE}"), "A")
                .set_identifier("one")
                .routing(&case.routing.replace("{region}", region))
                .ttl(60)
                .values(&["192.0.2.31"]);
            let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
            assert_eq!(
                reply.status,
                200,
                "case {} {region}: a Region the service has must be accepted, got {} with body {}",
                case.label,
                reply.status,
                reply.body
            );
            assert_eq!(
                count_named(&router, &zone_id, &record.canonical()).await,
                1,
                "case {} {region}: the record set must be listed",
                case.label
            );
        }

        for (index, region) in UNKNOWN_REGIONS.iter().enumerate() {
            let record = Rrset::new(&format!("x{member}-{index}.{ZONE}"), "A")
                .set_identifier("one")
                .routing(&case.routing.replace("{region}", region))
                .ttl(60)
                .values(&["192.0.2.32"]);
            let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
            assert_eq!(
                reply.status,
                400,
                "case {} {region}: expected 400, got {} with body {}",
                case.label,
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.error_code(),
                "InvalidChangeBatch",
                "case {} {region}: expected InvalidChangeBatch, got {}",
                case.label,
                reply.body
            );
            let got = message(&reply);
            let expected = case.refusal.replace("{region}", region);
            assert_eq!(
                got, expected,
                "case {} {region}: expected the refusal {expected:?}, got {got:?}",
                case.label
            );
            assert_eq!(
                count_named(&router, &zone_id, &record.canonical()).await,
                0,
                "case {} {region}: the refused batch must write nothing",
                case.label
            );
        }
    }
}

/// One geoproximity location a zone holds, and the bias it is read back with.
struct BiasCase {
    label: &'static str,
    /// The `<GeoProximityLocation>` the change wrote.
    location: String,
    /// The `Bias` the listing reports for it.
    reported: &'static str,
}

/// The `<GeoProximityLocation>` element for one place, with an optional bias.
fn location_element(place: &str, bias: Option<i32>) -> String {
    let bias = bias.map_or_else(String::new, |bias| format!("<Bias>{bias}</Bias>"));
    format!("<GeoProximityLocation>{place}{bias}</GeoProximityLocation>")
}

#[tokio::test]
async fn a_geoproximity_record_set_is_read_back_with_the_bias_it_routes_with() {
    // The rule: `Bias` is part of every geoproximity location the zone holds —
    // a location nothing has biased routes from its region as it stands, a bias
    // of zero — so a client reading a record set back is given the bias it
    // routes with whether or not its own change spelled one out, and a bias it
    // did state is kept as written.
    //
    // The rows span the member that names the place and the bias beside it: a
    // bias absent, zero, positive and negative, at the ends of the modelled
    // `@range min -99 max 99` (`smithy_query(query="shape",shape="Bias")`).
    let cases = [
        BiasCase {
            label: "a Region with no bias",
            location: location_element("<AWSRegion>us-west-2</AWSRegion>", None),
            reported: "0",
        },
        BiasCase {
            label: "a Local Zone group with no bias",
            location: location_element("<LocalZoneGroup>us-west-2-den-1</LocalZoneGroup>", None),
            reported: "0",
        },
        BiasCase {
            label: "coordinates with no bias",
            location: at("45.5", "-120.25"),
            reported: "0",
        },
        BiasCase {
            label: "a Region biased to nothing",
            location: location_element("<AWSRegion>eu-west-1</AWSRegion>", Some(0)),
            reported: "0",
        },
        BiasCase {
            label: "a Region expanded to the widest bias",
            location: location_element("<AWSRegion>ap-south-1</AWSRegion>", Some(99)),
            reported: "99",
        },
        BiasCase {
            label: "a Region shrunk to the narrowest bias",
            location: location_element("<AWSRegion>sa-east-1</AWSRegion>", Some(-99)),
            reported: "-99",
        },
    ];

    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "geo-bias-default").await;

    for (index, case) in cases.iter().enumerate() {
        let name = format!("b{index}.{ZONE}");
        let record = geoproximity(&name, "one", &case.location);
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: the record set must be created, got {} with body {}",
            case.label, reply.status, reply.body
        );

        // Read THIS record set back on its own, so the bias asserted is the one
        // reported for it: the listing starts at the name and type the case
        // wrote and carries one record set.
        let listed: Reply = call(
            &router,
            "GET",
            &format!(
                "/2013-04-01/hostedzone/{zone_id}/rrset?name={}&type=A&maxitems=1",
                record.canonical()
            ),
            "",
        )
        .await;
        assert_eq!(
            listed.all("ResourceRecordSet/Name"),
            vec![record.canonical()],
            "case {:?}: the listing must open at this record set, got {}",
            case.label,
            listed.body
        );
        let reported = listed
            .first("GeoProximityLocation/Bias")
            .unwrap_or_default();
        assert_eq!(
            reported, case.reported,
            "case {:?}: expected the bias {:?}, got {reported:?} in {}",
            case.label, case.reported, listed.body
        );
    }
}
