// SPDX-License-Identifier: CC0-1.0

//! The `Placement.AvailabilityZone` a LAUNCH names — end to end over the ec2Query wire
//! through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test, in two halves:
//!
//! 1. A ZONE THE REGION DOES NOT HAVE IS REFUSED, in EC2's own words for a launch:
//!    `InvalidParameterValue` with `Invalid availability zone: [<the value named>]`. The
//!    value is the one the request carried, whatever form it took, and nothing is launched.
//! 2. AN EMPTY ZONE IS NO ZONE AT ALL: "the Availability Zone of the instance. On input, you
//!    can specify `AvailabilityZone` or `AvailabilityZoneId`, but not both. If you specify
//!    neither one, Amazon EC2 automatically selects an Availability Zone for you"
//!    (`Placement$AvailabilityZone`) — SDKs and templates send an empty string for an unset
//!    optional member, so such a launch proceeds exactly as one that omitted the member and
//!    EC2 picks a zone of the Region.
//! 3. THE ZONE IS NAMED ONCE: a `Placement` carrying both `AvailabilityZone` and
//!    `AvailabilityZoneId` has said where to place the instance twice, so it is refused
//!    `InvalidParameterCombination` with EC2's own sentence for that pair — even when the two
//!    spellings agree on one zone — while either spelling alone places the instance in the
//!    zone it names.
//!
//! The rows span what the refusal generalises over rather than the one value the defect was
//! found through: a zone letter past the ones the Region publishes, a zone of ANOTHER Region,
//! a zone ID spelled where a zone NAME belongs, a value that is no zone at all, and one that
//! only looks like a published zone — beside the served rows, where the zone the Region
//! publishes is reported back and the empty one is answered as unset, both for a real launch
//! and under `DryRun`.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};
use super::wire::{child, child_text, document, param as p, Param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The AMI every launch here names: the one the account's own catalog publishes for Amazon
/// Linux 2023, resolved through `DescribeImages` rather than written as an id.
const IMAGE_PATTERN: &str = "al2023-ami-2023.*-kernel-6.18-x86_64";

/// "Request would have succeeded, but DryRun flag is set." is the message EC2 answers a probe
/// it would have served with, under the code below.
const DRY_RUN_CODE: &str = "DryRunOperation";

/// That probe's own sentence.
const DRY_RUN_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// The sentence EC2 refuses a launch into a zone the Region does not have with.
fn refusal(value: &str) -> String {
    format!("Invalid availability zone: [{value}]")
}

/// The image id the catalog publishes under [`IMAGE_PATTERN`].
async fn published_image(router: &MultiServiceRouter, case: &str) -> String {
    let mut params = indexed("Owner", &["amazon"]);
    params.extend(super::ec2_query::filters(&[("name", &[IMAGE_PATTERN])]));
    let (status, body) = call(router, REGION, "DescribeImages", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages must answer, got {status} with body {body}"
    );
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish {IMAGE_PATTERN}"))
}

/// The zone names the Region publishes, read through `DescribeAvailabilityZones`.
async fn published_zones(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, REGION, "DescribeAvailabilityZones", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAvailabilityZones must answer, got {status} with body {body}"
    );
    elements(&body, "zoneName")
}

/// The zone ids the Region publishes.
async fn published_zone_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, REGION, "DescribeAvailabilityZones", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAvailabilityZones must answer, got {status} with body {body}"
    );
    elements(&body, "zoneId")
}

/// The launch parameters of one instance from `image_id`, placed in `zone` where the row
/// names one at all, and a probe where `dry_run`.
///
/// The launch names a CURRENT-generation x86 instance type rather than leaving `InstanceType`
/// unset: the default EC2 documents is a previous-generation type, which a Region's newest
/// zone does not offer (`DescribeInstanceTypeOfferings` is where that rule is asserted), and
/// the rows below place instances in that zone.
fn launch_params(image_id: &str, zone: Option<&str>, dry_run: bool) -> Vec<Param> {
    let mut params = vec![
        p("ImageId", image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
        p("InstanceType", "t3.micro"),
    ];
    if let Some(zone) = zone {
        params.push(p("Placement.AvailabilityZone", zone));
    }
    if dry_run {
        params.push(p("DryRun", "true"));
    }
    params
}

/// The zone `DescribeInstances` reports in the placement of `instance_id`.
async fn placed_zone(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must answer, got {status} with body {body}"
    );
    let parsed = document(case, &body);
    let placement = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "placement")
        .unwrap_or_else(|| panic!("case {case:?}: the instance must report a placement: {body}"));
    child_text(placement, "availabilityZone").unwrap_or_else(|| {
        panic!("case {case:?}: the placement must name the zone the instance runs in: {body}")
    })
}

/// How many instances the account holds.
async fn instance_count(router: &MultiServiceRouter, case: &str) -> usize {
    let (status, body) = call(router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must answer, got {status} with body {body}"
    );
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| {
            node.is_element()
                && child(*node, "instanceId").is_some()
                && child(*node, "instanceState").is_some()
        })
        .count()
}

/// The sentence EC2 refuses a launch whose `Placement` names its zone BOTH ways with.
///
/// "On input, you can specify `AvailabilityZone` or `AvailabilityZoneId`, but not both"
/// (`Placement$AvailabilityZone`, `$AvailabilityZoneId`). Entirely FIXED text: it states the
/// rule with the two members' own names as the model spells them and carries no value of the
/// request, so every row below expects the same sentence.
const BOTH_ZONE_MEMBERS: &str = "AvailabilityZone and AvailabilityZoneId can't be used \
     together. Specify only one of these parameters.";

/// The launch parameters of one instance from `image_id`, naming the zone by `zone`, by
/// `zone_id`, by both or by neither, and a probe where `dry_run`.
fn launch_naming(
    image_id: &str,
    zone: Option<&str>,
    zone_id: Option<&str>,
    dry_run: bool,
) -> Vec<Param> {
    let mut params = launch_params(image_id, zone, dry_run);
    if let Some(zone_id) = zone_id {
        params.push(p("Placement.AvailabilityZoneId", zone_id));
    }
    params
}

/// A `Placement` that names its zone BOTH ways is refused with EC2's own sentence for the
/// pair, launching nothing, while EITHER spelling alone places the instance in the zone it
/// names.
///
/// The rows span what the rule generalises over rather than the one pair the defect was found
/// through: two spellings that AGREE on one zone, two that name different zones, the pair
/// taken from the Region's last zone and its first, and a pair one half of which names no zone
/// of the Region at all — which is still answered the combination, the members being read
/// before either value is resolved. Each row is sent as a real launch and as a probe.
#[tokio::test]
async fn a_placement_naming_the_zone_both_ways_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the published catalog";
    let image_id = published_image(&router, case).await;
    let zones = published_zones(&router, case).await;
    let zone_ids = published_zone_ids(&router, case).await;
    assert!(
        zones.len() > 1 && zones.len() == zone_ids.len(),
        "case {case:?}: the Region must publish several zones, each with an id, got \
         {zones:?} and {zone_ids:?}"
    );
    let last = zones.len() - 1;

    // (case, the value `AvailabilityZone` carries, the value `AvailabilityZoneId` carries)
    let rows: Vec<(String, String, String)> = vec![
        (
            "both spellings of the SAME zone".to_string(),
            zones[0].clone(),
            zone_ids[0].clone(),
        ),
        (
            "two spellings that name different zones".to_string(),
            zones[0].clone(),
            zone_ids[last].clone(),
        ),
        (
            "the Region's last zone beside its first zone's id".to_string(),
            zones[last].clone(),
            zone_ids[0].clone(),
        ),
        (
            "a zone the Region does not have beside a published id".to_string(),
            format!("{REGION}z"),
            zone_ids[0].clone(),
        ),
        (
            "a published zone beside an id the Region does not have".to_string(),
            zones[0].clone(),
            format!("{}99", zone_ids[0]),
        ),
    ];
    for (row, zone, zone_id) in rows {
        for dry_run in [false, true] {
            let case = format!("{row} (DryRun={dry_run})");
            let before = instance_count(&router, &case).await;
            let (status, body) = call(
                &router,
                REGION,
                "RunInstances",
                &launch_naming(&image_id, Some(&zone), Some(&zone_id), dry_run),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterCombination",
                "case {case:?}: expected the parameter-combination code, got {body}"
            );
            assert_eq!(
                error_message(&body),
                BOTH_ZONE_MEMBERS,
                "case {case:?}: expected {BOTH_ZONE_MEMBERS:?}, got {:?}",
                error_message(&body)
            );
            assert_eq!(
                instance_count(&router, &case).await,
                before,
                "case {case:?}: a refused launch must create no instance"
            );
        }
    }

    // EITHER spelling alone names ONE zone, so the launch is served and the instance runs in
    // the zone that spelling names — including when the other member is sent EMPTY, which
    // names no value at all and so is not the pair.
    let served: Vec<(String, Option<String>, Option<String>)> = vec![
        (
            "the zone name alone".to_string(),
            Some(zones[last].clone()),
            None,
        ),
        (
            "the zone id alone".to_string(),
            None,
            Some(zone_ids[last].clone()),
        ),
        (
            "an empty zone name beside a zone id".to_string(),
            Some(String::new()),
            Some(zone_ids[last].clone()),
        ),
    ];
    for (case, zone, zone_id) in served {
        let (status, body) = call(
            &router,
            REGION,
            "RunInstances",
            &launch_naming(&image_id, zone.as_deref(), zone_id.as_deref(), false),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the launch must be served, got {status} with body {body}"
        );
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {body}"));
        let placed = placed_zone(&router, &case, &instance_id).await;
        assert_eq!(
            placed, zones[last],
            "case {case:?}: expected the instance in {:?}, got {placed:?}",
            zones[last]
        );
    }
}

/// A launch naming a zone the Region does not have is refused in EC2's own words, and
/// launches nothing — whatever form the value took.
#[tokio::test]
async fn a_launch_into_a_zone_the_region_does_not_have_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the published catalog";
    let image_id = published_image(&router, case).await;
    let zones = published_zones(&router, case).await;
    let zone_ids = published_zone_ids(&router, case).await;
    assert!(
        !zones.is_empty() && !zone_ids.is_empty(),
        "case {case:?}: the Region must publish zones to read the rule against"
    );

    // The rows: a letter past the Region's own zones, a zone of another Region, the ID
    // spelling of a zone the Region DOES have (a zone NAME is what the member takes), a value
    // that is no zone at all, and one that only looks like a published zone.
    let past_the_region = format!("{REGION}z");
    let looks_published = format!("{}1", zones[0]);
    let rows: Vec<String> = vec![
        past_the_region,
        "eu-north-1a".to_string(),
        zone_ids[0].clone(),
        "not-a-zone".to_string(),
        looks_published,
    ];
    for zone in rows {
        let case = format!("Placement.AvailabilityZone {zone:?}");
        let before = instance_count(&router, &case).await;
        let (status, body) = call(
            &router,
            REGION,
            "RunInstances",
            &launch_params(&image_id, Some(&zone), false),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {case:?}: expected the parameter-value code, got {body}"
        );
        assert_eq!(
            error_message(&body),
            refusal(&zone),
            "case {case:?}: expected {:?}, got {:?}",
            refusal(&zone),
            error_message(&body)
        );
        assert_eq!(
            instance_count(&router, &case).await,
            before,
            "case {case:?}: a refused launch must create no instance"
        );
        // A probe of the same launch is refused for the same member rather than answered as
        // a request that would have succeeded: the value is wrong whether or not it was only
        // a probe.
        let (probe_status, probe_body) = call(
            &router,
            REGION,
            "RunInstances",
            &launch_params(&image_id, Some(&zone), true),
        )
        .await;
        assert_eq!(
            (probe_status, error_code(&probe_body).as_str()),
            (400, "InvalidParameterValue"),
            "case {case:?}: a probe of a bad zone is refused for the zone, got {probe_status} \
             with body {probe_body}"
        );
    }
}

/// A zone the Region publishes is the zone the instance runs in, and a zone left EMPTY is no
/// zone at all: EC2 picks one of the Region, as it does for a launch that named none.
#[tokio::test]
async fn an_empty_zone_is_read_as_unset_and_a_published_one_is_honoured() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the published catalog";
    let image_id = published_image(&router, case).await;
    let zones = published_zones(&router, case).await;

    // (case, the value the member carries, the zone the instance must run in)
    let rows: Vec<(String, Option<String>, Option<String>)> = vec![
        (
            "a zone the Region publishes".to_string(),
            Some(zones[0].clone()),
            Some(zones[0].clone()),
        ),
        (
            "the last zone the Region publishes".to_string(),
            zones.last().cloned(),
            zones.last().cloned(),
        ),
        // The two rows the rule is about: an empty member and no member at all have to be
        // answered the same way.
        ("an empty zone".to_string(), Some(String::new()), None),
        ("no zone at all".to_string(), None, None),
    ];
    for (case, named, expected) in rows {
        let body = {
            let (status, body) = call(
                &router,
                REGION,
                "RunInstances",
                &launch_params(&image_id, named.as_deref(), false),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the launch must be served, got {status} with body {body}"
            );
            body
        };
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {body}"));
        let placed = placed_zone(&router, &case, &instance_id).await;
        match expected {
            Some(zone) => assert_eq!(
                placed, zone,
                "case {case:?}: the instance must run in the zone the launch named"
            ),
            None => assert!(
                zones.contains(&placed),
                "case {case:?}: EC2 must pick a zone of the Region, got {placed:?} of {zones:?}"
            ),
        }
    }

    // The same launch as a PROBE: a request EC2 would have served answers its own code, so an
    // empty zone is not refused under `DryRun` either.
    for (case, named) in [
        ("an empty zone under DryRun", Some(String::new())),
        ("no zone at all under DryRun", None),
    ] {
        let (status, body) = call(
            &router,
            REGION,
            "RunInstances",
            &launch_params(&image_id, named.as_deref(), true),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str(), error_message(&body).as_str()),
            (412, DRY_RUN_CODE, DRY_RUN_MESSAGE),
            "case {case:?}: expected the probe's own answer, got {status} with body {body}"
        );
    }
}
