// SPDX-License-Identifier: CC0-1.0

//! `ListResourceInventory` over the wire, driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same `MultiServiceRouter`
//! the production emulator mounts.
//!
//! The rule under test: the resource inventory is the account's resources AS THE SERVICE
//! THAT OWNS THEM REPORTS THEM — one record per EC2 instance the account runs and per
//! Dedicated Host it holds, each carrying the facts that owner reports for it (its id,
//! type, ARN, billing platform, AMI, usage operation, Marketplace product codes, host,
//! Region and owning account) — walked in one stable order under a page size the
//! operation bounds at 1 to 20, and scoped only by the filter names and logical operators
//! the `Filters` member documents.
//!
//! The instances and hosts are EC2's resources, so EC2 is mounted BESIDE this service on
//! ONE engine and driven through the AWS SDK over the same in-process callback this
//! service's own read reaches it through. A resource is believed to exist here only
//! because EC2 answered for it.
//!
//! The rows span what the rule generalises over: the billing platform of the resource
//! (plain Linux, Windows, Windows with a SQL Server edition), the kind of resource (an
//! instance and a host), its instance type, whether it carries a Marketplace product code
//! or a tag, whether it still exists (a terminated instance leaves the inventory), the
//! page size asked for (inside the range, at both its bounds and outside it), and each
//! documented filter name under each condition in and out of its documented operator set.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region every call here is signed for, and the one the fleet runs in.
const REGION: &str = "us-east-1";

/// An Availability Zone of [`REGION`], where the Dedicated Host is allocated.
const ZONE: &str = "us-east-1a";

/// The operation under test.
const OPERATION: &str = "ListResourceInventory";

/// The account every ARN of this emulator carries.
const ACCOUNT_ID: &str = engine::EMULATOR_ACCOUNT_ID;

/// The page size range this operation accepts, as its refusal states it.
const MIN_PAGE_SIZE: i32 = 1;
const MAX_PAGE_SIZE: i32 = 20;

/// `ProductCode$ProductCodeType` of a code bought through the Marketplace, the only kind
/// `ResourceInventory$MarketplaceProductCodes` reports.
const PRODUCT_CODE_TYPE_MARKETPLACE: &str = "marketplace";

/// How long EC2 is given to carry an instance to the state its own clock owes it. Nothing
/// in the emulator sleeps for that span; this is the test waiting for the condition,
/// under a deadline far above it.
const EC2_BUDGET: Duration = Duration::from_secs(60);

/// One AMI the fleet launches from, and what the inventory must then report for an
/// instance of it.
#[derive(Debug, Clone, Copy)]
struct Image {
    /// What this row is about, named in every assertion it drives.
    case: &'static str,
    /// The billing platform the AMI declares (`Image$PlatformDetails`), which is what
    /// `ResourceInventory$Platform` reports. The values are platforms EC2 itself publishes
    /// (`smithy_query(query="shape",shape="CapacityReservationInstancePlatform")` on EC2's
    /// model: `Linux/UNIX`, `Windows`, `Windows with SQL Server Enterprise`).
    platform_details: &'static str,
    /// The billing code that platform bills under (`Image$UsageOperation`), which
    /// `ResourceInventory$UsageOperation` reports.
    usage_operation: &'static str,
    /// Whether this is a Windows AMI (`Image$Platform`).
    windows: bool,
    /// The Marketplace product code the AMI carries, for an image whose licensing is
    /// bought through the Marketplace (`Image$ProductCodes`).
    product_code: Option<&'static str>,
    /// The instance type an instance of it is launched as.
    instance_type: &'static str,
    /// The licenses the `license_included` filter must select this resource by.
    licenses_included: &'static [&'static str],
}

/// The images the fleet is launched from.
const IMAGES: &[Image] = &[
    Image {
        case: "plain Linux, which includes no license",
        platform_details: "Linux/UNIX",
        usage_operation: "RunInstances",
        windows: false,
        product_code: None,
        instance_type: "t3.micro",
        licenses_included: &[],
    },
    Image {
        case: "Windows, which includes the operating system's license",
        platform_details: "Windows",
        usage_operation: "RunInstances:0002",
        windows: true,
        product_code: None,
        instance_type: "m5.large",
        licenses_included: &["windows-server-datacenter"],
    },
    Image {
        case: "Windows with SQL Server Enterprise, which includes two licenses",
        platform_details: "Windows with SQL Server Enterprise",
        usage_operation: "RunInstances:0100",
        windows: true,
        product_code: Some("aw0evgkw8e5c1q413zgy5pjce"),
        instance_type: "m5.xlarge",
        licenses_included: &["windows-server-datacenter", "sql-server-enterprise"],
    },
];

/// The instance type the Dedicated Host is allocated for.
const HOST_INSTANCE_TYPE: &str = "m5.large";

/// The tag one instance of the fleet carries, so the `tag:<key>` filter is driven over a
/// resource that holds the tag and resources that do not.
const TAG_KEY: &str = "Owner";
const TAG_VALUE: &str = "resource-inventory-suite";

/// This service and EC2 — the owner of the instances and the hosts — over ONE shared
/// engine, with an EC2 client over the router's own in-process callback: the very seam
/// this service's inventory read reaches EC2 through.
struct Fleet {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    callback: EmbeddedEmulator,
}

impl Fleet {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The harness signs nothing, so authentication is off for this router only.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            engine,
            callback,
        }
    }

    /// An EC2 client addressed at [`REGION`], over the in-process callback.
    fn ec2(&self) -> ::aws_sdk_ec2::Client {
        let config = ::aws_sdk_ec2::Config::builder()
            .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
            .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_ec2::Client::from_conf(config)
    }

    /// Publish the AMI `row` describes in EC2's own image store and answer its `ImageId`.
    ///
    /// The billing facts of an AMI are set when the image is created and no operation of
    /// the EC2 emulator takes them from a request, so the image is placed through EC2's
    /// own store seam — the one its handlers read — rather than through a second copy of
    /// it.
    fn publish_image(&self, row: &Image) -> String {
        let store = ec2::state::service_state(&*self.engine).expect("EC2 holds its store");
        let mut store = store.lock();
        store.insert_image(ec2::state::ImageSpec {
            name: format!("inventory-{}", row.platform_details),
            description: row.case.to_string(),
            platform: row
                .windows
                .then(|| ec2::state::IMAGE_PLATFORM_WINDOWS.to_string()),
            platform_details: row.platform_details.to_string(),
            usage_operation: row.usage_operation.to_string(),
            product_codes: row
                .product_code
                .map(|code| {
                    vec![ec2::ops::types::ProductCode {
                        product_code_id: Some(code.to_string()),
                        product_code_type: Some(PRODUCT_CODE_TYPE_MARKETPLACE.to_string()),
                    }]
                })
                .unwrap_or_default(),
            ..ec2::state::ImageSpec::default()
        })
    }

    /// Launch `count` instances of `instance_type` from `image_id` through EC2 itself and
    /// answer the ids it minted.
    async fn launch(&self, image_id: &str, instance_type: &str, count: i32) -> Vec<String> {
        let launched = self
            .ec2()
            .run_instances()
            .image_id(image_id)
            .instance_type(::aws_sdk_ec2::types::InstanceType::from(instance_type))
            .min_count(count)
            .max_count(count)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: EC2 must launch {count} instances of {image_id}: {error:?}")
            });
        let ids: Vec<String> = launched
            .instances()
            .iter()
            .filter_map(|instance| instance.instance_id().map(str::to_string))
            .collect();
        assert_eq!(
            ids.len(),
            usize::try_from(count).expect("a small instance count"),
            "setup: expected {count} launched instance ids, got {ids:?}"
        );
        ids
    }

    /// Allocate one Dedicated Host through EC2 itself and answer the id it minted.
    async fn allocate_host(&self) -> String {
        let allocated = self
            .ec2()
            .allocate_hosts()
            .availability_zone(ZONE)
            .instance_type(HOST_INSTANCE_TYPE)
            .quantity(1)
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup: EC2 must allocate a Dedicated Host: {error:?}"));
        allocated
            .host_ids()
            .first()
            .cloned()
            .expect("setup: an allocated host carries an id")
    }

    /// Tag an EC2 resource through EC2 itself.
    async fn tag(&self, resource_id: &str, key: &str, value: &str) {
        self.ec2()
            .create_tags()
            .resources(resource_id)
            .tags(
                ::aws_sdk_ec2::types::Tag::builder()
                    .key(key)
                    .value(value)
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup: EC2 must tag {resource_id}: {error:?}"));
    }

    /// Terminate an instance through EC2 itself.
    async fn terminate(&self, instance_id: &str) {
        self.ec2()
            .terminate_instances()
            .instance_ids(instance_id)
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup: EC2 must terminate {instance_id}: {error:?}"));
    }

    /// Send one `ListResourceInventory` request and return its status and body.
    async fn inventory(&self, body: &Value) -> (u16, Value) {
        call(&self.router, OPERATION, body).await
    }

    /// The ids the inventory reports for `body`, in the order it reports them.
    async fn reported_ids(&self, body: &Value) -> Vec<String> {
        let (status, reply) = self.inventory(body).await;
        assert_eq!(status, 200, "expected a page for {body}, got {reply}");
        reply
            .get("ResourceInventoryList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("expected a ResourceInventoryList in {reply}"))
            .iter()
            .map(|entry| {
                entry
                    .get("ResourceId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

/// Send one awsJson1_1 request and return its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{REGION}/license-manager/\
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

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|t| t.split('#').next_back().unwrap_or(t).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The `Message` a failure body states.
fn message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One filter, as the request carries it.
fn filter(name: &str, condition: &str, value: &str) -> Value {
    json!({ "Name": name, "Condition": condition, "Value": value })
}

/// The entry the inventory reports for `resource_id`, or `None` when it reports none.
fn entry_of<'a>(page: &'a Value, resource_id: &str) -> Option<&'a Value> {
    page.get("ResourceInventoryList")
        .and_then(Value::as_array)?
        .iter()
        .find(|entry| entry.get("ResourceId").and_then(Value::as_str) == Some(resource_id))
}

/// A member of one reported entry, as text.
fn member(entry: &Value, name: &str) -> String {
    entry
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The whole inventory, under a page size that fits the fleet this suite builds.
fn whole_inventory() -> Value {
    json!({ "MaxResults": MAX_PAGE_SIZE })
}

/// Every resource the fleet holds: one instance per [`IMAGES`] row and one Dedicated
/// Host, with the first instance tagged.
async fn fleet_with_every_resource() -> (Fleet, Vec<String>, String) {
    let fleet = Fleet::new();
    let mut instances = Vec::new();
    for row in IMAGES {
        let image_id = fleet.publish_image(row);
        let launched = fleet.launch(&image_id, row.instance_type, 1).await;
        instances.push(launched[0].clone());
    }
    fleet.tag(&instances[0], TAG_KEY, TAG_VALUE).await;
    let host_id = fleet.allocate_host().await;
    (fleet, instances, host_id)
}

/// Every resource its owner holds is reported, with the facts that owner reports for it.
#[tokio::test]
async fn the_inventory_reports_what_the_owner_holds() {
    let (fleet, instances, host_id) = fleet_with_every_resource().await;
    let (status, page) = fleet.inventory(&whole_inventory()).await;
    assert_eq!(status, 200, "expected a page of the inventory, got {page}");

    for (row, instance_id) in IMAGES.iter().zip(&instances) {
        let entry = entry_of(&page, instance_id)
            .unwrap_or_else(|| panic!("case {}: expected {instance_id} in {page}", row.case));
        let expected = [
            ("ResourceType", "EC2_INSTANCE".to_string()),
            (
                "ResourceArn",
                format!("arn:aws:ec2:{REGION}:{ACCOUNT_ID}:instance/{instance_id}"),
            ),
            ("Platform", row.platform_details.to_string()),
            ("UsageOperation", row.usage_operation.to_string()),
            ("InstanceType", row.instance_type.to_string()),
            ("Region", REGION.to_string()),
            ("ResourceOwningAccountId", ACCOUNT_ID.to_string()),
        ];
        for (name, want) in expected {
            let got = member(entry, name);
            assert_eq!(
                got, want,
                "case {}: expected {name} {want:?}, got {got:?}",
                row.case
            );
        }
        // The AMI the owner launched it from, which no caller of this service supplied.
        let ami = member(entry, "AmiId");
        assert!(
            ami.starts_with("ami-"),
            "case {}: expected the launching AMI's id, got {ami:?}",
            row.case
        );
        let codes: Vec<String> = entry
            .get("MarketplaceProductCodes")
            .and_then(Value::as_array)
            .map(|codes| {
                codes
                    .iter()
                    .filter_map(|code| code.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let wanted: Vec<String> = row
            .product_code
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            codes, wanted,
            "case {}: expected Marketplace product codes {wanted:?}, got {codes:?}",
            row.case
        );
        // An instance not placed on a Dedicated Host runs on none, so the member is
        // absent rather than filled.
        assert!(
            entry.get("HostId").is_none_or(Value::is_null),
            "case {}: expected no HostId, got {entry}",
            row.case
        );
    }

    let host = entry_of(&page, &host_id)
        .unwrap_or_else(|| panic!("case Dedicated Host: expected {host_id} in {page}"));
    for (name, want) in [
        ("ResourceType", "EC2_HOST".to_string()),
        (
            "ResourceArn",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT_ID}:dedicated-host/{host_id}"),
        ),
        ("HostId", host_id.clone()),
        ("InstanceType", HOST_INSTANCE_TYPE.to_string()),
        ("Region", REGION.to_string()),
        ("ResourceOwningAccountId", ACCOUNT_ID.to_string()),
    ] {
        let got = member(host, name);
        assert_eq!(got, want, "case Dedicated Host: expected {name} {want:?}, got {got:?}");
    }
}

/// A resource its owner no longer holds leaves the inventory.
#[tokio::test]
async fn a_terminated_resource_leaves_the_inventory() {
    let fleet = Fleet::new();
    let row = &IMAGES[0];
    let image_id = fleet.publish_image(row);
    let instances = fleet.launch(&image_id, row.instance_type, 2).await;
    let reported = fleet.reported_ids(&whole_inventory()).await;
    for id in &instances {
        assert!(
            reported.contains(id),
            "case launched: expected {id} in {reported:?}"
        );
    }

    fleet.terminate(&instances[0]).await;
    // EC2 carries the instance to `terminated` at an instant its own clock owes; the test
    // waits for that CONDITION rather than for a span, under a generous deadline.
    let deadline = Instant::now() + EC2_BUDGET;
    loop {
        let reported = fleet.reported_ids(&whole_inventory()).await;
        if !reported.contains(&instances[0]) {
            assert!(
                reported.contains(&instances[1]),
                "case terminated: expected the surviving {} in {reported:?}",
                instances[1]
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case terminated: expected {} to leave the inventory, still in {reported:?}",
            instances[0]
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The page size the request asks for is served when it is inside the range this
/// operation pages in, and refused outside it — in the one sentence this service states a
/// page size refusal in.
#[tokio::test]
async fn a_page_size_outside_the_range_is_refused() {
    let fleet = Fleet::new();
    let row = &IMAGES[0];
    let image_id = fleet.publish_image(row);
    let launched = fleet.launch(&image_id, row.instance_type, 3).await;

    let rows: &[(i32, bool)] = &[
        (MIN_PAGE_SIZE - 1, false),
        (MIN_PAGE_SIZE, true),
        (2, true),
        (MAX_PAGE_SIZE, true),
        (MAX_PAGE_SIZE + 1, false),
        (100, false),
        (-1, false),
    ];
    for (max_results, accepted) in rows {
        let (status, reply) = fleet.inventory(&json!({ "MaxResults": max_results })).await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case MaxResults {max_results}: expected a page, got {reply}"
            );
            let reported = reply
                .get("ResourceInventoryList")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default();
            let expected = launched
                .len()
                .min(usize::try_from(*max_results).expect("a positive page size"));
            assert_eq!(
                reported, expected,
                "case MaxResults {max_results}: expected {expected} entries, got {reported}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case MaxResults {max_results}: expected a refusal, got {reply}"
        );
        let code = error_code(&reply);
        assert_eq!(
            code, "InvalidParameterValueException",
            "case MaxResults {max_results}: expected InvalidParameterValueException, got {code}"
        );
        let stated = message(&reply);
        assert_eq!(
            stated,
            format!(
                "Invalid parameter value. Valid range is from {MIN_PAGE_SIZE} to \
                 {MAX_PAGE_SIZE} for MaxResults"
            ),
            "case MaxResults {max_results}: unexpected message {stated:?}"
        );
    }

    // A request that names no page size is served the whole fleet, which is smaller than
    // the ceiling.
    let reported = fleet.reported_ids(&json!({})).await;
    assert_eq!(
        reported.len(),
        launched.len(),
        "case no MaxResults: expected the whole inventory, got {reported:?}"
    );
}

/// A paged walk reports every resource exactly once, in one stable order, and a token
/// issued under another scope names no position.
#[tokio::test]
async fn a_paged_walk_reports_every_resource_once() {
    let fleet = Fleet::new();
    let row = &IMAGES[0];
    let image_id = fleet.publish_image(row);
    let mut launched = fleet.launch(&image_id, row.instance_type, 5).await;
    launched.sort();

    for page_size in [1, 2, 5] {
        let mut walked: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        let mut ended = false;
        // Two pages more than the walk can need, so a cursor that failed to advance is a
        // failed assertion rather than a hanging test.
        for _ in 0..=launched.len() + 1 {
            let mut request = json!({ "MaxResults": page_size });
            if let Some(token) = &next {
                request["NextToken"] = json!(token);
            }
            let (status, page) = fleet.inventory(&request).await;
            assert_eq!(
                status, 200,
                "case page size {page_size}: expected a page, got {page}"
            );
            let ids: Vec<String> = page
                .get("ResourceInventoryList")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case page size {page_size}: no list in {page}"))
                .iter()
                .map(|entry| member(entry, "ResourceId"))
                .collect();
            assert!(
                ids.len() <= page_size,
                "case page size {page_size}: expected at most {page_size} entries, got {ids:?}"
            );
            let reported = ids.len();
            walked.extend(ids);
            // Every successful page hands back the position the walk reached, whether or
            // not any resource is left; the walk ends at a page shorter than the size it
            // asked for.
            next = page
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            assert!(
                next.is_some(),
                "case page size {page_size}: expected the walk's position, got {page}"
            );
            if reported < page_size {
                ended = true;
                break;
            }
        }
        assert!(
            ended,
            "case page size {page_size}: expected the walk to end at a short page, it walked \
             {walked:?}"
        );
        assert_eq!(
            walked, launched,
            "case page size {page_size}: expected every resource once, got {walked:?}"
        );
    }

    // A token this operation issued for one scope names no position under another.
    let (_, first) = fleet.inventory(&json!({ "MaxResults": 1 })).await;
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .expect("a walk of five resources at one per page offers a continuation")
        .to_string();
    let (status, reply) = fleet
        .inventory(&json!({
            "MaxResults": 1,
            "NextToken": token,
            "Filters": [filter("resource_id", "NOT_EQUALS", "i-00000000000000000")],
        }))
        .await;
    assert_eq!(status, 400, "case another scope: expected a refusal, got {reply}");
    let code = error_code(&reply);
    assert_eq!(
        code, "InvalidParameterValueException",
        "case another scope: expected InvalidParameterValueException, got {code}"
    );
}

/// Each documented filter scopes the inventory by the member it names, under the logical
/// operators its documentation states.
#[tokio::test]
async fn the_documented_filters_scope_the_inventory() {
    let (fleet, instances, host_id) = fleet_with_every_resource().await;
    let linux = instances[0].clone();
    let windows = instances[1].clone();
    let windows_sql = instances[2].clone();
    let everything = {
        let mut all = instances.clone();
        all.push(host_id.clone());
        all.sort();
        all
    };
    let without_linux: Vec<String> = everything
        .iter()
        .filter(|id| **id != linux)
        .cloned()
        .collect();
    let windows_pair = {
        let mut pair = vec![windows.clone(), windows_sql.clone()];
        pair.sort();
        pair
    };

    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "resource_id EQUALS one instance",
            json!([filter("resource_id", "EQUALS", &linux)]),
            vec![linux.clone()],
        ),
        (
            "resource_id NOT_EQUALS one instance",
            json!([filter("resource_id", "NOT_EQUALS", &linux)]),
            without_linux.clone(),
        ),
        (
            "platform EQUALS the Windows billing platform",
            json!([filter("platform", "EQUALS", "Windows")]),
            vec![windows.clone()],
        ),
        (
            "platform BEGINS_WITH Windows",
            json!([filter("platform", "BEGINS_WITH", "Windows")]),
            windows_pair.clone(),
        ),
        (
            "account_id EQUALS the owning account",
            json!([filter("account_id", "EQUALS", ACCOUNT_ID)]),
            everything.clone(),
        ),
        (
            "account_id EQUALS another account",
            json!([filter("account_id", "EQUALS", "111111111111")]),
            Vec::new(),
        ),
        (
            "account_id NOT_EQUALS the owning account",
            json!([filter("account_id", "NOT_EQUALS", ACCOUNT_ID)]),
            Vec::new(),
        ),
        (
            "license_included EQUALS the operating system's license",
            json!([filter(
                "license_included",
                "EQUALS",
                "windows-server-datacenter"
            )]),
            windows_pair.clone(),
        ),
        (
            "license_included EQUALS the database's license",
            json!([filter("license_included", "EQUALS", "sql-server-enterprise")]),
            vec![windows_sql.clone()],
        ),
        (
            "license_included NOT_EQUALS the database's license",
            json!([filter(
                "license_included",
                "NOT_EQUALS",
                "sql-server-enterprise"
            )]),
            everything
                .iter()
                .filter(|id| **id != windows_sql)
                .cloned()
                .collect(),
        ),
        (
            "tag:<key> EQUALS the value the tagged instance holds",
            json!([filter(&format!("tag:{TAG_KEY}"), "EQUALS", TAG_VALUE)]),
            vec![linux.clone()],
        ),
        (
            "tag:<key> EQUALS another value",
            json!([filter(&format!("tag:{TAG_KEY}"), "EQUALS", "somebody-else")]),
            Vec::new(),
        ),
        (
            "two filters, which scope together",
            json!([
                filter("platform", "BEGINS_WITH", "Windows"),
                filter("license_included", "EQUALS", "sql-server-enterprise"),
            ]),
            vec![windows_sql.clone()],
        ),
        (
            // Nothing in this emulator gathers the applications a resource runs, so a
            // filter on one selects no resource — never every resource.
            "application_name EQUALS an application",
            json!([filter("application_name", "EQUALS", "SQLServer")]),
            Vec::new(),
        ),
    ];

    for (case, filters, expected) in rows {
        let mut reported = fleet
            .reported_ids(&json!({ "MaxResults": MAX_PAGE_SIZE, "Filters": filters }))
            .await;
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
    }

    // The licenses each image's instance is selected by are the ones its billing platform
    // includes, whichever row it is.
    for (row, instance_id) in IMAGES.iter().zip(&instances) {
        for license in row.licenses_included {
            let reported = fleet
                .reported_ids(&json!({
                    "MaxResults": MAX_PAGE_SIZE,
                    "Filters": [filter("license_included", "EQUALS", license)],
                }))
                .await;
            assert!(
                reported.contains(instance_id),
                "case {} includes {license}: expected {instance_id} in {reported:?}",
                row.case
            );
        }
    }
}

/// A filter this operation does not scope on, a condition outside a filter's documented
/// operator set, a value outside a filter's published catalog, a filter carrying no value
/// and more filters than the service accepts are each refused.
#[tokio::test]
async fn a_filter_the_operation_does_not_scope_on_is_refused() {
    let fleet = Fleet::new();
    let row = &IMAGES[0];
    let image_id = fleet.publish_image(row);
    fleet.launch(&image_id, row.instance_type, 1).await;

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a filter name the operation does not scope on",
            json!([filter("resource_type", "EQUALS", "EC2_INSTANCE")]),
            "InvalidParameterValueException",
        ),
        (
            "a tag filter naming no key",
            json!([filter("tag:", "EQUALS", TAG_VALUE)]),
            "InvalidParameterValueException",
        ),
        (
            "a condition outside the filter's operator set",
            json!([filter("resource_id", "CONTAINS", "i-0")]),
            "InvalidParameterValueException",
        ),
        (
            "BEGINS_WITH on a filter documented for EQUALS | NOT_EQUALS",
            json!([filter("account_id", "BEGINS_WITH", "0000")]),
            "InvalidParameterValueException",
        ),
        (
            "NOT_EQUALS on a filter documented for EQUALS | BEGINS_WITH",
            json!([filter("platform", "NOT_EQUALS", "Windows")]),
            "InvalidParameterValueException",
        ),
        (
            "a license_included value outside the published catalog",
            json!([filter("license_included", "EQUALS", "sql-server-express")]),
            "InvalidParameterValueException",
        ),
        (
            "a filter carrying no value",
            json!([{ "Name": "resource_id", "Condition": "EQUALS" }]),
            "InvalidParameterValueException",
        ),
        (
            "more filters than the service accepts",
            Value::Array(
                (0..9)
                    .map(|index| filter("resource_id", "NOT_EQUALS", &format!("i-{index}")))
                    .collect(),
            ),
            "FilterLimitExceededException",
        ),
    ];

    for (case, filters, expected) in rows {
        let (status, reply) = fleet
            .inventory(&json!({ "Filters": filters }))
            .await;
        assert_eq!(status, 400, "case {case}: expected a refusal, got {reply}");
        let code = error_code(&reply);
        assert_eq!(
            code, expected,
            "case {case}: expected {expected}, got {code} ({reply})"
        );
    }
}

/// With no service answering for the resources this inventory reports, nothing at all is
/// known about the account's inventory, so the read is the modelled failed dependency —
/// never an empty page, which would read as "the account holds nothing".
#[tokio::test]
async fn an_inventory_no_owner_answers_for_is_a_failed_dependency() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    // This service alone: no owner of inventoried resources is mounted beside it.
    router.register_service(EmulatedService::new(Arc::clone(&engine)));

    // Both a plain read and one carrying a page size the operation accepts: the dependency
    // is missing whatever a servable request asks for.
    for request in [json!({}), json!({ "MaxResults": MAX_PAGE_SIZE })] {
        let (status, reply) = call(&router, OPERATION, &request).await;
        assert_eq!(
            status, 424,
            "case {request}: expected the modelled failed dependency, got {reply}"
        );
        let code = error_code(&reply);
        assert_eq!(
            code, "FailedDependencyException",
            "case {request}: expected FailedDependencyException, got {code}"
        );
        let stated = message(&reply);
        assert_eq!(
            stated, "A dependency required to run the API is missing.",
            "case {request}: unexpected message {stated:?}"
        );
    }

    // A request the operation refuses is still refused for its own reason, before any
    // owner is asked anything.
    let (status, reply) = call(
        &router,
        OPERATION,
        &json!({ "MaxResults": MAX_PAGE_SIZE + 1 }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a page size outside the range: expected a refusal, got {reply}"
    );
    let code = error_code(&reply);
    assert_eq!(
        code, "InvalidParameterValueException",
        "case a page size outside the range: expected InvalidParameterValueException, got {code}"
    );
}

/// Every successful read names the position its walk reached, whatever page it served.
///
/// The token is this read's CURSOR rather than a flag that more resources remain, so the
/// rows span the inventory's size against the page asked for — nothing at all, fewer
/// resources than a page, exactly a page, more than a page — a request that names no page
/// size, and a scope that selects no resource. In every one of them the answer carries a
/// `NextToken`, and presenting it reports only what the page it came with did not.
#[tokio::test]
async fn every_successful_page_names_the_walks_position() {
    let rows: Vec<(&str, i32, Value)> = vec![
        ("an inventory that holds nothing", 0, json!({})),
        (
            "an inventory that holds nothing, under a page size",
            0,
            json!({ "MaxResults": MAX_PAGE_SIZE }),
        ),
        ("a page bounded below the inventory", 3, json!({ "MaxResults": 2 })),
        (
            "a page exactly the size of the inventory",
            3,
            json!({ "MaxResults": 3 }),
        ),
        (
            "a page above the inventory",
            3,
            json!({ "MaxResults": MAX_PAGE_SIZE }),
        ),
        ("no page size at all", 3, json!({})),
        (
            "a scope that selects no resource",
            3,
            json!({ "Filters": [filter("resource_id", "EQUALS", "i-00000000000000000")] }),
        ),
    ];

    for (case, fleet_size, request) in rows {
        let fleet = Fleet::new();
        let row = &IMAGES[0];
        let image_id = fleet.publish_image(row);
        if fleet_size > 0 {
            fleet.launch(&image_id, row.instance_type, fleet_size).await;
        }

        let (status, page) = fleet.inventory(&request).await;
        assert_eq!(status, 200, "case {case}: expected a page, got {page}");
        let position = page
            .get("NextToken")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !position.is_empty(),
            "case {case}: expected the walk's position, got {page}"
        );
        let reported = page_ids(case, &page);

        // The position is one this read resumes from: the page after it reports what the
        // first page did not, and never a resource the first page already reported.
        let mut resumed = request.clone();
        resumed["NextToken"] = json!(position);
        let (status, after) = fleet.inventory(&resumed).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the page after the position, got {after}"
        );
        for id in page_ids(case, &after) {
            assert!(
                !reported.contains(&id),
                "case {case}: expected the resumed page to report nothing of {reported:?}, got {id}"
            );
        }
        assert!(
            after
                .get("NextToken")
                .and_then(Value::as_str)
                .is_some_and(|token| !token.is_empty()),
            "case {case}: expected the resumed page to name its position too, got {after}"
        );
    }
}

/// A filter name this operation does not scope on is refused in the one sentence this
/// service states an unsupported filter key in, which names the rejected filter and
/// nothing else.
///
/// The rows span the name: one no list of this service scopes on, a documented name in
/// another case, a name documented for another member of the record, a tag filter naming
/// no key, and the empty name.
#[tokio::test]
async fn an_unsupported_filter_name_is_refused_as_an_invalid_filter_key() {
    let fleet = Fleet::new();
    let row = &IMAGES[0];
    let image_id = fleet.publish_image(row);
    fleet.launch(&image_id, row.instance_type, 1).await;

    for name in [
        "bogus_name",
        "Account_Id",
        "ACCOUNT_ID",
        "resource_type",
        "tag:",
        "",
    ] {
        let (status, reply) = fleet
            .inventory(&json!({ "Filters": [filter(name, "EQUALS", "anything")] }))
            .await;
        assert_eq!(
            status, 400,
            "case a filter named {name:?}: expected a refusal, got {reply}"
        );
        let code = error_code(&reply);
        assert_eq!(
            code, "InvalidParameterValueException",
            "case a filter named {name:?}: expected InvalidParameterValueException, got {code}"
        );
        let stated = message(&reply);
        assert_eq!(
            stated,
            format!("Invalid filter key: {name}"),
            "case a filter named {name:?}: unexpected message {stated:?}"
        );
    }
}

/// The resource ids one page reports, in the order it reports them.
fn page_ids(case: &str, page: &Value) -> Vec<String> {
    page.get("ResourceInventoryList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: expected a ResourceInventoryList in {page}"))
        .iter()
        .map(|entry| member(entry, "ResourceId"))
        .collect()
}
