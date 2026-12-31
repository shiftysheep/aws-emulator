// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a boundary constraint refusal's clause, and the ORDER its clauses are
//! stated in — the two halves of that message the request decides rather than the model.
//!
//! RULE A (the value half): a constraint clause states the value the request CARRIED at the
//! member it is about, whatever shape that member targets. A LIST is stated as the list the
//! request carried — `[]` for an empty one, and otherwise its elements in position order
//! inside brackets, a structure element printed under its own shape's name over the members
//! that shape declares (`<Shape>(<member>=<value>, …)`). The clause names no value only where
//! there is none to name: a member the request left out.
//!
//! RULE B (the clause order): where ONE member broke two constraints, the EXPRESSION it must
//! match is stated before every other requirement of that member, because the expression is
//! the shape of the value and every other requirement is a bound on it. The members themselves
//! stay in the order the validating walk found them, and the envelope counts the clauses as it
//! always did.
//!
//! RULE C (the value set order): a refusal of a value outside an enumerated type lists that
//! type's admissible values in the order the table holding them is WALKED — which is neither
//! the model's declaration order nor the values sorted. `error_message_rules.rs` spans that
//! rule over the enums bound directly to a member; the row here reaches it through a member of
//! a structure NESTED inside a list, so the rule is shown to belong to the TYPE rather than to
//! a binding.
//!
//! Each suite is a TABLE whose rows differ along what its rule generalizes over: rule A over
//! the collection's element shape (a scalar-membered structure, a structure carrying a nested
//! list), its size (empty, and one past a declared ceiling), which bound it broke (the floor
//! and the ceiling), and the operation and member it travelled on; rule B over the constraint
//! the member broke beside its expression (a length floor and a length ceiling), the member
//! and the operation. Rules A and B are stated by a layer standing in front of EVERY operation
//! this model binds, and that census is read off the model itself
//! ([`every_modelled_operation_is_served_behind_the_quoting_layer`]).

use serde_json::{json, Value};
use service_com_amazonaws_networkflowmonitor_networkflowmonitor as nfm;

use crate::error_message_rules::{assert_validation, one_validation_error};
use crate::harness::{client_token, Emulator, REGION};

/// The whole message a refusal of TWO constraints of one member carries, in the order rule B
/// states them.
fn two_validation_errors(value: &str, member: &str, first: &str, second: &str) -> String {
    format!(
        "2 validation errors detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {first}; Value '{value}' at '{member}' failed to satisfy constraint: \
         {second}"
    )
}

/// `elements` as a clause renders a list: the elements in position order, comma-separated,
/// inside brackets.
fn rendered_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// One `PerformanceMonitorTarget` as the wire carries it, and as a clause renders it: the two
/// members the shape declares (`type`, `identifier`) in declaration order
/// (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
fn performance_target(index: usize) -> (Value, String) {
    let identifier = format!("arn:aws:ec2:{REGION}:000000000000:vpc/vpc-{index:08}");
    (
        json!({ "type": "AWS::EC2::VPC", "identifier": identifier }),
        format!("PerformanceMonitorTarget(type=AWS::EC2::VPC, identifier={identifier})"),
    )
}

/// One `FilterParameter` as the wire carries it, and as a clause renders it: the three members
/// the shape declares (`field`, `operator`, `values`) in declaration order, the nested list
/// rendered as a list
/// (`smithy_query(query="shape",shape="FilterParameter")`).
fn filter_parameter(index: usize) -> (Value, String) {
    let field = format!("local_az_id_{index}");
    let value = format!("use1-az{index}");
    (
        json!({ "field": field, "operator": "EQUALS", "values": [value.clone()] }),
        format!("FilterParameter(field={field}, operator=EQUALS, values=[{value}])"),
    )
}

/// RULE A over an EMPTY collection: the clause states `[]`, the list the request carried,
/// rather than dropping its value half.
///
/// The rows differ along the operation and the member — `targets` on
/// `CreatePerformanceMonitor` (`@length(1..100)`, `@required`), `resourcesToAdd` on
/// `UpdateScope` (`@length(1..1000)`) and `localResources` on `CreateMonitor`
/// (`@length(1..)`) — and so along the element shape each list declares, which an empty list
/// carries none of. Each list's own floor is the bound broken, read from the model
/// (`smithy_query(query="operation",operation="CreatePerformanceMonitor,UpdateScope,
/// CreateMonitor")`).
///
/// `UpdateScope` is called on a scope id nothing was created under on purpose: the constraint
/// is applied at the request BOUNDARY, ahead of any handler, so which scope the id names
/// cannot change the clause.
#[tokio::test]
async fn an_empty_collection_is_quoted_as_the_empty_list() {
    let emulator = Emulator::new();

    // (case, the answer, the member the clause names, the floor it broke)
    let rows = [
        (
            "CreatePerformanceMonitor.targets, floor 1",
            emulator
                .create_performance_monitor(json!({
                    "monitorName": "empty-targets-probe",
                    "targets": [],
                }))
                .await,
            "targets",
            1,
        ),
        (
            "UpdateScope.resourcesToAdd, floor 1",
            emulator
                .update_scope(
                    "00000000-0000-4000-8000-000000000001",
                    json!({ "resourcesToAdd": [] }),
                )
                .await,
            "resourcesToAdd",
            1,
        ),
        (
            "CreateMonitor.localResources, floor 1",
            emulator
                .create_monitor(json!({
                    "monitorName": "empty-local-resources-probe",
                    "localResources": [],
                    "scopeArn": format!(
                        "arn:aws:networkflowmonitor:{REGION}:000000000000:scope/\
                         00000000-0000-4000-8000-000000000001"
                    ),
                }))
                .await,
            "localResources",
            1,
        ),
    ];

    for (case, answer, member, floor) in rows {
        assert_validation(
            case,
            &answer,
            &one_validation_error(
                "[]",
                member,
                &format!("Member must have length greater than or equal to {floor}"),
            ),
        );
    }
}

/// RULE A over a collection one element PAST its declared ceiling: the clause states the whole
/// list the request carried, each structure element printed under its own shape's name.
///
/// The rows differ along the element shape — a `PerformanceMonitorTarget`, whose members are
/// scalars, and a `FilterParameter`, which carries a nested LIST — and along the ceiling
/// itself: `targetsToAdd` on `UpdatePerformanceMonitor` admits 100 and `filterParameters` on
/// `StartQueryPerformanceMonitor` admits 10
/// (`smithy_query(query="operation",operation="UpdatePerformanceMonitor,
/// StartQueryPerformanceMonitor")`). The expected list is built from the SAME values the
/// request sends, so the clause is asserted to echo the request rather than any one recorded
/// value.
#[tokio::test]
async fn a_collection_past_its_ceiling_is_quoted_as_the_list_the_request_carried() {
    let emulator = Emulator::new();

    let targets: Vec<(Value, String)> = (0..101).map(performance_target).collect();
    let answer = emulator
        .update_performance_monitor(
            "any-performance-monitor",
            json!({
                "targetsToAdd": targets.iter().map(|(sent, _)| sent.clone()).collect::<Vec<_>>(),
            }),
        )
        .await;
    assert_validation(
        "UpdatePerformanceMonitor.targetsToAdd, one past the ceiling of 100",
        &answer,
        &one_validation_error(
            &rendered_list(
                &targets
                    .iter()
                    .map(|(_, rendered)| rendered.clone())
                    .collect::<Vec<_>>(),
            ),
            "targetsToAdd",
            "Member must have length less than or equal to 100",
        ),
    );

    let filters: Vec<(Value, String)> = (0..11).map(filter_parameter).collect();
    let answer = emulator
        .start_performance_query(
            "any-performance-monitor",
            json!({
                "startTime": "2026-01-01T00:00:00Z",
                "endTime": "2026-01-01T01:00:00Z",
                "queryType": "TOP_PATHS",
                "filterParameters":
                    filters.iter().map(|(sent, _)| sent.clone()).collect::<Vec<_>>(),
            }),
        )
        .await;
    assert_validation(
        "StartQueryPerformanceMonitor.filterParameters, one past the ceiling of 10",
        &answer,
        &one_validation_error(
            &rendered_list(
                &filters
                    .iter()
                    .map(|(_, rendered)| rendered.clone())
                    .collect::<Vec<_>>(),
            ),
            "filterParameters",
            "Member must have length less than or equal to 10",
        ),
    );
}

/// RULE A's boundary: a list the request carried WITHIN its bounds is not quoted anywhere,
/// because no clause is stated about it at all.
///
/// The one element is outside its own `@pattern`, so the refusal names the ELEMENT's member
/// and not the list: restoring a collection's value half must not move a clause from the
/// element to the collection.
#[tokio::test]
async fn a_list_within_its_bounds_earns_no_clause_of_its_own() {
    let emulator = Emulator::new();
    let answer = emulator
        .create_performance_monitor(json!({
            "monitorName": "within-bounds-probe",
            "targets": [{ "type": "AWS::EC2::VPC", "identifier": "not-an-arn-but-long-enough" }],
        }))
        .await;
    let message = answer.sentence();
    assert_eq!(
        answer.status, 400,
        "a nested value outside its pattern must be refused: got {} with body {}",
        answer.status, answer.body
    );
    assert!(
        message.starts_with("1 validation error detected: Value 'not-an-arn-but-long-enough' at '")
            && message.contains("identifier")
            && message.ends_with(
                "failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: arn:.*"
            ),
        "expected the clause to name the element's own member, got {message:?}"
    );
}

/// RULE B: one member that broke its expression AND a length bound is reported with the
/// EXPRESSION clause first.
///
/// The rows differ along the length bound the value broke beside the expression — a floor on a
/// value too short and a ceiling on one too long — along the member (`clientToken`, targeting
/// `UuidString` len 36..36, and `monitorName`, targeting `ResourceName` len 1..255) and along
/// the operation that carried it. The expressions are the model's own, quoted as this service
/// quotes one (without the whole-value anchors, `error_message_rules.rs` rule 5):
/// `smithy_query(query="shape",shape="UuidString")` and
/// `smithy_query(query="operation",operation="CreateMonitor")`.
#[tokio::test]
async fn a_members_expression_clause_is_stated_before_its_length_clause() {
    /// `UuidString`'s expression, quoted as this service quotes one.
    const TOKEN_PATTERN: &str = "Member must satisfy regular expression pattern: \
                                 [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";
    /// `ResourceName`'s expression, quoted the same way.
    const NAME_PATTERN: &str =
        "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";
    let scope_arn = format!(
        "arn:aws:networkflowmonitor:{REGION}:000000000000:scope/\
         00000000-0000-4000-8000-000000000001"
    );
    // A token outside the expression and one character past the only length `UuidString`
    // admits, so the ceiling is the bound it broke.
    let over_long_token = "Z".repeat(37);

    let emulator = Emulator::new();

    // (case, the answer, the value echoed, the member, the expression clause, the length
    // clause)
    let rows = [
        (
            "CreateMonitor.clientToken, too short and outside the expression",
            emulator
                .create_monitor(json!({
                    "monitorName": "clause-order-probe",
                    "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-1" }],
                    "scopeArn": scope_arn.clone(),
                    "clientToken": "not-a-uuid",
                }))
                .await,
            "not-a-uuid".to_string(),
            "clientToken",
            TOKEN_PATTERN,
            "Member must have length greater than or equal to 36",
        ),
        (
            "UpdatePerformanceMonitor.clientToken, too long and outside the expression",
            emulator
                .update_performance_monitor(
                    "any-performance-monitor",
                    json!({ "clientToken": over_long_token.clone() }),
                )
                .await,
            over_long_token.clone(),
            "clientToken",
            TOKEN_PATTERN,
            "Member must have length less than or equal to 36",
        ),
        (
            "CreatePerformanceMonitor.monitorName, empty and outside the expression",
            emulator
                .create_performance_monitor(json!({
                    "monitorName": "",
                    "targets": [performance_target(0).0],
                    "clientToken": client_token(7),
                }))
                .await,
            String::new(),
            "monitorName",
            NAME_PATTERN,
            "Member must have length greater than or equal to 1",
        ),
    ];

    for (case, answer, value, member, expression, length) in rows {
        assert_validation(
            case,
            &answer,
            &two_validation_errors(&value, member, expression, length),
        );
        // The rule is about ORDER, so the other order must not be what the message states.
        let other_order = two_validation_errors(&value, member, length, expression);
        assert_ne!(
            answer.sentence(),
            other_order,
            "case {case:?}: expected the expression clause first, got {:?}",
            answer.sentence()
        );
    }
}

/// This crate's own copy of the service model, embedded at compile time — the same snapshot the
/// routing table is generated from, so the census below is read off the model instead of
/// carrying a copy of the answer.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json"
));

/// Every operation the model declares, by its shape's short name, sorted.
fn modelled_operations() -> Vec<String> {
    let model: Value = serde_json::from_str(MODEL).expect("the model snapshot parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model snapshot declares shapes");
    let mut found: Vec<String> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .filter_map(|(id, _)| Some(id.split('#').next_back()?.to_string()))
        .collect();
    found.sort();
    found
}

/// RULES A and B hold for every operation of this service rather than for the ones a recording
/// covers, because the layer that states the value half stands in front of all of them: an
/// operation it does not wrap would word one request's refusal differently from its neighbours.
///
/// The census is the MODEL's, not a judgement call: it is read off this crate's own
/// `smithy-model/` and checked in BOTH directions, so an operation the model gains and the
/// wrapper table has no entry for is a failure rather than a silent bypass.
#[test]
fn every_modelled_operation_is_served_behind_the_quoting_layer() {
    let modelled = modelled_operations();
    assert!(
        !modelled.is_empty(),
        "the model must declare operations; found none"
    );
    let wrapped = nfm::service::quoted_values::quoting_table(&std::sync::Arc::new(()));
    for operation in &modelled {
        assert!(
            wrapped.contains_key(operation.as_str()),
            "case {operation:?}: the model declares this operation, but the quoting table has \
             no entry for it"
        );
    }
    let mut registered: Vec<String> = wrapped.keys().map(|name| (*name).to_string()).collect();
    registered.sort();
    assert_eq!(
        registered, modelled,
        "expected the quoting table to name exactly the modelled operations, got {registered:?}"
    );
}

/// RULE C through a member of a structure NESTED inside a list: the value set of
/// `MonitorRemoteResourceType` is listed in the order its table is walked, which is neither
/// the model's declaration order nor the values sorted.
///
/// The declared order is `AWS::EC2::VPC, AWS::AvailabilityZone, AWS::EC2::Subnet,
/// AWS::AWSService, AWS::Region` (`smithy_query(query="shape",
/// shape="MonitorRemoteResourceType")`). The member PATH of a nested value is the framework's
/// to spell, so this asserts the clause around it rather than that spelling.
#[tokio::test]
async fn a_nested_enums_value_set_is_listed_in_walked_order() {
    /// The order the clause lists the type's values in.
    const LISTED: &str = "[AWS::AvailabilityZone, AWS::Region, AWS::EC2::VPC, AWS::EC2::Subnet, \
                          AWS::AWSService]";
    /// The order the model declares them in.
    const DECLARED: &str = "[AWS::EC2::VPC, AWS::AvailabilityZone, AWS::EC2::Subnet, \
                            AWS::AWSService, AWS::Region]";
    /// The values sorted.
    const SORTED: &str = "[AWS::AWSService, AWS::AvailabilityZone, AWS::EC2::Subnet, \
                          AWS::EC2::VPC, AWS::Region]";

    let emulator = Emulator::new();
    let answer = emulator
        .update_monitor(
            "any-monitor",
            json!({
                "remoteResourcesToRemove": [
                    { "type": "AWS::EC2::VPC", "identifier": "vpc-1" },
                    { "type": "AWS::EC2::Instance", "identifier": "i-1" },
                ],
            }),
        )
        .await;
    assert_eq!(
        answer.status, 400,
        "a nested enum outside its value set must be refused: got {} with body {}",
        answer.status, answer.body
    );
    let message = answer.sentence();
    assert!(
        message.starts_with("1 validation error detected: Value 'AWS::EC2::Instance' at '")
            && message.contains("remoteResourcesToRemove")
            && message.ends_with(&format!(
                "failed to satisfy constraint: Member must satisfy enum value set: {LISTED}"
            )),
        "expected the walked value set, got {message:?}"
    );
    assert!(
        !message.contains(DECLARED) && !message.contains(SORTED),
        "expected neither the declared nor the sorted order, got {message:?}"
    );
}
