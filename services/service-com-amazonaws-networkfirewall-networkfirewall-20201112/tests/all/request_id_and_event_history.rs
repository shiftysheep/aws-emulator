// SPDX-License-Identifier: CC0-1.0

//! What a response of this service NAMES, and what event history holds for the call it
//! answered.
//!
//! RULE: every response this service sends — a success, a modelled refusal and an answer no
//! handler produced alike — carries the header AWS names the request it answers in
//! (`x-amzn-RequestId`), whose value is a freshly minted lowercase 8-4-4-4-12 UUID, and every
//! control-plane call it SERVES is recorded in the account's event history as a management
//! event of this service's event source, carrying that very id as its `requestID` — so a
//! client holding a response finds the record of that very call.
//!
//! The rows span what the rule generalises over: which operation was called (a create whose
//! answer names the resource it made, a read of one resource, a listing, an update), both
//! outcomes a call can have (served, and refused with each of the refusal classes this
//! surface answers), both values of the recorded `readOnly`, an operation this emulator has
//! not implemented, and a target this model binds no operation to at all — the last two being
//! answers no handler produced, which name their request and leave no record.
//!
//! Every call goes over the wire as a client's would, and the records are read back out of the
//! SHARED log in the engine: the one store CloudTrail's `LookupEvents` reports. Nothing is
//! written to disk.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::harness::{
    error_code, error_message, is_uuid_form, minimal_policy_document, string_at, Answered, Harness,
    ACCOUNT, REGION, NOT_FOUND_MESSAGE,
};

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "network-firewall.amazonaws.com";

/// The `eventCategory` of a management (control-plane) event — the category event history
/// serves. Spelled here independently of the crate under test.
const EVENT_CATEGORY: &str = "Management";

/// The access-key id every request this harness signs presents (the `Credential=` of the
/// `Authorization` header `crate::harness::Harness::answered` builds). A record has to
/// attribute the call to the key the REQUEST carried.
const PRESENTED_AKID: &str = "AKIDEXAMPLE";

/// An `UpdateToken` no resource of this account is locked by, in the modelled
/// `^([0-9a-f]{8})-([0-9a-f]{4}-){3}([0-9a-f]{12})$` form so the refusal is the handler's own
/// and not the request boundary's.
const SUPERSEDED_TOKEN: &str = "00000000-0000-4000-8000-000000000000";

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    /// The `eventName`: the modelled operation the call was made to.
    event_name: &'static str,
    /// The id the response named its request by, which the record must name too.
    request_id: String,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// The `errorMessage` the record must carry — the sentence the caller was answered with,
    /// read off that very response rather than written here.
    error_message: Option<String>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs the record's `responseElements` must hold. EMPTY means the
    /// reported event must carry no response data at all: the member is null, which is how a
    /// reader tells "this call answered nothing" from "this call answered data".
    answered: Vec<(&'static str, Value)>,
}

/// Every record the shared log holds, newest last.
fn recorded(harness: &Harness) -> Vec<ManagementEvent> {
    let log = harness.engine().state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// The id the response named its request by — the value a client correlates with — asserted
/// to be there and to have the form AWS mints such an id in.
fn request_id(case: &str, answered: &Answered) -> String {
    let id = answered.request_id.clone().unwrap_or_else(|| {
        panic!("case {case:?}: the response must name the request it answers: {answered:?}")
    });
    assert!(
        is_uuid_form(&id),
        "case {case:?}: expected a lowercase 8-4-4-4-12 UUID, got {id:?}"
    );
    id
}

/// The ONE record naming request `request_id`.
fn joined_by_request_id<'a>(
    case: &str,
    records: &'a [ManagementEvent],
    request_id: &str,
) -> &'a ManagementEvent {
    let found: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.request_id == request_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {} among \
         {} records",
        found.len(),
        records.len()
    );
    found[0]
}

/// RULE, end to end: every answer names its request, and every served call is in event
/// history under that same id.
///
/// One suite rather than one per row because the rows share an account: each call is made on
/// the SAME service on the SAME engine, which is also what proves that the records of several
/// calls are distinguishable by the id each caller was answered under, and that no two callers
/// are handed one id.
#[tokio::test]
async fn every_answer_names_its_request_and_every_served_call_is_recorded() {
    let harness = Harness::new();
    let mut rows: Vec<Audited> = Vec::new();

    // A create whose answer names the resource it made: the ARN a client has to read out of
    // event history to join the record to the resource.
    let case = "a firewall policy create that was served";
    let created = harness
        .answered(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": "audited",
                "FirewallPolicy": minimal_policy_document(),
            }),
        )
        .await;
    assert_eq!(created.status, 200, "case {case:?}: {created:?}");
    let policy_arn = string_at(&created.body, &["FirewallPolicyResponse", "FirewallPolicyArn"])
        .to_string();
    rows.push(Audited {
        case,
        event_name: "CreateFirewallPolicy",
        request_id: request_id(case, &created),
        read_only: false,
        error_code: None,
        error_message: None,
        parameters: vec![("/firewallPolicyName", json!("audited"))],
        answered: vec![(
            "/firewallPolicyResponse/firewallPolicyArn",
            json!(policy_arn),
        )],
    });

    // A read of one resource: a reporting call, whose record carries no response document.
    let case = "a firewall policy describe that was served";
    let described = harness
        .answered(
            "DescribeFirewallPolicy",
            &json!({ "FirewallPolicyName": "audited" }),
        )
        .await;
    assert_eq!(described.status, 200, "case {case:?}: {described:?}");
    rows.push(Audited {
        case,
        event_name: "DescribeFirewallPolicy",
        request_id: request_id(case, &described),
        read_only: true,
        error_code: None,
        error_message: None,
        parameters: vec![("/firewallPolicyName", json!("audited"))],
        answered: Vec::new(),
    });

    // A listing: reporting too, and one whose request carried no member at all.
    let case = "a firewall policy listing that was served";
    let listed = harness.answered("ListFirewallPolicies", &json!({})).await;
    assert_eq!(listed.status, 200, "case {case:?}: {listed:?}");
    rows.push(Audited {
        case,
        event_name: "ListFirewallPolicies",
        request_id: request_id(case, &listed),
        read_only: true,
        error_code: None,
        error_message: None,
        parameters: Vec::new(),
        answered: Vec::new(),
    });

    // A create of another resource kind, whose answer names the rule group it made.
    let case = "a rule group create that was served";
    let rule_group = json!({ "RulesSource": { "RulesString":
        "pass icmp any any -> any any (msg:\"audited\"; sid:1; rev:1;)" } });
    let made = harness
        .answered(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": "audited",
                "Type": "STATEFUL",
                "Capacity": 10,
                "RuleGroup": rule_group,
            }),
        )
        .await;
    assert_eq!(made.status, 200, "case {case:?}: {made:?}");
    let group_arn = string_at(&made.body, &["RuleGroupResponse", "RuleGroupArn"]).to_string();
    rows.push(Audited {
        case,
        event_name: "CreateRuleGroup",
        request_id: request_id(case, &made),
        read_only: false,
        error_code: None,
        error_message: None,
        parameters: vec![
            ("/ruleGroupName", json!("audited")),
            ("/type", json!("STATEFUL")),
        ],
        answered: vec![("/ruleGroupResponse/ruleGroupArn", json!(group_arn))],
    });

    // A MUTATING call the handler refused on the optimistic lock: a call this account's API
    // answered, so event history holds it — under the code and the sentence the caller was
    // answered with, and with no response document.
    let case = "a rule group update refused on a superseded token";
    let stale = harness
        .answered(
            "UpdateRuleGroup",
            &json!({
                "RuleGroupArn": group_arn,
                "UpdateToken": SUPERSEDED_TOKEN,
                "RuleGroup": rule_group,
            }),
        )
        .await;
    assert_eq!(
        (stale.status, error_code(&stale.body).as_str()),
        (400, "InvalidTokenException"),
        "case {case:?}: {stale:?}"
    );
    rows.push(Audited {
        case,
        event_name: "UpdateRuleGroup",
        request_id: request_id(case, &stale),
        read_only: false,
        error_code: Some("InvalidTokenException"),
        error_message: Some(error_message(&stale.body)),
        parameters: vec![("/ruleGroupArn", json!(group_arn))],
        answered: Vec::new(),
    });

    // A create the handler refused because the account already holds that name: the class the
    // issue's recorded refusal of this operation carries.
    let case = "a firewall create refused as an invalid request";
    harness
        .answered(
            "CreateFirewall",
            &json!({
                "FirewallName": "audited",
                "FirewallPolicyArn": policy_arn,
                "VpcId": "vpc-1",
                "SubnetMappings": [{ "SubnetId": "subnet-1" }],
            }),
        )
        .await;
    let taken = harness
        .answered(
            "CreateFirewall",
            &json!({
                "FirewallName": "audited",
                "FirewallPolicyArn": policy_arn,
                "VpcId": "vpc-2",
                "SubnetMappings": [{ "SubnetId": "subnet-2" }],
            }),
        )
        .await;
    assert_eq!(
        (taken.status, error_code(&taken.body).as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: {taken:?}"
    );
    rows.push(Audited {
        case,
        event_name: "CreateFirewall",
        request_id: request_id(case, &taken),
        read_only: false,
        error_code: Some("InvalidRequestException"),
        error_message: Some(error_message(&taken.body)),
        parameters: vec![("/firewallName", json!("audited"))],
        answered: Vec::new(),
    });

    // A REPORTING call the handler refused: the record carries the operation's own `readOnly`
    // whatever the outcome was, beside the refusal the caller read.
    let case = "a describe of an absent firewall that was refused";
    let missing = harness
        .answered("DescribeFirewall", &json!({ "FirewallName": "absent" }))
        .await;
    assert_eq!(
        (missing.status, error_code(&missing.body).as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: {missing:?}"
    );
    assert_eq!(
        error_message(&missing.body),
        NOT_FOUND_MESSAGE,
        "case {case:?}: {missing:?}"
    );
    rows.push(Audited {
        case,
        event_name: "DescribeFirewall",
        request_id: request_id(case, &missing),
        read_only: true,
        error_code: Some("ResourceNotFoundException"),
        error_message: Some(error_message(&missing.body)),
        parameters: vec![("/firewallName", json!("absent"))],
        answered: Vec::new(),
    });

    let records = recorded(&harness);
    assert!(
        !records.is_empty(),
        "the calls above must leave records in the account's event history; found none"
    );
    for row in &rows {
        let case = row.case;
        let record = joined_by_request_id(case, &records, &row.request_id);
        let call = &record.call;
        assert_eq!(
            (
                call.event_name.as_str(),
                call.event_source.as_str(),
                call.aws_region.as_str(),
                record.event_category.as_str(),
            ),
            (row.event_name, EVENT_SOURCE, REGION, EVENT_CATEGORY),
            "case {case:?}: expected the call recorded as {:?} of {EVENT_SOURCE} in {REGION}, got \
             {call:?}",
            row.event_name
        );
        assert_eq!(
            call.read_only, row.read_only,
            "case {case:?}: expected readOnly {}, got {}",
            row.read_only, call.read_only
        );
        assert_eq!(
            (call.access_key_id.as_deref(), call.account_id.as_str()),
            (Some(PRESENTED_AKID), ACCOUNT),
            "case {case:?}: expected the record to name the key the request presented and the \
             account it was served for, got {:?} and {:?}",
            call.access_key_id,
            call.account_id
        );
        assert_eq!(
            call.error_code.as_deref(),
            row.error_code,
            "case {case:?}: expected errorCode {:?}, got {:?}",
            row.error_code,
            call.error_code
        );
        assert_eq!(
            call.error_message, row.error_message,
            "case {case:?}: expected errorMessage {:?}, got {:?}",
            row.error_message, call.error_message
        );
        for (pointer, expected) in &row.parameters {
            let found = call.request_parameters.pointer(pointer);
            assert_eq!(
                found,
                Some(expected),
                "case {case:?}: expected requestParameters{pointer} to be {expected}, got \
                 {found:?} in {}",
                call.request_parameters
            );
        }
        // The document CloudTrail reports for the event: what `LookupEvents` serves, and so
        // what a client reads the call, its parameters and its outcome out of.
        let document = record.to_cloudtrail_event_json();
        assert_eq!(
            (&document["eventName"], &document["eventSource"]),
            (&json!(row.event_name), &json!(EVENT_SOURCE)),
            "case {case:?}: the reported document must name the operation and this service's \
             event source, got {document}"
        );
        let answered = &document["responseElements"];
        if row.answered.is_empty() {
            assert!(
                answered.is_null(),
                "case {case:?}: a call that answered no data must be reported with no response \
                 elements, got {answered}"
            );
        } else {
            for (pointer, expected) in &row.answered {
                let found = answered.pointer(pointer);
                assert_eq!(
                    found,
                    Some(expected),
                    "case {case:?}: expected responseElements{pointer} to be {expected}, got \
                     {found:?} in {answered}"
                );
            }
        }
    }

    // No two callers were handed one id: the correlation key is per REQUEST.
    let mut ids: Vec<&str> = rows.iter().map(|row| row.request_id.as_str()).collect();
    ids.sort_unstable();
    let minted = ids.len();
    ids.dedup();
    assert_eq!(
        ids.len(),
        minted,
        "expected one id per request, got {ids:?} for {minted} calls"
    );
}

/// RULE, on the answers NO handler produced: those name their request too, and leave no record
/// — event history holds the calls an account's APIs actually served.
///
/// The rows are the two ways a request reaches this service without reaching an operation: a
/// target this model binds no operation to, and an operation this emulator has not
/// implemented. WHAT either is answered with is another rule and another suite's (the
/// not-implemented channel is `crate::scaffolded`'s): asserted here is only that such an
/// answer is a refusal which names its request and leaves event history alone.
#[tokio::test]
async fn an_answer_no_handler_produced_still_names_its_request() {
    let harness = Harness::new();
    // (the case, the target, the body)
    let rows: &[(&str, &str, Value)] = &[
        (
            "a target this model binds no operation to",
            "NoSuchOperation",
            json!({}),
        ),
        (
            "an operation this emulator has not implemented",
            "DescribeFirewallMetadata",
            json!({ "FirewallArn": "arn:aws:network-firewall:eu-west-1:000000000000:firewall/x" }),
        ),
    ];

    for (case, target, body) in rows {
        let answered = harness.answered(target, body).await;
        assert!(
            answered.status >= 400,
            "case {case:?}: expected a request no operation serves to be refused, got {answered:?}"
        );
        let id = request_id(case, &answered);
        let records = recorded(&harness);
        assert!(
            records.iter().all(|record| record.request_id != id),
            "case {case:?}: a call no operation served must leave no record, got one naming {id:?}"
        );
    }
}
