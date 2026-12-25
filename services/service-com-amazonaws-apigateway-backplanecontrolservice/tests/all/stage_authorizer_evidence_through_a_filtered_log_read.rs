// SPDX-License-Identifier: CC0-1.0

//! What a client WATCHING a `CUSTOM`-authorized stage reads, through the NARROWED log reads such
//! a watch is made with.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > Every observable a request to a `CUSTOM`-authorized method of a deployed stage leaves is
//! > found by the SELECTIVE read a watching client makes — `FilterLogEvents` narrowed by a
//! > `filterPattern` naming the line it is looking for — and by that read alone:
//! >
//! > * the backing function's own group reports NOTHING for the line a refused request would
//! >   have printed, both while nothing has been admitted (where the group does not exist at
//! >   all, so the narrowed read is refused rather than served an empty page) and after other
//! >   requests have run, and exactly ONE event for an admitted request's own line;
//! > * the AUTHORIZER's own group reports one run of its function per PRESENTED value — a
//! >   create stating `authorizerResultTtlInSeconds` `0` holds no result, so every presentation
//! >   reaches the function, and a request carrying nothing at the identity source reaches none
//! >   — which is what tells a refusal the authorizer MADE from a request that never arrived;
//! > * the destination the stage's `accessLogSettings` name reports exactly ONE record for the
//! >   id the answer reported, carrying that id, the status the request was answered with and
//! >   the STAGE-QUALIFIED path addressed.
//! >
//! > Each of those reads answers the same when it is narrowed by a `startTime` as well: an event
//! > is stamped with the instant it HAPPENED, so everything one request left lies in a window a
//! > client opened before sending it.
//!
//! Why the narrowed read is its own level, beside the suites that read each group whole
//! ([`crate::stage_authorizer_deny_blocks_the_backend`] pins the decisions and the record's whole
//! rendering, [`crate::stage_authorizer_absence_holds_under_repetition`] pins that looking again
//! changes nothing, and [`crate::stage_authorizer_held_default_result_ttl_spares_the_backend`]
//! pins the held half of the same gate): a client proving "the refused request never reached the
//! backend" does not list a group and read it — it asks CloudWatch Logs, repeatedly, for the
//! events matching the line the backend prints, and believes the absence only because that same
//! query is what finds an admitted run. Under that reading two defects an unnarrowed read cannot
//! see become visible: a selection that answers events it was not asked for (so every absence is
//! vacuous and an admitted run is indistinguishable from a refused one), and a selection that
//! answers nothing whatever ran (so the presence half never becomes true and a watch on it never
//! ends). The negative-control term below — a word no handler of this wiring prints — is what
//! tells those two apart from a working selection. The same goes for the stage's own record: a
//! watch finds it by the id the client was answered with, so a record the search cannot reach by
//! that id is a record the client cannot correlate.
//!
//! The rows differ along what the rule generalises over: WHAT the authorizer's function returned
//! for the presented value (an explicit `Deny`, an `Allow` naming another method of the same
//! api, an `Allow` naming the invoked one), whether the identity source is carried at all, and
//! WHERE in the sequence the request sits — refusals before anything has ever run, where the
//! backing function's group does not exist; the admitted call that brings it into being;
//! refusals after it, where it exists and holds another request's line; and a second admitted
//! call after those.
//!
//! `FilterLogEvents$filterPattern` is "the filter pattern to use. If not provided, all the
//! events are matched" — a `"…"` term of that syntax being the text a matching event carries —
//! `FilterLogEvents$startTime` is "the start of the time range […] Events with a timestamp before
//! this time are not returned", and "By default, Lambda functions send logs to a default log
//! group named `/aws/lambda/<function name>`" (`LoggingConfig$LogGroup`) is what makes a run of
//! either function readable at all.
//!
//! Only a cross-service suite can pin this: the api, the authorizer record, the stage and its
//! logging configuration are API Gateway's, both functions and the grants that admit their
//! invocation are AWS Lambda's, and the groups every piece of evidence is read from — together
//! with the selection over them — are CloudWatch Logs' — all three on ONE engine, as
//! `core/router/src/lib.rs` mounts them.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_authorizer_deny_blocks_the_backend::{
    delivered, deployed, emulator, logs, ACCESS_GROUP, AUTHORIZER_FUNCTION, BACKEND_FUNCTION,
    BACKEND_MARKER, EXPLICIT_DENY, NOT_AUTHORIZED, RESOURCE_PATH, STAGE, UNAUTHORIZED_MESSAGE,
};
use crate::stage_authorizer_evidence_is_complete_when_the_client_is_answered::{
    invoke, Addressing, Row,
};

/// How long this suite waits for another service's own delivery to become readable, and how
/// often it looks. Generous: the wait is on the CONDITION, and nothing here is graded on how
/// fast the host runs.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// What opens the record of one run of a function, which is how a run of the AUTHORIZER's own
/// function is counted in its group: Lambda's platform frame for the run it served.
const RUN_OPENED: &str = "START RequestId";

/// The negative control: a term no handler of this wiring prints, so a read narrowed by it must
/// report nothing however much either group holds. Without it an absence could be the read
/// failing rather than the backend not having run.
const NEVER_PRINTED: &str = "BACKEND-DECLINED";

/// One beat of the sequence: the request, and how many times the authorizer's own function has
/// been asked once that request has been answered.
struct Beat {
    request: Row,
    /// The cumulative number of runs of the AUTHORIZER's function. Caching is disabled, so it
    /// grows for every PRESENTED value — but not for a request that presents nothing at all,
    /// which reaches no function.
    authorizer_runs: usize,
}

/// The sequence the rule is asserted over, in the order it is driven. The authorizer's function
/// denies every value starting with `deny`, names another method of the api for one starting
/// with `other`, and allows the method addressed for anything else.
const SEQUENCE: &[Beat] = &[
    Beat {
        request: Row {
            case: "an explicit deny before anything has ever run",
            token: Some("deny-me"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(EXPLICIT_DENY),
            backend_runs: false,
        },
        authorizer_runs: 1,
    },
    Beat {
        request: Row {
            case: "a request carrying nothing at the identity source",
            token: None,
            addressing: Addressing::InvokeHost,
            status: 401,
            message: Some(UNAUTHORIZED_MESSAGE),
            backend_runs: false,
        },
        authorizer_runs: 1,
    },
    Beat {
        request: Row {
            case: "a policy allowing another method of the same api",
            token: Some("other-method"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(NOT_AUTHORIZED),
            backend_runs: false,
        },
        authorizer_runs: 2,
    },
    Beat {
        request: Row {
            case: "the admitted call, which brings the backend's own group into being",
            token: Some("allow-me"),
            addressing: Addressing::InvokeHost,
            status: 200,
            message: None,
            backend_runs: true,
        },
        authorizer_runs: 3,
    },
    Beat {
        request: Row {
            case: "the same explicit deny once that group exists and holds another request's line",
            token: Some("deny-me"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(EXPLICIT_DENY),
            backend_runs: false,
        },
        authorizer_runs: 4,
    },
    Beat {
        request: Row {
            case: "a second admitted call, reached with the endpoint carried in the path",
            token: Some("allow-me"),
            addressing: Addressing::EndpointInThePath,
            status: 200,
            message: None,
            backend_runs: true,
        },
        authorizer_runs: 5,
    },
];

/// `text` as the `"…"` term of the filter-pattern syntax that names it, which is how a watching
/// client asks for the events carrying a line it knows the text of.
fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}

/// This instant in the epoch milliseconds `FilterLogEvents$startTime` and a stored event's own
/// `timestamp` are counted in, which is what a client watching from "now" opens its window at.
fn epoch_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis())
            .unwrap_or_default(),
    )
    .unwrap_or(i64::MAX)
}

/// The events `FilterLogEvents` reports for `group` narrowed by `pattern`, each as the record's
/// own text — a record is delivered closed by the line break the write that produced it ended
/// with, which belongs to the record rather than to its text.
///
/// `None` is a group CloudWatch Logs holds none of under that name, which it answers the
/// modelled `ResourceNotFoundException` for rather than an empty page: that is what "nothing has
/// ever run" looks like to a client narrowing a read of a function's default group. Any other
/// refusal is a failure of the read itself and fails the case.
async fn matching(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    pattern: &str,
) -> Option<Vec<String>> {
    matching_since(router, case, group, pattern, None).await
}

/// [`matching`] narrowed by `since` as well — `FilterLogEvents$startTime`, "the start of the time
/// range [...] Events with a timestamp before this time are not returned" — which is the read a
/// client watching from a moment it noted makes. An event is stamped with the instant it
/// HAPPENED, so everything one request left is inside a window opened before that request was
/// sent.
async fn matching_since(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    pattern: &str,
    since: Option<i64>,
) -> Option<Vec<String>> {
    let mut request = json!({ "logGroupName": group, "filterPattern": pattern });
    if let Some(from) = since {
        request["startTime"] = json!(from);
    }
    let (status, body) = logs(router, "FilterLogEvents", request).await;
    if status != 200 {
        assert!(
            body.to_string().contains("ResourceNotFoundException"),
            "case {case:?}: expected FilterLogEvents on {group:?} for {pattern:?} to be served, \
             or refused as a group nothing has created yet, got {status} with {body}"
        );
        return None;
    }
    Some(
        body.get("events")
            .and_then(Value::as_array)
            .map(|events| {
                events
                    .iter()
                    .map(|event| {
                        let message = event
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        message.strip_suffix('\n').unwrap_or(message).to_string()
                    })
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// Look in `group` for `pattern` until the narrowed read reports at least `owed` events, and
/// answer what it reported; whatever it reports once the deadline passes, so the assertion that
/// follows states what was found rather than this wait doing it.
///
/// A wait on the CONDITION — the delivery of a run's log and of the stage's record are other
/// services' work — and the only wait in this suite: every absence below is read with nothing
/// awaited.
async fn awaited(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    pattern: &str,
    owed: usize,
) -> Vec<String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let found = matching(router, case, group, pattern)
            .await
            .unwrap_or_default();
        if found.len() >= owed || Instant::now() >= deadline {
            return found;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: the watch a client makes over a `CUSTOM`-authorized stage — a `FilterLogEvents` narrowed
/// by the line it is looking for — finds an admitted request's run, the authorizer's own run for
/// every presented value and the stage's record of the answer, and finds nothing of a refused
/// request's run, whether or not the backing function's group exists at all.
#[tokio::test]
async fn the_narrowed_read_a_watching_client_makes_finds_each_answers_own_evidence() {
    let mut router = emulator();
    let api = deployed(&router).await;
    let backend_group = format!("/aws/lambda/{BACKEND_FUNCTION}");
    let authorizer_group = format!("/aws/lambda/{AUTHORIZER_FUNCTION}");

    // Nothing has been asked of the stage yet: neither function has run, so CloudWatch Logs holds
    // no group for either of them and every absence below is this run's own doing.
    for group in [&backend_group, &authorizer_group] {
        let before = matching(&router, "before any request", group, &quoted(RUN_OPENED)).await;
        assert!(
            before.is_none(),
            "before any request: expected the narrowed read of {group:?} to be refused as a group \
             nothing has created yet, got {before:?}"
        );
    }

    let mut answered = 0_usize;
    let mut admitted = 0_usize;
    for (index, beat) in SEQUENCE.iter().enumerate() {
        let row = &beat.request;
        let case = row.case;
        let marker = format!("marker-{index}");

        // The window a client watching this request opens: every event the request leaves is
        // stamped with the instant it happened, so all of it lies at or after this one.
        let watched_from = epoch_millis();

        // The invoke is answered on a router that VERIFIES request signatures, as the emulator
        // does when it is started with request authentication on; the suite's own reads carry no
        // real signature, so verification goes back off for them.
        router.set_request_authentication(true);
        let answer = invoke(&router, &api, &marker, row).await;
        router.set_request_authentication(false);
        answered += 1;
        if row.backend_runs {
            admitted += 1;
        }

        assert_eq!(
            answer.status,
            row.status,
            "case {case:?}: expected HTTP {} from the stage, got {} with {:?}",
            row.status,
            answer.status,
            answer.text()
        );
        match row.message {
            Some(sentence) => assert_eq!(
                answer.message(),
                sentence,
                "case {case:?}: expected the refusal {sentence:?}, got {:?}",
                answer.text()
            ),
            None => assert_eq!(
                answer.json(),
                json!({ "ran": marker }),
                "case {case:?}: expected the integration's own answer for {marker:?}, got {:?}",
                answer.text()
            ),
        }
        let request_id = answer
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer reported no request id"));

        // The stage's record of THIS request, found the way a client correlates one: by the id it
        // was answered with. Exactly one, carrying that id, the status and the stage-qualified
        // path.
        let records = awaited(&router, case, ACCESS_GROUP, &quoted(&request_id), 1).await;
        assert_eq!(
            records.len(),
            1,
            "case {case:?}: expected exactly one access-log record found by {request_id:?} in \
             {ACCESS_GROUP:?}, got {records:?}"
        );
        let logged: Value = serde_json::from_str(records[0].trim()).unwrap_or(Value::Null);
        for (member, expected) in [
            ("requestId", request_id.clone()),
            ("status", row.status.to_string()),
            ("path", format!("/{STAGE}/{RESOURCE_PATH}")),
        ] {
            let stated = logged.get(member).and_then(Value::as_str);
            assert_eq!(
                stated,
                Some(expected.as_str()),
                "case {case:?}: expected the record's {member:?} to carry {expected:?}, got \
                 {records:?}"
            );
        }

        // The same record, read by a client watching from the moment before it sent the request:
        // the record is stamped with the instant the stage wrote it, so the window holds it.
        let within = matching_since(
            &router,
            case,
            ACCESS_GROUP,
            &quoted(&request_id),
            Some(watched_from),
        )
        .await
        .unwrap_or_default();
        assert_eq!(
            within,
            records,
            "case {case:?}: expected the record of {request_id:?} to lie in the window opened \
             before the request ({watched_from}), got {within:?}"
        );

        // What the BACKEND ran, asked for by the line it prints for THIS request: one event for an
        // admitted call and none for a refused one.
        let own_line = format!("{BACKEND_MARKER} {marker}");
        let owed = usize::from(row.backend_runs);
        let found = awaited(&router, case, &backend_group, &quoted(&own_line), owed).await;
        assert_eq!(
            found.len(),
            owed,
            "case {case:?}: expected {owed} event(s) matching {own_line:?} in {backend_group:?}, \
             got {found:?}"
        );
        if row.backend_runs {
            assert_eq!(
                found[0], own_line,
                "case {case:?}: expected the matched event to be the backend's own line, got \
                 {found:?}"
            );
            // And that run, too, lies in the window the client watched from.
            let ran_within = matching_since(
                &router,
                case,
                &backend_group,
                &quoted(&own_line),
                Some(watched_from),
            )
            .await
            .unwrap_or_default();
            assert_eq!(
                ran_within, found,
                "case {case:?}: expected the run matching {own_line:?} to lie in the window \
                 opened before the request ({watched_from}), got {ran_within:?}"
            );
        }

        if admitted == 0 {
            // Nothing has been admitted yet, so the absence above is a group that is not there at
            // all rather than a page that came back empty.
            let unmade = matching(&router, case, &backend_group, &quoted(&own_line)).await;
            assert!(
                unmade.is_none(),
                "case {case:?}: expected {backend_group:?} to be refused as a group no run has \
                 created, got {unmade:?}"
            );
        } else {
            // The group exists and holds the admitted runs' lines: a term no handler prints is
            // still found nowhere, which is what makes every absence above the selection's answer
            // and not the read's failure.
            let control = matching(&router, case, &backend_group, &quoted(NEVER_PRINTED)).await;
            assert_eq!(
                control,
                Some(Vec::new()),
                "case {case:?}: expected the narrowed read of {backend_group:?} for \
                 {NEVER_PRINTED:?} to report no event, got {control:?}"
            );
        }

        // The AUTHORIZER's own runs, counted through the same narrowed read: one per presented
        // value, which is what says the refusal was MADE rather than the request never arriving.
        let runs = awaited(
            &router,
            case,
            &authorizer_group,
            &quoted(RUN_OPENED),
            beat.authorizer_runs,
        )
        .await;
        assert_eq!(
            runs.len(),
            beat.authorizer_runs,
            "case {case:?}: expected {} run(s) of the authorizer's own function in \
             {authorizer_group:?}, got {runs:?}",
            beat.authorizer_runs
        );
    }

    // Over the whole sequence: one record per answered request in the destination, and one run of
    // the backend per admitted request in its group — the same counts the narrowed reads above
    // found one answer at a time.
    let records = delivered(&router, ACCESS_GROUP).await.unwrap_or_default();
    assert_eq!(
        records.len(),
        answered,
        "the whole sequence: expected one access-log record per answered request ({answered}), got \
         {records:?}"
    );
    let runs = matching(
        &router,
        "the whole sequence",
        &backend_group,
        &quoted(BACKEND_MARKER),
    )
    .await
    .unwrap_or_default();
    assert_eq!(
        runs.len(),
        admitted,
        "the whole sequence: expected one run of the backend per admitted request ({admitted}), \
         got {runs:?}"
    );
}
