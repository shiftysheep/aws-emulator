// SPDX-License-Identifier: CC0-1.0

//! What a WAFv2 RESOURCE-LIMIT refusal says, over every quota this service holds.
//!
//! RULE: `WAFLimitsExceededException` carries WAF's own refusal sentence — the
//! service-name-prefixed "AWS WAF couldn’t perform the operation because you exceeded
//! your resource limit" — and, where WAF names the quota that was hit, that same
//! sentence followed by the quota's own token and nothing else. The shape's `doc` is a
//! different, longer paragraph: the same clause without the service name, then one
//! example quota and a pointer to the developer guide. That is DOCUMENTATION of the
//! error class, so it is never what the wire message says.
//!
//! The table spans what the rule generalises over rather than one request: the
//! operation (four creates and two updates), the resource kind (IP set, web ACL, regex
//! pattern set, API key), both namespaces, and what KIND of quota was hit — the number
//! of resources a namespace holds, the size of one member of the request, and the
//! distinct Amazon Bedrock Guardrails roles a namespace has configured — so a message
//! built from any of those, or from the quota that was hit, would show up as a
//! difference between rows.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    MAX_API_KEYS_PER_SCOPE, MAX_GUARDRAILS_ROLES_PER_SCOPE, MAX_IP_SET_ADDRESSES,
    MAX_REGEX_PATTERN_SETS_PER_SCOPE, MAX_TOKEN_DOMAINS_PER_API_KEY,
    NUM_IP_ADDRESS_IN_IPSET_QUOTA, NUM_TOKEN_DOMAINS_IN_API_KEY_QUOTA, SCOPE_CLOUDFRONT,
    SCOPE_REGIONAL,
};

use crate::ai_security_rule_group::{ai_security_rule, create_body};
use crate::parameter_validation::error_message;
use crate::web_acl_lifecycle::{visibility, Waf};

/// The error type every row answers.
const LIMITS_EXCEEDED_EXCEPTION: &str = "WAFLimitsExceededException";

/// The sentence a resource-limit refusal carries, spelled out here rather than imported
/// so this suite pins the wording and not merely its reuse — the curly apostrophe
/// included.
const LIMITS_EXCEEDED: &str =
    "AWS WAF couldn’t perform the operation because you exceeded your resource limit";

/// The same sentence with the token WAF names a quota by after it.
fn naming(quota: &str) -> String {
    format!("{LIMITS_EXCEEDED} {quota}")
}

/// One refused call: what it was, and the body WAF answered.
struct Answer {
    case: String,
    expected: String,
    body: Value,
}

impl Answer {
    fn new(case: &str, expected: &str, body: Value) -> Self {
        Self {
            case: case.to_string(),
            expected: expected.to_string(),
            body,
        }
    }
}

/// The `BedrockGuardrails` configuration naming this account's role `role`.
fn request_only(role: &str) -> Value {
    json!({
        "ProtectRequestOnly": { "RoleArn": crate::ai_security_rule_group::role_arn(role) }
    })
}

/// A rule list running the AI security rule group with the guardrails role `role`.
fn guardrails_rules(role: &str) -> Value {
    json!([ai_security_rule("ai-security", request_only(role))])
}

/// RULE: every resource-limit refusal this service can answer carries WAF's own
/// resource-limit sentence, and the form that names the quota is that sentence plus the
/// quota's token — never the error shape's documentation paragraph.
#[tokio::test]
async fn every_resource_limit_refusal_carries_wafs_own_sentence() {
    let mut answers: Vec<Answer> = Vec::new();

    // A quota on the SIZE of one member of the request, which WAF NAMES: one address
    // past the published per-set quota, on the create and on the update alike — the two
    // operations that write that member, so the one quota reads the same from both.
    {
        let waf = Waf::new();
        let addresses: Vec<String> = (0..=MAX_IP_SET_ADDRESSES)
            .map(|index| format!("10.{}.{}.0/24", index / 256, index % 256))
            .collect();
        let case = "CreateIPSet, one address past the per-set quota";
        let body = waf
            .refused(
                "CreateIPSet",
                json!({
                    "Name": "limit-ips-oversized",
                    "Scope": SCOPE_REGIONAL,
                    "IPAddressVersion": "IPV4",
                    "Addresses": addresses,
                }),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(
            case,
            &naming(NUM_IP_ADDRESS_IN_IPSET_QUOTA),
            body,
        ));

        // The same quota reached by an UPDATE of a set created within it.
        let created = waf
            .ok(
                "CreateIPSet",
                json!({
                    "Name": "limit-ips-grown",
                    "Scope": SCOPE_REGIONAL,
                    "IPAddressVersion": "IPV4",
                    "Addresses": ["10.0.0.0/24"],
                }),
            )
            .await;
        let case = "UpdateIPSet, one address past the per-set quota";
        let body = waf
            .refused(
                "UpdateIPSet",
                json!({
                    "Name": "limit-ips-grown",
                    "Scope": SCOPE_REGIONAL,
                    "Id": created["Summary"]["Id"],
                    "LockToken": created["Summary"]["LockToken"],
                    "IPAddressVersion": "IPV4",
                    "Addresses": addresses,
                }),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(
            case,
            &naming(NUM_IP_ADDRESS_IN_IPSET_QUOTA),
            body,
        ));
    }

    // A quota on the NUMBER of resources a namespace holds, in the edge namespace.
    {
        let waf = Waf::new();
        for index in 0..MAX_REGEX_PATTERN_SETS_PER_SCOPE {
            waf.ok(
                "CreateRegexPatternSet",
                json!({
                    "Name": format!("limit-set-{index}"),
                    "Scope": SCOPE_CLOUDFRONT,
                    "RegularExpressionList": [{ "RegexString": "^/quota$" }],
                }),
            )
            .await;
        }
        let case = "CreateRegexPatternSet, one set past the per-namespace quota";
        let body = waf
            .refused(
                "CreateRegexPatternSet",
                json!({
                    "Name": "limit-set-over",
                    "Scope": SCOPE_CLOUDFRONT,
                    "RegularExpressionList": [{ "RegexString": "^/over$" }],
                }),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(case, LIMITS_EXCEEDED, body));
    }

    // The same kind of quota on a resource that is minted rather than named, and — on
    // the same harness — the form that NAMES the quota a request hit.
    {
        let waf = Waf::new();
        for index in 0..MAX_API_KEYS_PER_SCOPE {
            waf.ok(
                "CreateAPIKey",
                json!({
                    "Scope": SCOPE_REGIONAL,
                    "TokenDomains": [format!("app{index}.example.com")],
                }),
            )
            .await;
        }
        let case = "CreateAPIKey, one key past the per-namespace quota";
        let body = waf
            .refused(
                "CreateAPIKey",
                json!({
                    "Scope": SCOPE_REGIONAL,
                    "TokenDomains": ["app-over.example.com"],
                }),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(case, LIMITS_EXCEEDED, body));

        let domains: Vec<String> = (0..=MAX_TOKEN_DOMAINS_PER_API_KEY)
            .map(|index| format!("many{index}.example.com"))
            .collect();
        let case = "CreateAPIKey, more token domains than one key may carry";
        let body = waf
            .refused(
                "CreateAPIKey",
                json!({ "Scope": SCOPE_CLOUDFRONT, "TokenDomains": domains }),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(
            case,
            &naming(NUM_TOKEN_DOMAINS_IN_API_KEY_QUOTA),
            body,
        ));
    }

    // A quota on what the namespace has CONFIGURED rather than on what it stores: the
    // distinct guardrails roles its web ACLs name between them, reached on a create and
    // on an update.
    {
        let waf = Waf::new();
        for index in 0..MAX_GUARDRAILS_ROLES_PER_SCOPE {
            waf.ok(
                "CreateWebACL",
                create_body(
                    SCOPE_REGIONAL,
                    &format!("limit-acl-{index}"),
                    guardrails_rules(&format!("guardrails-{index}")),
                ),
            )
            .await;
        }
        // One more web ACL, naming a role the namespace already holds: served, so the
        // namespace sits exactly at the bound with a web ACL left to update.
        let reusing = waf
            .ok(
                "CreateWebACL",
                create_body(
                    SCOPE_REGIONAL,
                    "limit-acl-reusing",
                    guardrails_rules("guardrails-0"),
                ),
            )
            .await;

        let case = "CreateWebACL, one distinct guardrails role past the bound";
        let body = waf
            .refused(
                "CreateWebACL",
                create_body(
                    SCOPE_REGIONAL,
                    "limit-acl-beyond",
                    guardrails_rules("guardrails-one-too-many"),
                ),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(case, LIMITS_EXCEEDED, body));

        let case = "UpdateWebACL, one distinct guardrails role past the bound";
        let body = waf
            .refused(
                "UpdateWebACL",
                json!({
                    "Name": "limit-acl-reusing",
                    "Scope": SCOPE_REGIONAL,
                    "Id": reusing["Summary"]["Id"],
                    "LockToken": reusing["Summary"]["LockToken"],
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility("limit-acl-reusing"),
                    "Rules": guardrails_rules("guardrails-also-too-many"),
                }),
                LIMITS_EXCEEDED_EXCEPTION,
                case,
            )
            .await;
        answers.push(Answer::new(case, LIMITS_EXCEEDED, body));
    }

    for answer in &answers {
        let case = &answer.case;
        let message = error_message(&answer.body);
        assert_eq!(
            message, answer.expected,
            "case {case:?}: the refusal must carry {:?}, got {message:?}",
            answer.expected
        );
        // Whether or not WAF goes on to name the quota, the refusal STARTS with the one
        // sentence: the named form is that sentence plus a token.
        assert!(
            message.starts_with(LIMITS_EXCEEDED),
            "case {case:?}: every resource-limit refusal must start with \
             {LIMITS_EXCEEDED:?}, got {message:?}"
        );
        // A quota refusal is about the account's limits, not about one member of the
        // request: it names no field, no parameter and no reason.
        assert_eq!(
            (
                answer.body["Field"].as_str(),
                answer.body["Parameter"].as_str(),
                answer.body["Reason"].as_str()
            ),
            (None, None, None),
            "case {case:?}: a quota refusal must carry no parameter detail, got {}",
            answer.body
        );
    }

    // The rows that do not name a quota answered the SAME bytes, whichever operation,
    // resource kind, namespace and quota kind they hit — which is the property, apart
    // from what the sentence says.
    let unnamed: Vec<&Answer> = answers
        .iter()
        .filter(|answer| answer.expected == LIMITS_EXCEEDED)
        .collect();
    assert!(
        unnamed.len() >= 4,
        "the table must span several quotas that name none, got {} rows",
        unnamed.len()
    );
    let first = &unnamed[0];
    for answer in &unnamed {
        let message = error_message(&answer.body);
        assert_eq!(
            message,
            error_message(&first.body),
            "case {:?}: the refusal must answer exactly what case {:?} answered, got \
             {message:?}",
            answer.case,
            first.case
        );
    }
}
