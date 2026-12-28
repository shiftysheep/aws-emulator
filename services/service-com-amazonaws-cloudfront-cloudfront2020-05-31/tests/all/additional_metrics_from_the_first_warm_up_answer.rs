// SPDX-License-Identifier: CC0-1.0

//! The gated `AWS/CloudFront` series as a client first MEETS them: the warm-up traffic a client
//! drives while it waits for its very first datapoint to appear.
//!
//! RULE: **every answer a distribution's edge serves is counted into that distribution's own
//! `AWS/CloudFront` series — dimensioned by its `DistributionId` beside `Region=Global` — from the
//! answer itself, so a client that has driven nothing but repeated reads of ONE object already
//! reads the DEFAULT series (`Requests`, the byte counters, the class error rates) whatever its
//! monitoring subscription says, and reads the ADDITIONAL series (`CacheHitRate`, `OriginLatency`
//! and the per-status-code rates) for exactly as long as that distribution's own subscription
//! carries `RealtimeMetricsSubscriptionConfig$RealtimeMetricsSubscriptionStatus` `Enabled` —
//! whatever the NUMBER of answers served so far.**
//!
//! Every sibling suite over these series drives a MIX of outcomes — a read, its repeat, a key the
//! origin does not hold and a method the behaviour refuses — before it reads anything, so none of
//! them says what a client sees once it has driven only the warm-up: the identical repeated read a
//! client issues at the address it was just handed, to find out whether the opt-in it bought has
//! taken effect at all. That is the comparison the opt-in is observable through: a client whose
//! first read of the gated series answers nothing cannot tell an opt-in that is not published from
//! one that is published but has nothing to report yet, so it cannot tell a withheld series from a
//! broken one either.
//!
//! The rows span what the rule generalises over: the COUNT of warm-up answers served before the
//! read — one answer, two, and a handful — crossed with the OPT-IN, a distribution carrying no
//! monitoring subscription at all beside one carrying a subscription for each value the modelled
//! enumerated type takes (`REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES`, which is where these rows'
//! flags come from rather than from a list restated here). Every distribution of the table fronts
//! the same private bucket under the same cache policy and is driven with the same kind of request,
//! so the only things that can differ between what two of them report are the count and the opt-in.
//!
//! No row states a hit, a sample count or a rate of its own: every expectation is derived from the
//! status and the `X-Cache` the edge answered each of that row's viewer requests with.

use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::edge_metrics;
use smithy_server_runtime::MultiServiceRouter;

// The readers, the viewer harness, the subscription call and the object-store origin the sibling
// suites already own: one definition of the statistics a series is read with, of the `ListMetrics`
// filter, of what the edge answered one viewer request with, and of the bucket a distribution
// fronts — so the suites over these series cannot drift apart.
use crate::additional_metrics_gating::{basic_statistics, datapoints, listed};
use crate::additional_metrics_opt_in_boundary::subscribe;
use crate::distribution_lifecycle::{awaited_deployment, call, API_VERSION};
use crate::edge_additional_metric_reconciliation::{viewed, Outcome};
use crate::edge_additional_metrics_over_an_s3_origin::{
    created, given_origin_access_control, given_origin_bucket, mounted, PRESENT_KEY,
};
use crate::edge_request_metrics::{held, now_secs};

/// The `RealtimeMetricsSubscriptionStatus` value that BUYS the additional series — "a flag that
/// indicates whether additional CloudWatch metrics are enabled for a given CloudFront
/// distribution". Asserted below to be one of the modelled values, so this suite cannot drive a
/// flag the model does not have.
const ENABLED: &str = "Enabled";

/// The percentile a dashboard watches a latency series at, named as `ExtendedStatistics` spells
/// one: the statistic form a client reads `OriginLatency` with, which is not one of the basic five.
const PERCENTILE: &str = "p90";

/// The message `NoSuchMonitoringSubscription` carries for a distribution carrying none: fixed
/// service text with no variable part.
const NO_SUCH_SUBSCRIPTION_MESSAGE: &str = "The monitoring subscription does not exist.";

/// How close a folded percentage has to be to the share it is a percentage of: both sides are
/// computed in floating point out of the same whole counts, so the slack only absorbs the last bit
/// of a division.
const TOLERANCE: f64 = 1e-9;

/// What one distribution of the table reads for its monitoring subscription while its warm-up is
/// served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptIn {
    /// It carries no monitoring subscription at all.
    Unsubscribed,
    /// It carries one whose `RealtimeMetricsSubscriptionStatus` reads this value.
    Subscribed(&'static str),
}

impl OptIn {
    /// Whether the additional series are bought while the opt-in reads this.
    fn publishes_additional(self) -> bool {
        self == OptIn::Subscribed(ENABLED)
    }

    /// A caller reference and a case name that say which distribution this is.
    fn slug(self) -> String {
        match self {
            OptIn::Unsubscribed => "unsubscribed".to_string(),
            OptIn::Subscribed(flag) => flag.to_ascii_lowercase(),
        }
    }
}

/// The opt-ins the table crosses every count with: no subscription at all, beside one carrying
/// each value the modelled enumerated type takes.
fn opt_ins() -> Vec<OptIn> {
    let mut table = vec![OptIn::Unsubscribed];
    table.extend(
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES
            .iter()
            .copied()
            .map(OptIn::Subscribed),
    );
    table
}

/// How many warm-up answers a row has served before it reads its series — the thing this suite
/// spans beside the opt-in.
fn counts() -> [usize; 3] {
    [1, 2, 5]
}

/// One distribution of the table, as the client that created it knows it, beside what its edge
/// answered its warm-up with.
struct Subject {
    opt_in: OptIn,
    count: usize,
    case: String,
    id: String,
    outcomes: Vec<Outcome>,
}

/// What the control plane reports the opt-in of one distribution as, which is half of what this
/// table varies.
async fn assert_opt_in_reads(router: &MultiServiceRouter, case: &str, id: &str, opt_in: OptIn) {
    let read = call(
        router,
        "GET",
        &format!("/{API_VERSION}/distributions/{id}/monitoring-subscription"),
        None,
        None,
    )
    .await;
    match opt_in {
        OptIn::Subscribed(flag) => {
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected HTTP 200 from GetMonitoringSubscription, got {}: {}",
                read.status, read.raw
            );
            assert_eq!(
                read.root().find_text("RealtimeMetricsSubscriptionStatus"),
                Some(flag),
                "case {case:?}: expected the opt-in to read {flag:?}, got {}",
                read.raw
            );
        }
        OptIn::Unsubscribed => {
            assert_eq!(
                read.status, 404,
                "case {case:?}: a distribution carrying no subscription is refused, got {}: {}",
                read.status, read.raw
            );
            assert_eq!(
                read.error_code(),
                "NoSuchMonitoringSubscription",
                "case {case:?}: expected NoSuchMonitoringSubscription, got {}",
                read.raw
            );
            assert_eq!(
                read.root().find_text("Message"),
                Some(NO_SUCH_SUBSCRIPTION_MESSAGE),
                "case {case:?}: expected the refusal to carry {NO_SUCH_SUBSCRIPTION_MESSAGE:?}, \
                 got {}",
                read.raw
            );
        }
    }
}

/// Assert that `metric` holds NOTHING for `id`: no datapoint at the basic statistics and none at
/// the percentile a dashboard reads a latency at.
async fn assert_withheld(router: &MultiServiceRouter, case: &str, id: &str, metric: &str, at: f64) {
    let basic = datapoints(router, case, id, metric, at, basic_statistics()).await;
    assert!(
        basic.is_empty(),
        "case {case:?} ({metric}): a distribution whose opt-in does not enable the additional \
         series publishes this one in no period, got {basic:?}"
    );
    let percentile = datapoints(
        router,
        case,
        id,
        metric,
        at,
        Value::String(PERCENTILE.to_string()),
    )
    .await;
    assert!(
        percentile.is_empty(),
        "case {case:?} ({metric}): a withheld series answers no {PERCENTILE} either, got \
         {percentile:?}"
    );
}

/// The `DomainName` `GetDistribution` reports for `id`: the address a viewer dials, read back from
/// the control plane rather than remembered, so the warm-up is driven at the name the distribution
/// publishes.
async fn published_domain(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let read = call(
        router,
        "GET",
        &format!("/{API_VERSION}/distribution/{id}"),
        None,
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected HTTP 200 from GetDistribution, got {}: {}",
        read.status, read.raw
    );
    read.root()
        .find_text("DomainName")
        .unwrap_or_else(|| panic!("case {case:?}: the distribution reports no DomainName"))
        .to_string()
}

#[tokio::test]
async fn the_warm_up_a_client_drives_already_fills_the_series_its_opt_in_buys() {
    // The flag this suite calls the buying one is a value of the modelled enumerated type.
    assert!(
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES.contains(&ENABLED),
        "expected {ENABLED:?} to be one of the modelled values, which are {:?}",
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES
    );

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let setup = mounted(&engine, false);
    let viewers = mounted(&engine, true);

    given_origin_bucket(&setup).await;
    let control = given_origin_access_control(&setup, "first-warm-up-answer").await;

    // Every distribution is created first and then awaited, so the suite waits for the CONDITION
    // each record reaches rather than for a span of the host's clock.
    let mut subjects: Vec<Subject> = Vec::new();
    for count in counts() {
        for opt_in in opt_ins() {
            let case = format!("{} answer(s), {}", count, opt_in.slug());
            let (id, _domain) = created(
                &setup,
                &case,
                &format!("first-warm-up-answer-{count}-{}", opt_in.slug()),
                &control,
            )
            .await;
            subjects.push(Subject {
                opt_in,
                count,
                case,
                id,
                outcomes: Vec::new(),
            });
        }
    }

    for subject in &subjects {
        awaited_deployment(&setup, &subject.case, &subject.id).await;
        if let OptIn::Subscribed(flag) = subject.opt_in {
            subscribe(&setup, &subject.case, &subject.id, flag).await;
        }
        assert_opt_in_reads(&setup, &subject.case, &subject.id, subject.opt_in).await;
    }

    // The warm-up itself: nothing but the same read, repeated this row's number of times, driven
    // at the name the distribution publishes.
    for subject in &mut subjects {
        let case = subject.case.clone();
        let domain = published_domain(&setup, &case, &subject.id).await;
        for repeat in 0..subject.count {
            let outcome = viewed(&viewers, "GET", &domain, &format!("/{PRESENT_KEY}")).await;
            assert_eq!(
                outcome.status, 200,
                "case {case:?}: expected the edge to serve the object on read {}, got {outcome:?}",
                repeat + 1
            );
            subject.outcomes.push(outcome);
        }
    }

    let at = now_secs();

    for subject in &subjects {
        let case = subject.case.as_str();
        let outcomes = &subject.outcomes;

        // What the warm-up says every series must hold, in the terms each series is defined in —
        // derived from the answers the edge reported, not from any one recorded run.
        let answers = outcomes.len() as f64;
        let client_errors = outcomes
            .iter()
            .filter(|outcome| (400..500).contains(&outcome.status))
            .count() as f64;
        let cacheable = outcomes.iter().filter(|outcome| outcome.cacheable()).count() as f64;
        let hits = outcomes
            .iter()
            .filter(|outcome| outcome.served_by_cache())
            .count() as f64;
        let origin_answered = outcomes
            .iter()
            .filter(|outcome| outcome.served_by_origin())
            .count() as f64;

        // The warm-up really is the shape this suite says it is: the object store answered the
        // first read, and the edge cache answered every repeat of it.
        assert_eq!(
            origin_answered, 1.0,
            "case {case:?}: an origin answers the first read of the object, got {outcomes:?}"
        );
        assert_eq!(
            hits,
            answers - 1.0,
            "case {case:?}: the edge cache answers every repeat of that read, got {outcomes:?}"
        );

        // The DEFAULT series answer whatever the opt-in says: this is what tells a client its
        // warm-up was served at all.
        let counted = held(
            &setup,
            case,
            &subject.id,
            edge_metrics::REQUESTS_METRIC,
            at,
        )
        .await;
        assert_eq!(
            counted.sum, answers,
            "case {case:?}: every answer the edge served is counted once ({answers}), got \
             {counted:?}"
        );
        let four_xx = held(
            &setup,
            case,
            &subject.id,
            edge_metrics::FOUR_XX_ERROR_RATE_METRIC,
            at,
        )
        .await;
        let expected_four_xx = 100.0 * client_errors / answers;
        assert!(
            (four_xx.average() - expected_four_xx).abs() < TOLERANCE,
            "case {case:?}: the default 4xx rate is the share of this warm-up answered 4xx \
             ({expected_four_xx}), got {four_xx:?}"
        );
        for metric in edge_metrics::DISTRIBUTION_METRICS {
            let series = listed(&setup, case, &subject.id, metric).await;
            assert_eq!(
                series.len(),
                1,
                "case {case:?} ({metric}): a default series is listed under this distribution and \
                 the Region it is reported for whatever the opt-in says, got {series:?}"
            );
        }

        // The ADDITIONAL series: nothing at all, in any period, for a distribution whose opt-in
        // does not enable them — however many answers it has served.
        if !subject.opt_in.publishes_additional() {
            for metric in edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS {
                assert_withheld(&setup, case, &subject.id, metric, at).await;
                let series = listed(&setup, case, &subject.id, metric).await;
                assert!(
                    series.is_empty(),
                    "case {case:?} ({metric}): a withheld series is listed for nothing, got \
                     {series:?}"
                );
            }
            continue;
        }

        // `CacheHitRate`: the share of the warm-up's CACHEABLE answers the edge cache produced —
        // 0 while the only answer served came from the origin, and a rate of the repeats after it.
        let hit_rate = held(
            &setup,
            case,
            &subject.id,
            edge_metrics::CACHE_HIT_RATE_METRIC,
            at,
        )
        .await;
        assert_eq!(
            hit_rate.samples, cacheable,
            "case {case:?}: the hit rate is observed by the {cacheable} cacheable answers of these \
             {answers}, got {hit_rate:?}"
        );
        let expected_hit_rate = 100.0 * hits / cacheable;
        assert!(
            (hit_rate.average() - expected_hit_rate).abs() < TOLERANCE,
            "case {case:?}: the edge cache produced {hits} of the {cacheable} cacheable answers, \
             so the rate is {expected_hit_rate}, got {hit_rate:?}"
        );

        // `OriginLatency`: one measured span per answer an ORIGIN produced, in milliseconds, and a
        // percentile over them — the statistic form a dashboard reads a latency at.
        let latency = held(
            &setup,
            case,
            &subject.id,
            edge_metrics::ORIGIN_LATENCY_METRIC,
            at,
        )
        .await;
        assert_eq!(
            latency.samples, origin_answered,
            "case {case:?}: an origin produced {origin_answered} of these {answers} answers, so \
             that many spans are published, got {latency:?}"
        );
        assert_eq!(
            latency.units,
            vec![edge_metrics::MILLISECONDS_UNIT.to_string()],
            "case {case:?}: an origin latency is a span of time, got {latency:?}"
        );
        let percentile = datapoints(
            &setup,
            case,
            &subject.id,
            edge_metrics::ORIGIN_LATENCY_METRIC,
            at,
            Value::String(PERCENTILE.to_string()),
        )
        .await;
        assert!(
            !percentile.is_empty(),
            "case {case:?}: the span the origin answer produced has a {PERCENTILE}, got \
             {percentile:?}"
        );
        for point in &percentile {
            let measured = point["ExtendedStatistics"][PERCENTILE].as_f64();
            assert!(
                measured.is_some_and(|span| span >= 0.0 && span.is_finite()),
                "case {case:?}: expected a measured {PERCENTILE} span, got {point:?}"
            );
            assert_eq!(
                point["Unit"].as_str(),
                Some(edge_metrics::MILLISECONDS_UNIT),
                "case {case:?}: an origin latency is a span of time, got {point:?}"
            );
        }

        // One series per status code CloudFront reports a rate of its own for, each the share of
        // the warm-up's answers that carried that status.
        for (code, metric) in edge_metrics::STATUS_ERROR_RATE_METRICS {
            let answered_with = outcomes
                .iter()
                .filter(|outcome| outcome.status == code)
                .count() as f64;
            let expected = 100.0 * answered_with / answers;
            let rate = held(&setup, case, &subject.id, metric, at).await;
            assert_eq!(
                rate.samples, answers,
                "case {case:?} ({metric}): every answer observes a per-status rate, got {rate:?}"
            );
            assert!(
                (rate.average() - expected).abs() < TOLERANCE,
                "case {case:?} ({metric}): {answered_with} of the {answers} answers carried {code}, \
                 so the rate is {expected}, got {rate:?}"
            );
        }

        // And what a client can LIST agrees with the gate: the series it reads is one it can find.
        for metric in edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS {
            let series = listed(&setup, case, &subject.id, metric).await;
            assert_eq!(
                series.len(),
                1,
                "case {case:?} ({metric}): an additional series this opt-in buys is listed under \
                 this distribution, got {series:?}"
            );
        }
    }
}
