// SPDX-License-Identifier: CC0-1.0

//! The ONE `*NameCondition` filter every name-filtered listing of this service answers
//! under.
//!
//! `state::name_prefix` is the crate's statement of that filter — a request that carried
//! no condition filters nothing, a condition carrying a `ComparisonValue` filters to the
//! names beginning with it, and a condition carrying no value is refused
//! `InvalidArgumentException` — and both listings that take a condition read theirs with
//! it: `ListStreams` (`StreamNameCondition`) and `ListSignalingChannels`
//! (`ChannelNameCondition`).
//!
//! This suite drives both listings over the same table of conditions, so a listing
//! answering from a second copy of the filter would disagree with the other one here.
//!
//! Its router, call and record-creation helpers are its own, as every suite of this test
//! target keeps its own: the nearest variants are `pub`-less locals of
//! `tests/all/listing_page_bound.rs`, and widening their visibility would edit an existing
//! suite, which this change deliberately does not do.

use std::sync::Arc;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// The emulator endpoint every case addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The `Content-Type` `restJson1` answers with, success or failure.
const JSON_CONTENT_TYPE: &str = "application/json";

/// A router carrying only this service, over a store of its own, so the records one
/// section creates are the whole of what the listing under test reports.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// One answer from the router: HTTP status and the parsed JSON body.
struct Answer {
    status: u16,
    body: serde_json::Value,
}

impl Answer {
    /// The wire error code of a failure body (`__type`), with any Smithy namespace
    /// stripped.
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .rsplit('#')
            .next()
            .unwrap_or("")
    }

    /// The error message a failure body carries.
    fn error_message(&self) -> &str {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    }
}

/// POST one restJson1 call to `path`.
async fn call(router: &MultiServiceRouter, path: &str, body: serde_json::Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", JSON_CONTENT_TYPE)
        // The SigV4 credential scope is what routes the request to this service and names
        // its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Answer { status, body }
}

/// The names every section stores, which span how a name can sit against a prefix: names
/// sharing a head, a name that is itself a prefix of another, and names sharing nothing.
/// Each satisfies `StreamName`'s and `ChannelName`'s shared modeled pattern
/// `^[a-zA-Z0-9_.-]+$`.
const STORED_NAMES: &[&str] = &[
    "alpha",
    "alpha-one",
    "alpha.two",
    "alphabet",
    "beta-one",
    "gamma_1",
];

/// One name-filtered listing, as a case drives it.
struct Listing {
    /// How the case names this listing.
    case: &'static str,
    /// The operation's HTTP path.
    path: &'static str,
    /// The input member a name condition arrives in.
    condition_member: &'static str,
    /// The output member carrying the page.
    items: &'static str,
    /// The member of one reported item carrying its name.
    name_member: &'static str,
    /// How this section created each of [`STORED_NAMES`].
    create_path: &'static str,
    /// The input member that creation names the record by.
    create_member: &'static str,
}

impl Listing {
    /// Store every one of [`STORED_NAMES`] in this listing's index.
    async fn store_names(&self, router: &MultiServiceRouter) {
        for name in STORED_NAMES {
            let answer = call(
                router,
                self.create_path,
                serde_json::json!({ self.create_member: name }),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {:?} ({name:?}): creating the record failed with {:?}",
                self.case, answer.body
            );
        }
    }

    /// The names this listing reports for `condition`, which must succeed.
    async fn reported_names(
        &self,
        router: &MultiServiceRouter,
        case: &str,
        condition: Option<serde_json::Value>,
    ) -> Vec<String> {
        let mut request = serde_json::Map::new();
        if let Some(condition) = condition {
            request.insert(self.condition_member.to_string(), condition);
        }
        let answer = call(router, self.path, serde_json::Value::Object(request)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} on {}: expected HTTP 200, got {} {:?}",
            self.case, answer.status, answer.body
        );
        answer
            .body
            .get(self.items)
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?} on {}: expected a {} list, got {:?}",
                    self.case, self.items, answer.body
                )
            })
            .iter()
            .filter_map(|item| item.get(self.name_member).and_then(serde_json::Value::as_str))
            .map(ToString::to_string)
            .collect()
    }
}

/// The two listings of this service that take a name condition, with the member each one
/// takes it in — the two former copies of the rule under test.
const LISTINGS: &[Listing] = &[
    Listing {
        case: "the stream listing",
        path: "/listStreams",
        condition_member: "StreamNameCondition",
        items: "StreamInfoList",
        name_member: "StreamName",
        create_path: "/createStream",
        create_member: "StreamName",
    },
    Listing {
        case: "the signaling channel listing",
        path: "/listSignalingChannels",
        condition_member: "ChannelNameCondition",
        items: "ChannelInfoList",
        name_member: "ChannelName",
        create_path: "/createSignalingChannel",
        create_member: "ChannelName",
    },
];

/// RULE: a name-filtered listing reports every stored name when the request carried no
/// condition, and otherwise exactly the stored names beginning with the condition's
/// `ComparisonValue` — the one `ComparisonOperator` the model carries, `BEGINS_WITH`,
/// makes the condition a name prefix — so both listings of this service answer the same
/// condition the same way.
///
/// The rows differ along which listing is driven and along how the prefix sits against the
/// stored names: a prefix shared by several, a longer one narrowing it, a whole stored
/// name, a one-character prefix, one matching nothing, and no condition at all.
#[tokio::test]
async fn every_name_filtered_listing_selects_the_names_beginning_with_the_condition() {
    /// One row: how the case names it, and the `ComparisonValue` the condition carries,
    /// `None` for a request carrying no condition at all.
    const PREFIXES: &[(&str, Option<&str>)] = &[
        ("no condition at all", None),
        ("a prefix shared by several names", Some("alpha")),
        ("a longer prefix narrowing it", Some("alpha-")),
        ("a whole stored name as the prefix", Some("gamma_1")),
        ("a one-character prefix", Some("b")),
        ("a prefix matching nothing stored", Some("delta")),
    ];

    for listing in LISTINGS {
        let router = harness();
        listing.store_names(&router).await;

        for (case, prefix) in PREFIXES {
            let condition = prefix.map(|prefix| {
                serde_json::json!({ "ComparisonOperator": "BEGINS_WITH", "ComparisonValue": prefix })
            });
            let reported = listing.reported_names(&router, case, condition).await;

            let mut expected: Vec<String> = STORED_NAMES
                .iter()
                .filter(|name| prefix.is_none_or(|prefix| name.starts_with(prefix)))
                .map(ToString::to_string)
                .collect();
            expected.sort();
            assert_eq!(
                reported, expected,
                "case {case:?} on {}: expected {expected:?}, got {reported:?}",
                listing.case
            );
        }
    }
}

/// RULE: a name condition carrying no `ComparisonValue` cannot be evaluated, so every
/// name-filtered listing refuses the request `InvalidArgumentException` (HTTP 400) worded
/// about the member the condition arrived in, and reports no page at all.
///
/// The rows differ along which listing is driven and along what the condition does carry
/// beside the missing value: the one modeled operator, and nothing.
#[tokio::test]
async fn every_name_filtered_listing_refuses_a_condition_carrying_no_comparison_value() {
    for listing in LISTINGS {
        let router = harness();
        listing.store_names(&router).await;

        for (case, condition) in [
            (
                "the modeled operator and no value",
                serde_json::json!({ "ComparisonOperator": "BEGINS_WITH" }),
            ),
            ("an empty condition", serde_json::json!({})),
        ] {
            let answer = call(
                &router,
                listing.path,
                serde_json::json!({ listing.condition_member: condition }),
            )
            .await;
            assert_eq!(
                answer.status, 400,
                "case {case:?} on {}: expected HTTP 400, got {} {:?}",
                listing.case, answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                "InvalidArgumentException",
                "case {case:?} on {}: got {:?}",
                listing.case,
                answer.body
            );
            assert_eq!(
                answer.error_message(),
                format!("{} requires a ComparisonValue.", listing.condition_member),
                "case {case:?} on {}: expected the refusal worded about that member, got {:?}",
                listing.case,
                answer.body
            );
            assert!(
                answer.body.get(listing.items).is_none(),
                "case {case:?} on {}: a refused request reports no page, got {:?}",
                listing.case,
                answer.body
            );
        }
    }
}
