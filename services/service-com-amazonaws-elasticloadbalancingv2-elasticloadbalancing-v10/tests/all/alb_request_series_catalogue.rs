// SPDX-License-Identifier: CC0-1.0

//! How a client DISCOVERS what it can chart, alarm or scale an Application Load Balancer on:
//! CloudWatch's own catalogue of the series that load balancer's traffic fed.
//!
//! The rule under test: **a request an Application Load Balancer forwards to a target is metered
//! into the Application family's own namespace as the request is answered, so every CloudWatch
//! reader of that store finds those series — the catalogue (`ListMetrics`) reports a series under
//! the load balancer's own dimension, and under the `TargetGroup` + `LoadBalancer` pair of the
//! group that answered, exactly when a request gave that series a value, and reports none for a
//! series no request fed, for a group that answered nothing, or before any traffic at all; and
//! the per-period reader answers datapoints for every series the catalogue reports.**
//!
//! That is the difference a client cannot otherwise tell apart. A series missing from the
//! catalogue while its datapoints exist, or catalogued while nothing measured it, leaves a
//! latency alarm in `INSUFFICIENT_DATA` with nothing to say whether the load balancer published
//! nothing or carried no traffic.
//!
//! The grounds. `ListMetrics` "[l]ist[s] the specified metrics", narrowed by `Namespace` ("[o]nly
//! the namespace that matches exactly will be returned"), by `MetricName` ("[o]nly the metrics
//! with names that match exactly") and by `Dimensions` ("[i]f you specify one dimension name and
//! a metric has that dimension and also other dimensions, it will be returned"), and it "doesn't
//! return information about metrics if those metrics haven't reported data in the past two
//! weeks"; `RecentlyActive` with its one value `PT3H` narrows it to "only metrics that have had
//! data points published in the past three hours"
//! (`smithy_query(query="operation",operation="ListMetrics",model_path="services/\
//! service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/\
//! com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`). So a catalogue entry means
//! one thing: a datapoint was published for that identity. `TargetResponseTime` is "the time
//! elapsed, in seconds, after the request leaves the load balancer until a response from the
//! target is received", of the Application Load Balancer's own namespace, dimensioned by the load
//! balancer (`app/<name>/<id>` — the suffix of its ARN, not the ARN) and, for what one group's
//! targets did, by that group beside it (`targetgroup/<name>/<id>`).
//!
//! What this suite adds beside its siblings. `alb_request_metrics` pins which series one request
//! FEEDS by reading the store those datapoints live in; `alb_target_response_time_statistics` and
//! `alb_target_response_time_metric_data` read the timing series through the two per-period
//! readers. None of them asks CloudWatch what series the load balancer has — the DISCOVERY call a
//! dashboard, a metric-math expression and a target-tracking policy all make before they can read
//! anything — so nothing yet holds the catalogue and the per-period readers to one store: a
//! load balancer whose datapoints exist but whose identities the catalogue never reports is
//! unwatchable in exactly the way a load balancer that published nothing is.
//!
//! The rows differ along what the rule generalises over: the SERIES catalogued (the request
//! counter, the timing series, each target-generated class count, each load-balancer-generated
//! class and status count, the two terminating-action counters, the connection error and the two
//! a `lambda` target group carries — including classes and statuses this run's traffic never
//! produced), the resource it is catalogued ABOUT (the load balancer alone, the group that
//! answered, a group of the same load balancer that answered nothing), the FILTER the discovery
//! call carries (namespace and dimension, narrowed by metric name, narrowed to recently
//! published, and keyed by the load balancer's ARN rather than by its dimension value) and what
//! the request that fed the series did (a success the target answered, its own `404`, its own
//! `500`, and a request the listener answered itself so no target was called).
//!
//! The server behind the registration is published where the service that RUNS a workload
//! publishes one (`service_common::served_http_addresses`), every request is written on a REAL
//! connection to the authority the load balancer published, and every figure is read back through
//! CloudWatch's own API on the shared engine. Nothing is timed by the wall clock: the clock-owed
//! moves are placed or polled for, every wait looks for its CONDITION under one generous
//! deadline, and no assertion is made on how long anything took.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::service_common::served_http_addresses::{AddressAnswer, ServedAddresses, ServesHttp};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{
    add_rule, create_listener, create_load_balancer, forward_to, health_reaching, ip_target_group,
    path_pattern, register_address, seed_workload_interface, settle, WORKLOAD_ADDRESS,
    WORKLOAD_VPC,
};
use crate::alb_lambda_target_published_address::exchange;
use crate::alb_target_metric_rate_alarms::{
    cloudwatch_ok, emulator, load_balancer_dimension, now_secs, target_group_dimension,
    APPLICATION_NAMESPACE, LOAD_BALANCER_DIMENSION, PERIOD, PERIOD_SECS, TARGET_GROUP_DIMENSION,
    TOLERANCE,
};

/// Every series of the REQUEST family an Application Load Balancer publishes, written out here
/// rather than read off the implementation, so a series the publisher spells wrong cannot make
/// this suite pass: the request counter, the timing series, the two terminating-action counters,
/// the load-balancer-generated class and status counters, the target-generated class counters,
/// the connection error and the two a `lambda` target group carries. From Elastic Load
/// Balancing's own CloudWatch metric reference for the Application Load Balancer family, the same
/// catalogue `alb_request_metrics` windows.
///
/// The catalogue of the namespace is narrowed to these before it is asserted on, because the same
/// namespace also holds the HOST COUNTS a load balancer publishes for its target groups off a
/// clock rather than off a request — which is another suite's rule, not this one's.
const REQUEST_SERIES: [&str; 18] = [
    "RequestCount",
    "TargetResponseTime",
    "HTTP_Fixed_Response_Count",
    "HTTP_Redirect_Count",
    "HTTPCode_ELB_3XX_Count",
    "HTTPCode_ELB_4XX_Count",
    "HTTPCode_ELB_5XX_Count",
    "HTTPCode_ELB_500_Count",
    "HTTPCode_ELB_502_Count",
    "HTTPCode_ELB_503_Count",
    "HTTPCode_ELB_504_Count",
    "HTTPCode_Target_2XX_Count",
    "HTTPCode_Target_3XX_Count",
    "HTTPCode_Target_4XX_Count",
    "HTTPCode_Target_5XX_Count",
    "TargetConnectionErrorCount",
    "LambdaUserError",
    "LambdaInternalError",
];

/// The timing series this suite also reads per period, and the unit it is published in.
const TARGET_RESPONSE_TIME: &str = "TargetResponseTime";
const SECONDS_UNIT: &str = "Seconds";

/// `RecentlyActive`'s one value: "only metrics that have had data points published in the past
/// three hours" (`ListMetricsInput$RecentlyActive`).
const RECENTLY_ACTIVE: &str = "PT3H";

/// The load balancer, the `ip` target group its one `forward` rule reaches, and a second group of
/// the same load balancer no rule reaches at all.
const LOAD_BALANCER: &str = "alb-series-catalogued";
const SERVING_GROUP: &str = "alb-series-served";
const IDLE_GROUP: &str = "alb-series-idle";

/// The port the registration receives traffic on, which is the port the workload's server is
/// published at.
const TARGET_PORT: i32 = 80;

/// The pattern the one `forward` rule matches, and the paths the traffic asks for: the page the
/// workload serves, a path it holds nothing at, one it fails, and one no rule matches at all.
const SERVED_PATTERN: &str = "/catalogued/*";
const SERVED_PATH: &str = "/catalogued/page";
const MISSING_PATH: &str = "/catalogued/missing";
const BROKEN_PATH: &str = "/catalogued/broken";
const UNMATCHED_PATH: &str = "/nothing-matches-this";

/// How the workload's own server answers: the LAST segment of the path asks for the status, and
/// anything else — the `/` of the load balancer's own health check among it — is a success, so
/// the registration is one the load balancer sends requests to.
const MISSING_SEGMENT: &str = "missing";
const BROKEN_SEGMENT: &str = "broken";

/// The state a registration the load balancer may send requests to reads
/// (`TargetHealthStateEnum`), which the run waits for before it dials anything.
const HEALTHY: &str = "healthy";

/// How long a wait gives the condition it looks for, and how long between two looks. Generous on
/// purpose: everything waited for happens in this process, the deadline is only here so a failure
/// is a failure rather than a hang, and nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);

/// One `(metric name, dimension set)` identity, as the catalogue reports it: the dimensions
/// ordered by name, so one identity has one rendering.
type Identity = (String, Vec<(String, String)>);

/// Every identity one discovery call reported, narrowed to the request family.
type Catalogue = BTreeSet<Identity>;

/// The server the workload behind the registered address listens with, published exactly where
/// the service running such a workload publishes one.
#[derive(Debug)]
struct Workload;

impl ServesHttp for Workload {
    fn serve(&self, _method: &str, path: &str) -> Option<AddressAnswer> {
        let status = match path.rsplit('/').next().unwrap_or_default() {
            MISSING_SEGMENT => 404,
            BROKEN_SEGMENT => 500,
            _ => 200,
        };
        Some(AddressAnswer {
            status,
            content_type: Some("text/plain".to_string()),
            body: format!("served-by-the-workload-with-{status}").into_bytes(),
        })
    }
}

/// One batch of client traffic: the document it asks for, the status every request of it is
/// answered with, and how many requests it drives.
struct Batch {
    case: &'static str,
    path: &'static str,
    status: u16,
    requests: usize,
}

/// The traffic, in the order it is sent: two successes the target answered, one path it holds
/// nothing at, one it fails with a server error of its own, and two requests no rule matches,
/// which the listener's own default action answers — so a target was called for four of the six.
const TRAFFIC: &[Batch] = &[
    Batch {
        case: "two requests the target answered with a success",
        path: SERVED_PATH,
        status: 200,
        requests: 2,
    },
    Batch {
        case: "a path the target holds nothing at, which it answers itself",
        path: MISSING_PATH,
        status: 404,
        requests: 1,
    },
    Batch {
        case: "a request the target fails with a server error of its own",
        path: BROKEN_PATH,
        status: 500,
        requests: 1,
    },
    Batch {
        case: "two requests no rule matches, answered by the listener's own default action",
        path: UNMATCHED_PATH,
        status: 404,
        requests: 2,
    },
];

/// How many requests of [`TRAFFIC`] a TARGET was called for, which is how many observations the
/// timing series must then hold.
const TARGET_CALLS: f64 = 4.0;

/// One row: a series of the request family, and where the traffic above must leave it
/// discoverable.
struct Row {
    case: &'static str,
    metric: &'static str,
    /// Whether the catalogue reports it under the load balancer's own dimension alone — which is
    /// what a count of what the LOAD BALANCER did carries.
    own: bool,
    /// Whether it reports it under the `TargetGroup` + `LoadBalancer` pair of the group whose
    /// targets answered.
    served: bool,
}

/// The rows, covering every series of [`REQUEST_SERIES`]: the ones this traffic fed, and the
/// classes, statuses, actions and target types it never produced.
const ROWS: &[Row] = &[
    Row {
        case: "the request counter, for the requests a target was chosen for",
        metric: "RequestCount",
        own: true,
        served: true,
    },
    Row {
        case: "the measured span of each call to a target",
        metric: TARGET_RESPONSE_TIME,
        own: true,
        served: true,
    },
    Row {
        case: "the successes the target answered",
        metric: "HTTPCode_Target_2XX_Count",
        own: true,
        served: true,
    },
    Row {
        case: "the client error the target answered itself",
        metric: "HTTPCode_Target_4XX_Count",
        own: true,
        served: true,
    },
    Row {
        case: "the server error of the target's own making",
        metric: "HTTPCode_Target_5XX_Count",
        own: true,
        served: true,
    },
    Row {
        case: "the client error the LOAD BALANCER generated, which is the load balancer's alone",
        metric: "HTTPCode_ELB_4XX_Count",
        own: true,
        served: false,
    },
    Row {
        case: "the terminating action that generated it",
        metric: "HTTP_Fixed_Response_Count",
        own: true,
        served: false,
    },
    Row {
        case: "a redirection no target answered",
        metric: "HTTPCode_Target_3XX_Count",
        own: false,
        served: false,
    },
    Row {
        case: "a redirection the load balancer generated for nothing",
        metric: "HTTPCode_ELB_3XX_Count",
        own: false,
        served: false,
    },
    Row {
        case: "a server error the load balancer generated for nothing",
        metric: "HTTPCode_ELB_5XX_Count",
        own: false,
        served: false,
    },
    Row {
        case: "the one 500 of the load balancer's own",
        metric: "HTTPCode_ELB_500_Count",
        own: false,
        served: false,
    },
    Row {
        case: "the one 502 of the load balancer's own",
        metric: "HTTPCode_ELB_502_Count",
        own: false,
        served: false,
    },
    Row {
        case: "the one 503 of the load balancer's own",
        metric: "HTTPCode_ELB_503_Count",
        own: false,
        served: false,
    },
    Row {
        case: "the one 504 of the load balancer's own",
        metric: "HTTPCode_ELB_504_Count",
        own: false,
        served: false,
    },
    Row {
        case: "a terminating redirect no rule performed",
        metric: "HTTP_Redirect_Count",
        own: false,
        served: false,
    },
    Row {
        case: "a target the load balancer could not reach",
        metric: "TargetConnectionErrorCount",
        own: false,
        served: false,
    },
    Row {
        case: "a function failure, which no `ip` target group carries",
        metric: "LambdaUserError",
        own: false,
        served: false,
    },
    Row {
        case: "a failure internal to an invocation, likewise",
        metric: "LambdaInternalError",
        own: false,
        served: false,
    },
];

/// The dimension set of one catalogued metric, ordered by dimension name.
fn dimension_set(case: &str, metric: &Value) -> Vec<(String, String)> {
    let mut dimensions: Vec<(String, String)> = metric["Dimensions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|dimension| {
            let name = dimension["Name"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a catalogued dimension names itself, got {dimension}")
            });
            let value = dimension["Value"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a catalogued dimension carries a value, got {dimension}")
            });
            (name.to_string(), value.to_string())
        })
        .collect();
    dimensions.sort();
    dimensions
}

/// One identity's dimension set as a REQUEST carries it: the `Dimension` objects a per-period
/// read names a series by, built from the pairs the catalogue reported it under, so the two
/// readers are asked about one identity rather than about two spellings of it.
fn dimensions_of(key: &[(String, String)]) -> Value {
    Value::Array(
        key.iter()
            .map(|(name, value)| json!({ "Name": name, "Value": value }))
            .collect(),
    )
}

/// Every identity `ListMetrics` catalogues for `filter`, narrowed to the request family and
/// walked to the end of the enumeration ("use the returned token with subsequent calls",
/// `ListMetrics`).
async fn request_series(
    router: &MultiServiceRouter,
    case: &str,
    filter: &Value,
) -> Catalogue {
    let mut catalogue = Catalogue::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = filter.clone();
        if let Some(token) = next_token.take() {
            request["NextToken"] = json!(token);
        }
        let answer = cloudwatch_ok(router, "ListMetrics", &request).await;
        for metric in answer["Metrics"].as_array().cloned().unwrap_or_default() {
            let namespace = metric["Namespace"].as_str().unwrap_or_default();
            assert_eq!(
                namespace, APPLICATION_NAMESPACE,
                "case {case:?}: a catalogue narrowed to {APPLICATION_NAMESPACE} reports that \
                 namespace alone, got {metric}"
            );
            let name = metric["MetricName"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a catalogued metric names itself, got {metric}")
            });
            if !REQUEST_SERIES.contains(&name) {
                continue;
            }
            catalogue.insert((name.to_string(), dimension_set(case, &metric)));
        }
        match answer["NextToken"].as_str() {
            Some(token) if !token.is_empty() => next_token = Some(token.to_string()),
            _ => return catalogue,
        }
    }
}

/// Look at the catalogue until it reports exactly `expected`, and answer what it then held.
///
/// Polls the CONDITION rather than waiting a fixed time: the publisher writes a datapoint as a
/// side effect of answering a request, so what this waits for is that write and not a span of the
/// clock.
async fn catalogue_reaching(
    router: &MultiServiceRouter,
    case: &str,
    filter: &Value,
    expected: &Catalogue,
) -> Catalogue {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = request_series(router, case, filter).await;
        if held == *expected || Instant::now() >= deadline {
            assert_eq!(
                held, *expected,
                "case {case:?}: the catalogue must report exactly the series the traffic fed, got \
                 {held:?} against {expected:?}"
            );
            return held;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The statistics of the timing series over `dimensions`, summed over every window the read
/// covered, as `(observations, total of the spans, least, greatest)`.
async fn measured(
    router: &MultiServiceRouter,
    case: &str,
    dimensions: &Value,
    start: f64,
) -> (f64, f64, f64, f64) {
    let answer = cloudwatch_ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "MetricName": TARGET_RESPONSE_TIME,
            "Dimensions": dimensions,
            "StartTime": start,
            "EndTime": now_secs() + 2.0 * PERIOD,
            "Period": PERIOD_SECS,
            "Statistics": ["SampleCount", "Sum", "Minimum", "Maximum"],
        }),
    )
    .await;
    let points = answer["Datapoints"].as_array().cloned().unwrap_or_default();
    assert!(
        !points.is_empty(),
        "case {case:?}: a series the catalogue reports has datapoints to read, got {answer}"
    );
    let mut observations = 0.0;
    let mut total = 0.0;
    let mut least = f64::INFINITY;
    let mut most = f64::NEG_INFINITY;
    for point in &points {
        assert_eq!(
            point["Unit"].as_str().unwrap_or_default(),
            SECONDS_UNIT,
            "case {case:?}: a response time is published in {SECONDS_UNIT}, got {point}"
        );
        observations += point["SampleCount"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a datapoint stands for the observations it folded, got {point}")
        });
        total += point["Sum"].as_f64().unwrap_or_default();
        least = least.min(point["Minimum"].as_f64().unwrap_or(f64::INFINITY));
        most = most.max(point["Maximum"].as_f64().unwrap_or(f64::NEG_INFINITY));
    }
    (observations, total, least, most)
}

/// RULE: see the module docs — the catalogue of the Application namespace reports a load
/// balancer's request series exactly when its traffic fed them, and the per-period reader answers
/// datapoints for every identity the catalogue reports.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_series_a_load_balancer_publishes_are_the_series_cloudwatch_catalogues() {
    let (router, engine) = emulator();
    // The address the registration names belongs to an interface of the account, so a check of it
    // is one this emulator holds something behind.
    seed_workload_interface(&engine);

    // The load balancer, the listener whose DEFAULT action is a fixed response of its own, the
    // `ip` target group the one `forward` rule reaches, a second group no rule reaches, and that
    // rule — every one of them through the control plane's own operations.
    let (lb_arn, published) = create_load_balancer(&router, LOAD_BALANCER).await;
    let listener_arn = create_listener(&router, &lb_arn).await;
    let group = ip_target_group(&router, SERVING_GROUP, WORKLOAD_VPC).await;
    let idle = ip_target_group(&router, IDLE_GROUP, WORKLOAD_VPC).await;
    register_address(&router, "the served group", &group, WORKLOAD_ADDRESS).await;
    let mut rule_fields = path_pattern(SERVED_PATTERN);
    rule_fields.extend(forward_to(&group));
    add_rule(&router, "the forward", &listener_arn, 10, &rule_fields).await;

    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    // The workload's own server, listening for the whole run: published before the health is
    // waited for, so the registration is one the load balancer chooses a target among.
    let addresses = ServedAddresses::of(&*engine).expect("the shared engine vends the records");
    let _listening = addresses.publish(WORKLOAD_ADDRESS, TARGET_PORT, Arc::new(Workload));
    health_reaching(&router, "the served group", &group, HEALTHY).await;

    // The three identities a series of this load balancer can be keyed by, and the filters that
    // discover them. A filter on one dimension matches a metric carrying it "and also other
    // dimensions", so the load balancer's own filter discovers the group's narrowings too.
    let lb_value = load_balancer_dimension(&lb_arn);
    let own_key = vec![(LOAD_BALANCER_DIMENSION.to_string(), lb_value.clone())];
    let served_key = vec![
        (LOAD_BALANCER_DIMENSION.to_string(), lb_value.clone()),
        (
            TARGET_GROUP_DIMENSION.to_string(),
            target_group_dimension(&group),
        ),
    ];
    let own_filter = json!({
        "Namespace": APPLICATION_NAMESPACE,
        "Dimensions": [{ "Name": LOAD_BALANCER_DIMENSION, "Value": lb_value }],
    });

    // Before any client traffic: the load balancer has answered nothing, so the catalogue reports
    // no series of the request family at all — which is what "no traffic" looks like.
    let before = request_series(&router, "before any client traffic", &own_filter).await;
    assert!(
        before.is_empty(),
        "before any client traffic: a load balancer that has answered no request has fed no \
         request series, got {before:?}"
    );

    // The window the per-period reads below fold, laid before the traffic.
    let start = now_secs() - 2.0 * PERIOD;

    for batch in TRAFFIC {
        let case = batch.case;
        for request in 0..batch.requests {
            let answered = exchange(case, &published, batch.path).await;
            assert_eq!(
                answered.status, batch.status,
                "case {case:?}: request {request}: expected HTTP {} from the published address, \
                 got {} in {:?}",
                batch.status, answered.status, answered.raw
            );
        }
    }

    // What the traffic must leave discoverable, built from the rows.
    let mut expected = Catalogue::new();
    for row in ROWS {
        if row.own {
            expected.insert((row.metric.to_string(), own_key.clone()));
        }
        if row.served {
            expected.insert((row.metric.to_string(), served_key.clone()));
        }
    }
    let catalogue =
        catalogue_reaching(&router, "after the traffic", &own_filter, &expected).await;

    // Every row, named: a series the traffic fed is discoverable under each resource the count is
    // about, and one it did not feed is discoverable under none — the two halves a client reads
    // as "published" and "nothing measured".
    for row in ROWS {
        let case = row.case;
        let own = catalogue.contains(&(row.metric.to_string(), own_key.clone()));
        let served = catalogue.contains(&(row.metric.to_string(), served_key.clone()));
        assert_eq!(
            own, row.own,
            "case {case:?}: the catalogue must {} report {} under the load balancer alone, got \
             {own} over {catalogue:?}",
            if row.own { "" } else { "not" },
            row.metric
        );
        assert_eq!(
            served, row.served,
            "case {case:?}: the catalogue must {} report {} under the group that answered, got \
             {served} over {catalogue:?}",
            if row.served { "" } else { "not" },
            row.metric
        );
    }

    // The same discovery narrowed by metric name: the two identities of the timing series and
    // nothing else, because "[o]nly the metrics with names that match exactly will be returned".
    let timing_expected: Catalogue = [
        (TARGET_RESPONSE_TIME.to_string(), own_key.clone()),
        (TARGET_RESPONSE_TIME.to_string(), served_key.clone()),
    ]
    .into_iter()
    .collect();
    let narrowed_by_name = request_series(
        &router,
        "narrowed to the timing series",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "MetricName": TARGET_RESPONSE_TIME,
            "Dimensions": [{ "Name": LOAD_BALANCER_DIMENSION, "Value": lb_value }],
        }),
    )
    .await;
    assert_eq!(
        narrowed_by_name, timing_expected,
        "case \"narrowed to the timing series\": a catalogue narrowed by metric name reports that \
         series' identities alone, got {narrowed_by_name:?}"
    );

    // And narrowed to what was published recently, which these datapoints were.
    let recently = request_series(
        &router,
        "narrowed to recently published",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "MetricName": TARGET_RESPONSE_TIME,
            "Dimensions": [{ "Name": LOAD_BALANCER_DIMENSION, "Value": lb_value }],
            "RecentlyActive": RECENTLY_ACTIVE,
        }),
    )
    .await;
    assert_eq!(
        recently, timing_expected,
        "case \"narrowed to recently published\": the traffic published these datapoints just \
         now, so a catalogue narrowed to {RECENTLY_ACTIVE} reports them, got {recently:?}"
    );

    // The group of the same load balancer that answered nothing: its targets fed no series, so
    // the catalogue reports none for it.
    let idle_catalogue = request_series(
        &router,
        "the group that answered nothing",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "Dimensions": [
                { "Name": TARGET_GROUP_DIMENSION, "Value": target_group_dimension(&idle) },
            ],
        }),
    )
    .await;
    assert!(
        idle_catalogue.is_empty(),
        "case \"the group that answered nothing\": a group no request reached answered nothing to \
         meter, got {idle_catalogue:?}"
    );

    // How a dimension NAMES the load balancer: by the `app/<name>/<id>` suffix of its ARN, so a
    // discovery keyed by the ARN itself matches no series of it.
    let by_arn = request_series(
        &router,
        "keyed by the load balancer ARN",
        &json!({
            "Namespace": APPLICATION_NAMESPACE,
            "Dimensions": [{ "Name": LOAD_BALANCER_DIMENSION, "Value": lb_arn }],
        }),
    )
    .await;
    assert!(
        by_arn.is_empty(),
        "case \"keyed by the load balancer ARN\": the dimension value is {lb_value:?} and not the \
         ARN, so nothing is catalogued under the ARN, got {by_arn:?}"
    );

    // The catalogue and the per-period reader are two views of ONE store: the timing series it
    // reports holds one observation per request a target was called for, under the load balancer
    // and under the group that answered alike, with the total of the measured spans the same on
    // both.
    let (own_observations, own_total, least, most) = measured(
        &router,
        "the load balancer's own timing",
        &dimensions_of(&own_key),
        start,
    )
    .await;
    assert!(
        (own_observations - TARGET_CALLS).abs() < TOLERANCE,
        "case \"the load balancer's own timing\": expected one observation for each of the \
         {TARGET_CALLS} requests a target was called for, got {own_observations}"
    );
    assert!(
        least > 0.0,
        "case \"the load balancer's own timing\": every observation is the span a call to the \
         target took, so each is positive, got {least}"
    );
    assert!(
        most >= least,
        "case \"the load balancer's own timing\": the greatest span is at least the least, got \
         {most} against {least}"
    );
    let (group_observations, group_total, _, _) = measured(
        &router,
        "the group's share of it",
        &dimensions_of(&served_key),
        start,
    )
    .await;
    assert!(
        (group_observations - TARGET_CALLS).abs() < TOLERANCE,
        "case \"the group's share of it\": the group's targets took every span the load balancer \
         timed, got {group_observations} against {own_observations}"
    );
    assert!(
        (own_total - group_total).abs() < TOLERANCE,
        "case \"the group's share of it\": the spans the group's targets took are the spans the \
         load balancer timed, got {own_total} against {group_total}"
    );

    // Discovering and reading the series moved nothing: the catalogue still reports exactly what
    // the traffic fed, and the registration still reads the state that made it one requests were
    // forwarded to.
    let after = request_series(&router, "after the reads", &own_filter).await;
    assert_eq!(
        after, expected,
        "case \"after the reads\": reading a catalogue publishes nothing and withdraws nothing, \
         got {after:?}"
    );
    let reported = health_reaching(&router, "after the reads", &group, HEALTHY).await;
    assert!(
        !reported.is_empty() && reported.iter().all(|state| state == HEALTHY),
        "case \"after the reads\": expected the registration to still read {HEALTHY}, got \
         {reported:?}"
    );
}
