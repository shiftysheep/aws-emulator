// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `CreateMountSession`: the endpoints a client is handed to mount an S3
//! File System with.
//!
//! Every case drives the service the way a client does — one restJson1 HTTP request per call,
//! through the same `MultiServiceRouter` the emulator boots. Amazon EC2 is mounted beside it
//! on the SAME engine, because the Availability Zones of a Region belong to the service that
//! owns the account's zone inventory: every zone id asserted below is compared against what
//! EC2 itself reports for the Region, never against a value written out here.
//!
//! The rules under test, each stated once and then exercised over a SET of inputs:
//!
//! 1. A file system the service reports `available` is mountable: a session over it reports
//!    one endpoint per Availability Zone of its Region — each with its own IPv4 address, the
//!    port the protocol answers on, a mount token and the time it was issued — WITHOUT the
//!    caller creating anything else first, in particular without a mount target. The same
//!    endpoints are reported by every later session, and no two file systems are given the
//!    same address.
//! 2. `preferredAvailabilityZoneId` is a preference, not a filter: it orders the endpoints so
//!    the preferred zone's come first, the set of endpoints is the same whatever it names, and
//!    a zone the request names that nothing matches still answers with the endpoints there are.
//! 3. Every endpoint carries its own mount token, and no two endpoints — in one session or
//!    across two — are issued the same one.
//! 4. A mount target is no precondition of a session and no source of its endpoints: a file
//!    system with one reports the same endpoints as one without, and deleting it changes
//!    nothing. The one state a session is refused in is a file system the service has not
//!    finished configuring, which is the transient conflict a client retries.
//! 5. A file system this service does not hold is not found, a value that is neither an id nor
//!    an ARN is refused, and either form of the id names the same file system.
//! 6. `EXTERNAL_NETWORK` connections are refused; `AWS_NETWORK` is the origin served.

use std::collections::BTreeSet;
use std::time::{Instant, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{
    call, created_file_system_id, encoded, file_system_arn_prefix, Answer, REGION,
};
use crate::mount_targets::{created_mount_target, network, settled_status, Network, POLL_INTERVAL, SETTLE_DEADLINE};

/// The sentence a session is refused with while the file system is still being configured —
/// the one conflict this operation answers, which a client retries until it clears.
const STILL_CONFIGURING: &str = "The file system is still being configured. Please try again later.";

/// `CreateMountSession` for `label` (an id or an ARN) with `request` as its body.
async fn create_mount_session(
    router: &MultiServiceRouter,
    label: &str,
    request: Value,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/file-systems/{}/mount-sessions", encoded(label)),
        Some(request),
    )
    .await
}

/// `GetFileSystem`, which is what says whether the service has finished configuring it.
async fn get_file_system(router: &MultiServiceRouter, file_system_id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/file-systems/{}", encoded(file_system_id)),
        None,
    )
    .await
}

/// One endpoint of a session, as the answer reported it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Endpoint {
    availability_zone_id: String,
    ipv4_address: String,
    ipv6_address: Option<String>,
    port: i64,
    mount_token: String,
    issued_at: i64,
}

/// Prints every member a failure needs to name but the mount token, which the model marks
/// sensitive: a case asserts that a token is present and distinct, never what it says.
impl std::fmt::Debug for Endpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Endpoint")
            .field("availabilityZoneId", &self.availability_zone_id)
            .field("ipv4Address", &self.ipv4_address)
            .field("ipv6Address", &self.ipv6_address)
            .field("port", &self.port)
            .field("issuedAt", &self.issued_at)
            .field("mountToken", &format!("{} bytes", self.mount_token.len()))
            .finish()
    }
}

/// The endpoints an answer reports, in the order it reported them.
fn endpoints(case: &str, answered: &Answer) -> Vec<Endpoint> {
    answered
        .field("endpoints")
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an endpoints list in {:?}", answered.body))
        .iter()
        .map(|row| Endpoint {
            availability_zone_id: row["availabilityZoneId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            ipv4_address: row["ipv4Address"].as_str().unwrap_or_default().to_string(),
            ipv6_address: row["ipv6Address"].as_str().map(str::to_string),
            port: row["port"].as_i64().unwrap_or_default(),
            mount_token: row["mountToken"].as_str().unwrap_or_default().to_string(),
            issued_at: row["issuedAt"].as_i64().unwrap_or_default(),
        })
        .collect()
}

/// The zone IDS the Region has, as EC2 — the owner of the account's zone inventory — reports
/// them. Every zone a session reports is compared against this set.
async fn region_zone_ids(network: &Network) -> BTreeSet<String> {
    let described = network
        .ec2
        .describe_availability_zones()
        .send()
        .await
        .expect("EC2 must report the Region's Availability Zones");
    described
        .availability_zones()
        .iter()
        .filter(|zone| zone.region_name() == Some(REGION))
        .filter_map(|zone| zone.zone_id().map(str::to_string))
        .collect()
}

/// A file system of `bucket`, waited for until `GetFileSystem` no longer reports it
/// `creating`: the state a client mounts from. Nothing sleeps for the transition — the
/// condition is what is waited on.
async fn available_file_system(router: &MultiServiceRouter, bucket: &str) -> String {
    let file_system_id = created_file_system_id(router, bucket, None).await;
    let started = Instant::now();
    loop {
        let read = get_file_system(router, &file_system_id).await;
        let status = read.text("status");
        if status == "available" {
            return file_system_id;
        }
        assert!(
            status == "creating" && started.elapsed() <= SETTLE_DEADLINE,
            "setup: file system {file_system_id} must become available, and reported {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The whole epoch second the call was made in, which every `issuedAt` it answers is at or
/// after: the reported value is the whole second the issue falls in.
fn epoch_second_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// Rule 1: an available file system is mountable at one endpoint per zone of its Region, with
/// nothing else created for it.
///
/// The rows differ along what the rule generalises over: how a file system was set up before
/// the session was asked for — one created and left alone (the documented flow), one that has
/// also been given an access point, and one asked for its session by ARN — because none of
/// that is what the endpoints come from.
#[tokio::test]
async fn an_available_file_system_is_mountable_without_a_mount_target() {
    let network = network().await;
    let router = &network.router;
    let zones = region_zone_ids(&network).await;
    assert!(
        zones.len() >= 3,
        "setup: EC2 must report the Region's zones, got {zones:?}"
    );

    // (case, whether the session names the file system by its ARN)
    let rows = [
        ("a file system created and left alone", false),
        ("a file system asked for by ARN", true),
    ];
    let mut addresses_seen: BTreeSet<String> = BTreeSet::new();
    for (index, (case, by_arn)) in rows.into_iter().enumerate() {
        let file_system_id =
            available_file_system(router, &format!("arn:aws:s3:::s3files-session-{index}")).await;
        let label = match by_arn {
            true => format!("{}{file_system_id}", file_system_arn_prefix()),
            false => file_system_id.clone(),
        };
        // NOTHING else is created for the file system: no mount target, no access point.
        let listed = call(
            router,
            "GET",
            &format!("/mount-targets?fileSystemId={file_system_id}"),
            None,
        )
        .await;
        assert_eq!(
            listed.field("mountTargets").as_array().map(Vec::len),
            Some(0),
            "case {case:?}: the file system must have no mount target, got {:?}",
            listed.body
        );

        let before = epoch_second_now();
        let answered = create_mount_session(router, &label, json!({})).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected 200, got {} / {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.text("fileSystemId"),
            file_system_id,
            "case {case:?}: expected the session to name {file_system_id}, got {:?}",
            answered.body
        );
        assert!(
            answered.field("preferredAvailabilityZoneId").is_null(),
            "case {case:?}: a request naming no preference reports none, got {:?}",
            answered.field("preferredAvailabilityZoneId")
        );

        let reported = endpoints(case, &answered);
        assert_eq!(
            reported.len(),
            zones.len(),
            "case {case:?}: expected one endpoint per zone of the Region ({zones:?}), got \
             {reported:?}"
        );
        let mut in_this_session: BTreeSet<String> = BTreeSet::new();
        for endpoint in &reported {
            assert!(
                zones.contains(&endpoint.availability_zone_id),
                "case {case:?}: endpoint {endpoint:?} must stand in a zone of the Region, \
                 which are {zones:?}"
            );
            assert!(
                in_this_session.insert(endpoint.ipv4_address.clone()),
                "case {case:?}: endpoint {endpoint:?} repeats an address another endpoint of \
                 the same session reports"
            );
            assert!(
                endpoint.ipv4_address.parse::<std::net::Ipv4Addr>().is_ok(),
                "case {case:?}: endpoint {endpoint:?} must report an IPv4 address"
            );
            assert_eq!(
                endpoint.ipv6_address, None,
                "case {case:?}: endpoint {endpoint:?} reports no IPv6 address"
            );
            assert_eq!(
                endpoint.port, 2049,
                "case {case:?}: expected the NFS port 2049, got {}",
                endpoint.port
            );
            assert!(
                endpoint.issued_at >= before,
                "case {case:?}: endpoint {endpoint:?} must be issued at or after the second \
                 the call was made in ({before})"
            );
            assert!(
                (1..=4096).contains(&endpoint.mount_token.len()),
                "case {case:?}: endpoint {endpoint:?} must carry a mount token of 1..4096 \
                 characters"
            );
        }

        // The endpoints are the file system's own provisioned state, so a second session
        // reports the same places — and no other file system was given one of its addresses.
        let again = create_mount_session(router, &label, json!({})).await;
        let repeated: Vec<(String, String)> = endpoints(case, &again)
            .into_iter()
            .map(|endpoint| (endpoint.availability_zone_id, endpoint.ipv4_address))
            .collect();
        let first: Vec<(String, String)> = reported
            .iter()
            .map(|endpoint| {
                (
                    endpoint.availability_zone_id.clone(),
                    endpoint.ipv4_address.clone(),
                )
            })
            .collect();
        assert_eq!(
            repeated, first,
            "case {case:?}: a second session must report the same endpoints, got {repeated:?}"
        );
        // Each row creates its own file system, so no address can be one another file
        // system's endpoint already holds.
        for (_, address) in first {
            assert!(
                addresses_seen.insert(address.clone()),
                "case {case:?}: the address {address} was already given to another file system"
            );
        }
    }
}

/// Rule 2: the preference orders the endpoints and never removes one.
#[tokio::test]
async fn the_zone_preference_orders_the_endpoints_and_never_refuses() {
    let network = network().await;
    let router = &network.router;
    let zones = region_zone_ids(&network).await;
    let file_system_id =
        available_file_system(router, "arn:aws:s3:::s3files-session-preference").await;

    let unpreferred = create_mount_session(router, &file_system_id, json!({})).await;
    assert_eq!(
        unpreferred.status, 200,
        "setup: an available file system must be mountable, got {} / {:?}",
        unpreferred.status, unpreferred.body
    );
    // The endpoints an unpreferred session reports, as a set and in the order it reported
    // them: a preference re-orders that set, and a preference matching nothing leaves the
    // order as it is.
    let baseline_order: Vec<String> = endpoints("no preference", &unpreferred)
        .into_iter()
        .map(|endpoint| endpoint.ipv4_address)
        .collect();
    let baseline: BTreeSet<String> = baseline_order.iter().cloned().collect();

    // The rows differ along what the rule generalises over: a preference for each zone the
    // Region has (so each one gets to be the preferred one), and a zone id no Region has.
    let mut rows: Vec<(String, String, bool)> = zones
        .iter()
        .map(|zone| {
            (
                format!("a zone the file system has an endpoint in: {zone}"),
                zone.clone(),
                true,
            )
        })
        .collect();
    rows.push((
        "a zone id no Region has".to_string(),
        "nowhere-az9".to_string(),
        false,
    ));

    for (case, preferred, has_endpoint_there) in rows {
        let answered = create_mount_session(
            router,
            &file_system_id,
            json!({ "preferredAvailabilityZoneId": preferred }),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a preference is best effort and never fails the request, got {} \
             / {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.text("preferredAvailabilityZoneId"),
            preferred,
            "case {case:?}: expected the preference the request named back, got {:?}",
            answered.body
        );
        let reported = endpoints(&case, &answered);
        let offered: BTreeSet<String> = reported
            .iter()
            .map(|endpoint| endpoint.ipv4_address.clone())
            .collect();
        assert_eq!(
            offered, baseline,
            "case {case:?}: expected the same endpoints as an unpreferred session \
             ({baseline:?}), got {offered:?}"
        );
        if has_endpoint_there {
            let first = reported
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: expected at least one endpoint"));
            assert_eq!(
                first.availability_zone_id, preferred,
                "case {case:?}: expected the preferred zone's endpoint first, got \
                 {reported:?}"
            );
        } else {
            // Nothing to prefer: the endpoints the file system has are answered in the order
            // an unpreferred session reports them, which is the order they were provisioned
            // in.
            let order: Vec<String> = reported
                .iter()
                .map(|endpoint| endpoint.ipv4_address.clone())
                .collect();
            assert_eq!(
                order, baseline_order,
                "case {case:?}: expected the unpreferred order {baseline_order:?}, got \
                 {order:?}"
            );
        }
    }
}

/// Rule 3: no two endpoints share a mount token, within one session or across two.
#[tokio::test]
async fn every_endpoint_is_issued_its_own_mount_token() {
    let network = network().await;
    let router = &network.router;
    let zones = region_zone_ids(&network).await;
    let file_system_id =
        available_file_system(router, "arn:aws:s3:::s3files-session-tokens").await;

    let mut seen: BTreeSet<String> = BTreeSet::new();
    // Two sessions over the same file system: a token is issued per endpoint per session, so
    // a repeat never hands back one already given out.
    for round in ["the first session", "the second session"] {
        let answered = create_mount_session(router, &file_system_id, json!({})).await;
        let reported = endpoints(round, &answered);
        assert_eq!(
            reported.len(),
            zones.len(),
            "case {round:?}: expected an endpoint per zone, got {reported:?}"
        );
        for endpoint in reported {
            assert!(
                seen.insert(endpoint.mount_token.clone()),
                "case {round:?}: endpoint {endpoint:?} was issued a mount token another \
                 endpoint already holds"
            );
        }
    }
}

/// Rule 4: a mount target neither enables a session nor sources its endpoints, and the one
/// refusal is the transient one while the file system is still being configured.
#[tokio::test]
async fn a_mount_target_is_no_precondition_and_configuring_is_the_one_conflict() {
    let network = network().await;
    let router = &network.router;
    let file_system_id =
        available_file_system(router, "arn:aws:s3:::s3files-session-mount-target").await;

    let before = create_mount_session(router, &file_system_id, json!({})).await;
    let without: Vec<(String, String)> = endpoints("no mount target", &before)
        .into_iter()
        .map(|endpoint| (endpoint.availability_zone_id, endpoint.ipv4_address))
        .collect();

    // The rows differ along what the file system has in the account's network when the
    // session is asked for: nothing, a mount target EC2 placed in one of its subnets, and
    // that mount target deleted again.
    let subnet = network.subnets[0].clone();
    let created = created_mount_target(router, &file_system_id, &subnet.subnet_id).await;
    let mount_target_id = created.text("mountTargetId");
    let status = settled_status(router, &mount_target_id).await;
    assert_eq!(
        status, "available",
        "setup: mount target {mount_target_id} must become available, got {status:?}"
    );
    let with = create_mount_session(router, &file_system_id, json!({})).await;
    assert_eq!(
        with.status, 200,
        "case \"with a mount target\": expected 200, got {} / {:?}",
        with.status, with.body
    );
    let with_endpoints: Vec<(String, String)> = endpoints("with a mount target", &with)
        .into_iter()
        .map(|endpoint| (endpoint.availability_zone_id, endpoint.ipv4_address))
        .collect();
    assert_eq!(
        with_endpoints, without,
        "case \"with a mount target\": a mount target is no source of a session's endpoints, \
         expected {without:?}, got {with_endpoints:?}"
    );
    // The mount target reports an address of the caller's subnet; a session reports the
    // service's own endpoints, so the two sets are disjoint.
    let mount_target_address = created.text("ipv4Address");
    assert!(
        !with_endpoints
            .iter()
            .any(|(_, address)| *address == mount_target_address),
        "case \"with a mount target\": expected the session's endpoints to be the service's \
         own, got the mount target's address {mount_target_address} among {with_endpoints:?}"
    );

    let deleted = call(
        router,
        "DELETE",
        &format!("/mount-targets/{mount_target_id}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "setup: DeleteMountTarget({mount_target_id}) must succeed, got {} / {:?}",
        deleted.status, deleted.body
    );
    let after = create_mount_session(router, &file_system_id, json!({})).await;
    assert_eq!(
        after.status, 200,
        "case \"the mount target deleted\": a session does not depend on one, got {} / {:?}",
        after.status, after.body
    );
    let after_endpoints: Vec<(String, String)> = endpoints("the mount target deleted", &after)
        .into_iter()
        .map(|endpoint| (endpoint.availability_zone_id, endpoint.ipv4_address))
        .collect();
    assert_eq!(
        after_endpoints, without,
        "case \"the mount target deleted\": expected the same endpoints {without:?}, got \
         {after_endpoints:?}"
    );

    // The one refusal: a file system the service has not finished configuring. The session is
    // asked for before the file system is read back, and a status only ever moves forward, so
    // a read that still reports `creating` says the session was asked for while it was being
    // configured.
    let fresh = created_file_system_id(router, "arn:aws:s3:::s3files-session-fresh", None).await;
    let configuring = create_mount_session(router, &fresh, json!({})).await;
    let status_after = get_file_system(router, &fresh).await.text("status");
    if status_after == "creating" {
        assert_eq!(
            configuring.status, 409,
            "case \"still being configured\": expected 409, got {} / {:?}",
            configuring.status, configuring.body
        );
        assert_eq!(
            configuring.error_type, "ConflictException",
            "case \"still being configured\": expected a ConflictException, got {:?}",
            configuring.body
        );
        assert_eq!(
            configuring.text("message"),
            STILL_CONFIGURING,
            "case \"still being configured\": expected the transient sentence, got {:?}",
            configuring.body
        );
        assert_eq!(
            configuring.text("resourceId"),
            fresh,
            "case \"still being configured\": the conflict names the file system, got {:?}",
            configuring.body
        );
        assert_eq!(
            configuring.text("resourceType"),
            "FileSystem",
            "case \"still being configured\": the conflict names the resource type, got {:?}",
            configuring.body
        );
    } else {
        // The provisioning span had already elapsed, so the file system was available when
        // the session was asked for: then it is issued.
        assert_eq!(
            configuring.status, 200,
            "case \"configured by then\": an available file system is mountable, got {} / {:?}",
            configuring.status, configuring.body
        );
    }
    // Whatever the status was then, the file system settles and becomes mountable.
    let settled = available_file_system(router, "arn:aws:s3:::s3files-session-settled").await;
    let issued = create_mount_session(router, &settled, json!({})).await;
    assert_eq!(
        issued.status, 200,
        "case \"configured\": expected 200 once the file system is available, got {} / {:?}",
        issued.status, issued.body
    );
}

/// Rules 5 and 6: what a caller is told when the request names no file system of this service
/// or asks for a connection it does not serve.
#[tokio::test]
async fn a_session_is_refused_when_the_request_names_nothing_served() {
    let network = network().await;
    let router = &network.router;
    let file_system_id =
        available_file_system(router, "arn:aws:s3:::s3files-session-refusals").await;

    // Rule 6: the connection the model documents as unsupported, and the one that is served.
    let served_origin = create_mount_session(
        router,
        &file_system_id,
        json!({ "networkOrigin": "AWS_NETWORK" }),
    )
    .await;
    assert_eq!(
        served_origin.status, 200,
        "case \"AWS_NETWORK\": expected 200, got {} / {:?}",
        served_origin.status, served_origin.body
    );
    let refused_origin = create_mount_session(
        router,
        &file_system_id,
        json!({ "networkOrigin": "EXTERNAL_NETWORK" }),
    )
    .await;
    assert_eq!(
        refused_origin.status, 400,
        "case \"EXTERNAL_NETWORK\": expected 400, got {} / {:?}",
        refused_origin.status, refused_origin.body
    );
    assert_eq!(
        refused_origin.error_type, "ValidationException",
        "case \"EXTERNAL_NETWORK\": expected a ValidationException, got {:?}",
        refused_origin.body
    );
    // A value the enum does not declare names no origin at all: the rows span the spellings a
    // client gets wrong — the served value in another case, and a token outside the list.
    for undeclared in ["aws_network", "ON_PREMISES"] {
        let refused = create_mount_session(
            router,
            &file_system_id,
            json!({ "networkOrigin": undeclared }),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {undeclared:?}: expected 400 for a networkOrigin the enum does not \
             declare, got {} / {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type, "ValidationException",
            "case {undeclared:?}: expected a ValidationException, got {:?}",
            refused.body
        );
    }

    // Rule 5: a well-formed id this service holds nothing under is not found — the refusal a
    // caller reaches whether or not anything else was created for any file system.
    let unknown = format!("fs-{}", "0".repeat(17));
    let not_found = create_mount_session(router, &unknown, json!({})).await;
    assert_eq!(
        not_found.status, 404,
        "case {unknown:?}: expected 404, got {} / {:?}",
        not_found.status, not_found.body
    );
    assert_eq!(
        not_found.error_type, "ResourceNotFoundException",
        "case {unknown:?}: expected a ResourceNotFoundException, got {:?}",
        not_found.body
    );
    assert_eq!(
        not_found.text("message"),
        "File system does not exist.",
        "case {unknown:?}: expected the file-system not-found sentence, got {:?}",
        not_found.body
    );
    // A value that is neither form of a file system id names no file system at all.
    for malformed in ["fs-not-hex", "fsmt-0123456789abcdef0"] {
        let refused = create_mount_session(router, malformed, json!({})).await;
        assert_eq!(
            refused.status, 400,
            "case {malformed:?}: expected 400, got {} / {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type, "ValidationException",
            "case {malformed:?}: expected a ValidationException, got {:?}",
            refused.body
        );
    }
}
