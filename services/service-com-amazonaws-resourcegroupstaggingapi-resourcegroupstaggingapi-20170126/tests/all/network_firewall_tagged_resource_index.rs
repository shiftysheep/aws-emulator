// SPDX-License-Identifier: CC0-1.0

//! AWS Network Firewall as an OWNING service of this API.
//!
//! The rule under test: this API is a per-ARN VIEW over the owning service's own tag store.
//! Every resource an owning service holds a tag set for is a row of the projection the
//! reporting reads select out of, keyed by the ARN that service minted and carrying that
//! resource's current tags; and for every ARN of a write, the service that owns the ARN's
//! namespace resolves it and holds its tags — so a tag written here is the tag that service
//! reports, a tag that service wrote is discoverable here, and an ARN of a kind that service
//! tags but holds no resource for is reported in `FailedResourcesMap` keyed by that ARN,
//! carrying that service's own HTTP status, error code and message, while every other ARN of
//! the same batch is written.
//!
//! Network Firewall holds the tag set of a firewall, a firewall policy and a rule group, so
//! each of those records is the one tag home: its `ListTagsForResource`, `GetResources` and
//! the tag writes of both APIs read and write ONE set.
//!
//! Every test drives the real wire path over ONE engine carrying both services, which is how
//! the emulator runs: this API's awsJson1_1 front door and Network Firewall's awsJson1_0 one,
//! both signed for a Region that is neither service's fallback, so a projection or an ARN
//! that ignored the request's credential scope would be visible.
//!
//! The tables span what the rule generalises over: the KIND of Network Firewall resource (a
//! firewall, a firewall policy and a rule group of each half of the service), how many tags
//! it carries and where they came from (its create, this API, that service's own
//! `TagResource`), and the ways an ARN of this namespace can name no resource — a name nobody
//! created, both resource-field separator forms, another account, and a name that exists only
//! under another taggable kind. The resource nobody created, batched beside one live
//! resource, is one row.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_networkfirewall_networkfirewall_20201112 as owner_networkfirewall;
use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService as TaggingService;
use smithy_server_runtime::MultiServiceRouter;

use crate::elb_tagged_resource_index::{account, expected, page_arns, page_tags};

/// The Region every request below is signed for, and therefore the one both endpoints serve.
const REGION: &str = "eu-west-2";

/// The SigV4 signing name this API is routed on.
const TAGGING: &str = "tagging";

/// The SigV4 signing name Network Firewall is routed on (`aws.auth#sigv4$name`).
const NETWORK_FIREWALL: &str = "network-firewall";

/// The `X-Amz-Target` prefix of the Network Firewall service shape, as that model names it.
const NFW_TARGET_PREFIX: &str = "NetworkFirewall_20201112";

/// Network Firewall's fixed sentence for the not-found class, as its own tag operations word
/// it — it names neither the resource, nor its type, nor its ARN, so the ARN appears only as
/// the `FailedResourcesMap` key.
const NOT_FOUND: &str = "No object with the provided name or resource identifier was found";

/// A router carrying this API and Network Firewall over ONE engine — the arrangement
/// `core/router` builds.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise handler behaviour, not SigV4: the `Authorization` header below is
    // present because it is what routes a request to a signing name, not to be verified.
    router.set_request_authentication(false);
    router.register_service(TaggingService::new(Arc::clone(&engine)));
    router.register_service(owner_networkfirewall::EmulatedService::new(engine));
    router
}

/// The `Authorization` header that routes a request to `signing_name` in [`REGION`].
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0"
    )
}

/// One operation on an awsJson front door, returning its HTTP status and parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    content_type: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", content_type)
        .header("x-amz-target", target)
        .header("authorization", authorization(signing_name))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{target} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// One tagging-API operation.
async fn tagging(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(
        router,
        TAGGING,
        &format!("ResourceGroupsTaggingAPI_20170126.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
    .await
}

/// One tagging-API operation that must answer 200.
async fn tagging_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = tagging(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with body {parsed}"
    );
    parsed
}

/// One Network Firewall operation, on its own awsJson1_0 front door.
async fn nfw(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(
        router,
        NETWORK_FIREWALL,
        &format!("{NFW_TARGET_PREFIX}.{operation}"),
        "application/x-amz-json-1.0",
        body,
    )
    .await
}

/// One Network Firewall operation that must answer 200.
async fn nfw_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = nfw(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with body {parsed}"
    );
    parsed
}

/// The error code an awsJson error carries, as the bare shape name a client branches on.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The tag map Network Firewall's own `ListTagsForResource` reports for one ARN.
async fn nfw_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let body = nfw_ok(
        router,
        "ListTagsForResource",
        json!({ "ResourceArn": arn, "MaxResults": 100 }),
    )
    .await;
    body["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("a ListTagsForResource body with no Tags: {body}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().expect("Tag.Key").to_string(),
                tag["Value"].as_str().expect("Tag.Value").to_string(),
            )
        })
        .collect()
}

/// `tags` as the `Tag` list Network Firewall's own wire carries.
fn tag_list(tags: &[(&str, &str)]) -> Value {
    json!(tags
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect::<Vec<Value>>())
}

/// `GetResources` restricted to one ARN.
async fn resources_for(router: &MultiServiceRouter, arn: &str) -> Value {
    tagging_ok(router, "GetResources", json!({ "ResourceARNList": [arn] })).await
}

/// The ARNs `GetResources` reports for one request, sorted.
async fn query_arns(router: &MultiServiceRouter, request: Value) -> Vec<String> {
    let body = tagging_ok(router, "GetResources", request).await;
    let mut arns = page_arns(&body);
    arns.sort();
    arns
}

/// The taggable record kinds Network Firewall holds a tag set for ("firewalls, firewall
/// policies, and rule groups", `TagResource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Firewall,
    FirewallPolicy,
    /// A rule group of one half of the service: `STATELESS` or `STATEFUL`.
    RuleGroup(&'static str),
}

/// One Network Firewall resource a case drives the loop over: the kind, the name its create
/// carries, the tags that create recorded, and the `service:resourceType` key its ARN carries.
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    created_with: &'static [(&'static str, &'static str)],
    resource_type: &'static str,
}

/// The resources the tables below span: EVERY taggable kind, and the tag counts a create can
/// carry (none, one, several).
///
/// Source for the resource-type keys: "the string for each service name and resource type is
/// the same as that embedded in a resource's ARN" (`GetResourcesInput$ResourceTypeFilters`),
/// and a Network Firewall ARN carries `firewall/<name>`, `firewall-policy/<name>` or
/// `<stateless|stateful>-rulegroup/<name>`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a firewall policy created with two tags",
            kind: Kind::FirewallPolicy,
            name: "indexed-policy",
            created_with: &[("sim2real", "seeded"), ("owner", "netops")],
            resource_type: "network-firewall:firewall-policy",
        },
        Row {
            case: "a stateful rule group created with two tags",
            kind: Kind::RuleGroup("STATEFUL"),
            name: "indexed-stateful-group",
            created_with: &[("sim2real", "seeded"), ("owner", "netops")],
            resource_type: "network-firewall:stateful-rulegroup",
        },
        Row {
            case: "a stateless rule group created with one tag",
            kind: Kind::RuleGroup("STATELESS"),
            name: "Indexed-Stateless-Group2",
            created_with: &[("sim2real", "seeded")],
            resource_type: "network-firewall:stateless-rulegroup",
        },
        Row {
            case: "a firewall created with one tag whose value is empty",
            kind: Kind::Firewall,
            name: "indexed-firewall",
            created_with: &[("sim2real", "")],
            resource_type: "network-firewall:firewall",
        },
        Row {
            case: "a stateful rule group created with no tags",
            kind: Kind::RuleGroup("STATEFUL"),
            name: "unindexed-stateful-group",
            created_with: &[],
            resource_type: "network-firewall:stateful-rulegroup",
        },
    ]
}

/// A minimal valid `FirewallPolicy` document: the two members the model marks required.
fn policy_document() -> Value {
    json!({
        "StatelessDefaultActions": ["aws:forward_to_sfe"],
        "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
    })
}

/// A minimal valid `RuleGroup` document for one half of the service, carrying one rule.
fn rule_group_document(group_type: &str) -> Value {
    if group_type == "STATELESS" {
        json!({ "RulesSource": { "StatelessRulesAndCustomActions": {
            "StatelessRules": [{
                "Priority": 1,
                "RuleDefinition": { "Actions": ["aws:pass"], "MatchAttributes": {} },
            }],
        }}})
    } else {
        json!({ "RulesSource": {
            "RulesString": "pass tcp any any -> any 443 (msg:\"allowed\"; sid:1; rev:1;)",
        }})
    }
}

/// Create a firewall policy through Network Firewall's own API and answer its ARN.
async fn create_policy(router: &MultiServiceRouter, name: &str, tags: &[(&str, &str)]) -> String {
    let mut body = json!({ "FirewallPolicyName": name, "FirewallPolicy": policy_document() });
    if !tags.is_empty() {
        body["Tags"] = tag_list(tags);
    }
    let created = nfw_ok(router, "CreateFirewallPolicy", body).await;
    created["FirewallPolicyResponse"]["FirewallPolicyArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no FirewallPolicyArn in {created}"))
        .to_string()
}

/// Create one row's resource through Network Firewall's own API, answering the ARN that
/// service minted.
async fn create(router: &MultiServiceRouter, row: &Row, suffix: &str) -> String {
    let name = format!("{}-{suffix}", row.name);
    let arn = match row.kind {
        Kind::FirewallPolicy => create_policy(router, &name, row.created_with).await,
        Kind::RuleGroup(group_type) => {
            let mut body = json!({
                "RuleGroupName": name,
                "Type": group_type,
                "Capacity": 10,
                "RuleGroup": rule_group_document(group_type),
            });
            if !row.created_with.is_empty() {
                body["Tags"] = tag_list(row.created_with);
            }
            let created = nfw_ok(router, "CreateRuleGroup", body).await;
            created["RuleGroupResponse"]["RuleGroupArn"]
                .as_str()
                .unwrap_or_else(|| panic!("no RuleGroupArn in {created}"))
                .to_string()
        }
        Kind::Firewall => {
            // A firewall names the policy it enforces, which is a resource of that service
            // too, so one is created for it first.
            let policy = create_policy(router, &format!("{name}-policy"), &[]).await;
            let mut body = json!({
                "FirewallName": name,
                "FirewallPolicyArn": policy,
                "VpcId": "vpc-0123abcd",
                "SubnetMappings": [{ "SubnetId": "subnet-0123abcd" }],
            });
            if !row.created_with.is_empty() {
                body["Tags"] = tag_list(row.created_with);
            }
            let created = nfw_ok(router, "CreateFirewall", body).await;
            created["Firewall"]["FirewallArn"]
                .as_str()
                .unwrap_or_else(|| panic!("no FirewallArn in {created}"))
                .to_string()
        }
    };
    assert!(
        arn.starts_with(&format!("arn:aws:network-firewall:{REGION}:{}:", account())),
        "case {:?}: the resource must be minted in the serving Region and account, got {arn}",
        row.case
    );
    arn
}

/// The tags a Network Firewall create recorded are the resource's own, so `GetResources`
/// reports them with no tagging call in between — and that service's own
/// `ListTagsForResource` reports the same pairs, because there is ONE tag set and both
/// operations read it. A resource carrying no tag is in neither answer: "GetResources does not
/// return untagged resources."
#[tokio::test]
async fn create_time_network_firewall_tags_are_reported_by_get_resources() {
    let router = emulator();
    for row in rows() {
        let arn = create(&router, &row, "create-time").await;
        let want = expected(row.created_with);

        let page = resources_for(&router, &arn).await;
        let arns = page_arns(&page);
        if row.created_with.is_empty() {
            assert!(
                arns.is_empty(),
                "case {:?}: an untagged resource must not be reported, got {arns:?}",
                row.case
            );
        } else {
            assert_eq!(
                arns,
                vec![arn.clone()],
                "case {:?}: expected exactly one mapping for {arn}, got {arns:?}",
                row.case
            );
            let got = page_tags(&page, &arn);
            assert_eq!(
                got, want,
                "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
                row.case
            );
            // And the resource is discoverable BY one of the tags its create recorded, which
            // is the query a cost-allocation client reaches these resources with.
            let (key, value) = row.created_with[0];
            let selected = query_arns(
                &router,
                json!({ "TagFilters": [{ "Key": key, "Values": [value] }] }),
            )
            .await;
            assert!(
                selected.contains(&arn),
                "case {:?}: expected the tag query {key}={value} to select {arn}, got \
                 {selected:?}",
                row.case
            );
        }

        let echoed = nfw_tags(&router, &arn).await;
        assert_eq!(
            echoed, want,
            "case {:?}: expected ListTagsForResource to report {want:?} for {arn}, got {echoed:?}",
            row.case
        );
    }
}

/// Network Firewall holds the tag set of the resource this API is asked to tag, so the
/// resource has ONE tag home: that service's own record. A tag written through this API is
/// immediately the tag its `ListTagsForResource` reports, the keys the create recorded are
/// left exactly as they were, a tag that service's own `TagResource` wrote is reported here,
/// and an untag through either API removes the key from that same record — so the resource
/// drops out of a listing filtered on the removed key while every other resource stays.
#[tokio::test]
async fn tags_written_through_this_api_are_network_firewalls_own_tags() {
    let router = emulator();
    for row in rows() {
        let arn = create(&router, &row, "write-loop").await;

        let body = tagging_ok(
            &router,
            "TagResources",
            json!({
                "ResourceARNList": [&arn],
                // The cost-centre VALUE is this row's own, so the query below selects this
                // resource alone out of everything the loop has tagged so far.
                "Tags": { "sim2real-costcentre": row.name, "sim2real-owner": "platform" },
            }),
        )
        .await;
        assert_eq!(
            body["FailedResourcesMap"],
            json!({}),
            "case {:?}: expected no failed resource for {arn}, got {}",
            row.case,
            body["FailedResourcesMap"]
        );

        let mut want = expected(row.created_with);
        want.insert("sim2real-costcentre".to_string(), row.name.to_string());
        want.insert("sim2real-owner".to_string(), "platform".to_string());
        let got = nfw_tags(&router, &arn).await;
        assert_eq!(
            got, want,
            "case {:?}: expected ListTagsForResource to report {want:?} for {arn}, got {got:?}",
            row.case
        );

        // The resource is discoverable BY the tag this API just wrote, among the resources of
        // that service, carrying its whole tag set.
        let selected = query_arns(
            &router,
            json!({
                "TagFilters": [{ "Key": "sim2real-costcentre", "Values": [row.name] }],
                "ResourceTypeFilters": ["network-firewall"],
            }),
        )
        .await;
        assert_eq!(
            selected,
            vec![arn.clone()],
            "case {:?}: expected the tag query to select {arn}, got {selected:?}",
            row.case
        );
        let page = resources_for(&router, &arn).await;
        let got = page_tags(&page, &arn);
        assert_eq!(
            got, want,
            "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
            row.case
        );

        // A tag written by that service's OWN API lands in the same set.
        nfw_ok(
            &router,
            "TagResource",
            json!({ "ResourceArn": &arn, "Tags": tag_list(&[("sim2real-team", "finance")]) }),
        )
        .await;
        want.insert("sim2real-team".to_string(), "finance".to_string());
        let page = resources_for(&router, &arn).await;
        let got = page_tags(&page, &arn);
        assert_eq!(
            got, want,
            "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
            row.case
        );

        // An untag through this API removes the key from that one record.
        let body = tagging_ok(
            &router,
            "UntagResources",
            json!({ "ResourceARNList": [&arn], "TagKeys": ["sim2real-owner"] }),
        )
        .await;
        assert_eq!(
            body["FailedResourcesMap"],
            json!({}),
            "case {:?}: expected no failed resource for {arn}, got {}",
            row.case,
            body["FailedResourcesMap"]
        );
        want.remove("sim2real-owner");
        let got = nfw_tags(&router, &arn).await;
        assert_eq!(
            got, want,
            "case {:?}: expected the untag to leave {want:?} on {arn}, got {got:?}",
            row.case
        );
        let selected = query_arns(
            &router,
            json!({
                "TagFilters": [{ "Key": "sim2real-owner" }],
                "ResourceTypeFilters": ["network-firewall"],
            }),
        )
        .await;
        assert!(
            selected.is_empty(),
            "case {:?}: expected the removed key to select nothing, got {selected:?}",
            row.case
        );

        // And an untag through THAT service's own API withdraws the resource from a listing
        // filtered on the removed key, while the keys it still carries go on matching.
        nfw_ok(
            &router,
            "UntagResource",
            json!({ "ResourceArn": &arn, "TagKeys": ["sim2real-team"] }),
        )
        .await;
        want.remove("sim2real-team");
        let selected = query_arns(
            &router,
            json!({ "TagFilters": [{ "Key": "sim2real-team", "Values": ["finance"] }] }),
        )
        .await;
        assert!(
            selected.is_empty(),
            "case {:?}: expected the natively removed key to select nothing, got {selected:?}",
            row.case
        );
        let selected = query_arns(
            &router,
            json!({
                "TagFilters": [{ "Key": "sim2real-costcentre", "Values": [row.name] }],
            }),
        )
        .await;
        assert_eq!(
            selected,
            vec![arn.clone()],
            "case {:?}: expected the kept key to go on selecting {arn}, got {selected:?}",
            row.case
        );
        let page = resources_for(&router, &arn).await;
        let got = page_tags(&page, &arn);
        assert_eq!(
            got, want,
            "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
            row.case
        );
    }
}

/// `ResourceTypeFilters` select Network Firewall resources by the `service[:resourceType]` key
/// their ARN carries: the bare service token selects every kind, a qualified one selects its
/// own kind, and a type nothing answers to is an empty page, not an error.
#[tokio::test]
async fn resource_type_filters_select_network_firewall_resources() {
    let router = emulator();
    let mut by_type: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut every: Vec<String> = Vec::new();
    for row in rows() {
        let arn = create(&router, &row, "type-filter").await;
        if row.created_with.is_empty() {
            // Untagged, so no reporting read selects it under any filter.
            continue;
        }
        by_type.entry(row.resource_type).or_default().push(arn.clone());
        every.push(arn);
    }
    for arns in by_type.values_mut() {
        arns.sort();
    }
    every.sort();

    let qualified: Vec<(&str, Vec<&str>, Vec<String>)> = by_type
        .iter()
        .map(|(resource_type, arns)| (*resource_type, vec![*resource_type], arns.clone()))
        .collect();
    let mut cases: Vec<(&str, Vec<&str>, Vec<String>)> = vec![
        ("the bare service token", vec!["network-firewall"], every.clone()),
        // Network Firewall holds no tag set for a VPC endpoint association, so nothing
        // answers to this kind.
        (
            "a kind nothing tagged",
            vec!["network-firewall:vpc-endpoint-association"],
            Vec::new(),
        ),
    ];
    cases.extend(qualified);

    for (case, filters, want) in cases {
        let got = query_arns(&router, json!({ "ResourceTypeFilters": filters })).await;
        assert_eq!(
            got, want,
            "case {case:?}: expected ResourceTypeFilters={filters:?} to select {want:?}, got \
             {got:?}"
        );
    }
}

/// An ARN of this namespace that Network Firewall holds no resource for is answered per
/// RESOURCE, with that service's own refusal: its `ResourceNotFoundException`, the HTTP 400
/// its model classifies that exception at, and its one fixed sentence for the class. The other
/// ARNs of the same batch are tagged, nothing is created for the failed entry, and the same
/// holds for `UntagResources`.
#[tokio::test]
async fn an_absent_network_firewall_arn_in_a_batch_carries_its_own_refusal() {
    let router = emulator();
    let live_row = Row {
        case: "the live rule group of every batch",
        kind: Kind::RuleGroup("STATEFUL"),
        name: "live-stateful-group",
        created_with: &[("sim2real", "seeded")],
        resource_type: "network-firewall:stateful-rulegroup",
    };
    let live = create(&router, &live_row, "absent-arns").await;
    // A STATELESS group, so one row can name an existing rule-group NAME under the other half
    // of the service — a resource that half holds nothing for.
    let stateless_row = Row {
        case: "the stateless group whose name the rows reuse",
        kind: Kind::RuleGroup("STATELESS"),
        name: "only-stateless-group",
        created_with: &[("sim2real", "seeded")],
        resource_type: "network-firewall:stateless-rulegroup",
    };
    let stateless = create(&router, &stateless_row, "absent-arns").await;
    let stateless_name = stateless
        .rsplit('/')
        .next()
        .expect("the stateless group's name")
        .to_string();

    let account = account();
    let prefix = format!("arn:aws:network-firewall:{REGION}:{account}");
    // The rows span what the rule generalises over: every taggable kind, both resource-field
    // separator forms AWS writes, another account in the same Region, and a name that exists
    // only under another taggable kind — each of them an ARN of this namespace addressing a
    // kind that service tags and naming a resource it holds nothing for. The first row is the
    // shape a client builds by appending to an ARN it already holds.
    let cases: Vec<(&str, String)> = vec![
        ("a live ARN with a suffix nobody minted", format!("{live}-absent")),
        ("a firewall nobody created", format!("{prefix}:firewall/absent")),
        (
            "a firewall policy nobody created",
            format!("{prefix}:firewall-policy/absent"),
        ),
        (
            "a stateless rule group nobody created",
            format!("{prefix}:stateless-rulegroup/absent"),
        ),
        (
            "a stateful rule group nobody created, colon form",
            format!("{prefix}:stateful-rulegroup:absent"),
        ),
        (
            "another account's rule group in this Region",
            format!("arn:aws:network-firewall:{REGION}:210987654321:stateful-rulegroup/absent"),
        ),
        (
            "a stateless group's name read as a stateful one",
            format!("{prefix}:stateful-rulegroup/{stateless_name}"),
        ),
    ];

    for (case, arn) in cases {
        for (operation, request) in [
            (
                "TagResources",
                json!({
                    "ResourceARNList": [&arn, &live],
                    "Tags": { "batch": "sim2real" },
                }),
            ),
            (
                "UntagResources",
                json!({ "ResourceARNList": [&arn, &live], "TagKeys": ["batch"] }),
            ),
        ] {
            let body = tagging_ok(&router, operation, request).await;
            let failures = body["FailedResourcesMap"]
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: no FailedResourcesMap in {body}"));
            assert_eq!(
                failures.keys().collect::<Vec<&String>>(),
                vec![&arn],
                "case {case:?} ({operation}): expected exactly {arn} to fail, got {:?}",
                failures.keys().collect::<Vec<&String>>()
            );
            let failure = &failures[&arn];
            assert_eq!(
                (
                    failure["StatusCode"].clone(),
                    failure["ErrorCode"].clone(),
                    failure["ErrorMessage"].clone(),
                ),
                (
                    json!(400),
                    json!("ResourceNotFoundException"),
                    json!(NOT_FOUND)
                ),
                "case {case:?} ({operation}): expected the owning service's own not-found \
                 refusal for {arn}, got {failure}"
            );
            // The sentence is fixed text: nothing of the ARN the request named reaches it.
            let message = failure["ErrorMessage"].as_str().unwrap_or_default();
            assert!(
                !message.contains(&arn) && !message.contains("arn:aws:network-firewall"),
                "case {case:?} ({operation}): the not-found sentence must interpolate nothing \
                 from the request, got {message:?}"
            );
        }

        // Nothing was created for the failed entry: that service still holds no resource for
        // the ARN, and no mapping answers to it.
        let (status, listed) = nfw(
            &router,
            "ListTagsForResource",
            json!({ "ResourceArn": &arn }),
        )
        .await;
        assert_eq!(
            (status, error_code(&listed).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a failed entry must create nothing, got {status} with body {listed}"
        );
        let page = resources_for(&router, &arn).await;
        let arns = page_arns(&page);
        assert!(
            arns.is_empty(),
            "case {case:?}: expected no mapping for {arn}, got {arns:?}"
        );
    }

    // The live rule group in every batch above did carry the write, and the last untag removed
    // it again — the per-resource failures changed nothing about it. The stateless group whose
    // name the rows reused was never touched.
    for (label, arn) in [("the live group", &live), ("the stateless group", &stateless)] {
        let got = nfw_tags(&router, arn).await;
        assert_eq!(
            got,
            expected(&[("sim2real", "seeded")]),
            "case {label:?}: a resource of the batch must keep its own tags, got {got:?}"
        );
    }
}
