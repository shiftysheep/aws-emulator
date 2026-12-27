// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal this service words for a value outside the catalogue a member admits,
//! driven over every catalogue it checks a member against.
//!
//! RULE under test: whatever member is checked, a value outside the catalogue that member
//! admits is refused as `ValidationException` worded the one way — the member as the API
//! spells it, then the values the request could have sent in catalogue order joined with
//! `", "`, then the value it did send — and every value the catalogue holds is served.
//! The members differ only in that catalogue, so a value one member admits is refused for
//! a member whose catalogue does not hold it.
//!
//! The rows span what the rule generalises over: EVERY catalogue this service checks a
//! member against through the one place it makes that check
//! (`crate::state::value_within_catalogue`) — the model's `ApplicationType`,
//! `BackintMode`, `ConnectedEntityType`, `CredentialType`, `PermissionActionType`,
//! `ConfigurationCheckType` and `FilterOperator` enums, the set
//! `ComponentInfo$ComponentType`'s own documentation admits, and the filter-name catalogue
//! of EACH of the four filtered listings, which are four catalogues and not one
//! (`ListApplications`, `ListConfigurationCheckOperations`, `ListOperations` and
//! `ListOperationEvents` each pass their own to the same check) — so catalogues of one,
//! two, three, four and seven values, and, for each of them, every value it holds on the
//! accepting side and, on the refusing side, a value no catalogue of this service holds,
//! the same value in the wrong case (catalogue values are case-sensitive), the empty
//! value, every value of ANOTHER catalogue the row's own does not hold, and the whole
//! catalogue sent as one value. The one listing that documents a SINGLE operator refuses
//! another operator with a sentence of its own rather than against a catalogue, which is
//! why it is no row here; `tests/all/filter_validation.rs` pins that one.
//!
//! Each row is driven twice: against the shared check itself, and against the call the
//! service really makes for that member — the handler's own, the helper a handler hands a
//! declaration to, or the validation every filtered listing shares — so a row's catalogue
//! is the one the service refuses that member against rather than one this suite made up.
//!
//! The accepting side is then driven END TO END through one operation per member —
//! `RegisterApplication` (`ApplicationType`), `StopApplication` (`StopConnectedEntity`),
//! `UpdateApplicationSettings` (`BackintMode`) and `ListApplications` (`Filter$Name` and
//! `Filter$Operator`) — over the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), with each accepted value read back out of
//! what the call persisted. The remaining rows are driven end to end by the suites that
//! own those calls: `tests/all/persisted_enum_catalogues.rs` for the members a call stores
//! an enum value of, and `tests/all/filter_validation.rs` for each filtered listing's own
//! filter-name catalogue over the wire.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::{
    ApplicationCredential, ComponentInfo, Filter, ValidationException, APPLICATION_TYPE_VALUES,
    BACKINT_MODE_VALUES, CONFIGURATION_CHECK_TYPE_VALUES, CONNECTED_ENTITY_TYPE_VALUES,
    CREDENTIAL_TYPE_VALUES, FILTER_OPERATOR_VALUES, PERMISSION_ACTION_TYPE_VALUES,
};
use service_com_amazonaws_ssmsap_ssmsap::state::{
    component_types_declarable, credential_types_within_catalogue, validate_filters,
    value_within_catalogue, values_within_catalogue, FilterOperators,
    CONFIGURATION_CHECK_FILTER_NAMES, DECLARABLE_COMPONENT_TYPE_VALUES, FILTER_NAMES,
    FILTER_NAME_MAX_LENGTH, FILTER_OPERATOR_EQUALS, OPERATION_EVENT_FILTER_NAMES,
    OPERATION_FILTER_NAMES,
};

use crate::application_lifecycle::{valid_registration, Emulator, Reply, VALID_REGISTRATION_SID};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// A value no catalogue of this service holds.
const UNCATALOGUED: &str = "NotACatalogueValue";

/// The Amazon EC2 instance a component declaration driven here names, in the form the
/// model's `InstanceId` admits (`^i-[\w\d]{8}$|^i-[\w\d]{17}$`).
const INSTANCE: &str = "i-0123456789abcdef0";

/// The `Filter$Value` every filter driven here carries: inside the modelled length bound,
/// since what a filter SELECTS is another suite's rule.
const FILTER_VALUE: &str = "alpha";

/// The `ApplicationStatus` a settled registration reports
/// (`smithy_query(query="shape", shape="ApplicationStatus")`).
const ACTIVATED: &str = "ACTIVATED";

/// How long a poll for the status the clock owes a fresh registration may go on before
/// the case fails. Generous by design: the loop waits for the CONDITION, and only a store
/// that never settles can run it out.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// Which call the service makes for the member a row is about, so each catalogue is driven
/// through the path that really reaches it rather than through the shared check alone.
#[derive(Debug, Clone, Copy)]
enum Check {
    /// [`value_within_catalogue`] itself, as the handler storing a scalar enum member
    /// calls it (`RegisterApplication`, `UpdateApplicationSettings`, `StopApplication`,
    /// `PutResourcePermission`).
    Scalar,
    /// [`credential_types_within_catalogue`], over one declared credential.
    CredentialTypes,
    /// [`component_types_declarable`], over one declared component.
    ComponentTypes,
    /// [`values_within_catalogue`], over a member carrying a LIST of enum values
    /// (`StartConfigurationChecks$ConfigurationCheckIds`).
    ListedValues,
    /// [`validate_filters`], over one filter's `Name`, with the operators the row's
    /// listing offers — the validation every filtered listing of this service shares.
    FilterName(FilterOperators<'static>),
    /// [`validate_filters`], over one filter's `Operator`, for a listing offering the
    /// model's whole `FilterOperator` enum.
    FilterOperator,
}

impl Check {
    /// Make this check for `member` against `catalogue`, over the `value` the member would
    /// carry.
    fn apply(
        self,
        member: &str,
        catalogue: &[&str],
        value: &str,
    ) -> Result<(), ValidationException> {
        match self {
            Self::Scalar => value_within_catalogue(member, catalogue, value),
            Self::CredentialTypes => credential_types_within_catalogue(&[ApplicationCredential {
                database_name: VALID_REGISTRATION_SID.to_string(),
                credential_type: value.to_string(),
                secret_id: "sap/hdb/admin".to_string(),
            }]),
            Self::ComponentTypes => component_types_declarable(&[ComponentInfo {
                component_type: value.to_string(),
                sid: VALID_REGISTRATION_SID.to_string(),
                ec2_instance_id: INSTANCE.to_string(),
            }]),
            Self::ListedValues => {
                values_within_catalogue(member, catalogue, &[value.to_string()])
            }
            Self::FilterName(operators) => validate_filters(
                &[filter(value, FILTER_OPERATOR_EQUALS)],
                operators,
                catalogue,
            ),
            Self::FilterOperator => validate_filters(
                &[filter(FILTER_NAMES[0], value)],
                FilterOperators::Modelled,
                FILTER_NAMES,
            ),
        }
    }

    /// The length bound the shared filter validation re-states BEFORE any catalogue is
    /// consulted, where the member this check is made for has one: a `Filter$Name` longer
    /// than the bound the model declares is refused for its LENGTH rather than against the
    /// catalogue (`tests/all/filter_length_bounds.rs` pins that refusal), so the catalogue
    /// sentence is asserted over the values the member can carry at all.
    fn carried_bound(self) -> Option<usize> {
        match self {
            Self::FilterName(_) => Some(FILTER_NAME_MAX_LENGTH),
            _ => None,
        }
    }
}

/// One catalogue this service checks a member against.
struct Catalogue {
    /// What names this row in a case label: the call whose member it is, since four rows
    /// are checked as the same member name against four different catalogues.
    case: &'static str,
    /// The member name the refusal words it as.
    member: &'static str,
    /// The values the member admits.
    values: &'static [&'static str],
    /// The call the service makes for that member.
    check: Check,
}

/// A `Filter` carrying `name` and `operator`, as a request to a filtered listing carries
/// one.
fn filter(name: &str, operator: &str) -> Filter {
    Filter {
        name: name.to_string(),
        value: FILTER_VALUE.to_string(),
        operator: operator.to_string(),
    }
}

/// EVERY catalogue a member of this service is checked against, each with the member name
/// the refusal words it as: the model's own enum values
/// (`smithy_query(query="shape", shape="ApplicationType,BackintMode,ConnectedEntityType,CredentialType,ComponentType,PermissionActionType,ConfigurationCheckType,FilterOperator")`,
/// read off this crate's `ops::types` constants for them rather than written out here, so
/// a value added to an enum is exercised instead of going untested) and the filter names
/// each of the four filtered listings reports, which are four catalogues passed to the one
/// check and not one.
fn catalogues() -> Vec<Catalogue> {
    vec![
        Catalogue {
            case: "RegisterApplication ApplicationType",
            member: "ApplicationType",
            values: APPLICATION_TYPE_VALUES,
            check: Check::Scalar,
        },
        Catalogue {
            case: "UpdateApplicationSettings BackintMode",
            member: "BackintMode",
            values: BACKINT_MODE_VALUES,
            check: Check::Scalar,
        },
        Catalogue {
            case: "StopApplication StopConnectedEntity",
            member: "StopConnectedEntity",
            values: CONNECTED_ENTITY_TYPE_VALUES,
            check: Check::Scalar,
        },
        Catalogue {
            case: "PutResourcePermission ActionType",
            member: "ActionType",
            values: PERMISSION_ACTION_TYPE_VALUES,
            check: Check::Scalar,
        },
        Catalogue {
            case: "RegisterApplication Credentials CredentialType",
            member: "CredentialType",
            values: CREDENTIAL_TYPE_VALUES,
            check: Check::CredentialTypes,
        },
        Catalogue {
            // The set `ComponentInfo$ComponentType`'s own documentation admits, which is
            // narrower than the enum shape that member targets — the shape is shared with
            // the read shapes, which report the type of every component this service
            // discovers (see `tests/all/declared_component_type_member_rule.rs`).
            case: "RegisterApplication ComponentsInfo ComponentType",
            member: "ComponentType",
            values: DECLARABLE_COMPONENT_TYPE_VALUES,
            check: Check::ComponentTypes,
        },
        Catalogue {
            case: "StartConfigurationChecks ConfigurationCheckIds",
            member: "ConfigurationCheckIds",
            values: CONFIGURATION_CHECK_TYPE_VALUES,
            check: Check::ListedValues,
        },
        Catalogue {
            case: "Filter Operator of every listing offering the model's enum",
            member: "Filter Operator",
            values: FILTER_OPERATOR_VALUES,
            check: Check::FilterOperator,
        },
        Catalogue {
            case: "ListApplications Filter Name",
            member: "Filter Name",
            values: FILTER_NAMES,
            check: Check::FilterName(FilterOperators::Modelled),
        },
        Catalogue {
            case: "ListConfigurationCheckOperations Filter Name",
            member: "Filter Name",
            values: CONFIGURATION_CHECK_FILTER_NAMES,
            check: Check::FilterName(FilterOperators::Modelled),
        },
        Catalogue {
            case: "ListOperations Filter Name",
            member: "Filter Name",
            values: OPERATION_FILTER_NAMES,
            check: Check::FilterName(FilterOperators::Modelled),
        },
        Catalogue {
            // The one listing that documents a single operator for its filters, so its
            // names are checked behind `FilterOperators::Only`.
            case: "ListOperationEvents Filter Name",
            member: "Filter Name",
            values: OPERATION_EVENT_FILTER_NAMES,
            check: Check::FilterName(FilterOperators::Only(FILTER_OPERATOR_EQUALS)),
        },
    ]
}

/// The values a member checked against `catalogue` must refuse: one no catalogue holds,
/// the empty value, the catalogue's own first value in the wrong case, every value of
/// another catalogue this one does not hold, and the whole catalogue sent as a single
/// value — each of them only where the catalogue does not hold it, since a catalogue of
/// one value holds its own join.
fn refused_values(catalogue: &[&str]) -> Vec<String> {
    let mut values = vec![UNCATALOGUED.to_string(), String::new()];
    if let Some(first) = catalogue.first() {
        for recased in [first.to_lowercase(), first.to_uppercase()] {
            if !catalogue.contains(&recased.as_str()) && !values.contains(&recased) {
                values.push(recased);
            }
        }
    }
    for row in catalogues() {
        for value in row.values {
            if !catalogue.contains(value) && !values.iter().any(|held| held == value) {
                values.push((*value).to_string());
            }
        }
    }
    // The whole catalogue as one value — which for a catalogue of ONE value IS that
    // value, and is then a value the member admits rather than one it refuses.
    let joined = catalogue.join(", ");
    if !catalogue.contains(&joined.as_str()) {
        values.push(joined);
    }
    values
}

/// The sentence this service refuses `value` for `member` with.
fn expected_refusal(member: &str, catalogue: &[&str], value: &str) -> String {
    format!(
        "{member} must be one of {}, but was {value}",
        catalogue.join(", ")
    )
}

/// RULE: one sentence words every refusal of a value outside a member's catalogue, and
/// every value the catalogue holds is accepted — whatever the member, and however many
/// values its catalogue has.
#[test]
fn one_sentence_words_every_catalogue_refusal() {
    for row in catalogues() {
        for value in row.values {
            let case = format!("{} {value}", row.case);
            let accepted = value_within_catalogue(row.member, row.values, value);
            assert!(
                accepted.is_ok(),
                "case {case:?}: a value the catalogue holds is accepted, got {accepted:?}"
            );
        }

        for value in refused_values(row.values) {
            let case = format!("{} {value:?}", row.case);
            let refusal = value_within_catalogue(row.member, row.values, &value)
                .expect_err("a value outside the catalogue is refused");
            let actual = refusal.message.unwrap_or_default();
            let expected = expected_refusal(row.member, row.values, &value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE, through the call the service really makes: a row's catalogue is the one this
/// service refuses that member against, so every value the catalogue holds is accepted by
/// the very call the handler (or the validation every filtered listing shares) makes, and
/// every value outside it is refused by that call with the one sentence — which is what
/// makes each of these rows a catalogue of this service rather than a list this suite
/// wrote.
#[test]
fn every_catalogue_is_decided_by_the_call_its_member_is_checked_with() {
    for row in catalogues() {
        for value in row.values {
            let case = format!("{} {value}", row.case);
            let accepted = row.check.apply(row.member, row.values, value);
            assert!(
                accepted.is_ok(),
                "case {case:?}: a value the catalogue holds is accepted, got {accepted:?}"
            );
        }

        for value in refused_values(row.values) {
            if row
                .check
                .carried_bound()
                .is_some_and(|bound| value.chars().count() > bound)
            {
                // Longer than the member can carry at all: refused for its length before
                // any catalogue is consulted.
                continue;
            }
            let case = format!("{} {value:?}", row.case);
            let refusal = row
                .check
                .apply(row.member, row.values, &value)
                .expect_err("a value outside the catalogue is refused");
            let actual = refusal.message.unwrap_or_default();
            let expected = expected_refusal(row.member, row.values, &value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE (the other half): a catalogue decides for its OWN member, so a value one member
/// admits is refused for a member whose catalogue does not hold it, and the refusal names
/// that member's own catalogue.
#[test]
fn a_catalogue_decides_for_its_own_member_alone() {
    let rows = catalogues();
    for row in &rows {
        for other in &rows {
            if other.case == row.case {
                continue;
            }
            for value in other
                .values
                .iter()
                .filter(|value| !row.values.contains(value))
            {
                let case = format!("{} sent {value:?} of {}", row.case, other.case);
                let refusal = value_within_catalogue(row.member, row.values, value)
                    .expect_err("another member's value is refused");
                let actual = refusal.message.unwrap_or_default();
                let expected = expected_refusal(row.member, row.values, value);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
                // The member whose catalogue DOES hold it serves it.
                let accepted = value_within_catalogue(other.member, other.values, value);
                assert!(
                    accepted.is_ok(),
                    "case {case:?}: {} admits {value:?}, got {accepted:?}",
                    other.case
                );
            }
        }
    }
}

/// Register `id` and look at `GetApplication` until the registration has settled, so the
/// application is up and owed nothing by the time a control call is made on it.
///
/// The emulator never sleeps: a change the clock owes is materialised by the first request
/// at or after its due instant, so this looks AGAIN rather than waiting a fixed time, and
/// fails only if the status never arrives.
async fn register_settled(emulator: &Emulator, id: &str, app_type: &str) -> Reply {
    let registered = emulator
        .send("/register-application", valid_registration(id, app_type))
        .await;
    assert_eq!(
        registered.status, 200,
        "case {id:?}: expected 200 from RegisterApplication, got {registered:?}"
    );
    let started_at = Instant::now();
    loop {
        let reply = emulator
            .send("/get-application", json!({"ApplicationId": id}))
            .await;
        if reply.status == 200 && reply.app_str("Status") == ACTIVATED {
            return registered;
        }
        assert!(
            started_at.elapsed() < POLL_DEADLINE,
            "case {id:?}: expected {id:?} to report Status {ACTIVATED}, got {reply:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One `Properties` member of the operation record `operation_id` names.
async fn recorded_property(emulator: &Emulator, operation_id: &str, member: &str) -> String {
    let reply = emulator
        .send("/get-operation", json!({"OperationId": operation_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {operation_id:?}: expected 200 from GetOperation, got {reply:?}"
    );
    reply
        .member("Operation")
        .and_then(|operation| operation.get("Properties"))
        .and_then(|properties| properties.get(member))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE, end to end: every value a member's catalogue holds is SERVED by the operation
/// that checks that member, and the call persists the value it was sent.
#[tokio::test]
async fn every_operation_serves_every_value_its_catalogue_holds() {
    let emulator = Emulator::new();

    // `ApplicationType`, through RegisterApplication.
    for app_type in APPLICATION_TYPE_VALUES {
        let id = format!("catalogue-{app_type}");
        let registered = register_settled(&emulator, &id, app_type).await;
        assert_eq!(
            registered.app_str("Type"),
            *app_type,
            "case {app_type:?}: expected the registration to report Type {app_type:?}, got \
             {registered:?}"
        );
        let fetched = emulator
            .send("/get-application", json!({"ApplicationId": id}))
            .await;
        assert_eq!(
            fetched.app_str("Type"),
            *app_type,
            "case {app_type:?}: expected GetApplication to report Type {app_type:?}, got \
             {fetched:?}"
        );
    }

    // `Filter$Name` and `Filter$Operator`, through ListApplications: every name this
    // listing reports crossed with every operator the model declares.
    for name in FILTER_NAMES {
        for operator in FILTER_OPERATOR_VALUES {
            let case = format!("ListApplications {name} {operator}");
            let reply = emulator
                .send(
                    "/list-applications",
                    json!({"Filters": [{"Name": name, "Value": "HANA", "Operator": operator}]}),
                )
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200, got {}: {:?}",
                reply.status, reply.body
            );
        }
    }

    // `BackintMode`, through UpdateApplicationSettings.
    for mode in BACKINT_MODE_VALUES {
        let id = format!("backint-{mode}");
        register_settled(&emulator, &id, "HANA").await;
        let reply = emulator
            .send(
                "/update-application-settings",
                json!({
                    "ApplicationId": id,
                    "Backint": {"BackintMode": mode, "EnsureNoBackupInProcess": true},
                }),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {mode:?}: expected 200 from UpdateApplicationSettings, got {reply:?}"
        );
        let operation_id = reply
            .member("OperationIds")
            .and_then(Value::as_array)
            .and_then(|ids| ids.first())
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let recorded = recorded_property(&emulator, &operation_id, "BackintMode").await;
        assert_eq!(
            recorded, *mode,
            "case {mode:?}: expected the record to report BackintMode {mode:?}, got {recorded:?}"
        );
    }

    // `StopConnectedEntity`, through StopApplication.
    for entity in CONNECTED_ENTITY_TYPE_VALUES {
        let id = format!("stop-{entity}");
        register_settled(&emulator, &id, "HANA").await;
        let reply = emulator
            .send(
                "/stop-application",
                json!({"ApplicationId": id, "StopConnectedEntity": entity}),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {entity:?}: expected 200 from StopApplication, got {reply:?}"
        );
        let operation_id = reply
            .member("OperationId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let recorded = recorded_property(&emulator, &operation_id, "StopConnectedEntity").await;
        assert_eq!(
            recorded, *entity,
            "case {entity:?}: expected the record to report StopConnectedEntity {entity:?}, got \
             {recorded:?}"
        );
    }
}

/// RULE, end to end: a value outside the catalogue a member admits is refused as
/// `ValidationException` (HTTP 400) by every operation that checks one. For an ENUM member
/// the boundary validator from the model reaches the request first and words the refusal
/// against the member, which is why the sentence itself is pinned above and here only on
/// the listing, whose filter-name catalogue no modelled constraint bounds.
#[tokio::test]
async fn every_operation_refuses_a_value_outside_its_catalogue() {
    let emulator = Emulator::new();
    let application = "catalogue-refusals";
    register_settled(&emulator, application, "HANA").await;

    let mut registration = valid_registration("uncatalogued-type", "HANA")
        .as_object()
        .cloned()
        .expect("a registration body is a JSON object");
    registration.insert("ApplicationType".into(), json!(UNCATALOGUED));

    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "RegisterApplication ApplicationType",
            "/register-application",
            Value::Object(registration),
        ),
        (
            "StopApplication StopConnectedEntity",
            "/stop-application",
            json!({"ApplicationId": application, "StopConnectedEntity": UNCATALOGUED}),
        ),
        (
            "UpdateApplicationSettings BackintMode",
            "/update-application-settings",
            json!({
                "ApplicationId": application,
                "Backint": {"BackintMode": UNCATALOGUED, "EnsureNoBackupInProcess": false},
            }),
        ),
    ];

    for (case, path, body) in rows {
        let reply = emulator.send(path, body).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected 400, got {}: {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
        );
        let actual = message(&reply);
        assert!(
            !actual.is_empty(),
            "case {case:?}: a refusal states what was wrong, got {reply:?}"
        );
    }

    // The listing's own refusal is the shared sentence, read off its own catalogue.
    let case = "ListApplications Filter Name";
    let reply = emulator
        .send(
            "/list-applications",
            json!({"Filters": [{"Name": UNCATALOGUED, "Value": "HANA", "Operator": "Equals"}]}),
        )
        .await;
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected 400, got {}: {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
    );
    let actual = message(&reply);
    let expected = expected_refusal("Filter Name", FILTER_NAMES, UNCATALOGUED);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
}
