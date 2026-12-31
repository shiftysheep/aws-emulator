// SPDX-License-Identifier: CC0-1.0

//! The identifier a create of this service answers, as an INVARIANT over DRAWN request text.
//!
//! THE RULE UNDER TEST: the id a create answers is the STORE's own value for the resource it
//! just created, for that one run. It carries this service's entity-id form — the kind's
//! two-character prefix and eighteen letters or digits — it is unique among the resources one
//! store holds,
//! nothing the request carries decides it (so a second store answering the identical create
//! answers a different id), and from the moment it is answered it is the handle that one
//! resource is read back by in the app environment that minted it.
//!
//! `Component$id`, `Form$id`, `Theme$id` and `CodegenJob$id` all target `Uuid`, which is a
//! bare `string` with no `@length`, no `@pattern` and no format trait
//! (`smithy_query(query="shape",shape="Form,CodegenJob,Uuid")`), so the model fixes no text
//! for these ids beyond the type: the rule above is what a client can depend on, and a client
//! that compares an id against one another run of the service issued is comparing two values
//! neither the model nor the service promises to be equal.
//!
//! The siblings `minted_ids_are_unused_in_their_app_environment.rs` (the textual form and the
//! uniqueness) and `minted_ids_are_per_run_service_values.rs` (where the value comes from and
//! how long it lasts) pin that rule on hand-picked rows, with the app environment, the entity
//! name and the client token WRITTEN OUT. What is left to this suite is the input those tables
//! hold fixed: the request TEXT itself is DRAWN — the app id, the backend environment, the
//! entity name, the tag value and whether a client token is sent — so an id rendered from any
//! of them, or from their length, order or case, fails here over text shapes no table
//! enumerates, on every kind this service mints an id for.
//!
//! Each drawn piece of text is either spelled with a character an entity id cannot hold or is
//! long enough that an entity id cannot carry it by coincidence, which the suite asserts before
//! it uses it: the "the id carries none of the request's text" check can then neither pass nor
//! fail by accident of the draw.
//!
//! The generator is `proptest`, seeded from a constant every assertion names, so a failure is
//! reproducible, with a bounded case count and nothing written to disk (failure persistence is
//! off). Every call goes through the router's `dispatch`, so each one drives the same
//! restJson1 deserialize -> handle -> serialize path a client does; each suite in this crate
//! carries its own request harness (see `minted_ids_are_per_run_service_values.rs`), so this
//! one does too.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request here is signed for.
const REGION: &str = "eu-west-1";

/// The generator's seed, 32 bytes, named by every assertion so a failure is reproducible.
const SEED: &str = "amplifyuibuilder-minted-id-00000";

/// How many request-text shapes are drawn. Bounded: every case drives one create of each kind
/// into each of two stores, and reads each created resource back.
const DRAWN_CASES: usize = 6;

/// The fewest characters a drawn piece of text is spelled with when every character of it is
/// one an entity id can hold: an id's body is eighteen characters drawn from sixty-two, so a
/// needle this long cannot occur in one by coincidence of the draw, which is what makes the
/// containment check below meaningful either way it answers.
const COINCIDENCE_FREE_WIDTH: usize = 6;

/// The characters a drawn app id suffix is drawn from: hexadecimal digits, so the drawn text
/// reads as much like a minted id as `AppId`'s `@pattern("^d[a-z0-9]+$")` allows.
const APP_CHARS: [char; 8] = ['a', 'b', 'c', 'd', 'e', 'f', '0', '9'];

/// The characters a drawn environment name is drawn from: hexadecimal digits and the
/// separators a backend environment name is spelled with.
const ENVIRONMENT_CHARS: [char; 10] = ['a', 'b', 'c', 'd', 'e', 'f', '0', '1', '-', '_'];

/// The characters a drawn entity name is drawn from: hexadecimal digits in both cases, and an
/// underscore.
const NAME_CHARS: [char; 10] = ['a', 'b', 'c', 'd', 'e', 'f', '0', '9', '_', 'A'];

/// One emulator: a router carrying this service over one shared engine, as
/// `core/router/src/lib.rs` mounts it. Two calls build two independent stores, which is what a
/// second RUN of the emulator is.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names this service, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/amplifyuibuilder/\
         aws4_request, SignedHeaders=host, Signature=0000000000000000000000000000000000000000"
    )
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The resource id the answer carries, or the empty string. Every create and read of this
    /// service binds its entity to `@httpPayload`, so the body IS the resource.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("amplifyuibuilder.{REGION}.amazonaws.com"))
        .header("authorization", authorization());
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A resource kind whose create mints an id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Component,
    Form,
    Theme,
    CodegenJob,
}

impl Kind {
    /// Every kind this service mints an id for, from `smithy_query(query="digest")`: the four
    /// creates `CreateComponent`, `CreateForm`, `CreateTheme` and `StartCodegenJob`.
    const ALL: [Self; 4] = [Self::Component, Self::Form, Self::Theme, Self::CodegenJob];

    /// The collection element of this kind's REST URIs
    /// (`/app/{appId}/environment/{environmentName}/<collection>`).
    fn collection(self) -> &'static str {
        match self {
            Self::Component => "components",
            Self::Form => "forms",
            Self::Theme => "themes",
            Self::CodegenJob => "codegen-jobs",
        }
    }

    /// A create payload carrying the members this kind's create data requires, plus the tag
    /// set the drawn tag value goes into. A codegen job is started rather than named, so the
    /// drawn name does not reach its payload.
    fn create_payload(self, drawn: &DrawnRequest) -> Value {
        let tags = json!({"owner": drawn.tag_value});
        let name = drawn.name.as_str();
        match self {
            Self::Component => json!({
                "name": name,
                "componentType": "View",
                "properties": {},
                "variants": [],
                "overrides": {},
                "bindingProperties": {},
                "tags": tags,
            }),
            Self::Form => json!({
                "name": name,
                "formActionType": "create",
                "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
                "fields": {},
                "style": {},
                "sectionalElements": {},
                "schemaVersion": "1.0",
                "tags": tags,
            }),
            Self::Theme => json!({
                "name": name,
                "values": [{"key": "tokens.colors.brand", "value": {"value": "#047d95"}}],
                "tags": tags,
            }),
            Self::CodegenJob => json!({
                "renderConfig": {"react": {}},
                "tags": tags,
            }),
        }
    }
}

/// One drawn request: the text a create carries, every piece of it drawn.
#[derive(Debug, Clone)]
struct DrawnRequest {
    app_id: String,
    environment: String,
    name: String,
    tag_value: String,
    client_token: Option<String>,
}

impl DrawnRequest {
    /// Every piece of request text an id of this create could have been echoed or rendered
    /// from.
    fn text(&self) -> Vec<String> {
        let mut text = vec![
            self.app_id.clone(),
            self.environment.clone(),
            self.name.clone(),
            self.tag_value.clone(),
        ];
        text.extend(self.client_token.clone());
        text
    }
}

/// The drawn requests. Nothing is written to disk — failure persistence is off and a drawn
/// case is a plain tuple of character selections.
fn drawn_requests() -> Vec<DrawnRequest> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        SEED.len(),
        32,
        "seed {SEED:?}: the generator's seed is 32 bytes, got {}",
        SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own, which draws one value tree per case; what
            // this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, SEED.as_bytes()),
    );

    // The lower bounds leave every drawn piece of text at least `COINCIDENCE_FREE_WIDTH`
    // characters long once the fixed parts below are joined on, which is what the guard over
    // the containment check asks of it.
    let app = proptest::collection::vec(proptest::sample::select(APP_CHARS.to_vec()), 3..=6);
    let environment =
        proptest::collection::vec(proptest::sample::select(ENVIRONMENT_CHARS.to_vec()), 4..=6);
    let name = proptest::collection::vec(proptest::sample::select(NAME_CHARS.to_vec()), 4..=8);
    let strategy = (app, environment, name, proptest::bool::ANY);

    (0..DRAWN_CASES)
        .map(|case| {
            let (app, environment, name, with_token) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {SEED:?}: case {case} could not be generated: {error}")
                })
                .current();
            let app: String = app.into_iter().collect();
            let environment: String = environment.into_iter().collect();
            let name: String = name.into_iter().collect();
            DrawnRequest {
                // `AppId` is `@length(1..20)` `@pattern("^d[a-z0-9]+$")`, which
                // `StartCodegenJob` binds, so every drawn app id is spelled to satisfy it; the
                // case index keeps the app environments of two cases apart, so a drawn name
                // never collides with one another case created.
                app_id: format!("d{app}z{case}"),
                environment: format!("{environment}w{case}"),
                // A component's and a form's name declares a React component, which this
                // service only generates under an upper-case initial.
                name: format!("Z{name}{case}"),
                tag_value: format!("tag{name}w{case}"),
                client_token: with_token.then(|| format!("token-{app}-w{case}")),
            }
        })
        .collect()
}

/// The prefix each kind's id is minted under; the shape itself is
/// `crate::minted_entity_id_shape::is_entity_id`, spelled out there rather than taken from the
/// crate's own minting code, so an id of another shape cannot make this suite pass.
fn id_prefix(kind: Kind) -> &'static str {
    match kind {
        Kind::Component | Kind::CodegenJob => "c-",
        Kind::Form => "f-",
        Kind::Theme => "t-",
    }
}

/// The characters an entity id is spelled with: the hyphen of its prefix and the letters and
/// digits of its body. A piece of text carrying anything else cannot be a substring of one.
const ID_CHARS: &str = "-ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// The id carries none of the request's own text: a minted id is the store's value, not a
/// rendering of what the caller sent.
///
/// Each drawn piece is first asserted to be one an id cannot carry by coincidence — it holds a
/// character outside the id's alphabet, or it is at least [`COINCIDENCE_FREE_WIDTH`] characters
/// long — so neither answer of the containment check below is an accident of the draw.
fn assert_carries_no_request_text(id: &str, drawn: &DrawnRequest, case: &str) {
    let lowered = id.to_ascii_lowercase();
    for text in drawn.text() {
        let needle = text.to_ascii_lowercase();
        assert!(
            needle.len() >= COINCIDENCE_FREE_WIDTH
                || needle.chars().any(|character| !ID_CHARS.contains(character)),
            "case {case:?}: the drawn text {text:?} must be at least {COINCIDENCE_FREE_WIDTH} \
             characters or carry a character no entity id can hold, or the containment check \
             below proves nothing"
        );
        assert!(
            !lowered.contains(&needle),
            "case {case:?}: the minted id {id:?} carries the request's own {text:?}"
        );
    }
}

fn collection_uri(kind: Kind, drawn: &DrawnRequest) -> String {
    format!(
        "/app/{}/environment/{}/{}",
        drawn.app_id,
        drawn.environment,
        kind.collection()
    )
}

fn member_uri(kind: Kind, drawn: &DrawnRequest, id: &str) -> String {
    format!("{}/{id}", collection_uri(kind, drawn))
}

/// Create one resource of `kind` from the drawn request, and answer the id it was given. A
/// refused create fails its own case: every drawn request is one this service's constraints
/// admit.
async fn minted(
    router: &MultiServiceRouter,
    kind: Kind,
    drawn: &DrawnRequest,
    case: &str,
) -> String {
    let mut uri = collection_uri(kind, drawn);
    if let Some(token) = drawn.client_token.as_deref() {
        uri.push_str("?clientToken=");
        uri.push_str(token);
    }
    let created = call(router, "POST", &uri, Some(kind.create_payload(drawn))).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the create must succeed, got {} with {:?}",
        created.status, created.body
    );
    let id = created.id();
    assert!(
        crate::minted_entity_id_shape::is_entity_id(id_prefix(kind), &id),
        "case {case:?}: expected an id of {:?} and 18 letters or digits, got {id:?}",
        id_prefix(kind)
    );
    id
}

/// Whatever the drawn request text, every create answers an identifier of the store's own: it
/// carries the identifier type's text form, carries none of the request, is unused in the
/// store that minted it, reads the created resource back, and is not the id a second store
/// answers the identical create with.
#[tokio::test]
async fn a_drawn_create_is_answered_with_the_stores_own_identifier() {
    let here = emulator();
    let there = emulator();
    let mut minted_here: BTreeSet<String> = BTreeSet::new();
    let mut minted_there: BTreeSet<String> = BTreeSet::new();

    for (case_index, drawn) in drawn_requests().into_iter().enumerate() {
        for kind in Kind::ALL {
            let case = format!(
                "seed {SEED:?} case {case_index}: {kind:?} created in {}/{} as {:?} under token \
                 {:?}",
                drawn.app_id, drawn.environment, drawn.name, drawn.client_token
            );

            let id = minted(&here, kind, &drawn, &case).await;
            assert_carries_no_request_text(&id, &drawn, &case);
            assert!(
                minted_here.insert(id.clone()),
                "case {case:?}: {id:?} is already held by a resource of this store, which a \
                 minted id must avoid"
            );

            // The id is the handle: it reads the resource it names back in the app environment
            // that minted it, so the id was stored on that record and not merely well formed.
            let read = call(&here, "GET", &member_uri(kind, &drawn, &id), None).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: {id:?} must read back in the app environment that minted it, got \
                 {} with {:?}",
                read.status, read.body
            );
            assert_eq!(
                read.id(),
                id,
                "case {case:?}: the read must report {id:?}, got {:?}",
                read.id()
            );

            // A second store answering the identical create answers its own id: nothing the
            // request carries decides the value, so no run's id can be predicted from another's.
            let elsewhere = minted(&there, kind, &drawn, &case).await;
            assert_carries_no_request_text(&elsewhere, &drawn, &case);
            assert_ne!(
                elsewhere, id,
                "case {case:?}: two stores answering the identical create must not answer one \
                 id, got {id:?} twice"
            );
            assert!(
                minted_there.insert(elsewhere),
                "case {case:?}: the second store minted an id it already holds"
            );
        }
    }

    let expected = DRAWN_CASES * Kind::ALL.len();
    assert_eq!(
        minted_here.len(),
        expected,
        "seed {SEED:?}: every drawn create of every kind must have been answered an id of its \
         own, got {minted_here:?}"
    );
    assert_eq!(
        minted_there.len(),
        expected,
        "seed {SEED:?}: the second store must have answered an id of its own to every drawn \
         create, got {minted_there:?}"
    );
    assert!(
        minted_here.is_disjoint(&minted_there),
        "seed {SEED:?}: two runs of this service share no identifier, got {:?} in both",
        minted_here.intersection(&minted_there).collect::<Vec<_>>()
    );
}
