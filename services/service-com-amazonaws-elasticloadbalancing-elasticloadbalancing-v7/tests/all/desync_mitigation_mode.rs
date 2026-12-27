// SPDX-License-Identifier: CC0-1.0

//! What a load balancer's DESYNC MITIGATION MODE does to a request on the listener's own
//! path, end to end over the wire.
//!
//! RULE: the `elb.http.desyncmitigationmode` attribute "[d]etermines how the load balancer
//! handles requests that might pose a security risk to your application", and a request whose
//! HTTP message framing is not written the one way HTTP/1.1 states it is answered by the LOAD
//! BALANCER ITSELF with HTTP 400, rather than routed, under the modes that refuse that framing:
//! `monitor` refuses none, `defensive` — the documented default — refuses the framings a
//! recipient can read two ways, and `strictest` refuses every framing that is not written as
//! the grammar has it. Which mode is in force is read off the attribute the control plane
//! persisted, so the same request is answered differently before and after a
//! `ModifyLoadBalancerAttributes` that changes it, and nothing of the decision is written.
//!
//! The rows span what the rule generalises over: each published value of the attribute, and
//! the framings of each class — a body indicator on a method that defines no payload and two
//! lengths that agree (which the strictest mode alone refuses), both framing fields at once
//! and two lengths that disagree (which the default refuses too), and the compliant framings
//! beside them (a payload framed by one length, a transfer coding on its own, and a request
//! stating no length at all).
//!
//! Nothing is registered with the load balancer here, so a request the mode TOLERATES is
//! answered by the routing path's own status for a load balancer with no instance it may send
//! a request to — which is what tells a forwarded request from one the load balancer refused
//! on its framing. That a forwarded request reaches the registered backend's own answer is
//! `classic_data_plane.rs`.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, kid_text, param, parse};

/// The region every call below is signed for.
const REGION: &str = "us-east-1";

/// The load balancer every row addresses, and the port its HTTP listener is on.
const LOAD_BALANCER: &str = "desync-lb";
const LISTENER_PORT: i32 = 80;

/// The attribute this suite drives, from `AdditionalAttribute$Key`.
const MODE_KEY: &str = "elb.http.desyncmitigationmode";

/// The status the load balancer answers a request it refuses on its framing with.
const AMBIGUOUS: u16 = 400;

/// The status it answers a request it ROUTED for a load balancer with no registered instance
/// it may send one to, from its own `HTTP 503: Service unavailable`.
const NO_INSTANCE: u16 = 503;

/// Create the load balancer with one HTTP listener and answer the address it published.
async fn create_load_balancer(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("Listeners.member.1.Protocol", "HTTP"),
            param(
                "Listeners.member.1.LoadBalancerPort",
                &LISTENER_PORT.to_string(),
            ),
            param("Listeners.member.1.InstancePort", "8080"),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateLoadBalancer must answer 200, got {}",
        created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName")
        .unwrap_or_else(|| panic!("the create must answer a DNSName, got {}", created.body))
}

/// Set the desync mitigation mode through the attribute's own operation.
async fn set_mode(router: &MultiServiceRouter, mode: &str) {
    let modified = call(
        router,
        REGION,
        "ModifyLoadBalancerAttributes",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param(
                "LoadBalancerAttributes.AdditionalAttributes.member.1.Key",
                MODE_KEY,
            ),
            param(
                "LoadBalancerAttributes.AdditionalAttributes.member.1.Value",
                mode,
            ),
        ],
    )
    .await;
    assert_eq!(
        modified.status, 200,
        "case {mode:?}: ModifyLoadBalancerAttributes must answer 200, got {}",
        modified.body
    );
}

/// Send one unsigned request to the address the load balancer published, framed as the row
/// says: the method, the `Content-Length` field and the `Transfer-Encoding` field, with a body
/// of `body` bytes.
async fn send(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    content_length: Option<&str>,
    transfer_encoding: Option<&str>,
    body: &'static [u8],
) -> u16 {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("http://{host}/"))
        .header("host", host);
    if let Some(content_length) = content_length {
        builder = builder.header("content-length", content_length);
    }
    if let Some(transfer_encoding) = transfer_encoding {
        builder = builder.header("transfer-encoding", transfer_encoding);
    }
    let request = builder
        .body(bytes::Bytes::from_static(body))
        .expect("the data-plane request is well formed");
    router.dispatch(request).await.status().as_u16()
}

/// One framing a row sends: what it exercises, the method, the two framing fields, the body
/// bytes, and the LOWEST mode on the scale that refuses it — `None` for a framing no mode
/// refuses.
struct Framing {
    what: &'static str,
    method: &'static str,
    content_length: Option<&'static str>,
    transfer_encoding: Option<&'static str>,
    body: &'static [u8],
    refused_from: Option<&'static str>,
}

/// The framings every mode below is driven with (see the module docs for what they span).
const FRAMINGS: &[Framing] = &[
    Framing {
        what: "a GET carrying a length",
        method: "GET",
        content_length: Some("5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("strictest"),
    },
    Framing {
        what: "a GET carrying a zero length",
        method: "GET",
        content_length: Some("0"),
        transfer_encoding: None,
        body: b"",
        refused_from: Some("strictest"),
    },
    Framing {
        what: "a HEAD carrying a length",
        method: "HEAD",
        content_length: Some("5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("strictest"),
    },
    Framing {
        what: "a POST stating two lengths that agree",
        method: "POST",
        content_length: Some("5, 5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("strictest"),
    },
    Framing {
        what: "a POST carrying both framing fields",
        method: "POST",
        content_length: Some("5"),
        transfer_encoding: Some("chunked"),
        body: b"hello",
        refused_from: Some("defensive"),
    },
    Framing {
        what: "a POST stating two lengths that disagree",
        method: "POST",
        content_length: Some("5, 9"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("defensive"),
    },
    Framing {
        what: "a POST framed by one length",
        method: "POST",
        content_length: Some("5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: None,
    },
    Framing {
        what: "a POST framed by its transfer coding alone",
        method: "POST",
        content_length: None,
        transfer_encoding: Some("chunked"),
        body: b"",
        refused_from: None,
    },
    Framing {
        what: "a GET stating no length at all",
        method: "GET",
        content_length: None,
        transfer_encoding: None,
        body: b"",
        refused_from: None,
    },
];

/// RULE: each mode answers the framings its own documentation gives it, and routes every
/// other request.
#[tokio::test]
async fn the_desync_mitigation_mode_decides_who_answers_an_ambiguous_request() {
    let router = super::wire::emulator();
    let dns = create_load_balancer(&router).await;

    // The documented default first, read with no modification at all, then each published
    // value of the attribute.
    let modes: &[(&str, Option<&str>, &str)] = &[
        (
            "the documented default, with nothing modified",
            None,
            "defensive",
        ),
        ("monitor", Some("monitor"), "monitor"),
        ("defensive", Some("defensive"), "defensive"),
        ("strictest", Some("strictest"), "strictest"),
        // Back to a tolerating mode: the mode in force is READ per request, so the same
        // request is routed again once the attribute changes.
        ("monitor again", Some("monitor"), "monitor"),
    ];

    /// The scale the three modes form, strictest last: a framing is refused from the mode it
    /// names upwards.
    const SCALE: &[&str] = &["monitor", "defensive", "strictest"];

    for (mode_case, modified, in_force) in modes {
        if let Some(mode) = modified {
            set_mode(&router, mode).await;
        }
        let reached = SCALE
            .iter()
            .position(|mode| mode == in_force)
            .expect("every mode in force is on the scale");
        for framing in FRAMINGS {
            let answered = send(
                &router,
                &dns,
                framing.method,
                framing.content_length,
                framing.transfer_encoding,
                framing.body,
            )
            .await;
            let refuses = framing.refused_from.is_some_and(|from| {
                SCALE
                    .iter()
                    .position(|mode| *mode == from)
                    .is_some_and(|lowest| reached >= lowest)
            });
            let expected = match refuses {
                true => AMBIGUOUS,
                false => NO_INSTANCE,
            };
            assert_eq!(
                answered, expected,
                "case {mode_case:?} with {}: expected {expected}, got {answered}",
                framing.what
            );
        }
    }
}
