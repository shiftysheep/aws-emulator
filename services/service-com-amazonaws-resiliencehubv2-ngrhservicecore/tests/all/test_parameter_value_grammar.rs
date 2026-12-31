// SPDX-License-Identifier: CC0-1.0

//! The VALUES a test template's parameter accepts, end to end over HTTP: `CreateTest` ->
//! `ListTests` / `GetTest` -> `CreateTest` again.
//!
//! The rule under test: a test template declares not only WHICH parameters a test may be
//! configured with but the FORM their values take, so a configuration carrying a value outside
//! that form is refused `ValidationException` (HTTP 400) with the sentence naming the accepted
//! forms, and — because the refusal happens before anything is minted — the refused create
//! stores no test at all: the service's `tests` stay as they were and the template's
//! one-test-per-service slot is still free, so the very same create with a well-formed value is
//! served.
//!
//! The form exercised here is the one every published template that accepts `dependencies`
//! declares for it: a dependency is a DNS hostname, an IPv4 address or an IPv4 CIDR block. The
//! rows are a TABLE over that class — which form the value is written in, how long its labels
//! and the name as a whole are, and which of the templates publishing the parameter is
//! configured — not one recorded request.
//!
//! Every suite drives the real wire path (`MultiServiceRouter::dispatch`), so the modelled
//! constraints, the restJson1 (de)serializers and the HTTP status codes are exercised exactly
//! as a client would exercise them.

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::state::INVALID_DEPENDENCY_MESSAGE;

use crate::test_configuration::{
    assert_refusal, create_policy, create_service_in, create_test, emulator, get_test, list_tests,
    required_parameters, template_arn, test_of, DEPENDENCY_VALIDATION_TEMPLATE,
    MULTI_REGION_ISOLATION_TEMPLATE, MULTI_REGION_RECOVERY_TEMPLATE, REGION, SECOND_REGION,
};
use crate::test_parameter_contract::update_test;

/// A well-formed dependency every row falls back to, for the create that must be served once a
/// refused one stored nothing.
const WELL_FORMED_DEPENDENCY: &str = "payments.example.com";

/// One row of the value table: the case, the template to configure, the `dependencies` value,
/// and whether that value is one of the published forms.
struct ValueRow {
    case: &'static str,
    template: &'static str,
    value: String,
    accepted: bool,
}

/// The value table: each row is one dependency value of the class the published form covers,
/// spread over the templates that publish the parameter.
///
/// SOURCE of the forms: the sentence the service refuses a dependency with — a DNS hostname, an
/// IPv4 address or an IPv4 CIDR — and DNS's own published bounds on a name (253 characters) and
/// on one label of it (63).
fn value_rows() -> Vec<ValueRow> {
    let longest_label = "d".repeat(63);
    let over_long_label = "d".repeat(64);
    vec![
        ValueRow {
            case: "a DNS hostname",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: "checkout.example.com".to_string(),
            accepted: true,
        },
        ValueRow {
            case: "a hostname whose labels carry digits and interior hyphens",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: "db-01.eu-west-1.example.net".to_string(),
            accepted: true,
        },
        ValueRow {
            case: "an IPv4 address",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: "10.0.4.17".to_string(),
            accepted: true,
        },
        ValueRow {
            case: "an IPv4 CIDR block",
            template: MULTI_REGION_RECOVERY_TEMPLATE,
            value: "10.0.0.0/16".to_string(),
            accepted: true,
        },
        ValueRow {
            case: "a label at DNS's published length bound",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            value: format!("{longest_label}.example.com"),
            accepted: true,
        },
        ValueRow {
            case: "a label one character past that bound",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: format!("{over_long_label}.example.com"),
            accepted: false,
        },
        ValueRow {
            case: "one long run of characters carrying no label separator",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: "d".repeat(170),
            accepted: false,
        },
        ValueRow {
            case: "a single label",
            template: MULTI_REGION_RECOVERY_TEMPLATE,
            value: "payments".to_string(),
            accepted: false,
        },
        ValueRow {
            case: "a value carrying a path",
            template: MULTI_REGION_ISOLATION_TEMPLATE,
            value: "example.com/orders".to_string(),
            accepted: false,
        },
        ValueRow {
            case: "an IPv4 address with an octet above 255",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: "10.0.4.256".to_string(),
            accepted: false,
        },
        ValueRow {
            case: "a CIDR prefix one past the widest an IPv4 block has",
            template: DEPENDENCY_VALIDATION_TEMPLATE,
            value: "10.0.0.0/33".to_string(),
            accepted: false,
        },
    ]
}

/// The `parameters` map configuring `template` with `dependencies` set to `values`.
fn parameters_with_dependencies(template: &str, values: &[&str]) -> Value {
    let mut parameters = required_parameters(template);
    parameters["dependencies"] = json!(values);
    parameters
}

/// A service in both Regions, with a policy stating a multi-AZ RTO, so every published template
/// this suite configures finds the service in the state it requires.
async fn service_for(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let policy_arn = create_policy(
        router,
        case,
        &format!("{name}Policy"),
        &json!({"multiAz": {"rtoInMinutes": 15}}),
    )
    .await;
    create_service_in(
        router,
        case,
        name,
        Some(&policy_arn),
        &[REGION, SECOND_REGION],
    )
    .await
}

/// RULE: a `dependencies` value is accepted exactly when it is one of the forms the template
/// publishes for it; a value outside them is refused 400 `ValidationException` with the
/// sentence naming those forms, nothing is stored, and the template's slot stays free.
#[tokio::test]
async fn a_dependency_value_is_held_to_the_published_form() {
    let router = emulator();

    for (index, row) in value_rows().into_iter().enumerate() {
        let case = row.case;
        let arn = template_arn(&router, row.template).await;
        // One service per row, so what a row's create does to the template's
        // one-test-per-service slot is read on that row alone.
        let service_arn = service_for(&router, case, &format!("DependencyService{index}")).await;

        let (status, answered) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": parameters_with_dependencies(row.template, &[&row.value]),
            }),
        )
        .await;

        if row.accepted {
            let created = test_of(case, status, &answered);
            assert_eq!(
                created["parameters"]["dependencies"],
                json!([row.value]),
                "case {case:?}: expected the configured dependency to read back, got {:?}",
                created["parameters"]
            );
            let test_id = created["testId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no minted testId in {answered:?}"));
            let (status, read) = get_test(&router, &service_arn, test_id).await;
            let read_back = test_of(case, status, &read);
            assert_eq!(
                read_back["parameters"]["dependencies"],
                json!([row.value]),
                "case {case:?}: expected the stored dependency on a read, got {:?}",
                read_back["parameters"]
            );
            continue;
        }

        assert_refusal(
            case,
            status,
            &answered,
            400,
            "ValidationException",
            INVALID_DEPENDENCY_MESSAGE,
        );
        let listed = list_tests(&router, case, &service_arn).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused create must store no test, got {listed:?}"
        );

        // The slot the refused create would have taken is still free: the same configuration
        // with a well-formed value is served on that very template.
        let (status, answered) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": parameters_with_dependencies(
                    row.template,
                    &[WELL_FORMED_DEPENDENCY],
                ),
            }),
        )
        .await;
        let created = test_of(case, status, &answered);
        assert_eq!(
            created["parameters"]["dependencies"],
            json!([WELL_FORMED_DEPENDENCY]),
            "case {case:?}: expected the well-formed dependency to be configured, got {:?}",
            created["parameters"]
        );
    }
}

/// RULE: the form is a property of the PARAMETER, so it is enforced on every value of the list
/// and on the update path as much as on the create, and a refused update leaves the stored
/// configuration alone.
#[tokio::test]
async fn every_value_of_the_list_is_held_to_the_form_on_both_paths() {
    let router = emulator();
    let arn = template_arn(&router, DEPENDENCY_VALIDATION_TEMPLATE).await;
    let service_arn = service_for(&router, "every value", "EveryValueService").await;

    let stored = parameters_with_dependencies(
        DEPENDENCY_VALIDATION_TEMPLATE,
        &[WELL_FORMED_DEPENDENCY, "10.0.0.0/24"],
    );
    let (status, answered) = create_test(
        &router,
        json!({
            "serviceArn": service_arn,
            "testTemplateArn": arn,
            "parameters": stored,
        }),
    )
    .await;
    let created = test_of("every value", status, &answered);
    let test_id = created["testId"]
        .as_str()
        .expect("a minted testId")
        .to_string();

    // (case, the values the list carries) — each list holds at least one value outside the
    // published form, in a different position of the list.
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("the only value is outside the form", vec!["payments"]),
        (
            "the first of two values is outside the form",
            vec!["payments", WELL_FORMED_DEPENDENCY],
        ),
        (
            "the last of three values is outside the form",
            vec![WELL_FORMED_DEPENDENCY, "10.0.4.17", "catalog"],
        ),
        (
            "an empty value beside well-formed ones",
            vec![WELL_FORMED_DEPENDENCY, ""],
        ),
    ];

    for (case, values) in rows {
        let parameters = parameters_with_dependencies(DEPENDENCY_VALIDATION_TEMPLATE, &values);

        let (status, body) = update_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testId": test_id,
                "parameters": parameters,
            }),
        )
        .await;
        assert_refusal(
            case,
            status,
            &body,
            400,
            "ValidationException",
            INVALID_DEPENDENCY_MESSAGE,
        );
        let (status, read) = get_test(&router, &service_arn, &test_id).await;
        let read_back = test_of(case, status, &read);
        assert_eq!(
            read_back["parameters"], stored,
            "case {case:?}: a refused update must leave the stored parameters alone, got {:?}",
            read_back["parameters"]
        );
    }
}
