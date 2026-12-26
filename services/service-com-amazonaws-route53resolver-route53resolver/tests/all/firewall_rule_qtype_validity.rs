// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the `Qtype` a DNS Firewall rule write or rule selector carries, driven
//! over the wire through the router the emulator serves in production.
//!
//! The RULE asserted here: the VALUE of a member the request carries is judged before the
//! resources the request names are resolved, so a `Qtype` that names no DNS query type the
//! service evaluates is refused for itself — a `ValidationException` stating the service's
//! sentence for that fault — whatever the rule group, the domain list or the rule the request
//! named, and in a batch operation that refusal is the entry's own error row inside the served
//! body rather than the answer to the whole call.
//!
//! What counts as naming a query type is the allowed-value list of `FirewallRule$Qtype`
//! (`smithy_query(query="doc",shape="FirewallRule",member="Qtype")`): the thirteen mnemonics it
//! names, plus the generic `TYPENUMBER` form it admits for "the DNS type ID … where the NUMBER
//! can be 1-65534".
//!
//! The rows differ along what the rule generalises over: the operation that carries the member
//! (the three that write one rule and the three that carry entries for several), and the FORM
//! the value takes — a mnemonic the list does not name, the numeric form past each published
//! bound, and the numeric form carrying no number at all. The admitted set is covered the other
//! way round too: every published mnemonic and each published bound of the numeric form is
//! created and read back, so the refusal above is about values outside the set and not about
//! the member having become unusable.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53resolver_route53resolver::state::RSLVR_CODE_FIREWALL_RULE_QTYPE_NOT_VALID;

use super::harness::{call, emulator, error_type, ok, string_member};

/// An id of the shape this service mints for a rule group that the store holds nothing under,
/// so a request naming it resolves to nothing: the second fault each precedence row carries.
const UNRESOLVABLE_RULE_GROUP_ID: &str = "rslvr-frg-ffffffffffffffff";

/// The DNS query types `FirewallRule$Qtype` names as allowed values, in the order its doc
/// lists them
/// (`smithy_query(query="doc",shape="FirewallRule",member="Qtype")`), plus the two published
/// bounds of the generic form that member also admits ("the NUMBER can be 1-65534").
const ADMITTED_QTYPES: &[&str] = &[
    "A", "AAAA", "CAA", "CNAME", "DS", "MX", "NAPTR", "NS", "PTR", "SOA", "SPF", "SRV", "TXT",
    "TYPE1", "TYPE65534",
];

/// Values that name no DNS query type of that set, each within the length the model bounds
/// `Qtype` to, so what refuses them is the service and not the front door's constraint walk:
/// mnemonics of real record types the allowed-value list does not name, the numeric form one
/// past each published bound, the numeric form with no number and with no prefix.
const UNEVALUATED_QTYPES: &[&str] = &[
    "ANY", "HTTPS", "TYPE0", "TYPE65535", "TYPE", "TYPEAAAA", "28",
];

/// A value of the generic numeric form that names a type but is LONGER than the length the
/// model bounds `Qtype` to (`smithy_query(query="shape",shape="Qtype")` — 1 to 16): the one row
/// past that published bound.
const OVERLONG_QTYPE: &str = "TYPE000000000000001";

/// The sentence the service states for a `Qtype` it does not evaluate: its error code for that
/// fault and fixed text, with nothing of the request inside it.
fn qtype_not_valid_sentence() -> String {
    format!("[{RSLVR_CODE_FIREWALL_RULE_QTYPE_NOT_VALID}] The Qtype is not valid.")
}

/// The sentence a refusal states, read from either casing of the member the awsJson error body
/// carries it under.
fn refusal_sentence(body: &Value) -> String {
    string_member(body, "Message") + &string_member(body, "message")
}

/// Create one rule group and answer the id Route 53 Resolver minted for it.
async fn rule_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    )
}

/// Create one domain list and answer the id Route 53 Resolver minted for it.
async fn domain_list(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("list-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers with the FirewallDomainList"),
        "Id",
    )
}

/// The rules the named group holds, as `ListFirewallRules` reports them.
async fn listed_rules(router: &MultiServiceRouter, group_id: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group_id }),
    )
    .await;
    listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The request each operation that writes or selects ONE rule carries for the query type
/// `qtype`, against the rule group `group_id` and the domain list `list_id`.
fn single_rule_request(operation: &str, group_id: &str, list_id: &str, qtype: &str) -> Value {
    let mut request = json!({
        "FirewallRuleGroupId": group_id,
        "FirewallDomainListId": list_id,
        "Qtype": qtype,
    });
    let object = request.as_object_mut().expect("the request is an object");
    if operation == "CreateFirewallRule" {
        object.insert("CreatorRequestId".to_string(), json!(format!("qtype-{qtype}")));
        object.insert("Name".to_string(), json!("qtype-row"));
        object.insert("Priority".to_string(), json!(101));
        object.insert("Action".to_string(), json!("ALERT"));
    }
    if operation == "UpdateFirewallRule" {
        object.insert("Action".to_string(), json!("ALERT"));
    }
    request
}

/// The request each batch operation carries for ONE entry naming the query type `qtype`,
/// beside the member its served body reports that entry's refusal in.
fn batch_request(operation: &str, group_id: &str, list_id: &str, qtype: &str) -> (Value, &'static str) {
    let mut entry = json!({
        "FirewallRuleGroupId": group_id,
        "FirewallDomainListId": list_id,
        "Qtype": qtype,
    });
    let object = entry.as_object_mut().expect("the entry is an object");
    match operation {
        "BatchCreateFirewallRule" => {
            object.insert("CreatorRequestId".to_string(), json!(format!("batch-{qtype}")));
            object.insert("Name".to_string(), json!("qtype-batch"));
            object.insert("Priority".to_string(), json!(501));
            object.insert("Action".to_string(), json!("ALERT"));
            (
                json!({ "CreateFirewallRuleEntries": [entry] }),
                "CreateErrors",
            )
        }
        "BatchUpdateFirewallRule" => {
            object.insert("Action".to_string(), json!("ALERT"));
            (
                json!({ "UpdateFirewallRuleEntries": [entry] }),
                "UpdateErrors",
            )
        }
        _ => (
            json!({ "DeleteFirewallRuleEntries": [entry] }),
            "DeleteErrors",
        ),
    }
}

/// A `Qtype` naming no query type the service evaluates is refused for ITSELF, before the rule
/// group the request names is resolved: every row names a group the account does not hold, and
/// the answer is the validation refusal and not the missing group.
#[tokio::test]
async fn a_qtype_naming_no_query_type_is_refused_before_the_named_resources_are_resolved() {
    let router = emulator();
    let expected = qtype_not_valid_sentence();

    for operation in [
        "CreateFirewallRule",
        "UpdateFirewallRule",
        "DeleteFirewallRule",
    ] {
        for qtype in UNEVALUATED_QTYPES {
            let case = format!("{operation} with Qtype {qtype:?}");
            let (status, refusal) = call(
                &router,
                operation,
                single_rule_request(
                    operation,
                    UNRESOLVABLE_RULE_GROUP_ID,
                    "rslvr-fdl-ffffffffffffffff",
                    qtype,
                ),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: the request must be refused with HTTP 400, got {status}: {refusal}"
            );
            assert!(
                error_type(&refusal).contains("ValidationException"),
                "case {case:?}: the refusal must be a ValidationException, got {refusal}"
            );
            assert_eq!(
                refusal_sentence(&refusal),
                expected,
                "case {case:?}: unexpected sentence, got {refusal}"
            );
        }
    }
}

/// In a batch, the entry carrying such a `Qtype` is refused in the served body: the call
/// answers HTTP 200 with that entry's error row, stating the same code and the same sentence
/// the single operation answers with, and nothing of the group changes.
#[tokio::test]
async fn a_batch_entry_reports_an_unevaluated_qtype_as_its_own_validation_error() {
    let router = emulator();
    let group = rule_group(&router, "qtype-batch").await;
    let list = domain_list(&router, "qtype-batch").await;
    ok(
        &router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": "qtype-batch-rule",
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": list,
            "Name": "qtype-batch-rule",
            "Priority": 110,
            "Action": "ALERT",
            "Qtype": "AAAA",
        }),
    )
    .await;
    let expected = qtype_not_valid_sentence();

    for operation in [
        "BatchCreateFirewallRule",
        "BatchUpdateFirewallRule",
        "BatchDeleteFirewallRule",
    ] {
        for qtype in UNEVALUATED_QTYPES {
            let case = format!("{operation} with Qtype {qtype:?}");
            let (request, errors_member) = batch_request(operation, &group, &list, qtype);
            let (status, body) = call(&router, operation, request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a batch reports an entry's refusal in its body, got {status}: \
                 {body}"
            );
            let errors = body
                .get(errors_member)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                errors.len(),
                1,
                "case {case:?}: the body must carry one {errors_member} row, got {body}"
            );
            assert_eq!(
                string_member(&errors[0], "Code"),
                "ValidationException",
                "case {case:?}: the row must state the validation code, got {body}"
            );
            assert_eq!(
                string_member(&errors[0], "Message"),
                expected,
                "case {case:?}: unexpected sentence in the row, got {body}"
            );

            // The refused entry wrote nothing: the group still holds exactly the one rule it
            // was created with, with the query type that rule evaluates.
            let held = listed_rules(&router, &group).await;
            let qtypes: Vec<String> = held
                .iter()
                .map(|rule| string_member(rule, "Qtype"))
                .collect();
            assert_eq!(
                qtypes,
                vec!["AAAA".to_string()],
                "case {case:?}: a refused entry must leave the group's rules alone, got {held:?}"
            );
        }
    }
}

/// A value past the length the model bounds `Qtype` to is refused at the front door, as the
/// constraint the model declares for the member — one past the published bound, the row that
/// pins where the model's own judgement ends and the service's begins.
#[tokio::test]
async fn a_qtype_past_the_modelled_length_is_refused_for_the_constraint() {
    let router = emulator();
    let group = rule_group(&router, "qtype-length").await;
    let list = domain_list(&router, "qtype-length").await;

    let (request, _) = batch_request("BatchDeleteFirewallRule", &group, &list, OVERLONG_QTYPE);
    let (status, body) = call(&router, "BatchDeleteFirewallRule", request).await;
    let case = format!("a batch delete naming the query type {OVERLONG_QTYPE:?}");
    assert_eq!(
        status, 400,
        "case {case:?}: a value past the modelled length is refused, got {status}: {body}"
    );
    assert!(
        error_type(&body).contains("ValidationException"),
        "case {case:?}: the refusal must be a ValidationException, got {body}"
    );
    assert!(
        refusal_sentence(&body).contains("16"),
        "case {case:?}: the refusal must state the length the member is bounded to, got {body}"
    );
}

/// The other way round: EVERY query type the allowed-value list names, and each published bound
/// of the generic numeric form, is a query type a rule is created with and reports back — so
/// the refusal above is about the values outside that set.
#[tokio::test]
async fn every_published_query_type_is_a_rule_the_service_stores() {
    let router = emulator();
    let group = rule_group(&router, "qtype-admitted").await;
    let list = domain_list(&router, "qtype-admitted").await;

    for (index, qtype) in ADMITTED_QTYPES.iter().enumerate() {
        let case = format!("a rule evaluating {qtype:?}");
        let created = ok(
            &router,
            "CreateFirewallRule",
            json!({
                "CreatorRequestId": format!("admitted-{qtype}"),
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Name": format!("admitted-{qtype}"),
                // Unique within the group, as a rule's priority has to be.
                "Priority": 200 + i64::try_from(index).expect("the row count fits an i64"),
                "Action": "ALERT",
                "Qtype": qtype,
            }),
        )
        .await;
        let rule = created
            .get("FirewallRule")
            .unwrap_or_else(|| panic!("case {case:?}: the create answers with the FirewallRule"));
        assert_eq!(
            string_member(rule, "Qtype"),
            *qtype,
            "case {case:?}: the rule must report the query type it was created with, got {rule}"
        );
    }

    // Read back through the listing: one rule per published query type, each reporting the
    // spelling it was written with.
    let mut held: Vec<String> = listed_rules(&router, &group)
        .await
        .iter()
        .map(|rule| string_member(rule, "Qtype"))
        .collect();
    held.sort();
    let mut expected: Vec<String> = ADMITTED_QTYPES.iter().map(|q| (*q).to_string()).collect();
    expected.sort();
    assert_eq!(
        held, expected,
        "the group must hold one rule per published query type, got {held:?}"
    );
}
