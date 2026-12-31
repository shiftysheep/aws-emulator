// SPDX-License-Identifier: CC0-1.0

//! The members a reported record carries BESIDE the ones the upstream model declares, over
//! the `awsJson1_1` wire.
//!
//! THE RULE: a read reports its resource from the one stored record, with every member AWS
//! serves for that resource — so a reported application carries its ASSIGNMENT
//! configuration (`AssignmentConfig.AssignmentRequired`, the same stored value
//! `GetApplicationAssignmentConfiguration` reports) and the boolean form of its portal
//! visibility (`PortalOptions.Visible`) beside the `Visibility` enum, a reported instance
//! carries its trusted-identity-propagation setting
//! (`SimplifiedTrustedIdentityPropagationEnabled`), and a single-resource read repeats the
//! projection an enumeration serves for the same record as the envelope member beside its
//! flat ones. None of those members is in the on-disk snapshot
//! (`smithy_query(query="shape",shape="Application,PortalOptions,DescribeApplicationResponse,DescribeInstanceResponse")`
//! lists none of them), so each is declared from this crate's own overlay model — see
//! `smithy-model/LOCAL-ADDITIONS.md`.
//!
//! The sibling suites pin the member SET against that overlay
//! (`listed_instance_state_beside_the_modelled_members.rs`) and the flat members of each read
//! against the record (`application_describe.rs`, `application_list.rs`,
//! `instance_describe.rs`). The axis this suite adds is that each of these members is READ
//! FROM STATE rather than reported as a constant: every row drives the stored value to both
//! of its values and reads it back through every operation that reports it.
//!
//! The rows span what the rule generalises over: each value of the model's
//! `ApplicationVisibility` enum (`ops::types::APPLICATION_VISIBILITY_VALUES`, so no row's
//! visibility is written out by hand) including the request that names none and takes the
//! model's `@default("ENABLED")`, each value of `AssignmentRequired` including the
//! application nothing has configured (which takes the model's `@default(true)`), and the
//! application `Status` either way; the instance rows span the KIND of instance (the
//! account's ambient account instance and an organization instance) and both values the
//! stored setting can hold.
//!
//! Every call goes through `MultiServiceRouter::dispatch`; the harness is the one
//! `ssoadmin_permission_sets.rs` owns.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ssoadmin_swbexternalservice::ops::types::APPLICATION_VISIBILITY_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::ssoadmin_permission_sets::{
    organization_engine, router, router_over, seeded_instance_arn, served_in_region, with_store,
    TEST_REGION,
};

/// The one published provider a customer managed application is created under.
///
/// SOURCE: `state::BUILT_IN_APPLICATION_PROVIDERS`, the catalogue `ListApplicationProviders`
/// publishes over the wire.
const PROVIDER_CUSTOM: &str = "arn:aws:sso::aws:applicationProvider/custom";

/// The `AssignmentRequired` an application nothing has configured reports: the MODEL's own
/// default, not a choice — `smithy_query(query="operation",
/// operation="GetApplicationAssignmentConfiguration")` → `AssignmentRequired`
/// `default: true`.
const ASSIGNMENT_REQUIRED_DEFAULT: bool = true;

/// The visibility an application created without portal options reports: the MODEL's own
/// default — `smithy_query(query="shape",shape="ApplicationVisibility")` →
/// `default: "ENABLED"`.
const VISIBILITY_DEFAULT: &str = "ENABLED";

/// The one value of `ApplicationVisibility` that makes an application VISIBLE in the access
/// portal, which is what the `Visible` boolean beside it reports.
///
/// SOURCE: the service's own `state::APPLICATION_VISIBILITY_ENABLED`. Named apart from
/// [`VISIBILITY_DEFAULT`] because the two answer different questions — which value a request
/// that names none takes, and which value means visible — even where the model gives them the
/// same spelling today.
const VISIBILITY_ENABLED: &str =
    service_com_amazonaws_ssoadmin_swbexternalservice::state::APPLICATION_VISIBILITY_ENABLED;

/// One application the rules are read off: how its create named its portal visibility, and
/// what a `PutApplicationAssignmentConfiguration` then set (or `None` for the application
/// nothing configures).
struct AppCase {
    label: &'static str,
    /// The `PortalOptions.Visibility` the create sends, or `None` to send no portal options
    /// at all.
    visibility: Option<&'static str>,
    /// The `AssignmentRequired` a put stores after the create, or `None` to leave the
    /// application unconfigured.
    assignment_required: Option<bool>,
    /// The `Status` the create sends.
    status: &'static str,
}

impl AppCase {
    /// The visibility a read must report for this application.
    fn expected_visibility(&self) -> &str {
        self.visibility.unwrap_or(VISIBILITY_DEFAULT)
    }

    /// The `AssignmentRequired` a read must report for this application.
    fn expected_assignment_required(&self) -> bool {
        self.assignment_required.unwrap_or(ASSIGNMENT_REQUIRED_DEFAULT)
    }
}

/// The rows: every value of the visibility enum against every value of the assignment
/// configuration, plus the request that names neither and takes both modelled defaults.
fn app_cases() -> Vec<AppCase> {
    let mut cases = vec![AppCase {
        label: "neither member sent: both modelled defaults",
        visibility: None,
        assignment_required: None,
        status: "ENABLED",
    }];
    for visibility in APPLICATION_VISIBILITY_VALUES.iter().copied() {
        for assignment_required in [None, Some(true), Some(false)] {
            cases.push(AppCase {
                label: match (visibility, assignment_required) {
                    ("ENABLED", None) => "visible, nothing configured",
                    ("ENABLED", Some(true)) => "visible, assignment required",
                    ("ENABLED", Some(false)) => "visible, assignment not required",
                    (_, None) => "hidden, nothing configured",
                    (_, Some(true)) => "hidden, assignment required",
                    (_, Some(false)) => "hidden, assignment not required",
                },
                visibility: Some(visibility),
                assignment_required,
                // The portal visibility and the application's own status are different
                // members, so a hidden application is driven both enabled and disabled.
                status: if visibility == "ENABLED" {
                    "ENABLED"
                } else {
                    "DISABLED"
                },
            });
        }
    }
    cases
}

/// Create the application of `case` under `instance_arn`, configure it as the row says, and
/// answer its minted ARN. Every step goes over the wire.
async fn stored_application(
    router: &MultiServiceRouter,
    instance_arn: &str,
    case: &AppCase,
    name: &str,
) -> String {
    let mut request = json!({
        "InstanceArn": instance_arn,
        "ApplicationProviderArn": PROVIDER_CUSTOM,
        "Name": name,
        "Status": case.status,
    });
    if let Some(visibility) = case.visibility {
        request["PortalOptions"] = json!({"Visibility": visibility});
    }
    let created = served_in_region(case.label, router, TEST_REGION, "CreateApplication", &request).await;
    let application_arn = created["ApplicationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: no ApplicationArn in {created}", case.label))
        .to_string();
    if let Some(assignment_required) = case.assignment_required {
        served_in_region(
            case.label,
            router,
            TEST_REGION,
            "PutApplicationAssignmentConfiguration",
            &json!({
                "ApplicationArn": application_arn,
                "AssignmentRequired": assignment_required,
            }),
        )
        .await;
    }
    application_arn
}

/// The one `ListApplications` item for `application_arn`.
async fn listed_item(case: &str, router: &MultiServiceRouter, instance_arn: &str, application_arn: &str) -> Value {
    let page = served_in_region(
        case,
        router,
        TEST_REGION,
        "ListApplications",
        &json!({"InstanceArn": instance_arn}),
    )
    .await;
    page["Applications"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListApplications must answer a list: {page}"))
        .iter()
        .find(|item| item["ApplicationArn"].as_str() == Some(application_arn))
        .unwrap_or_else(|| panic!("case {case:?}: {application_arn} must be listed: {page}"))
        .clone()
}

/// THE RULE on an application: every read of it reports its assignment configuration and the
/// boolean form of its portal visibility from the stored record, and the single-application
/// read repeats the listing's own projection as its `Application` envelope.
#[tokio::test]
async fn every_read_of_an_application_reports_its_assignment_config_and_portal_visibility() {
    let router = router();
    let instance_arn = seeded_instance_arn(&router).await;

    for (index, case) in app_cases().iter().enumerate() {
        let label = case.label;
        let application_arn =
            stored_application(&router, &instance_arn, case, &format!("served-{index}")).await;

        let described = served_in_region(
            label,
            &router,
            TEST_REGION,
            "DescribeApplication",
            &json!({"ApplicationArn": application_arn}),
        )
        .await;
        let item = listed_item(label, &router, &instance_arn, &application_arn).await;

        // The envelope IS the listing's projection of the same record, member for member.
        assert_eq!(
            described["Application"], item,
            "case {label:?}: the describe must repeat the listed projection as its \
             Application envelope, got {described}"
        );

        // The portal visibility, reported twice from one stored value, on each view.
        let expected_visible = case.expected_visibility() == VISIBILITY_ENABLED;
        for (view, body) in [
            ("the describe's flat members", &described),
            ("the describe's Application envelope", &described["Application"]),
            ("the listed item", &item),
        ] {
            assert_eq!(
                body["PortalOptions"]["Visibility"].as_str(),
                Some(case.expected_visibility()),
                "case {label:?}: {view} must report the stored Visibility, got {body}"
            );
            assert_eq!(
                body["PortalOptions"]["Visible"],
                json!(expected_visible),
                "case {label:?}: {view} must report Visible as the boolean form of \
                 Visibility ({}), got {body}",
                case.expected_visibility()
            );
        }

        // The assignment configuration, on the two views that carry it.
        let expected_assignment = case.expected_assignment_required();
        for (view, body) in [
            ("the describe's Application envelope", &described["Application"]),
            ("the listed item", &item),
        ] {
            assert_eq!(
                body["AssignmentConfig"],
                json!({"AssignmentRequired": expected_assignment}),
                "case {label:?}: {view} must report the stored assignment configuration \
                 (AssignmentRequired={expected_assignment}), got {body}"
            );
        }

        // And it is the SAME stored value the configuration read reports, so one
        // application cannot answer two assignment configurations.
        let configuration = served_in_region(
            label,
            &router,
            TEST_REGION,
            "GetApplicationAssignmentConfiguration",
            &json!({"ApplicationArn": application_arn}),
        )
        .await;
        assert_eq!(
            configuration["AssignmentRequired"],
            json!(expected_assignment),
            "case {label:?}: the configuration read and the reported AssignmentConfig are \
             one stored value, got {configuration}"
        );
    }
}

/// THE RULE as the state behind it CHANGES: a reported `AssignmentConfig` tracks the stored
/// configuration through every put, so it is read from the record rather than reported as
/// the modelled default.
#[tokio::test]
async fn a_reported_assignment_config_tracks_the_configuration_that_was_put() {
    let router = router();
    let instance_arn = seeded_instance_arn(&router).await;
    let case = AppCase {
        label: "the reconfigured application",
        visibility: None,
        assignment_required: None,
        status: "ENABLED",
    };
    let application_arn = stored_application(&router, &instance_arn, &case, "reconfigured").await;

    // The application nothing has configured, then every value a put can store, twice over,
    // so the reported value follows the store in both directions.
    for required in [ASSIGNMENT_REQUIRED_DEFAULT, false, true, false] {
        let label = format!("AssignmentRequired={required}");
        served_in_region(
            &label,
            &router,
            TEST_REGION,
            "PutApplicationAssignmentConfiguration",
            &json!({"ApplicationArn": application_arn, "AssignmentRequired": required}),
        )
        .await;

        let described = served_in_region(
            &label,
            &router,
            TEST_REGION,
            "DescribeApplication",
            &json!({"ApplicationArn": application_arn}),
        )
        .await;
        assert_eq!(
            described["Application"]["AssignmentConfig"],
            json!({"AssignmentRequired": required}),
            "case {label:?}: the envelope must report the configuration the put stored, got \
             {described}"
        );
        let item = listed_item(&label, &router, &instance_arn, &application_arn).await;
        assert_eq!(
            item["AssignmentConfig"],
            json!({"AssignmentRequired": required}),
            "case {label:?}: the listed item must report the configuration the put stored, \
             got {item}"
        );
    }
}

/// THE RULE on an instance: the single-instance read reports the instance's
/// trusted-identity-propagation setting from the stored record — so a client can tell the
/// simplification being OFF from the member not being served — and reports it for every kind
/// of instance.
///
/// No operation of this service's surface takes that setting (`CreateInstance` carries no
/// member for it and `smithy_query(query="operation",operation="UpdateInstance")` declares
/// none either), so the rows that hold it ON seed it through the store the handlers read,
/// exactly as the harness seeds an organization instance; every read goes over the wire.
///
/// The `Instance` envelope is the instance VIEW an enumeration serves, which declares no such
/// member, so the setting is reported beside the envelope and not inside it.
#[tokio::test]
async fn a_described_instance_reports_its_trusted_identity_propagation_setting() {
    let (engine, organization_arn) = organization_engine();
    let organization = router_over(Arc::clone(&engine));
    let ambient = router();
    let ambient_arn = seeded_instance_arn(&ambient).await;

    // An instance nothing has enabled the simplification on reports it OFF, whatever kind of
    // instance it is.
    for (case, router, instance_arn) in [
        ("the account's ambient instance", &ambient, ambient_arn.as_str()),
        ("an organization instance", &organization, organization_arn.as_str()),
    ] {
        let described = served_in_region(
            case,
            router,
            TEST_REGION,
            "DescribeInstance",
            &json!({"InstanceArn": instance_arn}),
        )
        .await;
        assert_eq!(
            described["SimplifiedTrustedIdentityPropagationEnabled"],
            json!(false),
            "case {case:?}: an instance nothing has enabled the simplification on must \
             report it off, got {described}"
        );
    }

    // And the member is the stored property rather than a constant: the stored value, driven
    // both ways and back, is what the read reports.
    for enabled in [true, false, true] {
        let case = format!("the stored setting is {enabled}");
        with_store(&engine, |store| {
            store
                .instance_mut(&organization_arn)
                .unwrap_or_else(|| panic!("case {case:?}: no instance under {organization_arn}"))
                .simplified_trusted_identity_propagation_enabled = enabled;
        });
        let described = served_in_region(
            &case,
            &organization,
            TEST_REGION,
            "DescribeInstance",
            &json!({"InstanceArn": organization_arn}),
        )
        .await;
        assert_eq!(
            described["SimplifiedTrustedIdentityPropagationEnabled"],
            json!(enabled),
            "case {case:?}: the read must report the stored setting, got {described}"
        );
        assert_eq!(
            described["Instance"]["SimplifiedTrustedIdentityPropagationEnabled"],
            Value::Null,
            "case {case:?}: the instance view carries no such member, so the envelope must \
             not report one, got {described}"
        );
    }
}
