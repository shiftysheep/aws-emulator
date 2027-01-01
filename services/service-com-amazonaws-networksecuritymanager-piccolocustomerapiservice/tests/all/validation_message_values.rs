// SPDX-License-Identifier: CC0-1.0

//! What a `ValidationException` of this service QUOTES, and WHERE it states a constraint
//! broken inside a collection.
//!
//! RULE under test, in two halves, both properties of the service rather than of one
//! operation:
//!
//! 1. A constraint clause quotes the value the request carried, WHOLE and however long it
//!    was: `Value '<the whole submitted value>' at '<member>' failed to satisfy constraint:
//!    <requirement>`. The value is the only place a refusal reports the request's own input
//!    back, so a client comparing it against what it sent has to find its own value there —
//!    never a bounded prefix with a marker naming the value's byte count, which is a
//!    rendering of the serving framework and not text AWS emits.
//! 2. A constraint broken by one ELEMENT of a collection is stated at the COLLECTION MEMBER
//!    — the member path the API's own input vocabulary names, with no element position and
//!    no `member` step — quoting the collection that member held and listing every
//!    constraint the ELEMENT shape declares inside `Member must satisfy constraint: [ … ]`.
//!    So a client is told the whole set a value has to satisfy rather than the one
//!    constraint that happened to fail first, and two offending elements of one collection
//!    are ONE validation error about one member.
//!
//! The rows below span what the rule generalises over rather than the one request a
//! recording holds: which member and which operation carried the value, how far past its
//! bound it was, which binding carried it (a body member, a nested body member, a query
//! parameter), which constraint class the element broke, how many elements the collection
//! held and how deep in the request it sat.

use std::sync::Arc;

use service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// What a caller sees: the HTTP facts it branches on plus the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    json: serde_json::Value,
}

impl Reply {
    /// The `message` member of a refusal.
    fn message(&self, case: &str) -> String {
        self.json["message"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a refusal states a message, got {:?}", self.json))
            .to_string()
    }
}

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "network-security-manager.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/us-east-1/\
                 network-security-manager/aws4_request, SignedHeaders=host, Signature=0",
            )
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let json = if raw.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null)
        };
        Reply {
            status,
            error_code,
            json,
        }
    }
}

/// The marker the serving framework writes in place of the tail of a long value, which no
/// clause of this service may carry.
const ELISION_MARKER: &str = "... [";

/// A `scopeConfiguration.resourceScopes` entry every `CreateScope` body below carries: the
/// member is `@required` on `ScopeConfiguration`
/// (`smithy_query(query="shape", shape="ScopeConfiguration")`), so a body without one would
/// earn a second validation error and stop the rows below from being about one clause.
fn resource_scopes() -> serde_json::Value {
    serde_json::json!({ "AWS::EC2::EIP": { "includeAll": true } })
}

/// A `CreateScope` body whose account filter excludes or includes `account_ids`.
fn scope_with_account_ids(member: &str, account_ids: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "scopeName": "clause-probe",
        "scopeConfiguration": {
            "accountFilter": { member: { "accountIds": account_ids } },
            "resourceScopes": resource_scopes(),
        },
    })
}

/// A valid ARN of this emulator's own namespace, `arn:aws:network-security-manager:…`, long
/// enough to satisfy `Arn`'s 20-character minimum
/// (`smithy_query(query="shape", shape="Arn")`).
fn resource_arn(suffix: &str) -> String {
    format!("arn:aws:network-security-manager:us-east-1:123456789012:rule/{suffix}")
}

/// RULE 1: every constraint clause quotes the whole value the request carried, however far
/// past its bound that value was.
#[tokio::test]
async fn a_clause_quotes_the_whole_submitted_value() {
    let emulator = Emulator::new();

    /// One row: the case, the request, the member the clause names, the value it quotes and
    /// the requirement it states.
    struct Row {
        label: &'static str,
        method: &'static str,
        path: String,
        body: Option<serde_json::Value>,
        member: &'static str,
        value: String,
        requirement: String,
    }

    // `Description` is `@length` 0..256 and `IdempotencyToken` 1..64
    // (`smithy_query(query="shape", shape="Description,IdempotencyToken")`); the current
    // rule configuration a generate call may carry is `@length` 0..32768
    // (`smithy_query(query="operation", operation="GenerateRuleConfiguration")`). Each value
    // below is built from characters its member's own `@pattern` admits, so the clause under
    // test is the `@length` one and nothing else.
    let just_past_the_bound = "d".repeat(257);
    let far_past_the_bound = "d".repeat(1_000);
    let long_token = "t".repeat(300);
    let past_the_largest_bound = "c".repeat(32_769);

    let rows = vec![
        Row {
            label: "CreateRule.ruleDescription, one character past its maximum",
            method: "POST",
            path: "/rules".to_string(),
            body: Some(serde_json::json!({
                "ruleName": "clause-probe",
                "ruleDescription": just_past_the_bound,
                "firewallType": "WAF",
                "ruleType": "CONFIGURATION",
                "configuration": { "DefaultAction": "ALLOW" },
            })),
            member: "ruleDescription",
            value: just_past_the_bound.clone(),
            requirement: "Member must have length less than or equal to 256".to_string(),
        },
        Row {
            label: "CreateScope.scopeDescription, far past the same maximum",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(serde_json::json!({
                "scopeName": "clause-probe",
                "scopeDescription": far_past_the_bound,
                "scopeConfiguration": { "resourceScopes": resource_scopes() },
            })),
            member: "scopeDescription",
            value: far_past_the_bound.clone(),
            requirement: "Member must have length less than or equal to 256".to_string(),
        },
        Row {
            label: "CreatePolicy.clientToken, another member and another bound",
            method: "POST",
            path: "/policies".to_string(),
            body: Some(serde_json::json!({
                "clientToken": long_token,
                "policyName": "clause-probe",
                "priority": 1,
                "firewallType": "SHIELD_ADVANCED",
                "policyConfiguration": {
                    "remediationEnabled": true,
                    "resourcesCleanUp": true,
                },
            })),
            member: "clientToken",
            value: long_token.clone(),
            requirement: "Member must have length less than or equal to 64".to_string(),
        },
        Row {
            label: "GenerateRuleConfiguration.currentConfiguration, past the largest bound \
                    this model declares",
            method: "POST",
            path: "/GenerateRuleConfiguration".to_string(),
            body: Some(serde_json::json!({
                "prompt": "Block inbound traffic from the public internet.",
                "ruleFirewallType": "WAF",
                "ruleType": "CONFIGURATION",
                "currentConfiguration": past_the_largest_bound,
            })),
            member: "currentConfiguration",
            value: past_the_largest_bound.clone(),
            requirement: "Member must have length less than or equal to 32768".to_string(),
        },
        Row {
            label: "UpdatePolicy.policyDescription, a value on a PATCH body",
            method: "PATCH",
            path: "/policies/0123456789abcdef".to_string(),
            body: Some(serde_json::json!({
                "updateToken": "0123abcd-0123-4567-89ab-0123456789ab",
                "policyDescription": just_past_the_bound,
                "isPublished": true,
            })),
            member: "policyDescription",
            value: just_past_the_bound.clone(),
            requirement: "Member must have length less than or equal to 256".to_string(),
        },
        Row {
            label: "ListPolicies.nextToken, a value carried as a query parameter",
            method: "GET",
            path: format!("/policies?nextToken={}", "A".repeat(4_097)),
            body: None,
            member: "nextToken",
            value: "A".repeat(4_097),
            requirement: "Member must have length less than or equal to 4096".to_string(),
        },
    ];

    for row in rows {
        let label = row.label;
        let reply = emulator.call(row.method, &row.path, row.body.clone()).await;
        assert_eq!(
            reply.status, 400,
            "case {label}: expected 400, got {} {:?}",
            reply.status, reply.json
        );
        assert_eq!(
            reply.error_code.as_deref(),
            Some("ValidationException"),
            "case {label}: unexpected x-amzn-errortype, got {:?}",
            reply.error_code
        );
        let message = reply.message(label);
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.value, row.member, row.requirement
        );
        assert_eq!(
            message, expected,
            "case {label}: expected the whole value quoted, got {message:?}"
        );
        assert!(
            !message.contains(ELISION_MARKER),
            "case {label}: a clause of this service carries no elision marker, got {message:?}"
        );
    }
}

/// RULE 2: a constraint one ELEMENT of a collection broke is stated at the collection
/// member, quoting the collection and listing the element shape's whole declared set.
#[tokio::test]
async fn an_elements_constraint_is_stated_at_the_collection_member() {
    let emulator = Emulator::new();

    // The sets below are the constraints the model declares on each collection's ELEMENT
    // shape, in the order AWS's element clauses state them
    // (`smithy_query(query="shape", shape="AccountList,OrganizationalUnitList,ResourceArnList,TagKeyList")`).
    let account_id_set = "Member must satisfy constraint: [Member must have length less than \
                          or equal to 12, Member must have length greater than or equal to \
                          12, Member must satisfy regular expression pattern: (?:[0-9]{12})]";
    let organizational_unit_set = "Member must satisfy constraint: [Member must have length \
                                   less than or equal to 68, Member must have length greater \
                                   than or equal to 0]";
    let arn_set = "Member must satisfy constraint: [Member must have length less than or \
                   equal to 1010, Member must have length greater than or equal to 20, \
                   Member must satisfy regular expression pattern: \
                   arn(:[a-z0-9]+([.-][a-z0-9]+)*){2}(:([a-z0-9]+([.-][a-z0-9]+)*)?){2}:(.+)]";
    let tag_key_set = "Member must satisfy constraint: [Member must have length less than or \
                       equal to 128, Member must have length greater than or equal to 1, \
                       Member must satisfy regular expression pattern: \
                       ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]";

    let over_long_unit = "o".repeat(69);
    let over_long_tag_key = "k".repeat(129);
    let arn = resource_arn("one");

    /// One row: the case, the request, the collection member the clause names, the
    /// collection it quotes and the nested set it states.
    struct Row {
        label: &'static str,
        method: &'static str,
        path: String,
        body: Option<serde_json::Value>,
        member: String,
        collection: String,
        set: String,
    }

    let rows = vec![
        Row {
            label: "one excluded account id outside its expression",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(scope_with_account_ids("exclude", &["12345678901x"])),
            member: "scopeConfiguration.accountFilter.exclude.accountIds".to_string(),
            collection: "[12345678901x]".to_string(),
            set: account_id_set.to_string(),
        },
        Row {
            label: "a longer excluded list, one element of which is not 12 digits",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(scope_with_account_ids(
                "exclude",
                &["123456789012", "12345678901x", "210987654321"],
            )),
            member: "scopeConfiguration.accountFilter.exclude.accountIds".to_string(),
            collection: "[123456789012, 12345678901x, 210987654321]".to_string(),
            set: account_id_set.to_string(),
        },
        Row {
            label: "an INCLUDED account id too short for its bounds",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(scope_with_account_ids("include", &["1234"])),
            member: "scopeConfiguration.accountFilter.include.accountIds".to_string(),
            collection: "[1234]".to_string(),
            set: account_id_set.to_string(),
        },
        Row {
            label: "two offending elements of one list, which are one validation error",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(scope_with_account_ids("exclude", &["1234", "12345678901x"])),
            member: "scopeConfiguration.accountFilter.exclude.accountIds".to_string(),
            collection: "[1234, 12345678901x]".to_string(),
            set: account_id_set.to_string(),
        },
        Row {
            label: "an organizational unit past its one declared bound",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(serde_json::json!({
                "scopeName": "clause-probe",
                "scopeConfiguration": {
                    "accountFilter": {
                        "exclude": { "organizationalUnits": [over_long_unit] },
                    },
                    "resourceScopes": resource_scopes(),
                },
            })),
            member: "scopeConfiguration.accountFilter.exclude.organizationalUnits".to_string(),
            collection: format!("[{over_long_unit}]"),
            set: organizational_unit_set.to_string(),
        },
        Row {
            label: "an explicitly named resource that is no ARN, below a map's value",
            method: "POST",
            path: "/scopes".to_string(),
            body: Some(serde_json::json!({
                "scopeName": "clause-probe",
                "scopeConfiguration": {
                    "resourceScopes": {
                        "AWS::EC2::VPC": {
                            "exclude": { "explicitArns": [arn, "not-an-arn-at-all-but-long"] },
                        },
                    },
                },
            })),
            member: "scopeConfiguration.resourceScopes.AWS::EC2::VPC.member.exclude.explicitArns"
                .to_string(),
            collection: format!("[{arn}, not-an-arn-at-all-but-long]"),
            set: arn_set.to_string(),
        },
        Row {
            label: "a tag key past its maximum, carried as a query parameter",
            method: "DELETE",
            path: format!(
                "/tags/{}?tagKeys={over_long_tag_key}",
                resource_arn("tagged").replace(':', "%3A").replace('/', "%2F")
            ),
            body: None,
            member: "tagKeys".to_string(),
            collection: format!("[{over_long_tag_key}]"),
            set: tag_key_set.to_string(),
        },
    ];

    for row in rows {
        let label = row.label;
        let reply = emulator.call(row.method, &row.path, row.body.clone()).await;
        assert_eq!(
            reply.status, 400,
            "case {label}: expected 400, got {} {:?}",
            reply.status, reply.json
        );
        assert_eq!(
            reply.error_code.as_deref(),
            Some("ValidationException"),
            "case {label}: unexpected x-amzn-errortype, got {:?}",
            reply.error_code
        );
        let message = reply.message(label);
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.collection, row.member, row.set
        );
        assert_eq!(
            message, expected,
            "case {label}: expected the collection's own clause, got {message:?}"
        );
        // The element path the framework's walk reports such a violation at names no member
        // of this API's input vocabulary, so no clause of this service may carry one.
        assert!(
            !message.contains(".member'"),
            "case {label}: a clause names the collection member, not one element, got \
             {message:?}"
        );
    }
}

/// RULE 1, for the one value the serving framework has no rendering of at all: a COLLECTION
/// whose own `@length` a request broke is quoted as the collection the request carried,
/// rather than as the count of items that framework measured.
///
/// The rows differ in how many elements the collection held and how long each one is: the
/// explicit-ARN list is bounded at 100 elements and the account list at 1,000
/// (`smithy_query(query="shape", shape="ResourceArnList,AccountList")`), so one element past
/// each maximum is the smallest list that breaks it.
#[tokio::test]
async fn a_collections_own_bound_quotes_the_collection() {
    let emulator = Emulator::new();

    let arns: Vec<String> = (0..101).map(|index| resource_arn(&index.to_string())).collect();
    let accounts: Vec<String> = (0..1_001)
        .map(|index: usize| format!("{:012}", index % 1_000))
        .collect();
    let account_refs: Vec<&str> = accounts.iter().map(String::as_str).collect();

    let rows: Vec<(&str, serde_json::Value, &str, String, &str)> = vec![
        (
            "an explicit ARN list one element past its maximum",
            serde_json::json!({
                "scopeName": "clause-probe",
                "scopeConfiguration": {
                    "resourceScopes": {
                        "AWS::EC2::VPC": { "include": { "explicitArns": arns.clone() } },
                    },
                },
            }),
            "scopeConfiguration.resourceScopes.AWS::EC2::VPC.member.include.explicitArns",
            arns.join(", "),
            "Member must have length less than or equal to 100",
        ),
        (
            "an account list one element past its thousand-element maximum",
            scope_with_account_ids("include", &account_refs),
            "scopeConfiguration.accountFilter.include.accountIds",
            accounts.join(", "),
            "Member must have length less than or equal to 1000",
        ),
    ];

    for (label, body, member, elements, requirement) in rows {
        let reply = emulator.call("POST", "/scopes", Some(body)).await;
        assert_eq!(
            reply.status, 400,
            "case {label}: expected 400, got {} {:?}",
            reply.status, reply.json
        );
        let message = reply.message(label);
        let expected = format!(
            "1 validation error detected: Value '[{elements}]' at '{member}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            message, expected,
            "case {label}: expected the submitted list quoted, got {message:?}"
        );
        // The framework's own size summary is not a value any caller sent.
        assert!(
            !message.contains(" items'"),
            "case {label}: expected no size summary, got {message:?}"
        );
    }
}

/// RULE: the halves above change nothing else about a refusal — a clause about a value the
/// framework quoted as the caller sent it keeps exactly the wording it had, including the
/// `@pattern` rendering and the `Value null` half an absent member earns.
#[tokio::test]
async fn a_short_value_keeps_its_own_clause() {
    let emulator = Emulator::new();

    let rows: Vec<(&str, &str, &str, Option<serde_json::Value>, &str)> = vec![
        (
            "a name outside its expression",
            "POST",
            "/rules",
            Some(serde_json::json!({
                "ruleName": "_leading-underscore",
                "firewallType": "WAF",
                "ruleType": "CONFIGURATION",
                "configuration": { "DefaultAction": "ALLOW" },
            })),
            "1 validation error detected: Value '_leading-underscore' at 'ruleName' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: \
             [a-zA-Z0-9][a-zA-Z0-9 _.:/=+\\-@]*",
        ),
        (
            "an absent required member",
            "POST",
            "/scopes",
            Some(serde_json::json!({
                "scopeConfiguration": { "resourceScopes": { "AWS::EC2::EIP": { "includeAll": true } } },
            })),
            "1 validation error detected: Value null at 'scopeName' failed to satisfy \
             constraint: Member must not be null",
        ),
        (
            "a page size past its range",
            "GET",
            "/policies?maxResults=101",
            None,
            "1 validation error detected: Value '101' at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to 100",
        ),
    ];

    for (label, method, path, body, expected) in rows {
        let reply = emulator.call(method, path, body).await;
        assert_eq!(
            reply.status, 400,
            "case {label}: expected 400, got {} {:?}",
            reply.status, reply.json
        );
        let message = reply.message(label);
        assert_eq!(
            message, expected,
            "case {label}: expected the clause unchanged, got {message:?}"
        );
    }
}
