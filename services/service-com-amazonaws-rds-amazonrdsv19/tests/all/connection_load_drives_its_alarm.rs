// SPDX-License-Identifier: CC0-1.0

//! The LOAD a client drives against the endpoint a DB instance PUBLISHES, as the monitoring
//! pipeline an operator wires in front of that instance sees it.
//!
//! THE RULE under test: **`Endpoint$Address` is "the DNS address of the DB instance" and
//! `Endpoint$Port` "the port that the database engine is listening on" — the one address a
//! database client puts in its connection string — so for a DB instance whose engine wire this
//! emulator serves, the pair the control plane publishes is an address of THIS emulator that the
//! caller which was handed it opens a session at, never a host in a zone Amazon Web Services
//! serves; and the sessions opened at exactly that pair are the connections the instance's
//! `AWS/RDS` `DatabaseConnections` series reports, so an alarm over that series crosses its
//! threshold from the load the emulator is really serving and fires the `AlarmActions` that
//! load earned.**
//!
//! That chain is what an operator wiring RDS connection load to an alarm and a notification
//! target depends on, and it is driven here from end to end in ONE process: Amazon RDS,
//! CloudWatch, Amazon SNS and Amazon SQS on one shared engine, exactly as the assembled router
//! mounts them. Every value is read back over the wire — the pair comes from
//! `DescribeDBInstances`, the state from `DescribeAlarms` and the notification from the queue
//! subscribed to the topic — so a published address nothing answers on, a series nothing drives,
//! an alarm that cannot see that series or an action that is never fired all fail here.
//!
//! The rows span what the rule generalises over: both engine wires this emulator serves a DB
//! instance endpoint on, how many sessions are held at once (one, several, none at all) and
//! where the alarm's threshold sits relative to that load. Each row carries TWO alarms over the
//! one series — one whose threshold its sessions cross and one whose threshold they do not — so
//! what moves an alarm is the connection count the series carries rather than the arrival of a
//! datapoint, and the idle row holds no session at all, so an instance nobody is connected to
//! fires nothing.
//!
//! Time: nothing here waits out a span. Each wait is for a CONDITION — the instance reporting
//! `available`, the alarm reporting the state its load earned, the notification being on the
//! queue — looked for again until it holds or a deadline far longer than the spans this emulator
//! owes has passed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::instance_metrics::{
    DATABASE_CONNECTIONS_METRIC, DATABASE_CONNECTIONS_UNIT, DB_INSTANCE_IDENTIFIER_DIMENSION,
    METRIC_NAMESPACE,
};

use crate::db_instance_bus_events::sqs;
use crate::db_instance_engine_endpoint::{available_instance, wire_login, Session, Wire, DATABASE};
use crate::db_instances::{form_encode, text, REGION};
use crate::serverless_v2_capacity::cloudwatch_call;

/// The period each alarm below is evaluated on, in seconds: the minute a regular-resolution
/// series is read and alarmed at, which is the spacing this service stamps the connections series
/// at (`state::instance_metrics::PUBLISH_INTERVAL`).
const ALARM_PERIOD_SECS: i32 = 60;

/// How long a wait for an alarm to report the state its load earned, or for the notification that
/// transition owes to be on the queue, may take.
///
/// Generous beside every span the chain waits on — the publish interval the next datapoint of a
/// caught-up series is stamped one of, the evaluation the metric store owes once that datapoint
/// is stored, and the in-process delivery the transition fires — so a loaded machine cannot fail
/// the suite. It is a DEADLINE, not a schedule: every wait below returns as soon as its condition
/// holds.
const CONDITION_DEADLINE: Duration = Duration::from_secs(100);

/// The gap between two looks at the same condition.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// One row: the instance, the wire a client dials it on, the sessions held against it, and the
/// two alarms over its connections series — one under that load and one above it.
struct Row {
    /// What this row is a case of, named in every assertion.
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    wire: Wire,
    /// How many sessions are opened at the published endpoint and held open.
    sessions: usize,
    /// The alarm with the LOWER threshold over this row's series, and the number of connections
    /// its `GreaterThanThreshold` is measured against.
    lower: &'static str,
    lower_threshold: f64,
    /// The alarm with the HIGHER threshold over the SAME series: no load of this row reaches it,
    /// so what tells the two apart is the connection count the series carries.
    higher: &'static str,
    higher_threshold: f64,
}

/// The load each row drives, spanning the wires, the counts and where a threshold sits.
const ROWS: &[Row] = &[
    Row {
        case: "a PostgreSQL instance under concurrent connection load",
        identifier: "emu-load-pg",
        engine: "postgres",
        wire: Wire::Postgres,
        sessions: 3,
        lower: "emu-load-pg-over-two",
        lower_threshold: 2.0,
        higher: "emu-load-pg-over-three",
        higher_threshold: 3.0,
    },
    Row {
        case: "a MySQL instance with one session",
        identifier: "emu-load-mysql",
        engine: "mysql",
        wire: Wire::MySql,
        sessions: 1,
        lower: "emu-load-mysql-over-zero",
        lower_threshold: 0.0,
        higher: "emu-load-mysql-over-one",
        higher_threshold: 1.0,
    },
    Row {
        // The contrast row: no session is opened, so NEITHER threshold is crossed — the same
        // alarm configuration the MySQL row's load fires stays out of ALARM here.
        case: "a MariaDB instance nobody is connected to",
        identifier: "emu-load-mariadb",
        engine: "mariadb",
        wire: Wire::MySql,
        sessions: 0,
        lower: "emu-load-mariadb-over-zero",
        lower_threshold: 0.0,
        higher: "emu-load-mariadb-over-one",
        higher_threshold: 1.0,
    },
];

impl Row {
    /// The connections this row holds, as the series reports them.
    #[allow(clippy::cast_precision_loss)]
    fn connections(&self) -> f64 {
        self.sessions as f64
    }

    /// The two alarms over this row's series, each with the state the row's load puts it in:
    /// `ALARM` for a threshold that load crosses and `OK` for one it does not.
    fn alarms(&self) -> [(&'static str, f64, &'static str); 2] {
        [
            (self.lower, self.lower_threshold, self.state(self.lower_threshold)),
            (
                self.higher,
                self.higher_threshold,
                self.state(self.higher_threshold),
            ),
        ]
    }

    /// The state an alarm of `threshold` over this row's series is in under this row's load: the
    /// `GreaterThanThreshold` comparison is strict, so a load equal to the threshold is `OK`.
    fn state(&self, threshold: f64) -> &'static str {
        if self.connections() > threshold {
            "ALARM"
        } else {
            "OK"
        }
    }
}

/// A router carrying this service beside the three the published load travels through —
/// CloudWatch (the metric store the series is published into and the alarms over it),
/// Amazon SNS (the alarm action) and Amazon SQS (the subscriber) — all on ONE shared engine,
/// exactly as the assembled router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Verifying signatures is the emulator's concern, not this service's; these tests sign
    // nothing, so the check is off and the scope header is read for routing only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_rds_amazonrdsv19::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One awsQuery call against Amazon SNS — the protocol that service serves — answering the XML
/// body and requiring a 200.
async fn sns(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        // The one encoder of this test target's form bodies (`crate::db_instances`), so a value
        // whose own alphabet overlaps the body's syntax — a topic or queue ARN's colons — cannot
        // be read as another field.
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://sns.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/sns/aws4_request, \
                 SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body");
    assert_eq!(
        status, 200,
        "{action}: expected HTTP 200, got {status} with {answered}"
    );
    answered
}

/// The topic every alarm below publishes to, and the queue subscribed to it: the one path a
/// notification travels, so what the queue holds is exactly the set of transitions that fired.
///
/// The queue's own resource-based policy grants the Amazon SNS service principal the
/// `sqs:SendMessage` a notification is delivered with, which is what AWS documents for a queue
/// subscribed to a topic — a queue granting it nothing receives nothing.
async fn topic_with_a_subscribed_queue(router: &MultiServiceRouter) -> (String, String) {
    let created = sqs(
        router,
        "CreateQueue",
        &json!({"QueueName": "emu-load-notifications"}),
    )
    .await;
    let queue_url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must answer a QueueUrl, got {created}"))
        .to_string();
    let attributes = sqs(
        router,
        "GetQueueAttributes",
        &json!({"QueueUrl": queue_url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("GetQueueAttributes must answer a QueueArn, got {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "sns.amazonaws.com"},
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
        }],
    });
    sqs(
        router,
        "SetQueueAttributes",
        &json!({
            "QueueUrl": queue_url,
            "Attributes": {"Policy": policy.to_string()},
        }),
    )
    .await;
    let topic_arn = text(
        &sns(router, "CreateTopic", &[("Name", "emu-load-alarms")]).await,
        "TopicArn",
    );
    sns(
        router,
        "Subscribe",
        &[
            ("TopicArn", &topic_arn),
            ("Protocol", "sqs"),
            ("Endpoint", &queue_arn),
        ],
    )
    .await;
    (topic_arn, queue_url)
}

/// Create one alarm over the `DatabaseConnections` series of `identifier`, with `topic_arn` as
/// the action its transition into `ALARM` fires.
///
/// The series is addressed the way this service publishes it — its namespace, metric name,
/// dimension and unit are the service's own published constants — so an alarm that could not see
/// what the service writes would never leave `INSUFFICIENT_DATA`.
async fn alarm_on_connections(
    router: &MultiServiceRouter,
    name: &str,
    identifier: &str,
    threshold: f64,
    topic_arn: &str,
) {
    let (status, body) = cloudwatch_call(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": METRIC_NAMESPACE,
            "MetricName": DATABASE_CONNECTIONS_METRIC,
            "Dimensions": [
                {"Name": DB_INSTANCE_IDENTIFIER_DIMENSION, "Value": identifier},
            ],
            "Statistic": "Maximum",
            "Unit": DATABASE_CONNECTIONS_UNIT,
            "Period": ALARM_PERIOD_SECS,
            "EvaluationPeriods": 1,
            "Threshold": threshold,
            "ComparisonOperator": "GreaterThanThreshold",
            "AlarmActions": [topic_arn],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "PutMetricAlarm {name}: expected HTTP 200, got {status} with {body}"
    );
}

/// The state the alarm `name` reports now, as a client reads it.
async fn alarm_state(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) =
        cloudwatch_call(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    assert_eq!(
        status, 200,
        "DescribeAlarms {name}: expected HTTP 200, got {status} with {body}"
    );
    body["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Wait until the alarm `name` reports `expected`, and answer the explanation it then carries.
///
/// The CONDITION is waited for: the next datapoint of the instance's series is stamped one
/// publish interval after the last, the evaluation is owed once that datapoint is stored, and
/// this looks again until the state is there or [`CONDITION_DEADLINE`] passes. Reaching the state
/// at all is itself part of the rule — an alarm that could not see the series this service
/// publishes would stand in `INSUFFICIENT_DATA` for ever.
async fn until_state(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    expected: &str,
) -> String {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (status, body) =
            cloudwatch_call(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAlarms {name} must answer HTTP 200, got {status} with {body}"
        );
        let described = &body["MetricAlarms"][0];
        if described["StateValue"].as_str() == Some(expected) {
            return described["StateReason"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the connection load must put {name} in {expected}, got {described} \
             within {CONDITION_DEADLINE:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One notification a subscriber received: the alarm it is about and the state that alarm moved
/// to, read out of the Amazon SNS envelope the queue holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Notification {
    alarm_name: String,
    new_state: String,
    /// The series the alarm was evaluated over, as the notification reports it:
    /// `namespace/metric/dimension value`.
    trigger: String,
}

/// Read every notification the queue holds right now, accumulating into `held`.
async fn collect(router: &MultiServiceRouter, queue_url: &str, held: &mut Vec<Notification>) {
    let received = sqs(
        router,
        "ReceiveMessage",
        &json!({"QueueUrl": queue_url, "MaxNumberOfMessages": 10}),
    )
    .await;
    for message in received["Messages"].as_array().cloned().unwrap_or_default() {
        let body = message["Body"].as_str().unwrap_or_default();
        let envelope: Value = serde_json::from_str(body)
            .unwrap_or_else(|_| panic!("a delivered body is the SNS envelope, got {body:?}"));
        let published = envelope["Message"].as_str().unwrap_or_default();
        let notification: Value = serde_json::from_str(published).unwrap_or_else(|_| {
            panic!("an alarm notification is the JSON document, got {published:?}")
        });
        let dimension = notification["Trigger"]["Dimensions"][0]["value"]
            .as_str()
            .or_else(|| notification["Trigger"]["Dimensions"][0]["Value"].as_str())
            .unwrap_or_default()
            .to_string();
        held.push(Notification {
            alarm_name: notification["AlarmName"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            new_state: notification["NewStateValue"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            trigger: format!(
                "{}/{}/{dimension}",
                notification["Trigger"]["Namespace"].as_str().unwrap_or_default(),
                notification["Trigger"]["MetricName"]
                    .as_str()
                    .unwrap_or_default(),
            ),
        });
    }
}

/// Wait until the queue has handed over a notification for each alarm in `wanted`, answering
/// everything it held by then.
async fn until_notified(
    router: &MultiServiceRouter,
    queue_url: &str,
    wanted: &[&str],
) -> Vec<Notification> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    let mut held: Vec<Notification> = Vec::new();
    loop {
        collect(router, queue_url, &mut held).await;
        let missing: Vec<&&str> = wanted
            .iter()
            .filter(|name| !held.iter().any(|note| note.alarm_name == **name))
            .collect();
        if missing.is_empty() {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "the alarm actions must deliver a notification for each of {wanted:?}: {missing:?} \
             never arrived within {CONDITION_DEADLINE:?}, the queue held {held:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connection_load_at_the_published_endpoint_drives_the_alarm_it_earned() {
    let router = emulator();
    let (topic_arn, queue_url) = topic_with_a_subscribed_queue(&router).await;

    // Every row's instance, the sessions it is holding at the pair its own envelope published,
    // and the two alarms over its connections series.
    let mut held: Vec<(&Row, Vec<Session>)> = Vec::new();
    for row in ROWS {
        let (address, port) = available_instance(&router, row.identifier, row.engine, &[]).await;
        // The defect this rule is about: a published address in a zone AWS serves is a name
        // nothing on the client's own machine resolves, so it is no endpoint at all. What an
        // instance this emulator serves a wire for publishes is an address of this machine.
        assert!(
            !address.ends_with("amazonaws.com"),
            "case {:?}: a served instance must publish an address of this emulator, got \
             {address:?}",
            row.case
        );
        assert!(
            address.parse::<::std::net::IpAddr>().is_ok() || address == "localhost",
            "case {:?}: the published address must be one a client dials, got {address:?}",
            row.case
        );
        // And it really is: the sessions are opened at exactly the pair the control plane
        // published, and each of them serves a statement.
        let mut sessions: Vec<Session> = Vec::new();
        for _ in 0..row.sessions {
            let mut session = wire_login(row.case, row.wire, &address, port, DATABASE).await;
            let answer = session.value(row.case, "SELECT 1").await;
            assert_eq!(
                answer, "1",
                "case {:?}: a session on the published endpoint must serve a statement, got \
                 {answer:?}",
                row.case
            );
            sessions.push(session);
        }
        alarm_on_connections(
            &router,
            row.lower,
            row.identifier,
            row.lower_threshold,
            &topic_arn,
        )
        .await;
        alarm_on_connections(
            &router,
            row.higher,
            row.identifier,
            row.higher_threshold,
            &topic_arn,
        )
        .await;
        held.push((row, sessions));
    }

    // With that load held, each alarm over each series reaches the state its own threshold and
    // that load decide — the alarm under the load in ALARM, the one above it in OK — and the
    // explanation names the datapoint it was decided on, which is the connection count the series
    // carried, so what the alarm graded is a real observation of this service's series rather
    // than a hole in the data.
    for (row, _) in &held {
        for (name, threshold, expected) in row.alarms() {
            let reason = until_state(&router, row.case, name, expected).await;
            let graded = format!("{:.1}", row.connections());
            assert!(
                reason.contains(&graded) && reason.contains(&format!("({threshold:.1})")),
                "case {:?}: the explanation of {name} must name the datapoint {graded} it graded \
                 against the threshold {threshold:.1}, got {reason:?}",
                row.case
            );
        }
    }

    // The notifications those transitions owed are where a client sees them, and nothing is
    // published for an alarm no load crossed.
    let firing: Vec<&str> = ROWS
        .iter()
        .flat_map(Row::alarms)
        .filter(|(_, _, expected)| *expected == "ALARM")
        .map(|(name, _, _)| name)
        .collect();
    let delivered = until_notified(&router, &queue_url, &firing).await;
    for (row, sessions) in &mut held {
        for (name, threshold, expected) in row.alarms() {
            let note = delivered
                .iter()
                .find(|note| note.alarm_name == name)
                .cloned();
            match expected {
                "ALARM" => {
                    let owed = Notification {
                        alarm_name: name.to_string(),
                        new_state: "ALARM".to_string(),
                        trigger: format!(
                            "{METRIC_NAMESPACE}/{DATABASE_CONNECTIONS_METRIC}/{}",
                            row.identifier
                        ),
                    };
                    assert_eq!(
                        note.as_ref(),
                        Some(&owed),
                        "case {:?}: the notification of {name} must carry the transition the load \
                         earned, got {note:?}",
                        row.case
                    );
                }
                // A threshold the load does not cross fires nothing — the queue is the same one
                // the crossed alarms delivered to, so the absence is an observation and not a
                // wait.
                _ => assert_eq!(
                    note, None,
                    "case {:?}: {name}, whose threshold of {threshold} the load does not cross, \
                     must fire no action, got {note:?}",
                    row.case
                ),
            }
        }

        // And the sessions that were counted are still serving, so the load the alarms rest on is
        // load this emulator really holds.
        if let Some(session) = sessions.first_mut() {
            let answer = session.value(row.case, "SELECT 1").await;
            assert_eq!(
                answer, "1",
                "case {:?}: a counted session must still serve a statement, got {answer:?}",
                row.case
            );
        }
        // Reading the alarms again reports the same states: nothing about them depends on having
        // been read.
        for (name, _, expected) in row.alarms() {
            let standing = alarm_state(&router, name).await;
            assert_eq!(
                standing, expected,
                "case {:?}: {name} must still report {expected}, got {standing:?}",
                row.case
            );
        }
    }
}
