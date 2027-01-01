// SPDX-License-Identifier: CC0-1.0

//! The source locations MediaTailor holds, written and read end to end over
//! HTTP.
//!
//! Every assertion here goes through the production router with THIS service
//! mounted on it: a signed request is built, dispatched and the JSON response
//! read back — so what is checked is the emulator's wire behaviour, not a
//! handler's return value. It mounts this service alone, so it lives in this
//! crate rather than in the router's own test target, which links every service
//! crate at once.
//!
//! The rule under test is the one the source-location slice implements: a source
//! location is a resource persisted under its `SourceLocationName`, so
//! `CreateSourceLocation` mints it ONCE — with the ARN and the two instants the
//! service derives — `DescribeSourceLocation` and `ListSourceLocations` report
//! that same stored record member for member, an accepted
//! `UpdateSourceLocation` REPLACES the configuration every later read reports,
//! the listing walks the stored source locations in name order and pages them
//! with a token this service issued, and a request the stored record cannot be
//! built from is refused and stores nothing.
//!
//! A source location is also the CONTAINER its sources are addressed through, so
//! the same rule covers them: a VOD source and a live source are persisted under
//! the pair of identifiers that addresses each one, their reads report what their
//! writes stored, and `DeleteSourceLocation` is held back while the location
//! still contains one — removing it would leave those sources addressable through
//! nothing.
//!
//! The tables span the class the rule generalises over: a source location with
//! nothing but the required host configuration, each value of `AccessType`, a
//! default segment delivery configuration, one and several segment delivery
//! configurations, tag sets from none to several, and several forms of name;
//! crossed with every page size from one item to the published maximum, with each
//! way a request can fail to describe a storable source location, with each part
//! of a stored configuration an update replaces, and with both source kinds over
//! several HTTP package configurations.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::ACCESS_TYPE_VALUES;
use crate::state::SourceKind;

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

/// `CreateSourceLocation`, `DescribeSourceLocation`, `ListSourceLocations` and
/// `DeleteSourceLocation` all answer HTTP 200
/// (`smithy_query(query="operation",operation="CreateSourceLocation,DescribeSourceLocation,ListSourceLocations,DeleteSourceLocation")`).
const OK_STATUS: u16 = 200;

/// The refusal a source-location route answers a name the account holds no
/// source location under with: HTTP 404 under the error code
/// `NotFoundException`.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The refusal this service answers a request its model cannot constrain with:
/// `BadRequestException`, HTTP 400 — the one client error the MediaTailor model
/// declares.
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// `MaxResults`' modelled range, `@range(min: 1, max: 100)`
/// (`smithy_query(query="operation",operation="ListSourceLocations")`).
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// The sentence a source-location route answers a name the account holds no
/// source location under with: a fixed sentence that names NO identifier, the
/// form this service words a miss of a source location in — the name the caller
/// addressed is the name it sent, so the refusal does not repeat it.
const EXPECTED_NOT_FOUND_MESSAGE: &str = "The specified source-location doesn't exist.";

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

    /// The `SourceLocationName` of each reported source location, in the order
    /// reported.
    fn reported_names(&self) -> Vec<String> {
        self.get("/Items")
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.get("SourceLocationName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn next_token(&self) -> Option<String> {
        self.get("/NextToken").as_str().map(str::to_string)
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

    /// `CreateSourceLocation`: `SourceLocationName` is the `@httpLabel`, every
    /// other member travels in the body
    /// (`POST /sourceLocation/{SourceLocationName}`).
    async fn create(&self, name: &str, body: &Value) -> Reply {
        self.request(
            "POST",
            &format!("/sourceLocation/{}", encode(name)),
            Some(body.clone()),
        )
        .await
    }

    async fn describe(&self, name: &str) -> Reply {
        self.request("GET", &format!("/sourceLocation/{}", encode(name)), None)
            .await
    }

    async fn delete(&self, name: &str) -> Reply {
        self.request("DELETE", &format!("/sourceLocation/{}", encode(name)), None)
            .await
    }

    /// `ListSourceLocations`: both members travel in the query string
    /// (`GET /sourceLocations`).
    async fn list(&self, query: &[(&str, String)]) -> Reply {
        let pairs: Vec<String> = query
            .iter()
            .map(|(name, value)| format!("{name}={}", encode(value)))
            .collect();
        let uri = if pairs.is_empty() {
            "/sourceLocations".to_string()
        } else {
            format!("/sourceLocations?{}", pairs.join("&"))
        };
        self.request("GET", &uri, None).await
    }

    async fn list_tags(&self, arn: &str) -> Reply {
        self.request("GET", &format!("/tags/{}", encode(arn)), None)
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
        self.request("POST", &source_uri(kind, source_location, name), Some(body.clone()))
            .await
    }

    async fn describe_source(&self, kind: &str, source_location: &str, name: &str) -> Reply {
        self.request("GET", &source_uri(kind, source_location, name), None)
            .await
    }

    async fn update_source(
        &self,
        kind: &str,
        source_location: &str,
        name: &str,
        body: &Value,
    ) -> Reply {
        self.request("PUT", &source_uri(kind, source_location, name), Some(body.clone()))
            .await
    }

    async fn delete_source(&self, kind: &str, source_location: &str, name: &str) -> Reply {
        self.request("DELETE", &source_uri(kind, source_location, name), None)
            .await
    }

    /// `UpdateSourceLocation`: `SourceLocationName` is the `@httpLabel`, every
    /// other member travels in the body
    /// (`PUT /sourceLocation/{SourceLocationName}`).
    async fn update(&self, name: &str, body: &Value) -> Reply {
        self.request(
            "PUT",
            &format!("/sourceLocation/{}", encode(name)),
            Some(body.clone()),
        )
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

/// Percent-encode a value bound to a URI path segment or query parameter, the
/// way an AWS SDK does: everything outside the RFC 3986 unreserved set is
/// escaped, so a name's reserved characters stay inside one path segment.
fn encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The ARN a source location stored under `name` reports.
fn expected_arn(name: &str) -> String {
    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:sourceLocation/{name}")
}

/// One row of the table: a `SourceLocationName` and the request body that
/// describes the source location stored under it.
struct Row {
    case: &'static str,
    name: String,
    body: Value,
}

/// The source locations the table spans. Each row differs from the others in
/// the access configuration it carries (every `AccessType` the model declares is
/// covered), whether it names a default segment delivery server, how many
/// segment delivery configurations it has, how many tags it carries, and the
/// form of its name.
fn table() -> Vec<Row> {
    let mut rows = vec![
        Row {
            case: "nothing but the required host configuration",
            name: "minimal".to_string(),
            body: json!({
                "HttpConfiguration": { "BaseUrl": "https://example.com/source" },
            }),
        },
        Row {
            case: "a default segment delivery server and one segment delivery configuration",
            name: "segments.delivered_1".to_string(),
            body: json!({
                "HttpConfiguration": { "BaseUrl": "https://origin.example.com" },
                "DefaultSegmentDeliveryConfiguration": {
                    "BaseUrl": "https://cdn.example.com",
                },
                "SegmentDeliveryConfigurations": [
                    { "Name": "primary", "BaseUrl": "https://cdn.example.com/primary" },
                ],
            }),
        },
        Row {
            case: "three segment delivery configurations, one of them a relative URL, three tags",
            name: "a".to_string(),
            body: json!({
                "HttpConfiguration": { "BaseUrl": "http://origin.example.com:8080/base" },
                "SegmentDeliveryConfigurations": [
                    { "Name": "one", "BaseUrl": "https://cdn.example.com/one" },
                    { "Name": "two", "BaseUrl": "/relative/path" },
                    { "Name": "three" },
                ],
                "tags": { "Env": "dev", "Team": "video", "Cost-Center": "1234" },
            }),
        },
    ];
    // Every value of `AccessType` the model declares, each as its own source
    // location: the access configuration is stored and reported whichever
    // authentication it names.
    for access_type in ACCESS_TYPE_VALUES {
        rows.push(Row {
            case: "an access configuration",
            name: format!("access-{}", access_type.to_lowercase()),
            body: json!({
                "HttpConfiguration": { "BaseUrl": "https://bucket.s3.us-east-1.amazonaws.com" },
                "AccessConfiguration": {
                    "AccessType": access_type,
                    "SecretsManagerAccessTokenConfiguration": {
                        "HeaderName": "x-mediapackage-token",
                        "SecretArn": "arn:aws:secretsmanager:us-east-1:000000000000:secret:token",
                        "SecretStringKey": "token",
                    },
                },
                "tags": { "Access": *access_type },
            }),
        });
    }
    rows
}

/// The members a stored source location reports back unchanged, as JSON
/// pointers into the response: everything the request carried beyond its name.
const ECHOED_MEMBERS: &[&str] = &[
    "/HttpConfiguration",
    "/AccessConfiguration",
    "/DefaultSegmentDeliveryConfiguration",
    "/SegmentDeliveryConfigurations",
];

/// Asserts that `reply` reports the source location row `row` describes.
fn assert_reports_row(case: &str, call: &str, reply: &Reply, row: &Row) {
    assert_eq!(
        reply.status, OK_STATUS,
        "case {case:?}: expected {call} to answer {OK_STATUS}, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.string("/SourceLocationName"),
        row.name,
        "case {case:?}: expected {call} to report the source location's own name, got {:?}",
        reply.get("/SourceLocationName")
    );
    assert_eq!(
        reply.string("/Arn"),
        expected_arn(&row.name),
        "case {case:?}: expected {call} to report the ARN derived from the name and the \
         request's Region, got {:?}",
        reply.get("/Arn")
    );
    for member in ECHOED_MEMBERS {
        let requested = row.body.pointer(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            reply.get(member),
            &requested,
            "case {case:?}: expected {call} to report {member} as the request configured it, \
             got {:?}",
            reply.get(member)
        );
    }
    let requested_tags = row.body.pointer("/tags").cloned().unwrap_or(json!({}));
    assert_eq!(
        reply.get("/tags"),
        &requested_tags,
        "case {case:?}: expected {call} to report the tag set the source location carries, \
         got {:?}",
        reply.get("/tags")
    );
    // Both instants are reported, and a source location nothing has modified
    // since it was created reports the same instant for each.
    let created = reply.get("/CreationTime").as_f64();
    let modified = reply.get("/LastModifiedTime").as_f64();
    assert!(
        created.is_some_and(|seconds| seconds > 0.0),
        "case {case:?}: expected {call} to report a CreationTime, got {:?}",
        reply.get("/CreationTime")
    );
    assert_eq!(
        created, modified,
        "case {case:?}: expected {call} to report one instant for a source location nothing \
         has modified, got {:?} and {:?}",
        reply.get("/CreationTime"),
        reply.get("/LastModifiedTime")
    );
}

#[tokio::test]
async fn a_created_source_location_is_reported_by_every_read() {
    let emulator = Emulator::new();

    for row in table() {
        let created = emulator.create(&row.name, &row.body).await;
        assert_reports_row(row.case, "CreateSourceLocation", &created, &row);

        // The read reports the SAME stored record: the create response and the
        // describe response carry the same members.
        let described = emulator.describe(&row.name).await;
        assert_reports_row(row.case, "DescribeSourceLocation", &described, &row);
        assert_eq!(
            described.body, created.body,
            "case {:?}: expected DescribeSourceLocation to report what the create stored, got \
             {:?}",
            row.case, described.body
        );

        // And the tagging surface addresses it by the ARN the create minted.
        let tags = emulator.list_tags(&expected_arn(&row.name)).await;
        assert_eq!(
            tags.status, OK_STATUS,
            "case {:?}: expected the source location's ARN to address a taggable resource, got \
             {} {:?}",
            row.case, tags.status, tags.body
        );
        assert_eq!(
            tags.get("/tags"),
            created.get("/tags"),
            "case {:?}: expected one tag set behind both surfaces, got {:?}",
            row.case,
            tags.get("/tags")
        );
    }

    // Every stored source location is reported by the listing, each as the
    // record its own read reports.
    let listed = emulator.list(&[]).await;
    for row in table() {
        let item = listed
            .get("/Items")
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("SourceLocationName") == Some(&json!(row.name)))
            })
            .cloned()
            .unwrap_or(Value::Null);
        let item = Reply {
            status: listed.status,
            error_code: listed.error_code.clone(),
            body: item,
        };
        assert_reports_row(row.case, "ListSourceLocations", &item, &row);
    }
}

#[tokio::test]
async fn the_listing_pages_every_stored_source_location_in_name_order() {
    let emulator = Emulator::new();

    let mut stored: Vec<String> = Vec::new();
    for row in table() {
        assert_eq!(
            emulator.create(&row.name, &row.body).await.status,
            OK_STATUS,
            "case {:?}: expected the source location under test to be created",
            row.case
        );
        stored.push(row.name.clone());
    }
    // The store is ordered by the name each source location is held under, so
    // that is the order every page walks.
    let in_name_order: Vec<String> = stored.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();

    // Every page size from one item up to the published maximum, each walked to
    // the end: the pages together report every stored source location, once,
    // in name order.
    for page_size in [1_i64, 2, 3, MAX_MAX_RESULTS] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut query: Vec<(&str, String)> = vec![("maxResults", page_size.to_string())];
            if let Some(resume) = token.clone() {
                query.push(("nextToken", resume));
            }
            let page = emulator.list(&query).await;
            assert_eq!(
                page.status, OK_STATUS,
                "case {case:?}: expected page {pages} to answer {OK_STATUS}, got {} {:?}",
                page.status, page.body
            );
            let names = page.reported_names();
            assert!(
                names.len() as i64 <= page_size,
                "case {case:?}: expected at most {page_size} items on page {pages}, got {}",
                names.len()
            );
            seen.extend(names);
            pages += 1;
            assert!(
                pages <= in_name_order.len() + 1,
                "case {case:?}: expected the listing to terminate, got {pages} pages"
            );
            match page.next_token() {
                Some(next) => token = Some(next),
                None => break,
            }
        }
        assert_eq!(
            seen, in_name_order,
            "case {case:?}: expected every stored source location once, in name order, got {seen:?}"
        );
    }

    // A listing that asks for no page size reports them all, and carries no
    // token: there is nothing left to report.
    let whole = emulator.list(&[]).await;
    assert_eq!(
        whole.reported_names(),
        in_name_order,
        "expected a listing with no MaxResults to report every stored source location"
    );
    assert_eq!(
        whole.next_token(),
        None,
        "expected the last page to carry no continuation token, got {:?}",
        whole.next_token()
    );

    // A `MaxResults` outside the modelled range is refused at each published
    // bound's far side, and accepted at the bound itself.
    for (max_results, accepted) in [
        (MIN_MAX_RESULTS - 1, false),
        (MIN_MAX_RESULTS, true),
        (MAX_MAX_RESULTS, true),
        (MAX_MAX_RESULTS + 1, false),
    ] {
        let reply = emulator
            .list(&[("maxResults", max_results.to_string())])
            .await;
        if accepted {
            assert_eq!(
                reply.status, OK_STATUS,
                "case MaxResults={max_results}: expected the bound itself to be served, got {} {:?}",
                reply.status, reply.body
            );
        } else {
            assert_eq!(
                reply.status, BAD_REQUEST_STATUS,
                "case MaxResults={max_results}: expected a value outside the range to be refused, \
                 got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code, BAD_REQUEST_CODE,
                "case MaxResults={max_results}: expected {BAD_REQUEST_CODE}, got {:?}",
                reply.error_code
            );
        }
    }

    // A token this service never issued resumes no page: it is refused as
    // unexpected data rather than served from a boundary the service invented.
    for token in ["not-a-token", "zz", "0", "ff00"] {
        let reply = emulator.list(&[("nextToken", token.to_string())]).await;
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {token:?}: expected a token this service did not issue to be refused, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code, BAD_REQUEST_CODE,
            "case {token:?}: expected {BAD_REQUEST_CODE}, got {:?}",
            reply.error_code
        );
    }
}

/// Every way a request can fail to describe a source location this service can
/// store: the member it is wrong in, and the body that is wrong in it.
///
/// The two `BaseUrl`s MediaTailor documents as carrying a protocol
/// (`HttpConfiguration$BaseUrl`, `DefaultSegmentDeliveryConfiguration$BaseUrl`:
/// "This string must include the protocol, such as https://") are held to that;
/// a segment delivery configuration's `Name` is "[a] unique identifier used to
/// distinguish between multiple segment delivery configurations in a source
/// location", so two of them cannot share one; and the caller-sized list is
/// bounded.
fn refused_bodies() -> Vec<(&'static str, Value)> {
    let configurations = |count: usize| -> Value {
        json!((0..count)
            .map(|index| json!({
                "Name": format!("delivery-{index}"),
                "BaseUrl": "https://cdn.example.com",
            }))
            .collect::<Vec<Value>>())
    };
    vec![
        (
            "a host base URL naming no protocol",
            json!({ "HttpConfiguration": { "BaseUrl": "example.com/source" } }),
        ),
        (
            "an empty host base URL",
            json!({ "HttpConfiguration": { "BaseUrl": "" } }),
        ),
        (
            "a default segment delivery base URL naming no protocol",
            json!({
                "HttpConfiguration": { "BaseUrl": "https://example.com" },
                "DefaultSegmentDeliveryConfiguration": { "BaseUrl": "cdn.example.com" },
            }),
        ),
        (
            "two segment delivery configurations sharing one Name",
            json!({
                "HttpConfiguration": { "BaseUrl": "https://example.com" },
                "SegmentDeliveryConfigurations": [
                    { "Name": "same", "BaseUrl": "https://cdn.example.com/one" },
                    { "Name": "same", "BaseUrl": "https://cdn.example.com/two" },
                ],
            }),
        ),
        (
            "one segment delivery configuration past the most a source location carries",
            json!({
                "HttpConfiguration": { "BaseUrl": "https://example.com" },
                "SegmentDeliveryConfigurations":
                    configurations(crate::state::MAX_SEGMENT_DELIVERY_CONFIGURATIONS + 1),
            }),
        ),
    ]
}

#[tokio::test]
async fn a_create_the_service_cannot_store_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();

    for (case, body) in refused_bodies() {
        let name = format!("refused-{}", case.len());
        let refused = emulator.create(&name, &body).await;
        assert_eq!(
            refused.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected the create to be refused, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, BAD_REQUEST_CODE,
            "case {case:?}: expected {BAD_REQUEST_CODE}, got {:?}",
            refused.error_code
        );
        assert!(
            !refused.message().is_empty(),
            "case {case:?}: expected the refusal to say what was wrong with the request"
        );

        // Nothing was stored: the name still holds no source location, and the
        // listing does not report it.
        let described = emulator.describe(&name).await;
        assert_eq!(
            described.status, NOT_FOUND_STATUS,
            "case {case:?}: expected the refused name to hold no source location, got {} {:?}",
            described.status, described.body
        );
        assert!(
            !emulator.list(&[]).await.reported_names().contains(&name),
            "case {case:?}: expected the refused source location not to be listed"
        );
    }

    // At the published bound the SAME list is stored, so the refusal above is
    // the bound and not the member.
    let at_bound = json!({
        "HttpConfiguration": { "BaseUrl": "https://example.com" },
        "SegmentDeliveryConfigurations": (0..crate::state::MAX_SEGMENT_DELIVERY_CONFIGURATIONS)
            .map(|index| json!({
                "Name": format!("delivery-{index}"),
                "BaseUrl": "https://cdn.example.com",
            }))
            .collect::<Vec<Value>>(),
    });
    let created = emulator.create("at-the-bound", &at_bound).await;
    assert_eq!(
        created.status, OK_STATUS,
        "expected a source location carrying the most segment delivery configurations to be \
         stored, got {} {:?}",
        created.status, created.body
    );
}

#[tokio::test]
async fn a_name_the_account_already_holds_is_refused_and_leaves_the_stored_record_alone() {
    let emulator = Emulator::new();

    for row in table() {
        let created = emulator.create(&row.name, &row.body).await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {:?}: expected the first create to store the source location, got {} {:?}",
            row.case, created.status, created.body
        );

        // A second create under the same name is refused, whatever it would
        // have stored.
        let collided = emulator
            .create(
                &row.name,
                &json!({ "HttpConfiguration": { "BaseUrl": "https://other.example.com" } }),
            )
            .await;
        assert_eq!(
            collided.status, BAD_REQUEST_STATUS,
            "case {:?}: expected a create under a name the account holds to be refused, got {} {:?}",
            row.case, collided.status, collided.body
        );
        assert_eq!(
            collided.error_code, BAD_REQUEST_CODE,
            "case {:?}: expected {BAD_REQUEST_CODE}, got {:?}",
            row.case, collided.error_code
        );

        // And the source location that was already stored is exactly as it was.
        let described = emulator.describe(&row.name).await;
        assert_eq!(
            described.body, created.body,
            "case {:?}: expected the refused create to leave the stored record alone, got {:?}",
            row.case, described.body
        );
    }
}

#[tokio::test]
async fn delete_removes_the_source_location_and_is_idempotent() {
    for row in table() {
        let emulator = Emulator::new();

        let created = emulator.create(&row.name, &row.body).await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {:?}: expected the source location under test to be created, got {} {:?}",
            row.case, created.status, created.body
        );
        let arn = created.string("/Arn");

        // Every delete of the name answers the same way: the first removes the
        // source location, and a repeat has nothing left to remove.
        for round in 0..3 {
            let deleted = emulator.delete(&row.name).await;
            assert_eq!(
                deleted.status, OK_STATUS,
                "case {:?}: expected delete {round} to answer {OK_STATUS}, got {} {:?}",
                row.case, deleted.status, deleted.body
            );
            assert!(
                deleted.body == Value::Null || deleted.body == json!({}),
                "case {:?}: expected delete {round} to answer an empty response, got {:?}",
                row.case,
                deleted.body
            );
        }

        // The source location is gone: the read of it is refused in this
        // service's own words for a source-location miss, and the listing no
        // longer reports it.
        let described = emulator.describe(&row.name).await;
        assert_eq!(
            described.status, NOT_FOUND_STATUS,
            "case {:?}: expected the deleted name to hold no source location, got {} {:?}",
            row.case, described.status, described.body
        );
        assert_eq!(
            described.error_code, NOT_FOUND_CODE,
            "case {:?}: expected {NOT_FOUND_CODE}, got {:?}",
            row.case, described.error_code
        );
        assert_eq!(
            described.message(),
            EXPECTED_NOT_FOUND_MESSAGE,
            "case {:?}: expected the miss stated in the source-location sentence, \
             got {:?}",
            row.case,
            described.message()
        );
        assert!(
            !emulator.list(&[]).await.reported_names().contains(&row.name),
            "case {:?}: expected the deleted source location not to be listed",
            row.case
        );

        // Its ARN addresses no resource, so the tags that were keyed to it went
        // with it rather than waiting for the next source location of the same
        // name.
        let tags = emulator.list_tags(&arn).await;
        assert_eq!(
            tags.status, NOT_FOUND_STATUS,
            "case {:?}: expected the deleted source location's ARN to address nothing, got {} {:?}",
            row.case, tags.status, tags.body
        );

        // The name is free, and the new source location carries none of the
        // deleted one's state.
        let recreated = emulator
            .create(
                &row.name,
                &json!({ "HttpConfiguration": { "BaseUrl": "https://fresh.example.com" } }),
            )
            .await;
        assert_eq!(
            recreated.status, OK_STATUS,
            "case {:?}: expected the deleted name to be free, got {} {:?}",
            row.case, recreated.status, recreated.body
        );
        assert_eq!(
            recreated.get("/tags"),
            &json!({}),
            "case {:?}: expected the new source location to carry no tag of the deleted one, \
             got {:?}",
            row.case,
            recreated.get("/tags")
        );
        assert_eq!(
            recreated.get("/SegmentDeliveryConfigurations"),
            &Value::Null,
            "case {:?}: expected the new source location to carry none of the deleted one's \
             segment delivery configurations, got {:?}",
            row.case,
            recreated.get("/SegmentDeliveryConfigurations")
        );
    }
}

#[tokio::test]
async fn a_name_the_account_holds_no_source_location_under_is_refused_by_the_read() {
    let emulator = Emulator::new();

    // Stored, so the reads below are about the name and not about an empty
    // store.
    let stored = table().remove(0);
    assert_eq!(
        emulator.create(&stored.name, &stored.body).await.status,
        OK_STATUS,
        "expected the source location the reads are compared against to be created"
    );

    for name in ["absent", "MINIMAL", "minimal-2", "a.b_c", &"c".repeat(64)] {
        assert_ne!(
            name, stored.name,
            "the rows must not name the stored source location"
        );
        let described = emulator.describe(name).await;
        assert_eq!(
            described.status, NOT_FOUND_STATUS,
            "case {name:?}: expected the read to be refused as not found, got {} {:?}",
            described.status, described.body
        );
        assert_eq!(
            described.message(),
            EXPECTED_NOT_FOUND_MESSAGE,
            "case {name:?}: expected the miss stated in the source-location sentence, \
             got {:?}",
            described.message()
        );
    }

    // And the source location that does exist is reported by the listing, so
    // the refusals above are about those names rather than about the store.
    assert_eq!(
        emulator.list(&[]).await.reported_names(),
        vec![stored.name.clone()],
        "expected the stored source location to survive every read of another name"
    );
}

/// The two kinds of source a source location contains, each named the way the
/// routes and the wire shapes name it: the path segment its routes address it
/// under, the member every response names the source by, and the word the
/// service's delete refusal calls one
/// (`smithy_query(query="operation",operation="CreateVodSource,CreateLiveSource")`).
const SOURCE_KINDS: &[(&str, &str, &str)] = &[
    ("vodSource", "VodSourceName", "Vod-source"),
    ("liveSource", "LiveSourceName", "Live-source"),
];

/// The HTTP package configurations a source is fetched through, as the table
/// spans them: one configuration, both streaming protocols, and a relative path.
/// `Type`'s values are the model's own ("Supported values are HLS and DASH",
/// `smithy_query(query="shape",shape="HttpPackageConfiguration")`).
fn package_configurations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one HLS package",
            json!([{ "Path": "/index.m3u8", "SourceGroup": "default", "Type": "HLS" }]),
        ),
        (
            "an HLS and a DASH package",
            json!([
                { "Path": "/hls/index.m3u8", "SourceGroup": "group-a", "Type": "HLS" },
                { "Path": "/dash/index.mpd", "SourceGroup": "group-b", "Type": "DASH" },
            ]),
        ),
        (
            "a path with no leading separator",
            json!([{ "Path": "relative/index.m3u8", "SourceGroup": "g", "Type": "DASH" }]),
        ),
    ]
}

/// The sentence a source route answers a pair of names the account holds no
/// source of that kind under with: the service's own fixed text around the
/// source location the request addressed and the shape name of the kind, with
/// the separator that kind's recorded sentence puts after `SourceLocation`
/// ([`SourceKind::source_location_separator`], read from the kind the shape name
/// names so the statements of this sentence cannot drift).
fn expected_source_not_found_message(shape: &str, source_location: &str) -> String {
    let separator = SourceKind::from_shape_name(shape)
        .unwrap_or_else(|| panic!("the suite names a source kind the service holds, got {shape:?}"))
        .source_location_separator();
    format!(
        "Your request can't be completed because the specified {shape} does not exist for \
         SourceLocation{separator} {source_location}. Create a {shape} with this name or correct \
         the name and resubmit your request."
    )
}

/// Every instant a MediaTailor response reports is an epoch-seconds member
/// (`__timestampUnix` with `@timestampFormat("epoch-seconds")`), so the value on
/// the wire is a whole number of seconds: a JSON number with no fractional part.
fn assert_whole_seconds(case: &str, call: &str, reply: &Reply, pointer: &str) {
    let reported = reply.get(pointer);
    let seconds = reported.as_f64();
    assert!(
        seconds.is_some_and(|seconds| seconds > 0.0 && seconds.fract() == 0.0),
        "case {case:?}: expected {call} to report {pointer} as a whole number of seconds, got \
         {reported:?}"
    );
}

#[tokio::test]
async fn an_accepted_source_location_update_is_what_every_later_read_reports() {
    // Each row replaces a different part of the stored configuration: the host
    // the content is fetched from, the authentication used to reach it, the
    // segment delivery servers, and the members an update that omits them
    // leaves the source location without.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a new host base URL",
            json!({ "HttpConfiguration": { "BaseUrl": "https://example.com" } }),
            json!({ "HttpConfiguration": { "BaseUrl": "https://example.org" } }),
        ),
        (
            "an access configuration added to a source location created without one",
            json!({ "HttpConfiguration": { "BaseUrl": "https://origin.example.com" } }),
            json!({
                "HttpConfiguration": { "BaseUrl": "https://origin.example.com/v2" },
                "AccessConfiguration": { "AccessType": "S3_SIGV4" },
            }),
        ),
        (
            "segment delivery configurations replaced by a different set",
            json!({
                "HttpConfiguration": { "BaseUrl": "https://origin.example.com" },
                "DefaultSegmentDeliveryConfiguration": { "BaseUrl": "https://cdn.example.com" },
                "SegmentDeliveryConfigurations": [
                    { "Name": "primary", "BaseUrl": "https://cdn.example.com/primary" },
                ],
            }),
            json!({
                "HttpConfiguration": { "BaseUrl": "https://origin.example.org" },
                "DefaultSegmentDeliveryConfiguration": { "BaseUrl": "https://cdn2.example.com" },
                "SegmentDeliveryConfigurations": [
                    { "Name": "one", "BaseUrl": "https://cdn2.example.com/one" },
                    { "Name": "two", "BaseUrl": "/relative" },
                ],
            }),
        ),
        (
            "an update that carries nothing but the required host configuration",
            json!({
                "HttpConfiguration": { "BaseUrl": "https://origin.example.com" },
                "AccessConfiguration": { "AccessType": "SECRETS_MANAGER_ACCESS_TOKEN" },
                "SegmentDeliveryConfigurations": [
                    { "Name": "primary", "BaseUrl": "https://cdn.example.com/primary" },
                ],
            }),
            json!({ "HttpConfiguration": { "BaseUrl": "https://origin.example.net" } }),
        ),
    ];

    for (case, create_body, update_body) in rows {
        let emulator = Emulator::new();
        let name = "updated-location";
        let created = emulator.create(name, &create_body).await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {case:?}: expected the source location under test to be created, got {} {:?}",
            created.status, created.body
        );

        let updated = emulator.update(name, &update_body).await;
        assert_eq!(
            updated.status, OK_STATUS,
            "case {case:?}: expected the update to be accepted, got {} {:?}",
            updated.status, updated.body
        );

        // What the update answered and what the following read reports are the
        // same stored record: every updatable member is the one the update
        // carried, and a member it omitted leaves the source location without
        // one.
        let described = emulator.describe(name).await;
        for member in ECHOED_MEMBERS {
            let submitted = update_body.pointer(member).cloned().unwrap_or(Value::Null);
            assert_eq!(
                updated.get(member),
                &submitted,
                "case {case:?}: expected the update to answer {member} as it was submitted, got \
                 {:?}",
                updated.get(member)
            );
            assert_eq!(
                described.get(member),
                &submitted,
                "case {case:?}: expected DescribeSourceLocation to report {member} as the update \
                 submitted it, got {:?}",
                described.get(member)
            );
        }

        // What the source location IS does not change: the same name, the same
        // ARN and the same creation instant. The last-modified instant does —
        // that is what the member says — so it is later than the creation one.
        assert_eq!(
            (described.string("/SourceLocationName"), described.string("/Arn")),
            (name.to_string(), expected_arn(name)),
            "case {case:?}: expected the update to leave the identity of the source location \
             alone, got {:?}",
            described.body
        );
        assert_eq!(
            described.get("/CreationTime"),
            created.get("/CreationTime"),
            "case {case:?}: expected the creation instant to survive the update, got {:?}",
            described.get("/CreationTime")
        );
        let created_at = created.get("/CreationTime").as_f64().unwrap_or_default();
        let modified_at = described.get("/LastModifiedTime").as_f64().unwrap_or_default();
        assert!(
            modified_at > created_at,
            "case {case:?}: expected the update to move LastModifiedTime past CreationTime, got \
             {modified_at} and {created_at}"
        );
        for (call, reply) in [
            ("CreateSourceLocation", &created),
            ("UpdateSourceLocation", &updated),
            ("DescribeSourceLocation", &described),
        ] {
            assert_whole_seconds(case, call, reply, "/CreationTime");
            assert_whole_seconds(case, call, reply, "/LastModifiedTime");
        }
    }
}

#[tokio::test]
async fn an_update_the_service_cannot_store_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let name = "refused-update";
    let stored = json!({ "HttpConfiguration": { "BaseUrl": "https://example.com" } });
    let created = emulator.create(name, &stored).await;
    assert_eq!(
        created.status, OK_STATUS,
        "expected the source location under test to be created, got {} {:?}",
        created.status, created.body
    );

    // The update is held to the same rule the create is, so every body the
    // create refuses the update refuses too — and the stored source location is
    // left exactly as it was.
    for (case, body) in refused_bodies() {
        let refused = emulator.update(name, &body).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (BAD_REQUEST_STATUS, BAD_REQUEST_CODE),
            "case {case:?}: expected the update to be refused, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            emulator.describe(name).await.body,
            created.body,
            "case {case:?}: expected the refused update to leave the stored record alone"
        );
    }

    // A name the account holds no source location under is not a bad request:
    // the update addresses a resource that is simply absent.
    let missing = emulator.update("absent", &stored).await;
    assert_eq!(
        (missing.status, missing.error_code.as_str(), missing.message()),
        (
            NOT_FOUND_STATUS,
            NOT_FOUND_CODE,
            EXPECTED_NOT_FOUND_MESSAGE.to_string()
        ),
        "expected an update of an absent source location to be refused as not found, got {} {:?}",
        missing.status,
        missing.body
    );
}

#[tokio::test]
async fn a_created_source_is_reported_by_the_read_until_it_is_deleted() {
    for (kind, name_member, _) in SOURCE_KINDS {
        for (case, configurations) in package_configurations() {
            let case = format!("{kind} with {case}");
            let emulator = Emulator::new();
            let location = "sources-location";
            assert_eq!(
                emulator
                    .create(
                        location,
                        &json!({ "HttpConfiguration": { "BaseUrl": "https://example.com" } })
                    )
                    .await
                    .status,
                OK_STATUS,
                "case {case:?}: expected the container of the source to be created"
            );

            let source_name = "source-under-test";
            let created = emulator
                .create_source(
                    kind,
                    location,
                    source_name,
                    &json!({
                        "HttpPackageConfigurations": configurations,
                        "tags": { "Env": "dev" },
                    }),
                )
                .await;
            assert_eq!(
                created.status, OK_STATUS,
                "case {case:?}: expected the source to be created, got {} {:?}",
                created.status, created.body
            );
            assert_eq!(
                (
                    created.string(&format!("/{name_member}")),
                    created.string("/SourceLocationName"),
                    created.string("/Arn"),
                    created.get("/HttpPackageConfigurations").clone(),
                    created.get("/tags").clone(),
                ),
                (
                    source_name.to_string(),
                    location.to_string(),
                    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:{kind}/{location}/{source_name}"),
                    configurations.clone(),
                    json!({ "Env": "dev" }),
                ),
                "case {case:?}: expected the create to answer the stored source, got {:?}",
                created.body
            );
            assert_whole_seconds(&case, "the create", &created, "/CreationTime");
            assert_whole_seconds(&case, "the create", &created, "/LastModifiedTime");

            // The read reports the same stored record the create minted.
            let described = emulator.describe_source(kind, location, source_name).await;
            assert_eq!(
                described.status, OK_STATUS,
                "case {case:?}: expected the read to report the source, got {} {:?}",
                described.status, described.body
            );
            for member in ["/HttpPackageConfigurations", "/Arn", "/CreationTime", "/tags"] {
                assert_eq!(
                    described.get(member),
                    created.get(member),
                    "case {case:?}: expected the read to report {member} as the create stored it, \
                     got {:?}",
                    described.get(member)
                );
            }

            // The update REPLACES the packages the source is fetched through,
            // and the following read reports the submitted set.
            let replacement =
                json!([{ "Path": "/replaced.m3u8", "SourceGroup": "replaced", "Type": "HLS" }]);
            let updated = emulator
                .update_source(
                    kind,
                    location,
                    source_name,
                    &json!({ "HttpPackageConfigurations": replacement }),
                )
                .await;
            assert_eq!(
                (updated.status, updated.get("/HttpPackageConfigurations").clone()),
                (OK_STATUS, replacement.clone()),
                "case {case:?}: expected the update to answer the stored source, got {} {:?}",
                updated.status,
                updated.body
            );
            assert_eq!(
                emulator
                    .describe_source(kind, location, source_name)
                    .await
                    .get("/HttpPackageConfigurations"),
                &replacement,
                "case {case:?}: expected the read to report the updated packages"
            );

            // And the delete removes it: the read of it is then refused in the
            // service's own words, and its ARN addresses nothing.
            let arn = created.string("/Arn");
            assert_eq!(
                emulator.delete_source(kind, location, source_name).await.status,
                OK_STATUS,
                "case {case:?}: expected the source to be deletable"
            );
            let missing = emulator.describe_source(kind, location, source_name).await;
            assert_eq!(
                (missing.status, missing.error_code.as_str(), missing.message()),
                (
                    NOT_FOUND_STATUS,
                    NOT_FOUND_CODE,
                    expected_source_not_found_message(
                        name_member.trim_end_matches("Name"),
                        location
                    )
                ),
                "case {case:?}: expected the deleted source to be reported as not found, got {} \
                 {:?}",
                missing.status,
                missing.body
            );
            assert_eq!(
                emulator.list_tags(&arn).await.status,
                NOT_FOUND_STATUS,
                "case {case:?}: expected the deleted source's ARN to address nothing"
            );
        }
    }
}

#[tokio::test]
async fn a_source_location_that_still_contains_a_source_is_held_back_from_deletion() {
    for (kind, _, referring) in SOURCE_KINDS {
        let emulator = Emulator::new();
        let location = "held-back-location";
        assert_eq!(
            emulator
                .create(
                    location,
                    &json!({ "HttpConfiguration": { "BaseUrl": "https://example.com" } })
                )
                .await
                .status,
            OK_STATUS,
            "case {kind:?}: expected the container of the source to be created"
        );
        let source_name = "child-source";
        assert_eq!(
            emulator
                .create_source(
                    kind,
                    location,
                    source_name,
                    &json!({
                        "HttpPackageConfigurations": [
                            { "Path": "/index.m3u8", "SourceGroup": "default", "Type": "HLS" },
                        ],
                    }),
                )
                .await
                .status,
            OK_STATUS,
            "case {kind:?}: expected the source the delete is held back by to be created"
        );

        // The delete is refused while the source location still contains the
        // source: the service states which kind of source refers to it and what
        // to delete first.
        let refused = emulator.delete(location).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str(), refused.message()),
            (
                BAD_REQUEST_STATUS,
                BAD_REQUEST_CODE,
                format!(
                    "SourceLocation: {location} delete failed. There is at least one {referring} \
                     referring this SourceLocation. Please delete any such {referring}s and try \
                     again."
                )
            ),
            "case {kind:?}: expected the delete to be held back, got {} {:?}",
            refused.status,
            refused.body
        );

        // Nothing was removed: both the source location and the source it
        // contains are still there.
        assert_eq!(
            emulator.describe(location).await.status,
            OK_STATUS,
            "case {kind:?}: expected the refused delete to leave the source location stored"
        );
        assert_eq!(
            emulator
                .describe_source(kind, location, source_name)
                .await
                .status,
            OK_STATUS,
            "case {kind:?}: expected the refused delete to leave the source stored"
        );

        // Once the source is gone, nothing holds the source location back.
        assert_eq!(
            emulator.delete_source(kind, location, source_name).await.status,
            OK_STATUS,
            "case {kind:?}: expected the source to be deletable"
        );
        assert_eq!(
            emulator.delete(location).await.status,
            OK_STATUS,
            "case {kind:?}: expected the released source location to be deletable"
        );
        assert_eq!(
            emulator.describe(location).await.status,
            NOT_FOUND_STATUS,
            "case {kind:?}: expected the deleted source location to be gone"
        );
    }

    // A source location that contains sources of BOTH kinds is held back by
    // either one, so it is deletable only once every source under it is gone.
    let emulator = Emulator::new();
    let location = "two-kinds";
    assert_eq!(
        emulator
            .create(
                location,
                &json!({ "HttpConfiguration": { "BaseUrl": "https://example.com" } })
            )
            .await
            .status,
        OK_STATUS,
        "expected the container of the sources to be created"
    );
    for (kind, _, _) in SOURCE_KINDS {
        assert_eq!(
            emulator
                .create_source(
                    kind,
                    location,
                    "child",
                    &json!({
                        "HttpPackageConfigurations": [
                            { "Path": "/index.m3u8", "SourceGroup": "default", "Type": "HLS" },
                        ],
                    }),
                )
                .await
                .status,
            OK_STATUS,
            "expected the {kind} to be created"
        );
    }
    for (kind, _, _) in SOURCE_KINDS {
        assert_eq!(
            emulator.delete(location).await.status,
            BAD_REQUEST_STATUS,
            "expected the source location to be held back while a source is left under it"
        );
        assert_eq!(
            emulator.delete_source(kind, location, "child").await.status,
            OK_STATUS,
            "expected the {kind} to be deletable"
        );
    }
    assert_eq!(
        emulator.delete(location).await.status,
        OK_STATUS,
        "expected the source location with nothing left under it to be deletable"
    );
}

#[tokio::test]
async fn a_source_addressed_through_a_source_location_the_account_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let configurations = json!({
        "HttpPackageConfigurations": [
            { "Path": "/index.m3u8", "SourceGroup": "default", "Type": "HLS" },
        ],
    });

    // A source is addressed THROUGH its container, so a container the account
    // does not hold addresses nothing to create a source in, and nothing is
    // stored under it.
    for (kind, _, _) in SOURCE_KINDS {
        let refused = emulator
            .create_source(kind, "no-such-location", "orphan", &configurations)
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str(), refused.message()),
            (
                NOT_FOUND_STATUS,
                NOT_FOUND_CODE,
                EXPECTED_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {kind:?}: expected the create to be refused as not found, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            emulator
                .describe_source(kind, "no-such-location", "orphan")
                .await
                .status,
            NOT_FOUND_STATUS,
            "case {kind:?}: expected the refused create to store nothing"
        );
    }
}
