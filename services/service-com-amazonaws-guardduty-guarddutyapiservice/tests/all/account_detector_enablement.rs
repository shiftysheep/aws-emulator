// SPDX-License-Identifier: CC0-1.0

//! Where a Region's GuardDuty detector comes from: a caller's own `CreateDetector`,
//! and nothing else.
//!
//! A detector "is a resource that represents the GuardDuty service" of which "you can
//! have only one detector per account per Region", and "you must create a detector in
//! each Region where you enable the service"
//! (`smithy_query(query="doc",shape="CreateDetector")`). The rules under test, each
//! asserted over a SET of Regions rather than one call:
//!
//! 1. Before anything is created, a Region's endpoint reports NO detector — however
//!    often it is read, and whichever Region it is: an account that has not enabled
//!    GuardDuty there has no detector there, and a read does not give it one.
//! 2. `CreateDetector` is what enables GuardDuty in a Region: afterwards that Region's
//!    endpoint reports exactly the detector it minted, which resolves to a real ENABLED
//!    detector with the configuration a detector comes up with, and each Region's
//!    endpoint reports only its own.
//! 3. The created id is the parent the detector-scoped resources are addressed
//!    through: a resource created under it reads back through it.
//! 4. One detector per account per Region: a second `CreateDetector` for a Region that
//!    already holds one is refused HTTP 400 under the `InvalidInputException` class,
//!    and mints nothing.
//! 5. `DeleteDetector` is how an account disables GuardDuty in a Region: afterwards
//!    the Region reports no detector, however often it is read, until a create
//!    enables it again.
//! 6. Malware Protection is a feature of that detector: a `StartMalwareScan`, which
//!    names no `DetectorId` at all, runs under the detector the Region holds and is
//!    refused outright where the Region holds none.
//!
//! Every request goes over the wire through `MultiServiceRouter::dispatch`.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call_in, error_code, listed_detector_ids, new_router, Router};

/// Regions Amazon Web Services runs, from several partitions, including the one the
/// rest of this crate's suites call in. None of them starts with a detector.
const SERVED_REGIONS: [&str; 6] = [
    "us-east-1",
    "eu-west-1",
    "ap-southeast-2",
    "sa-east-1",
    "cn-north-1",
    "us-gov-west-1",
];

/// Values a credential scope can carry that name no Region Amazon Web Services runs:
/// an invented code, a well-formed code with a number no Region has, and one whose
/// prefix no partition uses. An endpoint signed for one of them starts with no
/// detector just as a served Region does.
const UNSERVED_REGIONS: [&str; 3] = ["zz-detector-nowhere", "us-east-99", "qq-south-1"];

/// The publishing frequency a detector comes up with, read from the service state
/// rather than restated here.
const DEFAULT_FREQUENCY: &str =
    service_com_amazonaws_guardduty_guarddutyapiservice::state::DEFAULT_FINDING_PUBLISHING_FREQUENCY;

/// The `DetectorId`s `region`'s endpoint reports, read over the wire through
/// `ListDetectors` (`GET /detector`) — the documented discovery path.
async fn listed_in(router: &Router, region: &str) -> Vec<String> {
    let (status, body) = call_in(router, region, "GET", "/detector", None).await;
    assert_eq!(
        status, 200,
        "case {region:?}: list-detectors expected 200, got {status} {body:?}"
    );
    listed_detector_ids(&body)
}

/// Enable GuardDuty in `region` and answer the `DetectorId` the create minted.
async fn create_detector_in(router: &Router, region: &str) -> String {
    let (status, created) = call_in(
        router,
        region,
        "POST",
        "/detector",
        Some(json!({"enable": true})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region:?}: create-detector expected 200, got {status} {created:?}"
    );
    created["detectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {region:?}: expected a detectorId, got {created:?}"))
        .to_string()
}

/// The one detector id `region`'s endpoint reports, failing the case if it reports
/// any other number of them.
async fn the_detector_in(router: &Router, region: &str) -> String {
    let ids = listed_in(router, region).await;
    assert_eq!(
        ids.len(),
        1,
        "case {region:?}: expected the Region's one detector, got {ids:?}"
    );
    ids[0].clone()
}

/// `GetDetector` through `region`'s endpoint.
async fn get_detector(router: &Router, region: &str, detector_id: &str) -> (u16, Value) {
    call_in(
        router,
        region,
        "GET",
        &format!("/detector/{detector_id}"),
        None,
    )
    .await
}

// ---------------------------------------------------------------------------
// Rules 1, 2 and 6's negative half.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn no_region_holds_a_detector_until_a_create_enables_guardduty_there() {
    let router = new_router();

    // Rule 1: nothing is there to begin with, in every Region a request can be signed
    // for, and reading twice does not materialise one.
    for region in SERVED_REGIONS.iter().chain(UNSERVED_REGIONS.iter()) {
        for read in ["the first read", "the second read"] {
            let ids = listed_in(&router, region).await;
            assert!(
                ids.is_empty(),
                "case {region:?} ({read}): expected no detector before any create, got {ids:?}"
            );
        }
        // And nothing hangs off a detector that does not exist: Malware Protection is
        // a feature of the Region's detector, so a start that names no detector at all
        // is refused while the Region holds none.
        let (status, refused) = call_in(
            &router,
            region,
            "POST",
            "/malware-scan/start",
            Some(json!({
                "resourceArn":
                    format!("arn:aws:ec2:{region}:123456789012:instance/i-0abc123def4567890")
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {region:?}: a scan with no detector in the Region expected 400, got \
             {status} {refused:?}"
        );
        assert!(
            refused["scanId"].is_null(),
            "case {region:?}: a refused start mints no scan, got {refused:?}"
        );
    }

    // Rule 2: the create is what gives the Region its detector, and it resolves to a
    // real one.
    let mut created: Vec<(&str, String)> = Vec::new();
    for region in SERVED_REGIONS {
        let detector_id = create_detector_in(&router, region).await;
        assert_eq!(
            detector_id.len(),
            32,
            "case {region:?}: expected a 32-character DetectorId, got {detector_id:?}"
        );
        assert!(
            detector_id.chars().all(|c| c.is_ascii_hexdigit()),
            "case {region:?}: expected a hex DetectorId, got {detector_id:?}"
        );
        assert_eq!(
            the_detector_in(&router, region).await,
            detector_id,
            "case {region:?}: expected the listing to report the created detector"
        );

        let (status, got) = get_detector(&router, region, &detector_id).await;
        assert_eq!(
            status, 200,
            "case {region:?}: get-detector expected 200, got {status} {got:?}"
        );
        assert_eq!(
            got["status"],
            json!("ENABLED"),
            "case {region:?}: expected the created detector to be enabled, got {got:?}"
        );
        assert_eq!(
            got["findingPublishingFrequency"],
            json!(DEFAULT_FREQUENCY),
            "case {region:?}: expected the default publishing frequency, got {got:?}"
        );
        let service_role = got["serviceRole"].as_str().unwrap_or_default();
        assert!(
            service_role.starts_with("arn:aws:iam::") && service_role.contains("guardduty"),
            "case {region:?}: expected GuardDuty's service-linked role ARN, got {service_role:?}"
        );
        let created_at = got["createdAt"].as_str().unwrap_or_default().to_string();
        assert!(
            created_at.starts_with("20") && created_at.ends_with('Z'),
            "case {region:?}: expected an ISO-8601 createdAt, got {created_at:?}"
        );
        assert_eq!(
            got["updatedAt"].as_str().unwrap_or_default(),
            created_at,
            "case {region:?}: nothing has changed the detector since it was created, so \
             updatedAt must equal createdAt, got {got:?}"
        );
        assert!(
            got["features"]
                .as_array()
                .is_some_and(|features| !features.is_empty()),
            "case {region:?}: expected the feature set a detector comes up with, got {got:?}"
        );

        // The listing is a REPORT: read again, nothing moved.
        let again = listed_in(&router, region).await;
        assert_eq!(
            again,
            vec![detector_id.clone()],
            "case {region:?}: two listings in a row must name the same detector, got {again:?}"
        );
        created.push((region, detector_id));
    }

    // Rule 2, across Regions: each endpoint serves its own detector and no other's.
    let ids: std::collections::BTreeSet<&String> = created.iter().map(|(_, id)| id).collect();
    assert_eq!(
        ids.len(),
        SERVED_REGIONS.len(),
        "each Region's detector is its own, got {created:?}"
    );
    for (region, detector_id) in &created {
        for (other, _) in created.iter().filter(|(other, _)| other != region) {
            let (status, body) = get_detector(&router, other, detector_id).await;
            assert_eq!(
                status, 400,
                "case {region:?} read through {other:?}: a detector is not visible from \
                 another Region, got {status} {body:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 3: the created id is what the detector's resources are addressed through.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn resources_are_created_under_the_created_detector_and_read_back_through_it() {
    let router = new_router();

    // Rows differ along the Region the resource is created through and the filter's
    // own criteria, so the rule is asserted over more than one endpoint and body.
    // Each row names the criterion the read must report back: a read serves the
    // modelled spelling beside the legacy one, so the row asserts the condition it
    // stored rather than the whole projection, which `filter_lifecycle` pins.
    let rows: [(&str, &str, Value, &str, &str, Value); 3] = [
        (
            "us-east-1",
            "severity-floor",
            json!({"criterion": {"severity": {"greaterThanOrEqual": 4}}}),
            "severity",
            "greaterThanOrEqual",
            json!(4),
        ),
        (
            "eu-west-1",
            "port-probe",
            json!({"criterion": {"type": {"equals": ["Recon:EC2/PortProbeUnprotectedPort"]}}}),
            "type",
            "equals",
            json!(["Recon:EC2/PortProbeUnprotectedPort"]),
        ),
        (
            "ap-southeast-2",
            "low-severity",
            json!({"criterion": {"severity": {"lessThan": 3}}}),
            "severity",
            "lessThan",
            json!(3),
        ),
    ];

    for (region, filter_name, criteria, field, condition, expected) in rows {
        let case = format!("{filter_name} in {region}");
        let detector_id = create_detector_in(&router, region).await;

        let (status, created) = call_in(
            &router,
            region,
            "POST",
            &format!("/detector/{detector_id}/filter"),
            Some(json!({"name": filter_name, "findingCriteria": criteria.clone()})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: create-filter under the created detector expected 200, \
             got {status} {created:?}"
        );
        assert_eq!(
            created["name"],
            json!(filter_name),
            "case {case:?}: expected the filter's name back, got {created:?}"
        );

        let (status, read) = call_in(
            &router,
            region,
            "GET",
            &format!("/detector/{detector_id}/filter/{filter_name}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: get-filter expected 200, got {status} {read:?}"
        );
        assert_eq!(
            read["findingCriteria"]["criterion"][field][condition], expected,
            "case {case:?}: expected the {condition} the create stored on {field}, got {read:?}"
        );

        // And it hangs off THAT detector: the Region's listing names the filter.
        let (status, listed) = call_in(
            &router,
            region,
            "GET",
            &format!("/detector/{detector_id}/filter"),
            None,
        )
        .await;
        assert_eq!(
            (status, &listed["filterNames"]),
            (200, &json!([filter_name])),
            "case {case:?}: expected the detector to hold its filter, got {listed:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 6: a scan runs under the detector the Region holds, without being given its id.
// ---------------------------------------------------------------------------

/// `StartMalwareScan` names no `DetectorId` (`smithy_query(operation="StartMalwareScan")`):
/// Malware Protection is a feature of the Region's detector, so a start resolves the
/// detector the listing reports and the scan it mints names exactly that id.
#[tokio::test]
async fn a_malware_scan_runs_under_the_detector_the_listing_reports() {
    let router = new_router();

    // Rows differ along the Region and the kind of resource the scan names, so the
    // rule is asserted over more than one endpoint and resource type.
    let rows: [(&str, &str); 2] = [
        (
            "us-east-1",
            "arn:aws:ec2:us-east-1:123456789012:instance/i-0abc123def4567890",
        ),
        (
            "eu-west-1",
            "arn:aws:ec2:eu-west-1:123456789012:volume/vol-0abc123def4567890",
        ),
    ];

    for (region, resource_arn) in rows {
        let case = format!("{resource_arn} in {region}");
        let detector_id = create_detector_in(&router, region).await;
        let (status, started) = call_in(
            &router,
            region,
            "POST",
            "/malware-scan/start",
            Some(json!({"resourceArn": resource_arn})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a start needs no detector id of its own, got {status} {started:?}"
        );
        let scan_id = started["scanId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a scanId, got {started:?}"))
            .to_string();

        let (status, read) = call_in(
            &router,
            region,
            "GET",
            &format!("/malware-scan/{scan_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: get-malware-scan expected 200, got {status} {read:?}"
        );
        assert_eq!(
            read["detectorId"].as_str().unwrap_or_default(),
            detector_id,
            "case {case:?}: expected the scan to name the detector the Region holds, \
             got {read:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: one detector per account per Region.
// ---------------------------------------------------------------------------
#[tokio::test]
async fn a_create_is_refused_once_the_region_holds_a_detector() {
    let router = new_router();

    // Rows differ along the create body, so the refusal is asserted over a create
    // that names nothing beyond `enable`, one that carries an idempotency token no
    // create has used, and one that asks for the opposite enablement.
    let bodies: [(&str, Value); 3] = [
        ("a bare create", json!({"enable": true})),
        (
            "a create carrying a fresh token",
            json!({"enable": true, "clientToken": "a-token-no-create-used"}),
        ),
        ("a create asking for it disabled", json!({"enable": false})),
    ];

    for region in SERVED_REGIONS {
        let detector_id = create_detector_in(&router, region).await;
        for (label, body) in &bodies {
            let case = format!("{label} in {region}");
            let (status, refused) =
                call_in(&router, region, "POST", "/detector", Some(body.clone())).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 for a second detector, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "InvalidInputException",
                "case {case:?}: expected the InvalidInputException class, got {refused:?}"
            );
            assert_eq!(
                refused["detectorId"],
                Value::Null,
                "case {case:?}: a refused create must mint no detector, got {refused:?}"
            );
            let listed = listed_in(&router, region).await;
            assert_eq!(
                listed,
                vec![detector_id.clone()],
                "case {case:?}: the Region must still hold exactly its own detector, \
                 got {listed:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 5: deleting it disables GuardDuty in that Region.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn deleting_the_regions_detector_leaves_it_without_one_until_a_create() {
    let router = new_router();

    for region in SERVED_REGIONS {
        let detector_id = create_detector_in(&router, region).await;
        let (status, body) = call_in(
            &router,
            region,
            "DELETE",
            &format!("/detector/{detector_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?}: delete-detector expected 200, got {status} {body:?}"
        );

        // The delete is observable, and stays observable: reading the Region's
        // detectors does not give it the deleted one back.
        for read in ["the first read", "the second read"] {
            let ids = listed_in(&router, region).await;
            assert!(
                ids.is_empty(),
                "case {region:?} ({read}): expected no detector after the delete, got {ids:?}"
            );
        }
        let (status, gone) = get_detector(&router, region, &detector_id).await;
        assert_eq!(
            status, 400,
            "case {region:?}: the deleted detector must not read back, got {status} {gone:?}"
        );

        // And a create enables GuardDuty there again, on a detector of its own.
        let fresh = create_detector_in(&router, region).await;
        assert_ne!(
            fresh, detector_id,
            "case {region:?}: expected a detector of its own, got the deleted id"
        );
        let listed = listed_in(&router, region).await;
        assert_eq!(
            listed,
            vec![fresh.clone()],
            "case {region:?}: expected exactly the created detector, got {listed:?}"
        );

        // Deleting that one leaves the Region without a detector just the same.
        let (status, body) = call_in(
            &router,
            region,
            "DELETE",
            &format!("/detector/{fresh}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?}: delete-detector on the created one expected 200, got {status} \
             {body:?}"
        );
        let ids = listed_in(&router, region).await;
        assert!(
            ids.is_empty(),
            "case {region:?}: expected no detector after the second delete, got {ids:?}"
        );
    }
}
