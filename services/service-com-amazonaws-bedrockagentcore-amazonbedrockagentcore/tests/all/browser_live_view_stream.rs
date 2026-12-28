// SPDX-License-Identifier: CC0-1.0

//! The live view a started browser session announces is an address this emulator SERVES,
//! driven end to end over the wire.
//!
//! THE RULE under test:
//!
//! > `LiveViewStream$streamEndpoint` is the address a client "establish[es] a connection to …
//! > to receive visual updates from the browser session"
//! > (`smithy_query(query="shape",shape="LiveViewStream")`), so the value a start announces is
//! > an address the client that received it can really connect to: a connection to it is
//! > answered by this emulator with the addressed session's own screen — the surface its
//! > viewport fixes, with the pointer where the actions performed on that session left it —
//! > and an address no live session of this emulator stands behind is answered as naming none,
//! > reporting nothing of any other session. Receiving the view is a READ: it leaves the
//! > session, its status and its streams exactly as they were.
//!
//! The rows span what the rule generalises over: the viewport a session runs with (none
//! requested, the published minimum, a size between, and the published maximum, since the frame
//! is the session's own screen whatever its dimensions) and the browser it runs on (the tool
//! the service provides and one created through the control plane, since the announced address
//! carries the browser the session was started on).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The browser tool the service itself provides, held by every account without anything
/// creating it (source: `smithy_query(query="shape",shape="BrowserId")` on the control plane's
/// model, whose pattern reserves this id as its first alternative).
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// This service's `endpointPrefix`, which the credential scope of every call below is signed
/// for (source: `smithy_query(query="service_info")` on this service's model).
const ENDPOINT_PREFIX: &str = "bedrock-agentcore";

/// The Region every call below is signed for.
const SIGNED_REGION: &str = "us-west-2";

/// The endpoint of this emulator's own the calls below are addressed at, which is therefore the
/// authority a session's announced stream addresses carry.
const EMULATOR_ENDPOINT: &str = "https://127.0.0.1:9297";

/// The media type a live view frame is served as: the PNG image of the session's screen, the
/// one format this emulator renders a browser surface in (and the one `ScreenshotFormat`
/// declares, `smithy_query(query="shape",shape="ScreenshotFormat")`).
const FRAME_MEDIA_TYPE: &str = "image/png";

/// The eight bytes every PNG datastream begins with (RFC 2083 section 3.1, the PNG signature),
/// which is what says the body really is the image its media type announces.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// The default viewport a session started without one RUNS with, which is the size its live
/// view is rendered at (`DEFAULT_SURFACE_WIDTH` by `DEFAULT_SURFACE_HEIGHT` of this crate's
/// state).
const DEFAULT_VIEWPORT: (u32, u32) = (1_456, 819);

/// `ViewPort`'s published bounds, which the rows below stand on (source:
/// `smithy_query(query="shape",shape="ViewPort")`, width 320..3840, height 240..2160).
const MIN_VIEWPORT: (u32, u32) = (320, 240);
/// See [`MIN_VIEWPORT`].
const MAX_VIEWPORT: (u32, u32) = (3_840, 2_160);

/// One row: the viewport a session is started with and the dimensions its live view frame
/// therefore carries.
struct ViewedAt {
    case: &'static str,
    /// The viewport the start asks for, or `None` for a start that asks for none.
    requested: Option<(u32, u32)>,
    /// The dimensions the served frame carries.
    rendered: (u32, u32),
}

fn viewed_cases() -> Vec<ViewedAt> {
    vec![
        ViewedAt {
            case: "no viewport requested, so the service's own default",
            requested: None,
            rendered: DEFAULT_VIEWPORT,
        },
        ViewedAt {
            case: "the smallest viewport the member publishes",
            requested: Some(MIN_VIEWPORT),
            rendered: MIN_VIEWPORT,
        },
        ViewedAt {
            case: "a viewport between the published bounds",
            requested: Some((1_024, 768)),
            rendered: (1_024, 768),
        },
        ViewedAt {
            case: "the largest viewport the member publishes",
            requested: Some(MAX_VIEWPORT),
            rendered: MAX_VIEWPORT,
        },
    ]
}

/// One emulator served at [`EMULATOR_ENDPOINT`], with the AgentCore CONTROL plane mounted
/// beside this service because it owns the browsers a session runs on.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope still
    // routes each request to this service.
    router.set_request_authentication(false);
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(EMULATOR_ENDPOINT)
            .expect("the base URL must parse"),
    );
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// One request to the emulator, answered with its status, its `content-type` and its body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (u16, String, Vec<u8>) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut builder = http::Request::builder()
        .method(method)
        .uri(path)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{SIGNED_REGION}/{ENDPOINT_PREFIX}/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(payload).expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    (status, media_type, response.body().to_vec())
}

/// One JSON request, answered with its status and parsed body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (u16, Value) {
    let (status, _, answered) = send(router, method, path, headers, body).await;
    (
        status,
        serde_json::from_slice(&answered).unwrap_or(Value::Null),
    )
}

/// Start one session on `browser`, with `requested` as its viewport, and answer the session id
/// beside the PATH its announced live view address carries.
async fn started_session(
    router: &MultiServiceRouter,
    case: &str,
    browser: &str,
    requested: Option<(u32, u32)>,
) -> (String, String) {
    let body = match requested {
        Some((width, height)) => json!({"viewPort": {"width": width, "height": height}}),
        None => json!({}),
    };
    let (status, started) = call(
        router,
        "PUT",
        &format!("/browsers/{browser}/sessions/start"),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from StartBrowserSession, got {status} {started}"
    );
    let session_id = text(case, &started, "/sessionId");
    let announced = text(case, &started, "/streams/liveViewStream/streamEndpoint");
    let path = announced
        .strip_prefix(&format!("{EMULATOR_ENDPOINT}/"))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the live view announced on the endpoint the call \
                 reached, got {announced:?}"
            )
        });
    (session_id, format!("/{path}"))
}

/// The string at `pointer` of `body`, or a panic naming the case.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The dimensions the PNG `frame` declares in its header: the width and the height of the IHDR
/// chunk, which RFC 2083 section 4.1.1 puts in the first two four-byte fields of the chunk's
/// data, immediately after the signature and the chunk's own length and type.
fn png_dimensions(case: &str, frame: &[u8]) -> (u32, u32) {
    assert!(
        frame.starts_with(&PNG_SIGNATURE),
        "case {case:?}: expected a PNG datastream, got {} bytes beginning {:?}",
        frame.len(),
        frame.get(..8)
    );
    let field = |at: usize| {
        let bytes: [u8; 4] = frame
            .get(at..at + 4)
            .and_then(|slice| slice.try_into().ok())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected an IHDR field at byte {at}, got a {}-byte frame",
                    frame.len()
                )
            });
        u32::from_be_bytes(bytes)
    };
    (field(16), field(20))
}

#[tokio::test]
async fn every_announced_live_view_serves_the_sessions_own_screen() {
    for row in viewed_cases() {
        let router = emulator();
        let (session_id, live_view) =
            started_session(&router, row.case, SYSTEM_BROWSER, row.requested).await;

        let (status, media_type, frame) = send(&router, "GET", &live_view, &[], None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from the announced live view {live_view:?}, got {status}",
            row.case
        );
        assert_eq!(
            media_type, FRAME_MEDIA_TYPE,
            "case {:?}: expected the frame served as {FRAME_MEDIA_TYPE}, got {media_type:?}",
            row.case
        );
        assert_eq!(
            png_dimensions(row.case, &frame),
            row.rendered,
            "case {:?}: expected the frame at the session's own {:?} viewport",
            row.case,
            row.rendered
        );

        // The read changed nothing: the session still reports the status and the streams the
        // start materialised.
        let (status, read) = call(
            &router,
            "GET",
            &format!("/browsers/{SYSTEM_BROWSER}/sessions/get?sessionId={session_id}"),
            &[],
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetBrowserSession, got {status} {read}",
            row.case
        );
        assert_eq!(
            text(row.case, &read, "/status"),
            "READY",
            "case {:?}: receiving the live view must leave the session READY, got {read}",
            row.case
        );
        assert_eq!(
            text(row.case, &read, "/streams/liveViewStream/streamEndpoint"),
            format!("{EMULATOR_ENDPOINT}{live_view}"),
            "case {:?}: receiving the live view must leave the announced address standing",
            row.case
        );
    }
}

#[tokio::test]
async fn a_live_view_is_served_on_the_browser_the_session_was_started_on() {
    let router = emulator();
    // A browser of the account's own, created through the plane that owns browsers, so the
    // announced address carries an identifier this test did not choose the spelling of.
    // `CreateBrowser` is `PUT /browsers`, answering 202 (source: smithy_query
    // query="operation" operation="CreateBrowser" on the control plane's model).
    let (status, created) = call(
        &router,
        "PUT",
        "/browsers",
        &[],
        Some(json!({"name": "live_view_probe", "networkConfiguration": {"networkMode": "PUBLIC"}})),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected 202 from CreateBrowser, got {status} {created}"
    );
    let browser = text("a created browser", &created, "/browserId");

    for (case, named) in [
        ("the browser the session runs on", browser.as_str()),
        ("the tool the service provides", SYSTEM_BROWSER),
    ] {
        let (_, live_view) = started_session(&router, case, named, None).await;
        assert!(
            live_view.contains(named),
            "case {case:?}: expected the live view address to carry {named:?}, got {live_view:?}"
        );
        let (status, media_type, frame) = send(&router, "GET", &live_view, &[], None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from {live_view:?}, got {status}"
        );
        assert_eq!(
            media_type, FRAME_MEDIA_TYPE,
            "case {case:?}: expected {FRAME_MEDIA_TYPE}, got {media_type:?}"
        );
        assert_eq!(
            png_dimensions(case, &frame),
            DEFAULT_VIEWPORT,
            "case {case:?}: expected the frame at the session's own viewport"
        );
    }
}

#[tokio::test]
async fn a_live_view_shows_what_was_done_to_that_session() {
    let router = emulator();
    let case = "a pointer action moves what the live view shows";
    let (session_id, live_view) = started_session(&router, case, SYSTEM_BROWSER, None).await;
    let (_, _, before) = send(&router, "GET", &live_view, &[], None).await;

    // The same screen `InvokeBrowser` acts on: moving the pointer changes the frame the live
    // view serves, which is what makes it this session's view rather than a constant image.
    let (status, moved) = call(
        &router,
        "POST",
        &format!("/browsers/{SYSTEM_BROWSER}/sessions/invoke"),
        &[("x-amzn-browser-session-id", session_id.as_str())],
        Some(json!({"action": {"mouseMove": {"x": 40, "y": 60}}})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from InvokeBrowser, got {status} {moved}"
    );

    let (status, _, after) = send(&router, "GET", &live_view, &[], None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {live_view:?}, got {status}"
    );
    assert_ne!(
        after, before,
        "case {case:?}: expected the frame to carry the pointer the move left, got {} bytes \
         identical to the frame before it",
        after.len()
    );
    assert_eq!(
        png_dimensions(case, &after),
        DEFAULT_VIEWPORT,
        "case {case:?}: expected the frame at the session's own viewport"
    );

    // A `HEAD` asks only what is there: the same answer, the frame's own size, no body.
    let (status, media_type, body) = send(&router, "HEAD", &live_view, &[], None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from a HEAD of {live_view:?}, got {status}"
    );
    assert_eq!(
        media_type, FRAME_MEDIA_TYPE,
        "case {case:?}: expected {FRAME_MEDIA_TYPE} from a HEAD, got {media_type:?}"
    );
    assert!(
        body.is_empty(),
        "case {case:?}: expected no body from a HEAD, got {} bytes",
        body.len()
    );
}

#[tokio::test]
async fn an_address_no_live_session_stands_behind_names_none() {
    let router = emulator();
    let (session_id, live_view) = started_session(
        &router,
        "the session a stop terminates",
        SYSTEM_BROWSER,
        None,
    )
    .await;

    // Addresses of the same shape that name no live session of this emulator: another session
    // id and another browser.
    let unknown_session = live_view.replace(&session_id, "ffffffffffffffffffffffffff");
    let other_browser = live_view.replace(SYSTEM_BROWSER, "aws.browser.absent");
    for (case, address) in [
        ("another session id", unknown_session.as_str()),
        ("another browser", other_browser.as_str()),
    ] {
        let (status, _, said) = send(&router, "GET", address, &[], None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 from {address:?}, got {status} {:?}",
            String::from_utf8_lossy(&said)
        );
        assert!(
            !said.starts_with(&PNG_SIGNATURE),
            "case {case:?}: expected no frame of any session, got a PNG of {} bytes",
            said.len()
        );
    }

    // A session a stop has terminated has no view to receive either, and the refusal names
    // that session alone.
    let (status, stopped) = call(
        &router,
        "PUT",
        &format!("/browsers/{SYSTEM_BROWSER}/sessions/stop?sessionId={session_id}"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from StopBrowserSession, got {status} {stopped}"
    );
    let (status, media_type, said) = send(&router, "GET", &live_view, &[], None).await;
    let said = String::from_utf8_lossy(&said).to_string();
    let case = "a terminated session";
    assert_eq!(
        status, 404,
        "case {case:?}: expected 404 once the session is TERMINATED, got {status} {said:?}"
    );
    assert!(
        media_type.starts_with("text/plain"),
        "case {case:?}: expected the sentence served as plain text, got {media_type:?}"
    );
    assert!(
        said.contains(&session_id),
        "case {case:?}: expected the sentence to name the addressed session {session_id:?}, got \
         {said:?}"
    );
}
