// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request refused on a modelled constraint, end to end over the wire.
//!
//! RULE: the counted report names the POSITION the failed constraint is declared at and the
//! REQUIREMENT the request failed, and nothing of the value the request carried — a `@pattern` is
//! quoted as the regular expression without the `^`/`$` the model writes it anchored with, and a
//! constraint reached through a COLLECTION's element is reported at the collection's own path with
//! the element's requirement nested (`Member must satisfy constraint: [ … ]`). One defect class
//! then reads the same sentence whatever was sent, and a client can locate the offending field
//! from the message.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it pins
//! is the emulator's HTTP behaviour, not an internal helper.
//!
//! The table spans what the rule generalises over: the constraint kind (`@pattern`, an enum value
//! set, a `@length` bound), the shape of the position (a member of the request, a member inside
//! nested lists, an element of a list), the position within a list (the first and a later one),
//! and the operation stating it — with a row whose values the constraints admit, which is served.
//!
//! The requirement nested at a collection is the ELEMENT SHAPE's WHOLE declared set, not only the
//! constraint the submitted element broke, and a value set is stated in the order this service
//! states that set in — both of which the rows below pin, on collections of three different element
//! shapes and on a member the walk reached itself.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region this suite signs for; nothing here depends on which one it is.
const REGION: &str = "us-west-2";

/// A role ARN a rule action can run under, so a row's only failed constraint is the one it is
/// about: `IamRoleArn` is `@length 20..2048` and `@pattern ^[a-zA-Z0-9:_/+=,@.#-]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/mail-manager-action";

/// A Lambda ARN `LambdaFunctionArn`'s pattern admits, for the rows whose refused value is
/// elsewhere.
const FUNCTION_ARN: &str = "arn:aws:lambda:us-west-2:123456789012:function:mail-manager";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is not
        // this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a failure body carries, in whichever member it travels in: what is under test here
/// is the WORDING, not which member of the envelope holds it.
fn message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// The counted report one failed member is stated in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The expression `Ipv6Cidr` declares, as a clause QUOTES it: the model writes it anchored
/// (`smithy_query(query="shape", shape="Ipv6Cidr")`) and a clause states it without the anchors.
const IPV6_CIDR_EXPRESSION: &str = "(([0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,7}:|([0-9a-fA-F]{1,4}:){1,6}:[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,5}(:[0-9a-fA-F]{1,4}){1,2}|([0-9a-fA-F]{1,4}:){1,4}(:[0-9a-fA-F]{1,4}){1,3}|([0-9a-fA-F]{1,4}:){1,3}(:[0-9a-fA-F]{1,4}){1,4}|([0-9a-fA-F]{1,4}:){1,2}(:[0-9a-fA-F]{1,4}){1,5}|[0-9a-fA-F]{1,4}:((:[0-9a-fA-F]{1,4}){1,6})|:((:[0-9a-fA-F]{1,4}){1,7}|:))\\/(12[0-8]|1[0-1][0-9]|[1-9][0-9]|[0-9])";

/// One rule action invoking a Lambda function, with `function_arn` as the function it names.
fn invoke_lambda(function_arn: &str) -> Value {
    json!({
        "InvokeLambda": {
            "FunctionArn": function_arn,
            "InvocationType": "EVENT",
            "RoleArn": ROLE_ARN,
        }
    })
}

/// RULE: see the module docs — the position and the requirement, never the submitted value.
#[tokio::test]
async fn a_refused_constraint_names_the_position_and_the_requirement_alone() {
    let harness = Harness::new();

    // Rows: a pattern on a member reached through two lists, at the first and at a later position
    // of each; the same pattern on a member of the request itself; an enum value set reached
    // through a list, in both condition lists and at both the first and a later element; and a
    // length bound on an element of a list of strings.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a function ARN outside its pattern, in the first action of the first rule",
            "CreateRuleSet",
            json!({
                "RuleSetName": "lambda-off-pattern",
                "Rules": [{
                    "Name": "invoke",
                    "Actions": [invoke_lambda(&format!("{FUNCTION_ARN}!1"))],
                }],
            }),
            one_validation_error(
                "Value at 'rules.1.member.actions.1.member.invokeLambda.functionArn' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9:_/+=,@.#-]+",
            ),
        ),
        (
            "the same pattern in a later action of a later rule",
            "CreateRuleSet",
            json!({
                "RuleSetName": "lambda-off-pattern-later",
                "Rules": [
                    { "Name": "first", "Actions": [{ "Drop": {} }] },
                    {
                        "Name": "second",
                        "Actions": [
                            invoke_lambda(FUNCTION_ARN),
                            invoke_lambda(&format!("{FUNCTION_ARN} two")),
                        ],
                    },
                ],
            }),
            one_validation_error(
                "Value at 'rules.2.member.actions.2.member.invokeLambda.functionArn' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9:_/+=,@.#-]+",
            ),
        ),
        (
            "an endpoint name outside its pattern, a member of the request itself",
            "CreateIngressPoint",
            json!({
                "IngressPointName": "endpoint one",
                "Type": "OPEN",
                "RuleSetId": "rs-0",
                "TrafficPolicyId": "tp-0",
            }),
            one_validation_error(
                "Value at 'ingressPointName' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [A-Za-z0-9_\\-]+",
            ),
        ),
        (
            "a DMARC policy in lower case, among the conditions to exclude",
            "CreateRuleSet",
            json!({
                "RuleSetName": "dmarc-lower-case",
                "Rules": [{
                    "Name": "dmarc",
                    "Unless": [{
                        "DmarcExpression": { "Operator": "EQUALS", "Values": ["reject"] }
                    }],
                    "Actions": [{ "Drop": {} }],
                }],
            }),
            one_validation_error(
                "Value at 'rules.1.member.unless.1.member.dmarcExpression.values' failed to \
                 satisfy constraint: Member must satisfy constraint: [Member must satisfy enum \
                 value set: [QUARANTINE, NONE, REJECT]]",
            ),
        ),
        (
            "a DMARC policy no value names, at the second element of a condition's value list",
            "CreateRuleSet",
            json!({
                "RuleSetName": "dmarc-unknown",
                "Rules": [{
                    "Name": "dmarc",
                    "Conditions": [{
                        "DmarcExpression": {
                            "Operator": "NOT_EQUALS",
                            "Values": ["REJECT", "SOFTFAIL"],
                        }
                    }],
                    "Actions": [{ "Drop": {} }],
                }],
            }),
            one_validation_error(
                "Value at 'rules.1.member.conditions.1.member.dmarcExpression.values' failed to \
                 satisfy constraint: Member must satisfy constraint: [Member must satisfy enum \
                 value set: [QUARANTINE, NONE, REJECT]]",
            ),
        ),
        (
            "a tag key shorter than the length its element admits",
            "UntagResource",
            json!({
                "ResourceArn": format!(
                    "arn:aws:ses:{REGION}:{}:mailmanager-rule-set/rs-0",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "TagKeys": ["keep", ""],
            }),
            one_validation_error(
                "Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: \
                 [Member must have length less than or equal to 128, Member must have length \
                 greater than or equal to 1]",
            ),
        ),
        (
            "an IPv6 CIDR with no prefix length, an element of a traffic policy condition's values",
            "CreateTrafficPolicy",
            json!({
                "TrafficPolicyName": "ipv6-without-a-prefix",
                "DefaultAction": "ALLOW",
                "PolicyStatements": [{
                    "Action": "DENY",
                    "Conditions": [{
                        "Ipv6Expression": {
                            "Evaluate": { "Attribute": "SENDER_IPV6" },
                            "Operator": "CIDR_MATCHES",
                            "Values": ["2001:db8::1"],
                        }
                    }],
                }],
            }),
            one_validation_error(&format!(
                "Value at 'policyStatements.1.member.conditions.1.member.ipv6Expression.values' \
                 failed to satisfy constraint: Member must satisfy constraint: [Member must have \
                 length less than or equal to 49, Member must have length greater than or equal \
                 to 0, Member must satisfy regular expression pattern: {IPV6_CIDR_EXPRESSION}]"
            )),
        ),
        (
            "an IP type outside the set a public ingress endpoint's network admits",
            "CreateIngressPoint",
            json!({
                "IngressPointName": "ip-type-outside-the-set",
                "Type": "OPEN",
                "RuleSetId": "rs-0",
                "TrafficPolicyId": "tp-0",
                "NetworkConfiguration": { "PublicNetworkConfiguration": { "IpType": "IPV6" } },
            }),
            one_validation_error(
                "Value at 'networkConfiguration.publicNetworkConfiguration.ipType' failed to \
                 satisfy constraint: Member must satisfy enum value set: [DUAL_STACK, IPV4]",
            ),
        ),
        (
            "a rule action's role outside the expression its member declares",
            "CreateRuleSet",
            json!({
                "RuleSetName": "role-off-pattern",
                "Rules": [{
                    "Name": "invoke",
                    "Actions": [{
                        "InvokeLambda": {
                            "FunctionArn": FUNCTION_ARN,
                            "InvocationType": "EVENT",
                            "RoleArn": format!("{ROLE_ARN}!"),
                        }
                    }],
                }],
            }),
            one_validation_error(
                "Value at 'rules.1.member.actions.1.member.invokeLambda.roleArn' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9:_/+=,@.#-]+",
            ),
        ),
        (
            "an Add On instance id longer than its member admits, which breaks two constraints",
            "DeleteAddonInstance",
            json!({ "AddonInstanceId": format!("ai-{}", "a".repeat(65)) }),
            "2 validation errors detected: Value at 'addonInstanceId' failed to satisfy \
             constraint: Member must have length less than or equal to 67; Value at \
             'addonInstanceId' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: ai-[a-zA-Z0-9]{1,64}"
                .to_string(),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, out) = harness.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to refuse the request, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: unexpected error code, got {out:?}"
        );
        assert_eq!(
            message(&out),
            expected,
            "case {case:?}: unexpected refusal sentence, got {out:?}"
        );
    }
}

/// RULE: the refusal is about the VALUE, not the shape of the request — the same rule set with
/// values every constraint admits is served, and the rule it carries is stored as submitted.
#[tokio::test]
async fn values_every_constraint_admits_are_served() {
    let harness = Harness::new();
    let (status, out) = harness
        .call(
            "CreateRuleSet",
            json!({
                "RuleSetName": "dmarc-and-lambda",
                "Rules": [{
                    "Name": "dmarc",
                    "Unless": [{
                        "DmarcExpression": {
                            "Operator": "EQUALS",
                            "Values": ["REJECT", "QUARANTINE", "NONE"],
                        }
                    }],
                    "Actions": [invoke_lambda(FUNCTION_ARN)],
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "a rule set whose every value its constraints admit must be created, got {status} {out:?}"
    );
    let rule_set_id = out
        .get("RuleSetId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateRuleSet answered no RuleSetId: {out:?}"))
        .to_string();

    let (status, read) = harness
        .call("GetRuleSet", json!({ "RuleSetId": rule_set_id }))
        .await;
    assert_eq!(
        status, 200,
        "the created rule set must read back, got {status} {read:?}"
    );
    assert_eq!(
        read.pointer("/Rules/0/Unless/0/DmarcExpression/Values"),
        Some(&json!(["REJECT", "QUARANTINE", "NONE"])),
        "the read must report the DMARC values as submitted, got {read:?}"
    );
}
