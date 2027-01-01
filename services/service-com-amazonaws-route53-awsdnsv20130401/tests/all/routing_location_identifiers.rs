// SPDX-License-Identifier: CC0-1.0

//! The IDENTIFIERS a change batch names a zone or a location by, and what a batch naming one
//! that resolves to nothing is refused with.
//!
//! An alias target and a routing policy both point at something that already EXISTS, by the
//! identifier the owning service publishes for it rather than by free text:
//!
//! * `AliasTarget$HostedZoneId` names "the hosted zone ID" of the target's own zone, and a
//!   hosted zone id is an encoded identifier Route 53 decodes back to a zone — the service's
//!   own refusal of one it cannot read calls it "not a valid encrypted identifier";
//! * `AZAffinity$LocationId` is "the ID of the location … in the format that corresponds to
//!   `LocationType`", of which "you can specify only generally available Availability Zones
//!   and Zone Groups";
//! * `GeoProximityLocation$LocalZoneGroup` "specifies an Amazon Web Services Local Zone
//!   Group", named inside the Region it extends.
//!
//! So a value that satisfies the member's modelled `@length` can still name nothing, and the
//! change is refused: as a fault in the REQUEST (`InvalidInput`, 400) where the two members of
//! one location contradict each other, and as a problem of the change BATCH
//! (`InvalidChangeBatch`, 400) where the identifier resolves against nothing the service holds
//! — either way "Route 53 validates the changes in the request and then either makes all or
//! none of the changes in the change batch request", so the zone stands exactly as it did,
//! which is what the listing that follows must report.
//!
//! Each rule is asserted over a TABLE spanning what it generalises over: the identifier's
//! width and alphabet for the zone id, every one of the five location types for the
//! AZ-affinity id, both of the members such a location is stated with, and the parts a Local
//! Zone group is made of. The suite drives the service through the real router, with the same
//! harness `hosted_zone_records` uses.
//!
//! Read from
//! `smithy_query(query="shape",shape="AliasTarget,AZAffinity,GeoProximityLocation",model_path="services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json")`.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};
use crate::record_set_validation::{change, list, message, submit, Rrset};
use crate::request_schema_facets::{length_facet, parse_failure};

/// The zone every table below works inside.
const ZONE: &str = "example.com";

/// The TTL every record set this suite writes is held for.
const TTL: i64 = 60;

/// The hosted zone id AWS publishes for every CloudFront distribution ("CloudFront
/// distribution: Specify `Z2FDTNDATAQYW2`", `AliasTarget$HostedZoneId`) — an identifier that
/// decodes and whose zone's contents are known.
const CLOUDFRONT_ZONE: &str = "Z2FDTNDATAQYW2";

/// A name inside that distribution zone ("the name of the associated CloudFront distribution,
/// such as `da1b2c3d4e5.cloudfront.net`").
const CLOUDFRONT_TARGET: &str = "d111111abcdef8.cloudfront.net";

/// One `AliasTarget.HostedZoneId` and what the service must make of it.
struct ZoneIdCase {
    label: &'static str,
    /// The identifier the change names the target's zone by.
    zone_id: String,
    /// The name the alias routes to, which has to lie within that zone where the zone's
    /// contents are known.
    target: &'static str,
    /// Whether the batch must be refused for the identifier itself.
    refused: bool,
}

/// The refusal one zone id earns, as the batch reports it: one problem, in brackets.
fn invalid_zone_id_refusal(zone_id: &str) -> String {
    format!(
        "[\"{zone_id}\" is not a valid hosted zone id. is not a valid encrypted identifier]"
    )
}

#[tokio::test]
async fn an_alias_targets_hosted_zone_is_named_by_a_hosted_zone_identifier() {
    // The rule: a hosted zone id is an ENCODED identifier rather than free text, so a value
    // outside the form this service's own identifiers are issued in decodes to nothing, names
    // no hosted zone of any kind, and refuses the whole batch — whatever the modelled
    // `@length 0..32` of `ResourceId` admits.
    //
    // The rows span what the rule generalises over: a published target zone, an identifier a
    // caller reads off a resource, the widest payload the encoding produces and one character
    // past it, the widest value the modelled length admits, an alphabet the encoding does not
    // draw on, and a value carrying no identifier at all.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "alias-target-zone-identifier").await;

    let rows: Vec<ZoneIdCase> = vec![
        ZoneIdCase {
            label: "a target zone AWS publishes the id of",
            zone_id: CLOUDFRONT_ZONE.to_string(),
            target: CLOUDFRONT_TARGET,
            refused: false,
        },
        ZoneIdCase {
            // An API Gateway regional domain's `regionalHostedZoneId` is read off the
            // resource: it decodes, so the target it names is accepted.
            label: "an identifier read off the target resource",
            zone_id: "Z1UJRXOUMOOFQ8".to_string(),
            target: "api.example.net",
            refused: false,
        },
        ZoneIdCase {
            label: "an identifier at the widest payload the encoding produces",
            zone_id: format!("Z{}", "0".repeat(16)),
            target: "wide.example.net",
            refused: false,
        },
        ZoneIdCase {
            label: "a payload one character wider than the encoding produces",
            zone_id: format!("Z{}", "0".repeat(17)),
            target: "wider.example.net",
            refused: true,
        },
        ZoneIdCase {
            // The widest value `ResourceId`'s own `@length 0..32` admits: inside the modelled
            // bound and still no identifier.
            label: "the widest value the modelled length admits",
            zone_id: format!("Z{}", "9".repeat(31)),
            target: "widest.example.net",
            refused: true,
        },
        ZoneIdCase {
            label: "an identifier in another service's form",
            zone_id: "C2682N5HXP0BZ4".to_string(),
            target: "other.example.net",
            refused: true,
        },
        ZoneIdCase {
            label: "a payload outside the encoding's alphabet",
            zone_id: "Z1ujrxoumoofq8".to_string(),
            target: "lower.example.net",
            refused: true,
        },
        ZoneIdCase {
            label: "the prefix with no payload at all",
            zone_id: "Z".to_string(),
            target: "bare.example.net",
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let name = format!("alias-{index}.{ZONE}");
        let record = Rrset::new(&name, "A").alias(&row.zone_id, row.target);
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        if row.refused {
            assert_eq!(
                reply.status,
                400,
                "case {:?}: expected 400, got {} with body {}",
                row.label,
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.error_code(),
                "InvalidChangeBatch",
                "case {:?}: expected InvalidChangeBatch, got {}",
                row.label,
                reply.body
            );
            let expected = invalid_zone_id_refusal(&row.zone_id);
            let actual = message(&reply);
            assert_eq!(
                actual, expected,
                "case {:?}: expected the refusal {expected:?}, got {actual:?}",
                row.label
            );
        } else {
            assert_eq!(
                reply.status,
                200,
                "case {:?}: expected 200, got {} with body {}",
                row.label,
                reply.status,
                reply.body
            );
        }
        // Whatever the batch did, the zone must report exactly what it accepted: a refused
        // batch leaves no record set behind for the listing to serve.
        let listing = list(&router, &zone_id).await;
        let listed = listing.all("ResourceRecordSet/Name");
        let canonical = record.canonical();
        assert_eq!(
            listed.contains(&canonical.as_str()),
            !row.refused,
            "case {:?}: expected the listing to {} {canonical}, got {listed:?}",
            row.label,
            match row.refused {
                true => "hold no",
                false => "hold",
            }
        );
    }
}

/// One AZ-affinity location, as a change batch states it.
struct LocationCase {
    label: &'static str,
    /// `AZAffinity$LocationType`, one of the five the model names.
    location_type: &'static str,
    /// `AZAffinity$LocationId`, in the format that type fixes.
    location_id: String,
    /// Whether the batch must be refused for the identifier.
    refused: bool,
}

/// The `<AZAffinity>` element a change carries for `(location_type, location_id)`.
fn az_affinity(location_type: &str, location_id: &str) -> String {
    format!(
        "<AZAffinity><LocationType>{location_type}</LocationType>\
         <LocationId>{location_id}</LocationId></AZAffinity>"
    )
}

/// One AZ-affinity location stated with only one of its two members, or with a level the model
/// does not name — neither of which is a whole location.
struct HalfLocationCase {
    label: &'static str,
    /// The `<AZAffinity>` element the change carries.
    element: &'static str,
    /// The refusal the change earns, or `None` where the refusal is the framework's own
    /// envelope for a value outside a modelled enum, which this suite does not word.
    problem: Option<&'static str>,
}

#[tokio::test]
async fn an_az_affinity_location_states_both_the_level_and_the_id() {
    // The rule: "You must specify both LocationType and LocationId" — the level fixes the format
    // the id is written in and the id says which location at that level, so a location stating
    // one of them states no location at all, and a level outside the five the model names is no
    // level of a location either. Neither may reach the store, which is what would otherwise
    // leave a record set answering from a location nothing resolves.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "az-affinity-member-pair").await;

    let rows: &[HalfLocationCase] = &[
        HalfLocationCase {
            label: "a level with no id",
            element: "<AZAffinity><LocationType>Region</LocationType></AZAffinity>",
            problem: Some(
                "Invalid request: Missing field 'LocationId' in Change with \
                 [Action=CREATE, Name=half.example.com., Type=A, SetIdentifier=half]",
            ),
        },
        HalfLocationCase {
            label: "an id with no level",
            element: "<AZAffinity><LocationId>nowhere</LocationId></AZAffinity>",
            problem: Some(
                "Invalid request: Missing field 'LocationType' in Change with \
                 [Action=CREATE, Name=half.example.com., Type=A, SetIdentifier=half]",
            ),
        },
        HalfLocationCase {
            label: "an id of a real location with no level",
            element: "<AZAffinity><LocationId>us-west-2</LocationId></AZAffinity>",
            problem: Some(
                "Invalid request: Missing field 'LocationType' in Change with \
                 [Action=CREATE, Name=half.example.com., Type=A, SetIdentifier=half]",
            ),
        },
        HalfLocationCase {
            // `AZAffinityLocationType` is a modelled enum, so a level outside it is refused by
            // the validation in front of the handler, in that validation's own envelope.
            label: "a level the model does not name",
            element: "<AZAffinity><LocationType>Everywhere</LocationType>\
                      <LocationId>global</LocationId></AZAffinity>",
            problem: None,
        },
    ];

    for row in rows {
        let record = Rrset::new(&format!("half.{ZONE}"), "A")
            .set_identifier("half")
            .routing(row.element)
            .ttl(TTL)
            .values(&["192.0.2.50"]);
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected 400, got {} with body {}",
            row.label, reply.status, reply.body
        );
        if let Some(problem) = row.problem {
            assert_eq!(
                reply.error_code(),
                "InvalidInput",
                "case {:?}: expected InvalidInput, got {}",
                row.label,
                reply.body
            );
            let actual = message(&reply);
            assert_eq!(
                actual, problem,
                "case {:?}: expected the refusal {problem:?}, got {actual:?}",
                row.label
            );
        }
        let listing = list(&router, &zone_id).await;
        let listed = listing.all("ResourceRecordSet/Name");
        assert!(
            !listed.contains(&format!("half.{ZONE}.").as_str()),
            "case {:?}: a refused change must land nothing, got {listed:?}",
            row.label
        );
    }
}

#[tokio::test]
async fn an_az_affinity_record_set_answers_from_a_location_its_type_names() {
    // The rule: an AZ-affinity record set answers from a location identified by the id of a
    // location that exists, "in the format that corresponds to `LocationType`" — an
    // Availability Zone id, a Zone Group, a Region code, a partition name, or `global` — so an
    // id outside the published set of its own type is a location type and an id that do not go
    // together, which is a fault in the request itself.
    //
    // The rows span all five location types, each with an id that names a location and one
    // that does not: a zone of no Region, a group of no Region, a Region nobody has, a
    // partition nobody publishes, another id under `Global`, and an id of the widest length the
    // member admits.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "az-affinity-location-id").await;

    let rows: Vec<LocationCase> = vec![
        LocationCase {
            label: "an Availability Zone id",
            location_type: "AvailabilityZone",
            location_id: "usw2-az1".to_string(),
            refused: false,
        },
        LocationCase {
            label: "an Availability Zone of no Region",
            location_type: "AvailabilityZone",
            location_id: "zz9-az1".to_string(),
            refused: true,
        },
        LocationCase {
            label: "a Zone Group",
            location_type: "AvailabilityZoneGroup",
            location_id: "us-east-1-zg-1".to_string(),
            refused: false,
        },
        LocationCase {
            label: "a Zone Group of no Region",
            location_type: "AvailabilityZoneGroup",
            location_id: "zz-south-9-zg-1".to_string(),
            refused: true,
        },
        LocationCase {
            label: "a Region code",
            location_type: "Region",
            location_id: "eu-central-1".to_string(),
            refused: false,
        },
        LocationCase {
            label: "a Region this service does not have",
            location_type: "Region",
            location_id: "eu-central-9".to_string(),
            refused: true,
        },
        LocationCase {
            // Sixty-four characters: the widest `AZAffinity$LocationId`'s own
            // `@length 1..64` admits, and no location.
            label: "the widest id the modelled length admits",
            location_type: "Region",
            location_id: "q".repeat(64),
            refused: true,
        },
        LocationCase {
            label: "the commercial partition",
            location_type: "Partition",
            location_id: "aws".to_string(),
            refused: false,
        },
        LocationCase {
            label: "a partition nobody publishes",
            location_type: "Partition",
            location_id: "aws-nowhere".to_string(),
            refused: true,
        },
        LocationCase {
            label: "all locations",
            location_type: "Global",
            location_id: "global".to_string(),
            refused: false,
        },
        LocationCase {
            label: "another id under the global location type",
            location_type: "Global",
            location_id: "everywhere".to_string(),
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let name = format!("az-{index}.{ZONE}");
        let record = Rrset::new(&name, "A")
            .set_identifier(&format!("member-{index}"))
            .routing(&az_affinity(row.location_type, &row.location_id))
            .ttl(TTL)
            .values(&["192.0.2.10"]);
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        assert_location_outcome(
            &router,
            &zone_id,
            row.label,
            &reply,
            row.refused,
            // The location type and the id are read straight off the change: the format one
            // fixes is what the other is no location of.
            "InvalidInput",
            &format!(
                "AWSAffinity Location Type '{}' has invalid Location Id {}",
                row.location_type, row.location_id
            ),
            &record.canonical(),
        )
        .await;
    }
}

/// One `GeoProximityLocation.LocalZoneGroup` and what the service must make of it.
struct GroupCase {
    label: &'static str,
    group: String,
    refused: bool,
}

/// The `<GeoProximityLocation>` element a change carries for `group`.
fn geo_proximity(group: &str) -> String {
    format!("<GeoProximityLocation><LocalZoneGroup>{group}</LocalZoneGroup><Bias>0</Bias></GeoProximityLocation>")
}

#[tokio::test]
async fn a_geoproximity_record_set_routes_from_a_local_zone_group_of_a_region() {
    // The rule: a Local Zone group is named inside the Region it extends — "if the Local Zone
    // is `us-east-1-bue-1a` the Local Zone Group is `us-east-1-bue-1`" — so a value that names
    // no group of a Region this service has routes from nowhere and refuses the batch.
    //
    // The rows span the parts the group is made of: groups of three different Regions, the
    // case the group is written in, a group of no Region, a Local Zone rather than its group,
    // the Region on its own, a group with no number, and the widest value the member admits.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "geoproximity-local-zone-group").await;

    let rows: Vec<GroupCase> = vec![
        GroupCase {
            label: "the documented group",
            group: "us-east-1-bue-1".to_string(),
            refused: false,
        },
        GroupCase {
            label: "a group of another Region",
            group: "us-west-2-lax-1".to_string(),
            refused: false,
        },
        GroupCase {
            label: "a group of a Region on another continent",
            group: "ap-south-1-ccu-1".to_string(),
            refused: false,
        },
        GroupCase {
            label: "a group of no Region",
            group: "zz-south-9-abc-1".to_string(),
            refused: true,
        },
        GroupCase {
            label: "a Local Zone rather than its group",
            group: "us-east-1-bue-1a".to_string(),
            refused: true,
        },
        GroupCase {
            label: "the Region on its own",
            group: "us-east-1".to_string(),
            refused: true,
        },
        GroupCase {
            label: "a group with no number",
            group: "us-east-1-bue".to_string(),
            refused: true,
        },
        GroupCase {
            // Sixty-four characters: the widest `GeoProximityLocation$LocalZoneGroup`'s own
            // `@length 1..64` admits, and no group.
            label: "the widest group the modelled length admits",
            group: format!("zz-local-zone-group-{}", "abcdefghij".repeat(4)),
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let name = format!("gp-{index}.{ZONE}");
        let record = Rrset::new(&name, "A")
            .set_identifier(&format!("member-{index}"))
            .routing(&geo_proximity(&row.group))
            .ttl(TTL)
            .values(&["192.0.2.20"]);
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        assert_location_outcome(
            &router,
            &zone_id,
            row.label,
            &reply,
            row.refused,
            // A group the service cannot find is a change the BATCH cannot make, so it is
            // reported as one problem of the refused batch.
            "InvalidChangeBatch",
            &format!(
                "[Cannot find GeoProximityLocation with LocalZoneGroup = {}. No changes made.]",
                row.group
            ),
            &record.canonical(),
        )
        .await;
    }
}

#[tokio::test]
async fn a_refused_batch_leaves_the_group_the_accepted_one_set() {
    // The rule, read through the zone's own state: a refused batch makes NONE of its changes,
    // so the record set it would have written is served by nothing afterwards, and the value a
    // later accepted batch writes is the one every read reports.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "refused-batch-leaves-nothing").await;
    let name = format!("proximity.{ZONE}");
    let refused_group = format!("zz-local-zone-group-{}", "abcdefghij".repeat(4));
    let accepted_group = "us-west-2-lax-1";

    let record = |group: &str| {
        Rrset::new(&name, "A")
            .set_identifier("gp-a")
            .routing(&geo_proximity(group))
            .ttl(TTL)
            .values(&["192.0.2.30"])
    };

    let reply = submit(&router, &zone_id, &change("CREATE", &record(&refused_group))).await;
    assert_eq!(
        reply.status, 400,
        "a group of no Region must be refused, got {} with body {}",
        reply.status, reply.body
    );
    let groups = listed_groups(&router, &zone_id).await;
    assert!(
        groups.is_empty(),
        "a refused batch must leave the zone with no geoproximity record set, got {groups:?}"
    );

    let reply = submit(&router, &zone_id, &change("CREATE", &record(accepted_group))).await;
    assert_eq!(
        reply.status, 200,
        "a group of a Region must be accepted, got {} with body {}",
        reply.status, reply.body
    );
    let groups = listed_groups(&router, &zone_id).await;
    assert_eq!(
        groups,
        vec![accepted_group.to_string()],
        "the listing must report the group the accepted batch set, got {groups:?}"
    );

    // And the refused value cannot replace it either: the record set keeps reading back as the
    // group that was accepted.
    let reply = submit(&router, &zone_id, &change("UPSERT", &record(&refused_group))).await;
    assert_eq!(
        reply.status, 400,
        "an upsert to a group of no Region must be refused, got {} with body {}",
        reply.status, reply.body
    );
    let groups = listed_groups(&router, &zone_id).await;
    assert_eq!(
        groups,
        vec![accepted_group.to_string()],
        "a refused upsert must leave the stored group alone, got {groups:?}"
    );
}

/// Every `LocalZoneGroup` the zone's record sets report, in document order.
async fn listed_groups(router: &MultiServiceRouter, zone_id: &str) -> Vec<String> {
    list(router, zone_id)
        .await
        .all("GeoProximityLocation/LocalZoneGroup")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Assert what one location row earned: the status and the problem for a refused batch, and
/// either way that the zone reports exactly the record sets it accepted.
#[allow(clippy::too_many_arguments)]
async fn assert_location_outcome(
    router: &MultiServiceRouter,
    zone_id: &str,
    case: &str,
    reply: &Reply,
    refused: bool,
    code: &str,
    problem: &str,
    canonical: &str,
) {
    if refused {
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            code,
            "case {case:?}: expected {code}, got {}",
            reply.body
        );
        let actual = message(reply);
        assert_eq!(
            actual, problem,
            "case {case:?}: expected the refusal {problem:?}, got {actual:?}"
        );
    } else {
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            reply.status, reply.body
        );
    }
    let listing = list(router, zone_id).await;
    let listed = listing.all("ResourceRecordSet/Name");
    assert_eq!(
        listed.contains(&canonical),
        !refused,
        "case {case:?}: expected the listing to {} {canonical}, got {listed:?}",
        match refused {
            true => "hold no",
            false => "hold",
        }
    );
}

/// One value spelled in an element of a change batch that its schema TYPE does not admit,
/// with the facet it breaks.
struct SchemaCase {
    label: &'static str,
    /// The element the value is spelled in; its end tag is where the refusal's position
    /// points.
    element: &'static str,
    /// The schema type that element is declared with, which the violation names.
    schema_type: &'static str,
    /// The length facet the value breaks, as a schema validator names it.
    facet: &'static str,
    /// The bound that facet states.
    bound: usize,
    /// The value the element carries.
    value: String,
    /// The `<Change>` elements the body carries.
    changes: String,
}

#[tokio::test]
async fn a_location_identifier_outside_its_schema_types_length_is_refused_by_the_parse() {
    // The rule: these identifiers are declared with types whose LENGTH the model states, and
    // a body is validated against the request schema while it is PARSED — before any
    // operation sees it — so a value outside those bounds is refused as the schema violation
    // itself rather than as a batch problem or a parameter fault.
    //
    // The rows span both ends of the bound and all three members: one character past the
    // maximum of each, and the value of no characters at all, which an element whose tags open
    // and close carries.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "location-identifier-facets").await;

    let alias = |zone: &str| {
        change(
            "CREATE",
            &Rrset::new(&format!("facet.{ZONE}"), "A").alias(zone, CLOUDFRONT_TARGET),
        )
    };
    let routed = |routing: &str| {
        change(
            "CREATE",
            &Rrset::new(&format!("facet.{ZONE}"), "A")
                .set_identifier("facet")
                .routing(routing)
                .ttl(TTL)
                .values(&["192.0.2.40"]),
        )
    };

    let rows: Vec<SchemaCase> = vec![
        SchemaCase {
            label: "a hosted zone id one character past the modelled length",
            element: "HostedZoneId",
            schema_type: "ResourceId",
            facet: "maxLength",
            bound: 32,
            value: format!("Z{}", "9".repeat(32)),
            changes: alias(&format!("Z{}", "9".repeat(32))),
        },
        SchemaCase {
            label: "an AZ-affinity location id one character past the modelled length",
            element: "LocationId",
            schema_type: "AZAffinityLocationId",
            facet: "maxLength",
            bound: 64,
            value: "q".repeat(65),
            changes: routed(&az_affinity("Region", &"q".repeat(65))),
        },
        SchemaCase {
            label: "an AZ-affinity location id of no characters",
            element: "LocationId",
            schema_type: "AZAffinityLocationId",
            facet: "minLength",
            bound: 1,
            value: String::new(),
            changes: routed(&az_affinity("Region", "")),
        },
        SchemaCase {
            label: "a Local Zone group one character past the modelled length",
            element: "LocalZoneGroup",
            schema_type: "LocalZoneGroup",
            facet: "maxLength",
            bound: 64,
            value: "z".repeat(65),
            changes: routed(&geo_proximity(&"z".repeat(65))),
        },
        SchemaCase {
            label: "a Local Zone group of no characters",
            element: "LocalZoneGroup",
            schema_type: "LocalZoneGroup",
            facet: "minLength",
            bound: 1,
            value: String::new(),
            changes: routed(&geo_proximity("")),
        },
    ];

    for row in &rows {
        let body = change_batch_body(&row.changes, None);
        let reply = call(
            &router,
            "POST",
            &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
            &body,
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected 400, got {} with body {}",
            row.label, reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidInput",
            "case {:?}: expected InvalidInput, got {}",
            row.label,
            reply.body
        );
        let expected = parse_failure(
            &body,
            row.element,
            &length_facet(row.facet, &row.value, row.bound, row.schema_type),
        );
        let actual = message(&reply);
        assert_eq!(
            actual, expected,
            "case {:?}: expected the refusal {expected:?}, got {actual:?}",
            row.label
        );
    }

    // And nothing the parse refused reached the zone.
    let listing = list(&router, &zone_id).await;
    let listed = listing.all("ResourceRecordSet/Name");
    assert!(
        !listed.contains(&format!("facet.{ZONE}.").as_str()),
        "a body the parse refused must land nothing, got {listed:?}"
    );
}
