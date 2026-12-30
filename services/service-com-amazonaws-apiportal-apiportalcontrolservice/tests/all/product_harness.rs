// SPDX-License-Identifier: CC0-1.0

//! The harness the product suites share: one emulator over one shared engine, driven
//! over HTTP through the same router the emulator serves with.
//!
//! Every assertion in those suites reads the response the service computed from its
//! store; a suite reaches into the state struct only for a resource NO operation of this
//! emulator can mint yet (a Managed API: `CreateManagedApi` and `AssociateManagedApis` are
//! still scaffolds) or for a state no call can leave a resource in (an API page whose
//! content generation ended `FAILED`), and even then it asserts only on what the service
//! answered, so an echoed or canned answer fails.
#![allow(dead_code)]

use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_apiportal_apiportalcontrolservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every suite signs for, so the ARNs the service mints must carry it.
pub const REGION: &str = "us-west-2";

/// The account segment every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
pub const ACCOUNT_ID: &str = "000000000000";

/// `ProductId`'s modelled `@length`, from
/// `smithy_query(query="shape", shape="ProductId")`.
pub const PRODUCT_ID_MIN: usize = 10;
pub const PRODUCT_ID_MAX: usize = 30;

/// `ProductName`'s modelled `@length`, from
/// `smithy_query(query="operation", operation="CreateProduct")`.
pub const DISPLAY_NAME_MIN: usize = 1;
pub const DISPLAY_NAME_MAX: usize = 255;

/// `ProductDescription`'s modelled `@length`, from the same operation.
pub const DESCRIPTION_MAX: usize = 1024;

/// `MaxResults`' modelled `@range`, the same bound every listing of this service carries,
/// from `smithy_query(query="operation", operation="ListProducts")` and
/// `smithy_query(query="operation", operation="ListDiscoveryStatuses")`.
pub const MAX_RESULTS_MIN: i64 = 1;
pub const MAX_RESULTS_MAX: i64 = 100;

/// `DisplayContent`'s modelled `@length` bounds, from
/// `smithy_query(query="shape", shape="DisplayContent")`.
pub const PAGE_TITLE_MIN: usize = 1;
pub const PAGE_TITLE_MAX: usize = 255;
pub const PAGE_BODY_MIN: usize = 1;

/// The most pages one product holds, from `ProductPageArnList`'s `@length`
/// (`smithy_query(query="shape", shape="ProductPageArnList")`).
pub const MAX_PAGES_PER_PRODUCT: usize = 40;

/// One emulator: a router with only this service mounted, over one shared engine.
pub struct Emulator {
    router: MultiServiceRouter,
    /// The engine the mounted service was built from — the ONE store every handler
    /// reads, so a suite can seed a resource no operation mints yet and then observe it
    /// through the service's own answers.
    pub engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    pub fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here; routing, handlers and state are.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Dispatch a request and hand back the status and the parsed JSON body
    /// (`Value::Null` when the answer carries none, as a 204 does).
    pub async fn call(&self, method: &str, uri: &str, body: &Value) -> Answer {
        let payload = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "apiportal.us-west-2.amazonaws.com")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/apiportal/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed test request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            body,
            error_type,
        }
    }

    /// Dispatch a request and hand back the status and the RAW body, for an address this
    /// emulator serves something other than a modelled API envelope at — a page a caller
    /// FOLLOWS rather than calls.
    pub async fn call_raw(&self, method: &str, uri: &str) -> RawAnswer {
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "apiportal.us-west-2.amazonaws.com")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/apiportal/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(bytes::Bytes::new())
            .expect("a well-formed test request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&response.into_body()).into_owned();
        RawAnswer {
            status,
            content_type,
            body,
        }
    }

    pub async fn create_product(&self, request: &Value) -> Answer {
        self.call("POST", "/products", request).await
    }

    pub async fn get_product(&self, product_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/products/{}", encode(product_id)),
            &Value::Null,
        )
        .await
    }

    pub async fn update_product(&self, product_id: &str, request: &Value) -> Answer {
        self.call("PATCH", &format!("/products/{}", encode(product_id)), request)
            .await
    }

    pub async fn delete_product(&self, product_id: &str) -> Answer {
        self.call(
            "DELETE",
            &format!("/products/{}", encode(product_id)),
            &Value::Null,
        )
        .await
    }

    /// `ListProducts` with the query string `query` (already assembled, without `?`).
    pub async fn list_products(&self, query: &str) -> Answer {
        let uri = if query.is_empty() {
            "/products".to_string()
        } else {
            format!("/products?{query}")
        };
        self.call("GET", &uri, &Value::Null).await
    }

    /// `CreatePortal` with the request body `request`.
    pub async fn create_portal(&self, request: &Value) -> Answer {
        self.call("POST", "/portals", request).await
    }

    /// `GetPortal`.
    pub async fn get_portal(&self, portal_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/portals/{}", encode(portal_id)),
            &Value::Null,
        )
        .await
    }

    /// `UpdatePortal`: `PATCH /portals/{portalId}`.
    pub async fn update_portal(&self, portal_id: &str, request: &Value) -> Answer {
        self.call("PATCH", &format!("/portals/{}", encode(portal_id)), request)
            .await
    }

    /// `CreatePortalPreview`: `POST /portals/{portalId}/preview`.
    pub async fn create_portal_preview(&self, portal_id: &str) -> Answer {
        self.call(
            "POST",
            &format!("/portals/{}/preview", encode(portal_id)),
            &Value::Null,
        )
        .await
    }

    /// `DeletePortal`.
    pub async fn delete_portal(&self, portal_id: &str) -> Answer {
        self.call(
            "DELETE",
            &format!("/portals/{}", encode(portal_id)),
            &Value::Null,
        )
        .await
    }

    /// `ListPortals` with the query string `query` (already assembled, without `?`).
    pub async fn list_portals(&self, query: &str) -> Answer {
        let uri = if query.is_empty() {
            "/portals".to_string()
        } else {
            format!("/portals?{query}")
        };
        self.call("GET", &uri, &Value::Null).await
    }

    /// `ListTagsForResource` for `resource_arn`, which the model binds as one
    /// `@httpLabel` path segment, so the ARN's colons and slashes are percent-encoded
    /// the way an AWS SDK encodes them.
    pub async fn list_tags_for_resource(&self, resource_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/tags/{}", encode(resource_arn)),
            &Value::Null,
        )
        .await
    }

    /// `ListProductApiPages` for `product_id` with the query string `query` (already
    /// assembled, without `?`).
    pub async fn list_product_api_pages(&self, product_id: &str, query: &str) -> Answer {
        let path = format!("/products/{}/apipages", encode(product_id));
        let uri = if query.is_empty() {
            path
        } else {
            format!("{path}?{query}")
        };
        self.call("GET", &uri, &Value::Null).await
    }

    /// `CreateProductApiPage`: `POST /products/{productId}/apipages`.
    pub async fn create_product_api_page(&self, product_id: &str, request: &Value) -> Answer {
        self.call(
            "POST",
            &format!("/products/{}/apipages", encode(product_id)),
            request,
        )
        .await
    }

    /// `GetProductApiPage`: `GET /products/{productId}/apipages/{productApiPageId}` with
    /// the query string `query` (already assembled, without `?`).
    pub async fn get_product_api_page(
        &self,
        product_id: &str,
        product_api_page_id: &str,
        query: &str,
    ) -> Answer {
        let path = format!(
            "/products/{}/apipages/{}",
            encode(product_id),
            encode(product_api_page_id)
        );
        let uri = if query.is_empty() {
            path
        } else {
            format!("{path}?{query}")
        };
        self.call("GET", &uri, &Value::Null).await
    }

    /// `UpdateProductApiPage`: `PATCH /products/{productId}/apipages/{productApiPageId}`.
    pub async fn update_product_api_page(
        &self,
        product_id: &str,
        product_api_page_id: &str,
        request: &Value,
    ) -> Answer {
        self.call(
            "PATCH",
            &format!(
                "/products/{}/apipages/{}",
                encode(product_id),
                encode(product_api_page_id)
            ),
            request,
        )
        .await
    }

    /// `DeleteProductApiPage`: `DELETE /products/{productId}/apipages/{productApiPageId}`.
    pub async fn delete_product_api_page(
        &self,
        product_id: &str,
        product_api_page_id: &str,
    ) -> Answer {
        self.call(
            "DELETE",
            &format!(
                "/products/{}/apipages/{}",
                encode(product_id),
                encode(product_api_page_id)
            ),
            &Value::Null,
        )
        .await
    }

    pub async fn create_product_page(&self, product_id: &str, request: &Value) -> Answer {
        self.call(
            "POST",
            &format!("/products/{}/productpages", encode(product_id)),
            request,
        )
        .await
    }

    /// `UpdateProductPage`: `PATCH /products/{productId}/productpages/{productPageId}`.
    pub async fn update_product_page(
        &self,
        product_id: &str,
        product_page_id: &str,
        request: &Value,
    ) -> Answer {
        self.call(
            "PATCH",
            &format!(
                "/products/{}/productpages/{}",
                encode(product_id),
                encode(product_page_id)
            ),
            request,
        )
        .await
    }

    pub async fn get_product_page(&self, product_id: &str, product_page_id: &str) -> Answer {
        self.call(
            "GET",
            &format!(
                "/products/{}/productpages/{}",
                encode(product_id),
                encode(product_page_id)
            ),
            &Value::Null,
        )
        .await
    }

    pub async fn delete_product_page(&self, product_id: &str, product_page_id: &str) -> Answer {
        self.call(
            "DELETE",
            &format!(
                "/products/{}/productpages/{}",
                encode(product_id),
                encode(product_page_id)
            ),
            &Value::Null,
        )
        .await
    }

    /// `TagResource`: the resource's ARN is one path segment, so every character the
    /// ARN carries is percent-encoded the way an SDK encodes an `@httpLabel` member.
    pub async fn tag_resource(&self, resource_arn: &str, tags: &Value) -> Answer {
        self.call(
            "POST",
            &format!("/tags/{}", encode(resource_arn)),
            &serde_json::json!({ "tags": tags }),
        )
        .await
    }

    /// `UntagResource`: `DELETE /tags/{resourceArn}?tagKeys=…`. `tagKeys` is an
    /// `@httpQuery` list (`smithy_query(query="operation", operation="UntagResource")`),
    /// so each key travels as its own repeated `tagKeys=` parameter.
    pub async fn untag_resource(&self, resource_arn: &str, tag_keys: &[&str]) -> Answer {
        let query = tag_keys
            .iter()
            .map(|key| format!("tagKeys={}", encode(key)))
            .collect::<Vec<String>>()
            .join("&");
        self.call(
            "DELETE",
            &format!("/tags/{}?{query}", encode(resource_arn)),
            &Value::Null,
        )
        .await
    }

    /// `PutProductSharingPolicy` with the request body `request`.
    pub async fn put_product_sharing_policy(&self, product_id: &str, request: &Value) -> Answer {
        self.call(
            "PUT",
            &format!("/products/{}/sharingpolicy", encode(product_id)),
            request,
        )
        .await
    }

    /// `PutProductSharingPolicy` carrying only `policyDocument`.
    pub async fn put_sharing_policy_document(
        &self,
        product_id: &str,
        policy_document: &str,
    ) -> Answer {
        self.put_product_sharing_policy(
            product_id,
            &serde_json::json!({ "policyDocument": policy_document }),
        )
        .await
    }

    /// `GetProductSharingPolicy`.
    pub async fn get_product_sharing_policy(&self, product_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/products/{}/sharingpolicy", encode(product_id)),
            &Value::Null,
        )
        .await
    }

    /// `DeleteProductSharingPolicy`.
    pub async fn delete_product_sharing_policy(&self, product_id: &str) -> Answer {
        self.call(
            "DELETE",
            &format!("/products/{}/sharingpolicy", encode(product_id)),
            &Value::Null,
        )
        .await
    }

    /// Create a product with `display_name` and answer its `productId`, for a test
    /// whose subject is what happens AFTER the create.
    pub async fn product_with_name(&self, display_name: &str) -> String {
        let created = self
            .create_product(&serde_json::json!({ "displayName": display_name }))
            .await;
        assert_eq!(
            created.status, 201,
            "CreateProduct({display_name:?}) must answer 201, got {} with {:?}",
            created.status, created.body
        );
        created.string("productId").to_string()
    }

    /// Create one page of `product_id` and answer its `(productPageId, productPageArn)`.
    pub async fn page_with_title(&self, product_id: &str, title: &str) -> (String, String) {
        let created = self
            .create_product_page(
                product_id,
                &serde_json::json!({
                    "displayContent": {"title": title, "body": "# page"},
                }),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "CreateProductPage({title:?}) must answer 201, got {} with {:?}",
            created.status, created.body
        );
        (
            created.string("productPageId").to_string(),
            created.string("productPageArn").to_string(),
        )
    }
}

impl Default for Emulator {
    fn default() -> Self {
        Self::new()
    }
}

/// What the emulator answered at an address it serves a document at: the HTTP status, the
/// media type it announced and the document itself.
pub struct RawAnswer {
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

/// What the emulator answered: the HTTP status, the JSON body and the wire error code the
/// answer names in `x-amzn-errortype` — the header `restJson1` resolves an error shape from,
/// which is where a refusal stated AHEAD of the service's own envelope carries its code.
pub struct Answer {
    pub status: u16,
    pub body: Value,
    pub error_type: String,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    pub fn error_code(&self) -> &str {
        // restJson1 renders `__type` as a shape id; a client reads the part after `#`.
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The error `message`, or the empty string when there is none.
    pub fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// A string member of the body, or the empty string when absent.
    pub fn string(&self, member: &str) -> &str {
        self.body[member].as_str().unwrap_or_default()
    }

    /// `updatedAt` as the epoch seconds restJson1 renders a timestamp as.
    pub fn updated_at(&self) -> f64 {
        self.body["updatedAt"].as_f64().unwrap_or_default()
    }

    /// The `items` of a `ListProducts` answer.
    pub fn items(&self) -> Vec<&Value> {
        self.body["items"]
            .as_array()
            .map(|items| items.iter().collect())
            .unwrap_or_default()
    }

    /// The `productId`s of a `ListProducts` answer, in the order it reported them.
    pub fn item_ids(&self) -> Vec<String> {
        self.item_strings("productId")
    }

    /// The values of the string member `member` across a listing's `items`, in the order
    /// it reported them.
    pub fn item_strings(&self, member: &str) -> Vec<String> {
        self.items()
            .iter()
            .map(|item| item[member].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The `nextToken` of a `ListProducts` answer, or `None` when it carries none.
    pub fn next_token(&self) -> Option<String> {
        self.body["nextToken"].as_str().map(str::to_string)
    }

    /// The `displayOrder` member of a product answer.
    pub fn display_order(&self) -> &Value {
        &self.body["displayOrder"]
    }
}

/// `ListDiscoveryStatuses` with the query string `query` (already assembled, without
/// `?`), shared by every suite that lists the account's discovery statuses.
pub async fn list_statuses(emulator: &Emulator, query: &str) -> Answer {
    let uri = if query.is_empty() {
        "/discovery/statuses".to_string()
    } else {
        format!("/discovery/statuses?{query}")
    };
    emulator.call("GET", &uri, &Value::Null).await
}

/// `PutDiscoveryConfiguration` naming `sources`, omitting the member entirely when there
/// are none — which is what removes every source from the configuration.
pub async fn put_sources(emulator: &Emulator, sources: &[&str]) -> Answer {
    let request = if sources.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::json!({ "discoverySources": sources })
    };
    emulator
        .call("PUT", "/discovery-configuration", &request)
        .await
}

/// A colour set every portal fixture carries, since `CustomColors` makes all six members
/// `@required` (`smithy_query(query="shape", shape="CustomColors")`). Stated once here, so
/// every suite that creates a portal sends the one shape the model admits.
pub fn portal_custom_colors() -> Value {
    serde_json::json!({
        "backgroundColor": "#ffffff",
        "navigationColor": "#f2f3f3",
        "headerColor": "#232f3e",
        "textColor": "#16191f",
        "accentColor": "#0073bb",
        "errorValidationColor": "#d13212",
    })
}

/// `portalContent` with `display_name` and `description` — the two members a caller
/// chooses (`smithy_query(query="shape", shape="PortalContent")`) — over that colour set.
/// An absent `description` leaves the member out of the request entirely.
pub fn portal_content(display_name: &str, description: Option<&str>) -> Value {
    let mut content = serde_json::json!({
        "displayName": display_name,
        "theme": {"customColors": portal_custom_colors()},
    });
    if let Some(description) = description {
        content["description"] = serde_json::json!(description);
    }
    content
}

/// `authorization` for a portal readers do not sign in to, with fine-grained access
/// control off (`smithy_query(query="shape", shape="Authorization")`).
pub fn portal_public_authorization() -> Value {
    serde_json::json!({
        "authorizationConfig": {"none": {}},
        "fineGrainedAccessControl": "DISABLED",
    })
}

/// A `CreatePortal` request for a portal readers do not sign in to, served on
/// `endpoint_configuration` — the union alternative the request brings
/// (`smithy_query(query="shape", shape="EndpointConfigurationRequest")`).
pub fn portal_create_request(
    display_name: &str,
    description: Option<&str>,
    endpoint_configuration: Value,
) -> Value {
    serde_json::json!({
        "portalContent": portal_content(display_name, description),
        "endpointConfiguration": endpoint_configuration,
        "authorization": portal_public_authorization(),
    })
}

/// The `none` alternative of `EndpointConfigurationRequest`: "serve the portal only on its
/// default domain".
pub fn no_custom_domain() -> Value {
    serde_json::json!({"none": {}})
}

/// Percent-encode a value for one URI path segment, the way an AWS SDK encodes an
/// `@httpLabel` member.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Whether `product_id` satisfies `ProductId`: `^[a-z0-9]+$`, 10..30 characters
/// (`smithy_query(query="shape", shape="ProductId")`).
pub fn is_well_formed_product_id(product_id: &str) -> bool {
    (PRODUCT_ID_MIN..=PRODUCT_ID_MAX).contains(&product_id.len())
        && product_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// Whether `arn` satisfies `ProductArn`:
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape", shape="ProductArn")`).
pub fn is_well_formed_product_arn(arn: &str) -> bool {
    let segments: Vec<&str> = arn.splitn(6, ':').collect();
    let [prefix, partition, service, region, account, resource] = segments.as_slice() else {
        return false;
    };
    let partition_is_well_formed = partition.strip_prefix("aws").is_some_and(|suffix| {
        suffix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
    });
    let region_is_well_formed = !region.is_empty()
        && region
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    let account_is_well_formed =
        account.len() == 12 && account.bytes().all(|byte| byte.is_ascii_digit());
    let resource_is_well_formed = resource
        .strip_prefix("products/")
        .is_some_and(is_well_formed_product_id);

    *prefix == "arn"
        && partition_is_well_formed
        && *service == "apiportal"
        && region_is_well_formed
        && account_is_well_formed
        && resource_is_well_formed
}

/// Whether `arn` satisfies `ProductPageArn`:
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}/productpages/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape", shape="ProductPageArn")`).
pub fn is_well_formed_product_page_arn(arn: &str) -> bool {
    let Some((product_arn, page_id)) = arn.rsplit_once("/productpages/") else {
        return false;
    };
    is_well_formed_product_arn(product_arn) && is_well_formed_product_id(page_id)
}

/// A string of exactly `length` characters, for a case that sits on a published bound.
pub fn string_of_length(length: usize) -> String {
    "a".repeat(length)
}
