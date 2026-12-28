// SPDX-License-Identifier: CC0-1.0

//! What a BURST of requests to one `CUSTOM`-authorized method — several in flight at the same
//! time, each presenting something different at the authorizer's identity source — is answered
//! with, and what each of them leaves behind.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A deployed method whose `authorizationType` is `CUSTOM` decides EVERY request from the
//! > policy the Lambda function of its `Authorizer` returned for the value THAT request carried
//! > at the authorizer's `identitySource`, evaluated against the ARN of the method addressed,
//! > and answers each request TERMINALLY — the integration's own answer where the policy allows
//! > the method, `403` with API Gateway's explicit-deny sentence where it denies it, `403` with
//! > the no-matching-allow sentence where it allows the method nowhere, and `401` where the
//! > request earned no decision. The method's integration is performed for an ADMITTED request
//! > only, so the backing function's own log group holds exactly one run per admitted request
//! > and none of a refused one, the authorizer's own function leaves one run per PRESENTED value
//! > while `authorizerResultTtlInSeconds` is `0`, and the stage writes exactly one access-log
//! > record per answered request. None of that depends on how many requests are in flight
//! > together: no request is left without an answer, and nothing of one request's verdict, run or
//! > record reaches another's.
//!
//! What this adds to the suites beside it: they drive the same decisions ONE REQUEST AT A TIME
//! ([`crate::stage_authorizer_deny_blocks_the_backend`] for each verdict and the record's whole
//! rendering, [`crate::stage_authorizer_evidence_is_complete_when_the_client_is_answered`] for the
//! instant the evidence exists at, [`crate::stage_authorizer_absence_holds_under_repetition`] for
//! a long SEQUENCE of them). A client of a deployed stage does not queue its calls, and neither
//! does the front door that serves them: this suite issues each leg of a burst on a task of its
//! own, which is what a sequential driving cannot show — that every leg is ANSWERED at all rather
//! than left waiting, that the answer a leg gets is the verdict ITS OWN value earned, and that the
//! evidence of a burst is one record per leg and one backend run per ADMITTED leg rather than a
//! count that drifts when the legs overlap.
//!
//! The rows differ along what the rule generalises over: the MIX of verdicts in one burst
//! (refusals only, admissions only, and both together), WHAT the legs present (an `Allow` naming
//! the invoked method, an explicit `Deny`, an `Allow` naming another method of the same api,
//! nothing at the identity source, and a function that fails the call), HOW MANY are in flight
//! (two, three, four and a wider burst carrying every presentation twice) and HOW a leg addresses
//! the stage (the api's own invoke host, and the emulator's endpoint with the api in the path).
//!
//! The api, the two functions, the authorizer with its caching disabled, the deployment and the
//! stage's access logging are [`crate::stage_authorizer_deny_blocks_the_backend`]'s wiring and the
//! dispatch is
//! [`crate::stage_authorizer_evidence_is_complete_when_the_client_is_answered`]'s, reused rather
//! than written again, so no suite of this family can disagree with another about the stage under
//! test or about what a presented value earns.
//!
//! Only a cross-service suite can pin this: the api, the authorizer record, the stage and its
//! logging configuration are API Gateway's, both functions and the grants that admit their
//! invocation are AWS Lambda's, and the groups every run and record lands in are CloudWatch Logs'
//! — all three on ONE engine, as `core/router/src/lib.rs` mounts them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_authorizer_deny_blocks_the_backend::{
    delivered, deployed, emulator, ACCESS_GROUP, AUTHORIZER_FUNCTION, BACKEND_FUNCTION,
    BACKEND_MARKER, EXPLICIT_DENY, NOT_AUTHORIZED, RESOURCE_PATH, STAGE, UNAUTHORIZED_MESSAGE,
};
use crate::stage_authorizer_evidence_is_complete_when_the_client_is_answered::{
    backend_runs, invoke, Addressing, Answered, Row,
};

/// How long ONE leg of a burst is given to be answered before this suite calls it unanswered.
///
/// It bounds nothing the rule is about — every verdict is computed in process, with no clock-owed
/// transition to wait for — so it is far longer than a loaded host needs and tight for nothing.
/// What it pins is that a leg RETURNS a terminal answer rather than leaving its client waiting,
/// which is the one outcome a client of a protected api cannot act on.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// How long the reads after a burst wait for the evidence of its legs to be readable, and how
/// often they look. Generous: the wait is on the CONDITION — deliveries two other services make —
/// and nothing here is graded on how fast the host runs. Each wait is followed by an assertion of
/// the EXACT count, so a group holding more than the burst owes fails rather than satisfying it.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// What opens the record of one run of a function, which is how a run of the AUTHORIZER's own
/// function is counted in its group: Lambda's platform frame for the run it served.
const RUN_OPENED: &str = "START RequestId";

/// One burst: the legs that are in flight together.
struct Burst {
    case: &'static str,
    legs: &'static [Row],
}

/// The legs of each burst. The authorizer's function denies every value starting with `deny`,
/// names another method of the api for one starting with `other`, fails the call for `fail-me`
/// and allows the method addressed for anything else — the one function every suite of this
/// family drives.
static BURSTS: &[Burst] = &[
    Burst {
        case: "two refusals of different classes in flight together, before anything has run",
        legs: &[
            Row {
                case: "an explicit deny",
                token: Some("deny-me"),
                addressing: Addressing::InvokeHost,
                status: 403,
                message: Some(EXPLICIT_DENY),
                backend_runs: false,
            },
            Row {
                case: "a policy allowing another method of the same api",
                token: Some("other-method"),
                addressing: Addressing::InvokeHost,
                status: 403,
                message: Some(NOT_AUTHORIZED),
                backend_runs: false,
            },
        ],
    },
    Burst {
        case: "three admissions in flight together, each carrying its own marker",
        legs: &[
            Row {
                case: "the first admitted leg",
                token: Some("allow-me"),
                addressing: Addressing::InvokeHost,
                status: 200,
                message: None,
                backend_runs: true,
            },
            Row {
                case: "the second admitted leg",
                token: Some("allow-me"),
                addressing: Addressing::InvokeHost,
                status: 200,
                message: None,
                backend_runs: true,
            },
            Row {
                case: "the third admitted leg, reached with the endpoint carried in the path",
                token: Some("allow-me"),
                addressing: Addressing::EndpointInThePath,
                status: 200,
                message: None,
                backend_runs: true,
            },
        ],
    },
    Burst {
        case: "refusals and admissions in flight together",
        legs: &[
            Row {
                case: "an explicit deny beside an admitted leg",
                token: Some("deny-me"),
                addressing: Addressing::InvokeHost,
                status: 403,
                message: Some(EXPLICIT_DENY),
                backend_runs: false,
            },
            Row {
                case: "an admitted leg beside the refusals",
                token: Some("allow-me"),
                addressing: Addressing::InvokeHost,
                status: 200,
                message: None,
                backend_runs: true,
            },
            Row {
                case: "a request carrying nothing at the identity source",
                token: None,
                addressing: Addressing::InvokeHost,
                status: 401,
                message: Some(UNAUTHORIZED_MESSAGE),
                backend_runs: false,
            },
            Row {
                case: "a value whose function refuses the call with the Unauthorized error",
                token: Some("fail-me"),
                addressing: Addressing::InvokeHost,
                status: 401,
                message: Some(UNAUTHORIZED_MESSAGE),
                backend_runs: false,
            },
        ],
    },
    Burst {
        case: "a wider burst carrying every presentation twice",
        legs: &[
            Row {
                case: "an explicit deny",
                token: Some("deny-me"),
                addressing: Addressing::InvokeHost,
                status: 403,
                message: Some(EXPLICIT_DENY),
                backend_runs: false,
            },
            Row {
                case: "an explicit deny again",
                token: Some("deny-you"),
                addressing: Addressing::EndpointInThePath,
                status: 403,
                message: Some(EXPLICIT_DENY),
                backend_runs: false,
            },
            Row {
                case: "a policy allowing another method of the same api",
                token: Some("other-method"),
                addressing: Addressing::InvokeHost,
                status: 403,
                message: Some(NOT_AUTHORIZED),
                backend_runs: false,
            },
            Row {
                case: "a policy allowing another method of the same api again",
                token: Some("other-way"),
                addressing: Addressing::InvokeHost,
                status: 403,
                message: Some(NOT_AUTHORIZED),
                backend_runs: false,
            },
            Row {
                case: "a request carrying nothing at the identity source",
                token: None,
                addressing: Addressing::InvokeHost,
                status: 401,
                message: Some(UNAUTHORIZED_MESSAGE),
                backend_runs: false,
            },
            Row {
                case: "a second request carrying nothing at the identity source",
                token: None,
                addressing: Addressing::EndpointInThePath,
                status: 401,
                message: Some(UNAUTHORIZED_MESSAGE),
                backend_runs: false,
            },
            Row {
                case: "an admitted leg",
                token: Some("allow-me"),
                addressing: Addressing::InvokeHost,
                status: 200,
                message: None,
                backend_runs: true,
            },
            Row {
                case: "a second admitted leg",
                token: Some("allow-you"),
                addressing: Addressing::EndpointInThePath,
                status: 200,
                message: None,
                backend_runs: true,
            },
        ],
    },
];

/// Every leg of one burst, issued CONCURRENTLY and collected in the order the legs are written.
///
/// Each leg is its own task, so none of them waits for another to be answered first, and each
/// carries its OWN [`ANSWERED_WITHIN`] deadline INSIDE that task — started when the request is
/// issued rather than when this function gets round to reading its answer — so a leg that never
/// terminates is reported as unanswered whatever the legs written before it did.
async fn burst(
    router: &Arc<MultiServiceRouter>,
    api: &str,
    case: &str,
    legs: &'static [Row],
    markers: &[String],
) -> Vec<Answered> {
    let dispatched: Vec<_> = legs
        .iter()
        .zip(markers)
        .map(|(leg, marker)| {
            let router = Arc::clone(router);
            let api = api.to_string();
            let marker = marker.clone();
            tokio::spawn(async move {
                tokio::time::timeout(ANSWERED_WITHIN, invoke(&router, &api, &marker, leg)).await
            })
        })
        .collect();
    let mut answers = Vec::with_capacity(legs.len());
    for (leg, dispatched) in legs.iter().zip(dispatched) {
        let answer = dispatched
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the leg {:?} did not run: {error}", leg.case)
            })
            .unwrap_or_else(|_| {
                panic!(
                    "case {case:?}: the leg {:?} was not answered within {ANSWERED_WITHIN:?}; a \
                     request to a CUSTOM-authorized method must be answered terminally",
                    leg.case
                )
            });
        answers.push(answer);
    }
    answers
}

/// Assert what one leg of `case` was answered: the status its own presented value earned, and
/// either the sentence of that refusal or the integration's own answer naming THIS leg's marker.
fn assert_leg(case: &str, leg: &Row, marker: &str, answer: &Answered) {
    assert_eq!(
        answer.status,
        leg.status,
        "case {case:?}: leg {:?}: expected HTTP {} from the stage, got {} with {:?}",
        leg.case,
        leg.status,
        answer.status,
        answer.text()
    );
    match leg.message {
        Some(sentence) => assert_eq!(
            answer.message(),
            sentence,
            "case {case:?}: leg {:?}: expected the refusal {sentence:?}, got {:?}",
            leg.case,
            answer.text()
        ),
        None => assert_eq!(
            answer.json(),
            json!({ "ran": marker }),
            "case {case:?}: leg {:?}: expected the integration's own answer for {marker:?}, got \
             {:?}",
            leg.case,
            answer.text()
        ),
    }
}

/// The messages `group` holds, read once; an empty list for a group CloudWatch Logs holds none of
/// under that name, which is what "nothing has ever run" looks like to a client.
async fn held(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    delivered(router, group).await.unwrap_or_default()
}

/// Look in `group` until at least `owed` of its messages satisfy `wanted`, and answer every
/// message the group holds; whatever it holds once the deadline passes, so the assertion that
/// follows states what was found rather than this wait doing it.
async fn awaited(
    router: &MultiServiceRouter,
    group: &str,
    owed: usize,
    wanted: impl Fn(&str) -> bool,
) -> Vec<String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let messages = held(router, group).await;
        let found = messages
            .iter()
            .filter(|message| wanted(message))
            .count();
        if found >= owed || Instant::now() >= deadline {
            return messages;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// How many of `messages` carry `term`.
fn carrying(messages: &[String], term: &str) -> usize {
    messages
        .iter()
        .filter(|message| message.contains(term))
        .count()
}

/// RULE: every leg of a burst of requests to a `CUSTOM`-authorized method is answered with the
/// verdict ITS OWN presented value earned, the method's integration runs for the admitted legs
/// only, and the burst leaves one access-log record per leg, one backend run per admitted leg and
/// one authorizer run per presented value — however many legs are in flight together.
#[tokio::test]
async fn every_leg_of_a_burst_is_answered_by_its_own_value_and_leaves_its_own_evidence() {
    let mut router = emulator();
    let api = deployed(&router).await;
    let backend_group = format!("/aws/lambda/{BACKEND_FUNCTION}");
    let authorizer_group = format!("/aws/lambda/{AUTHORIZER_FUNCTION}");

    // Nothing has been asked of the stage yet, so neither function has left anything behind: every
    // count below is this run's own doing.
    for group in [&backend_group, &authorizer_group] {
        let before = held(&router, group).await;
        assert!(
            before.is_empty(),
            "before any request: expected {group:?} to hold nothing, got {before:?}"
        );
    }

    // Cumulative over the bursts: what the stage has answered, what the integration has run for,
    // and how often the authorizer's own function has been asked.
    let mut answered = 0_usize;
    let mut admitted = 0_usize;
    let mut presented = 0_usize;
    // Every request id the stage has reported, which no two requests may share.
    let mut request_ids: BTreeSet<String> = BTreeSet::new();

    for (index, row) in BURSTS.iter().enumerate() {
        let case = row.case;
        let markers: Vec<String> = (0..row.legs.len())
            .map(|leg| format!("marker-{index}-{leg}"))
            .collect();

        // The legs arrive on a router that VERIFIES request signatures, as the emulator does when
        // it is started with request authentication on: a client of a custom-authorized method
        // presents no credential, and the stage's own work — the authorizer's invocation, the
        // integration's and the log deliveries — is made over the in-process transport under the
        // emulator's own credentials. The suite's own reads carry no real signature, so
        // verification goes back off for them once every leg has been answered.
        router.set_request_authentication(true);
        let shared = Arc::new(router);
        let answers = burst(&shared, &api, case, row.legs, &markers).await;
        let mut router_back = Arc::into_inner(shared)
            .unwrap_or_else(|| panic!("case {case:?}: every leg of the burst has finished"));
        router_back.set_request_authentication(false);
        router = router_back;

        for ((leg, marker), answer) in row.legs.iter().zip(&markers).zip(&answers) {
            assert_leg(case, leg, marker, answer);
            let request_id = answer.request_id.clone().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: leg {:?}: the answer reported no request id",
                    leg.case
                )
            });
            assert!(
                request_ids.insert(request_id.clone()),
                "case {case:?}: leg {:?}: the id {request_id:?} was already reported for another \
                 request",
                leg.case
            );
            answered += 1;
            if leg.backend_runs {
                admitted += 1;
            }
            if leg.token.is_some() {
                presented += 1;
            }
        }

        // The stage's own records: one per request it has answered, and the id of each leg of this
        // burst appearing exactly once among them.
        let records = awaited(&router, ACCESS_GROUP, answered, |_| true).await;
        assert_eq!(
            records.len(),
            answered,
            "case {case:?}: expected {ACCESS_GROUP:?} to hold {answered} record(s) once the burst \
             was answered, got {records:?}"
        );
        for ((leg, answer), marker) in row.legs.iter().zip(&answers).zip(&markers) {
            let request_id = answer.request_id.clone().unwrap_or_default();
            let mine: Vec<&String> = records
                .iter()
                .filter(|message| message.contains(&request_id))
                .collect();
            assert_eq!(
                mine.len(),
                1,
                "case {case:?}: leg {:?}: expected exactly one record of {request_id:?} in \
                 {ACCESS_GROUP:?}, got {records:?}",
                leg.case
            );
            let logged: Value = serde_json::from_str(mine[0]).unwrap_or(Value::Null);
            assert_eq!(
                logged,
                json!({
                    "requestId": request_id,
                    "path": format!("/{STAGE}/{RESOURCE_PATH}"),
                    "status": leg.status.to_string(),
                    "principal": principal(leg),
                }),
                "case {case:?}: leg {:?}: expected the stage's own record of the leg carrying \
                 {marker:?}, got {:?}",
                leg.case,
                mine[0]
            );
        }

        // What the BACKEND ran: one run per admitted leg and not one more, each admitted leg's own
        // marker once, and no refused leg's marker at all.
        let runs = awaited(&router, &backend_group, admitted, |message| {
            message.contains(BACKEND_MARKER)
        })
        .await;
        let marked = backend_runs(&runs);
        assert_eq!(
            marked.len(),
            admitted,
            "case {case:?}: expected {admitted} run(s) of the backend in {backend_group:?} once \
             the burst was answered, got {runs:?}"
        );
        for (leg, marker) in row.legs.iter().zip(&markers) {
            let wanted = format!("{BACKEND_MARKER} {marker}");
            let ran = carrying(&marked, &wanted);
            assert_eq!(
                ran,
                usize::from(leg.backend_runs),
                "case {case:?}: leg {:?}: expected {} run(s) of the backend for {marker:?}, got \
                 the group {backend_group:?} holding {runs:?}",
                leg.case,
                usize::from(leg.backend_runs)
            );
        }

        // And the AUTHORIZER's own function: asked once per value PRESENTED to it, because the
        // authorizer holds no result at all ("if it equals 0, authorization caching is disabled")
        // — never once per burst, and never for a leg that presented nothing.
        let decisions = awaited(&router, &authorizer_group, presented, |message| {
            message.contains(RUN_OPENED)
        })
        .await;
        assert_eq!(
            carrying(&decisions, RUN_OPENED),
            presented,
            "case {case:?}: expected {presented} run(s) of the authorizer's function in \
             {authorizer_group:?} once the burst was answered, got {decisions:?}"
        );
    }
}

/// The principal a leg published, as the record's own format reports it: a request the authorizer
/// never admitted publishes none, which an unresolved reference renders as the placeholder AWS
/// writes an access-log field it has no value for as.
fn principal(leg: &Row) -> String {
    match leg.message {
        Some(_) => service_common::api_gateway_access_logs::UNRESOLVED_VALUE.to_string(),
        None => format!("principal-{}", leg.token.unwrap_or_default()),
    }
}
