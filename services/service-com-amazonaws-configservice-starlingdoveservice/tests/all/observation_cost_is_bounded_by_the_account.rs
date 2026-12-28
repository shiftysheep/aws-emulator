// SPDX-License-Identifier: CC0-1.0

//! What ONE observation of a resource type COSTS, and what it therefore answers.
//!
//! The rule under test: **what a Config read costs is set by what the request is about and
//! not by how much the account holds.** The observation behind a report of a resource type
//! reads the LISTING of that type in full — so a resource that is new to Config's inventory
//! is read, and one that has gone away is seen to be gone — while the resources the
//! inventory already holds a configuration item for are RE-READ in turns, a bounded number
//! of them per observation
//! (`state::RESOURCES_REFRESHED_PER_OBSERVATION`). A resource whose turn an observation
//! does not take is spoken about and not read: its held item stands, and it is reported
//! neither as recorded again nor as gone.
//!
//! Why it matters: a resource's configuration item is read from the owning service one
//! resource at a time, so an observation that re-read every resource of a type would cost as
//! many reads as the account holds resources — and every report whose answer is read from
//! that observation would cost it again. In an account holding more than a handful of
//! resources, a read of Config's inventory then takes longer than the bound the request's own
//! observation is given, and the one resource a client has just created and is polling for is
//! the one the observation never reaches: Config answers that read without it, however long
//! the client waits.
//!
//! Two readings of the same rule are pinned here:
//!
//! * the PLAN an observation is performed under, over the store itself, as a table whose rows
//!   differ along how many resources of the type the inventory already holds — none, one,
//!   fewer than one observation re-reads, exactly that many, one more, and several times as
//!   many;
//! * the whole path, over Config and Amazon S3 mounted on one engine, where the account holds
//!   more buckets than one observation re-reads: a bucket created next is listed by the very
//!   NEXT read, every bucket already recorded is still listed beside it, and a bucket removed
//!   is reported gone.
//!
//! Nothing here asserts on elapsed time: the cost is asserted as what the plan READS and as
//! what the next read answers, and every wait polls the CONDITION under a generous deadline.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    service_state, ComAmazonawsConfigserviceStarlingdoveserviceState, DiscoveredResourceEntry,
    S3_BUCKET_RESOURCE_TYPE, RESOURCES_REFRESHED_PER_OBSERVATION,
};

use crate::config_recorded_resource_compliance::Emulator;

/// How long a poll waits for the recording the clock owes. A pass falls due a fraction of a
/// second after the call that makes it due, so this is many passes' worth of slack and not a
/// span any assertion depends on.
const RECORDED_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// One resource of `resource_type` as the inventory holds it: the item a previous
/// observation recorded for it.
fn held_item(resource_type: &str, resource_id: &str, at: SystemTime) -> DiscoveredResourceEntry {
    DiscoveredResourceEntry {
        resource_type: resource_type.to_string(),
        resource_id: resource_id.to_string(),
        resource_name: Some(resource_id.to_string()),
        configuration: Some(r#"{"state":"recorded"}"#.to_string()),
        first_recorded_at: Some(at),
        last_recorded_at: Some(at),
        ..DiscoveredResourceEntry::default()
    }
}

/// The ids of `held` resources of one type, in the inventory's own ordering.
fn held_ids(held: usize) -> Vec<String> {
    (0..held).map(|index| format!("held-{index:04}")).collect()
}

/// A store whose inventory already holds a configuration item for each of `ids`.
fn store_holding(
    engine: &Arc<engine::InMemoryEngine>,
    ids: &[String],
    at: SystemTime,
) -> ::engine::ServiceState<ComAmazonawsConfigserviceStarlingdoveserviceState> {
    let state = service_state(&**engine).expect("the test engine is the shared engine");
    {
        let mut store = state.lock();
        for resource_id in ids {
            store.discovered_resources.insert(
                (S3_BUCKET_RESOURCE_TYPE.to_string(), resource_id.clone()),
                held_item(S3_BUCKET_RESOURCE_TYPE, resource_id, at),
            );
        }
    }
    state
}

/// What one observation of the type re-reads of `ids`, under the plan the store hands out.
fn refreshed(
    store: &mut ComAmazonawsConfigserviceStarlingdoveserviceState,
    ids: &[String],
) -> BTreeSet<String> {
    let plan = store.plan_observation(S3_BUCKET_RESOURCE_TYPE, RESOURCES_REFRESHED_PER_OBSERVATION);
    ids.iter()
        .filter(|resource_id| plan.reads(resource_id))
        .cloned()
        .collect()
}

#[test]
fn one_observation_re_reads_a_bounded_number_of_the_resources_already_recorded() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    // The rows span what the rule generalises over: how many resources of the type the
    // inventory already holds, against the number one observation re-reads.
    let cases: [(&str, usize); 6] = [
        ("an account that has recorded nothing", 0),
        ("one resource recorded", 1),
        (
            "fewer than one observation re-reads",
            RESOURCES_REFRESHED_PER_OBSERVATION - 1,
        ),
        (
            "exactly what one observation re-reads",
            RESOURCES_REFRESHED_PER_OBSERVATION,
        ),
        (
            "one more than it re-reads",
            RESOURCES_REFRESHED_PER_OBSERVATION + 1,
        ),
        (
            "several times what it re-reads",
            RESOURCES_REFRESHED_PER_OBSERVATION * 3 + 7,
        ),
    ];

    for (case, held) in cases {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let ids = held_ids(held);
        let state = store_holding(&engine, &ids, at);
        let mut store = state.lock();

        // What one observation re-reads of the resources already recorded is bounded: at
        // most what an observation re-reads, and all of them where the account holds no
        // more than that.
        let first = refreshed(&mut store, &ids);
        let expected = held.min(RESOURCES_REFRESHED_PER_OBSERVATION);
        assert_eq!(
            first.len(),
            expected,
            "case {case:?}: one observation re-reads at most \
             {RESOURCES_REFRESHED_PER_OBSERVATION} of the {held} resources already recorded, \
             expected {expected}, got {}",
            first.len()
        );

        // A resource the inventory holds NO item for is read whatever the plan says about
        // the rest: it is the resource a client that has just created one is waiting for,
        // and there is no item to answer from.
        let plan = store
            .plan_observation(S3_BUCKET_RESOURCE_TYPE, RESOURCES_REFRESHED_PER_OBSERVATION);
        assert!(
            plan.reads("a-resource-no-item-is-held-for"),
            "case {case:?}: a resource the inventory holds no item for is read by every \
             observation"
        );

        // And the turns COME ROUND: every recorded resource is re-read within as many
        // observations as it takes to cover the type, so a change to any of them is
        // recorded rather than left for ever.
        let mut seen: BTreeSet<String> = first;
        let observations = held.div_ceil(RESOURCES_REFRESHED_PER_OBSERVATION.max(1)) + 1;
        for _ in 0..observations {
            seen.extend(refreshed(&mut store, &ids));
        }
        let missed: Vec<&String> = ids.iter().filter(|id| !seen.contains(*id)).collect();
        assert!(
            missed.is_empty(),
            "case {case:?}: every one of the {held} recorded resources is re-read within \
             {observations} further observations, got {} never re-read: {missed:?}",
            missed.len()
        );
    }
}

/// The ids `ListDiscoveredResources` reports for `resource_type`, through Config's own API.
async fn discovered(emulator: &Emulator, case: &str, resource_type: &str) -> Vec<String> {
    let answered = emulator
        .config(
            "ListDiscoveredResources",
            &json!({ "resourceType": resource_type }),
        )
        .await;
    answered["resourceIdentifiers"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected resourceIdentifiers in {answered}"))
        .iter()
        .filter_map(|identifier| identifier["resourceId"].as_str().map(ToString::to_string))
        .collect()
}

/// Poll the inventory of `resource_type` until every id in `want` is reported, and answer
/// what it then reported.
async fn await_discovered(
    emulator: &Emulator,
    case: &str,
    resource_type: &str,
    want: &[String],
) -> Vec<String> {
    let deadline = Instant::now() + RECORDED_DEADLINE;
    loop {
        let reported = discovered(emulator, case, resource_type).await;
        if want
            .iter()
            .all(|wanted| reported.iter().any(|id| id == wanted))
        {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the running recorder to have discovered {} resources, \
             last read {reported:?}",
            want.len()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

#[tokio::test]
async fn a_new_bucket_is_listed_by_the_next_read_whatever_the_account_already_holds() {
    let case = "an account holding more buckets than one observation re-reads";
    let emulator = Emulator::new();
    emulator.recording().await;

    // The account holds MORE buckets than one observation re-reads, every one of them
    // recorded: from here on, an observation of the type re-reads its turn's worth of them
    // and speaks about the rest without reading them.
    let held: Vec<String> = (0..RESOURCES_REFRESHED_PER_OBSERVATION + 5)
        .map(|index| format!("bounded-observation-{index:03}"))
        .collect();
    for bucket in &held {
        emulator.create_bucket(bucket, &[]).await;
    }
    await_discovered(&emulator, case, S3_BUCKET_RESOURCE_TYPE, &held).await;

    // The rule's own reading: a bucket created now is listed by the very NEXT read, however
    // many buckets the account already holds — the read's own observation reaches it,
    // because it is not spent re-reading every bucket already recorded.
    let newcomer = "bounded-observation-newcomer".to_string();
    emulator.create_bucket(&newcomer, &[]).await;
    let reported = discovered(&emulator, case, S3_BUCKET_RESOURCE_TYPE).await;
    assert!(
        reported.contains(&newcomer),
        "case {case:?}: expected the next read to list {newcomer:?}, got {reported:?}"
    );

    // And the buckets whose turn that observation did not take keep what the inventory
    // holds for them: they are still listed, because nothing read says they went away.
    let dropped: Vec<&String> = held.iter().filter(|id| !reported.contains(id)).collect();
    assert!(
        dropped.is_empty(),
        "case {case:?}: expected every bucket already recorded to be listed beside the new \
         one, got {} missing: {dropped:?}",
        dropped.len()
    );

    // A bucket that really went away IS reported gone, whether or not its turn came round:
    // what says so is the listing the observation reads in full, not the per-resource read.
    let case = "a bucket removed from an account holding many";
    let removed = held[0].clone();
    emulator.delete_bucket(&removed).await;
    let deadline = Instant::now() + RECORDED_DEADLINE;
    loop {
        let reported = discovered(&emulator, case, S3_BUCKET_RESOURCE_TYPE).await;
        if !reported.contains(&removed) {
            assert!(
                reported.contains(&newcomer),
                "case {case:?}: expected the buckets that remain to still be listed, got \
                 {reported:?}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {removed:?} to be reported gone once Amazon S3 no longer \
             lists it, last read {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}
