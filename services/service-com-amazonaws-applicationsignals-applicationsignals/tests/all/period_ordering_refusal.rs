// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the ONE sentence every time-ranged read refuses a period that does
//! not run forwards with, and of how that sentence names the period.
//!
//! The rule under test: a read whose requested period does not run forwards is refused with
//! `ValidationException` (HTTP 400) and one sentence naming the two bounds it was given —
//! `Invalid start time <start> and end time <end> provided: start time must be before end
//! time`, with each bound printed as a calendar date in UTC (`Sun Sep 06 02:00:00 UTC 2026`),
//! the way a Java-based validation layer prints a `Date`. So the sentence reads the same for
//! every read that takes a period and for whichever documented wire form the instants arrived
//! in — the epoch-seconds number a JSON body carries or the RFC-3339 `date-time` a query
//! string carries — while the two bounds it names are the period the caller asked about.
//!
//! The rows span what the rendering has to hold over: instants across the calendar
//! (every second month of a year, a leap day, midnight and a non-midnight time of day),
//! instants before the epoch, and an instant carrying a sub-second part — which the calendar
//! rendering drops, so both bounds of that row read alike. Each row also pins the other half
//! of the rule: the RFC-3339 `date-time` the request spelled its bounds in appears nowhere in
//! the message.
//!
//! The operations are driven in pairs so BOTH bindings of the period are covered: `GetService`
//! and `ListServices` take it in the query string, `ListServiceStates` and `ListEntityEvents`
//! in the JSON body.
//!
//! The rows and the request helpers are this suite's, and the sibling suite that pins the
//! instants a SERVED read states (`stated_instant_rendering`) drives the same rows through
//! them, so the two cannot disagree about which instants are being asked about.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The SigV4 credential scope routes the request to this service. Signature verification
/// is off (see `set_request_authentication`), so the signature bytes are never read.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-2/application-signals/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The region in [`AUTHORIZATION`].
const REGION: &str = "eu-west-2";

/// The sentence a period that does not run forwards is refused with, for a period running
/// from `start` to `end`: the fixed halves around the two bounds, each printed as a calendar
/// date in UTC (the `dated` rendering each row carries).
fn ordering_refusal(start: &Instant, end: &Instant) -> String {
    format!(
        "Invalid start time {} and end time {} provided: start time must be before end time",
        start.dated, end.dated
    )
}

/// A router with just this service mounted on a fresh engine.
pub(crate) fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_applicationsignals_applicationsignals::EmulatedService::new(engine),
    );
    router
}

/// Send one request and return its status and parsed JSON body (`Value::Null` when empty).
pub(crate) async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Vec::new, |body| {
        serde_json::to_vec(&body).expect("serialize the request body")
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://application-signals.{REGION}.amazonaws.com{uri}"
        ))
        .header("content-type", "application/json")
        .header("authorization", AUTHORIZATION)
        .body(bytes::Bytes::from(payload))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One instant: the epoch seconds a JSON body carries it as, the RFC-3339 `date-time` a
/// query string carries it as, and the `java.util.Date` form of the same instant — the
/// rendering a refusal names it by.
pub(crate) struct Instant {
    pub(crate) seconds: f64,
    pub(crate) date_time: &'static str,
    pub(crate) dated: &'static str,
}

/// One refused period: a `start` that is not before its `end`.
pub(crate) struct Case {
    pub(crate) case: &'static str,
    pub(crate) start: Instant,
    pub(crate) end: Instant,
}

/// Every refused period this suite drives.
///
/// The paired months walk a year, on the first of each second month of 2026 (`1788660000` is
/// `2026-09-06T02:00:00Z`, the instant the issue's recorded refusal named, so the row stepping
/// is anchored on a known second); the remaining rows add a leap day, a non-midnight time of
/// day, two instants before the epoch and a sub-second part.
pub(crate) fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "February back to January",
            start: Instant {
                seconds: 1_769_904_000.0,
                date_time: "2026-02-01T00:00:00Z",
                dated: "Sun Feb 01 00:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_767_225_600.0,
                date_time: "2026-01-01T00:00:00Z",
                dated: "Thu Jan 01 00:00:00 UTC 2026",
            },
        },
        Case {
            case: "April back to March",
            start: Instant {
                seconds: 1_775_001_600.0,
                date_time: "2026-04-01T00:00:00Z",
                dated: "Wed Apr 01 00:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_772_323_200.0,
                date_time: "2026-03-01T00:00:00Z",
                dated: "Sun Mar 01 00:00:00 UTC 2026",
            },
        },
        Case {
            case: "June back to May",
            start: Instant {
                seconds: 1_780_272_000.0,
                date_time: "2026-06-01T00:00:00Z",
                dated: "Mon Jun 01 00:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_777_593_600.0,
                date_time: "2026-05-01T00:00:00Z",
                dated: "Fri May 01 00:00:00 UTC 2026",
            },
        },
        Case {
            case: "August back to July",
            start: Instant {
                seconds: 1_785_542_400.0,
                date_time: "2026-08-01T00:00:00Z",
                dated: "Sat Aug 01 00:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_782_864_000.0,
                date_time: "2026-07-01T00:00:00Z",
                dated: "Wed Jul 01 00:00:00 UTC 2026",
            },
        },
        Case {
            case: "October back to September",
            start: Instant {
                seconds: 1_790_812_800.0,
                date_time: "2026-10-01T00:00:00Z",
                dated: "Thu Oct 01 00:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_788_220_800.0,
                date_time: "2026-09-01T00:00:00Z",
                dated: "Tue Sep 01 00:00:00 UTC 2026",
            },
        },
        Case {
            case: "December back to November",
            start: Instant {
                seconds: 1_796_083_200.0,
                date_time: "2026-12-01T00:00:00Z",
                dated: "Tue Dec 01 00:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_793_491_200.0,
                date_time: "2026-11-01T00:00:00Z",
                dated: "Sun Nov 01 00:00:00 UTC 2026",
            },
        },
        Case {
            case: "a leap day at a stated time of day",
            start: Instant {
                seconds: 1_709_210_096.0,
                date_time: "2024-02-29T12:34:56Z",
                dated: "Thu Feb 29 12:34:56 UTC 2024",
            },
            end: Instant {
                seconds: 1_709_111_287.0,
                date_time: "2024-02-28T09:08:07Z",
                dated: "Wed Feb 28 09:08:07 UTC 2024",
            },
        },
        Case {
            case: "the epoch second back to the second before it",
            start: Instant {
                seconds: 0.0,
                date_time: "1970-01-01T00:00:00Z",
                dated: "Thu Jan 01 00:00:00 UTC 1970",
            },
            end: Instant {
                seconds: -1.0,
                date_time: "1969-12-31T23:59:59Z",
                dated: "Wed Dec 31 23:59:59 UTC 1969",
            },
        },
        Case {
            case: "both bounds before the epoch",
            start: Instant {
                seconds: -14_182_940.0,
                date_time: "1969-07-20T20:17:40Z",
                dated: "Sun Jul 20 20:17:40 UTC 1969",
            },
            end: Instant {
                seconds: -14_428_800.0,
                date_time: "1969-07-18T00:00:00Z",
                dated: "Fri Jul 18 00:00:00 UTC 1969",
            },
        },
        Case {
            case: "a sub-second part",
            start: Instant {
                seconds: 1_788_660_000.75,
                date_time: "2026-09-06T02:00:00.75Z",
                dated: "Sun Sep 06 02:00:00 UTC 2026",
            },
            end: Instant {
                seconds: 1_788_660_000.25,
                date_time: "2026-09-06T02:00:00.25Z",
                dated: "Sun Sep 06 02:00:00 UTC 2026",
            },
        },
    ]
}

/// The key attributes of one Application Signals service entity.
pub(crate) fn service_entity(name: &str) -> Value {
    json!({ "Type": "Service", "Name": name, "Environment": "prod" })
}

/// One instant as a query-string value: the RFC-3339 form with its colons percent-encoded.
pub(crate) fn query_value(instant: &Instant) -> String {
    instant.date_time.replace(':', "%3A")
}

/// Assert one refusal: the sentence naming the two bounds as calendar dates, and neither the
/// epoch seconds nor the RFC-3339 form the request spelled them in.
fn assert_ordering_refusal(case: &str, refused: &Case, status: u16, answer: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {answer:?}"
    );
    let expected = ordering_refusal(&refused.start, &refused.end);
    let message = answer["message"].as_str().unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    for instant in [&refused.start, &refused.end] {
        assert!(
            !message.contains(instant.date_time),
            "case {case:?}: expected the refusal to name the instants as calendar dates, \
             got {:?} in {message:?}",
            instant.date_time
        );
    }
}

/// Every refused period earns the one sentence from the reads that bind the period to the
/// QUERY STRING — so the instants cross the wire in the RFC-3339 `date-time` form.
#[tokio::test]
async fn a_query_bound_period_that_does_not_run_forwards_earns_one_sentence() {
    let router = router();
    let entity = service_entity("checkout");
    for refused in cases() {
        let window = format!(
            "StartTime={}&EndTime={}",
            query_value(&refused.start),
            query_value(&refused.end)
        );
        let calls = [
            ("GetService", "POST", format!("/service?{window}"), true),
            ("ListServices", "GET", format!("/services?{window}"), false),
        ];
        for (operation, method, uri, needs_entity) in calls {
            let case = format!("{operation} with {}", refused.case);
            let body = needs_entity.then(|| json!({ "KeyAttributes": entity }));
            let (status, answer) = call(&router, method, &uri, body).await;
            assert_ordering_refusal(&case, &refused, status, &answer);
        }
    }
}

/// The same sentence for the same instants from the reads that bind the period to the JSON
/// BODY — so the instants cross the wire as epoch seconds instead.
#[tokio::test]
async fn a_body_bound_period_that_does_not_run_forwards_earns_one_sentence() {
    let router = router();
    let entity = service_entity("checkout");
    for refused in cases() {
        let window = json!({ "StartTime": refused.start.seconds, "EndTime": refused.end.seconds });
        let mut events_body = window.clone();
        events_body["Entity"] = entity.clone();
        let calls = [
            ("ListServiceStates", "/service/states", window.clone()),
            ("ListEntityEvents", "/events", events_body),
        ];
        for (operation, path, body) in calls {
            let case = format!("{operation} with {}", refused.case);
            let (status, answer) = call(&router, "POST", path, Some(body)).await;
            assert_ordering_refusal(&case, &refused, status, &answer);
        }
    }
}
