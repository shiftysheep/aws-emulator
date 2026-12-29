// SPDX-License-Identifier: CC0-1.0

//! WHICH values `ListRoutingControls` accepts as a `NextToken`, end to end.
//!
//! The rule under test: the position a token names travels INSIDE it, so a read that only
//! checked the token's SHAPE would honour any value of that shape and serve a caller a
//! position this service never offered. A `NextToken` is therefore authenticated under the
//! issuing store's own secret: the service serves the position a token it ISSUED names, and
//! answers `ValidationException` (400) for every value it did not issue — one that is not an
//! encoded token at all, one too short to carry an authenticator, one assembled around the
//! very cursor this listing would mint, one issued token with a character changed, and one
//! another store minted.
//!
//! The rows run through the operation itself, over the awsJson1_0 wire every other suite
//! uses, so what is pinned is the API's behaviour and not a helper: each refused value is
//! sent as `NextToken` to a call that would serve a genuine token of the same listing, and
//! that genuine token is sent too, so nothing here passes by refusing everything.
//!
//! The rule holds for EVERY listing this API serves, not only the account-wide one, so the
//! second test presents values a caller assembled to a cluster's own published endpoint and
//! to a filtered listing as well, and checks that the set each of them reports is still
//! whole afterwards — a forgery that was served would skip every routing control sorting
//! below the position it names.

use serde_json::{json, Value};
use service_com_amazonaws_route53recoverycluster_togglecustomerapi::state;
use service_common::page_tokens::{page_token, PageTokenKey, AUTHENTICATOR_BYTES};

use super::common::{
    call, call_at, create_cluster, create_control_panel, create_routing_control, emulator_at,
    emulator_with_engine, error_code, error_message, fleet, listed_arns, published_endpoint,
    REGION,
};

/// The sentence this API states for a `NextToken` it did not issue, written out once for
/// every row that expects it.
const NOT_A_TOKEN_THIS_CALL_ISSUED: &str = "NextToken is not a token this call issued for \
                                            the requested cluster endpoint and \
                                            ControlPanelArn";

/// The base the emulator of the second test is reachable at, so the address the control
/// plane publishes for its cluster is an address on it and the test dials what was
/// published. No socket is bound for it: `emulator_at` only sets the router's URL base,
/// and every request of the suite is dispatched in process.
const BASE: &str = "https://127.0.0.1:39621";

/// The page size every call here uses: one routing control a page, so the listing spans
/// more than one page and a token names a position with controls still after it.
const PAGE_SIZE: u32 = 1;

/// One `ListRoutingControls` page of the unfiltered listing, resuming from `next_token`.
async fn page(
    router: &smithy_server_runtime::MultiServiceRouter,
    next_token: &str,
) -> (u16, Value) {
    call(
        router,
        "ListRoutingControls",
        &json!({ "MaxResults": PAGE_SIZE, "NextToken": next_token }),
    )
    .await
}

/// RULE: a `NextToken` names a position only when the store serving the call authenticated
/// it; every other value — however exactly it has the shape of an issued token — names no
/// position and is refused with HTTP 400 `ValidationException`, while a token that store
/// issued is served from the position it names.
#[tokio::test]
async fn only_a_token_this_store_authenticated_names_a_position() {
    let (router, engine) = emulator_with_engine();
    let fleet = fleet(&router).await;
    let arns = fleet.arns();
    assert!(
        arns.len() > 2,
        "the fixture needs a set larger than one page, got {} control(s)",
        arns.len()
    );
    // The position the genuine token of this listing names: the second routing control, so
    // the page it resumes reports the rest of the set.
    let position = arns[1].clone();

    // The key the store serving these calls authenticates its tokens with — the one and only
    // way to hold a token this listing issued for a chosen position.
    let key = state::stores(&*engine)
        .expect("the mounted emulator has both stores")
        .lock()
        .page_token_key();
    let genuine = state::listing_page_token(&key, None, None, &position);

    // The exact cursor a token of this listing carries, taken out of a genuine token: the
    // rows below are built around it, so each differs from an issued token only in its
    // authenticator and nothing passes by carrying a cursor this service would not mint.
    let minted = ::aws_smithy_types::base64::decode(&genuine).expect("a minted token is base64");
    let cursor = minted[AUTHENTICATOR_BYTES..].to_vec();
    let mut unauthenticated = vec![0_u8; AUTHENTICATOR_BYTES];
    unauthenticated.extend_from_slice(&cursor);
    // A token of this listing with one BIT of its authenticator flipped: a value as close to
    // one this store issued as a value can be, whatever the rendering.
    let mut tampered = minted.clone();
    tampered[0] ^= 1;
    let changed = ::aws_smithy_types::base64::encode(&tampered);

    // (case, the value a caller presented as its NextToken)
    let refused: Vec<(&str, String)> = vec![
        ("not an encoded token at all", "not-a-token".to_string()),
        (
            "the cursor of this listing with zeros where the authenticator goes",
            ::aws_smithy_types::base64::encode(&unauthenticated),
        ),
        (
            "the cursor of this listing, bare",
            ::aws_smithy_types::base64::encode(&cursor),
        ),
        (
            "a token of this listing with one bit of its authenticator flipped",
            changed,
        ),
        (
            "the cursor of this listing minted under another store's key",
            state::listing_page_token(&PageTokenKey::new(), None, None, &position),
        ),
        (
            "a token of this store carrying no listing at all",
            page_token(&key, &position),
        ),
    ];

    for (case, token) in refused {
        let (status, body) = page(&router, &token).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            NOT_A_TOKEN_THIS_CALL_ISSUED,
            "case {case:?}: expected this API's sentence for a token it did not issue, \
             got {body}"
        );
    }

    // And the token this store issued for that same position IS served, from it.
    let (status, body) = page(&router, &genuine).await;
    assert_eq!(
        status, 200,
        "case a token this store issued: expected 200, got {status} with {body}"
    );
    let reported = listed_arns(
        body.get("RoutingControls")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("RoutingControls is required, got {body}")),
    );
    assert_eq!(
        reported,
        vec![position.clone()],
        "case a token this store issued: the page must start at the position it names, \
         got {reported:?}"
    );
}

/// RULE: a token a walk issues is a token of THAT listing's walk — so the pages reported
/// from the token each previous page handed back are the whole set, in order, once, at any
/// page size.
///
/// The rows differ in page size, which is what decides how many tokens one walk mints: the
/// whole set at once (no token at all), and sizes that split it two and three ways.
#[tokio::test]
async fn every_token_a_walk_issues_is_accepted_by_the_next_page() {
    let (router, _engine) = emulator_with_engine();
    let fleet = fleet(&router).await;
    let arns = fleet.arns();
    let whole_set = u32::try_from(arns.len()).expect("the fixture's size is a MaxResults");

    for max_results in [whole_set, 1, 2] {
        let case = format!("MaxResults={max_results}");
        let mut collected: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        // One page more than the set can need, so a token that never terminates fails the
        // case instead of looping.
        for _ in 0..(arns.len() + 2) {
            let mut request = serde_json::Map::new();
            request.insert("MaxResults".to_string(), json!(max_results));
            if let Some(token) = &next_token {
                request.insert("NextToken".to_string(), json!(token));
            }
            let (status, body) = call(&router, "ListRoutingControls", &Value::Object(request)).await;
            assert_eq!(
                status, 200,
                "case {case}: a token this walk issued must be served, got {status} with {body}"
            );
            collected.extend(listed_arns(
                body.get("RoutingControls")
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| panic!("case {case}: RoutingControls is required, got {body}")),
            ));
            match body.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(token) => next_token = Some(token.to_string()),
            }
        }
        assert_eq!(
            collected, arns,
            "case {case}: the walk must report the whole set in order, got {collected:?}"
        );
    }
}

/// One listing a caller-assembled `NextToken` is presented to: how it is addressed and what
/// it is filtered by, the two things that decide which routing controls it reports.
struct Listing {
    /// What names the case.
    case: &'static str,
    /// The address the call is sent to.
    endpoint: String,
    /// What an SDK appends to that address: nothing, or this protocol's bare `/`.
    suffix: &'static str,
    /// The `ControlPanelArn` the call carries, if any.
    filter: Option<String>,
}

/// RULE: no listing of this API serves a `NextToken` its own store did not authenticate —
/// however a caller renders a cursor of its own, and whichever listing it presents it to —
/// so a position the service never offered is refused (`ValidationException`, 400) rather
/// than paged from, and the listing presented one still reports its whole set.
///
/// The rows span both things the rule generalises over: the LISTING (a cluster's own
/// published endpoint, that endpoint under the trailing-slash path form an SDK also sends,
/// the same endpoint filtered by the cluster's control panel, and the address that names no
/// cluster) crossed with the RENDERING a caller assembled (a plaintext cursor as hex and as
/// base64, an issued token's width of bytes with zeros where its authenticator goes, and the
/// bare position). Every value names the LAST routing control of the set, so a forgery that
/// was served would skip every control before it and the skip would show in the page.
#[tokio::test]
async fn no_listing_serves_a_token_a_caller_assembled() {
    let router = emulator_at(BASE);
    let cluster_arn = create_cluster(&router, "assembled-token-cluster").await;
    let mut panel = create_control_panel(&router, &cluster_arn, "assembled-token-panel").await;
    for control_name in ["control-a", "control-b", "control-c"] {
        let control = create_routing_control(&router, &panel, control_name).await;
        panel.controls.push(control);
    }
    let mut arns: Vec<String> = panel
        .controls
        .iter()
        .map(|control| control.arn.clone())
        .collect();
    arns.sort();
    let endpoint = published_endpoint(&router, &cluster_arn, REGION, "assembled-token").await;
    // The cluster id a caller writing a cursor of its own has to hand: the last segment of
    // the address the control plane published for this cluster.
    let cluster_id = endpoint
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string();
    // The position every assembled value below names: the LAST routing control of the set.
    let position = arns
        .last()
        .expect("the fixture holds routing controls")
        .clone();

    let listings = [
        Listing {
            case: "the cluster's own published endpoint, unfiltered",
            endpoint: endpoint.clone(),
            suffix: "",
            filter: None,
        },
        Listing {
            case: "the cluster's published endpoint with the trailing slash an SDK sends",
            endpoint: endpoint.clone(),
            suffix: "/",
            filter: None,
        },
        Listing {
            case: "the cluster's published endpoint filtered by its control panel",
            endpoint: endpoint.clone(),
            suffix: "",
            filter: Some(panel.arn.clone()),
        },
        Listing {
            case: "the address naming no cluster, unfiltered",
            endpoint: BASE.to_string(),
            suffix: "/",
            filter: None,
        },
    ];

    // A cursor a caller wrote itself, naming the cluster it addresses and the position it
    // wants resumed at, in renderings a client could plausibly send.
    let plaintext = format!("v2|{cluster_id}||{position}");
    // An issued token's shape — an authenticator's width of bytes, then a cursor — with
    // zeros where the authenticator goes: the case only an authenticator can refuse.
    let mut unauthenticated = vec![0_u8; AUTHENTICATOR_BYTES];
    unauthenticated.extend_from_slice(position.as_bytes());
    // (case, the value a caller presented as its NextToken)
    let assembled: [(&str, String); 4] = [
        (
            "a plaintext cursor a caller wrote, hex-encoded",
            hex::encode(&plaintext),
        ),
        (
            "a plaintext cursor a caller wrote, base64-encoded",
            ::aws_smithy_types::base64::encode(plaintext.as_bytes()),
        ),
        (
            "an issued token's width of bytes with zeros where its authenticator goes",
            ::aws_smithy_types::base64::encode(&unauthenticated),
        ),
        (
            "the bare position, base64-encoded",
            ::aws_smithy_types::base64::encode(position.as_bytes()),
        ),
    ];

    for listing in &listings {
        for (rendering, token) in &assembled {
            let case = format!("{rendering} presented to {}", listing.case);
            let mut request = serde_json::Map::new();
            request.insert("NextToken".to_string(), json!(token));
            if let Some(filter) = &listing.filter {
                request.insert("ControlPanelArn".to_string(), json!(filter));
            }
            let (status, body) = call_at(
                &router,
                &listing.endpoint,
                listing.suffix,
                "ListRoutingControls",
                &Value::Object(request),
                &case,
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: a token this service did not issue must be refused, got \
                 {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case}: expected ValidationException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                NOT_A_TOKEN_THIS_CALL_ISSUED,
                "case {case}: expected this API's sentence for a token it did not issue, \
                 got {body}"
            );
            assert!(
                body.get("RoutingControls").is_none(),
                "case {case}: a refusal reports no page at all, got {body}"
            );
        }

        // And the listing itself is unchanged by what was presented to it: asked from its
        // start it reports its whole set, in order — nothing was skipped.
        let case = format!("{} asked from its start", listing.case);
        let mut request = serde_json::Map::new();
        if let Some(filter) = &listing.filter {
            request.insert("ControlPanelArn".to_string(), json!(filter));
        }
        let (status, body) = call_at(
            &router,
            &listing.endpoint,
            listing.suffix,
            "ListRoutingControls",
            &Value::Object(request),
            &case,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200, got {status} with {body}"
        );
        let reported = listed_arns(
            body.get("RoutingControls")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case}: RoutingControls is required, got {body}")),
        );
        assert_eq!(
            reported, arns,
            "case {case}: the listing must report its whole set in order, got {reported:?}"
        );
    }
}
