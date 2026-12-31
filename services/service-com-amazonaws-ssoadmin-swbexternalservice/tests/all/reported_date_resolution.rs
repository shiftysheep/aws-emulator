// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every `Date` member this service reports is rendered at, over the
//! `awsJson1_1` wire.
//!
//! THE RULE: this service carries its timestamps as epoch SECONDS and renders them to the
//! MILLISECOND, so every `Date`-typed member of every response carries at most three
//! fractional digits — whatever finer resolution the clock behind the stored instant had —
//! and the instant it reports is that stored instant with the fraction below a millisecond
//! dropped rather than rounded, so a reported instant is never later than the record's.
//!
//! The rule is about the RENDERING, not the clock: the records keep the instant the call that
//! stamped them read (`created_date_resolution_instant.rs` pins that write-side rule, and
//! `instance_single_instant_read.rs` that one response reports the state owed at one
//! moment), and this suite reads what a response renders for it.
//!
//! The rows span what the rule generalises over:
//!
//! * every operation of this service that reports a `Date` — the instance reads
//!   (`CreatedDate`, and the `AddedDate` of each Region, on both the flat members and the
//!   `Instance` envelope), the Region reads, the application reads (on both the flat members
//!   and the `Application` envelope), the permission-set reads, and the `CreatedDate` of each
//!   operation status this service records;
//! * the sub-second fraction of the stored instant: none at all, a whole millisecond, and
//!   fractions under, over and just below a millisecond, which a row drives by storing the
//!   instant rather than by waiting for a clock to land on one.
//!
//! Every call goes through `MultiServiceRouter::dispatch`; the harness is the one
//! `ssoadmin_permission_sets.rs` owns. Where a row has to put a known fraction into a stored
//! instant it writes that instant through the store the handlers read, and everything it then
//! asserts goes over the wire.

use std::sync::Arc;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use crate::ssoadmin_permission_sets::{
    organization_engine, router_over, served_in_region, with_store, TEST_REGION,
};

/// The one published provider a customer managed application is created under.
///
/// SOURCE: `state::BUILT_IN_APPLICATION_PROVIDERS`, the catalogue `ListApplicationProviders`
/// publishes over the wire.
const PROVIDER_CUSTOM: &str = "arn:aws:sso::aws:applicationProvider/custom";

/// The `TargetId` the assignment rows name (`AccountId`: `^\d{12}$`).
const ACCOUNT_ID: &str = "123456789012";

/// The `PrincipalId` the assignment rows name, in the bare-GUID form the modelled pattern
/// admits.
const PRINCIPAL_ID: &str = "f81d4fae-7dec-11d0-a765-00a0c91e6bf6";

/// The members this service types as a `Date`, by the wire name they travel under.
///
/// SOURCE: every member targeting `com.amazonaws.ssoadmin#Date` in
/// `smithy_query(query="shape",shape="InstanceMetadata,RegionMetadata,Application,PermissionSet,AccountAssignmentOperationStatus,PermissionSetProvisioningStatus")`
/// — `CreatedDate` on each dated record and `AddedDate` on a Region.
const DATE_MEMBERS: [&str; 2] = ["CreatedDate", "AddedDate"];

/// How many fractional digits a rendered epoch-seconds timestamp may carry: AWS renders this
/// service's `Date` to the millisecond.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// Every `Date`-typed member a response carries, as `(json path, value)` pairs, found
/// wherever it sits in the document — a flat member, an envelope, or an element of a list.
fn dated_members(path: &str, value: &Value) -> Vec<(String, Value)> {
    let mut found = Vec::new();
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let child = format!("{path}.{name}");
                if DATE_MEMBERS.contains(&name.as_str()) {
                    found.push((child, member.clone()));
                } else {
                    found.extend(dated_members(&child, member));
                }
            }
        }
        Value::Array(elements) => {
            for (index, element) in elements.iter().enumerate() {
                found.extend(dated_members(&format!("{path}[{index}]"), element));
            }
        }
        _ => {}
    }
    found
}

/// The fractional digits the rendering of `value` carries — the shortest decimal that reads
/// back as the number on the wire, which is what a client's deserializer sees.
fn fractional_digits(value: &Value) -> usize {
    let rendered = value.to_string();
    rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.trim_end_matches('0').len())
}

/// THE RULE on one response: it carries at least one `Date`, and every one of them is
/// rendered at millisecond resolution.
fn assert_dates_are_rendered_to_the_millisecond(case: &str, operation: &str, body: &Value) {
    let dates = dated_members("$", body);
    assert!(
        !dates.is_empty(),
        "case {case:?}: {operation} must report at least one Date, got {body}"
    );
    for (path, value) in dates {
        assert!(
            value.as_f64().is_some_and(|seconds| seconds > 0.0),
            "case {case:?}: {operation} must report {path} as epoch seconds, got {value}"
        );
        let digits = fractional_digits(&value);
        assert!(
            digits <= MAX_FRACTIONAL_DIGITS,
            "case {case:?}: {operation} renders {path} as {value}, which carries {digits} \
             fractional digits: a Date is rendered to the millisecond"
        );
    }
}

/// One sub-second fraction a stored instant can carry, and the fraction the report of it must
/// carry: the millisecond it falls in.
struct FractionCase {
    label: &'static str,
    /// The sub-second nanoseconds the stored instant carries.
    stored_nanos: u32,
    /// The sub-second nanoseconds the reported instant must carry.
    reported_nanos: u32,
}

/// The rows: no fraction at all, a whole millisecond, and a fraction under, over and just
/// below one.
const FRACTIONS: &[FractionCase] = &[
    FractionCase {
        label: "a whole second",
        stored_nanos: 0,
        reported_nanos: 0,
    },
    FractionCase {
        label: "a whole millisecond",
        stored_nanos: 651_000_000,
        reported_nanos: 651_000_000,
    },
    FractionCase {
        label: "a microsecond past a millisecond",
        stored_nanos: 651_001_000,
        reported_nanos: 651_000_000,
    },
    FractionCase {
        label: "just under the next millisecond",
        stored_nanos: 651_999_999,
        reported_nanos: 651_000_000,
    },
    FractionCase {
        label: "under the first millisecond",
        stored_nanos: 999_999,
        reported_nanos: 0,
    },
];

/// The whole seconds every row's stored instant carries: a fixed instant, so the assertion is
/// about the fraction the rendering keeps and nothing else.
const STORED_SECS: i64 = 1_700_000_000;

/// THE RULE over every read of this service that reports a `Date`, on an instance and an
/// application whose own records were stamped by the service's own clock: whatever the
/// fraction of a second that clock landed on, every reported `Date` is rendered to the
/// millisecond.
#[tokio::test]
async fn every_reported_date_is_rendered_to_the_millisecond() {
    let (engine, instance_arn) = organization_engine();
    let router = router_over(Arc::clone(&engine));
    let case = "records stamped by the service's own clock";

    // One application, one permission set, one account assignment and one provisioning
    // status, so every dated record this service holds is reported below.
    let application = served_in_region(
        case,
        &router,
        TEST_REGION,
        "CreateApplication",
        &json!({
            "InstanceArn": instance_arn,
            "ApplicationProviderArn": PROVIDER_CUSTOM,
            "Name": "dated-app",
        }),
    )
    .await;
    let application_arn = application["ApplicationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ApplicationArn in {application}"))
        .to_string();

    let permission_set = served_in_region(
        case,
        &router,
        TEST_REGION,
        "CreatePermissionSet",
        &json!({"InstanceArn": instance_arn, "Name": "DatedSet"}),
    )
    .await;
    assert_dates_are_rendered_to_the_millisecond(case, "CreatePermissionSet", &permission_set);
    let permission_set_arn = permission_set["PermissionSet"]["PermissionSetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no PermissionSetArn in {permission_set}"))
        .to_string();

    let assignment_body = json!({
        "InstanceArn": instance_arn,
        "TargetId": ACCOUNT_ID,
        "TargetType": "AWS_ACCOUNT",
        "PermissionSetArn": permission_set_arn,
        "PrincipalType": "GROUP",
        "PrincipalId": PRINCIPAL_ID,
    });
    let granted = served_in_region(
        case,
        &router,
        TEST_REGION,
        "CreateAccountAssignment",
        &assignment_body,
    )
    .await;
    assert_dates_are_rendered_to_the_millisecond(case, "CreateAccountAssignment", &granted);
    let withdrawn = served_in_region(
        case,
        &router,
        TEST_REGION,
        "DeleteAccountAssignment",
        &assignment_body,
    )
    .await;
    assert_dates_are_rendered_to_the_millisecond(case, "DeleteAccountAssignment", &withdrawn);
    let provisioned = served_in_region(
        case,
        &router,
        TEST_REGION,
        "ProvisionPermissionSet",
        &json!({
            "InstanceArn": instance_arn,
            "PermissionSetArn": permission_set_arn,
            "TargetType": "AWS_ACCOUNT",
            "TargetId": ACCOUNT_ID,
        }),
    )
    .await;
    assert_dates_are_rendered_to_the_millisecond(case, "ProvisionPermissionSet", &provisioned);

    // (the operation, its request) for every READ of this service that reports a `Date`.
    let reads: [(&str, Value); 7] = [
        ("DescribeInstance", json!({"InstanceArn": instance_arn})),
        ("ListInstances", json!({})),
        ("ListRegions", json!({"InstanceArn": instance_arn})),
        (
            "DescribeRegion",
            json!({"InstanceArn": instance_arn, "RegionName": TEST_REGION}),
        ),
        (
            "DescribeApplication",
            json!({"ApplicationArn": application_arn}),
        ),
        ("ListApplications", json!({"InstanceArn": instance_arn})),
        (
            "DescribePermissionSet",
            json!({"InstanceArn": instance_arn, "PermissionSetArn": permission_set_arn}),
        ),
    ];
    for (operation, request) in reads {
        let body = served_in_region(case, &router, TEST_REGION, operation, &request).await;
        assert_dates_are_rendered_to_the_millisecond(case, operation, &body);
    }
}

/// THE RULE against a stored instant whose fraction of a second is KNOWN: the report carries
/// the millisecond that instant falls in — the finer fraction dropped, not rounded up — on
/// every member and every view a reader reaches it through.
#[tokio::test]
async fn a_reported_date_is_the_stored_instant_truncated_to_its_millisecond() {
    for fraction in FRACTIONS {
        let label = fraction.label;
        let (engine, instance_arn) = organization_engine();
        let router = router_over(Arc::clone(&engine));
        let stored = DateTime::from_secs_and_nanos(STORED_SECS, fraction.stored_nanos);
        let application = served_in_region(
            label,
            &router,
            TEST_REGION,
            "CreateApplication",
            &json!({
                "InstanceArn": instance_arn,
                "ApplicationProviderArn": PROVIDER_CUSTOM,
                "Name": "dated-app",
            }),
        )
        .await;
        let application_arn = application["ApplicationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no ApplicationArn in {application}"))
            .to_string();

        // The instant goes into the records the reads below report: the instance's own
        // `CreatedDate`, the `AddedDate` of the Region it is enabled in, and the
        // application's `CreatedDate`.
        with_store(&engine, |store| {
            let instance = store
                .instance_mut(&instance_arn)
                .unwrap_or_else(|| panic!("case {label:?}: no instance under {instance_arn}"));
            instance.created_date = stored;
            for region in &mut instance.regions {
                region.added_date = stored;
            }
            store
                .application_mut(&application_arn)
                .unwrap_or_else(|| panic!("case {label:?}: no application under {application_arn}"))
                .created_date = stored;
        });

        // The epoch seconds the report must carry: the stored instant with the fraction
        // below a millisecond dropped.
        let expected = DateTime::from_secs_and_nanos(STORED_SECS, fraction.reported_nanos)
            .as_secs_f64();

        let described = served_in_region(
            label,
            &router,
            TEST_REGION,
            "DescribeInstance",
            &json!({"InstanceArn": instance_arn}),
        )
        .await;
        let regions = served_in_region(
            label,
            &router,
            TEST_REGION,
            "ListRegions",
            &json!({"InstanceArn": instance_arn}),
        )
        .await;
        let region = served_in_region(
            label,
            &router,
            TEST_REGION,
            "DescribeRegion",
            &json!({"InstanceArn": instance_arn, "RegionName": TEST_REGION}),
        )
        .await;
        let instances = served_in_region(label, &router, TEST_REGION, "ListInstances", &json!({})).await;
        let application_read = served_in_region(
            label,
            &router,
            TEST_REGION,
            "DescribeApplication",
            &json!({"ApplicationArn": application_arn}),
        )
        .await;
        let applications = served_in_region(
            label,
            &router,
            TEST_REGION,
            "ListApplications",
            &json!({"InstanceArn": instance_arn}),
        )
        .await;

        // Every member and every view the stored instant is reported through.
        let reported: [(&str, &Value); 10] = [
            ("DescribeInstance $.CreatedDate", &described["CreatedDate"]),
            (
                "DescribeInstance $.Regions[0].AddedDate",
                &described["Regions"][0]["AddedDate"],
            ),
            (
                "DescribeInstance $.Instance.CreatedDate",
                &described["Instance"]["CreatedDate"],
            ),
            (
                "DescribeInstance $.Instance.Regions[0].AddedDate",
                &described["Instance"]["Regions"][0]["AddedDate"],
            ),
            ("ListRegions $.Regions[0].AddedDate", &regions["Regions"][0]["AddedDate"]),
            ("DescribeRegion $.AddedDate", &region["AddedDate"]),
            (
                "ListInstances $.Instances[0].CreatedDate",
                &instances["Instances"][0]["CreatedDate"],
            ),
            (
                "DescribeApplication $.CreatedDate",
                &application_read["CreatedDate"],
            ),
            (
                "DescribeApplication $.Application.CreatedDate",
                &application_read["Application"]["CreatedDate"],
            ),
            (
                "ListApplications $.Applications[0].CreatedDate",
                &applications["Applications"][0]["CreatedDate"],
            ),
        ];
        for (where_read, value) in reported {
            assert_eq!(
                value.as_f64(),
                Some(expected),
                "case {label:?}: {where_read} must report the stored instant truncated to \
                 its millisecond ({expected}), got {value}"
            );
            let digits = fractional_digits(value);
            assert!(
                digits <= MAX_FRACTIONAL_DIGITS,
                "case {label:?}: {where_read} renders {value} with {digits} fractional \
                 digits: a Date is rendered to the millisecond"
            );
        }
    }
}
