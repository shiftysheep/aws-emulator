// SPDX-License-Identifier: CC0-1.0

//! The TAGS a resource of this service carries, read by the ARN it is addressed under.
//!
//! RULE under test: `ListTagsForResource` reports the tag set the addressed resource holds —
//! the `tags` its own create was given, whichever of this service's entity types it is — so a
//! client that tagged a resource at create time reads exactly those pairs back, and a resource
//! created with none answers an empty set rather than omitting the member. An ARN no stored
//! resource answers to is the modelled HTTP 404 `ResourceNotFoundException`, worded the way
//! every read of an absent entity of this service is ("<ServiceResourceType> not found: <the
//! entity id the ARN carries>"), with the `x-amzn-errortype` header naming that shape.
//!
//! The rows differ along what the rule generalises over: WHICH entity type the ARN addresses
//! (rule, template, policy, scope — each created by its own `Create…`), HOW MANY tags the
//! create asked for (none, one, several), and whether a resource answers to the ARN at all.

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

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The wire behaviour under test is the operations', not SigV4's.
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

    /// The ARN the create answered, which is the identifier every later call on the entity
    /// takes — the ARN member the model marks with that entity's `resourceIdentifier`.
    async fn created(&self, collection: &str, body: serde_json::Value, arn_member: &str) -> String {
        let reply = self.call("POST", collection, Some(body)).await;
        assert_eq!(
            reply.status, 201,
            "creating in {collection} expected 201, got {} {:?}",
            reply.status, reply.json
        );
        reply.json[arn_member]
            .as_str()
            .unwrap_or_else(|| panic!("no {arn_member} in {:?}", reply.json))
            .to_string()
    }

    async fn list_tags(&self, resource_arn: &str) -> Reply {
        self.call("GET", &format!("/tags/{}", path_label(resource_arn)), None)
            .await
    }
}

/// An identifier in a `@httpLabel` position: an ARN carries `:` and `/`, which the label must
/// percent-encode to reach the handler whole.
fn path_label(identifier: &str) -> String {
    identifier
        .chars()
        .map(|c| match c {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// One AWS WAF rule configuration, as a rule's `configuration` document: "For an AWS WAF
/// CONFIGURATION rule, provide a single web ACL setting, such as `DefaultAction`".
fn waf_configuration() -> serde_json::Value {
    serde_json::json!({"DefaultAction": {"Allow": {}}})
}

/// A policy's `policyConfiguration`, whose `wafConfig` members are both required of a WAF
/// policy.
fn policy_configuration() -> serde_json::Value {
    serde_json::json!({
        "remediationEnabled": false,
        "resourcesCleanUp": true,
        "wafConfig": {
            "existingCustomerWebACLResolution": "RETROFIT",
            "conflictResolution": "MERGE_WHERE_APPLICABLE",
        }
    })
}

/// What one row expects: the tags the create asked for, read back by the entity's ARN.
struct Row {
    case: &'static str,
    tags: serde_json::Value,
}

/// A resource reports the tag set its create was given, whichever entity type it is and however
/// many pairs that set holds.
#[tokio::test]
async fn a_resource_reports_the_tags_its_create_was_given() {
    let rows = [
        Row {
            case: "no tags at all",
            tags: serde_json::json!({}),
        },
        Row {
            case: "one tag",
            tags: serde_json::json!({"team": "network"}),
        },
        Row {
            case: "several tags",
            tags: serde_json::json!({"team": "network", "env": "test", "owner": "platform"}),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let case = row.case;
        let tags = row.tags.as_object().expect("a tag map").clone();
        let with_tags = |body: serde_json::Value| {
            let mut body = body;
            if !tags.is_empty() {
                body["tags"] = serde_json::Value::Object(tags.clone());
            }
            body
        };

        // One entity of each type, each created with the row's tag set: the rule the template
        // groups and the policy enforces, the template, the policy and the scope.
        let rule_arn = emulator
            .created(
                "/rules",
                with_tags(serde_json::json!({
                    "ruleName": format!("tagged-rule-{index}"),
                    "firewallType": "WAF",
                    "ruleType": "CONFIGURATION",
                    "configuration": waf_configuration(),
                })),
                "ruleArn",
            )
            .await;
        let template_arn = emulator
            .created(
                "/templates",
                with_tags(serde_json::json!({
                    "templateName": format!("tagged-template-{index}"),
                    "firewallType": "WAF",
                    "associatedRuleList": [{"ruleIdentifier": rule_arn}],
                })),
                "templateArn",
            )
            .await;
        let policy_arn = emulator
            .created(
                "/policies",
                with_tags(serde_json::json!({
                    "policyName": format!("tagged-policy-{index}"),
                    "firewallType": "WAF",
                    "priority": 10,
                    "associatedTemplateAndRuleList": [{"templateIdentifier": template_arn}],
                    "policyConfiguration": policy_configuration(),
                })),
                "policyArn",
            )
            .await;
        let scope_arn = emulator
            .created(
                "/scopes",
                with_tags(serde_json::json!({
                    "scopeName": format!("tagged-scope-{index}"),
                    "scopeConfiguration": {
                        "resourceScopes": {"AWS::EC2::EIP": {"includeAll": true}}
                    },
                })),
                "scopeArn",
            )
            .await;

        for (entity, arn) in [
            ("rule", &rule_arn),
            ("template", &template_arn),
            ("policy", &policy_arn),
            ("scope", &scope_arn),
        ] {
            let reply = emulator.list_tags(arn).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?} ({entity}): expected HTTP 200 from ListTagsForResource, got {} \
                 {:?}",
                reply.status, reply.json
            );
            assert_eq!(
                reply.json.get("tags"),
                Some(&row.tags),
                "case {case:?} ({entity}): expected the create's own tag set, got {:?}",
                reply.json
            );
        }
    }
}

/// An ARN no stored resource answers to is this service's own 404, naming the entity type the
/// ARN addresses and the entity id it carries.
#[tokio::test]
async fn an_unheld_arn_is_the_services_own_not_found() {
    let emulator = Emulator::new();
    // Each ARN is built the way this service's own creates build one
    // (`arn:<partition>:network-security-manager:<region>:<account>:<type>:<id>`), so the row
    // is an identifier of exactly the form a client would hold after a delete.
    let rows = [
        ("a rule that was never created", "rule", "Rule"),
        ("a template that was never created", "template", "Template"),
        ("a policy that was never created", "policy", "Policy"),
        ("a scope that was never created", "scope", "Scope"),
    ];

    for (case, segment, resource_type) in rows {
        let entity_id = format!("absent{segment}");
        let arn = engine::emulator_arn(
            "network-security-manager",
            "us-east-1",
            &format!("{segment}:{entity_id}"),
        );
        let reply = emulator.list_tags(&arn).await;
        assert_eq!(
            (reply.status, reply.error_code.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: expected the modelled 404, got {} {:?}",
            reply.status,
            reply.json
        );
        assert_eq!(
            reply.json["message"].as_str(),
            Some(format!("{resource_type} not found: {entity_id}").as_str()),
            "case {case:?}: expected the service's own wording for an absent entity, got {:?}",
            reply.json
        );
    }
}
