// SPDX-License-Identifier: CC0-1.0

//! The ONE rule the `Heading` of a reverse-geocode request is answered by.
//!
//! `Heading` is "the heading in degrees from true north in a navigation context"
//! (`ReverseGeocodeRequest$Heading`, targeting `Heading`, a `double` whose
//! `range` is 0..360 with a `@default` of 0), so it is two things at once, and
//! this suite pins both:
//!
//! * it is a BOUNDED NUMERIC MEMBER, held to the degrees its own model declares
//!   exactly like the integer-width members its siblings read (`MaxResults`,
//!   `QueryRadius`): a value inside those degrees is served, and a value outside
//!   them is refused with a `ValidationException` naming the member and the bound
//!   it broke — the same refusal whether the request arrives over the wire or
//!   from an in-process caller that reaches the handler directly;
//! * it is a member the CATALOG CANNOT DISTINGUISH ON: the records are points and
//!   areas with no road network, so the places that cover a position are the same
//!   whichever way the caller faces, and every in-range heading answers with the
//!   same result items as a request that names no heading at all.
//!
//! The rows differ along what the rule generalises over: the degrees named (both
//! published bounds, each cardinal direction the member documents, a fractional
//! value, a value just inside either bound, and no heading at all), how far past
//! a bound a refused value lies, and which of the two legs — the wire or the
//! handler — the request arrives on.
//!
//! SOURCE of the bounds and of the cardinal examples below:
//! `ReverseGeocodeRequest$Heading` and its target shape
//! (`smithy_query` query="shape" shape="ReverseGeocodeRequest,Heading"), whose
//! documentation reads "North is 0 degrees, East is 90 degrees, South is 180
//! degrees, and West is 270 degrees".

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, Service,
};

use service_com_amazonaws_geoplaces_placesservice as geoplaces;

use geoplaces::ops::reverse_geocode::{
    ReverseGeocode, ReverseGeocodeError, ReverseGeocodeErrorModeled,
};
use geoplaces::ops::types::{ReverseGeocodeInput, ReverseGeocodeOutput};
use geoplaces::scaffolded::Scaffolded;

use crate::places_catalog::{assert_member_refusal, assert_success, items, Emulator};

/// ReverseGeocode's route, from this crate's `OPERATIONS.md`.
const PATH: &str = "/v2/reverse-geocode";

/// A position the seeded catalog covers.
const QUERY_POSITION: [f64; 2] = [-122.349_3, 47.620_5];

/// The radius every row queries with, so an answer carries the places around the
/// queried position and not only the one that covers it exactly.
const QUERY_RADIUS: i64 = 5_000;

/// The inclusive bottom of the member's modelled `range`.
const HEADING_FLOOR: f64 = 0.0;

/// The inclusive top of the member's modelled `range`.
const HEADING_CEILING: f64 = 360.0;

/// The model's spelling of the member, which is how a refusal names it.
const MEMBER: &str = "Heading";

/// Headings INSIDE the degrees the member models, as `(case, degrees)`.
fn served_headings() -> Vec<(&'static str, f64)> {
    vec![
        ("the floor, true north", HEADING_FLOOR),
        ("east", 90.0),
        ("south", 180.0),
        ("west", 270.0),
        ("a fractional heading", 45.5),
        ("just inside the floor", 0.25),
        ("just inside the ceiling", 359.75),
        ("the ceiling, a whole turn", HEADING_CEILING),
    ]
}

/// Headings OUTSIDE those degrees, as `(case, degrees, the bound it broke)`.
/// `true` is the floor.
fn refused_headings() -> Vec<(&'static str, f64, bool)> {
    vec![
        ("a fraction below the floor", -0.25, true),
        ("one degree below the floor", -1.0, true),
        ("a quarter turn below the floor", -90.0, true),
        ("a fraction above the ceiling", 360.25, false),
        ("one degree above the ceiling", 361.0, false),
        ("three whole turns", 1_080.0, false),
    ]
}

/// The sentence a value past `bound` is refused with: the member at fault and the
/// bound it broke, with an integral bound rendered without a decimal point.
fn rule(floor_broken: bool) -> String {
    if floor_broken {
        format!("'{MEMBER}' must not be less than {}", HEADING_FLOOR as i64)
    } else {
        format!(
            "'{MEMBER}' must not be greater than {}",
            HEADING_CEILING as i64
        )
    }
}

/// The request body for `heading`, or for no heading at all when it is `None`.
fn body(heading: Option<f64>) -> Value {
    let mut body = json!({"QueryPosition": QUERY_POSITION, "QueryRadius": QUERY_RADIUS});
    if let Some(heading) = heading {
        body[MEMBER] = json!(heading);
    }
    body
}

/// Every heading inside the modelled degrees is SERVED, and answers with the very
/// result items a request that names no heading is answered with: the catalog has
/// no direction of travel to distinguish a place by.
#[tokio::test]
async fn every_heading_inside_the_modelled_degrees_is_served_and_changes_no_result() {
    let emulator = Emulator::new();

    let baseline = emulator.post(PATH, &body(None)).await;
    assert_success("no heading at all", &baseline);
    let expected = items(&baseline.json());
    assert!(
        !expected.is_empty(),
        "case no heading at all: the queried position must answer with places, got {expected:?}"
    );

    for (case, heading) in served_headings() {
        let call = emulator.post(PATH, &body(Some(heading))).await;
        assert_success(case, &call);
        assert_eq!(
            items(&call.json()),
            expected,
            "case {case} ({heading} degrees): expected the same result items as a request \
             naming no heading, got {:?}",
            items(&call.json())
        );
    }
}

/// A heading outside the modelled degrees is refused — naming the member and the
/// bound it broke — instead of being clamped or ignored.
#[tokio::test]
async fn a_heading_outside_the_modelled_degrees_is_refused_over_the_wire() {
    let emulator = Emulator::new();
    for (case, heading, floor_broken) in refused_headings() {
        let call = emulator.post(PATH, &body(Some(heading))).await;
        assert_member_refusal(case, &call, MEMBER, &rule(floor_broken));
    }
}

/// The same rule as the handler answers it, for a caller that reaches the
/// operation in process rather than over the wire: the degrees are checked, and
/// an in-range heading changes no result.
#[tokio::test]
async fn the_handler_holds_a_heading_to_the_same_degrees_as_the_wire() {
    let handler = Handler::new();

    let expected = served(
        &handler
            .reverse_geocode(HEADING_FLOOR)
            .await
            .expect("the floor heading must be served"),
    );
    assert!(
        !expected.is_empty(),
        "case the floor, true north: the queried position must answer with places"
    );

    for (case, heading) in served_headings() {
        let answered = handler
            .reverse_geocode(heading)
            .await
            .unwrap_or_else(|error| panic!("case {case}: must be served, got {error:?}"));
        assert_eq!(
            served(&answered),
            expected,
            "case {case} ({heading} degrees): expected the same result items as the floor \
             heading, got {:?}",
            served(&answered)
        );
    }

    // Past either bound, plus the values no wire request can carry at all: a
    // heading that is not a number names no point of the range either.
    let unserved = refused_headings()
        .into_iter()
        .chain([
            ("not a number", f64::NAN, true),
            ("unbounded in the north", f64::NEG_INFINITY, true),
            ("unbounded in the south", f64::INFINITY, false),
        ])
        .collect::<Vec<_>>();
    for (case, heading, floor_broken) in unserved {
        let refused = handler
            .reverse_geocode(heading)
            .await
            .expect_err(&format!("case {case} ({heading} degrees): must be refused"));
        let expected_rule = rule(floor_broken);
        assert_eq!(
            refusal(case, &refused),
            (
                expected_rule.clone(),
                vec![(MEMBER.to_string(), expected_rule.clone())]
            ),
            "case {case} ({heading} degrees): expected the refusal to state {expected_rule:?} \
             and name {MEMBER}, got {:?}",
            refusal(case, &refused)
        );
    }
}

/// The operation as the HANDLER answers it: the shared engine it serves from, the
/// service (for the identity a context carries), a router (for the callback a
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

    /// The operation's own answer for `heading`, every other member left as a
    /// request that names only the position and the radius leaves it.
    async fn reverse_geocode(
        &self,
        heading: f64,
    ) -> Result<ReverseGeocodeOutput, ReverseGeocodeError> {
        ReverseGeocode::new(Arc::clone(&self.engine))
            .handle(
                ReverseGeocodeInput {
                    query_position: QUERY_POSITION.to_vec(),
                    query_radius: Some(QUERY_RADIUS),
                    heading,
                    ..ReverseGeocodeInput::default()
                },
                &self.ctx(),
            )
            .await
    }
}

/// Request metadata naming this service's signing name and a Region, which is
/// what a handler's context carries.
fn request_parts() -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri(PATH)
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

/// What a result item IS, for comparing two answers: the handle, the reported
/// title, the position and the distance from the queried position.
fn served(output: &ReverseGeocodeOutput) -> Vec<(String, String, Vec<f64>, i64)> {
    output
        .result_items
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            (
                item.place_id,
                item.title,
                item.position.unwrap_or_default(),
                item.distance,
            )
        })
        .collect()
}

/// The `Message` and the `FieldList` of a refusal that has to be the
/// `ValidationException` this service's model declares.
fn refusal(case: &str, error: &ReverseGeocodeError) -> (String, Vec<(String, String)>) {
    match error {
        Scaffolded::Modeled(ReverseGeocodeErrorModeled::ValidationException(refused)) => (
            refused.message.clone(),
            refused
                .field_list
                .iter()
                .map(|field| (field.name.clone(), field.message.clone()))
                .collect(),
        ),
        other => panic!(
            "case {case}: the refusal must be the ValidationException this service's model \
             declares, got {other:?}"
        ),
    }
}
