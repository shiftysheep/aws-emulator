// SPDX-License-Identifier: CC0-1.0

//! The monitoring-subscription gate on the additional `AWS/CloudFront` series, read off traffic a
//! viewer DIALS at the value a distribution published — served out of a PRIVATE Amazon S3 origin.
//!
//! RULE: **every answer a distribution's edge serves is counted into that distribution's own
//! `AWS/CloudFront` series — dimensioned by its `DistributionId` beside `Region=Global` — whatever
//! address the viewer reached it at and whatever origin produced the answer: the DEFAULT series
//! (`Requests`, the byte counters, the class error rates) for every distribution whatever its
//! monitoring subscription says, and the ADDITIONAL series (`CacheHitRate`, `OriginLatency` and
//! the per-status-code rates) for exactly as long as that distribution's own subscription carries
//! `RealtimeMetricsSubscriptionConfig$RealtimeMetricsSubscriptionStatus` `Enabled`.**
//!
//! What this suite adds to its siblings is the JOIN a client watching the opt-in actually makes.
//! The sibling suites over these series dispatch their viewer requests IN PROCESS, stating the
//! published name as a `Host` — which says nothing about whether the published value is an address
//! at all — and `published_domain_name_metric_boundary`, which does open a socket to it, serves its
//! viewers from an origin this service answers itself, so none of them can say that a client
//! holding nothing but the published `DomainName` of distributions over a PRIVATE bucket reads the
//! gate at all. Both halves have to hold at once: a published value nothing answers on leaves every
//! one of these series empty for a subscribed distribution, and a client then cannot tell a series
//! correctly WITHHELD from an opt-in that was never published — the comparison every dashboard and
//! alarm over the gated series rests on.
//!
//! The rows span what the rule generalises over: the OPT-IN — a distribution carrying no monitoring
//! subscription at all beside one carrying a subscription for each value the modelled enumerated
//! type takes (`REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES`, which is where these rows' flags come
//! from rather than from a list restated here) — crossed with HOW MANY answers were dialled at each
//! published value, a different number per row, so a series carrying another row's traffic cannot
//! pass. Every row fronts the SAME private bucket under the same managed cache policy, admitted by
//! ONE grant that names each of them by its own distribution ARN, so the only things that can
//! differ between what two of them report are the opt-in and the count.
//!
//! The one grant carries `s3:GetObject` and nothing on the bucket itself, the grant AWS's own
//! console writes for an origin access control, so a read of a key the bucket does not hold is
//! answered by the ORIGIN with an error of its own ("if you have the `s3:ListBucket` permission on
//! the bucket, Amazon S3 returns an HTTP status code 404 Not Found error. If you don't have the
//! `s3:ListBucket` permission, Amazon S3 returns an HTTP status code 403 Access Denied error",
//! `GetObject`'s own documentation) — one of the statuses the gated per-status rates are shares of.
//!
//! No row states a hit, a sample count or a rate of its own: every expectation is derived from the
//! status and the `X-Cache` the edge answered each dialled request with.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::edge_metrics;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

// The readers, the viewer's own socket client, the subscription call, the origin access control
// and the mount the sibling suites already own: one definition of a `GetMetricStatistics` read, of
// the `ListMetrics` filter, of what the edge answered one dialled request, and of the services this
// traffic needs on one engine — so the suites over these series cannot drift apart.
use crate::additional_metrics_gating::{basic_statistics, datapoints, listed};
use crate::additional_metrics_opt_in_boundary::subscribe;
use crate::dialled_edge_address_metrics::{count_of, outcome_of};
use crate::distribution_lifecycle::{
    awaited_deployment, call, is_published_edge_address, API_VERSION,
};
use crate::distribution_tags::tags_xml;
use crate::edge_additional_metric_reconciliation::Outcome;
use crate::edge_additional_metrics_over_an_s3_origin::{
    given_origin_access_control, mounted, ABSENT_KEY, PRESENT_KEY,
};
use crate::edge_request_metrics::{held, now_secs};
use crate::published_edge_address::dial_as;

/// The Region the origin bucket is created in, and so the Region an S3 origin's `DomainName`
/// addresses it at.
const REGION: &str = "us-east-1";

/// The service principal an origin access control makes CloudFront's origin request as, and so the
/// principal the origin bucket's policy grants the read to.
const CLOUDFRONT_PRINCIPAL: &str = "cloudfront.amazonaws.com";

/// The AWS-managed cache policy `Managed-CachingOptimized`, whose `DefaultTTL` is a day: a repeat
/// of an identical read under it is answered by the edge cache, which is what a hit rate is a rate
/// of.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The one private bucket every row fronts: what decides a row's series is its own opt-in and its
/// own traffic, so neither is confounded by a second origin.
const ORIGIN_BUCKET: &str = "dialled-published-metrics-origin";

/// The bytes the bucket holds at [`PRESENT_KEY`], so a 200 dialled at a published value can be
/// shown to carry what the private ORIGIN holds rather than a page CloudFront produced.
const PRESENT_BODY: &str = "the private object the dialled address served";

/// The `RealtimeMetricsSubscriptionStatus` value that BUYS the additional series — "a flag that
/// indicates whether additional CloudWatch metrics are enabled for a given CloudFront
/// distribution". Asserted below to be one of the modelled values, so this suite cannot drive a
/// flag the model does not have.
const ENABLED: &str = "Enabled";

/// The percentile a dashboard watches a latency series at, named as `ExtendedStatistics` spells
/// one: the statistic form a client reads `OriginLatency` with, and one a withheld series must
/// answer nothing at either.
const PERCENTILE: &str = "p90";

/// The message `NoSuchMonitoringSubscription` carries for a distribution carrying none: fixed
/// service text with no variable part.
const NO_SUCH_SUBSCRIPTION_MESSAGE: &str = "The monitoring subscription does not exist.";

/// The percentage ONE answer contributes to the rate of its own class or status: that answer was
/// wholly of it.
const WHOLE_PERCENT: f64 = 100.0;

/// The status the ORIGIN refuses a read of [`ABSENT_KEY`] with under this suite's grant, per
/// `GetObject`'s documented rule quoted in the module docs, and whose own rate is one of the gated
/// series.
const REFUSED_STATUS: u16 = 403;

/// How close a folded percentage has to be to the share it is a percentage of: both sides are
/// computed in floating point out of the same whole counts, so the slack only absorbs the last bit
/// of a division.
const TOLERANCE: f64 = 1e-9;

/// What one row reads for its monitoring subscription while its dialled traffic is served.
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

    /// A caller reference and a case name that say which row this is.
    fn slug(self) -> String {
        match self {
            OptIn::Unsubscribed => "unsubscribed".to_string(),
            OptIn::Subscribed(flag) => flag.to_ascii_lowercase(),
        }
    }
}

/// The rows: a distribution carrying no subscription at all, beside one carrying each value the
/// modelled enumerated type takes.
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

/// One row's distribution, as the client that created it knows it.
#[derive(Debug)]
struct Row {
    opt_in: OptIn,
    case: String,
    id: String,
    /// What the shared grant names this row by.
    arn: String,
    /// The value this distribution PUBLISHED as its `DomainName` — the only thing the viewer below
    /// is given to reach it.
    domain: String,
    /// How many repeats of the first read this row dials, so no two rows serve the same number of
    /// answers.
    repeats: usize,
}

/// One request the viewer dials at a published value: the method and the key it asks for.
struct Dialled {
    case: String,
    method: &'static str,
    key: &'static str,
}

/// The burst one row dials, in order: a read of the key the bucket holds, `repeats` repeats of it
/// (which the edge cache answers under this cache policy), and two reads of a key the bucket does
/// not hold, which the origin answers with an error of its own.
fn burst(repeats: usize) -> Vec<Dialled> {
    let mut driven = vec![Dialled {
        case: "the first read of the key the private bucket holds".to_string(),
        method: "GET",
        key: PRESENT_KEY,
    }];
    for repeat in 1..=repeats {
        driven.push(Dialled {
            case: format!("repeat {repeat} of that read"),
            method: "GET",
            key: PRESENT_KEY,
        });
    }
    for read in 1..=2 {
        driven.push(Dialled {
            case: format!("read {read} of the key the private bucket does not hold"),
            method: "GET",
            key: ABSENT_KEY,
        });
    }
    driven
}

/// The one policy of the origin bucket: `s3:GetObject` on its objects and nothing on the bucket
/// itself, granted to the CloudFront service principal and scoped by `AWS:SourceArn` to the
/// distributions that front it — a condition key's values are alternatives, so the one statement
/// admits the origin request of every row and of no other distribution.
fn grant(fronted_by: &[String]) -> String {
    let listed = fronted_by
        .iter()
        .map(|arn| format!("\"{arn}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\
         \"Sid\":\"AllowCloudFrontServicePrincipal\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{CLOUDFRONT_PRINCIPAL}\"}},\
         \"Action\":[\"s3:GetObject\"],\
         \"Resource\":[\"arn:aws:s3:::{ORIGIN_BUCKET}/*\"],\
         \"Condition\":{{\"StringEquals\":{{\"AWS:SourceArn\":[{listed}]}}}}}}]}}"
    )
}

/// Create the origin bucket and put [`PRESENT_BODY`] at [`PRESENT_KEY`] in it — through Amazon
/// S3's OWN API over the in-process callback, so the object the edge fetches is one a client really
/// put there. The POLICY is stored later, once the distributions that front it exist and their ARNs
/// are known.
async fn given_origin_bucket(setup: &MultiServiceRouter) {
    let callback = EmbeddedEmulator::from_router(setup.clone());
    let s3 = service_common::s3_client::s3_client(&callback, REGION);
    s3.create_bucket()
        .bucket(ORIGIN_BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("creating {ORIGIN_BUCKET} must succeed, got {error:?}"));
    s3.put_object()
        .bucket(ORIGIN_BUCKET)
        .key(PRESENT_KEY)
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            PRESENT_BODY.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("putting {ORIGIN_BUCKET}/{PRESENT_KEY} must succeed, got {error:?}")
        });
}

/// Store the one grant of the origin bucket, naming every distribution that fronts it.
async fn given_shared_grant(setup: &MultiServiceRouter, fronted_by: &[String]) {
    let document = grant(fronted_by);
    for arn in fronted_by {
        assert!(
            document.contains(arn.as_str()),
            "the one grant of {ORIGIN_BUCKET} must name every distribution that fronts it, got \
             {document}"
        );
    }
    let callback = EmbeddedEmulator::from_router(setup.clone());
    let s3 = service_common::s3_client::s3_client(&callback, REGION);
    s3.put_bucket_policy()
        .bucket(ORIGIN_BUCKET)
        .policy(document)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("the policy of {ORIGIN_BUCKET} must be stored, got {error:?}")
        });
}

/// The `DistributionConfig` every row serves through: the one private bucket as an S3 origin under
/// the origin access control `control`, and the caching policy a repeat is answered from the cache
/// under, with a default behaviour allowing only the reading methods.
fn config(caller_reference: &str, control: &str, comment: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>private-origin-bucket</Id>\
         <DomainName>{ORIGIN_BUCKET}.s3.{REGION}.amazonaws.com</DomainName>\
         <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
         <OriginAccessControlId>{control}</OriginAccessControlId>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>private-origin-bucket</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <AllowedMethods><Quantity>3</Quantity>\
         <Items><Method>GET</Method><Method>HEAD</Method><Method>OPTIONS</Method></Items>\
         <CachedMethods><Quantity>2</Quantity>\
         <Items><Method>GET</Method><Method>HEAD</Method></Items></CachedMethods>\
         </AllowedMethods>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{comment}</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    )
}

/// Create one row's distribution through `CreateDistributionWithTags` — the create a client that
/// labels its resources makes — and answer what it published: its id, its ARN (which the shared
/// grant names it by) and the `DomainName` its viewers dial.
async fn created(setup: &MultiServiceRouter, opt_in: OptIn, control: &str, repeats: usize) -> Row {
    let case = format!("dialled-{}", opt_in.slug());
    let document = config(
        &format!("dialled-published-metrics-{}", opt_in.slug()),
        control,
        &format!("additional metrics dialled at the published domain ({case})"),
    );
    let body = format!(
        "<DistributionConfigWithTags \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{document}{}\
         </DistributionConfigWithTags>",
        tags_xml(Some(&[(
            "owner".to_string(),
            Some("additional-metrics-dialled-at-the-published-domain".to_string()),
        )]))
    );
    let created = call(
        setup,
        "POST",
        &format!("/{API_VERSION}/distribution?WithTags"),
        Some(&body),
        None,
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateDistributionWithTags, got {}: {}",
        created.status, created.raw
    );
    let read = |member: &str| {
        created
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case:?}: the created distribution reports no {member}"))
            .to_string()
    };
    Row {
        opt_in,
        id: read("Id"),
        arn: read("ARN"),
        domain: read("DomainName"),
        case,
        repeats,
    }
}

/// Read the monitoring subscription of one row back through the control plane: the flag a
/// subscribed row carries, or the refusal a row carrying none answers.
async fn assert_opt_in_reads_back(setup: &MultiServiceRouter, row: &Row) {
    let case = row.case.as_str();
    let read = call(
        setup,
        "GET",
        &format!("/{API_VERSION}/distributions/{}/monitoring-subscription", row.id),
        None,
        None,
    )
    .await;
    match row.opt_in {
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

/// Assert that `metric` holds NOTHING for the distribution `id`: no datapoint at the basic
/// statistics, none at the percentile a dashboard reads a latency at, and no series listed at all.
async fn assert_withheld(setup: &MultiServiceRouter, case: &str, id: &str, metric: &str, at: f64) {
    let basic = datapoints(setup, case, id, metric, at, basic_statistics()).await;
    assert!(
        basic.is_empty(),
        "case {case:?} ({metric}): a distribution whose opt-in does not buy this series publishes \
         it in no minute, got {basic:?}"
    );
    let percentile = datapoints(
        setup,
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
    let series = listed(setup, case, id, metric).await;
    assert!(
        series.is_empty(),
        "case {case:?} ({metric}): a series nothing published is listed nowhere, got {series:?}"
    );
}

/// Dial one row's burst at the value its distribution published — a socket opened to that value,
/// stating it as the host it addressed, which is what a client handed that value does — and answer
/// what the edge served each request.
///
/// Every request of a burst asks for an OBJECT with a method the behaviour allows, so there is no
/// answer here CloudFront produced of its own accord: each one the edge cache did not hold came
/// back from the private origin, which is what the origin-latency series is published for.
async fn dialled(row: &Row) -> Vec<Outcome> {
    let mut served = Vec::new();
    for request in burst(row.repeats) {
        let raw = dial_as(
            &row.domain,
            request.method,
            &format!("/{}", request.key),
            &row.domain,
        )
        .await;
        let case = format!("{} / {}", row.case, request.case);
        let answer = outcome_of(&case, &raw);
        if request.key == PRESENT_KEY {
            // The bytes the published address served are the ones the PRIVATE bucket holds: the
            // grant really admitted this distribution's origin request rather than leaving
            // CloudFront to produce a page of its own.
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the private origin's object at {:?}, got {raw:?}",
                row.domain
            );
            assert!(
                raw.contains(PRESENT_BODY),
                "case {case:?}: a 200 dialled at {:?} carries the bytes the private origin holds, \
                 got {raw:?}",
                row.domain
            );
        } else {
            // A key the bucket does not hold is answered by the ORIGIN — with an error of its own,
            // under a grant carrying no `s3:ListBucket` — rather than by the edge cache.
            assert!(
                answer.status == REFUSED_STATUS && !answer.served_by_cache(),
                "case {case:?}: expected the origin's own refusal ({REFUSED_STATUS}) for a key it \
                 does not hold under a grant carrying no s3:ListBucket, got {answer:?}"
            );
        }
        served.push(answer);
    }
    served
}

/// A client holding nothing but the `DomainName` a distribution published reaches that
/// distribution's edge over a private origin, and the answers it was served are counted into that
/// distribution's own `AWS/CloudFront` series — the additional ones exactly while its own
/// monitoring subscription enables them.
#[tokio::test]
async fn traffic_dialled_at_the_published_domain_follows_that_distributions_own_opt_in() {
    // The flag this suite calls the buying one is a value of the modelled enumerated type.
    assert!(
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES.contains(&ENABLED),
        "expected {ENABLED:?} to be one of the modelled values, which are {:?}",
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES
    );

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let setup = mounted(&engine, false);

    given_origin_bucket(&setup).await;
    let control = given_origin_access_control(&setup, "dialled-published-metrics").await;

    // Every row's distribution is created BEFORE the bucket's policy, because the grant names them:
    // a client writing it has their ARNs in hand. They are created together, so the propagation the
    // clock owes them is waited out once for all of them.
    let mut rows: Vec<Row> = Vec::new();
    for (index, opt_in) in opt_ins().into_iter().enumerate() {
        rows.push(created(&setup, opt_in, &control, index + 1).await);
    }
    let fronted_by: Vec<String> = rows.iter().map(|row| row.arn.clone()).collect();
    given_shared_grant(&setup, &fronted_by).await;

    // What each row published is an address a client here can dial — a host carrying the port it
    // answers on and nothing else — and no two distributions published the same one.
    let mut published: BTreeSet<String> = BTreeSet::new();
    for row in &rows {
        assert!(
            is_published_edge_address(&row.domain),
            "case {:?}: expected an address this emulator answers on (host:port), got {:?}",
            row.case,
            row.domain
        );
        assert!(
            published.insert(row.domain.clone()),
            "case {:?}: the address {:?} was already published by another distribution",
            row.case,
            row.domain
        );
    }

    for row in &rows {
        awaited_deployment(&setup, &row.case, &row.id).await;
        if let OptIn::Subscribed(flag) = row.opt_in {
            subscribe(&setup, &row.case, &row.id, flag).await;
        }
        assert_opt_in_reads_back(&setup, row).await;
    }

    for row in &rows {
        let case = row.case.as_str();
        // The instant THIS row's traffic is served at, which is what its own series are read
        // against: a row's datapoints are read in the window around its own traffic rather than
        // around the first row's, so a slow host cannot move them out of it.
        let at = now_secs();
        let served = dialled(row).await;
        let answers = count_of(&served, |_| true);
        let cacheable = count_of(&served, Outcome::cacheable);
        let from_cache = count_of(&served, Outcome::served_by_cache);
        // Every answer the edge cache did not hold came back from the private origin: this burst
        // asks only for objects, with methods the behaviour allows, so CloudFront answered none of
        // them of its own accord.
        let from_origin = answers - from_cache;
        let client_errors = count_of(&served, |answer| (400..500).contains(&answer.status));

        // The burst really exercised the classes the gated series measure: the private bucket
        // answered a read, the edge cache answered its repeats, and the absent key was answered
        // with an error of the origin's own.
        assert!(
            from_cache > 0.0 && from_origin > 0.0 && client_errors > 0.0,
            "case {case:?}: this burst must span a cache hit, an origin answer and an error, got \
             {served:?}"
        );

        // The DEFAULT series are filled by the traffic the published value served, whatever the
        // opt-in says: they are what tells a client the value served at all. The count is this
        // row's own, so a series carrying another row's traffic fails here.
        let counted = held(&setup, case, &row.id, edge_metrics::REQUESTS_METRIC, at).await;
        assert_eq!(
            counted.sum, answers,
            "case {case:?}: every answer dialled at the published value is counted once against \
             the distribution that published it ({answers}), got {counted:?} for {served:?}"
        );
        let four_xx = held(
            &setup,
            case,
            &row.id,
            edge_metrics::FOUR_XX_ERROR_RATE_METRIC,
            at,
        )
        .await;
        let expected_four_xx = WHOLE_PERCENT * client_errors / answers;
        assert!(
            (four_xx.average() - expected_four_xx).abs() < TOLERANCE,
            "case {case:?}: the default 4xx rate is the share of this burst answered 4xx \
             ({expected_four_xx}), got {four_xx:?} for {served:?}"
        );
        for metric in edge_metrics::DISTRIBUTION_METRICS {
            let series = listed(&setup, case, &row.id, metric).await;
            assert_eq!(
                series.len(),
                1,
                "case {case:?} ({metric}): a default series is listed under this distribution and \
                 the Region it is reported for whatever the opt-in says, got {series:?}"
            );
        }

        // The ADDITIONAL series: nothing at all for a row whose opt-in does not buy them, though
        // the grant admits its origin requests exactly as it admits its siblings'.
        if !row.opt_in.publishes_additional() {
            for metric in edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS {
                assert_withheld(&setup, case, &row.id, metric, at).await;
            }
            continue;
        }

        // `CacheHitRate`: the share of this row's CACHEABLE answers the edge cache produced.
        let hit_rate = held(
            &setup,
            case,
            &row.id,
            edge_metrics::CACHE_HIT_RATE_METRIC,
            at,
        )
        .await;
        assert_eq!(
            hit_rate.samples, cacheable,
            "case {case:?}: the hit rate is observed by the {cacheable} cacheable answers of these \
             {answers}, got {hit_rate:?} for {served:?}"
        );
        let expected_hit_rate = WHOLE_PERCENT * from_cache / cacheable;
        assert!(
            (hit_rate.average() - expected_hit_rate).abs() < TOLERANCE,
            "case {case:?}: the edge cache produced {from_cache} of the {cacheable} cacheable \
             answers, so the rate is {expected_hit_rate}, got {hit_rate:?}"
        );

        // `OriginLatency`: one measured span per answer the private ORIGIN produced, in
        // milliseconds, and a percentile over them.
        let latency = held(
            &setup,
            case,
            &row.id,
            edge_metrics::ORIGIN_LATENCY_METRIC,
            at,
        )
        .await;
        assert_eq!(
            latency.samples, from_origin,
            "case {case:?}: the private bucket produced {from_origin} of these {answers} answers, \
             so that many spans are published, got {latency:?}"
        );
        assert_eq!(
            latency.units,
            vec![edge_metrics::MILLISECONDS_UNIT.to_string()],
            "case {case:?}: an origin latency is a span of time, got {latency:?}"
        );
        let percentile = datapoints(
            &setup,
            case,
            &row.id,
            edge_metrics::ORIGIN_LATENCY_METRIC,
            at,
            Value::String(PERCENTILE.to_string()),
        )
        .await;
        assert!(
            !percentile.is_empty(),
            "case {case:?}: the spans the origin answers produced have a {PERCENTILE}, got \
             {percentile:?}"
        );
        for point in &percentile {
            let measured = point["ExtendedStatistics"][PERCENTILE].as_f64();
            assert!(
                measured.is_some_and(|span| span >= 0.0 && span.is_finite()),
                "case {case:?}: expected a measured {PERCENTILE} span, got {point:?}"
            );
        }

        // One series per status code CloudFront reports a rate of its own for, each the share of
        // this row's answers that carried that status — the error the `s3:GetObject`-only grant
        // leaves an absent key among them — read for the codes the answers carried and for the
        // codes they did not.
        for (code, metric) in edge_metrics::STATUS_ERROR_RATE_METRICS {
            let answered_with = count_of(&served, |answer| answer.status == code);
            let expected = WHOLE_PERCENT * answered_with / answers;
            let rate = held(&setup, case, &row.id, metric, at).await;
            assert_eq!(
                rate.samples, answers,
                "case {case:?} ({metric}): every answer observes a per-status rate, got {rate:?}"
            );
            assert!(
                (rate.average() - expected).abs() < TOLERANCE,
                "case {case:?} ({metric}): {answered_with} of the {answers} answers carried {code}, \
                 so the rate is {expected}, got {rate:?} for {served:?}"
            );
        }

        // What a client can LIST agrees with what it can read, series by series.
        for metric in edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS {
            let series = listed(&setup, case, &row.id, metric).await;
            assert_eq!(
                series.len(),
                1,
                "case {case:?} ({metric}): a published series is listed once, got {series:?}"
            );
        }
    }
}
