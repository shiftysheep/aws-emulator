// SPDX-License-Identifier: CC0-1.0

//! The ORDER a thing type's `searchableAttributes` is reported in, whatever order the
//! create request listed the names in.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over restJson1
//! requests signed for the `iot` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal function's return value.
//!
//! The rule under test: a thing type's searchable attribute names are stored in a
//! canonical order, ascending by name, and EVERY reader of the type reports them in that
//! order — the order the create request listed them in is not reported. The member is a
//! plain list of `AttributeName` with no modelled ordering and no `@uniqueItems`
//! (`smithy_query(query="shape",shape="SearchableAttributes")`), so a repeated name stays
//! a repeated entry, and comparison is on the name itself: an `AttributeName` is ASCII
//! (`^[a-zA-Z0-9_.,@/:#-]+$`), so ascending by name is ascending by its bytes — digits
//! before uppercase before `_` before lowercase, and a name before every longer name it
//! is a prefix of.
//!
//! Because the order is the registry's and not the request's, two creates of one name
//! listing the SAME names in different orders are the same configuration, so the second
//! is the idempotent repeat `CreateThingType` documents rather than a conflict; a create
//! that changes WHICH names the type carries is still the conflict it documents.
//!
//! The table spans what the rule generalises over: how many names a create carries, which
//! order it carries them in (reversed, already ascending, shuffled), which character
//! classes the names use, how long they are, and whether a name repeats.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name:
/// the scope is how the router picks the claiming service. The signature itself is never
/// checked here — the harness turns request authentication off, exactly as an
/// unauthenticated emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The `searchableAttributes` of this response's own `thingTypeProperties` — what a
    /// read of one type (`DescribeThingType`) reports. `None` is an absent member.
    fn searchable_attributes(&self) -> Option<Vec<String>> {
        searchable_of(&self.body)
    }

    /// The `searchableAttributes` of the single `thingTypes` entry a filtered listing
    /// reports, or `None` when the listing carried no entry.
    fn listed_searchable_attributes(&self) -> Option<Vec<String>> {
        let entries = self.body.get("thingTypes").and_then(Value::as_array)?;
        let [entry] = entries.as_slice() else {
            return None;
        };
        searchable_of(entry)
    }

    /// A string member of the body, or `None` when it is absent or not a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// `thingTypeProperties.searchableAttributes` of a `ThingTypeDefinition`-shaped value.
fn searchable_of(value: &Value) -> Option<Vec<String>> {
    let names = value
        .get("thingTypeProperties")?
        .get("searchableAttributes")?
        .as_array()?;
    Some(
        names
            .iter()
            .map(|name| name.as_str().unwrap_or_default().to_string())
            .collect(),
    )
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached
/// the way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateThingType` carrying exactly `searchable` as its searchable attributes.
    async fn create_type(&self, thing_type_name: &str, searchable: &[String]) -> Reply {
        self.call(
            "POST",
            &format!("/thing-types/{thing_type_name}"),
            Some(&json!({
                "thingTypeProperties": { "searchableAttributes": searchable },
            })),
        )
        .await
    }

    async fn describe_type(&self, thing_type_name: &str) -> Reply {
        self.call("GET", &format!("/thing-types/{thing_type_name}"), None)
            .await
    }

    /// `ListThingTypes` narrowed to the one type registered under `thing_type_name`.
    async fn list_type(&self, thing_type_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/thing-types?thingTypeName={thing_type_name}"),
            None,
        )
        .await
    }
}

/// One create and the order its searchable attributes must be reported in afterwards.
struct Case {
    label: &'static str,
    thing_type_name: String,
    /// The names the create request lists, in the order it lists them.
    requested: Vec<String>,
    /// The order every reader must report, written out as ascending by name rather than
    /// computed, so the expectation states the rule instead of repeating the code.
    expected: Vec<String>,
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// The longest `AttributeName` the model admits — `length 0..128`
/// (`smithy_query(query="shape",shape="SearchableAttributes")`), with the pattern
/// `^[a-zA-Z0-9_.,@/:#-]+$` requiring at least one character.
fn longest_name() -> String {
    "m".repeat(128)
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "two names listed in descending order",
            thing_type_name: "descending".to_string(),
            requested: names(&["serial", "model"]),
            expected: names(&["model", "serial"]),
        },
        Case {
            label: "two names already ascending stay as they are",
            thing_type_name: "ascending".to_string(),
            requested: names(&["model", "serial"]),
            expected: names(&["model", "serial"]),
        },
        Case {
            label: "a single name",
            thing_type_name: "single".to_string(),
            requested: names(&["serial"]),
            expected: names(&["serial"]),
        },
        Case {
            label: "five names shuffled",
            thing_type_name: "shuffled".to_string(),
            requested: names(&["zone", "alpha", "mid", "beta", "omega"]),
            expected: names(&["alpha", "beta", "mid", "omega", "zone"]),
        },
        Case {
            label: "names using the punctuation the pattern allows",
            thing_type_name: "punctuated".to_string(),
            requested: names(&["serial.number", "owner@site", "line/1,2#3-4:5_6"]),
            expected: names(&["line/1,2#3-4:5_6", "owner@site", "serial.number"]),
        },
        Case {
            label: "digits, uppercase, underscore and lowercase order by character class",
            thing_type_name: "character-classes".to_string(),
            requested: names(&["beta", "Alpha", "9volt", "_pad"]),
            expected: names(&["9volt", "Alpha", "_pad", "beta"]),
        },
        Case {
            label: "a name comes before every longer name it is a prefix of",
            thing_type_name: "shared-prefix".to_string(),
            requested: names(&["serial-number", "serial", "seri"]),
            expected: names(&["seri", "serial", "serial-number"]),
        },
        Case {
            label: "a repeated name stays a repeated entry",
            thing_type_name: "repeated".to_string(),
            requested: names(&["serial", "model", "serial"]),
            expected: names(&["model", "serial", "serial"]),
        },
        Case {
            label: "the longest legal name beside a one-character name",
            thing_type_name: "longest".to_string(),
            requested: vec!["z".to_string(), longest_name()],
            expected: vec![longest_name(), "z".to_string()],
        },
    ]
}

#[tokio::test]
async fn every_reader_reports_a_thing_type_s_searchable_attributes_in_name_order() {
    let emulator = Emulator::new();

    for case in cases() {
        let label = case.label;
        let created = emulator
            .create_type(&case.thing_type_name, &case.requested)
            .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: CreateThingType must succeed, got {created:?}"
        );

        let described = emulator.describe_type(&case.thing_type_name).await;
        assert_eq!(
            described.status, 200,
            "case {label:?}: DescribeThingType must succeed, got {described:?}"
        );
        assert_eq!(
            described.searchable_attributes(),
            Some(case.expected.clone()),
            "case {label:?}: DescribeThingType must report {:?}, got {:?}",
            case.expected,
            described.searchable_attributes()
        );

        let listed = emulator.list_type(&case.thing_type_name).await;
        assert_eq!(
            listed.status, 200,
            "case {label:?}: ListThingTypes must succeed, got {listed:?}"
        );
        assert_eq!(
            listed.listed_searchable_attributes(),
            Some(case.expected.clone()),
            "case {label:?}: ListThingTypes must report {:?}, got {:?}",
            case.expected,
            listed.listed_searchable_attributes()
        );
    }
}

/// A second create of the same name whose searchable attributes are the same NAMES in
/// another order: the configuration the registry stored is the same, so the repeat is the
/// idempotent create `CreateThingType` documents — it mints no new identity and leaves the
/// stored order alone.
#[tokio::test]
async fn recreating_a_thing_type_with_reordered_searchable_attributes_is_idempotent() {
    let emulator = Emulator::new();

    for (index, (label, first, second, expected)) in [
        (
            "two names, reversed",
            names(&["serial", "model"]),
            names(&["model", "serial"]),
            names(&["model", "serial"]),
        ),
        (
            "four names, shuffled",
            names(&["zone", "alpha", "mid", "beta"]),
            names(&["mid", "zone", "beta", "alpha"]),
            names(&["alpha", "beta", "mid", "zone"]),
        ),
        (
            "a repeated name, the pair reversed",
            names(&["serial", "model", "serial"]),
            names(&["serial", "serial", "model"]),
            names(&["model", "serial", "serial"]),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let thing_type_name = format!("reordered-{index}");
        let created = emulator.create_type(&thing_type_name, &first).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: the first CreateThingType must succeed, got {created:?}"
        );
        let repeat = emulator.create_type(&thing_type_name, &second).await;
        assert_eq!(
            repeat.status, 200,
            "case {label:?}: a create listing the same names in another order is the same \
             configuration, got {repeat:?}"
        );
        assert_eq!(
            repeat.text("thingTypeId"),
            created.text("thingTypeId"),
            "case {label:?}: the repeat create must not mint a new thingTypeId, got {repeat:?}"
        );

        let described = emulator.describe_type(&thing_type_name).await;
        assert_eq!(
            described.searchable_attributes(),
            Some(expected.clone()),
            "case {label:?}: the type must still report {expected:?}, got {:?}",
            described.searchable_attributes()
        );
    }
}

/// A second create that changes WHICH names the type carries is still the conflict
/// `CreateThingType` documents: "If this call is made with the same thing type name but
/// different configuration a `ResourceAlreadyExistsException` is thrown."
#[tokio::test]
async fn recreating_a_thing_type_with_different_searchable_attributes_is_refused() {
    let emulator = Emulator::new();

    for (index, (label, first, second)) in [
        (
            "a name is added",
            names(&["serial"]),
            names(&["model", "serial"]),
        ),
        (
            "a name is replaced",
            names(&["serial", "model"]),
            names(&["serial", "firmware"]),
        ),
        (
            "a name is repeated instead of carried once",
            names(&["serial"]),
            names(&["serial", "serial"]),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let thing_type_name = format!("conflicting-{index}");
        let created = emulator.create_type(&thing_type_name, &first).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: the first CreateThingType must succeed, got {created:?}"
        );
        let conflicting = emulator.create_type(&thing_type_name, &second).await;
        assert_eq!(
            conflicting.status, 409,
            "case {label:?}: a different configuration must be refused, got {conflicting:?}"
        );
        assert_eq!(
            conflicting.error_code.as_deref(),
            Some("ResourceAlreadyExistsException"),
            "case {label:?}: the refusal must be ResourceAlreadyExistsException, got {:?}",
            conflicting.error_code
        );
    }
}
