// SPDX-License-Identifier: CC0-1.0

//! Two rules of this API over the resources whose tags the OWNING service holds, driven
//! through the real wire path — the multi-service router over ONE shared engine, exactly
//! the arrangement `core/router` builds, so every call is the one an SDK client makes.
//!
//! 1. A tag written here is written to the owning service's OWN tag set, so that service's
//!    own tag reader reports it and `GetResources` discovers the resource by it; removing it
//!    here takes it out of that set again.
//! 2. `GetResources` "returns all the tagged or PREVIOUSLY tagged resources": a resource
//!    that has carried a tag stays in the answers after its last key is removed, reported
//!    with an empty `Tags` list, while one that never carried a tag is absent — and a
//!    resource its owner no longer holds is absent again, tag history or not.
//!
//! The table spans the class the rules generalise over: the owning service that holds the
//! tag set (Amazon SQS, AWS Elemental MediaConvert, API Gateway V2 — three different tag
//! stores), and with it the ARN form each resource is addressed by (a flat
//! `service:region:account:name`, a `type/name` resource id, and an account-less path), and
//! whether the resource was created bare or created carrying a tag of its own. The ARN whose
//! tag home is this API's own store is the control row: the rules hold for it too, and it is
//! the one row no owning service answers for.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use service_com_amazonaws_apigatewayv2_apigatewayv2 as owner_apigatewayv2;
use service_com_amazonaws_mediaconvert_mediaconvert as owner_mediaconvert;
use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService;
use service_com_amazonaws_sqs_amazonsqs as owner_sqs;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and therefore the one the tagging endpoint
/// serves and the one the owning services write into the ARNs they report. Deliberately not
/// the emulator's default, so nothing passes on a hard-coded Region.
const REGION: &str = "eu-central-1";

/// The SigV4 signing names the services claim, which is what routes each request.
const TAGGING: &str = "tagging";
const SQS: &str = "sqs";
const MEDIACONVERT: &str = "mediaconvert";
const APIGATEWAY: &str = "apigateway";

/// The tag key every case writes through this API, and the value it carries.
const WRITTEN_KEY: &str = "Owner";
const WRITTEN_VALUE: &str = "billing-team";

/// The tag key a resource created WITH tags carries from its create, which the write and the
/// removal above must leave exactly as it was.
const CREATE_KEY: &str = "Origin";
const CREATE_VALUE: &str = "create-time";

/// A router carrying this API and the three owning services, over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These tests exercise handler behaviour, not SigV4: the `Authorization` header is
    // present because it is what routes a request to a signing name.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(owner_sqs::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(owner_mediaconvert::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(owner_apigatewayv2::EmulatedService::new(engine));
    router
}

/// The `Authorization` header naming `signing_name` in [`REGION`].
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// Parse a response body, or `Null` for an empty one.
fn parse(label: &str, body: &[u8]) -> Value {
    if body.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(body).unwrap_or_else(|error| {
        panic!(
            "{label} answered a body that is not JSON ({error}): {}",
            String::from_utf8_lossy(body)
        )
    })
}

/// One awsJson operation, addressed by `X-Amz-Target` as a client addresses it.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .header("authorization", authorization(signing_name))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), parse(target, response.body()))
}

/// One restJson operation of an owning service: its modelled method and URI.
async fn rest_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name))
        .body(match &body {
            Some(body) => bytes::Bytes::from(body.to_string()),
            None => bytes::Bytes::new(),
        })
        .expect("build the request");
    let response = router.dispatch(request).await;
    let label = format!("{method} {uri}");
    (response.status().as_u16(), parse(&label, response.body()))
}

/// One tagging-API operation.
async fn tagging(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    json_call(
        router,
        TAGGING,
        &format!("ResourceGroupsTaggingAPI_20170126.{operation}"),
        body,
    )
    .await
}

/// `value` as a request carries it into ONE path segment, the way an SDK client encodes a
/// non-greedy `@httpLabel`: everything outside the RFC 3986 unreserved set percent-encoded,
/// so the `:` and `/` inside an ARN arrive as one segment.
fn addressed(value: &str) -> String {
    /// The characters a value carries into a URI unencoded: the RFC 3986 unreserved set.
    const UNRESERVED: percent_encoding::AsciiSet = percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(value, &UNRESERVED).to_string()
}

/// The ARNs of a `GetResources` page, sorted, so a page is compared as a SET.
fn page_arns(body: &Value) -> Vec<String> {
    let mut arns: Vec<String> = body["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| panic!("a GetResources body with no ResourceTagMappingList: {body}"))
        .iter()
        .map(|mapping| {
            mapping["ResourceARN"]
                .as_str()
                .unwrap_or_else(|| panic!("a mapping with no ResourceARN: {mapping}"))
                .to_string()
        })
        .collect();
    arns.sort();
    arns
}

/// The tag map a `GetResources` page reports for one ARN, or `None` when the page does not
/// carry that ARN at all.
fn page_tags(body: &Value, arn: &str) -> Option<BTreeMap<String, String>> {
    let mapping = body["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| panic!("a GetResources body with no ResourceTagMappingList: {body}"))
        .iter()
        .find(|mapping| mapping["ResourceARN"] == json!(arn))?;
    Some(
        mapping["Tags"]
            .as_array()
            .unwrap_or_else(|| panic!("a mapping with no Tags: {mapping}"))
            .iter()
            .map(|tag| {
                (
                    tag["Key"].as_str().expect("Tag.Key").to_string(),
                    tag["Value"].as_str().expect("Tag.Value").to_string(),
                )
            })
            .collect(),
    )
}

/// A `GetResources` page, asserting the call succeeded.
async fn get_resources(router: &MultiServiceRouter, case: &str, request: Value) -> Value {
    let (status, body) = tagging(router, "GetResources", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetResources({request}), got {status} {body}"
    );
    body
}

/// A JSON object read as an ordered tag map, so a comparison does not depend on the order a
/// JSON object happens to carry.
fn tag_map(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Which service holds the tag set of a resource — the axis both rules generalise over.
#[derive(Clone, Copy, Debug)]
enum Home {
    /// Amazon SQS: a queue's own cost-allocation tags, read by `ListQueueTags`.
    Sqs,
    /// AWS Elemental MediaConvert: a queue's own tags, read by `ListTagsForResource`.
    MediaConvert,
    /// API Gateway V2: an api's own tags, read by `GetTags`.
    ApiGatewayV2,
    /// No owning service this crate links against: the tags live in THIS API's own store,
    /// which has no native reader to compare against.
    TaggingApi,
}

/// One resource of the table: its ARN, and whatever its owning service's own tag reader is
/// addressed by.
#[derive(Debug)]
struct Resource {
    /// The case name, named by every assertion.
    case: &'static str,
    /// Which service holds this resource's tag set.
    home: Home,
    /// The ARN this API addresses the resource by, minted by the OWNING service's own ARN
    /// helper so the expectation is never a second hand-written format.
    arn: String,
    /// What the owning service's own tag reader is addressed by: a queue URL for Amazon SQS,
    /// the ARN for the other two, and nothing for the control row.
    handle: String,
}

/// Create one resource of `home`, named for `case`, carrying `tags` from its own create.
async fn create(
    router: &MultiServiceRouter,
    case: &'static str,
    home: Home,
    name: &str,
    tags: Option<Value>,
) -> Resource {
    match home {
        Home::Sqs => {
            let mut body = json!({ "QueueName": name });
            if let Some(tags) = tags {
                body["tags"] = tags;
            }
            let (status, created) =
                json_call(router, SQS, "AmazonSQS.CreateQueue", body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from CreateQueue, got {status} {created}"
            );
            let url = created["QueueUrl"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: CreateQueue answered no QueueUrl: {created}"))
                .to_string();
            Resource {
                case,
                home,
                arn: owner_sqs::state::queue_arn(REGION, name),
                handle: url,
            }
        }
        Home::MediaConvert => {
            let mut body = json!({ "name": name });
            if let Some(tags) = tags {
                body["tags"] = tags;
            }
            let (status, created) = rest_call(
                router,
                MEDIACONVERT,
                "POST",
                "/2017-08-29/queues",
                Some(body),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected HTTP 201 from CreateQueue, got {status} {created}"
            );
            let arn = owner_mediaconvert::state::TaggedResource::Queue(name.to_string())
                .arn(REGION);
            Resource {
                case,
                home,
                handle: arn.clone(),
                arn,
            }
        }
        Home::ApiGatewayV2 => {
            let mut body = json!({ "name": name, "protocolType": "HTTP" });
            if let Some(tags) = tags {
                body["tags"] = tags;
            }
            let (status, created) =
                rest_call(router, APIGATEWAY, "POST", "/v2/apis", Some(body)).await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected HTTP 201 from CreateApi, got {status} {created}"
            );
            let api_id = created["apiId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: CreateApi answered no apiId: {created}"))
                .to_string();
            let arn = owner_apigatewayv2::state::tagged_resource_arn(
                REGION,
                &owner_apigatewayv2::state::TaggedResource::Api { api_id },
            );
            Resource {
                case,
                home,
                handle: arn.clone(),
                arn,
            }
        }
        Home::TaggingApi => {
            // No owning service to create anything in: an ARN of a namespace this crate
            // links no owner for names a resource the tagging API neither confirms nor
            // denies, and its tags live in this API's own store — so the only door onto
            // them is this API itself, and the "create-time" tags of this row are written
            // through `TagResources`. The form is a documented Amazon RDS DB instance ARN.
            let arn = engine::emulator_arn("rds", REGION, &format!("db:{name}"));
            if let Some(tags) = tags {
                tag_write(
                    router,
                    case,
                    "TagResources",
                    json!({ "ResourceARNList": [arn], "Tags": tags }),
                )
                .await;
            }
            Resource {
                case,
                home,
                handle: String::new(),
                arn,
            }
        }
    }
}

/// The tag set the OWNING service's own tag reader reports for `resource`, or `None` for the
/// control row, which has no native reader.
async fn native_tags(
    router: &MultiServiceRouter,
    resource: &Resource,
) -> Option<BTreeMap<String, String>> {
    let case = resource.case;
    match resource.home {
        Home::Sqs => {
            let (status, body) = json_call(
                router,
                SQS,
                "AmazonSQS.ListQueueTags",
                json!({ "QueueUrl": resource.handle }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from ListQueueTags, got {status} {body}"
            );
            Some(tag_map(&body["Tags"]))
        }
        Home::MediaConvert => {
            let (status, body) = rest_call(
                router,
                MEDIACONVERT,
                "GET",
                &format!("/2017-08-29/tags/{}", addressed(&resource.handle)),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from ListTagsForResource, got {status} {body}"
            );
            Some(tag_map(&body["resourceTags"]["tags"]))
        }
        Home::ApiGatewayV2 => {
            let (status, body) = rest_call(
                router,
                APIGATEWAY,
                "GET",
                &format!("/v2/tags/{}", addressed(&resource.handle)),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from GetTags, got {status} {body}"
            );
            Some(tag_map(&body["tags"]))
        }
        Home::TaggingApi => None,
    }
}

/// `TagResources` or `UntagResources` over one ARN, asserting the call succeeded with an
/// EMPTY `FailedResourcesMap`: "If there are no errors, the FailedResourcesMap is empty",
/// and an ARN absent from that map was tagged.
async fn tag_write(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) {
    let (status, answered) = tagging(router, operation, body.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}({body}), got {status} {answered}"
    );
    assert_eq!(
        answered["FailedResourcesMap"],
        json!({}),
        "case {case:?}: {operation} must report no failure, got {answered}"
    );
}

/// RULE: a tag written through this API is written to the tag set the OWNING service holds,
/// so that service's own tag reader reports it beside the tags its create stored, and
/// `GetResources` discovers the resource by it; removing it here takes it out of that set
/// again and out of the query's answer.
#[tokio::test]
async fn a_tag_written_here_lands_in_the_owning_services_own_tag_set() {
    let router = emulator();
    let created = json!({ CREATE_KEY: CREATE_VALUE });

    let mut resources: Vec<Resource> = Vec::new();
    for (case, home) in [
        ("an SQS queue", Home::Sqs),
        ("a MediaConvert queue", Home::MediaConvert),
        ("an API Gateway V2 HTTP api", Home::ApiGatewayV2),
        ("an ARN this API is the tag home for", Home::TaggingApi),
    ] {
        resources.push(create(&router, case, home, "owner-held-write", Some(created.clone())).await);
    }

    for resource in &resources {
        let case = resource.case;
        tag_write(
            &router,
            case,
            "TagResources",
            json!({
                "ResourceARNList": [resource.arn],
                "Tags": { WRITTEN_KEY: WRITTEN_VALUE },
            }),
        )
        .await;

        // The owning service's OWN reader: the create-time tag and the written one, with
        // nothing else and nothing lost.
        let both: BTreeMap<String, String> = [
            (CREATE_KEY.to_string(), CREATE_VALUE.to_string()),
            (WRITTEN_KEY.to_string(), WRITTEN_VALUE.to_string()),
        ]
        .into_iter()
        .collect();
        if let Some(native) = native_tags(&router, resource).await {
            assert_eq!(
                native, both,
                "case {case:?}: the write must land in the owning service's own tag set, \
                 expected {both:?}, got {native:?}"
            );
        }

        // …and the key query finds the resource, carrying both tags.
        let page = get_resources(
            &router,
            case,
            json!({ "TagFilters": [{ "Key": WRITTEN_KEY, "Values": [WRITTEN_VALUE] }] }),
        )
        .await;
        assert!(
            page_arns(&page).contains(&resource.arn),
            "case {case:?}: expected {} in the key query's answer, got {:?}",
            resource.arn,
            page_arns(&page)
        );
        let reported = page_tags(&page, &resource.arn);
        assert_eq!(
            reported.as_ref(),
            Some(&both),
            "case {case:?}: expected both tags reported, got {reported:?}"
        );

        // The removal is the same write in reverse: out of the owning service's own set,
        // and out of the query's answer.
        tag_write(
            &router,
            case,
            "UntagResources",
            json!({ "ResourceARNList": [resource.arn], "TagKeys": [WRITTEN_KEY] }),
        )
        .await;
        let only_created: BTreeMap<String, String> =
            [(CREATE_KEY.to_string(), CREATE_VALUE.to_string())]
                .into_iter()
                .collect();
        if let Some(native) = native_tags(&router, resource).await {
            assert_eq!(
                native, only_created,
                "case {case:?}: the removal must take the key out of the owning service's \
                 own tag set, expected {only_created:?}, got {native:?}"
            );
        }
        let page = get_resources(
            &router,
            case,
            json!({ "TagFilters": [{ "Key": WRITTEN_KEY, "Values": [WRITTEN_VALUE] }] }),
        )
        .await;
        assert!(
            !page_arns(&page).contains(&resource.arn),
            "case {case:?}: expected {} out of the key query's answer, got {:?}",
            resource.arn,
            page_arns(&page)
        );
    }
}

/// RULE: `GetResources` reports every resource of the Region that has EVER carried a tag —
/// one whose tags have all been removed with an empty `Tags` list — and no resource that
/// never carried one, by an ARN-list query and by a type query alike.
#[tokio::test]
async fn a_resource_whose_last_tag_was_removed_stays_listed_with_no_tags() {
    let router = emulator();

    // Created BARE: nothing has ever tagged these, so nothing reports them.
    let mut resources: Vec<(Resource, &'static str)> = Vec::new();
    for (case, home, type_filter) in [
        ("an SQS queue", Home::Sqs, "sqs"),
        ("a MediaConvert queue", Home::MediaConvert, "mediaconvert"),
        ("an API Gateway V2 HTTP api", Home::ApiGatewayV2, "apigateway"),
        ("an ARN this API is the tag home for", Home::TaggingApi, "rds"),
    ] {
        let resource = create(&router, case, home, "previously-tagged", None).await;
        resources.push((resource, type_filter));
    }

    for (resource, _) in &resources {
        let case = resource.case;
        // The control row is not a resource any service holds until this API tags it, so
        // only the owner-held rows can be asked about before their first tag.
        if matches!(resource.home, Home::TaggingApi) {
            continue;
        }
        let page = get_resources(
            &router,
            case,
            json!({ "ResourceARNList": [resource.arn] }),
        )
        .await;
        assert!(
            page_arns(&page).is_empty(),
            "case {case:?}: a resource that never carried a tag must be absent, got {:?}",
            page_arns(&page)
        );
    }

    // Tag each, then remove the only key again.
    for (resource, _) in &resources {
        tag_write(
            &router,
            resource.case,
            "TagResources",
            json!({
                "ResourceARNList": [resource.arn],
                "Tags": { WRITTEN_KEY: WRITTEN_VALUE },
            }),
        )
        .await;
        tag_write(
            &router,
            resource.case,
            "UntagResources",
            json!({ "ResourceARNList": [resource.arn], "TagKeys": [WRITTEN_KEY] }),
        )
        .await;
    }

    for (resource, type_filter) in &resources {
        let case = resource.case;
        // The owning service agrees the tag is gone…
        if let Some(native) = native_tags(&router, resource).await {
            assert!(
                native.is_empty(),
                "case {case:?}: the owning service must hold no tag, got {native:?}"
            );
        }
        // …and this API still reports the resource, with an EMPTY tag list, by ARN…
        let page = get_resources(
            &router,
            case,
            json!({ "ResourceARNList": [resource.arn] }),
        )
        .await;
        assert_eq!(
            page_arns(&page),
            vec![resource.arn.clone()],
            "case {case:?}: a previously tagged resource must stay listed, got {:?}",
            page_arns(&page)
        );
        let reported = page_tags(&page, &resource.arn);
        assert_eq!(
            reported.as_ref(),
            Some(&BTreeMap::new()),
            "case {case:?}: expected an empty tag list, got {reported:?}"
        );
        // …and by a type query, which selects out of the very same projection.
        let page = get_resources(
            &router,
            case,
            json!({ "ResourceTypeFilters": [type_filter] }),
        )
        .await;
        assert!(
            page_arns(&page).contains(&resource.arn),
            "case {case:?}: expected {} in the {type_filter} type query, got {:?}",
            resource.arn,
            page_arns(&page)
        );
        let reported = page_tags(&page, &resource.arn);
        assert_eq!(
            reported.as_ref(),
            Some(&BTreeMap::new()),
            "case {case:?}: expected an empty tag list from the type query, got {reported:?}"
        );
    }
}

/// RULE: what keeps a previously tagged resource in the answers is the RESOURCE, not the tag
/// history: a resource its owning service no longer holds is not reported, even though this
/// API has tagged it before.
#[tokio::test]
async fn a_previously_tagged_resource_its_owner_no_longer_holds_is_not_listed() {
    let router = emulator();
    let case = "a de-tagged queue its owner deleted";
    let resource = create(&router, case, Home::Sqs, "previously-tagged-deleted", None).await;

    tag_write(
        &router,
        case,
        "TagResources",
        json!({
            "ResourceARNList": [resource.arn],
            "Tags": { WRITTEN_KEY: WRITTEN_VALUE },
        }),
    )
    .await;
    tag_write(
        &router,
        case,
        "UntagResources",
        json!({ "ResourceARNList": [resource.arn], "TagKeys": [WRITTEN_KEY] }),
    )
    .await;

    let page = get_resources(&router, case, json!({ "ResourceARNList": [resource.arn] })).await;
    assert_eq!(
        page_arns(&page),
        vec![resource.arn.clone()],
        "case {case:?}: the de-tagged queue must be listed while it exists, got {:?}",
        page_arns(&page)
    );

    let (status, deleted) = json_call(
        &router,
        SQS,
        "AmazonSQS.DeleteQueue",
        json!({ "QueueUrl": resource.handle }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteQueue, got {status} {deleted}"
    );

    let page = get_resources(&router, case, json!({ "ResourceARNList": [resource.arn] })).await;
    assert!(
        page_arns(&page).is_empty(),
        "case {case:?}: a resource its owner no longer holds must not be reported, got {:?}",
        page_arns(&page)
    );
}
