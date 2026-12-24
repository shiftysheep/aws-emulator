// SPDX-License-Identifier: CC0-1.0

//! The TAG PLANE's write half: what a resource of this service carries after a tag call.
//!
//! RULE under test: `TagResource` and `UntagResource` address a resource by the same ARN
//! `ListTagsForResource` reads it under, so the tag set a read reports is the one the writes
//! left behind — a key a tag write carries is present in the next read with the value that
//! write gave it, a key already held is overwritten rather than duplicated, the keys an untag
//! names are gone and every other key the resource holds (its create-time tags included)
//! remains. This is a property of the resource, not of one entity type: every taggable entity
//! this service holds (rule, template, policy, scope, deployment) behaves alike, and an ARN no
//! stored resource answers to is the modelled HTTP 404 `ResourceNotFoundException` for the
//! writes exactly as for the read.
//!
//! The rows differ along what the rule generalises over: WHICH entity type the ARN addresses,
//! HOW MANY pairs the write carries (one, several), whether the keys are new or already held
//! (so a write adds or overwrites), whether the resource was created with tags at all, and —
//! for the removal half — whether a named key is held, absent, or one of several.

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

    /// The ARN the create answered, which is the identifier every tag call on the entity takes.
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

    async fn tag(&self, resource_arn: &str, tags: serde_json::Value) -> Reply {
        self.call(
            "POST",
            &format!("/tags/{}", path_label(resource_arn)),
            Some(serde_json::json!({ "tags": tags })),
        )
        .await
    }

    async fn untag(&self, resource_arn: &str, tag_keys: &[&str]) -> Reply {
        let query = tag_keys
            .iter()
            .map(|key| format!("tagKeys={key}"))
            .collect::<Vec<_>>()
            .join("&");
        self.call(
            "DELETE",
            &format!("/tags/{}?{query}", path_label(resource_arn)),
            None,
        )
        .await
    }

    async fn list_tags(&self, resource_arn: &str) -> Reply {
        self.call("GET", &format!("/tags/{}", path_label(resource_arn)), None)
            .await
    }

    /// One entity of every taggable type this service holds, each created with `tags`, returned
    /// as `(entity type, the ARN it answers to)`.
    async fn one_of_every_entity(
        &self,
        suffix: &str,
        tags: &serde_json::Value,
    ) -> Vec<(&'static str, String)> {
        let with_tags = |body: serde_json::Value| {
            let mut body = body;
            if tags.as_object().is_some_and(|map| !map.is_empty()) {
                body["tags"] = tags.clone();
            }
            body
        };

        let rule_arn = self
            .created(
                "/rules",
                with_tags(serde_json::json!({
                    "ruleName": format!("tagged-rule-{suffix}"),
                    "firewallType": "WAF",
                    "ruleType": "CONFIGURATION",
                    "configuration": waf_configuration(),
                })),
                "ruleArn",
            )
            .await;
        let template_arn = self
            .created(
                "/templates",
                with_tags(serde_json::json!({
                    "templateName": format!("tagged-template-{suffix}"),
                    "firewallType": "WAF",
                    "associatedRuleList": [{"ruleIdentifier": rule_arn}],
                })),
                "templateArn",
            )
            .await;
        let policy_arn = self
            .created(
                "/policies",
                with_tags(serde_json::json!({
                    "policyName": format!("tagged-policy-{suffix}"),
                    "firewallType": "WAF",
                    "priority": 10,
                    "associatedTemplateAndRuleList": [{"templateIdentifier": template_arn}],
                    "policyConfiguration": policy_configuration(),
                })),
                "policyArn",
            )
            .await;
        let scope_arn = self
            .created(
                "/scopes",
                with_tags(serde_json::json!({
                    "scopeName": format!("tagged-scope-{suffix}"),
                    "scopeConfiguration": {
                        "resourceScopes": {"AWS::EC2::EIP": {"includeAll": true}}
                    },
                })),
                "scopeArn",
            )
            .await;
        let deployment_arn = self
            .created(
                "/deployments",
                with_tags(serde_json::json!({
                    "deploymentName": format!("tagged-deployment-{suffix}"),
                    "deploymentConfiguration": {"enableCrossAccountVisibility": false},
                    "associatedPolicyList": [{"policyIdentifier": policy_arn}],
                    "associatedScopeList": [{"scopeIdentifier": scope_arn}],
                })),
                "deploymentArn",
            )
            .await;

        vec![
            ("rule", rule_arn),
            ("template", template_arn),
            ("policy", policy_arn),
            ("scope", scope_arn),
            ("deployment", deployment_arn),
        ]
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

/// What one tag-write row does and what the resource holds afterwards.
struct WriteRow {
    case: &'static str,
    /// The tags the entity's create was given.
    created_with: serde_json::Value,
    /// The pairs the tag write carries.
    written: serde_json::Value,
    /// The set a read reports once that write landed.
    expected: serde_json::Value,
}

/// A tag written through the tag plane is in the next read's map, for every taggable entity
/// type, whether it is a new key, several new keys, or a key the create already held.
#[tokio::test]
async fn a_tag_write_is_in_the_next_read() {
    let rows = [
        WriteRow {
            case: "one key added to a resource created without tags",
            created_with: serde_json::json!({}),
            written: serde_json::json!({"sim2real": "probe"}),
            expected: serde_json::json!({"sim2real": "probe"}),
        },
        WriteRow {
            case: "one key added beside the create's own tags",
            created_with: serde_json::json!({"env": "test"}),
            written: serde_json::json!({"team": "network"}),
            expected: serde_json::json!({"env": "test", "team": "network"}),
        },
        WriteRow {
            case: "several keys added beside the create's own tags",
            created_with: serde_json::json!({"env": "test"}),
            written: serde_json::json!({"team": "network", "owner": "platform", "cost.center": "1"}),
            expected: serde_json::json!({
                "env": "test",
                "team": "network",
                "owner": "platform",
                "cost.center": "1",
            }),
        },
        WriteRow {
            case: "a key the create already held is overwritten",
            created_with: serde_json::json!({"env": "test", "team": "network"}),
            written: serde_json::json!({"env": "prod"}),
            expected: serde_json::json!({"env": "prod", "team": "network"}),
        },
        WriteRow {
            // `TagValue` is modelled `@length(min: 0)`, so an empty value is a tag value.
            case: "a key written with the empty value the model admits",
            created_with: serde_json::json!({"env": "test"}),
            written: serde_json::json!({"team": ""}),
            expected: serde_json::json!({"env": "test", "team": ""}),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let case = row.case;
        let entities = emulator
            .one_of_every_entity(&index.to_string(), &row.created_with)
            .await;

        for (entity, arn) in &entities {
            let written = emulator.tag(arn, row.written.clone()).await;
            assert_eq!(
                written.status, 204,
                "case {case:?} ({entity}): expected HTTP 204 from TagResource, got {} {:?}",
                written.status, written.json
            );

            let read = emulator.list_tags(arn).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} ({entity}): expected HTTP 200 from ListTagsForResource, got {} \
                 {:?}",
                read.status, read.json
            );
            assert_eq!(
                read.json.get("tags"),
                Some(&row.expected),
                "case {case:?} ({entity}): expected the written tags beside the create's own, \
                 got {:?}",
                read.json
            );
        }
    }
}

/// What one removal row names and what survives it.
struct RemovalRow {
    case: &'static str,
    /// The keys `UntagResource` names.
    removed: &'static [&'static str],
    /// The set a read reports once that removal landed.
    expected: serde_json::Value,
}

/// An untag removes exactly the keys it names and leaves every other key the resource carries,
/// for every taggable entity type; naming a key the resource does not hold still succeeds.
#[tokio::test]
async fn an_untag_removes_only_the_keys_it_names() {
    // Every entity starts from this set — the create's own tags plus one added through the tag
    // plane, so the removal half is shown to reach a tag of either provenance.
    let created_with = serde_json::json!({"env": "test", "owner": "platform"});
    let written = serde_json::json!({"team": "network"});

    let rows = [
        RemovalRow {
            case: "one create-time key",
            removed: &["env"],
            expected: serde_json::json!({"owner": "platform", "team": "network"}),
        },
        RemovalRow {
            case: "the key the tag plane added",
            removed: &["team"],
            expected: serde_json::json!({"env": "test", "owner": "platform"}),
        },
        RemovalRow {
            case: "several keys at once",
            removed: &["env", "team"],
            expected: serde_json::json!({"owner": "platform"}),
        },
        RemovalRow {
            case: "a key the resource does not hold",
            removed: &["absent"],
            expected: serde_json::json!({"env": "test", "owner": "platform", "team": "network"}),
        },
        RemovalRow {
            case: "a held key beside one the resource does not hold",
            removed: &["absent", "owner"],
            expected: serde_json::json!({"env": "test", "team": "network"}),
        },
        RemovalRow {
            case: "every key the resource carries",
            removed: &["env", "owner", "team"],
            expected: serde_json::json!({}),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let case = row.case;
        let entities = emulator
            .one_of_every_entity(&index.to_string(), &created_with)
            .await;

        for (entity, arn) in &entities {
            let tagged = emulator.tag(arn, written.clone()).await;
            assert_eq!(
                tagged.status, 204,
                "case {case:?} ({entity}): expected HTTP 204 from TagResource, got {} {:?}",
                tagged.status, tagged.json
            );

            let untagged = emulator.untag(arn, row.removed).await;
            assert_eq!(
                untagged.status, 204,
                "case {case:?} ({entity}): expected HTTP 204 from UntagResource, got {} {:?}",
                untagged.status, untagged.json
            );

            let read = emulator.list_tags(arn).await;
            assert_eq!(
                read.json.get("tags"),
                Some(&row.expected),
                "case {case:?} ({entity}): expected only the unnamed keys to survive, got {:?}",
                read.json
            );
        }
    }
}

/// A tag write that would leave the resource holding more tags than a `TagMap` may carry
/// (modelled `@length(max: 200)`, so a larger set is one no read could answer with) is refused,
/// while a write that only overwrites keys the resource already holds at that ceiling lands.
#[tokio::test]
async fn a_write_past_the_tag_map_maximum_is_refused() {
    let emulator = Emulator::new();
    let arn = emulator
        .created(
            "/rules",
            serde_json::json!({
                "ruleName": "tag-ceiling-rule",
                "firewallType": "WAF",
                "ruleType": "CONFIGURATION",
                "configuration": waf_configuration(),
            }),
            "ruleArn",
        )
        .await;

    // The largest set one write may carry, which is also the largest a resource may hold.
    let full: serde_json::Map<String, serde_json::Value> = (0..200)
        .map(|index| (format!("key{index}"), serde_json::json!("v")))
        .collect();
    let filled = emulator
        .tag(&arn, serde_json::Value::Object(full.clone()))
        .await;
    assert_eq!(
        filled.status, 204,
        "case a write of the maximum set: expected HTTP 204, got {} {:?}",
        filled.status, filled.json
    );

    let past = emulator
        .tag(&arn, serde_json::json!({"one-too-many": "v"}))
        .await;
    assert_eq!(
        (past.status, past.error_code.as_deref()),
        (400, Some("ValidationException")),
        "case a key past the maximum: expected the modelled 400, got {} {:?}",
        past.status,
        past.json
    );

    // Overwriting a key the resource already carries does not grow the set, so it is admitted
    // even at the ceiling.
    let overwrite = emulator.tag(&arn, serde_json::json!({"key0": "w"})).await;
    assert_eq!(
        overwrite.status, 204,
        "case overwriting a held key at the ceiling: expected HTTP 204, got {} {:?}",
        overwrite.status, overwrite.json
    );

    let read = emulator.list_tags(&arn).await;
    let tags = read.json["tags"].as_object().expect("a tag map");
    assert_eq!(
        tags.len(),
        200,
        "case the set after the refusal: expected the resource to still hold 200 tags, got {}",
        tags.len()
    );
    assert_eq!(
        tags.get("key0").and_then(serde_json::Value::as_str),
        Some("w"),
        "case the set after the refusal: expected the overwritten value, got {:?}",
        tags.get("key0")
    );
    assert!(
        !tags.contains_key("one-too-many"),
        "case the set after the refusal: the refused key must not be stored, got {:?}",
        read.json
    );
}

/// A tag write addressed to an ARN no resource answers to is the modelled 404, stating the tag
/// plane's own sentence for a resource that cannot take the write and reporting the resource the
/// ARN addresses through `resourceType` / `resourceId`.
#[tokio::test]
async fn a_tag_write_on_an_unheld_arn_is_not_found() {
    let emulator = Emulator::new();
    // Each ARN is built the way this service's own creates build one
    // (`arn:<partition>:network-security-manager:<region>:<account>:<type>:<id>`), so the row is
    // an identifier of exactly the form a client would hold after a delete.
    let entities = [
        ("rule", "Rule"),
        ("template", "Template"),
        ("policy", "Policy"),
        ("scope", "Scope"),
        ("deployment", "Deployment"),
    ];

    for (segment, resource_type) in entities {
        let entity_id = format!("absent{segment}");
        let arn = engine::emulator_arn(
            "network-security-manager",
            "us-east-1",
            &format!("{segment}:{entity_id}"),
        );

        for (case, reply) in [
            (
                "TagResource",
                emulator
                    .tag(&arn, serde_json::json!({"team": "network"}))
                    .await,
            ),
            ("UntagResource", emulator.untag(&arn, &["team"]).await),
        ] {
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case} on an absent {segment}: expected the modelled 404, got {} {:?}",
                reply.status,
                reply.json
            );
            assert_eq!(
                reply.json["message"].as_str(),
                Some("The specified resource does not exist or is not in an active state."),
                "case {case} on an absent {segment}: expected the tag plane's own wording for a \
                 resource that cannot take the write, got {:?}",
                reply.json
            );
            assert_eq!(
                (
                    reply.json["resourceType"].as_str(),
                    reply.json["resourceId"].as_str(),
                ),
                (Some(resource_type), Some(arn.as_str())),
                "case {case} on an absent {segment}: expected the resource the ARN addresses, \
                 reported under the name the request gave it, got {:?}",
                reply.json
            );
        }
    }
}
