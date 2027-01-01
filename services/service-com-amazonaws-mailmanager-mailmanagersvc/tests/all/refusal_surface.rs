// SPDX-License-Identifier: CC0-1.0

//! How this service REFUSES a request: the status a resource that is not there is answered at,
//! and the four readings of a request's own contents that decide whether it is served at all.
//!
//! Every assertion here goes through the real request path — `MultiServiceRouter::dispatch`
//! with `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what
//! it pins is the emulator's HTTP behaviour, not an internal helper.
//!
//! RULES under test, each as a table spanning what it generalises over:
//!
//! * a request naming a resource this service holds nothing for is answered with the modelled
//!   `ResourceNotFoundException` at the status this service answers that CLASS at
//!   (`scaffolded::RESOURCE_NOT_FOUND_STATUS`), whichever resource kind and whichever operation
//!   asked — the rows are every kind the service holds, read and written;
//! * an archive filter naming a value outside the value set its enum member declares is refused
//!   by the request-validation layer, which names the member's path and the set and echoes no
//!   value — the rows walk both condition lists, both expression kinds and both members of each;
//! * a rule action's role must be an IAM role ARN, and a value that is not one is refused in the
//!   sentence that action words such a refusal with — the rows walk the actions that carry a
//!   role and the ways a value fails to be one;
//! * an ingress endpoint that authenticates its senders on a public network answers them under
//!   TLS, so an optional TLS policy for one is refused — the rows walk the types, the networks
//!   and the policies;
//! * a value that is not a well-formed Add On instance id is refused as an invalid resource id
//!   rather than in the request-validation layer's counted report — the rows walk the ways the
//!   modelled form is broken.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::scaffolded;
use service_com_amazonaws_mailmanager_mailmanagersvc::state;
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The values an archive filter's enum members declare, in the order the MODEL declares them —
/// which is the order a value-set clause states them in
/// (`smithy_query(query="shape",shape="ArchiveStringEmailAttribute,ArchiveBooleanEmailAttribute,ArchiveStringOperator,ArchiveBooleanOperator")`).
const STRING_ATTRIBUTES: [&str; 10] = [
    "TO",
    "FROM",
    "CC",
    "SUBJECT",
    "MESSAGE_ID",
    "IN_REPLY_TO",
    "REFERENCES",
    "REPLY_TO",
    "ENVELOPE_TO",
    "ENVELOPE_FROM",
];
/// See [`STRING_ATTRIBUTES`].
const BOOLEAN_ATTRIBUTES: [&str; 1] = ["HAS_ATTACHMENTS"];
/// See [`STRING_ATTRIBUTES`].
const STRING_OPERATORS: [&str; 1] = ["CONTAINS"];
/// See [`STRING_ATTRIBUTES`].
const BOOLEAN_OPERATORS: [&str; 2] = ["IS_TRUE", "IS_FALSE"];

/// The region the test signs for; the ARNs the service returns must carry it.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// A role ARN of the form IAM writes one in, for the rows that need a role a rule action can
/// run under.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/mail-manager-action";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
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
            // A signed SDK request routes by its SigV4 credential scope, whose 4th field is
            // this service's signing name (`ses`) and whose 3rd is the region the response's
            // ARNs must use.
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

    /// Call one operation that must be SERVED, and answer its body.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, out) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {out:?}"
        );
        out
    }

    /// The `ArchiveId` of one archive this harness holds.
    async fn archive(&self, case: &str, name: &str) -> String {
        let out = self
            .served(case, "CreateArchive", json!({ "ArchiveName": name }))
            .await;
        out["ArchiveId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateArchive returned no ArchiveId: {out:?}"))
            .to_string()
    }

    /// The `RuleSetId` and `TrafficPolicyId` an ingress endpoint is created against.
    async fn attachments(&self, case: &str) -> (String, String) {
        let rule_set = self
            .served(
                case,
                "CreateRuleSet",
                json!({ "RuleSetName": format!("rules-{case}"), "Rules": [] }),
            )
            .await;
        let traffic_policy = self
            .served(
                case,
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": format!("policy-{case}"),
                    "PolicyStatements": [],
                    "DefaultAction": "ALLOW",
                }),
            )
            .await;
        (
            rule_set["RuleSetId"].as_str().unwrap_or_default().to_string(),
            traffic_policy["TrafficPolicyId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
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

/// The sentence a failure body carries in the member THIS SERVICE'S MODEL declares it in
/// (`ValidationException$Message`, `ResourceNotFoundException$Message`).
fn modelled_message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// The sentence a failure body carries in the member the REQUEST-VALIDATION layer writes it in,
/// which is the lowercase one — a different member from [`modelled_message`], and the
/// difference is part of what the tables below pin.
fn layer_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// RULE: a request naming a resource this service holds nothing for is answered with the
/// modelled `ResourceNotFoundException` at the status this service answers that class at —
/// whichever resource kind the request named and whichever operation asked.
#[tokio::test]
async fn an_absent_resource_is_refused_at_the_services_not_found_status() {
    let harness = Harness::new();

    // Rows: every resource kind this service holds, addressed by the member its own operations
    // take it by, plus the ARN-addressed tag read — and both a READ and a DELETE of the kinds
    // whose delete models the error too, so the rule is not read as one about reads.
    let absent_arn =
        format!("arn:aws:ses:{REGION}:{ACCOUNT}:mailmanager-rule-set/no-such-rule-set");
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a rule set that was never created",
            "GetRuleSet",
            json!({ "RuleSetId": "no-such-rule-set" }),
        ),
        (
            "a traffic policy that was never created",
            "GetTrafficPolicy",
            json!({ "TrafficPolicyId": "no-such-traffic-policy" }),
        ),
        (
            "a traffic policy delete, which models the error too",
            "DeleteTrafficPolicy",
            json!({ "TrafficPolicyId": "no-such-traffic-policy" }),
        ),
        (
            "a relay that was never created",
            "GetRelay",
            json!({ "RelayId": "nosuchrelay" }),
        ),
        (
            "a relay delete",
            "DeleteRelay",
            json!({ "RelayId": "nosuchrelay" }),
        ),
        (
            "an ingress endpoint that was never created",
            "GetIngressPoint",
            json!({ "IngressPointId": "inp-00000000000000000000000000" }),
        ),
        (
            "an archive that was never created",
            "GetArchive",
            json!({ "ArchiveId": "a-nosucharchive" }),
        ),
        (
            "an address list that was never created",
            "GetAddressList",
            json!({ "AddressListId": "nosuchaddresslist" }),
        ),
        (
            "a member of an address list that was never created",
            "ListMembersOfAddressList",
            json!({ "AddressListId": "nosuchaddresslist" }),
        ),
        (
            "an ARN this service holds nothing under",
            "ListTagsForResource",
            json!({ "ResourceArn": absent_arn }),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, out) = harness.call(operation, body).await;
        assert_eq!(
            status,
            scaffolded::RESOURCE_NOT_FOUND_STATUS,
            "case {case:?}: expected {operation} to refuse at the service's not-found status, \
             got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ResourceNotFoundException",
            "case {case:?}: unexpected error code from {operation}, got {out:?}"
        );
        assert!(
            !modelled_message(&out).is_empty() && modelled_message(&out) != "<no Message>",
            "case {case:?}: the refusal must carry a Message, got {out:?}"
        );
    }
}

/// RULE: the refusal of an `IngressPointId` that resolves to nothing states that the RESOURCE
/// the request named does not exist, with the id the request carried between angle brackets.
#[tokio::test]
async fn an_absent_ingress_endpoint_is_reported_as_a_resource_that_does_not_exist() {
    let harness = Harness::new();

    // Rows spanning `IngressPointId`'s modelled 1..100 length: the shortest id, an
    // emulator-shaped one, one carrying the characters an id is minted from, and the longest
    // the member admits.
    let rows = [
        "x".to_string(),
        "inp-00000000000000000000000000".to_string(),
        "Not-An-Endpoint_9".to_string(),
        "z".repeat(100),
    ];
    for candidate in rows {
        let (status, out) = harness
            .call("GetIngressPoint", json!({ "IngressPointId": candidate }))
            .await;
        assert_eq!(
            status,
            scaffolded::RESOURCE_NOT_FOUND_STATUS,
            "case {candidate:?}: expected a not-found refusal, got {status} {out:?}"
        );
        assert_eq!(
            modelled_message(&out),
            format!("Resource <{candidate}> does not exist"),
            "case {candidate:?}: unexpected refusal sentence, got {out:?}"
        );
        assert_eq!(
            modelled_message(&out),
            state::ingress_point_not_found_message(&candidate),
            "case {candidate:?}: the sentence the service builds must be the one it answers, \
             got {out:?}"
        );
    }
}

/// The counted report the request-validation layer states one failed member in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause that layer states for a member at `path` whose value is outside `permitted`: the
/// position and the requirement, and nothing of the value the request carried — however the walk
/// reached the member (through a union variant, or itself).
fn value_set_clause(path: &str, permitted: &[&str]) -> String {
    format!(
        "Value at '{path}' failed to satisfy constraint: Member must satisfy enum value set: \
         [{}]",
        permitted.join(", ")
    )
}

/// RULE: an archive filter member whose value is outside the value set its enum shape declares
/// is refused by the request-validation layer, which names the member's path and the set.
#[tokio::test]
async fn an_archive_filter_value_outside_its_enum_set_is_refused() {
    let harness = Harness::new();
    let archive_id = harness.archive("filters", "filtered-archive").await;

    // Rows: both condition lists (`Include`, `Unless`), both expression kinds and both enum
    // members of each, at the first and a later position of the list — so the path the clause
    // states is exercised over every segment it is built from. The permitted sets are the
    // generated ones, read from the model's own enums.
    let string_condition = json!({
        "StringExpression": {
            "Evaluate": { "Attribute": "SUBJECT" },
            "Operator": "CONTAINS",
            "Values": ["quarterly"],
        }
    });
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a boolean attribute no enum value names",
            json!({
                "Include": [{
                    "BooleanExpression": {
                        "Evaluate": { "Attribute": "HAS_LINKS" },
                        "Operator": "IS_TRUE",
                    }
                }],
            }),
            value_set_clause(
                "filters.include.1.member.booleanExpression.evaluate.attribute",
                &BOOLEAN_ATTRIBUTES,
            ),
        ),
        (
            "a string attribute no enum value names, among the conditions to exclude",
            json!({
                "Unless": [{
                    "StringExpression": {
                        "Evaluate": { "Attribute": "BCC" },
                        "Operator": "CONTAINS",
                        "Values": ["quarterly"],
                    }
                }],
            }),
            value_set_clause(
                "filters.unless.1.member.stringExpression.evaluate.attribute",
                &STRING_ATTRIBUTES,
            ),
        ),
        (
            "a string attribute no enum value names, at the second condition",
            json!({
                "Include": [
                    string_condition.clone(),
                    {
                        "StringExpression": {
                            "Evaluate": { "Attribute": "SENDER" },
                            "Operator": "CONTAINS",
                            "Values": ["quarterly"],
                        }
                    },
                ],
            }),
            value_set_clause(
                "filters.include.2.member.stringExpression.evaluate.attribute",
                &STRING_ATTRIBUTES,
            ),
        ),
        (
            "a boolean operator no enum value names, which the request walk reaches itself",
            json!({
                "Include": [{
                    "BooleanExpression": {
                        "Evaluate": { "Attribute": "HAS_ATTACHMENTS" },
                        "Operator": "IS_MAYBE",
                    }
                }],
            }),
            value_set_clause(
                "filters.include.1.member.booleanExpression.operator",
                &BOOLEAN_OPERATORS,
            ),
        ),
        (
            "a string operator no enum value names, which the request walk reaches itself",
            json!({
                "Include": [{
                    "StringExpression": {
                        "Evaluate": { "Attribute": "SUBJECT" },
                        "Operator": "STARTS_WITH",
                        "Values": ["quarterly"],
                    }
                }],
            }),
            value_set_clause(
                "filters.include.1.member.stringExpression.operator",
                &STRING_OPERATORS,
            ),
        ),
    ];

    for (case, filters, clause) in rows {
        let (status, out) = harness
            .call(
                "StartArchiveSearch",
                json!({
                    "ArchiveId": archive_id,
                    "Filters": filters,
                    "FromTimestamp": 1.0,
                    "ToTimestamp": 2.0,
                    "MaxResults": 10,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the filter to be refused, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: unexpected error code, got {out:?}"
        );
        assert_eq!(
            layer_message(&out),
            one_validation_error(&clause),
            "case {case:?}: unexpected refusal sentence, got {out:?}"
        );
    }

    // A filter whose every enum value the model declares is SERVED, and the search it starts is
    // one the archive holds: the rule is about the value set, not about filtering.
    let served = harness
        .served(
            "every value the model declares",
            "StartArchiveSearch",
            json!({
                "ArchiveId": archive_id,
                "Filters": {
                    "Include": [string_condition],
                    "Unless": [{
                        "BooleanExpression": {
                            "Evaluate": { "Attribute": "HAS_ATTACHMENTS" },
                            "Operator": "IS_FALSE",
                        }
                    }],
                },
                "FromTimestamp": 1.0,
                "ToTimestamp": 2.0,
                "MaxResults": 10,
            }),
        )
        .await;
    assert!(
        served["SearchId"].as_str().is_some_and(|id| !id.is_empty()),
        "a filter the model admits must start a search, got {served:?}"
    );
}

/// RULE: a rule action can only run under an IAM role, so a rule set naming a value that is not
/// one is refused — in the sentence the action that carries it words such a refusal with — and
/// nothing is stored for it.
#[tokio::test]
async fn a_rule_action_role_that_is_no_iam_role_is_refused() {
    let harness = Harness::new();

    // Rows: the ways a value fails to be a role ARN (a bare name, a name at the member's own
    // 20-character floor, an ARN of another vendor, an IAM ARN that is not a role's, and a role
    // ARN whose name is past the 64 characters IAM holds a role under), across the actions that
    // carry a role — including the SNS publish action, which words a malformed role ARN in its
    // own sentence.
    let over_long_role = format!("arn:aws:iam::123456789012:role/{}", "r".repeat(65));
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a Q Business delivery whose role is a bare name",
            json!({ "DeliverToQBusiness": {
                "ApplicationId": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                "IndexId": "ffffffff-bbbb-cccc-dddd-eeeeeeeeeeee",
                "RoleArn": "mail-manager-role-x",
            }}),
            "Invalid Role ARN: mail-manager-role-x".to_string(),
        ),
        (
            "an S3 write whose role is a bare path and name",
            json!({ "WriteToS3": {
                "RoleArn": "role/mail-manager-s3",
                "S3Bucket": "mail-manager-bucket",
            }}),
            "Invalid Role ARN: role/mail-manager-s3".to_string(),
        ),
        (
            "a send whose role is another vendor's ARN",
            json!({ "Send": { "RoleArn": "arn:aws:sns:eu-west-1:123456789012:topic" } }),
            "Invalid role: wrong format for arn arn:aws:sns:eu-west-1:123456789012:topic"
                .to_string(),
        ),
        (
            "a bounce whose role is an IAM user rather than a role",
            json!({ "Bounce": {
                "RoleArn": "arn:aws:iam::123456789012:user/mail-manager",
                "Sender": "postmaster@example.com",
                "StatusCode": "5.1.1",
                "SmtpReplyCode": "550",
                "DiagnosticMessage": "No such mailbox",
            }}),
            "Invalid role: wrong format for arn arn:aws:iam::123456789012:user/mail-manager"
                .to_string(),
        ),
        (
            "a Lambda invocation whose role name is past the length IAM holds one under",
            json!({ "InvokeLambda": {
                "FunctionArn": "arn:aws:lambda:eu-west-1:123456789012:function:mail",
                "InvocationType": "EVENT",
                "RoleArn": over_long_role,
            }}),
            format!("Invalid role: wrong format for arn {over_long_role}"),
        ),
        (
            "an SNS publish whose role is a bare name",
            json!({ "PublishToSns": {
                "TopicArn": format!("arn:aws:sns:{REGION}:{ACCOUNT}:mail-manager-topic"),
                "RoleArn": "mail-manager-role-x",
            }}),
            "Invalid Role ARN: mail-manager-role-x".to_string(),
        ),
        (
            "an SNS publish whose role is an ARN that is not a role's",
            json!({ "PublishToSns": {
                "TopicArn": format!("arn:aws:sns:{REGION}:{ACCOUNT}:mail-manager-topic"),
                "RoleArn": over_long_role,
            }}),
            state::rule_action_role::SNS_ROLE_NOT_A_ROLE.to_string(),
        ),
    ];

    for (case, action, expected) in rows {
        let (status, out) = harness
            .call(
                "CreateRuleSet",
                json!({
                    "RuleSetName": "role-rules",
                    "Rules": [{ "Name": "act", "Actions": [action] }],
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the role to be refused, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: unexpected error code, got {out:?}"
        );
        assert_eq!(
            modelled_message(&out),
            expected,
            "case {case:?}: unexpected refusal sentence, got {out:?}"
        );
    }

    // A rule set whose every action names a role ARN is SERVED, and the rules it stored are
    // what its own read reports.
    let created = harness
        .served(
            "every action under a role ARN",
            "CreateRuleSet",
            json!({
                "RuleSetName": "served-role-rules",
                "Rules": [{
                    "Name": "act",
                    "Actions": [
                        { "Send": { "RoleArn": ROLE_ARN } },
                        { "WriteToS3": { "RoleArn": ROLE_ARN, "S3Bucket": "mail-manager" } },
                    ],
                }],
            }),
        )
        .await;
    let rule_set_id = created["RuleSetId"].as_str().unwrap_or_default();
    let read = harness
        .served(
            "every action under a role ARN",
            "GetRuleSet",
            json!({ "RuleSetId": rule_set_id }),
        )
        .await;
    assert_eq!(
        read["Rules"][0]["Actions"][0]["Send"]["RoleArn"].as_str(),
        Some(ROLE_ARN),
        "the stored action must report the role it was created with, got {read:?}"
    );
}

/// RULE: an ingress endpoint that authenticates its senders and is reachable from the internet
/// answers them under TLS, so a create that would give one an optional TLS policy is refused and
/// stores nothing; every other combination of type, network and policy is served — a create that
/// states NO policy for such an endpoint included, which creates it under the policy that requires
/// TLS rather than under the one it may not be given.
#[tokio::test]
async fn a_public_authenticated_ingress_endpoint_takes_no_optional_tls_policy() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments("tls").await;

    let password = json!({ "SmtpPassword": "Str0ng!Passw0rd-42" });
    let private = json!({
        "PrivateNetworkConfiguration": { "VpcEndpointId": "vpce-0123456789abcdef0" },
    });
    // Rows: the authenticated type against both networks and the policies, and the other two
    // types under the optional policy — `Value::Null` for a member the create states none of,
    // which is the case that is judged on the policy the endpoint would ANSWER under.
    let rows: Vec<(&str, &str, Value, Value, Value, bool)> = vec![
        (
            "an AUTH endpoint on an explicit public network, TLS optional",
            "AUTH",
            password.clone(),
            json!({ "PublicNetworkConfiguration": { "IpType": "IPV4" } }),
            json!("OPTIONAL"),
            false,
        ),
        (
            "an AUTH endpoint on the default network, TLS optional",
            "AUTH",
            password.clone(),
            Value::Null,
            json!("OPTIONAL"),
            false,
        ),
        (
            "an AUTH endpoint on the default network, stating no TLS policy at all",
            "AUTH",
            password.clone(),
            Value::Null,
            Value::Null,
            true,
        ),
        (
            "an AUTH endpoint on a private network, TLS optional",
            "AUTH",
            password.clone(),
            private.clone(),
            json!("OPTIONAL"),
            true,
        ),
        (
            "an AUTH endpoint on a private network, stating no TLS policy",
            "AUTH",
            password.clone(),
            private,
            Value::Null,
            true,
        ),
        (
            "an AUTH endpoint on a public network, TLS required",
            "AUTH",
            password,
            Value::Null,
            json!("REQUIRED"),
            true,
        ),
        (
            "an OPEN endpoint on a public network, TLS optional",
            "OPEN",
            Value::Null,
            Value::Null,
            json!("OPTIONAL"),
            true,
        ),
        (
            "an MTLS endpoint on a public network, TLS optional",
            "MTLS",
            json!({
                "TlsAuthConfiguration": {
                    "TrustStore": {
                        "CAContent": "-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----\n",
                    },
                },
            }),
            Value::Null,
            json!("OPTIONAL"),
            true,
        ),
    ];

    let mut served_count = 0_usize;
    for (index, (case, point_type, configuration, network, tls_policy, served)) in
        rows.into_iter().enumerate()
    {
        let mut body = json!({
            "IngressPointName": format!("tls-endpoint-{index}"),
            "Type": point_type,
            "RuleSetId": rule_set_id,
            "TrafficPolicyId": traffic_policy_id,
        });
        for (member, value) in [
            ("IngressPointConfiguration", configuration),
            ("NetworkConfiguration", network),
            ("TlsPolicy", tls_policy),
        ] {
            if !value.is_null() {
                body[member] = value;
            }
        }
        let (status, out) = harness.call("CreateIngressPoint", body).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateIngressPoint to answer 200, got {status} {out:?}"
            );
            served_count += 1;
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {case:?}: unexpected error code, got {out:?}"
        );
        assert_eq!(
            modelled_message(&out),
            state::PUBLIC_AUTH_INGRESS_POINT_TLS_POLICY,
            "case {case:?}: unexpected refusal sentence, got {out:?}"
        );
    }

    // A refused create stored nothing: the endpoints the service holds are exactly the served
    // rows.
    let listed = harness
        .served("stored endpoints", "ListIngressPoints", json!({}))
        .await;
    assert_eq!(
        listed["IngressPoints"].as_array().map(Vec::len),
        Some(served_count),
        "only the served rows may have created an endpoint, got {listed:?}"
    );

    // And the policy a public authenticated endpoint created without one answers under is the
    // one that REQUIRES TLS: the endpoint may not be given the optional policy, so it is not
    // created under it either.
    let created = harness
        .served(
            "an AUTH endpoint stating no TLS policy",
            "CreateIngressPoint",
            json!({
                "IngressPointName": "tls-endpoint-default-policy",
                "Type": "AUTH",
                "IngressPointConfiguration": { "SmtpPassword": "Str0ng!Passw0rd-42" },
                "RuleSetId": rule_set_id,
                "TrafficPolicyId": traffic_policy_id,
            }),
        )
        .await;
    let read = harness
        .served(
            "an AUTH endpoint stating no TLS policy",
            "GetIngressPoint",
            json!({ "IngressPointId": created["IngressPointId"] }),
        )
        .await;
    assert_eq!(
        read["TlsPolicy"].as_str(),
        Some("REQUIRED"),
        "a public authenticated endpoint created without a TLS policy must answer under the one \
         that requires TLS, got {read:?}"
    );
}

/// RULE: a value that is not a well-formed Add On instance id is refused as an invalid resource
/// id — this service reads the id itself, for every value the member's modelled MAXIMUM length
/// admits — while a value of the form the model declares is not refused by that reading at all,
/// and one past that maximum is refused by the request-validation layer before the reading.
#[tokio::test]
async fn an_addon_instance_id_that_is_not_one_is_refused_as_an_invalid_resource_id() {
    let harness = Harness::new();

    // Rows: the ways a value within the member's maximum fails to be an id — `AddonInstanceId` is
    // `@length 4..67` with `@pattern ^ai-[a-zA-Z0-9]{1,64}$` — one character short of the length,
    // a body carrying a character the pattern excludes, and a prefix that is not the Add On
    // instance one.
    let rows = ["ai-", "ai-not_an_id", "as-0123456789"];
    // A value PAST that maximum is not this reading's: the request-validation layer refuses it
    // first, in the counted report naming every constraint the value broke.
    let over_long = format!("ai-{}", "a".repeat(65));
    for operation in ["DeleteAddonInstance", "GetAddonInstance"] {
        for candidate in rows {
            let (status, out) = harness
                .call(operation, json!({ "AddonInstanceId": candidate }))
                .await;
            assert_eq!(
                status, 400,
                "case {candidate:?}: expected {operation} to refuse the id, got {status} {out:?}"
            );
            assert_eq!(
                error_code(&out),
                "ValidationException",
                "case {candidate:?}: unexpected error code from {operation}, got {out:?}"
            );
            assert_eq!(
                modelled_message(&out),
                state::INVALID_RESOURCE_ID,
                "case {candidate:?}: unexpected refusal sentence from {operation}, got {out:?}"
            );
        }

        let (status, out) = harness
            .call(operation, json!({ "AddonInstanceId": &over_long }))
            .await;
        assert_eq!(
            status, 400,
            "case {over_long:?}: expected {operation} to refuse the id, got {status} {out:?}"
        );
        assert_eq!(
            layer_message(&out),
            "2 validation errors detected: Value at 'addonInstanceId' failed to satisfy \
             constraint: Member must have length less than or equal to 67; Value at \
             'addonInstanceId' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: ai-[a-zA-Z0-9]{1,64}",
            "case {over_long:?}: a value past the member's maximum must be refused in the counted \
             report from {operation}, got {out:?}"
        );

        // A value of the modelled form is not refused by this reading: these operations are
        // still scaffolded, so what answers it is the 501 that says so rather than a refusal of
        // the id.
        let (status, out) = harness
            .call(operation, json!({ "AddonInstanceId": "ai-0123456789" }))
            .await;
        assert_eq!(
            status, 501,
            "case {operation:?}: an id of the modelled form must not be refused as an invalid \
             resource id, got {status} {out:?}"
        );
    }
}
