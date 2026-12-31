// SPDX-License-Identifier: CC0-1.0

//! The ONE length a free-form query is held to, on either leg of the service.
//!
//! Every free-form query member this service reads is modelled with the same
//! `@length` — `AutocompleteRequest$QueryText`, `SuggestRequest$QueryText`,
//! `GeocodeRequest$QueryText` and `SearchTextRequest$QueryText` are each
//! `len 1..200` — and a handler re-applies that bound at BOTH ends: a query
//! shorter than the floor is refused exactly as one longer than the ceiling is,
//! with the `ValidationException` the model declares naming the member and the
//! bound it broke. So the answer is the same whether the request arrives over the
//! wire, where the boundary validator reads the modelled trait, or from an
//! in-process caller that reaches the handler directly.
//!
//! The rows differ along what the rule generalises over: which bound the value
//! breaks and by how much, whether a value sits exactly on a published bound or
//! just inside it, whether its characters are single-byte or multi-byte (a
//! `@length` counts characters, not bytes), whether the member is `@required`
//! (Autocomplete, Suggest) or optional (Geocode, SearchText), and which of the two
//! legs — the wire or the handler — the request arrives on.
//!
//! SOURCE of the bounds: `smithy_query(query="operation",operation="Autocomplete")`
//! and its siblings for Suggest, Geocode and SearchText, each of which gives
//! `"QueryText": {"target": "SensitiveString", "length": {"min": 1, "max": 200}}`.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, Service,
};

use service_com_amazonaws_geoplaces_placesservice as geoplaces;

use geoplaces::ops::autocomplete::{Autocomplete, AutocompleteErrorModeled};
use geoplaces::ops::geocode::{Geocode, GeocodeErrorModeled};
use geoplaces::ops::search_text::{SearchText, SearchTextErrorModeled};
use geoplaces::ops::suggest::{Suggest, SuggestErrorModeled};
use geoplaces::ops::types::{
    AutocompleteInput, GeocodeInput, GeocodeQueryComponents, SearchTextFilter, SearchTextInput,
    SuggestFilter, SuggestInput, ValidationException,
};
use geoplaces::scaffolded::Scaffolded;

use crate::places_catalog::{
    assert_member_refusal, assert_success, error_message, field_entries, items, text,
    with_world_search_area, Emulator, VALIDATION_EXCEPTION, WORLD_BOX,
};

/// The model's spelling of the member, which is how a refusal names it.
const MEMBER: &str = "QueryText";

/// The inclusive bottom of the modelled `@length`.
const QUERY_TEXT_MIN: usize = 1;

/// The inclusive top of the modelled `@length`.
const QUERY_TEXT_MAX: usize = 200;

/// `ValidationExceptionReason$FIELD_VALIDATION_FAILED` — the reason a value the
/// service read and found outside its declared rule is reported under.
const REASON_FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// The four operations that read a free-form `QueryText`, with their routes from
/// this crate's `OPERATIONS.md`.
const OPERATIONS: [(Op, &str); 4] = [
    (Op::Autocomplete, "/v2/autocomplete"),
    (Op::Suggest, "/v2/suggest"),
    (Op::Geocode, "/v2/geocode"),
    (Op::SearchText, "/v2/search-text"),
];

/// Which operation a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Autocomplete,
    Suggest,
    Geocode,
    SearchText,
}

/// Queries INSIDE the modelled length, as `(case, query)`.
fn served_queries() -> Vec<(String, String)> {
    vec![
        (
            "at-the-floor".to_string(),
            "a".repeat(QUERY_TEXT_MIN),
        ),
        (
            "a-separator-at-the-floor".to_string(),
            " ".repeat(QUERY_TEXT_MIN),
        ),
        ("just-inside-the-ceiling".to_string(), "a".repeat(QUERY_TEXT_MAX - 1)),
        ("at-the-ceiling".to_string(), "a".repeat(QUERY_TEXT_MAX)),
        // A `@length` counts characters, so a query of multi-byte characters is
        // measured by how many of them there are, not by its bytes.
        (
            "a-multi-byte-character-at-the-floor".to_string(),
            "東".repeat(QUERY_TEXT_MIN),
        ),
        (
            "multi-byte-characters-at-the-ceiling".to_string(),
            "東".repeat(QUERY_TEXT_MAX),
        ),
    ]
}

/// Queries OUTSIDE it, as `(case, query, the bound it broke)`; `true` is the floor.
fn refused_queries() -> Vec<(String, String, bool)> {
    vec![
        ("empty".to_string(), String::new(), true),
        (
            "one-past-the-ceiling".to_string(),
            "a".repeat(QUERY_TEXT_MAX + 1),
            false,
        ),
        (
            "far-past-the-ceiling".to_string(),
            "a".repeat(QUERY_TEXT_MAX * 5),
            false,
        ),
        (
            "multi-byte-characters-one-past-the-ceiling".to_string(),
            "東".repeat(QUERY_TEXT_MAX + 1),
            false,
        ),
    ]
}

/// The sentence a value outside the bound is refused with: the member at fault and
/// the bound it broke, worded as a length because `@length` measures both strings
/// and lists.
fn rule(floor_broken: bool) -> String {
    if floor_broken {
        format!("'{MEMBER}' must have length at least {QUERY_TEXT_MIN}")
    } else {
        format!("'{MEMBER}' must have length at most {QUERY_TEXT_MAX}")
    }
}

/// Every query inside the modelled length is SERVED by each of the four
/// operations, over the wire.
#[tokio::test]
async fn a_query_inside_the_modelled_length_is_served_over_the_wire() {
    let emulator = Emulator::new();
    for (case, query) in served_queries() {
        for (_, path) in OPERATIONS {
            let body = with_world_search_area(path, json!({ MEMBER: query }));
            let call = emulator.post(path, &body).await;
            assert_success(&format!("{case}{path}"), &call);
        }
    }
}

/// A query outside it is refused, by the bound it broke — the floor as much as the
/// ceiling — on every one of the four operations.
#[tokio::test]
async fn a_query_outside_the_modelled_length_is_refused_over_the_wire() {
    let emulator = Emulator::new();
    for (case, query, floor_broken) in refused_queries() {
        for (_, path) in OPERATIONS {
            let body = with_world_search_area(path, json!({ MEMBER: query }));
            let call = emulator.post(path, &body).await;
            let case = format!("{case}{path}");
            assert_member_refusal(&case, &call, MEMBER, &rule(floor_broken));
            assert_eq!(
                field_entries(&call),
                vec![(MEMBER.to_string(), rule(floor_broken))],
                "case {case}: expected the field list to name only {MEMBER}, got {:?}",
                field_entries(&call)
            );
        }
    }
}

/// The same rule as the HANDLER answers it, for a caller that reaches the
/// operation in process rather than over the wire: a query inside the length is
/// served, and one outside either end is refused with the very refusal the wire
/// gives.
#[tokio::test]
async fn the_handler_holds_a_query_to_the_same_length_as_the_wire() {
    let handler = Handler::new();

    for (case, query) in served_queries() {
        for (op, _) in OPERATIONS {
            let case = format!("{case}-{op:?}");
            if let Err(refused) = handler.query(op, &query).await {
                panic!(
                    "case {case}: a query of {} characters must be served, got {refused:?}",
                    query.chars().count()
                );
            }
        }
    }

    for (case, query, floor_broken) in refused_queries() {
        for (op, _) in OPERATIONS {
            let case = format!("{case}-{op:?}");
            let refused = handler
                .query(op, &query)
                .await
                .expect_err(&format!(
                    "case {case}: a query of {} characters must be refused",
                    query.chars().count()
                ));
            let expected = rule(floor_broken);
            assert_eq!(
                (
                    refused.message.as_str(),
                    refused.reason.as_str(),
                    refused
                        .field_list
                        .iter()
                        .map(|field| (field.name.as_str(), field.message.as_str()))
                        .collect::<Vec<_>>()
                ),
                (
                    expected.as_str(),
                    REASON_FIELD_VALIDATION_FAILED,
                    vec![(MEMBER, expected.as_str())]
                ),
                "case {case}: expected the refusal to state {expected:?} under \
                 {REASON_FIELD_VALIDATION_FAILED} and name {MEMBER}, got {refused:?}"
            );
        }
    }
}

/// An optional query member the request leaves out is no value at all, so the
/// floor has nothing to measure: Geocode answers a request that names only its
/// structured components, over the wire and in process alike.
#[tokio::test]
async fn an_absent_query_member_is_not_held_to_the_floor() {
    let emulator = Emulator::new();
    let call = emulator
        .post(
            "/v2/geocode",
            &json!({"QueryComponents": {"Locality": "Seattle"}}),
        )
        .await;
    assert_success("geocode-components-only", &call);
    let over_the_wire = items(&call.json()).len();
    assert!(
        over_the_wire > 0,
        "case geocode-components-only: the component must geocode to a place the catalog \
         holds, got {:?}",
        items(&call.json())
    );

    let handler = Handler::new();
    let answered = Geocode::new(Arc::clone(&handler.engine))
        .handle(
            GeocodeInput {
                query_text: None,
                query_components: Some(GeocodeQueryComponents {
                    locality: Some("Seattle".to_string()),
                    ..GeocodeQueryComponents::default()
                }),
                ..GeocodeInput::default()
            },
            &handler.ctx(),
        )
        .await;
    let in_process = answered
        .unwrap_or_else(|refused| {
            panic!(
                "case geocode-components-only-in-process: a request that sends no QueryText \
                 must not be held to its floor, got {refused:?}"
            )
        })
        .result_items
        .unwrap_or_default()
        .len();
    assert_eq!(
        in_process, over_the_wire,
        "case geocode-components-only-in-process: expected the handler to answer with the \
         {over_the_wire} places the wire answered with, got {in_process}"
    );
}

/// A query at either published bound is served and a query past it refused by the
/// SAME wording on both legs — the one assertion that the two legs cannot drift
/// apart.
#[tokio::test]
async fn the_wire_and_the_handler_word_the_refusal_alike() {
    let emulator = Emulator::new();
    let handler = Handler::new();
    for (case, query, _) in refused_queries() {
        for (op, path) in OPERATIONS {
            let case = format!("{case}{path}");
            let body = with_world_search_area(path, json!({ MEMBER: query }));
            let wire = emulator.post(path, &body).await;
            assert_eq!(
                wire.error_code(),
                VALIDATION_EXCEPTION,
                "case {case}: the wire must refuse with the modelled exception, got {:?}",
                wire.error_code()
            );
            let in_process = handler
                .query(op, &query)
                .await
                .expect_err(&format!("case {case}: the handler must refuse too"));
            assert_eq!(
                (
                    in_process.message.as_str(),
                    in_process.reason.as_str()
                ),
                (
                    error_message(&wire).as_str(),
                    text(&wire.json(), "reason").as_str()
                ),
                "case {case}: expected the handler's refusal to read like the wire's \
                 ({:?} / {:?}), got {in_process:?}",
                error_message(&wire),
                text(&wire.json(), "reason")
            );
        }
    }
}

/// The operations as the HANDLERS answer them: the shared engine they serve from,
/// the service (for the identity a context carries), a router (for the callback a
/// handler is given) and the request metadata of one call.
struct Handler {
    engine: Arc<engine::InMemoryEngine>,
    service: geoplaces::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Handler {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(geoplaces::EmulatedService::new(Arc::clone(&engine)));
        Self {
            service: geoplaces::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts: request_parts(),
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// `op`'s own answer for a request naming only `query`, reduced to whether it
    /// was served or refused with the modelled `ValidationException`.
    async fn query(&self, op: Op, query: &str) -> Result<(), ValidationException> {
        let engine = Arc::clone(&self.engine);
        let ctx = self.ctx();
        match op {
            Op::Autocomplete => Autocomplete::new(engine)
                .handle(
                    AutocompleteInput {
                        query_text: query.to_string(),
                        ..AutocompleteInput::default()
                    },
                    &ctx,
                )
                .await
                .map(drop)
                .map_err(|error| match error {
                    Scaffolded::Modeled(AutocompleteErrorModeled::ValidationException(
                        refused,
                    )) => refused,
                    other => panic!("{other:?} must be the modelled ValidationException"),
                }),
            Op::Suggest => Suggest::new(engine)
                .handle(
                    SuggestInput {
                        query_text: query.to_string(),
                        // Suggest requires exactly one member saying WHERE to
                        // search, as SearchText does; the whole-world box names one
                        // without excluding any place the catalog holds.
                        filter: Some(SuggestFilter {
                            bounding_box: Some(WORLD_BOX.to_vec()),
                            ..SuggestFilter::default()
                        }),
                        ..SuggestInput::default()
                    },
                    &ctx,
                )
                .await
                .map(drop)
                .map_err(|error| match error {
                    Scaffolded::Modeled(SuggestErrorModeled::ValidationException(refused)) => {
                        refused
                    }
                    other => panic!("{other:?} must be the modelled ValidationException"),
                }),
            Op::Geocode => Geocode::new(engine)
                .handle(
                    GeocodeInput {
                        query_text: Some(query.to_string()),
                        ..GeocodeInput::default()
                    },
                    &ctx,
                )
                .await
                .map(drop)
                .map_err(|error| match error {
                    Scaffolded::Modeled(GeocodeErrorModeled::ValidationException(refused)) => {
                        refused
                    }
                    other => panic!("{other:?} must be the modelled ValidationException"),
                }),
            Op::SearchText => SearchText::new(engine)
                .handle(
                    SearchTextInput {
                        query_text: Some(query.to_string()),
                        // SearchText requires exactly one member saying WHERE to
                        // search; the whole-world box names one without excluding
                        // any place the catalog holds.
                        filter: Some(SearchTextFilter {
                            bounding_box: Some(WORLD_BOX.to_vec()),
                            ..SearchTextFilter::default()
                        }),
                        ..SearchTextInput::default()
                    },
                    &ctx,
                )
                .await
                .map(drop)
                .map_err(|error| match error {
                    Scaffolded::Modeled(SearchTextErrorModeled::ValidationException(
                        refused,
                    )) => refused,
                    other => panic!("{other:?} must be the modelled ValidationException"),
                }),
        }
    }
}

/// Request metadata naming this service's signing name and a Region, which is what
/// a handler's context carries.
fn request_parts() -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri("/v2/autocomplete")
        .header("host", "geo-places.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEMULATOR000000000/20260101/us-east-1/geo-places/aws4_request, \
             SignedHeaders=host, Signature=0000",
        )
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}
