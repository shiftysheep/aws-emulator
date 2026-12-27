// SPDX-License-Identifier: CC0-1.0

//! What a function URL's `Cors` members ADMIT, and who a CORS PREFLIGHT is answered for.
//!
//! Two rules, both about the endpoint's own cross-origin settings:
//!
//! 1. a member whose modelled `@pattern` is an OPEN expression — one whose only atom is a `.`,
//!    which is what `Cors`'s header, method and origin shapes declare — is a member of a
//!    SINGLE LINE: the expression has to account for the whole value and a `.` matches no line
//!    terminator, so a value carrying one is refused as invalid input (400
//!    `ValidationException`, the clause stated at the member the value was held in) and NO URL
//!    configuration is created;
//! 2. a CORS PREFLIGHT is answered by the endpoint itself out of those settings, with nothing
//!    invoked and NO caller authenticated — whatever the URL's `AuthType` says about the
//!    requests that follow it, because a browser attaches no credentials to a preflight.
//!
//! The rows of the first test span what the rule generalises over: each of the four `Cors`
//! members whose shape declares the open expression, each line terminator the expression
//! grammar names, each place in a value one can sit, and the values the member admits (a
//! second element beside the offending one, text with a tab, the empty value) — none of them
//! the value the report cited. The second test drives both `AuthType`s a URL can carry and the
//! request that is NOT a preflight, so the rule cannot be read as admitting every unsigned
//! request.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    control, given_configured_url, given_function, router_on, send, Answer, Endpoint,
};

/// The error code the model declares for a request outside a modelled constraint, at HTTP 400
/// (`crate::scaffolded`'s validation channel).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `AuthType` that restricts a URL to authenticated callers
/// (`smithy_query(query="shape", shape="FunctionUrlAuthType")`).
const AWS_IAM: &str = "AWS_IAM";

/// The `AuthType` that does not.
const NONE: &str = "NONE";

/// A handler that answers every request, so a preflight the ENDPOINT answered is told apart
/// from one that reached the function.
const HANDLER: &str = "def lambda_handler(event, context):\n    return {'statusCode': 204}\n";

/// The wire error code of an answer, with any `namespace#` prefix dropped.
fn error_code(answer: &Answer) -> String {
    let raw = answer
        .json()
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| answer.header("x-amzn-errortype"))
        .unwrap_or_else(|| answer.text());
    raw.rsplit('#').next().unwrap_or(&raw).to_string()
}

/// The `message` of an answer, under either casing the JSON envelopes use.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(|| answer.text(), str::to_string)
}

/// The line terminators an expression's `.` does not match, each with the name a case reads
/// by: the two ASCII breaks, the next-line character and the two separators.
const LINE_TERMINATORS: &[(&str, &str)] = &[
    ("a line feed", "\n"),
    ("a carriage return", "\r"),
    ("the next-line character", "\u{0085}"),
    ("a line separator", "\u{2028}"),
    ("a paragraph separator", "\u{2029}"),
];

/// One `Cors` member the open expression is declared for: the member as the request spells it,
/// the member path a clause about it names, and a value the member admits.
struct OpenMember {
    /// The member name a request writes.
    wire: &'static str,
    /// The member path a violation about it is reported at.
    path: &'static str,
    /// A value of that member the shape admits, which every row carries beside the refused one.
    admitted: &'static str,
}

/// The four members of a `Cors` whose element or value shape declares the open expression
/// (`smithy_query(query="shape", shape="Cors,Header,Origin,Method")`: `AllowHeaders` and
/// `ExposeHeaders` target `Header`, `AllowOrigins` targets `Origin`, `AllowMethods` targets
/// `Method`, and each of those shapes declares `.*`).
const OPEN_MEMBERS: &[OpenMember] = &[
    OpenMember {
        wire: "AllowHeaders",
        path: "cors.allowHeaders",
        admitted: "x-trace-id",
    },
    OpenMember {
        wire: "ExposeHeaders",
        path: "cors.exposeHeaders",
        admitted: "x-release-marker",
    },
    OpenMember {
        wire: "AllowOrigins",
        path: "cors.allowOrigins",
        admitted: "https://app.example.com",
    },
    OpenMember {
        wire: "AllowMethods",
        path: "cors.allowMethods",
        admitted: "GET",
    },
];

/// Where in a value the terminator sits, as a case reads it, and the value it makes of
/// `admitted` and the terminator.
fn carried(admitted: &str, terminator: &str) -> Vec<(String, String)> {
    vec![
        ("inside the value".to_string(), {
            let (head, tail) = admitted.split_at(admitted.len() / 2);
            format!("{head}{terminator}{tail}")
        }),
        (
            "ending the value".to_string(),
            format!("{admitted}{terminator}"),
        ),
        (
            "opening the value".to_string(),
            format!("{terminator}{admitted}"),
        ),
        (
            "as the whole value".to_string(),
            terminator.to_string(),
        ),
    ]
}

/// `CreateFunctionUrlConfig` with the `Cors` settings `cors` names.
async fn create_url_config(router: &MultiServiceRouter, function: &str, cors: &Value) -> Answer {
    control(
        router,
        "POST",
        &format!("/2021-10-31/functions/{function}/url"),
        &json!({ "AuthType": NONE, "Cors": cors }),
    )
    .await
}

/// `GetFunctionUrlConfig`, which is what says whether a configuration was created at all.
async fn read_url_config(router: &MultiServiceRouter, function: &str) -> Answer {
    control(
        router,
        "GET",
        &format!("/2021-10-31/functions/{function}/url"),
        &Value::Null,
    )
    .await
}

/// RULE: a `Cors` member whose shape declares the open expression admits a value of a SINGLE
/// LINE, so a value carrying any line terminator is refused with the modelled 400 and no URL
/// configuration is created; a value carrying none is admitted and read back.
#[tokio::test]
async fn a_cors_value_carrying_a_line_terminator_is_refused_and_configures_nothing() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "cors-members", HANDLER).await;

    for member in OPEN_MEMBERS {
        for (terminator, written) in LINE_TERMINATORS {
            for (place, value) in carried(member.admitted, written) {
                let case = format!("{} carrying {terminator} {place}", member.wire);
                // The admitted value travels beside the refused one, so the refusal is about
                // the value and not about the member carrying two elements.
                let cors = json!({ member.wire: [member.admitted, value] });
                let refused = create_url_config(&router, "cors-members", &cors).await;
                assert_eq!(
                    (refused.status, error_code(&refused)),
                    (400, VALIDATION_EXCEPTION.to_string()),
                    "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {}",
                    refused.summary()
                );
                let stated = message(&refused);
                assert!(
                    stated.contains(&format!("at '{}'", member.path)),
                    "case {case:?}: expected the clause at {:?}, got {stated:?}",
                    member.path
                );
                assert!(
                    stated.starts_with("1 validation error detected: "),
                    "case {case:?}: expected one counted validation error, got {stated:?}"
                );
                // Nothing was configured: the read of the configuration still finds none.
                let read = read_url_config(&router, "cors-members").await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: a refused create must configure no URL, got {}",
                    read.summary()
                );
            }
        }
    }

    // And the values the member admits are admitted: one configuration carrying all four
    // members, each with text the expression accounts for — including a tab, which is no line
    // terminator — is created and reads back.
    let admitted = json!({
        "AllowHeaders": ["x-trace-id", "x-two\tparts"],
        "ExposeHeaders": ["x-release-marker"],
        "AllowOrigins": ["https://app.example.com"],
        "AllowMethods": ["GET", "POST"],
    });
    let created = create_url_config(&router, "cors-members", &admitted).await;
    assert_eq!(
        created.status,
        201,
        "case \"every member on a single line\": expected the URL to be configured, got {}",
        created.summary()
    );
    let read = read_url_config(&router, "cors-members").await;
    assert_eq!(
        (read.status, read.json().get("Cors").cloned()),
        (200, Some(admitted)),
        "case \"every member on a single line\": expected the settings read back, got {}",
        read.summary()
    );
}

/// RULE: a CORS preflight is answered by the endpoint itself from the URL's own settings, with
/// NO caller authenticated — the `AuthType` decides who may make the requests that FOLLOW it,
/// and a browser attaches no credentials to a preflight.
#[tokio::test]
async fn a_cors_preflight_is_answered_without_a_credential() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "preflight-iam", HANDLER).await;
    given_function(&router, "preflight-public", HANDLER).await;

    let cors = json!({
        "AllowOrigins": ["https://app.example.com"],
        "AllowMethods": ["GET"],
        "AllowHeaders": ["x-trace-id"],
        "MaxAge": 3600,
    });
    // One URL per `AuthType`: the rule is about the request being a preflight and not about
    // which callers the URL admits. A function holds one URL per qualifier, so each `AuthType`
    // is configured on a function of its own.
    let restricted: Endpoint =
        given_configured_url(&router, "preflight-iam", None, AWS_IAM, &cors).await;
    let public: Endpoint =
        given_configured_url(&router, "preflight-public", None, NONE, &cors).await;

    for (case, endpoint) in [
        ("a URL restricted to authenticated callers", &restricted),
        ("a URL that admits every caller", &public),
    ] {
        let preflight = send(
            &router,
            "OPTIONS",
            endpoint.announced_authority(),
            "/",
            &[],
            &[
                ("origin", "https://app.example.com"),
                ("access-control-request-method", "GET"),
                // The browser's own classification for a request made from the endpoint's own
                // site: the emulator's front door refuses one stamped as sent from another
                // site before any endpoint of this service sees it, which is a property of
                // this emulator rather than of the rule under test
                // (`tests/all/function_url_cors.rs` pins that guard).
                ("sec-fetch-site", "same-origin"),
            ],
        )
        .await;
        assert_eq!(
            preflight.status,
            200,
            "case {case:?}: a preflight carries no credential and is answered from the \
             configuration, got {}",
            preflight.summary()
        );
        assert_eq!(
            preflight.header("access-control-allow-origin"),
            Some("https://app.example.com".to_string()),
            "case {case:?}: expected the admitted origin on the preflight answer, got {}",
            preflight.summary()
        );
        assert_eq!(
            preflight.header("access-control-allow-methods"),
            Some("GET".to_string()),
            "case {case:?}: expected the allowed methods on the preflight answer, got {}",
            preflight.summary()
        );
    }

    // And a request that is NOT a preflight still meets the URL's own `AuthType`: an unsigned
    // GET of the restricted URL is refused, so nothing about the preflight admits a caller.
    let unsigned = send(
        &router,
        "GET",
        restricted.announced_authority(),
        "/",
        &[],
        &[("origin", "https://app.example.com")],
    )
    .await;
    assert_eq!(
        unsigned.status,
        403,
        "case \"an unsigned GET of the restricted URL\": expected it refused, got {}",
        unsigned.summary()
    );
}
