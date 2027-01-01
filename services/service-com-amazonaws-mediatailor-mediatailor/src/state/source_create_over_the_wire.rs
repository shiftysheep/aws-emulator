// SPDX-License-Identifier: CC0-1.0

//! What a source CREATE stores, and what it refuses, end to end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service
//! mounted on it: a signed request is built, dispatched and the JSON response
//! read back — so what is checked is the emulator's wire behaviour, not a
//! handler's return value. It mounts this service alone, so it lives in this
//! crate rather than in the router's own test target, which links every service
//! crate at once.
//!
//! The rule under test is the one both source creates implement: a source is a
//! resource minted under the PAIR of identifiers that addresses it — the source
//! location it is contained by, then its own name — so a create stores the
//! members the request carried plus the ARN and the two instants the service
//! derives, every later read reports that stored record, and a request the
//! record cannot be built from is refused and stores NOTHING: a name the
//! container already holds, a package the content cannot be fetched through, or
//! a tag set past what a resource holds. The same pair-keying is why one name
//! identifies one source per container and not per account.
//!
//! The sibling suite pins the accepted round trip over several package sets;
//! the tables here span what the create REFUSES and what sizes of tag set it
//! keeps, both source kinds each time, since a VOD source and a live source are
//! the same record under two route segments.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{MAX_HTTP_PACKAGE_CONFIGURATIONS, MAX_TAGS_PER_RESOURCE, MAX_TAG_KEY_LENGTH};

/// The Region this suite signs for, so the ARNs it builds are the ones the
/// request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The account every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The signature a request of this suite carries. It is never verified here
/// (this router runs with request authentication off); the `Authorization`
/// header's CREDENTIAL SCOPE is what matters, since it routes the request to
/// this service and tells the handler which Region's ARN to mint.
const SIGNATURE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// `CreateVodSource`, `CreateLiveSource`, `DescribeVodSource`,
/// `DescribeLiveSource` and `ListTagsForResource` all answer HTTP 200
/// (`smithy_query(query="operation",operation="CreateVodSource,CreateLiveSource,DescribeVodSource,DescribeLiveSource,ListTagsForResource")`).
const OK_STATUS: u16 = 200;

/// The refusal a source route answers a pair of names the account holds no
/// source under with: HTTP 404 under the error code `NotFoundException`.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The refusal this service answers a request its model cannot constrain with:
/// `BadRequestException`, HTTP 400 — the one client error the MediaTailor model
/// declares.
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// The two kinds of source a source location contains, each named the way the
/// routes and the wire shapes name it: the path segment its routes address it
/// under, the member every response names the source by, and the shape name the
/// service's refusals call one
/// (`smithy_query(query="operation",operation="CreateVodSource,CreateLiveSource")`).
const SOURCE_KINDS: &[(&str, &str, &str)] = &[
    ("vodSource", "VodSourceName", "VodSource"),
    ("liveSource", "LiveSourceName", "LiveSource"),
];

/// One dispatched request's answer.
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header restJson1 resolves an error shape from.
    error_code: String,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    body: Value,
}

impl Reply {
    fn get(&self, pointer: &str) -> &Value {
        self.body.pointer(pointer).unwrap_or(&Value::Null)
    }

    fn string(&self, pointer: &str) -> String {
        self.get(pointer).as_str().unwrap_or_default().to_string()
    }

    /// The refusal's text, read under whichever member the error shape that
    /// answered declares for it: this service's one modelled error spells it
    /// `Message`, the shapes it synthesises spell it `message`.
    fn message(&self) -> String {
        match self.get("/Message").as_str() {
            Some(text) => text.to_string(),
            None => self.get("/message").as_str().unwrap_or_default().to_string(),
        }
    }
}

/// The emulator under test: the MediaTailor service mounted on the real router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        Self { router }
    }

    async fn request(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let payload = match body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("api.mediatailor.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/mediatailor/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature={SIGNATURE}"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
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

    /// `CreateSourceLocation`: the container a source is addressed through
    /// (`POST /sourceLocation/{SourceLocationName}`).
    async fn create_source_location(&self, name: &str) -> Reply {
        self.request(
            "POST",
            &format!("/sourceLocation/{}", encode(name)),
            Some(json!({ "HttpConfiguration": { "BaseUrl": "https://origin.example.com" } })),
        )
        .await
    }

    /// `CreateVodSource` / `CreateLiveSource`: both identifiers are
    /// `@httpLabel`s and every other member travels in the body
    /// (`POST /sourceLocation/{SourceLocationName}/<kind>/{<Kind>Name}`).
    async fn create_source(
        &self,
        kind: &str,
        source_location: &str,
        name: &str,
        body: &Value,
    ) -> Reply {
        self.request(
            "POST",
            &source_uri(kind, source_location, name),
            Some(body.clone()),
        )
        .await
    }

    async fn describe_source(&self, kind: &str, source_location: &str, name: &str) -> Reply {
        self.request("GET", &source_uri(kind, source_location, name), None)
            .await
    }

    async fn list_tags(&self, arn: &str) -> Reply {
        self.request("GET", &format!("/tags/{}", encode(arn)), None)
            .await
    }
}

/// The URI one source of `kind` inside `source_location` is addressed at: the
/// container, the kind's own path segment, then the source's own name.
fn source_uri(kind: &str, source_location: &str, name: &str) -> String {
    format!(
        "/sourceLocation/{}/{kind}/{}",
        encode(source_location),
        encode(name)
    )
}

/// Percent-encode a value bound to a URI path segment, the way an AWS SDK does:
/// everything outside the RFC 3986 unreserved set is escaped, so a name's
/// reserved characters stay inside one path segment.
fn encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The ARN a source of `kind` stored as `name` inside `source_location` reports:
/// the kind's own resource type, then both identifiers that address it.
fn expected_source_arn(kind: &str, source_location: &str, name: &str) -> String {
    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:{kind}/{source_location}/{name}")
}

/// The sentence a source route answers a pair of names the account holds no
/// source of that kind under with: the service's own fixed text around the
/// source location the request addressed and the shape name of the kind, with
/// the separator that kind's recorded sentence puts after `SourceLocation`
/// ([`crate::state::SourceKind::source_location_separator`], read from the kind
/// the shape name belongs to so the statements of this sentence cannot drift).
fn expected_source_not_found_message(shape: &str, source_location: &str) -> String {
    let separator = crate::state::SourceKind::from_shape_name(shape)
        .unwrap_or_else(|| panic!("the suite names a source kind the service holds, got {shape:?}"))
        .source_location_separator();
    format!(
        "Your request can't be completed because the specified {shape} does not exist for \
         SourceLocation{separator} {source_location}. Create a {shape} with this name or correct \
         the name and resubmit your request."
    )
}

/// The sentence a create answers a name the container already holds with: the
/// service's own fixed text around the shape name of the kind, which says the
/// source exists and asks for a unique one.
fn expected_already_exists_message(shape: &str) -> String {
    format!("This {shape} already exists. Create a unique {shape} and resubmit your request.")
}

/// `count` HTTP package configurations, so a row can differ from the others in
/// HOW MANY packages the source is fetched through rather than only in their
/// values. `Type`'s values are the model's own ("Supported values are HLS and
/// DASH", `smithy_query(query="shape",shape="HttpPackageConfiguration")`).
fn package_configurations(count: usize) -> Value {
    json!((0..count)
        .map(|index| json!({
            "Path": format!("/package-{index}/index.m3u8"),
            "SourceGroup": format!("group-{index}"),
            "Type": if index % 2 == 0 { "HLS" } else { "DASH" },
        }))
        .collect::<Vec<Value>>())
}

/// `count` tags, so a row can differ from the others in HOW MANY tags the
/// create carries rather than only in their values.
fn tag_set(count: usize) -> Value {
    let mut tags = Map::new();
    for index in 0..count {
        tags.insert(format!("key-{index}"), json!(format!("value-{index}")));
    }
    Value::Object(tags)
}

#[tokio::test]
async fn a_source_name_its_container_already_holds_is_refused_and_leaves_the_stored_source_alone() {
    for (kind, name_member, shape) in SOURCE_KINDS {
        let case = format!("{kind} name collision");
        let emulator = Emulator::new();
        let container = "collision-container";
        assert_eq!(
            emulator.create_source_location(container).await.status,
            OK_STATUS,
            "case {case:?}: expected the container of the source to be created"
        );

        let name = "shared-name";
        let stored_packages = package_configurations(1);
        let created = emulator
            .create_source(
                kind,
                container,
                name,
                &json!({
                    "HttpPackageConfigurations": stored_packages,
                    "tags": { "Env": "first" },
                }),
            )
            .await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {case:?}: expected the first create to be served, got {} {:?}",
            created.status, created.body
        );

        // The second create names a source the container already holds, so it is
        // refused in the service's own words.
        let refused = emulator
            .create_source(
                kind,
                container,
                name,
                &json!({
                    "HttpPackageConfigurations": package_configurations(2),
                    "tags": { "Env": "second" },
                }),
            )
            .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.as_str(),
                refused.message()
            ),
            (
                BAD_REQUEST_STATUS,
                BAD_REQUEST_CODE,
                expected_already_exists_message(shape)
            ),
            "case {case:?}: expected the create of a name already held to be refused, got {} {:?}",
            refused.status,
            refused.body
        );

        // And it changed nothing: the read still reports the record the first
        // create stored, packages and tags alike.
        let described = emulator.describe_source(kind, container, name).await;
        assert_eq!(
            (
                described.status,
                described.get("/HttpPackageConfigurations").clone(),
                described.get("/tags").clone(),
            ),
            (OK_STATUS, stored_packages.clone(), json!({ "Env": "first" })),
            "case {case:?}: expected the refused create to leave the stored source alone, got {:?}",
            described.body
        );

        // A source is keyed by the PAIR of identifiers that addresses it, so the
        // same name in another container is another source, with its own ARN.
        let other = "other-container";
        assert_eq!(
            emulator.create_source_location(other).await.status,
            OK_STATUS,
            "case {case:?}: expected the second container to be created"
        );
        let elsewhere = emulator
            .create_source(
                kind,
                other,
                name,
                &json!({ "HttpPackageConfigurations": package_configurations(1) }),
            )
            .await;
        assert_eq!(
            (elsewhere.status, elsewhere.string("/Arn")),
            (OK_STATUS, expected_source_arn(kind, other, name)),
            "case {case:?}: expected the same name in another container to be its own source, got \
             {} {:?}",
            elsewhere.status,
            elsewhere.body
        );
        assert_eq!(
            elsewhere.string(&format!("/{name_member}")),
            name,
            "case {case:?}: expected the create to report the name it stored, got {:?}",
            elsewhere.body
        );
    }
}

/// Every way a request can fail to describe a storable source: a package the
/// content cannot be fetched through (its relative `Path` or the `SourceGroup`
/// it feeds left empty), a package list past what one stored source holds, and a
/// tag set past what a resource holds — one row per bound, each tested one past
/// the bound.
fn refused_bodies() -> Vec<(String, Value)> {
    vec![
        (
            "a package with no path".to_string(),
            json!({
                "HttpPackageConfigurations": [
                    { "Path": "", "SourceGroup": "default", "Type": "HLS" },
                ],
            }),
        ),
        (
            "a package with no source group".to_string(),
            json!({
                "HttpPackageConfigurations": [
                    { "Path": "/index.m3u8", "SourceGroup": "", "Type": "HLS" },
                ],
            }),
        ),
        (
            format!("{} packages, one past the bound", MAX_HTTP_PACKAGE_CONFIGURATIONS + 1),
            json!({
                "HttpPackageConfigurations":
                    package_configurations(MAX_HTTP_PACKAGE_CONFIGURATIONS + 1),
            }),
        ),
        (
            format!("{} tags, one past the bound", MAX_TAGS_PER_RESOURCE + 1),
            json!({
                "HttpPackageConfigurations": package_configurations(1),
                "tags": tag_set(MAX_TAGS_PER_RESOURCE + 1),
            }),
        ),
        (
            format!("a tag key {} characters long", MAX_TAG_KEY_LENGTH + 1),
            json!({
                "HttpPackageConfigurations": package_configurations(1),
                "tags": Value::Object(Map::from_iter([(
                    "k".repeat(MAX_TAG_KEY_LENGTH + 1),
                    json!("value"),
                )])),
            }),
        ),
    ]
}

#[tokio::test]
async fn a_source_create_the_service_cannot_store_is_refused_and_stores_nothing() {
    for (kind, _, shape) in SOURCE_KINDS {
        for (row, body) in refused_bodies() {
            let case = format!("{kind} created with {row}");
            let emulator = Emulator::new();
            let container = "refusal-container";
            assert_eq!(
                emulator.create_source_location(container).await.status,
                OK_STATUS,
                "case {case:?}: expected the container of the source to be created"
            );

            let name = "unstorable-source";
            let refused = emulator.create_source(kind, container, name, &body).await;
            assert_eq!(
                (refused.status, refused.error_code.as_str()),
                (BAD_REQUEST_STATUS, BAD_REQUEST_CODE),
                "case {case:?}: expected the modelled client error, got {} {:?}",
                refused.status,
                refused.body
            );
            assert!(
                !refused.message().is_empty(),
                "case {case:?}: expected the refusal to say what it refused, got {:?}",
                refused.body
            );

            // Nothing was stored: the read of the name the refused create
            // addressed is answered as a miss, in the service's own words.
            let missing = emulator.describe_source(kind, container, name).await;
            assert_eq!(
                (
                    missing.status,
                    missing.error_code.as_str(),
                    missing.message()
                ),
                (
                    NOT_FOUND_STATUS,
                    NOT_FOUND_CODE,
                    expected_source_not_found_message(shape, container)
                ),
                "case {case:?}: expected a refused create to store nothing, got {} {:?}",
                missing.status,
                missing.body
            );
        }
    }
}

#[tokio::test]
async fn a_create_at_the_package_bound_is_served_and_reported_by_the_read() {
    // The published bound itself is storable; one past it is a row of
    // `refused_bodies`.
    for (kind, _, _) in SOURCE_KINDS {
        for count in [1_usize, MAX_HTTP_PACKAGE_CONFIGURATIONS] {
            let case = format!("{kind} with {count} package(s)");
            let emulator = Emulator::new();
            let container = "bound-container";
            assert_eq!(
                emulator.create_source_location(container).await.status,
                OK_STATUS,
                "case {case:?}: expected the container of the source to be created"
            );

            let name = "bounded-source";
            let packages = package_configurations(count);
            let created = emulator
                .create_source(
                    kind,
                    container,
                    name,
                    &json!({ "HttpPackageConfigurations": packages }),
                )
                .await;
            assert_eq!(
                (
                    created.status,
                    created.get("/HttpPackageConfigurations").clone()
                ),
                (OK_STATUS, packages.clone()),
                "case {case:?}: expected the create to answer the packages it stored, got {} {:?}",
                created.status,
                created.body
            );
            assert_eq!(
                emulator
                    .describe_source(kind, container, name)
                    .await
                    .get("/HttpPackageConfigurations"),
                &packages,
                "case {case:?}: expected the read to report the stored packages"
            );
        }
    }
}

#[tokio::test]
async fn a_create_stores_the_tag_set_it_carries_at_every_size() {
    // No tags at all, one, several, and the published bound; one past it is a
    // row of `refused_bodies`.
    for (kind, _, _) in SOURCE_KINDS {
        for count in [0_usize, 1, 3, MAX_TAGS_PER_RESOURCE] {
            let case = format!("{kind} created with {count} tag(s)");
            let emulator = Emulator::new();
            let container = "tagged-container";
            assert_eq!(
                emulator.create_source_location(container).await.status,
                OK_STATUS,
                "case {case:?}: expected the container of the source to be created"
            );

            let name = "tagged-source";
            let tags = tag_set(count);
            let created = emulator
                .create_source(
                    kind,
                    container,
                    name,
                    &json!({
                        "HttpPackageConfigurations": package_configurations(1),
                        "tags": tags,
                    }),
                )
                .await;
            assert_eq!(
                (created.status, created.get("/tags").clone()),
                (OK_STATUS, tags.clone()),
                "case {case:?}: expected the create to answer the tag set it stored, got {} {:?}",
                created.status,
                created.body
            );

            // The read of the source and the read of its tags report the same
            // set: tags live once, under the ARN the create minted.
            let arn = expected_source_arn(kind, container, name);
            assert_eq!(
                created.string("/Arn"),
                arn,
                "case {case:?}: expected the create to report the ARN it minted, got {:?}",
                created.body
            );
            assert_eq!(
                emulator
                    .describe_source(kind, container, name)
                    .await
                    .get("/tags"),
                &tags,
                "case {case:?}: expected the read of the source to report its tag set"
            );
            let listed = emulator.list_tags(&arn).await;
            assert_eq!(
                (listed.status, listed.get("/tags").clone()),
                (OK_STATUS, tags.clone()),
                "case {case:?}: expected the tag read to report the same set, got {} {:?}",
                listed.status,
                listed.body
            );
        }
    }
}
