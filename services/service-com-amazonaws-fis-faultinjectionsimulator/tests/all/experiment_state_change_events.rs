// SPDX-License-Identifier: CC0-1.0

//! The `FIS Experiment State Change` event every state an experiment moves into is published
//! as, driven end to end over HTTP across the three services it spans.
//!
//! THE RULE under test, stated over the class and not over one run: AWS FIS is an event
//! SOURCE as well as a control plane, so every state an experiment MOVES INTO is published
//! onto the account's default EventBridge bus as `source` `aws.fis` / `detail-type` `FIS
//! Experiment State Change`, naming the experiment's ARN in the envelope's `resources` and
//! carrying in the event's `detail` the experiment, the template it was started from and the
//! state it came FROM beside the state it moved INTO, each with its own `status` and
//! `reason`. EventBridge then routes it: a rule whose `EventPattern` matches delivers the
//! envelope to that rule's SQS target, and a rule patterned on another source receives
//! nothing.
//!
//! The rows span what the rule generalises over: WHICH path through the experiment's states a
//! run takes — one that runs to completion (`initiating` -> `running` -> `completed`), one a
//! `StopExperiment` halts (`initiating` -> `running` -> `stopping` -> `stopped`) and one the
//! account's safety lever cancels before it ever gets going (`initiating` -> `cancelled`) —
//! and so how many transitions are published for it and which statuses they are between. The
//! recorded case, one experiment run to completion and read off an SQS target, is one row
//! among them.
//!
//! This suite lives beside the service rather than in `core/router` because EventBridge and
//! Amazon SQS are mounted on the SAME engine FIS runs on, exactly as the assembled emulator
//! mounts them: the bus, the rule and the queue are those services' own resources, created
//! through their own APIs, and every envelope is read back off the queue with
//! `ReceiveMessage`.
//!
//! Nothing asserted here is a literal this suite carries: the `old-state` of the first event
//! is compared against the state `StartExperiment` itself reported, each later event's
//! `old-state` against the `new-state` of the event before it, and the last event's
//! `new-state` against what `GetExperiment` reports for the settled experiment — so the
//! published timeline and the control plane's own answer cannot disagree.
//!
//! Every wait waits for the CONDITION — the experiment reporting a status, the envelopes
//! being on the queue — under a deadline far above the span the emulator's compressed run
//! takes, so a loaded host cannot turn a slow run into a failure.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::experiment_lifecycle::{
    create_template, get_experiment, send, start_experiment, stop_experiment, token, Answer,
    FALLBACK_REGION,
};

/// The `source` FIS publishes under, spelled out here rather than imported from the crate, so
/// a wrong constant in the implementation cannot make this suite pass.
const FIS_EVENT_SOURCE: &str = "aws.fis";

/// The `detail-type` an experiment's state change is published under; see
/// [`FIS_EVENT_SOURCE`].
const EXPERIMENT_STATE_CHANGE: &str = "FIS Experiment State Change";

/// The status an accepted experiment starts up in, and so the status the first event of a run
/// is published OUT OF.
const INITIATING: &str = "initiating";

/// The status an experiment whose start-up span has passed is live in.
const RUNNING: &str = "running";

/// The status an experiment a stop was requested for is carrying that stop out in.
const STOPPING: &str = "stopping";

/// The terminal status of a run that was stopped.
const STOPPED: &str = "stopped";

/// The terminal status of a run whose actions ran to the end.
const COMPLETED: &str = "completed";

/// The terminal status of a run that never got going.
const CANCELLED: &str = "cancelled";

/// The account's one safety lever, which FIS names by a fixed id.
const LEVER_ID: &str = "default";

/// A role ARN the emulator's IAM store holds no role for, which every row here runs under:
/// with no stored role there is nothing to show about its trust policy or its permissions, so
/// the run goes ahead (see `tests/all/experiment_run.rs`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/fis-state-change-events";

/// A wait inside the 1..720 minutes FIS documents for the `aws:fis:wait` action's `duration`,
/// long enough that the run it describes occupies the emulator's whole compressed run window —
/// so a row that STOPS its run has the run still going when it calls.
const LONG_WAIT: &str = "PT20M";

/// How long a poll keeps asking before it gives up.
///
/// Generous: what a case asserts is the states a run reaches and the envelopes that report
/// them, never how fast the host gets there, so the deadline is only here to fail a wait that
/// will never end.
const BUDGET: Duration = Duration::from_secs(90);

/// How long a poll waits between asks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How many `ReceiveMessage` rounds ONE drain makes: a receive answers at most ten messages,
/// and this is well above the rounds a whole table's events need.
const MAX_RECEIVE_ROUNDS: usize = 16;

/// One emulator carrying FIS, EventBridge and Amazon SQS over ONE shared engine: the bus an
/// experiment's events are published onto and the queue a rule delivers them to are those
/// services' own.
struct Pairing {
    router: smithy_server_runtime::MultiServiceRouter,
}

impl Pairing {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = smithy_server_runtime::MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_fis_faultinjectionsimulator::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `awsJson` RPC call against the service whose signing name is `signing_name`.
    async fn call(
        &self,
        signing_name: &str,
        target_prefix: &str,
        json_version: &str,
        operation: &str,
        body: Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{FALLBACK_REGION}.amazonaws.com"))
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDFISEVENTS/20261229/{FALLBACK_REGION}/\
                     {signing_name}/aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    /// One EventBridge call that must answer 200.
    async fn events(&self, operation: &str, body: Value) -> Value {
        let (status, payload) = self
            .call("events", "AWSEvents", "1.1", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "{operation} must answer 200, got {status} with {payload}"
        );
        payload
    }

    /// One Amazon SQS call that must answer 200.
    async fn sqs(&self, operation: &str, body: Value) -> Value {
        let (status, payload) = self.call("sqs", "AmazonSQS", "1.0", operation, body).await;
        assert_eq!(
            status, 200,
            "{operation} must answer 200, got {status} with {payload}"
        );
        payload
    }

    /// A queue called `name`, created through Amazon SQS itself and carrying the grant a
    /// rule's target needs — EventBridge makes the target's `sqs:SendMessage` as its own
    /// service principal and relies on the queue's resource-based policy — answering its url
    /// and the ARN a rule names it by.
    async fn queue(&self, name: &str) -> (String, String) {
        let created = self.sqs("CreateQueue", json!({ "QueueName": name })).await;
        let url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateQueue must answer a QueueUrl, got {created}"))
            .to_string();
        let attributes = self
            .sqs(
                "GetQueueAttributes",
                json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
            )
            .await;
        let arn = attributes["Attributes"]["QueueArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("GetQueueAttributes must answer a QueueArn, got {attributes}")
            })
            .to_string();
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "events.amazonaws.com" },
                "Action": "sqs:SendMessage",
                "Resource": &arn,
            }],
        })
        .to_string();
        self.sqs(
            "SetQueueAttributes",
            json!({ "QueueUrl": &url, "Attributes": { "Policy": policy } }),
        )
        .await;
        (url, arn)
    }

    /// A default-bus rule matching `pattern`, delivering to the queue `queue_arn`.
    async fn rule(&self, name: &str, pattern: Value, queue_arn: &str) {
        self.events(
            "PutRule",
            json!({ "Name": name, "State": "ENABLED", "EventPattern": pattern.to_string() }),
        )
        .await;
        self.events(
            "PutTargets",
            json!({ "Rule": name, "Targets": [{ "Id": "t1", "Arn": queue_arn }] }),
        )
        .await;
    }

    /// Every envelope waiting on the queue at `url` right now, as parsed bodies.
    ///
    /// Each message is DELETED as it is read, so no message is reported twice, and the
    /// receives stop at the first one that answers none.
    async fn drain(&self, url: &str) -> Vec<Value> {
        let mut collected: Vec<Value> = Vec::new();
        for _ in 0..MAX_RECEIVE_ROUNDS {
            let received = self
                .sqs(
                    "ReceiveMessage",
                    json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
                )
                .await;
            let messages = received["Messages"].as_array().cloned().unwrap_or_default();
            if messages.is_empty() {
                break;
            }
            for message in messages {
                if let Some(handle) = message["ReceiptHandle"].as_str() {
                    self.sqs(
                        "DeleteMessage",
                        json!({ "QueueUrl": url, "ReceiptHandle": handle }),
                    )
                    .await;
                }
                collected.push(
                    message["Body"]
                        .as_str()
                        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                        .unwrap_or(Value::Null),
                );
            }
        }
        collected
    }

    /// Drain the queue at `url` until it has answered `wanted` envelopes, looking again until
    /// it has or the deadline passes.
    ///
    /// The CONDITION is what is waited on: the envelopes arrive as the transitions they report
    /// fall due, so a drain that finds fewer looks again rather than sleeping out a span.
    async fn drain_until(&self, case: &str, url: &str, wanted: usize) -> Vec<Value> {
        let deadline = Instant::now() + BUDGET;
        let mut collected: Vec<Value> = Vec::new();
        loop {
            collected.extend(self.drain(url).await);
            if collected.len() >= wanted {
                return collected;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {wanted} envelopes on {url}, got {}: {collected:?}",
                collected.len()
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Create a template whose one action is `action`, and start an experiment from it:
    /// the template id, the experiment id and the `state` the start reported for it.
    async fn start_run(&self, case: &str, action: Value) -> Run {
        let created = create_template(
            &self.router,
            json!({
                "clientToken": token(&format!("state-change-template-{}", slug(case))),
                "description": format!("experiment state change events: {case}"),
                "roleArn": ROLE_ARN,
                "stopConditions": [{ "source": "none" }],
                "targets": {},
                "actions": { "only": action },
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the template to be created, got {} with {:?}",
            created.status, created.body
        );
        let template_id = created.member("experimentTemplate")["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no template id in {:?}", created.body))
            .to_string();

        let started = start_experiment(
            &self.router,
            json!({
                "clientToken": token(&format!("state-change-start-{}", slug(case))),
                "experimentTemplateId": template_id,
            }),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: expected the start to be accepted, got {} with {:?}",
            started.status, started.body
        );
        let experiment = started.member("experiment").clone();
        Run {
            template_id,
            id: experiment["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no experiment id in {:?}", started.body))
                .to_string(),
            arn: experiment["arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no experiment arn in {:?}", started.body))
                .to_string(),
            started_state: experiment["state"].clone(),
        }
    }

    /// Poll `GetExperiment` until the experiment reports `status`, answering the experiment as
    /// it was then read.
    async fn poll_until(&self, case: &str, id: &str, status: &str) -> Value {
        let deadline = Instant::now() + BUDGET;
        loop {
            let experiment = get_experiment(&self.router, id)
                .await
                .member("experiment")
                .clone();
            let seen = experiment["state"]["status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if seen == status {
                return experiment;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the experiment {id} must report {status:?}, last saw {seen:?} \
                 in {experiment}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// One started experiment, as the start reported it.
struct Run {
    template_id: String,
    id: String,
    arn: String,
    /// The `ExperimentState` `StartExperiment` itself answered, which is the state the first
    /// published event has to report as the one the experiment came FROM.
    started_state: Value,
}

/// A `clientToken`-safe rendering of a case label: `ClientToken` is modelled `^[\S]+$`, so a
/// label's spaces and punctuation become `-`.
fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// An action that spends no duration at all, so the run it describes is the compressed floor.
fn quick_action() -> Value {
    json!({
        "actionId": "aws:cloudwatch:assert-alarm-state",
        "parameters": {
            "alarmArns": "arn:aws:cloudwatch:us-east-1:000000000000:alarm:cpu-high",
            "alarmStates": "INSUFFICIENT_DATA"
        }
    })
}

/// An action that occupies the whole compressed run window, so a run carrying it is still
/// going when a case stops it.
fn waiting_action() -> Value {
    json!({
        "actionId": "aws:fis:wait",
        "parameters": { "duration": LONG_WAIT }
    })
}

/// The `detail` of one delivered envelope, having asserted the envelope's own identity: the
/// source and detail-type FIS publishes under, and the experiment ARN in `resources`.
fn detail(case: &str, envelope: &Value) -> Value {
    assert_eq!(
        envelope["source"].as_str(),
        Some(FIS_EVENT_SOURCE),
        "case {case:?}: expected source {FIS_EVENT_SOURCE}, got {envelope}"
    );
    assert_eq!(
        envelope["detail-type"].as_str(),
        Some(EXPERIMENT_STATE_CHANGE),
        "case {case:?}: expected detail-type {EXPERIMENT_STATE_CHANGE}, got {envelope}"
    );
    envelope["detail"].clone()
}

/// The envelopes about the experiment `id`, in the order they were delivered.
fn envelopes_of<'a>(case: &str, envelopes: &'a [Value], id: &str) -> Vec<&'a Value> {
    envelopes
        .iter()
        .filter(|envelope| detail(case, envelope)["experiment-id"] == json!(id))
        .collect()
}

/// Assert the envelopes delivered for `run` report exactly the transitions `expected` names,
/// in order, and that the timeline they describe agrees with the control plane's own answers.
///
/// `settled` is the experiment as `GetExperiment` reports it once it has come to rest.
fn assert_timeline(
    case: &str,
    run: &Run,
    settled: &Value,
    envelopes: &[&Value],
    expected: &[(&str, &str)],
) {
    let statuses: Vec<(String, String)> = envelopes
        .iter()
        .map(|envelope| {
            let detail = detail(case, envelope);
            (
                detail["old-state"]["status"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                detail["new-state"]["status"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    let wanted: Vec<(String, String)> = expected
        .iter()
        .map(|(from, to)| ((*from).to_string(), (*to).to_string()))
        .collect();
    assert_eq!(
        statuses, wanted,
        "case {case:?}: expected the published transitions of {} to be {wanted:?}, got \
         {statuses:?} from {envelopes:?}",
        run.id
    );

    // The state the FIRST event came out of is the state `StartExperiment` itself reported,
    // and each later event comes out of the state the event before it reported: the published
    // events are one timeline and not a set of independent claims.
    let mut previous = run.started_state.clone();
    for envelope in envelopes {
        let detail = detail(case, envelope);
        assert_eq!(
            detail["old-state"]["status"], previous["status"],
            "case {case:?}: an event of {} must come out of the status the state before it \
             reported ({previous}), got {detail}",
            run.id
        );
        assert_eq!(
            detail["old-state"]["reason"], previous["reason"],
            "case {case:?}: an event of {} must come out of the reason the state before it \
             reported ({previous}), got {detail}",
            run.id
        );
        assert_eq!(
            detail["experiment-template-id"],
            json!(run.template_id),
            "case {case:?}: an event of {} must name the template it was started from, got \
             {detail}",
            run.id
        );
        assert_eq!(
            envelope["resources"],
            json!([run.arn]),
            "case {case:?}: an event of {} must name the experiment's ARN in resources, got \
             {envelope}",
            run.id
        );
        assert!(
            !detail["new-state"]["reason"]
                .as_str()
                .unwrap_or_default()
                .is_empty(),
            "case {case:?}: an event of {} must carry the reason for the status it reached, \
             got {detail}",
            run.id
        );
        previous = detail["new-state"].clone();
    }

    // And the LAST event's new state is the state the control plane reports for the
    // experiment it has come to rest in, so a client that keys off the queue and one that
    // polls FIS read the same end.
    assert_eq!(
        previous["status"], settled["state"]["status"],
        "case {case:?}: the last published state of {} must be the state GetExperiment \
         reports, got {previous} against {}",
        run.id, settled["state"]
    );
    assert_eq!(
        previous["reason"], settled["state"]["reason"],
        "case {case:?}: the last published reason of {} must be the reason GetExperiment \
         reports, got {previous} against {}",
        run.id, settled["state"]
    );
}

/// THE RULE over the table: every state each experiment moved into is delivered to the rule
/// matching FIS's state changes, as one envelope per transition, naming the experiment, its
/// template and the states it moved between — while a rule patterned on another source
/// receives none of them.
#[tokio::test]
async fn every_state_an_experiment_reaches_is_published_to_the_matching_rules_target() {
    let pairing = Pairing::new();
    let (url, arn) = pairing.queue("fis-experiment-state-changes").await;
    pairing
        .rule(
            "fis-experiment-state-changes",
            json!({ "source": [FIS_EVENT_SOURCE], "detail-type": [EXPERIMENT_STATE_CHANGE] }),
            &arn,
        )
        .await;
    // A rule on the same bus patterned on ANOTHER service's state changes, so what reaches it
    // says whether the publication is routed by its own envelope or broadcast.
    let (other_url, other_arn) = pairing.queue("not-fis-state-changes").await;
    pairing
        .rule(
            "not-fis-state-changes",
            json!({ "source": ["aws.ecs"], "detail-type": ["ECS Task State Change"] }),
            &other_arn,
        )
        .await;

    // Row one: a run that goes all the way through.
    let completing = pairing
        .start_run("a run that completes", quick_action())
        .await;
    // Row two: a run halted by a `StopExperiment` once it is live, which inserts the
    // `stopping` status between `running` and the end.
    let stopping = pairing.start_run("a run that is stopped", waiting_action()).await;

    pairing
        .poll_until("a run that is stopped", &stopping.id, RUNNING)
        .await;
    let stop = stop_experiment(&pairing.router, &stopping.id).await;
    assert_eq!(
        stop.status, 200,
        "case \"a run that is stopped\": expected the stop to be accepted, got {} with {:?}",
        stop.status, stop.body
    );

    let completed = pairing
        .poll_until("a run that completes", &completing.id, COMPLETED)
        .await;
    let stopped = pairing
        .poll_until("a run that is stopped", &stopping.id, STOPPED)
        .await;

    let envelopes = pairing
        .drain_until("the whole table", &url, 5)
        .await;

    assert_timeline(
        "a run that completes",
        &completing,
        &completed,
        &envelopes_of("a run that completes", &envelopes, &completing.id),
        &[(INITIATING, RUNNING), (RUNNING, COMPLETED)],
    );
    assert_timeline(
        "a run that is stopped",
        &stopping,
        &stopped,
        &envelopes_of("a run that is stopped", &envelopes, &stopping.id),
        &[
            (INITIATING, RUNNING),
            (RUNNING, STOPPING),
            (STOPPING, STOPPED),
        ],
    );

    let other = pairing.drain(&other_url).await;
    assert!(
        other.is_empty(),
        "a rule patterned on another source must receive none of FIS's state changes, got \
         {other:?}"
    );
}

/// THE SAME RULE for a run that never gets going: the account's safety lever cancels the
/// experiment a start creates while it is engaged, which is ONE transition out of
/// `initiating`, and that transition is published exactly like any other.
#[tokio::test]
async fn a_run_cancelled_before_it_began_publishes_the_one_state_it_moved_into() {
    let case = "a run the safety lever cancelled";
    let pairing = Pairing::new();
    let (url, arn) = pairing.queue("fis-cancelled-state-changes").await;
    pairing
        .rule(
            "fis-cancelled-state-changes",
            json!({ "source": [FIS_EVENT_SOURCE], "detail-type": [EXPERIMENT_STATE_CHANGE] }),
            &arn,
        )
        .await;

    let engaged = send(
        &pairing.router,
        "PATCH",
        &format!("/safetyLevers/{LEVER_ID}/state"),
        Some(json!({ "state": { "status": "engaged", "reason": "halt every run" } })),
        FALLBACK_REGION,
    )
    .await;
    assert_eq!(
        engaged.status, 200,
        "case {case:?}: expected the lever to engage, got {} with {:?}",
        engaged.status, engaged.body
    );

    let run = pairing.start_run(case, quick_action()).await;
    let settled = pairing.poll_until(case, &run.id, CANCELLED).await;
    let envelopes = pairing.drain_until(case, &url, 1).await;

    assert_timeline(
        case,
        &run,
        &settled,
        &envelopes_of(case, &envelopes, &run.id),
        &[(INITIATING, CANCELLED)],
    );
}

/// THE RULE a client that watches the queue depends on: the events arrive with NO further FIS
/// call at all. A client that keys off these events polls nothing, so a transition published
/// only by the next FIS caller would never be published.
#[tokio::test]
async fn the_events_of_a_run_arrive_without_another_fis_call() {
    let case = "a run nobody polls";
    let pairing = Pairing::new();
    let (url, arn) = pairing.queue("fis-unpolled-state-changes").await;
    pairing
        .rule(
            "fis-unpolled-state-changes",
            json!({ "source": [FIS_EVENT_SOURCE], "detail-type": [EXPERIMENT_STATE_CHANGE] }),
            &arn,
        )
        .await;

    let run = pairing.start_run(case, quick_action()).await;

    // Only the QUEUE is read from here on: no `GetExperiment`, no `ListExperiments`, nothing
    // that would materialise the run's transitions as a side effect of reporting them.
    let envelopes = pairing.drain_until(case, &url, 2).await;
    let reported: Vec<Value> = envelopes_of(case, &envelopes, &run.id)
        .into_iter()
        .map(|envelope| detail(case, envelope)["new-state"]["status"].clone())
        .collect();
    assert_eq!(
        reported,
        vec![json!(RUNNING), json!(COMPLETED)],
        "case {case:?}: expected the run's states to arrive with no FIS call, got {reported:?} \
         from {envelopes:?}"
    );
}

/// What one envelope of a state change is, read without going through [`detail`] — so the
/// `detail-type`, the `source` and the member names a rule filters on are pinned even for a
/// reader that patterns on the detail rather than on the envelope.
#[tokio::test]
async fn a_rule_patterned_on_the_detail_itself_receives_the_experiment_it_names() {
    let case = "a rule patterned on the new state";
    let pairing = Pairing::new();
    let (url, arn) = pairing.queue("fis-completed-state-changes").await;
    // The pattern filters on the event's DETAIL, which is only possible if the member names
    // are the ones FIS publishes.
    pairing
        .rule(
            "fis-completed-state-changes",
            json!({
                "source": [FIS_EVENT_SOURCE],
                "detail-type": [EXPERIMENT_STATE_CHANGE],
                "detail": { "new-state": { "status": [COMPLETED] } },
            }),
            &arn,
        )
        .await;

    let run = pairing.start_run(case, quick_action()).await;
    let settled = pairing.poll_until(case, &run.id, COMPLETED).await;
    let envelopes = pairing.drain_until(case, &url, 1).await;
    let about = envelopes_of(case, &envelopes, &run.id);
    assert_eq!(
        about.len(),
        1,
        "case {case:?}: expected only the terminal transition to match, got {about:?}"
    );
    let detail = detail(case, about[0]);
    assert_eq!(
        detail["new-state"]["status"], settled["state"]["status"],
        "case {case:?}: the matched event must report the status GetExperiment reports, got \
         {detail} against {}",
        settled["state"]
    );
    assert_eq!(
        detail["experiment-id"],
        json!(run.id),
        "case {case:?}: the matched event must name the experiment, got {detail}"
    );
}

/// The identity the harness asserts about EVERY envelope, applied to the one FIS publishes:
/// a started experiment's envelope carries the experiment id the control plane minted and the
/// template id the start was made from, and nothing a later read disagrees with.
#[tokio::test]
async fn the_envelope_names_the_experiment_and_its_template() {
    let case = "the envelope's own identity";
    let pairing = Pairing::new();
    let (url, arn) = pairing.queue("fis-envelope-identity").await;
    pairing
        .rule(
            "fis-envelope-identity",
            json!({ "source": [FIS_EVENT_SOURCE] }),
            &arn,
        )
        .await;

    let run = pairing.start_run(case, quick_action()).await;
    pairing.poll_until(case, &run.id, COMPLETED).await;
    let envelopes = pairing.drain_until(case, &url, 2).await;

    let read = get_experiment(&pairing.router, &run.id).await;
    let experiment = read.member("experiment");
    for envelope in envelopes_of(case, &envelopes, &run.id) {
        let detail = detail(case, envelope);
        assert_eq!(
            detail["experiment-id"], experiment["id"],
            "case {case:?}: an envelope must name the experiment GetExperiment reports, got \
             {detail}"
        );
        assert_eq!(
            detail["experiment-template-id"], experiment["experimentTemplateId"],
            "case {case:?}: an envelope must name the template GetExperiment reports, got \
             {detail}"
        );
    }
}

/// A reader of this suite's own harness: [`Answer`] is what every FIS call answers, and a
/// start that names a template nothing holds is refused rather than publishing anything.
#[tokio::test]
async fn a_refused_start_publishes_no_state_change() {
    let case = "a start that names no template";
    let pairing = Pairing::new();
    let (url, arn) = pairing.queue("fis-refused-start").await;
    pairing
        .rule(
            "fis-refused-start",
            json!({ "source": [FIS_EVENT_SOURCE] }),
            &arn,
        )
        .await;

    let refused: Answer = start_experiment(
        &pairing.router,
        json!({
            "clientToken": token("state-change-refused-start"),
            "experimentTemplateId": "EXTnothingholdsthis",
        }),
    )
    .await;
    assert_eq!(
        refused.status, 404,
        "case {case:?}: expected the start to be refused, got {} with {:?}",
        refused.status, refused.body
    );
    let envelopes = pairing.drain(&url).await;
    assert!(
        envelopes.is_empty(),
        "case {case:?}: a refused start moves no experiment, so it publishes nothing, got \
         {envelopes:?}"
    );
}
