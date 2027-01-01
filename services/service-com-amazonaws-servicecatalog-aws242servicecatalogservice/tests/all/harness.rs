// SPDX-License-Identifier: CC0-1.0

//! The awsJson1_1 wire harness every suite in this crate drives the service through.
//!
//! One emulator over one shared engine, one `POST /` request per call with the
//! `X-Amz-Target` and SigV4 credential scope a real Service Catalog client sends, and the
//! small readers a suite needs to assert on a response body. It lives in its own module
//! so a suite does not carry a second copy of the transport.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.servicecatalog#AWS242ServiceCatalogService`.
pub(crate) const TARGET_PREFIX: &str = "AWS242ServiceCatalogService";

/// The region the harness signs for unless a case picks another.
pub(crate) const DEFAULT_REGION: &str = "us-east-1";

/// The canonical account id every emulated ARN carries
/// (`engine::EMULATOR_ACCOUNT_ID`).
pub(crate) const ACCOUNT_ID: &str = "000000000000";

/// One emulator: a single shared engine behind the router, exactly as
/// `core/router` assembles it.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// The bucket a suite stages its templates in, as an administrator stages a product's
/// template before creating the product from it.
pub(crate) const TEMPLATE_BUCKET: &str = "service-catalog-staged-templates";

/// One emulator carrying Service Catalog, the service that owns a CloudFormation template,
/// and the object store a staged template lives in — all three on the ONE shared engine,
/// exactly as `core/router/src/lib.rs` mounts them.
///
/// A version's template is not held by Service Catalog: the version names it, and reading
/// it is a call into CloudFormation, which reads the staged object out of Amazon S3. So a
/// suite that asserts what a version declares — or what a plan over that version would
/// change — must have those services there, the same way the CloudFormation suites mount
/// the services a stack's resources are created in.
pub(crate) fn emulator_with_template_services() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One emulator carrying the services [`emulator_with_template_services`] mounts PLUS the
/// account's identity records, all on the ONE shared engine, exactly as
/// `core/router/src/lib.rs` mounts them.
///
/// WHO a request speaks for is a question about the account's identities, which IAM holds:
/// a suite that asserts what a launch recorded about its caller must have those records
/// there, so a request signed with a user's own access key resolves to that user. So must a
/// suite whose launch runs as a ROLE of the account — a deployment can only run as a role the
/// account really holds, and these are the records that hold it.
pub(crate) fn emulator_with_identity_services() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// One emulator carrying Service Catalog and the service that OWNS a budget, both on the
/// ONE shared engine, exactly as `core/router/src/lib.rs` mounts them.
///
/// A budget association NAMES a budget rather than holding one, and the budget that name
/// identifies is AWS Budgets' own record: a suite that associates a budget must have that
/// service there, so the name the association is made with is one the account really holds.
pub(crate) fn emulator_with_budgets() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_budgets_awsbudgetservicegateway::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// Drive one AWS Budgets request through the same router, as a client's own SDK sends it:
/// `POST /` with `X-Amz-Target: AWSBudgetServiceGateway.<Operation>` and an `awsJson1_1`
/// body, signed in the `budgets` scope that routes it to that service.
pub(crate) async fn budgets(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSBudgetServiceGateway.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={HARNESS_ACCESS_KEY_ID}/20260101/{DEFAULT_REGION}/\
                 budgets/aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed AWS Budgets request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{operation}: response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create one budget of `name` in AWS Budgets, for the account this emulator answers for,
/// and confirm that service resolves it — the seeding every suite that associates a budget
/// with a Service Catalog resource goes through, so no suite associates a name AWS Budgets
/// does not hold.
///
/// The `Budget` is the smallest one `CreateBudget` takes: a `BudgetName`, the `TimeUnit` and
/// `BudgetType` it requires, and the `BudgetLimit` a `COST` budget must carry.
pub(crate) async fn create_budget(router: &MultiServiceRouter, name: &str) {
    let account = ::engine::emulator_account_id().to_string();
    let (status, created) = budgets(
        router,
        "CreateBudget",
        &json!({
            "AccountId": account,
            "Budget": {
                "BudgetName": name,
                "BudgetLimit": {"Amount": "100.0", "Unit": "USD"},
                "TimeUnit": "MONTHLY",
                "BudgetType": "COST",
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateBudget {name:?}: expected 200, got {status} with {created}"
    );
    let (status, described) = budgets(
        router,
        "DescribeBudget",
        &json!({"AccountId": account, "BudgetName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeBudget {name:?}: the budget just created must resolve, got {status} with \
         {described}"
    );
}

/// Delete one budget from AWS Budgets, so a suite can drive a name the account held and no
/// longer does.
pub(crate) async fn delete_budget(router: &MultiServiceRouter, name: &str) {
    let account = ::engine::emulator_account_id().to_string();
    let (status, deleted) = budgets(
        router,
        "DeleteBudget",
        &json!({"AccountId": account, "BudgetName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "DeleteBudget {name:?}: expected 200, got {status} with {deleted}"
    );
}

/// The access key id every call this harness makes presents unless a case picks another.
pub(crate) const HARNESS_ACCESS_KEY_ID: &str = "AKIDTESTHARNESS";

/// One emulator carrying Service Catalog and the service that RUNS the automation a
/// self-service action names, both on the ONE shared engine, exactly as
/// `core/router/src/lib.rs` mounts them.
///
/// A self-service action of definition type `SSM_AUTOMATION` names a Systems Manager
/// automation document rather than holding one, and running it is Systems Manager's own
/// operation: a suite that asserts what an EXECUTION of such an action ran must have that
/// service there, so the automation is read back from the service that owns it.
pub(crate) fn emulator_with_automation_services() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One emulator carrying the services [`emulator_with_automation_services`] mounts PLUS the
/// service that owns a CloudFormation template and the object store a staged template lives
/// in, all on the ONE shared engine.
///
/// The RESOURCES behind a provisioned product are the ones the stack its launch stood up
/// holds, which is CloudFormation's record: a suite that asserts what Service Catalog
/// generates for a parameter of the special `TARGET` type must have those services there,
/// so the value comes from the service that owns those resources.
pub(crate) fn emulator_with_automation_and_launch_services() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// Drive one Systems Manager request through the same router, as a client's own SDK sends
/// it: `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body.
pub(crate) async fn ssm(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={HARNESS_ACCESS_KEY_ID}/20260101/{DEFAULT_REGION}/\
                 ssm/aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed Systems Manager request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{operation}: response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Drive one Amazon S3 request through the same router, as a client's own SDK sends it.
pub(crate) async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{DEFAULT_REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{DEFAULT_REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{DEFAULT_REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(Bytes::copy_from_slice(body))
        .expect("a well-formed S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let read = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, read)
}

/// Create the staging bucket, once per router.
pub(crate) async fn create_template_bucket(router: &MultiServiceRouter) {
    let (status, body) = s3(router, "PUT", &format!("/{TEMPLATE_BUCKET}"), b"").await;
    assert_eq!(
        status, 200,
        "the staging bucket must be created first, got {status} with {body}"
    );
}

/// Stage one template object, as an administrator's own `PutObject` stores it.
pub(crate) async fn stage_template(router: &MultiServiceRouter, key: &str, template: &str) {
    let (status, body) = s3(
        router,
        "PUT",
        &format!("/{TEMPLATE_BUCKET}/{key}"),
        template.as_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "the template {key} must be staged first, got {status} with {body}"
    );
}

/// The path-style URL of one staged template object, which is what
/// `ProvisioningArtifactProperties$Info` takes as "the URL of the CloudFormation
/// template in Amazon S3".
pub(crate) fn staged_template_url(key: &str) -> String {
    format!("https://s3.{DEFAULT_REGION}.amazonaws.com/{TEMPLATE_BUCKET}/{key}")
}

/// Send one awsJson1_1 request signed for `region` and return its status and body.
pub(crate) async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    call_signed_by(router, HARNESS_ACCESS_KEY_ID, region, operation, body).await
}

/// Send one awsJson1_1 request whose SigV4 credential scope presents `access_key_id`.
///
/// The one transport every call of this crate's suites goes through ([`call_in`] and
/// [`call`] are this call with the harness's own key id): WHICH credential a request
/// presents is what a service resolves its caller from, so a suite that drives two callers
/// drives them through this.
pub(crate) async fn call_signed_by(
    router: &MultiServiceRouter,
    access_key_id: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{region}/servicecatalog/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{operation}: response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Send one request in [`DEFAULT_REGION`].
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    call_in(router, DEFAULT_REGION, operation, body).await
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
pub(crate) fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|t| t.split('#').next_back().unwrap_or(t).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The error message of a failure body, whichever case the wire member carries.
///
/// The one reader every suite in this crate asserts a refusal's wording through, so a
/// suite does not carry a second copy of it.
pub(crate) fn message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or(body["Message"].as_str())
        .unwrap_or_else(|| panic!("no message in {body}"))
        .to_string()
}

/// A `Tags` list from a response, as a key -> value map.
pub(crate) fn tag_map(case: &str, tags: &Value) -> BTreeMap<String, String> {
    let list = tags
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Tags list, got {tags}"));
    list.iter()
        .map(|tag| {
            let key = tag["Key"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a tag has no Key: {tag}"));
            let value = tag["Value"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a tag has no Value: {tag}"));
            (key.to_string(), value.to_string())
        })
        .collect()
}

/// One `ProductViewAggregations` facet of a search response, as a value -> count map.
///
/// `ProductViewAggregations` maps each aggregation type to a list of
/// `ProductViewAggregationValue{Value, ApproximateCount}`, and what a suite asserts about a
/// facet is which VALUES it reports and how many products each counts — so the reader that
/// turns the list into that map lives here, beside the other response readers.
pub(crate) fn aggregation_facet(
    case: &str,
    body: &Value,
    aggregation: &str,
) -> BTreeMap<String, i64> {
    body["ProductViewAggregations"][aggregation]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no {aggregation} aggregation in {body}"))
        .iter()
        .map(|pair| {
            let value = pair["Value"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a facet value with no Value: {pair}"))
                .to_string();
            let count = pair["ApproximateCount"]
                .as_i64()
                .unwrap_or_else(|| panic!("case {case:?}: a facet value with no count: {pair}"));
            (value, count)
        })
        .collect()
}

/// The ONE `ProductViewSummaries` entry a search response reports for `product_id`.
///
/// A search reports products, so a product it matched is reported exactly once however many
/// portfolios carry it: the reader asserts that before handing the entry back, and every
/// suite that picks a product out of a search result goes through it.
pub(crate) fn searched_summary<'a>(case: &str, body: &'a Value, product_id: &str) -> &'a Value {
    let summaries: Vec<&Value> = body["ProductViewSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProductViewSummaries in {body}"))
        .iter()
        .filter(|summary| summary["ProductId"].as_str() == Some(product_id))
        .collect();
    assert_eq!(
        summaries.len(),
        1,
        "case {case:?}: expected {product_id} reported once, got {} entries in {body}",
        summaries.len()
    );
    summaries[0]
}

/// The product-source facet token a search's `ProductType` aggregation groups a product
/// AUTHORED IN SERVICE CATALOG under — every modelled `ProductType` but `MARKETPLACE`.
///
/// The facet's vocabulary is not in the model (`ProductViewAggregationType` is an open string
/// and `ProductViewAggregationValue$Value` carries no constraint): these are the values AWS
/// answers a product search with, so they live here, once, beside the reader that reports a
/// facet.
pub(crate) const SOURCE_SERVICE_CATALOG: &str = "ServiceCatalog";

/// The same facet's token for a product published in AWS Marketplace — the one modelled
/// `ProductType` that names a product published elsewhere and subscribed to
/// (`ProductViewSummary$Type`: "if this value is MARKETPLACE, the product was created by
/// Amazon Web Services Marketplace"); see [`SOURCE_SERVICE_CATALOG`].
pub(crate) const SOURCE_MARKETPLACE: &str = "Marketplace";

/// The twelve-digit account segment of `arn`
/// (`arn:partition:service:region:account:resource`), asserted to be one.
pub(crate) fn arn_account(case: &str, arn: &str) -> String {
    let account = arn
        .split(':')
        .nth(4)
        .unwrap_or_else(|| panic!("case {case:?}: {arn} is not an ARN with an account segment"));
    assert!(
        account.len() == 12 && account.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a 12-digit account in {arn}, got {account:?}"
    );
    account.to_string()
}

/// The account the service ADDRESSES `product_id` under: the account segment of the
/// `ProductARN` its own administrator view reports.
///
/// A suite that asserts what the `Owner` facet of a search groups products by reads the
/// account out of the service's own answer rather than writing it into the suite, so the
/// facet is pinned to the account this catalog's products are addressed under.
pub(crate) async fn product_owning_account(
    router: &MultiServiceRouter,
    case: &str,
    product_id: &str,
) -> String {
    let (status, admin) = call(router, "DescribeProductAsAdmin", &json!({"Id": product_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the admin view of {product_id}, got {status} with {admin}"
    );
    let arn = admin["ProductViewDetail"]["ProductARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ProductARN in {admin}"));
    arn_account(case, arn)
}

/// How many launch paths `ListLaunchPaths` resolves for `product_id` — the paths the calling
/// principal reaches it through.
pub(crate) async fn launch_path_count(
    router: &MultiServiceRouter,
    case: &str,
    product_id: &str,
) -> usize {
    let (status, listed) = call(router, "ListLaunchPaths", &json!({"ProductId": product_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the launch paths of {product_id}, got {status} with {listed}"
    );
    listed["LaunchPathSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no LaunchPathSummaries in {listed}"))
        .len()
}

/// `pairs` as the modelled `Tags`/`AddTags` list.
pub(crate) fn tag_list(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// Create one portfolio and answer the id the service minted.
///
/// The one portfolio seeder every suite in this crate drives, so two suites cannot seed
/// a portfolio in two different ways.
pub(crate) async fn create_portfolio(
    router: &MultiServiceRouter,
    display_name: &str,
    provider: &str,
    tags: &[(&str, &str)],
    token: &str,
) -> String {
    let mut request = json!({
        "DisplayName": display_name,
        "ProviderName": provider,
        "IdempotencyToken": token,
    });
    if !tags.is_empty() {
        request["Tags"] = tag_list(tags);
    }
    let (status, created) = call(router, "CreatePortfolio", &request).await;
    assert_eq!(
        status, 200,
        "CreatePortfolio {display_name:?}: expected 200, got {status} with {created}"
    );
    created["PortfolioDetail"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePortfolio {display_name:?}: no Id in {created}"))
        .to_string()
}

/// Create one CloudFormation product and answer the id the service minted.
pub(crate) async fn create_product(
    router: &MultiServiceRouter,
    name: &str,
    token: &str,
) -> String {
    create_product_of_type(router, name, "CLOUD_FORMATION_TEMPLATE", token).await
}

/// Create one product of `product_type` and answer the id the service minted.
///
/// The accepted values are the model's own
/// (`smithy_query query="shape" shape="ProductType"`: CLOUD_FORMATION_TEMPLATE,
/// MARKETPLACE, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD and EXTERNAL), and the first
/// version's `Type` is the `ProvisioningArtifactType` of that product type
/// (`smithy_query query="shape" shape="ProvisioningArtifactType"`:
/// CLOUD_FORMATION_TEMPLATE, MARKETPLACE_AMI, MARKETPLACE_CAR, TERRAFORM_OPEN_SOURCE,
/// TERRAFORM_CLOUD and EXTERNAL — the two enums share every name but MARKETPLACE's).
pub(crate) async fn create_product_of_type(
    router: &MultiServiceRouter,
    name: &str,
    product_type: &str,
    token: &str,
) -> String {
    create_product_with_info(
        router,
        name,
        product_type,
        // The accepted `Info` keys are the model's own:
        // `ProvisioningArtifactProperties$Info` documents
        // "Keys accepted: [ LoadTemplateFromURL, ImportFromPhysicalId ]".
        &json!({"LoadTemplateFromURL": "https://example.invalid/template.json"}),
        token,
    )
    .await
}

/// Create one product of `product_type` whose first version names `info` as its template
/// source, and answer the id the service minted.
///
/// The one `CreateProduct` caller of this crate's suites, so a suite that needs a version
/// pointing at a template it staged does not spell a second create of its own.
pub(crate) async fn create_product_with_info(
    router: &MultiServiceRouter,
    name: &str,
    product_type: &str,
    info: &Value,
    token: &str,
) -> String {
    create_product_with_validated_info(router, name, product_type, info, token, true).await
}

/// [`create_product_with_info`] for a suite whose version names a template Service Catalog
/// cannot read: `DisableTemplateValidation` — "if set to true, Service Catalog stops
/// validating the specified provisioning artifact even if it is invalid" — is what gets such a
/// version stored, the create otherwise being refused for the template it names.
pub(crate) async fn create_product_with_unvalidated_info(
    router: &MultiServiceRouter,
    name: &str,
    product_type: &str,
    info: &Value,
    token: &str,
) -> String {
    create_product_with_validated_info(router, name, product_type, info, token, false).await
}

/// The one create both of those go through; `validated` says whether the request leaves
/// template validation on.
async fn create_product_with_validated_info(
    router: &MultiServiceRouter,
    name: &str,
    product_type: &str,
    info: &Value,
    token: &str,
    validated: bool,
) -> String {
    let artifact_type = match product_type {
        "MARKETPLACE" => "MARKETPLACE_AMI",
        shared => shared,
    };
    let (status, created) = call(
        router,
        "CreateProduct",
        &json!({
            "Name": name,
            "Owner": "acme",
            "ProductType": product_type,
            "ProvisioningArtifactParameters": {
                "Name": "v1",
                "Type": artifact_type,
                "Info": info,
                "DisableTemplateValidation": !validated,
            },
            "IdempotencyToken": token,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateProduct {name:?}: expected 200, got {status} with {created}"
    );
    created["ProductViewDetail"]["ProductViewSummary"]["ProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateProduct {name:?}: no ProductId in {created}"))
        .to_string()
}

/// The id of the one provisioning artifact `create_product_of_type` minted for
/// `product_id` — the product version a provisioning request names.
///
/// Read through `ListProvisioningArtifacts`, the ADMIN view of a product's versions: a
/// product a case has not yet put in a portfolio is outside the end-user view, which
/// reaches a product only through a launch path.
pub(crate) async fn first_provisioning_artifact_id(
    router: &MultiServiceRouter,
    product_id: &str,
) -> String {
    let (status, listed) = call(
        router,
        "ListProvisioningArtifacts",
        &json!({"ProductId": product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListProvisioningArtifacts {product_id}: expected 200, got {status} with {listed}"
    );
    listed["ProvisioningArtifactDetails"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("ListProvisioningArtifacts {product_id}: no provisioning artifact in {listed}")
        })
        .to_string()
}

/// Give `product_id` a LAUNCH PATH through `portfolio_id`: both halves of the triple a
/// path is dependent on ("a specific product, porfolio, and principal"). Answers the id
/// of the path it seeded, which is what a later `PathId` names.
///
/// `AssociateProductWithPortfolio` puts the product in the portfolio, and
/// `AssociatePrincipalWithPortfolio` grants the principal this harness's own credential
/// speaks for access to that portfolio — "when provisioning a product that's been added to
/// a portfolio, you must grant your user, group, or role access to the portfolio"
/// (`ListLaunchPaths`). Neither half alone is a path, so the one seeder every suite that
/// needs a launchable product drives makes both, and a suite that wants only ONE of them
/// calls that operation itself ([`grant_principal_on_portfolio`] is the principal half).
pub(crate) async fn seed_launch_path(
    router: &MultiServiceRouter,
    product_id: &str,
    portfolio_id: &str,
) -> String {
    let (status, body) = call(
        router,
        "AssociateProductWithPortfolio",
        &json!({"ProductId": product_id, "PortfolioId": portfolio_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "AssociateProductWithPortfolio({product_id}, {portfolio_id}): expected 200, got {status} \
         with {body}"
    );
    grant_principal_on_portfolio(router, portfolio_id, &harness_principal_arn(), "IAM").await;
    launch_path_id(router, product_id, portfolio_id).await
}

/// The type prefix every launch-path id carries, as `ListLaunchPaths` answers them
/// (`lpv3-…`).
pub(crate) const LAUNCH_PATH_PREFIX: &str = "lpv3";

/// The id of the launch path `product_id` has through `portfolio_id` — the value a
/// request's `PathId` names.
///
/// A path is the product's relationship with ONE portfolio, and `ListLaunchPaths` reports
/// each path's own id beside the display name of the portfolio it leads through
/// (`LaunchPathSummary$Name`), so the path is picked out by that portfolio's stored
/// display name. The one reader every suite of this crate learns a `PathId` through.
pub(crate) async fn launch_path_id(
    router: &MultiServiceRouter,
    product_id: &str,
    portfolio_id: &str,
) -> String {
    let (status, portfolio) = call(router, "DescribePortfolio", &json!({"Id": portfolio_id})).await;
    assert_eq!(
        status, 200,
        "DescribePortfolio({portfolio_id}): expected 200, got {status} with {portfolio}"
    );
    let display_name = portfolio["PortfolioDetail"]["DisplayName"]
        .as_str()
        .unwrap_or_else(|| panic!("DescribePortfolio({portfolio_id}): no DisplayName in {portfolio}"))
        .to_string();
    let (status, listed) = call(router, "ListLaunchPaths", &json!({"ProductId": product_id})).await;
    assert_eq!(
        status, 200,
        "ListLaunchPaths({product_id}): expected 200, got {status} with {listed}"
    );
    listed["LaunchPathSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("ListLaunchPaths({product_id}): no summaries in {listed}"))
        .iter()
        .find(|summary| summary["Name"].as_str() == Some(display_name.as_str()))
        .and_then(|summary| summary["Id"].as_str())
        .unwrap_or_else(|| {
            panic!(
                "ListLaunchPaths({product_id}): no path through {display_name:?} in {listed}"
            )
        })
        .to_string()
}

/// The principal every call of this harness speaks for: the IAM user this emulator
/// publishes its long-term credential as, which is what a caller reads back for itself
/// (`sts:GetCallerIdentity`).
pub(crate) fn harness_principal_arn() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// Grant `principal_arn`, as `principal_type` (`IAM` | `IAM_PATTERN`), access to
/// `portfolio_id` — the principal half of a launch path.
pub(crate) async fn grant_principal_on_portfolio(
    router: &MultiServiceRouter,
    portfolio_id: &str,
    principal_arn: &str,
    principal_type: &str,
) {
    let (status, body) = call(
        router,
        "AssociatePrincipalWithPortfolio",
        &json!({
            "PortfolioId": portfolio_id,
            "PrincipalARN": principal_arn,
            "PrincipalType": principal_type,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "AssociatePrincipalWithPortfolio({portfolio_id}, {principal_arn}, {principal_type}): \
         expected 200, got {status} with {body}"
    );
}

/// A `Parameters` document of the shape each constraint type documents
/// (`smithy_query query="doc" shape="CreateConstraintInput" member="Parameters"`): the
/// emulator stores it verbatim, so the only thing that matters here is that each caller
/// sends the document its type calls for.
pub(crate) fn constraint_parameters(constraint_type: &str) -> String {
    match constraint_type {
        "LAUNCH" => r#"{"RoleArn":"arn:aws:iam::000000000000:role/SCBasicLaunchRole"}"#.to_string(),
        "NOTIFICATION" => {
            r#"{"NotificationArns":["arn:aws:sns:us-east-1:000000000000:topic"]}"#.to_string()
        }
        "STACKSET" => r#"{"AccountList":["000000000000"],"RegionList":["us-east-1"],"AdminRole":"arn:aws:iam::000000000000:role/AWSCloudFormationStackSetAdministrationRole","ExecutionRole":"AWSCloudFormationStackSetExecutionRole"}"#
            .to_string(),
        _ => r#"{"Rules":{"Required":{"Assertions":[]}}}"#.to_string(),
    }
}

/// Create one constraint on a portfolio-product pair.
pub(crate) async fn create_constraint(
    router: &MultiServiceRouter,
    portfolio_id: &str,
    product_id: &str,
    constraint_type: &str,
    description: &str,
    token: &str,
) {
    let (status, created) = call(
        router,
        "CreateConstraint",
        &json!({
            "PortfolioId": portfolio_id,
            "ProductId": product_id,
            "Type": constraint_type,
            "Description": description,
            "Parameters": constraint_parameters(constraint_type),
            "IdempotencyToken": token,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateConstraint {constraint_type} on ({portfolio_id}, {product_id}): expected 200, got \
         {status} with {created}"
    );
}

/// AWS mints a Service Catalog id as a `<prefix>-` followed by exactly 13 lowercase
/// base-32 characters (`a-z` plus the digits `2-7`), which the modelled `Id` pattern
/// `^[a-zA-Z0-9_\-]*$` admits.
pub(crate) fn is_catalog_id(prefix: &str, id: &str) -> bool {
    id.strip_prefix(&format!("{prefix}-")).is_some_and(|rest| {
        rest.len() == 13
            && rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c))
    })
}
