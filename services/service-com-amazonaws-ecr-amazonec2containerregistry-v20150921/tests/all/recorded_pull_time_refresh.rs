// SPDX-License-Identifier: CC0-1.0

//! When a pull's `lastRecordedPullTime` becomes observable, end to end over the wire.
//!
//! The RULE asserted below: **a pull over the registry endpoint records the image's
//! `lastRecordedPullTime` ASYNCHRONOUSLY — the member is still absent on a `DescribeImages`
//! taken immediately after the pull, appears on a later read once the refresh the pull left
//! owed has fallen due, and carries the instant of the PULL rather than of the read that
//! surfaced it.** A `HEAD` of the same address transfers no image and so leaves no refresh
//! owed at all.
//!
//! The reads differ along what the rule generalises over: the method the client uses (`GET`,
//! which is the pull, and `HEAD`, which is the existence probe), how many pulls were made
//! (one, and a second one after it), and whether the image was pulled at all.
//!
//! Nothing here waits for a span of wall clock: a repository pulled AFTER the one under test
//! is the witness that the interval has passed, since its own refresh cannot fall due before
//! the earlier one's — so the suite waits for that condition and then reads the member.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::{
    fetch, given_credential, last_recorded_pull_time, recorded_pull_time_once_due,
};
use crate::registry_v2_pull_authorization::given_image;
use crate::wire::emulator;

/// Epoch seconds now, as `ImageDetail$lastRecordedPullTime` is reported in.
fn epoch_seconds() -> f64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// Read `/v2/<repository>/manifests/v1` with `method`, asserting it is served.
async fn read_manifest(
    router: &MultiServiceRouter,
    case: &str,
    credential: &str,
    repository: &str,
    method: &str,
) {
    let answered = fetch(
        router,
        method,
        &format!("/v2/{repository}/manifests/v1"),
        Some(credential),
        None,
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the {method} of the stored manifest must be served, got {} with {:?}",
        answered.status, answered.body
    );
}

#[tokio::test]
async fn a_pull_time_is_recorded_after_the_pull_rather_than_on_its_request() {
    let router = emulator();
    let credential = given_credential(&router).await;

    // (case, repository, how the client reads the manifest, how many times, whether a pull
    // time is recorded at all)
    let rows: &[(&str, &str, &str, usize, bool)] = &[
        ("one pull", "pull-time-once", "GET", 1, true),
        ("a second pull", "pull-time-twice", "GET", 2, true),
        ("probed with HEAD only", "pull-time-probed", "HEAD", 2, false),
        ("never read at all", "pull-time-untouched", "GET", 0, false),
    ];

    for (case, repository, method, reads, records) in rows {
        given_image(&router, case, repository, "v1").await;
        assert_eq!(
            last_recorded_pull_time(&router, repository).await,
            Value::Null,
            "case {case:?}: a freshly pushed image has been pulled by nobody, so it reports no \
             pull time"
        );

        // The instant the LAST read is made at, which is what a recorded pull time has to be
        // — and not the instant of the read that surfaces it.
        let mut pulled_at = 0.0;
        for _ in 0..*reads {
            pulled_at = epoch_seconds();
            read_manifest(&router, case, &credential, repository, method).await;
        }

        // Straight after the pull the record is not there yet: the refresh is the clock's,
        // not the request's.
        assert_eq!(
            last_recorded_pull_time(&router, repository).await,
            Value::Null,
            "case {case:?}: the pull time must not be written on the request path"
        );
        let read_at = epoch_seconds();

        // The witness: a repository pulled AFTER this one, whose own refresh therefore falls
        // due no earlier. Waiting for it to surface is waiting for the interval to pass.
        let witness = format!("{repository}-witness");
        given_image(&router, case, &witness, "v1").await;
        read_manifest(&router, case, &credential, &witness, "GET").await;
        let witnessed = recorded_pull_time_once_due(&router, &witness).await;
        assert!(
            witnessed.as_f64().is_some(),
            "case {case:?}: the witness pull must surface a pull time, got {witnessed:?}"
        );

        let recorded = last_recorded_pull_time(&router, repository).await;
        if !*records {
            assert_eq!(
                recorded,
                Value::Null,
                "case {case:?}: nothing this read did records a pull time, even once the \
                 interval has passed, got {recorded:?}"
            );
            continue;
        }
        let Some(seconds) = recorded.as_f64() else {
            panic!("case {case:?}: expected a recorded pull time once the refresh fell due, got {recorded:?}");
        };
        // The instant recorded is the PULL's: at or after the moment the last read was made,
        // and at or before the moment the first read that did not see it was taken.
        assert!(
            seconds >= pulled_at - 1.0,
            "case {case:?}: expected the pull's own instant ({pulled_at}), got {seconds}"
        );
        assert!(
            seconds <= read_at,
            "case {case:?}: the record must carry the instant of the pull, not of the read \
             that surfaced it ({read_at}), got {seconds}"
        );
    }
}
