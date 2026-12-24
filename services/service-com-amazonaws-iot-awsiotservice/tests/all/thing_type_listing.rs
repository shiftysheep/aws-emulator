// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of `ListThingTypes`: the filtered, paginated reader over the
//! AWS IoT thing-type registry.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a
//! restJson1 `GET /thing-types` request signed for the `iot` signing name — so what is
//! asserted is what an AWS SDK client would see, not an internal function's return value.
//!
//! The rule under test: `ListThingTypes` reports ONE PAGE of the thing types the registry
//! holds, in `thingTypeName` order, each entry built from the record `CreateThingType`
//! persisted (`thingTypeName`, `thingTypeArn`, `thingTypeProperties`,
//! `thingTypeMetadata`) — the same record `DescribeThingType` answers with; the request's
//! `thingTypeName` NARROWS that set to the type registered under that name; `maxResults`
//! bounds the page and `nextToken` is returned only while types remain and resumes the
//! SAME listing exactly once.
//!
//! Each table spans the class the rule generalises over — the form and length of a thing
//! type name, which properties a type carries, whether it is deprecated, how many types
//! match, and every page size from one to past the number of matches — rather than one
//! recorded request.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::describe_endpoint::percent_encode;

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";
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
    /// The `thingTypes` member as the list it is, or an empty list when it is absent.
    fn thing_types(&self) -> Vec<Value> {
        self.body
            .get("thingTypes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The `thingTypeName` of every entry, in the order the response carries them.
    fn names(&self) -> Vec<String> {
        self.thing_types()
            .iter()
            .map(|thing_type| {
                thing_type
                    .get("thingTypeName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    fn next_token(&self) -> Option<String> {
        self.body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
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

    async fn create_thing_type(&self, thing_type_name: &str, body: &Value) -> Reply {
        self.call(
            "POST",
            &format!("/thing-types/{}", percent_encode(thing_type_name)),
            Some(body),
        )
        .await
    }

    async fn describe_thing_type(&self, thing_type_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/thing-types/{}", percent_encode(thing_type_name)),
            None,
        )
        .await
    }

    async fn deprecate_thing_type(&self, thing_type_name: &str) -> Reply {
        self.call(
            "POST",
            &format!("/thing-types/{}/deprecate", percent_encode(thing_type_name)),
            Some(&json!({})),
        )
        .await
    }

    /// `GET /thing-types` with the query string `query` (already encoded).
    async fn list_thing_types(&self, query: &str) -> Reply {
        let path = if query.is_empty() {
            "/thing-types".to_string()
        } else {
            format!("/thing-types?{query}")
        };
        self.call("GET", &path, None).await
    }
}

/// The ARN a thing type registered in this harness's region must carry.
fn expected_arn(thing_type_name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thingtype/{thing_type_name}")
}

/// One thing type the fixture registers.
struct Fixture {
    thing_type_name: String,
    /// The `thingTypeProperties` the create carries, or `None` for a create that carries
    /// none at all.
    properties: Option<Value>,
    /// Whether the fixture deprecates the type after creating it.
    deprecated: bool,
}

impl Fixture {
    fn body(&self) -> Value {
        let mut body = Map::new();
        if let Some(properties) = &self.properties {
            body.insert("thingTypeProperties".to_string(), properties.clone());
        }
        Value::Object(body)
    }
}

/// A `ThingTypeName` using every character class its `^[a-zA-Z0-9:_-]+$` pattern allows
/// (`smithy_query(query="operation",operation="ListThingTypes")`).
const PUNCTUATED_NAME: &str = "Fleet:01_type-A";

/// The registry every case below reads. It spans what the rule generalises over:
///
/// * the form and length of `thingTypeName` — the shortest legal name, the longest
///   (`ThingTypeName` is `len 1..128`), and one using every character class its
///   `^[a-zA-Z0-9:_-]+$` allows;
/// * which properties a type carries — none at all, a description only, searchable
///   attributes, and an `mqtt5Configuration` with a propagating attribute;
/// * whether the type is deprecated, which does not remove it from the registry.
fn fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            thing_type_name: "a".to_string(),
            properties: None,
            deprecated: false,
        },
        Fixture {
            thing_type_name: PUNCTUATED_NAME.to_string(),
            properties: Some(json!({
                "thingTypeDescription": "a punctuated name, described",
                "searchableAttributes": ["color", "size"],
            })),
            deprecated: false,
        },
        Fixture {
            thing_type_name: "gateway".to_string(),
            properties: Some(json!({
                "mqtt5Configuration": {
                    "propagatingAttributes": [{
                        "userPropertyKey": "fleet",
                        "thingAttribute": "color",
                    }],
                },
            })),
            deprecated: false,
        },
        Fixture {
            thing_type_name: "n".repeat(128),
            properties: Some(json!({ "thingTypeDescription": "the longest legal name" })),
            deprecated: true,
        },
        Fixture {
            thing_type_name: "zulu-9".to_string(),
            properties: Some(json!({ "searchableAttributes": ["altitude"] })),
            deprecated: false,
        },
    ]
}

/// Register every fixture through the wire and answer their names in the order a listing
/// must report them: `thingTypeName` order.
async fn registry() -> (Emulator, Vec<String>) {
    let emulator = Emulator::new();
    let mut names = Vec::new();
    for fixture in fixtures() {
        let created = emulator
            .create_thing_type(&fixture.thing_type_name, &fixture.body())
            .await;
        assert_eq!(
            created.status,
            200,
            "fixture {:?}: CreateThingType must succeed, got {created:?}",
            fixture.thing_type_name
        );
        if fixture.deprecated {
            let deprecated = emulator
                .deprecate_thing_type(&fixture.thing_type_name)
                .await;
            assert_eq!(
                deprecated.status,
                200,
                "fixture {:?}: DeprecateThingType must succeed, got {deprecated:?}",
                fixture.thing_type_name
            );
        }
        names.push(fixture.thing_type_name.clone());
    }
    names.sort();
    (emulator, names)
}

#[tokio::test]
async fn every_registered_thing_type_is_listed_in_name_order_with_the_record_that_was_persisted() {
    let (emulator, ordered_names) = registry().await;

    let listed = emulator.list_thing_types("").await;
    assert_eq!(
        listed.status, 200,
        "an unfiltered ListThingTypes must succeed, got {listed:?}"
    );
    assert_eq!(
        listed.names(),
        ordered_names,
        "ListThingTypes must report every registered type in thingTypeName order, got {:?}",
        listed.names()
    );
    assert_eq!(
        listed.next_token(),
        None,
        "a listing that returned every type must carry no nextToken, got {:?}",
        listed.next_token()
    );

    // Every entry is the record the writer persisted: the reader of the same name answers
    // member-for-member. `ThingTypeDefinition` models no `thingTypeId`, which is the only
    // member of the read the listing does not carry.
    for entry in listed.thing_types() {
        let thing_type_name = entry
            .get("thingTypeName")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {entry:?}: a listed type must carry its name"))
            .to_string();
        let described = emulator.describe_thing_type(&thing_type_name).await;
        assert_eq!(
            described.status, 200,
            "case {thing_type_name:?}: DescribeThingType must succeed, got {described:?}"
        );
        let mut read = described
            .body
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("case {thing_type_name:?}: the read must be an object"));
        read.remove("thingTypeId");
        assert_eq!(
            entry,
            Value::Object(read),
            "case {thing_type_name:?}: the listed entry must be the persisted record, got {entry:?}"
        );
        assert_eq!(
            entry.get("thingTypeArn").and_then(Value::as_str),
            Some(expected_arn(&thing_type_name).as_str()),
            "case {thing_type_name:?}: the listed entry must carry the type's ARN, got {entry:?}"
        );
    }

    // A deprecated type is still a registered type: the listing reports it, carrying the
    // deprecation the registry recorded.
    let deprecated_names: Vec<String> = fixtures()
        .into_iter()
        .filter(|fixture| fixture.deprecated)
        .map(|fixture| fixture.thing_type_name)
        .collect();
    for thing_type_name in deprecated_names {
        let entry = listed
            .thing_types()
            .into_iter()
            .find(|entry| {
                entry.get("thingTypeName").and_then(Value::as_str) == Some(thing_type_name.as_str())
            })
            .unwrap_or_else(|| {
                panic!("case {thing_type_name:?}: a deprecated type must still be listed")
            });
        assert_eq!(
            entry
                .get("thingTypeMetadata")
                .and_then(|metadata| metadata.get("deprecated"))
                .and_then(Value::as_bool),
            Some(true),
            "case {thing_type_name:?}: a deprecated type must be listed as deprecated, got \
             {entry:?}"
        );
    }
}

/// One filter case: the query string a client sends, and the names it must select.
struct FilterCase {
    label: &'static str,
    query: String,
    expected: Vec<String>,
}

/// The filter table. Each row differs along what the filter rule generalises over: whether
/// the request carries `thingTypeName`, the form of the name it carries, and how many types
/// the name selects (every type, exactly one, none).
fn filter_cases() -> Vec<FilterCase> {
    let longest = "n".repeat(128);
    let mut every_name: Vec<String> = fixtures()
        .into_iter()
        .map(|fixture| fixture.thing_type_name)
        .collect();
    every_name.sort();
    vec![
        FilterCase {
            label: "no filter at all lists every registered type",
            query: String::new(),
            expected: every_name,
        },
        FilterCase {
            label: "the shortest legal name selects the type registered under it",
            query: "thingTypeName=a".to_string(),
            expected: vec!["a".to_string()],
        },
        FilterCase {
            label: "a name using the whole modelled alphabet",
            query: format!("thingTypeName={}", percent_encode(PUNCTUATED_NAME)),
            expected: vec![PUNCTUATED_NAME.to_string()],
        },
        FilterCase {
            label: "the longest legal name",
            query: format!("thingTypeName={longest}"),
            expected: vec![longest.clone()],
        },
        FilterCase {
            label: "a name the registry does not hold selects nothing",
            query: "thingTypeName=no-such-type".to_string(),
            expected: vec![],
        },
        FilterCase {
            label: "a name is matched in full, not as a prefix",
            query: "thingTypeName=gate".to_string(),
            expected: vec![],
        },
        FilterCase {
            label: "a name is matched case-sensitively",
            query: "thingTypeName=ZULU-9".to_string(),
            expected: vec![],
        },
    ]
}

#[tokio::test]
async fn the_thing_type_name_filter_selects_exactly_the_type_registered_under_it() {
    let (emulator, _) = registry().await;

    for case in filter_cases() {
        let label = case.label;
        let listed = emulator.list_thing_types(&case.query).await;
        assert_eq!(
            listed.status, 200,
            "case {label:?}: ListThingTypes must succeed, got {listed:?}"
        );
        assert_eq!(
            listed.names(),
            case.expected,
            "case {label:?}: wrong types selected, got {:?}",
            listed.names()
        );
        assert!(
            listed.body.get("thingTypes").is_some(),
            "case {label:?}: `thingTypes` must be reported even when nothing matches, got \
             {listed:?}"
        );
        assert_eq!(
            listed.next_token(),
            None,
            "case {label:?}: an unbounded page holds the whole listing, so it carries no \
             nextToken, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn an_empty_registry_reports_an_empty_list() {
    let emulator = Emulator::new();

    let listed = emulator.list_thing_types("").await;
    assert_eq!(
        listed.status, 200,
        "ListThingTypes over an empty registry must succeed, got {listed:?}"
    );
    assert_eq!(
        listed.thing_types(),
        Vec::<Value>::new(),
        "an empty registry must report an empty list, got {listed:?}"
    );
    assert!(
        listed.body.get("thingTypes").is_some(),
        "`thingTypes` must be reported even when the registry is empty, got {listed:?}"
    );
    assert_eq!(
        listed.next_token(),
        None,
        "an empty listing must carry no nextToken, got {listed:?}"
    );
}

#[tokio::test]
async fn every_page_size_walks_the_listing_once_through_its_next_token() {
    let (emulator, ordered_names) = registry().await;
    let total = ordered_names.len();

    // Exhaustive over the page size rather than sampled: every size from the modelled
    // minimum (`RegistryMaxResults` is `range 1..250`) to one past the number of types,
    // plus the modelled maximum. Each walk must visit the listing exactly once, in order,
    // whatever the boundary falls between.
    let mut page_sizes: Vec<usize> = (1..=total + 1).collect();
    page_sizes.push(250);

    for page_size in page_sizes {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut query = format!("maxResults={page_size}");
            if let Some(token) = &token {
                query.push_str(&format!("&nextToken={}", percent_encode(token)));
            }
            let page = emulator.list_thing_types(&query).await;
            assert_eq!(
                page.status, 200,
                "page size {page_size}, page {pages}: ListThingTypes must succeed, got {page:?}"
            );
            let names = page.names();
            assert!(
                names.len() <= page_size,
                "page size {page_size}, page {pages}: a page must not exceed maxResults, got \
                 {names:?}"
            );
            walked.extend(names);
            assert_eq!(
                page.next_token().is_some(),
                walked.len() < total,
                "page size {page_size}, page {pages}: nextToken must appear exactly while types \
                 remain, got {page:?}"
            );
            token = page.next_token();
            pages += 1;
            assert!(
                pages <= total + 2,
                "page size {page_size}: the walk must terminate, got {walked:?}"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, ordered_names,
            "page size {page_size}: the pages must concatenate to the whole listing once, got \
             {walked:?}"
        );
    }
}

#[tokio::test]
async fn a_next_token_this_listing_did_not_issue_is_refused() {
    let (emulator, _) = registry().await;

    // A token the UNFILTERED listing issued: replaying it against the filtered listing
    // resumes a cut that listing never made, so it is refused rather than silently
    // resuming a different one from the middle.
    let unfiltered = emulator.list_thing_types("maxResults=1").await;
    let unfiltered_token = unfiltered
        .next_token()
        .unwrap_or_else(|| panic!("a truncated listing must carry a nextToken: {unfiltered:?}"));

    let cases: Vec<(&str, String)> = vec![
        ("the empty token", String::new()),
        (
            "a token that is not hex at all",
            "not-a-real-token".to_string(),
        ),
        // Hex that decodes to text no listing ever issued.
        ("hex of arbitrary text", ::hex::encode("zulu")),
        (
            "a token of the unfiltered listing, replayed with a filter",
            unfiltered_token.clone(),
        ),
    ];

    for (label, token) in cases {
        let query = if label.ends_with("replayed with a filter") {
            format!("thingTypeName=gateway&nextToken={}", percent_encode(&token))
        } else {
            format!("nextToken={}", percent_encode(&token))
        };
        let refused = emulator.list_thing_types(&query).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: must be refused 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/"),
            "case {label:?}: must be refused InvalidRequestException, got {refused:?}"
        );
    }

    // The same token against the listing that DID issue it resumes it.
    let resumed = emulator
        .list_thing_types(&format!("nextToken={}", percent_encode(&unfiltered_token)))
        .await;
    assert_eq!(
        resumed.status, 200,
        "the issuing listing must accept its own token, got {resumed:?}"
    );
}

#[tokio::test]
async fn max_results_is_honoured_at_its_modelled_bounds_and_refused_outside_them() {
    let (emulator, ordered_names) = registry().await;

    // `RegistryMaxResults` is `range 1..250`
    // (`smithy_query(query="operation",operation="ListThingTypes")`): both bounds are
    // served, and one past either bound is refused.
    let smallest = emulator.list_thing_types("maxResults=1").await;
    assert_eq!(
        smallest.names(),
        ordered_names[..1].to_vec(),
        "maxResults=1 must report exactly one type, got {smallest:?}"
    );
    let largest = emulator.list_thing_types("maxResults=250").await;
    assert_eq!(
        largest.names(),
        ordered_names,
        "maxResults=250 must report every type the registry holds, got {largest:?}"
    );
    assert_eq!(
        largest.next_token(),
        None,
        "a page that held every type must carry no nextToken, got {largest:?}"
    );

    for out_of_range in ["0", "251"] {
        let refused = emulator
            .list_thing_types(&format!("maxResults={out_of_range}"))
            .await;
        assert_eq!(
            refused.status, 400,
            "case maxResults={out_of_range}: must be refused 400, got {refused:?}"
        );
    }
}
