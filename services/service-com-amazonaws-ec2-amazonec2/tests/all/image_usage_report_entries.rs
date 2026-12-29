// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DescribeImageUsageReportEntries`, driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=DescribeImageUsageReportEntries`, answered with XML (README.md /
//! OPERATIONS.md "Wire protocol"). ec2Query is selected by the `ec2` signing name in the
//! request's SigV4 credential scope, so every call here carries one.
//!
//! Four rules are under test:
//!
//! 1. An entry is COMPUTED FROM THE STORE: for one report of an account, one entry per
//!    resource type of the report's scope that the account really uses the report's image
//!    for, whose `UsageCount` is "the number of times resources of this type reference this
//!    image in the account" — the instances launched from the image, and the launch templates
//!    naming it within the `version-depth` the report's scope carries. A resource created
//!    after the report is counted the next time the entries are read, so nothing here is an
//!    echo of the request.
//! 2. A report's entries are viewable only once the report is `available`: "`pending` - The
//!    report is being created and not available to view" and "`error` - The report could not
//!    be created" (`ImageUsageReport$State`), and a report the account no longer holds has no
//!    entries at all.
//! 3. The set is NARROWED by the `ReportIds`, `ImageIds` and `Filters` the request names and
//!    cut into `MaxResults`-sized pages, resumed from the token the previous page answered.
//! 4. A member a request may get wrong is REFUSED with EC2's own code: a `ReportId` EC2 could
//!    never have issued (`InvalidImageUsageReportId.Malformed`, before any lookup), something
//!    that is not an AMI id, a token the service never issued, `DryRun`, and a filter name this
//!    operation documents none of — which AWS answers with the `InternalError` server fault its
//!    own contract unit (`ec2.op-contract-describe-image-usage-report-entries`) records, rather
//!    than with a parameter-class refusal. A well-formed id of either kind that names no record
//!    the account holds is not a refusal: both id members only NARROW what is reported.
//!
//! Every table row is a distinct input along what those rules generalise over — which
//! resource types a report was created over, which version depth, which accounts, which
//! state the report is in, which ids and filters narrow the read, and which page size — so no
//! single recorded call is the specification.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ec2::ops::types::{
    ImageUsageReport, ImageUsageResourceType, ImageUsageResourceTypeOption,
    RequestLaunchTemplateData,
};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, DEFAULT_IMAGE_USAGE_VERSION_DEPTH,
    IMAGE_USAGE_REPORT_ID_PREFIX, IMAGE_USAGE_REPORT_STATE_AVAILABLE,
    IMAGE_USAGE_REPORT_STATE_ERROR, IMAGE_USAGE_REPORT_STATE_PENDING,
    IMAGE_USAGE_RESOURCE_TYPE_INSTANCE, IMAGE_USAGE_RESOURCE_TYPE_LAUNCH_TEMPLATE,
    IMAGE_USAGE_VERSION_DEPTH_OPTION, ImageSpec, LaunchTemplateVersionRecord,
    system_time_to_date_time,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, filters, indexed, unescaped};

/// The Region every call here is signed for. Neither a usage report nor one of its entries
/// carries a Region member of its own, so the Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// An account that is not the one this emulator answers for, as a 12-digit account id: a
/// report narrowed to it alone covers none of this account's resources.
const OTHER_ACCOUNT: &str = "123456789012";

/// A report id shaped like one this account could hold, that nothing was ever stored under.
const UNKNOWN_REPORT_ID: &str = "imgusgrpt-0ffffffffffffffff";

/// A report id EC2 could never have issued: the all-zero suffix, which
/// `ec2::state::image_usage_report_id_is_well_formed` refuses outright.
const MALFORMED_REPORT_ID: &str = "imgusgrpt-00000000000000000";

/// An AMI id shaped like one the account could hold, that no report names.
const UNNAMED_IMAGE_ID: &str = "ami-0ffffffffffffffff";

/// Something that is not an AMI id at all.
const MALFORMED_IMAGE_ID: &str = "not-an-ami";

/// When the seeded reports were created, as epoch milliseconds, and the ISO 8601 UTC
/// rendering each one is reported and filtered by.
///
/// The second instant carries a millisecond fraction — the form
/// `DescribeImageUsageReportEntriesRequest$Filters` gives as its `creation-time` example — so
/// the two rows differ along whether the rendering has a fractional part at all.
const CREATED_AT_MILLIS: u64 = 1_767_225_600_000;
const CREATED_AT: &str = "2026-01-01T00:00:00Z";
/// That same instant as a RESPONSE reports it: EC2 writes every timestamp member in the fixed
/// millisecond form, so a whole second is reported with the `.000` group — while a caller may
/// send either spelling as a `creation-time` filter value.
const CREATED_AT_REPORTED: &str = "2026-01-01T00:00:00.000Z";
const LATE_CREATED_AT_MILLIS: u64 = 1_767_438_283_305;
const LATE_CREATED_AT: &str = "2026-01-03T11:04:43.305Z";

/// An instant far enough ahead that no seeded report expires while this suite runs:
/// 2100-01-01T00:00:00Z as epoch milliseconds.
const FAR_FUTURE_MILLIS: u64 = 4_102_444_800_000;

/// How long a poll waits for a clock-owed move before the case fails: generous, because the
/// condition is what is waited for rather than a span of time.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One form field.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One ec2Query call through the crate's shared harness.
async fn api(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `DescribeImageUsageReportEntries` call carrying `params`.
async fn describe_entries(
    router: &MultiServiceRouter,
    params: &[(String, String)],
) -> (u16, String) {
    api(router, "DescribeImageUsageReportEntries", params).await
}

/// The account every resource this emulator holds belongs to, which is the account an entry
/// can report usage for.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// One reported entry: every member the modelled `ImageUsageReportEntry` carries.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    report_id: String,
    account_id: String,
    resource_type: String,
    usage_count: i64,
    image_id: String,
    report_creation_time: String,
}

/// Every entry a response body carries, sorted so a set can be compared.
///
/// An entry is the element that carries a `usageCount` child — the one member only an entry
/// has — read through the XML parser, so a member of the ENVELOPE is never confused with one
/// nested inside an entry.
fn reported_entries(case: &str, body: &str) -> Vec<Entry> {
    let document = super::wire::document(case, body);
    let mut found: Vec<Entry> = document
        .descendants()
        .filter(|node| {
            node.is_element()
                && node
                    .children()
                    .any(|child| child.is_element() && child.has_tag_name("usageCount"))
        })
        .map(|node| {
            let text = |name: &str| super::wire::child_text(node, name).unwrap_or_default();
            Entry {
                report_id: text("reportId"),
                account_id: text("accountId"),
                resource_type: text("resourceType"),
                usage_count: text("usageCount").parse().unwrap_or_else(|_| {
                    panic!(
                        "case {case:?}: usageCount must be a number, got {:?}",
                        text("usageCount")
                    )
                }),
                image_id: text("imageId"),
                report_creation_time: text("reportCreationTime"),
            }
        })
        .collect();
    found.sort();
    found
}

/// The entries of a successful call, sorted.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> Vec<Entry> {
    let (status, body) = describe_entries(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    reported_entries(case, &body)
}

/// The `(resource type, usage count)` pairs of a successful call, in reported order of the
/// sorted set — what the usage table compares, the other members being pinned once by
/// [`an_entry_carries_every_member_the_model_gives_it`].
async fn described_usage(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> Vec<(String, i64)> {
    described(router, case, params)
        .await
        .into_iter()
        .map(|entry| (entry.resource_type, entry.usage_count))
        .collect()
}

/// Launch `count` instances from `image_id` and answer their ids.
async fn run_instances(router: &MultiServiceRouter, image_id: &str, count: usize) -> Vec<String> {
    let (status, body) = api(
        router,
        "RunInstances",
        &[
            param("ImageId", image_id),
            param("MinCount", &count.to_string()),
            param("MaxCount", &count.to_string()),
        ],
    )
    .await;
    assert_eq!(status, 200, "RunInstances must succeed, got {status}: {body}");
    let ids = elements(&body, "instanceId");
    assert_eq!(
        ids.len(),
        count,
        "RunInstances must report {count} instances, got {ids:?}"
    );
    ids
}

/// Create a launch template whose first version names `image_id`, and answer its id.
async fn create_launch_template(
    router: &MultiServiceRouter,
    name: &str,
    image_id: &str,
) -> String {
    let (status, body) = api(
        router,
        "CreateLaunchTemplate",
        &[
            param("LaunchTemplateName", name),
            param("LaunchTemplateData.ImageId", image_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplate must succeed, got {status}: {body}"
    );
    element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("the create must report a launch template id: {body}"))
}

/// Give `template_id` one more version, naming `image_id`.
///
/// `CreateLaunchTemplateVersion` is still a scaffold (its own stub issue), so the version is
/// written into the store the way the create path writes one — which is what the
/// `version-depth` of a report's scope can only be observed against, a template needing
/// several versions for a depth to narrow anything.
fn seed_version(
    engine: &engine::InMemoryEngine,
    template_id: &str,
    version_number: i64,
    image_id: &str,
) {
    let state = engine.state::<Ec2State>();
    let mut store = state.lock();
    let record = store
        .launch_templates
        .get_mut(template_id)
        .unwrap_or_else(|| panic!("{template_id} must be stored"));
    record.versions.insert(
        version_number,
        LaunchTemplateVersionRecord {
            version_number,
            version_description: None,
            create_time: SystemTime::now(),
            created_by: account().to_string(),
            default_version: false,
            data: RequestLaunchTemplateData {
                image_id: Some(image_id.to_string()),
                ..RequestLaunchTemplateData::default()
            },
        },
    );
    record.template.latest_version_number = Some(version_number);
}

/// One resource type of a report's scope, as a row names it: the type and the `version-depth`
/// it was created with, if any.
type ScopedType = (&'static str, Option<u32>);

/// One resource type of a report's scope, as the store holds it.
fn scoped_type((name, depth): &ScopedType) -> ImageUsageResourceType {
    ImageUsageResourceType {
        resource_type: Some((*name).to_string()),
        resource_type_options: depth.map(|depth| {
            vec![ImageUsageResourceTypeOption {
                option_name: Some(IMAGE_USAGE_VERSION_DEPTH_OPTION.to_string()),
                option_values: Some(vec![depth.to_string()]),
            }]
        }),
    }
}

/// An instant from epoch milliseconds, which is the precision `MillisecondDateTime` — the type
/// `ImageUsageReportEntry$ReportCreationTime` targets — carries.
fn instant(millis: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(millis)
}

/// Write one report into the store the way `CreateImageUsageReport` would, in the `state` and
/// with the scope the row names, and answer the id it was given.
///
/// Seeded rather than created through the API so a row can hold a report in each of the three
/// states `ImageUsageReport$State` documents and at a chosen creation instant;
/// [`a_created_report_reports_the_usage_of_the_store_once_it_is_available`] drives the create
/// path itself.
fn seed_report(
    engine: &engine::InMemoryEngine,
    image_id: &str,
    types: &[ScopedType],
    accounts: &[&str],
    state: &'static str,
    created_at_millis: u64,
) -> String {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let report_id = guard.next_id(IMAGE_USAGE_REPORT_ID_PREFIX);
    guard.image_usage_reports.insert(
        report_id.clone(),
        ImageUsageReport {
            image_id: Some(image_id.to_string()),
            report_id: Some(report_id.clone()),
            resource_types: Some(types.iter().map(scoped_type).collect()),
            account_ids: Some(accounts.iter().map(|id| (*id).to_string()).collect()),
            state: Some(state.to_string()),
            state_reason: (state == IMAGE_USAGE_REPORT_STATE_ERROR)
                .then(|| "The report could not be created".to_string()),
            creation_time: Some(system_time_to_date_time(instant(created_at_millis))),
            expiration_time: Some(system_time_to_date_time(instant(FAR_FUTURE_MILLIS))),
            tags: Some(Vec::new()),
        },
    );
    report_id
}

/// The store every table below reads the entries of, as the API that mints each resource
/// built it.
struct Fixture {
    router: MultiServiceRouter,
    engine: std::sync::Arc<engine::InMemoryEngine>,
    /// The image three instances were launched from, and the only version of one launch
    /// template names.
    image_a: String,
    /// The image one instance was launched from, and the OLDER of two versions of a second
    /// template names — so a `version-depth` of 1 reaches past it and a depth of 2 does not.
    image_b: String,
    /// The image the NEWEST version of that second template names, which no instance uses.
    image_top: String,
    /// An image nothing in the store references at all.
    image_idle: String,
}

impl Fixture {
    /// Build the store, with the instances and launch templates every row counts.
    async fn new() -> Self {
        let (router, engine) = super::ec2_query::emulator();
        let (image_a, image_b, image_top, image_idle) = {
            let store = engine.state::<Ec2State>();
            let mut guard = store.lock();
            let mut image = |name: &str| {
                guard.insert_image(ImageSpec {
                    name: name.to_string(),
                    ..ImageSpec::default()
                })
            };
            let a = image("usage-entries-a");
            let b = image("usage-entries-b");
            let top = image("usage-entries-top");
            let idle = image("usage-entries-idle");
            (a, b, top, idle)
        };

        run_instances(&router, &image_a, 3).await;
        run_instances(&router, &image_b, 1).await;
        create_launch_template(&router, "usage-entries-single", &image_a).await;
        let history = create_launch_template(&router, "usage-entries-history", &image_b).await;
        seed_version(&engine, &history, 2, &image_top);

        Self {
            router,
            engine,
            image_a,
            image_b,
            image_top,
            image_idle,
        }
    }

    /// Seed one report over `image_id` and answer its id.
    fn report(
        &self,
        image_id: &str,
        types: &[ScopedType],
        accounts: &[&str],
        state: &'static str,
    ) -> String {
        seed_report(
            &self.engine,
            image_id,
            types,
            accounts,
            state,
            CREATED_AT_MILLIS,
        )
    }
}

/// The two resource types a report may be created over, as the state module names them from
/// `ImageUsageResourceTypeRequest$ResourceType`'s own documentation.
const TYPE_INSTANCE: &str = IMAGE_USAGE_RESOURCE_TYPE_INSTANCE;
const TYPE_LAUNCH_TEMPLATE: &str = IMAGE_USAGE_RESOURCE_TYPE_LAUNCH_TEMPLATE;

/// One row of the usage table: the case, the report's scope, and the
/// `(resource type, usage count)` pairs its entries must report.
struct UsageRow {
    case: &'static str,
    image_id: String,
    types: Vec<ScopedType>,
    accounts: Vec<&'static str>,
    state: &'static str,
    expected: Vec<(&'static str, i64)>,
}

/// The rows the usage table is written against: they differ along which resource types the
/// report was created over, how many, which `version-depth` the launch-template type carries
/// (inside and outside the distance the image sits at, and the documented default), which
/// accounts the report names, which image it reports on, and which state it is in.
fn usage_rows(fixture: &Fixture) -> Vec<UsageRow> {
    vec![
        UsageRow {
            case: "instances of the image",
            image_id: fixture.image_a.clone(),
            types: vec![(TYPE_INSTANCE, None)],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: vec![(TYPE_INSTANCE, 3)],
        },
        UsageRow {
            case: "both types of the image",
            image_id: fixture.image_a.clone(),
            types: vec![
                (TYPE_INSTANCE, None),
                (TYPE_LAUNCH_TEMPLATE, Some(DEFAULT_IMAGE_USAGE_VERSION_DEPTH)),
            ],
            accounts: vec![account()],
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: vec![(TYPE_INSTANCE, 3), (TYPE_LAUNCH_TEMPLATE, 1)],
        },
        UsageRow {
            case: "a depth that stops at the newest version",
            image_id: fixture.image_b.clone(),
            types: vec![(TYPE_LAUNCH_TEMPLATE, Some(1))],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: Vec::new(),
        },
        UsageRow {
            case: "a depth that reaches the older version",
            image_id: fixture.image_b.clone(),
            types: vec![(TYPE_LAUNCH_TEMPLATE, Some(2))],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: vec![(TYPE_LAUNCH_TEMPLATE, 1)],
        },
        UsageRow {
            case: "one instance of another image",
            image_id: fixture.image_b.clone(),
            types: vec![(TYPE_INSTANCE, None)],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: vec![(TYPE_INSTANCE, 1)],
        },
        UsageRow {
            case: "the newest version at the smallest depth",
            image_id: fixture.image_top.clone(),
            types: vec![(TYPE_LAUNCH_TEMPLATE, Some(1))],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: vec![(TYPE_LAUNCH_TEMPLATE, 1)],
        },
        UsageRow {
            case: "an image nothing references",
            image_id: fixture.image_idle.clone(),
            types: vec![(TYPE_INSTANCE, None), (TYPE_LAUNCH_TEMPLATE, None)],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: Vec::new(),
        },
        UsageRow {
            case: "a report scoped to another account only",
            image_id: fixture.image_a.clone(),
            types: vec![(TYPE_INSTANCE, None)],
            accounts: vec![OTHER_ACCOUNT],
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: Vec::new(),
        },
        UsageRow {
            case: "a report scoped to several accounts including this one",
            image_id: fixture.image_a.clone(),
            types: vec![(TYPE_INSTANCE, None)],
            accounts: vec![OTHER_ACCOUNT, account()],
            state: IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            expected: vec![(TYPE_INSTANCE, 3)],
        },
        UsageRow {
            case: "a report still being created",
            image_id: fixture.image_a.clone(),
            types: vec![(TYPE_INSTANCE, None)],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_PENDING,
            expected: Vec::new(),
        },
        UsageRow {
            case: "a report that could not be created",
            image_id: fixture.image_a.clone(),
            types: vec![(TYPE_INSTANCE, None)],
            accounts: Vec::new(),
            state: IMAGE_USAGE_REPORT_STATE_ERROR,
            expected: Vec::new(),
        },
    ]
}

// ---------------------------------------------------------------------------
// The store is what is counted
// ---------------------------------------------------------------------------

/// A fresh account holds no report, so the operation answers HTTP 200 with an empty set and no
/// token rather than refusing the call.
#[tokio::test]
async fn a_fresh_account_reports_no_entry() {
    let (router, _engine) = super::ec2_query::emulator();

    let (status, body) = describe_entries(&router, &[]).await;
    assert_eq!(
        status, 200,
        "fresh account: expected HTTP 200, got {status} with body {body}"
    );
    assert!(
        reported_entries("fresh account", &body).is_empty(),
        "fresh account: expected no entry, got {body}"
    );
    assert!(
        elements(&body, "nextToken").is_empty(),
        "fresh account: nothing follows an empty set, so no token is due, got {body}"
    );
}

/// Each report's entries are the usage its own scope selects out of the store.
#[tokio::test]
async fn every_report_reports_the_usage_its_scope_selects() {
    let fixture = Fixture::new().await;

    for row in usage_rows(&fixture) {
        let report_id = fixture.report(&row.image_id, &row.types, &row.accounts, row.state);
        let reported = described_usage(
            &fixture.router,
            row.case,
            &indexed("ReportId", &[report_id.as_str()]),
        )
        .await;
        let expected: Vec<(String, i64)> = row
            .expected
            .iter()
            .map(|(name, count)| ((*name).to_string(), *count))
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?}, got {reported:?}",
            row.case
        );
    }
}

/// Every member the modelled `ImageUsageReportEntry` carries is computed from the report and
/// the store: the report's own id, image and creation instant, the account whose resources
/// were counted, the resource type counted, and the count.
#[tokio::test]
async fn an_entry_carries_every_member_the_model_gives_it() {
    let fixture = Fixture::new().await;
    let report_id = fixture.report(
        &fixture.image_a,
        &[(TYPE_INSTANCE, None)],
        &[],
        IMAGE_USAGE_REPORT_STATE_AVAILABLE,
    );

    let reported = described(
        &fixture.router,
        "every member",
        &indexed("ReportId", &[report_id.as_str()]),
    )
    .await;
    assert_eq!(
        reported,
        vec![Entry {
            report_id,
            account_id: account().to_string(),
            resource_type: TYPE_INSTANCE.to_string(),
            usage_count: 3,
            image_id: fixture.image_a.clone(),
            report_creation_time: CREATED_AT_REPORTED.to_string(),
        }],
        "every member: the entry must carry the report's own id, image and creation instant"
    );
}

/// The count is RECOUNTED off the store: a launch after the first read is counted by the
/// next one, and reading the entries changes nothing a later caller sees.
#[tokio::test]
async fn a_later_launch_is_counted_and_the_read_changes_nothing() {
    let fixture = Fixture::new().await;
    let report_id = fixture.report(
        &fixture.image_a,
        &[(TYPE_INSTANCE, None)],
        &[],
        IMAGE_USAGE_REPORT_STATE_AVAILABLE,
    );
    let params = indexed("ReportId", &[report_id.as_str()]);

    let before = described_usage(&fixture.router, "before the launch", &params).await;
    assert_eq!(
        before,
        vec![(TYPE_INSTANCE.to_string(), 3)],
        "before the launch: expected the three instances the store holds, got {before:?}"
    );

    run_instances(&fixture.router, &fixture.image_a, 2).await;
    let after = described_usage(&fixture.router, "after the launch", &params).await;
    assert_eq!(
        after,
        vec![(TYPE_INSTANCE.to_string(), 5)],
        "after the launch: two more instances reference the image, got {after:?}"
    );

    // Reading the entries changes nothing a later caller sees: the report is still held, in
    // the state it was in, and the count is the same as long as the store is.
    let again = described_usage(&fixture.router, "a second read", &params).await;
    assert_eq!(
        again, after,
        "a second read: a read must not change what the next one answers, got {again:?}"
    );
    let (status, body) = api(
        &fixture.router,
        "DescribeImageUsageReports",
        &indexed("ReportId", &[report_id.as_str()]),
    )
    .await;
    assert_eq!(status, 200, "the report must still be held, got {status}: {body}");
    assert_eq!(
        element(&body, "state").as_deref(),
        Some(IMAGE_USAGE_REPORT_STATE_AVAILABLE),
        "the report's state must be untouched by the entries read, got {body}"
    );
}

/// A report created through `CreateImageUsageReport` has no entries while it is `pending` and
/// reports the store's usage once the clock has made it `available`; deleting it takes its
/// entries with it.
#[tokio::test]
async fn a_created_report_reports_the_usage_of_the_store_once_it_is_available() {
    let fixture = Fixture::new().await;

    let (status, body) = api(
        &fixture.router,
        "CreateImageUsageReport",
        &[
            param("ImageId", &fixture.image_a),
            param("ResourceType.1.ResourceType", TYPE_INSTANCE),
        ],
    )
    .await;
    assert_eq!(status, 200, "the create must succeed, got {status}: {body}");
    let report_id =
        element(&body, "reportId").unwrap_or_else(|| panic!("the create must report an id: {body}"));
    let params = indexed("ReportId", &[report_id.as_str()]);

    let pending = described_usage(&fixture.router, "while pending", &params).await;
    assert!(
        pending.is_empty(),
        "while pending: a report being created is not available to view, got {pending:?}"
    );

    // Wait for the CONDITION the clock owes the report, not for a span of time.
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut reported = Vec::new();
    while Instant::now() < deadline {
        reported = described_usage(&fixture.router, "once available", &params).await;
        if !reported.is_empty() {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_eq!(
        reported,
        vec![(TYPE_INSTANCE.to_string(), 3)],
        "once available: expected the three instances the store holds, got {reported:?}"
    );

    let (status, body) = api(
        &fixture.router,
        "DeleteImageUsageReport",
        &[param("ReportId", &report_id)],
    )
    .await;
    assert_eq!(status, 200, "the delete must succeed, got {status}: {body}");
    let entries = described(&fixture.router, "after the delete", &[]).await;
    assert!(
        entries.is_empty(),
        "after the delete: a report the account no longer holds has no entries, got {entries:?}"
    );
}

// ---------------------------------------------------------------------------
// Narrowing, filtering and paging
// ---------------------------------------------------------------------------

/// One row of the narrowing table: the case, the positions of the seeded reports `ReportIds`
/// names, the image ids `ImageIds` names, and the seeded positions whose entries are due.
type NarrowingRow<'a> = (&'a str, Vec<usize>, Vec<String>, Vec<usize>);

/// One row of the filter table: the case, the `Filters` entries the request carries as
/// `(name, values)` pairs, and the seeded positions whose entries are due.
type FilterRow<'a> = (&'a str, Vec<(&'a str, Vec<&'a str>)>, Vec<usize>);

/// One row of the refusal table: the case, the parameters the call carries, and the HTTP
/// status and error code due.
type RefusalRow<'a> = (&'a str, Vec<(String, String)>, u16, &'a str);

/// The three reports the narrowing, filter and paging tables are written against: one per
/// image that is referenced, each with one resource type, so every one of them has exactly one
/// entry and a position in the table names an expected entry.
fn seeded_three(fixture: &Fixture) -> Vec<String> {
    vec![
        fixture.report(
            &fixture.image_a,
            &[(TYPE_INSTANCE, None)],
            &[],
            IMAGE_USAGE_REPORT_STATE_AVAILABLE,
        ),
        fixture.report(
            &fixture.image_b,
            &[(TYPE_INSTANCE, None)],
            &[],
            IMAGE_USAGE_REPORT_STATE_AVAILABLE,
        ),
        seed_report(
            &fixture.engine,
            &fixture.image_top,
            &[(TYPE_LAUNCH_TEMPLATE, Some(1))],
            &[],
            IMAGE_USAGE_REPORT_STATE_AVAILABLE,
            LATE_CREATED_AT_MILLIS,
        ),
    ]
}

/// The report ids at `positions`, as the expectation tables name them.
fn ids_at(seeded: &[String], positions: &[usize]) -> Vec<String> {
    positions
        .iter()
        .map(|position| seeded[*position].clone())
        .collect()
}

/// `ReportIds` names this operation's own resource and `ImageIds` only narrows, so the two
/// select the same entries from either side.
#[tokio::test]
async fn report_ids_and_image_ids_narrow_the_set() {
    let fixture = Fixture::new().await;
    let seeded = seeded_three(&fixture);

    let rows: Vec<NarrowingRow<'_>> = vec![
        ("no narrowing", Vec::new(), Vec::new(), vec![0, 1, 2]),
        (
            "one report id",
            vec![1],
            Vec::new(),
            vec![1],
        ),
        (
            "two report ids",
            vec![0, 2],
            Vec::new(),
            vec![0, 2],
        ),
        (
            "one image id",
            Vec::new(),
            vec![fixture.image_a.clone()],
            vec![0],
        ),
        (
            "two image ids",
            Vec::new(),
            vec![fixture.image_b.clone(), fixture.image_top.clone()],
            vec![1, 2],
        ),
        (
            "both, agreeing",
            vec![0, 1],
            vec![fixture.image_b.clone()],
            vec![1],
        ),
        (
            "both, disagreeing",
            vec![0],
            vec![fixture.image_b.clone()],
            Vec::new(),
        ),
        (
            "an image no report names",
            Vec::new(),
            vec![UNNAMED_IMAGE_ID.to_string()],
            Vec::new(),
        ),
    ];

    for (case, report_positions, image_ids, expected_positions) in rows {
        let named_reports = ids_at(&seeded, &report_positions);
        let mut params = indexed(
            "ReportId",
            &named_reports
                .iter()
                .map(String::as_str)
                .collect::<Vec<&str>>(),
        );
        params.extend(indexed(
            "ImageId",
            &image_ids.iter().map(String::as_str).collect::<Vec<&str>>(),
        ));
        let reported: Vec<String> = described(&fixture.router, case, &params)
            .await
            .into_iter()
            .map(|entry| entry.report_id)
            .collect();
        let expected = ids_at(&seeded, &expected_positions);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the entries of {expected:?}, got {reported:?}"
        );
    }
}

/// Every filter this operation documents selects on the entry's own members, with the
/// wildcard the `creation-time` filter documents, and several filters are ANDed.
#[tokio::test]
async fn the_documented_filters_select_entries() {
    let fixture = Fixture::new().await;
    let seeded = seeded_three(&fixture);

    let rows: Vec<FilterRow<'_>> = vec![
        (
            "the account that holds the resources",
            vec![("account-id", vec![account()])],
            vec![0, 1, 2],
        ),
        (
            "another account",
            vec![("account-id", vec![OTHER_ACCOUNT])],
            Vec::new(),
        ),
        (
            "either account",
            vec![("account-id", vec![OTHER_ACCOUNT, account()])],
            vec![0, 1, 2],
        ),
        (
            "one resource type",
            vec![("resource-type", vec![TYPE_INSTANCE])],
            vec![0, 1],
        ),
        (
            "the other resource type",
            vec![("resource-type", vec![TYPE_LAUNCH_TEMPLATE])],
            vec![2],
        ),
        (
            "the creation instant to the millisecond",
            vec![("creation-time", vec![LATE_CREATED_AT])],
            vec![2],
        ),
        (
            "the creation instant as the wire renders it",
            vec![("creation-time", vec![CREATED_AT])],
            vec![0, 1],
        ),
        (
            "a whole day by wildcard",
            vec![("creation-time", vec!["2026-01-03T*"])],
            vec![2],
        ),
        (
            "two filters, ANDed",
            vec![
                ("resource-type", vec![TYPE_INSTANCE]),
                ("creation-time", vec![CREATED_AT]),
            ],
            vec![0, 1],
        ),
        (
            "two filters that cannot hold together",
            vec![
                ("resource-type", vec![TYPE_LAUNCH_TEMPLATE]),
                ("creation-time", vec![CREATED_AT]),
            ],
            Vec::new(),
        ),
    ];

    for (case, entries, expected_positions) in rows {
        let as_slices: Vec<(&str, &[&str])> = entries
            .iter()
            .map(|(name, values)| (*name, values.as_slice()))
            .collect();
        let reported: Vec<String> = described(&fixture.router, case, &filters(&as_slices))
            .await
            .into_iter()
            .map(|entry| entry.report_id)
            .collect();
        let expected = ids_at(&seeded, &expected_positions);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the entries of {expected:?}, got {reported:?}"
        );
    }
}

/// A page carries at most `MaxResults` entries and the token resumes exactly where it stopped,
/// so paging the whole set one size at a time reports every entry once.
#[tokio::test]
async fn pages_are_cut_at_max_results_and_resumed_with_the_token() {
    let fixture = Fixture::new().await;
    let seeded = seeded_three(&fixture);
    let all: Vec<String> = described(&fixture.router, "every entry", &[])
        .await
        .into_iter()
        .map(|entry| entry.report_id)
        .collect();
    assert_eq!(
        all,
        seeded,
        "every entry: the three seeded reports each have one entry, got {all:?}"
    );

    for page_size in 1..=4usize {
        let case = format!("pages of {page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One page more than the whole set could ever need, so a service that answered a
        // token for the last page fails the case instead of looping forever.
        for _ in 0..=all.len() {
            let mut params = vec![param("MaxResults", &page_size.to_string())];
            if let Some(token) = &token {
                params.push(param("NextToken", token));
            }
            let (status, body) = describe_entries(&fixture.router, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            let page = reported_entries(&case, &body);
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page carries at most {page_size} entries, got {}",
                page.len()
            );
            seen.extend(page.into_iter().map(|entry| entry.report_id));
            token = element(&body, "nextToken");
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: the last page of {} entries must carry no token",
            all.len()
        );
        assert_eq!(
            seen, all,
            "case {case:?}: paging must report every entry exactly once, got {seen:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// A member a request may get wrong is refused with EC2's own code, and a `DryRun` of a
/// request that would have succeeded is refused as a dry run.
#[tokio::test]
async fn a_member_a_request_may_get_wrong_is_refused() {
    let fixture = Fixture::new().await;
    let held = fixture.report(
        &fixture.image_a,
        &[(TYPE_INSTANCE, None)],
        &[],
        IMAGE_USAGE_REPORT_STATE_AVAILABLE,
    );

    let rows: Vec<RefusalRow<'_>> = vec![
        (
            "a report id EC2 could never have issued",
            indexed("ReportId", &[MALFORMED_REPORT_ID]),
            400,
            "InvalidImageUsageReportId.Malformed",
        ),
        (
            "something that is not an AMI id",
            indexed("ImageId", &[MALFORMED_IMAGE_ID]),
            400,
            "InvalidAMIID.Malformed",
        ),
        (
            "a filter this operation does not document",
            filters(&[("state", &["available"])]),
            500,
            "InternalError",
        ),
        (
            "a tag filter, which this operation documents none of",
            filters(&[("tag:Owner", &["TeamA"])]),
            500,
            "InternalError",
        ),
        (
            "a token the service never issued",
            vec![param("NextToken", "not-a-token")],
            400,
            "InvalidPaginationToken",
        ),
        (
            "a dry run of a request that would have succeeded",
            vec![param("DryRun", "true")],
            412,
            "DryRunOperation",
        ),
    ];

    for (case, params, status_due, code_due) in rows {
        let (status, body) = describe_entries(&fixture.router, &params).await;
        assert_eq!(
            status, status_due,
            "case {case:?}: expected HTTP {status_due}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            code_due,
            "case {case:?}: expected {code_due}, got {}",
            unescaped(&body)
        );
    }

    // `ReportIds` only NARROWS, so an id the account holds no report for selects no entry
    // instead of refusing — alone and beside an id that does resolve.
    for (case, params, expected) in [
        (
            "a report id the account holds no report for",
            indexed("ReportId", &[UNKNOWN_REPORT_ID]),
            Vec::new(),
        ),
        (
            "a held report named beside an unknown one",
            indexed("ReportId", &[held.as_str(), UNKNOWN_REPORT_ID]),
            vec![(TYPE_INSTANCE.to_string(), 3)],
        ),
    ] {
        let reported = described_usage(&fixture.router, case, &params).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }

    // Nothing a refusal touched: the report is still held and still reports its entry.
    let reported = described_usage(
        &fixture.router,
        "after the refusals",
        &indexed("ReportId", &[held.as_str()]),
    )
    .await;
    assert_eq!(
        reported,
        vec![(TYPE_INSTANCE.to_string(), 3)],
        "after the refusals: the store is untouched, got {reported:?}"
    );
}
