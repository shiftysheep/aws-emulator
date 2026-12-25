// SPDX-License-Identifier: CC0-1.0

//! Starting a practice run for a resource a zonal shift already holds, driven end to end
//! over the wire.
//!
//! RULE: a practice run is the LOWEST-precedence shift ARC runs — "customer-initiated
//! zonal shifts > autoshifts > practice run zonal shifts"
//! (`ZonalShiftInResource$appliedStatus`) — so it is started only into a resource no zonal
//! shift is in progress for. A `StartPracticeRun` for a resource ANY active shift holds is
//! refused 409 `ConflictException` with the reason the model names for a resource that
//! already has one (`ZonalShiftAlreadyExists`), the one sentence ARC words that class with,
//! and the held shift in `ConflictException$zonalShiftId`; nothing is persisted by the
//! refusal, and once the shift that held the resource is over the same call succeeds.
//!
//! The rows differ along WHAT holds the resource — every kind of shift the store can hold:
//! one a customer started, one ARC's zonal autoshift runs, one an FIS experiment drives,
//! and an earlier practice run — each on a resource of its own, so one row's hold is not
//! another's.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_arczonalshift_percdataplane::state::{
    new_zonal_shift_id, ShiftType, ZonalShift, ZonalShiftStatus,
    ACTIVE_ZONAL_SHIFT_EXISTS_MESSAGE, ZONAL_SHIFT_ALREADY_EXISTS_REASON,
};
use service_com_amazonaws_arczonalshift_percdataplane::ComAmazonawsArczonalshiftPercdataplaneState as ZonalShiftStore;
use smithy_server_runtime::MultiServiceRouter;

use super::practice_run_start::{given_configuration, start_practice_run};
use super::registered_managed_resources::register;
use super::zonal_shift_lifecycle::{call, emulator, encoded, error_code, start_body};

/// The Availability Zones every resource this suite registers is deployed in.
const ZONES: &[&str] = &["use1-az1", "use1-az2"];

/// How long a planted shift still has to run, which is simply long enough that the sweep
/// over due expiries leaves it ACTIVE for the length of a case.
const PLANTED_SHIFT_REMAINING: Duration = Duration::from_secs(30 * 60);

/// What holds the resource in one row, and therefore how the row starts it and ends it.
#[derive(Clone, Copy)]
enum Holder {
    /// A customer-initiated zonal shift, started and canceled through the API.
    CustomerShift,
    /// An earlier practice run, started and canceled through the API.
    PracticeRun,
    /// A shift ARC itself runs, which no operation of this service starts: it is written
    /// into the store the way the store holds one, and ended there.
    Run(ShiftType),
}

impl Holder {
    /// The `shiftType` this holder's shift carries, which is what the row is a case of.
    fn shift_type(self) -> ShiftType {
        match self {
            Self::CustomerShift => ShiftType::ZonalShift,
            Self::PracticeRun => ShiftType::PracticeRun,
            Self::Run(shift_type) => shift_type,
        }
    }
}

/// The rows: one per kind of shift that can hold a resource.
fn rows() -> Vec<Holder> {
    vec![
        Holder::CustomerShift,
        Holder::Run(ShiftType::ZonalAutoshift),
        Holder::Run(ShiftType::FisExperiment),
        Holder::PracticeRun,
    ]
}

/// Register one resource of this suite's own with ARC and hold a practice run
/// configuration for it, which is the state every practice run starts from.
async fn given_resource(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    name: &str,
) -> String {
    let arn = format!(
        "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/net/{name}/0123456789abcdef"
    );
    register(engine, &arn, name, ZONES);
    given_configuration(router, &arn, &[]).await;
    arn
}

/// Write a shift of `shift_type` into the store the way the store holds one, for the kinds
/// of shift no operation of this service starts.
fn plant_shift(
    engine: &engine::InMemoryEngine,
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
                expiry_time: now + PLANTED_SHIFT_REMAINING,
                status: ZonalShiftStatus::Active,
                comment: "a shift ARC runs itself".to_string(),
                shift_type,
                practice_run_outcome: None,
            },
        );
    zonal_shift_id
}

/// Mark a planted shift over, the way the clock or a cancel would leave it.
fn end_planted_shift(engine: &engine::InMemoryEngine, zonal_shift_id: &str) {
    let state = engine.state::<ZonalShiftStore>();
    let mut store = state.lock();
    let shift = store
        .zonal_shifts
        .get_mut(zonal_shift_id)
        .unwrap_or_else(|| panic!("the planted shift {zonal_shift_id} is in the store"));
    shift.status = ZonalShiftStatus::Canceled;
}

/// Put `holder`'s shift in progress for `resource`, and answer the `zonalShiftId` it holds
/// the resource by.
async fn hold(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    resource: &str,
    holder: Holder,
) -> String {
    match holder {
        Holder::CustomerShift => {
            let (status, started) = call(
                router,
                "POST",
                "/zonalshifts",
                &start_body(resource, ZONES[0], "30m", "the shift that holds it"),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: setup, the customer shift must start, got {status} {started}"
            );
            started["zonalShiftId"].as_str().unwrap_or_default().to_string()
        }
        Holder::PracticeRun => {
            let (status, started) =
                start_practice_run(router, resource, ZONES[0], "the run that holds it").await;
            assert_eq!(
                status, 200,
                "case {case:?}: setup, the first practice run must start, got {status} {started}"
            );
            started["zonalShiftId"].as_str().unwrap_or_default().to_string()
        }
        Holder::Run(shift_type) => plant_shift(engine, resource, ZONES[0], shift_type),
    }
}

/// End the shift `holder` holds `resource` by, so the resource is held by nothing.
async fn release(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    holder: Holder,
    zonal_shift_id: &str,
) {
    let path = match holder {
        Holder::CustomerShift => format!("/zonalshifts/{zonal_shift_id}"),
        Holder::PracticeRun => format!("/practiceruns/{zonal_shift_id}"),
        Holder::Run(_) => {
            end_planted_shift(engine, zonal_shift_id);
            return;
        }
    };
    let (status, canceled) = call(router, "DELETE", &path, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup, the shift that held the resource must cancel, got {status} \
         {canceled}"
    );
}

/// Every shift `ListZonalShifts` reports for `resource`, in whatever status, as
/// `(zonalShiftId, shiftType, status)`.
async fn listed_shifts(
    router: &MultiServiceRouter,
    resource: &str,
) -> Vec<(String, String, String)> {
    let (status, body) = call(
        router,
        "GET",
        &format!("/zonalshifts?resourceIdentifier={}", encoded(resource)),
        "",
    )
    .await;
    assert_eq!(status, 200, "ListZonalShifts must answer, got {status} {body}");
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            (
                item["zonalShiftId"].as_str().unwrap_or_default().to_string(),
                item["shiftType"].as_str().unwrap_or_default().to_string(),
                item["status"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_practice_run_is_refused_while_any_shift_holds_the_resource() {
    let (router, engine) = emulator();
    for (index, holder) in rows().into_iter().enumerate() {
        let case = format!("held by a {}", holder.shift_type().as_wire());
        let resource = given_resource(&router, &engine, &format!("held-{index}")).await;
        let held = hold(&router, &engine, &case, &resource, holder).await;

        let (status, refused) =
            start_practice_run(&router, &resource, ZONES[1], "practice during a shift").await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status} {refused}"
        );
        assert_eq!(
            (
                error_code(&refused),
                refused["reason"].as_str().unwrap_or_default().to_string(),
                refused["zonalShiftId"].as_str().unwrap_or_default().to_string(),
                refused["message"].as_str().unwrap_or_default().to_string(),
            ),
            (
                "ConflictException".to_string(),
                ZONAL_SHIFT_ALREADY_EXISTS_REASON.to_string(),
                held.clone(),
                ACTIVE_ZONAL_SHIFT_EXISTS_MESSAGE.to_string(),
            ),
            "case {case:?}: expected the conflict naming the shift that holds the resource, \
             got {refused}"
        );

        // Nothing is persisted by the refusal: the resource still holds exactly the one
        // shift it was held by, in no other status and of no other type.
        let listed = listed_shifts(&router, &resource).await;
        assert_eq!(
            listed,
            vec![(
                held.clone(),
                holder.shift_type().as_wire().to_string(),
                "ACTIVE".to_string()
            )],
            "case {case:?}: the refusal must persist no shift, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn the_same_practice_run_starts_once_the_resource_is_free() {
    // The other side of the rule: what the refusal is about is the hold on the resource,
    // so the very same call succeeds once the shift that held it is over.
    let (router, engine) = emulator();
    for (index, holder) in rows().into_iter().enumerate() {
        let case = format!("released from a {}", holder.shift_type().as_wire());
        let resource = given_resource(&router, &engine, &format!("released-{index}")).await;
        let held = hold(&router, &engine, &case, &resource, holder).await;
        let (status, refused) =
            start_practice_run(&router, &resource, ZONES[1], "practice during a shift").await;
        assert_eq!(
            status, 409,
            "case {case:?}: setup, the hold must refuse the run, got {status} {refused}"
        );

        release(&router, &engine, &case, holder, &held).await;

        let (status, started) =
            start_practice_run(&router, &resource, ZONES[1], "practice once free").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the run to start once the resource is free, got {status} \
             {started}"
        );
        assert_eq!(
            (
                started["status"].as_str(),
                started["awayFrom"].as_str(),
                started["resourceIdentifier"].as_str(),
            ),
            (Some("ACTIVE"), Some(ZONES[1]), Some(resource.as_str())),
            "case {case:?}: expected an ACTIVE run away from the zone asked for, got {started}"
        );
        let run_id = started["zonalShiftId"].as_str().unwrap_or_default().to_string();
        let listed: Vec<(String, String, String)> = listed_shifts(&router, &resource)
            .await
            .into_iter()
            .filter(|(id, _, _)| *id == run_id)
            .collect();
        assert_eq!(
            listed,
            vec![(run_id, "PRACTICE_RUN".to_string(), "ACTIVE".to_string())],
            "case {case:?}: the run that started is read back as an ACTIVE practice run"
        );
    }
}

/// The holder kinds this suite covers are every `ShiftType` the store can hold, so a type
/// the model gains later arrives here rather than silently going untested.
#[test]
fn every_kind_of_shift_that_can_hold_a_resource_is_a_row() {
    let covered: Vec<&str> = rows()
        .into_iter()
        .map(|holder| holder.shift_type().as_wire())
        .collect();
    let declared = service_com_amazonaws_arczonalshift_percdataplane::ops::types::SHIFT_TYPE_VALUES;
    for shift_type in declared {
        assert!(
            covered.contains(shift_type),
            "case {shift_type:?}: every shift type must be a row, got {covered:?}"
        );
    }
}
