// SPDX-License-Identifier: CC0-1.0

//! What ARC tells the service that OWNS a shifted resource: which of that resource's Availability
//! Zones is out of rotation right now.
//!
//! RULE under test: **ARC answers, for a resource, the Availability Zone the shift IN EFFECT moves
//! traffic away from — the zone whose `appliedWeights` entry is 0 — and no zone at all for a
//! resource whose shifts are cancelled, expired or absent.** "When you start a zonal shift,
//! traffic for the resource is no longer routed to the Availability Zone" (`StartZonalShift`), and
//! only the service that owns the resource can stop routing there, so this is the reading ARC
//! records on the shared engine when it is mounted (`src/state/shifted_zones.rs`) and that service
//! reads at the instant it answers for the resource.
//!
//! Nothing here is canned: every shift is started, updated or cancelled through this service's own
//! API over the wire, and each row's expectation is cross-checked against what
//! `GetManagedResource` reports as `appliedWeights` — so a reading that names a zone the control
//! plane still gives weight 1, or misses the zone it gives weight 0, fails.
//!
//! The rows span what the rule generalises over: a resource with no shift, each of a resource's
//! zones shifted away in turn, a shift of a type ARC runs itself beside a customer-initiated one
//! (where precedence decides which is in effect), a shift a caller cancelled, a shift the clock has
//! expired, and a second resource, whose answer is its own.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_arczonalshift_percdataplane::state::{
    new_zonal_shift_id, shifted_zones_of, ShiftType, ZonalShift, ZonalShiftStatus,
};
use service_com_amazonaws_arczonalshift_percdataplane::ComAmazonawsArczonalshiftPercdataplaneState as ZonalShiftStore;
use service_common::arc_zonal_shifts::ZonalTrafficShiftRegister;

use crate::zonal_shift_lifecycle::{call, emulator, seeded, start_body};

/// How long the shifts this suite starts are asked for — well above the length of a test run, so
/// a shift is over only when a case ends it.
const EXPIRES_IN: &str = "30m";

/// The zones the register answers for `resource`, read the way the owning service reads them: off
/// the register ARC recorded when it was mounted.
fn shifted_away(engine: &Arc<engine::InMemoryEngine>, resource: &str) -> Vec<String> {
    ZonalTrafficShiftRegister::of(&**engine)
        .expect("the engine vends the register")
        .zones_shifted_away(resource)
}

/// The zones `GetManagedResource` reports with an applied weight of ZERO for `resource`, which is
/// the control plane's own report of the zone out of rotation.
async fn zero_weight_zones(
    router: &smithy_server_runtime::MultiServiceRouter,
    resource: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        "GET",
        &format!(
            "/managedresources/{}",
            resource.replace(':', "%3A").replace('/', "%2F")
        ),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "GetManagedResource must be served for {resource}, got {status} body {body}"
    );
    let weights = body["appliedWeights"]
        .as_object()
        .unwrap_or_else(|| panic!("GetManagedResource must report appliedWeights: {body}"))
        .iter()
        .filter(|(_zone, weight)| weight.as_f64() == Some(0.0))
        .map(|(zone, _weight)| zone.clone())
        .collect::<Vec<String>>();
    weights
}

/// Plant one shift of `shift_type` in the store, which is the only way to put a shift ARC runs
/// ITSELF beside a customer-initiated one without driving a practice run's whole configuration.
fn plant_shift(
    engine: &Arc<engine::InMemoryEngine>,
    resource: &str,
    away_from: &str,
    shift_type: ShiftType,
) -> String {
    let now = SystemTime::now();
    let zonal_shift_id = new_zonal_shift_id();
    engine
        .state::<ZonalShiftStore>()
        .lock()
        .zonal_shifts
        .insert(
            zonal_shift_id.clone(),
            ZonalShift {
                zonal_shift_id: zonal_shift_id.clone(),
                resource_identifier: resource.to_string(),
                away_from: away_from.to_string(),
                start_time: now,
                expiry_time: now + Duration::from_secs(30 * 60),
                status: ZonalShiftStatus::Active,
                comment: "a shift ARC runs itself".to_string(),
                shift_type,
                practice_run_outcome: None,
            },
        );
    zonal_shift_id
}

/// Move a stored shift's expiry time into the past, which is what the clock does to it: no modeled
/// operation can, and nothing may be made to depend on how long a test run takes.
fn make_the_expiry_due(engine: &Arc<engine::InMemoryEngine>, zonal_shift_id: &str) {
    let state = engine.state::<ZonalShiftStore>();
    let mut store = state.lock();
    let shift = store
        .zonal_shifts
        .get_mut(zonal_shift_id)
        .unwrap_or_else(|| panic!("the shift {zonal_shift_id} is in the store"));
    shift.expiry_time = SystemTime::now() - Duration::from_secs(1);
}

/// RULE: the zone ARC answers as shifted away for a resource is the one its shift in effect moves
/// traffic away from, and a resource with no shift in effect has none.
#[tokio::test]
async fn the_zone_arc_answers_as_shifted_away_is_the_one_its_applied_shift_names() {
    let (router, engine) = emulator();
    let resources = seeded(&engine);
    assert!(
        resources.len() >= 2,
        "the store must seed at least two managed resources, got {}",
        resources.len()
    );
    let (resource, zones) = resources[0].clone();
    let (other_resource, other_zones) = resources[1].clone();
    assert!(
        zones.len() >= 2 && !other_zones.is_empty(),
        "the seeded resources must span several zones, got {zones:?} and {other_zones:?}"
    );

    // No shift has been started, which is where every resource starts.
    let answered = shifted_away(&engine, &resource);
    assert_eq!(
        answered,
        Vec::<String>::new(),
        "case \"no shift in effect\": expected no zone shifted away, got {answered:?}"
    );

    // Each of the resource's own zones, shifted away in turn and then cancelled.
    for away_from in &zones {
        let (status, started) = call(
            &router,
            "POST",
            "/zonalshifts",
            &start_body(&resource, away_from, EXPIRES_IN, "a shift of this suite"),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {away_from:?}: StartZonalShift must be served, got {status} body {started}"
        );
        let zonal_shift_id = started["zonalShiftId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {away_from:?}: no zonalShiftId in {started}"))
            .to_string();

        let answered = shifted_away(&engine, &resource);
        assert_eq!(
            answered,
            vec![away_from.clone()],
            "case \"a shift away from {away_from}\": expected that zone shifted away, got \
             {answered:?}"
        );
        // The control plane's own report of the same fact: the zone with weight 0.
        let zero = zero_weight_zones(&router, &resource).await;
        assert_eq!(
            zero, answered,
            "case \"a shift away from {away_from}\": expected the zone of weight 0 and the zone \
             answered as shifted away to be the same, got {zero:?} and {answered:?}"
        );
        // Another resource's answer is its own: a shift is in effect on the resource it names.
        let elsewhere = shifted_away(&engine, &other_resource);
        assert_eq!(
            elsewhere,
            Vec::<String>::new(),
            "case \"a shift away from {away_from}\": expected another resource to have no zone \
             shifted away, got {elsewhere:?}"
        );

        let (status, cancelled) = call(
            &router,
            "DELETE",
            &format!("/zonalshifts/{zonal_shift_id}"),
            "",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {away_from:?}: CancelZonalShift must be served, got {status} body {cancelled}"
        );
        let answered = shifted_away(&engine, &resource);
        assert_eq!(
            answered,
            Vec::<String>::new(),
            "case \"the shift away from {away_from} cancelled\": expected no zone shifted away, \
             got {answered:?}"
        );
        let zero = zero_weight_zones(&router, &resource).await;
        assert_eq!(
            zero,
            Vec::<String>::new(),
            "case \"the shift away from {away_from} cancelled\": expected no zone of weight 0, \
             got {zero:?}"
        );
    }
}

/// RULE: of several shifts in progress for one resource it is the one IN EFFECT whose zone is
/// answered — the lowest-precedence rank, "customer-initiated zonal shifts > autoshifts > practice
/// run zonal shifts" — and a shift whose expiry the clock has passed is in effect no longer,
/// whether or not anybody has called.
#[tokio::test]
async fn precedence_and_the_clock_decide_which_shift_s_zone_is_answered() {
    let (router, engine) = emulator();
    let (resource, zones) = seeded(&engine)[0].clone();
    assert!(
        zones.len() >= 2,
        "the seeded resource must span several zones, got {zones:?}"
    );
    // A shift ARC runs ITSELF, away from the second zone.
    let practice = plant_shift(&engine, &resource, &zones[1], ShiftType::PracticeRun);
    let answered = shifted_away(&engine, &resource);
    assert_eq!(
        answered,
        vec![zones[1].clone()],
        "case \"a practice run alone\": expected its own zone shifted away, got {answered:?}"
    );

    // A customer-initiated shift away from the FIRST zone takes precedence over it.
    let (status, started) = call(
        &router,
        "POST",
        "/zonalshifts",
        &start_body(&resource, &zones[0], EXPIRES_IN, "a shift of this suite"),
    )
    .await;
    assert_eq!(
        status, 201,
        "StartZonalShift must be served, got {status} body {started}"
    );
    let zonal_shift_id = started["zonalShiftId"]
        .as_str()
        .unwrap_or_else(|| panic!("no zonalShiftId in {started}"))
        .to_string();
    let answered = shifted_away(&engine, &resource);
    assert_eq!(
        answered,
        vec![zones[0].clone()],
        "case \"a customer-initiated shift beside a practice run\": expected the \
         customer-initiated shift's zone, got {answered:?}"
    );
    let zero = zero_weight_zones(&router, &resource).await;
    assert_eq!(
        zero, answered,
        "case \"a customer-initiated shift beside a practice run\": expected the zone of weight 0 \
         and the zone answered as shifted away to be the same, got {zero:?} and {answered:?}"
    );

    // The clock passes the customer-initiated shift's expiry: it is in effect no longer, and the
    // practice run beneath it is.
    make_the_expiry_due(&engine, &zonal_shift_id);
    let answered = shifted_away(&engine, &resource);
    assert_eq!(
        answered,
        vec![zones[1].clone()],
        "case \"the shift in effect expired\": expected the practice run's zone, got {answered:?}"
    );
    // Reading it changed nothing in the store: the shift is still ACTIVE there until an operation
    // of this service materialises the expiry the clock made due.
    let still_active = engine
        .state::<ZonalShiftStore>()
        .lock()
        .zonal_shifts
        .get(&zonal_shift_id)
        .map(|shift| shift.status);
    assert_eq!(
        still_active,
        Some(ZonalShiftStatus::Active),
        "case \"the shift in effect expired\": expected the read to change nothing in the store, \
         got {still_active:?}"
    );

    // And once the practice run is over too, nothing is shifted away.
    make_the_expiry_due(&engine, &practice);
    let answered = shifted_away(&engine, &resource);
    assert_eq!(
        answered,
        Vec::<String>::new(),
        "case \"every shift over\": expected no zone shifted away, got {answered:?}"
    );
}

/// RULE: the reading is made over the store rather than accumulated, so what it answers for a
/// resource is exactly the zone of the shift in effect at the instant it is asked — including the
/// instant a shift's expiry falls due.
///
/// Asserted against the store directly, at instants either side of a shift's expiry, which no call
/// of this service can place.
#[test]
fn the_reading_answers_the_shift_in_effect_at_the_instant_it_is_asked() {
    let engine = engine::InMemoryEngine::new();
    let resource = "arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/net/\
                    probe/0123456789abcdef";
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let expiry = start + Duration::from_secs(30 * 60);
    let state = engine.state::<ZonalShiftStore>();
    {
        let mut store = state.lock();
        store.zonal_shifts.insert(
            "probe-shift".to_string(),
            ZonalShift {
                zonal_shift_id: "probe-shift".to_string(),
                resource_identifier: resource.to_string(),
                away_from: "use1-az2".to_string(),
                start_time: start,
                expiry_time: expiry,
                status: ZonalShiftStatus::Active,
                comment: "a shift of this suite".to_string(),
                shift_type: ShiftType::ZonalShift,
                practice_run_outcome: None,
            },
        );
    }
    let store = state.lock();
    // (case, the instant the question is asked at, the zones answered)
    let rows: &[(&str, SystemTime, &[&str])] = &[
        ("the instant the shift started", start, &["use1-az2"]),
        (
            "a minute before the expiry",
            expiry - Duration::from_secs(60),
            &["use1-az2"],
        ),
        ("the instant the expiry falls due", expiry, &[]),
        ("a minute after it", expiry + Duration::from_secs(60), &[]),
    ];
    for (case, now, expected) in rows {
        let answered = shifted_zones_of(&store, resource, *now);
        let expected: Vec<String> = expected.iter().map(|zone| zone.to_string()).collect();
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
    }
    // A resource no shift of the store names has no zone shifted away at any instant.
    let answered = shifted_zones_of(&store, "arn:aws:elasticloadbalancing:::probe/other", start);
    assert_eq!(
        answered,
        Vec::<String>::new(),
        "case \"a resource no shift names\": expected no zone shifted away, got {answered:?}"
    );
}
