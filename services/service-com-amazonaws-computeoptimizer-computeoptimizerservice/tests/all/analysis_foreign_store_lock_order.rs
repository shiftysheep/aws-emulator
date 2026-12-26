// SPDX-License-Identifier: CC0-1.0

//! A recommendation reader that spans TWO other services' stores holds ONE of them at a time.
//!
//! The RULE under test, over the operation rather than over the sweep behind it: a read that needs
//! another service's inventory AND the metric store snapshots what it needs from the inventory
//! under that store's lock alone, releases it, and only then locks the metric store — so no two
//! stores are ever held at once and nothing can hold one while it waits for the other. It is the
//! same rule the lock-discipline suite beside this one asserts of THIS service's own store, read
//! over the two FOREIGN stores a volume recommendation is computed from.
//!
//! How it is observed: another caller holds the metric store, so the read reaches it and waits
//! there; while it waits, a probe takes and releases the Amazon EC2 inventory's lock again and
//! again. A read that held the inventory across its metric pass would block every one of those
//! acquisitions until it answered — which it cannot do while the metric store is held — so the
//! probe would never finish. The read then reports exactly what it reports with nothing held.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator_with_engine, make_analysis_due, opt_in};

/// How long a condition is waited for, and how often it is looked at: generous, because what is
/// waited for is a CONDITION and not a span of the clock.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How many times the probe takes and releases the Amazon EC2 inventory's lock while a read is
/// parked on the metric store: enough acquisitions, spaced [`POLL_INTERVAL`] apart, that a read
/// which held the inventory for its whole walk would block one of them.
const PROBE_ACQUISITIONS: usize = 20;

/// While `GetEBSVolumeRecommendations` is parked on the metric store this test holds, another
/// caller takes the Amazon EC2 inventory's lock as often as it likes, and the read answers the
/// same volumes once the metric store is released.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_volume_reader_holds_no_ec2_inventory_lock_while_it_reads_the_metric_store() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);
    let router = Arc::new(router);

    // The volumes the read reports, so the answer below is of a real analysis.
    let reported = recommended_volume_arns(&router).await;
    assert!(
        !reported.is_empty(),
        "the fixture must hold an analysed volume, got {reported:?}"
    );

    let observations = cloudwatch::state::service_state(&*engine).expect("the metric store");
    let inventory = ec2::state::service_state(&*engine).expect("the Amazon EC2 inventory");

    // The metric store, held by another caller until this test releases it: the read below reaches
    // it and waits there. Held on a thread of its own, which is what lets this test observe that it
    // IS held before the read starts.
    let (held_tx, held_rx) = ::std::sync::mpsc::channel::<()>();
    let (release_tx, release_rx) = ::std::sync::mpsc::channel::<()>();
    let holder = tokio::task::spawn_blocking(move || {
        let _observations = observations.lock();
        held_tx.send(()).expect("the test must still be waiting");
        let _ = release_rx.recv();
    });
    let until = Instant::now() + DEADLINE;
    while held_rx.try_recv().is_err() {
        assert!(
            Instant::now() < until,
            "the metric store must be held before the read starts"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let reader = tokio::spawn({
        let router = Arc::clone(&router);
        async move { recommended_volume_arns(&router).await }
    });

    // Another caller taking and releasing the Amazon EC2 inventory's lock while that read is in
    // flight. A read that held the inventory across its metric pass would block one of these
    // acquisitions until it answered, which it cannot do while the metric store is held, so the
    // probe would never finish.
    let probe = tokio::task::spawn_blocking(move || {
        for _ in 0..PROBE_ACQUISITIONS {
            {
                let _held = inventory.lock();
            }
            ::std::thread::sleep(POLL_INTERVAL);
        }
    });
    let until = Instant::now() + DEADLINE;
    while !probe.is_finished() {
        assert!(
            Instant::now() < until,
            "the Amazon EC2 inventory's lock was not free while a read waited for the metric \
             store: the probe could not take it"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    probe.await.expect("the probe must not panic");
    assert!(
        !reader.is_finished(),
        "the read must still be waiting for the metric store this test holds"
    );

    // Released: the read finishes, and reports the analysis it was computing.
    release_tx
        .send(())
        .expect("the holder must still be waiting");
    holder.await.expect("the holder must not panic");
    let answered = reader.await.expect("the read must not panic");
    assert_eq!(
        answered, reported,
        "the read parked on the metric store must answer the same volumes as one that was not, \
         got {answered:?} against {reported:?}"
    );
}

/// The volume ARNs `GetEBSVolumeRecommendations` reports, in the order it reports them.
async fn recommended_volume_arns(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "GetEBSVolumeRecommendations", json!({})).await;
    assert_eq!(status, 200, "the read must succeed, got {status}: {body}");
    body["volumeRecommendations"]
        .as_array()
        .expect("volumeRecommendations must be a list")
        .iter()
        .map(|recommendation| recommendation["volumeArn"].as_str().unwrap_or("").to_string())
        .collect()
}
