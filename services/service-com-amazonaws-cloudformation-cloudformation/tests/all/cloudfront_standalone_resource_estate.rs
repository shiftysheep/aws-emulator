// SPDX-License-Identifier: CC0-1.0

//! A stack whose resources are Amazon CloudFront's STANDALONE types — the ones that hang off
//! no distribution — end to end over each service's own wire.
//!
//! **The rule under test.** A create whose every declared resource reaches `CREATE_COMPLETE`
//! settles in `CREATE_COMPLETE`, and each declared `Output` is reported as a COMPLETE pair —
//! the `OutputKey` AND the `OutputValue` its `Ref`/`Fn::GetAtt` resolved to against the
//! resource the OWNING service really holds. Nothing is rolled back while nothing failed: a
//! create that settles complete records no resource in a `*_FAILED` status and deletes none of
//! what it made. `StackStatus` is an enum carrying both `CREATE_COMPLETE` and
//! `ROLLBACK_COMPLETE` (`smithy_query(query="shape",shape="StackStatus")`), and
//! `StackEvent$ResourceStatusReason` is the "success/failure message associated with the
//! resource", so a rollback is always attributable — which is what
//! `cloudfront_public_key_refused_reason.rs` holds the refusing side of this surface to.
//!
//! Every published return value is CROSS-CHECKED against the owning service's own read rather
//! than against a form: the value the stack reports for an attribute only CloudFront can state
//! (a policy's `LastModifiedTime`, an identity's `S3CanonicalUserId`, a key value store's
//! `Status`, a connection function's `Stage`) has to be the one that service answers for the
//! resource the stack published the id of — so an output resolved to a stand-in, or to nothing
//! at all, fails here.
//!
//! The rows differ along what the rule generalises over: which of the seven standalone types is
//! declared, how many of them one stack declares (each alone, and all seven together), and the
//! template spelling (the JSON long form and the YAML short form, `!Ref`/`!GetAtt`). Each row
//! names its resources through `${AWS::StackName}`, so the same estate deployed twice is two
//! distinct sets of CloudFront resources rather than a conflict.
//!
//! Everything goes through the one router `harness.rs` builds: CloudFormation over awsQuery,
//! Amazon CloudFront over the restXml wire it speaks.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    cloudfront, physical_resource_id, settled_stack_status, CLOUDFRONT_API_VERSION,
};
use crate::stack_lifecycle::{
    call, create_stack, member, router, stack_event_members, xml_blocks, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The stage a connection function whose declaration asks for NO publish is in
/// (`AutoPublish` false), as CloudFront's own `FunctionStage` enum spells it
/// (`smithy_query(query="shape",shape="FunctionStage")`: `DEVELOPMENT`, `LIVE`).
const STAGE_DEVELOPMENT: &str = "DEVELOPMENT";

/// The code every row's connection function carries.
const CONNECTION_FUNCTION_CODE: &str = "function handler(event) { return event.request; }";

/// One standalone CloudFront resource type a template declares.
struct Standalone {
    /// The logical id the template declares it under, which is also the prefix of every output
    /// key that reads it.
    logical_id: &'static str,
    resource_type: &'static str,
    /// The `Properties` the declaration states.
    properties: Value,
    /// Every attribute the TYPE publishes, each paired with the member of the OWNING service's
    /// own read of the resource that reports the same value.
    attributes: &'static [(&'static str, &'static str)],
    /// The CloudFront path that reads the resource: what comes before the physical resource id
    /// the stack publishes, and what comes after it.
    read_path: (&'static str, &'static str),
}

/// A name derived from the stack's own name, so one estate deployed in two spellings declares
/// two distinct sets of CloudFront resources.
fn stack_scoped(suffix: &str) -> Value {
    json!({ "Fn::Sub": format!("${{AWS::StackName}}-{suffix}") })
}

/// The seven standalone types, each declared with the members its configuration requires.
///
/// The read path and the cross-checked member of each come from that type's own operation in
/// CloudFront's model (`smithy_query(query="operation",operation="GetOriginAccessControl,
/// GetCachePolicy,GetCloudFrontOriginAccessIdentity,GetOriginRequestPolicy,
/// GetResponseHeadersPolicy,DescribeKeyValueStore,DescribeConnectionFunction")`).
fn estate() -> Vec<Standalone> {
    vec![
        Standalone {
            logical_id: "Oac",
            resource_type: "AWS::CloudFront::OriginAccessControl",
            properties: json!({"OriginAccessControlConfig": {
                "Name": stack_scoped("oac"),
                "Description": "the origin access control the stack declared",
                "OriginAccessControlOriginType": "s3",
                "SigningBehavior": "always",
                "SigningProtocol": "sigv4",
            }}),
            attributes: &[("Id", "Id")],
            read_path: ("origin-access-control/", ""),
        },
        Standalone {
            logical_id: "CachePolicy",
            resource_type: "AWS::CloudFront::CachePolicy",
            properties: json!({"CachePolicyConfig": {
                "Name": stack_scoped("cache"),
                "MinTTL": 1,
                "DefaultTTL": 50,
                "MaxTTL": 100,
                "ParametersInCacheKeyAndForwardedToOrigin": {
                    "EnableAcceptEncodingGzip": false,
                    "HeadersConfig": {"HeaderBehavior": "none"},
                    "CookiesConfig": {"CookieBehavior": "none"},
                    "QueryStringsConfig": {"QueryStringBehavior": "none"},
                },
            }}),
            attributes: &[("Id", "Id"), ("LastModifiedTime", "LastModifiedTime")],
            read_path: ("cache-policy/", ""),
        },
        Standalone {
            logical_id: "Oai",
            resource_type: "AWS::CloudFront::CloudFrontOriginAccessIdentity",
            properties: json!({"CloudFrontOriginAccessIdentityConfig": {
                "Comment": "the origin access identity the stack declared",
            }}),
            attributes: &[("Id", "Id"), ("S3CanonicalUserId", "S3CanonicalUserId")],
            read_path: ("origin-access-identity/cloudfront/", ""),
        },
        Standalone {
            logical_id: "OriginRequestPolicy",
            resource_type: "AWS::CloudFront::OriginRequestPolicy",
            properties: json!({"OriginRequestPolicyConfig": {
                "Name": stack_scoped("origin-request"),
                "HeadersConfig": {"HeaderBehavior": "none"},
                "CookiesConfig": {"CookieBehavior": "none"},
                "QueryStringsConfig": {"QueryStringBehavior": "none"},
            }}),
            attributes: &[("Id", "Id"), ("LastModifiedTime", "LastModifiedTime")],
            read_path: ("origin-request-policy/", ""),
        },
        Standalone {
            logical_id: "ResponseHeadersPolicy",
            resource_type: "AWS::CloudFront::ResponseHeadersPolicy",
            properties: json!({"ResponseHeadersPolicyConfig": {
                "Name": stack_scoped("response-headers"),
                "SecurityHeadersConfig": {
                    "FrameOptions": {"FrameOption": "DENY", "Override": true},
                },
            }}),
            attributes: &[("Id", "Id"), ("LastModifiedTime", "LastModifiedTime")],
            read_path: ("response-headers-policy/", ""),
        },
        Standalone {
            logical_id: "Kvs",
            resource_type: "AWS::CloudFront::KeyValueStore",
            properties: json!({
                "Name": stack_scoped("kvs"),
                "Comment": "the key value store the stack declared",
            }),
            // The store's own read reports its ARN under the model's `ARN` spelling, while the
            // type publishes it as `Arn` (`smithy_query(query="shape",shape="KeyValueStore")`).
            attributes: &[("Arn", "ARN"), ("Id", "Id"), ("Status", "Status")],
            read_path: ("key-value-store/", ""),
        },
        Standalone {
            logical_id: "ConnFn",
            resource_type: "AWS::CloudFront::ConnectionFunction",
            properties: json!({
                "Name": stack_scoped("connfn"),
                "AutoPublish": false,
                "ConnectionFunctionConfig": {
                    "Comment": "the connection function the stack declared",
                    "Runtime": "cloudfront-js-2.0",
                },
                "ConnectionFunctionCode": CONNECTION_FUNCTION_CODE,
            }),
            attributes: &[
                ("ConnectionFunctionArn", "ConnectionFunctionArn"),
                ("CreatedTime", "CreatedTime"),
                ("Id", "Id"),
                ("LastModifiedTime", "LastModifiedTime"),
                ("Stage", "Stage"),
                ("Status", "Status"),
            ],
            read_path: ("connection-function/", "/describe"),
        },
    ]
}

/// One deployment of the rule: which of the estate's resources one stack declares, and the
/// spelling its template is written in.
struct Deployment {
    case: String,
    stack: String,
    /// Whether the template is the YAML short form rather than the JSON long form.
    yaml: bool,
    /// Which entries of [`estate`] the template declares.
    declared: Vec<usize>,
}

/// The table: the whole estate in both spellings, and each type alone in its own stack.
fn deployments(estate: &[Standalone]) -> Vec<Deployment> {
    let all: Vec<usize> = (0..estate.len()).collect();
    let mut rows = vec![
        Deployment {
            case: "all seven standalone types in one stack, JSON long form".to_string(),
            stack: "cfn-cf-estate-json".to_string(),
            yaml: false,
            declared: all.clone(),
        },
        Deployment {
            case: "all seven standalone types in one stack, YAML short form".to_string(),
            stack: "cfn-cf-estate-yaml".to_string(),
            yaml: true,
            declared: all,
        },
    ];
    for (index, resource) in estate.iter().enumerate() {
        rows.push(Deployment {
            case: format!("{} declared on its own", resource.resource_type),
            stack: format!("cfn-cf-alone-{}", resource.logical_id.to_lowercase()),
            // Alternate the spelling across the single-resource rows, so each type is reached
            // through both template readers across the table.
            yaml: index % 2 == 1,
            declared: vec![index],
        });
    }
    rows
}

/// Every output key a deployment declares: one `Ref` per resource and one per published
/// attribute, named `<logical id>Ref` and `<logical id><attribute>`.
fn declared_output_keys(estate: &[Standalone], row: &Deployment) -> Vec<String> {
    let mut keys = Vec::new();
    for index in &row.declared {
        let resource = &estate[*index];
        keys.push(format!("{}Ref", resource.logical_id));
        for (attribute, _) in resource.attributes {
            keys.push(format!("{}{attribute}", resource.logical_id));
        }
    }
    keys
}

/// The template one row deploys, in the spelling it names.
fn template(estate: &[Standalone], row: &Deployment) -> String {
    if row.yaml {
        yaml_template(estate, row)
    } else {
        json_template(estate, row)
    }
}

/// The JSON long form: `Fn::GetAtt` as a two-element list, `Ref` as an object.
fn json_template(estate: &[Standalone], row: &Deployment) -> String {
    let mut resources = Map::new();
    let mut outputs = Map::new();
    for index in &row.declared {
        let resource = &estate[*index];
        let logical_id = resource.logical_id;
        resources.insert(
            logical_id.to_string(),
            json!({"Type": resource.resource_type, "Properties": resource.properties}),
        );
        outputs.insert(
            format!("{logical_id}Ref"),
            json!({"Value": {"Ref": logical_id}}),
        );
        for (attribute, _) in resource.attributes {
            outputs.insert(
                format!("{logical_id}{attribute}"),
                json!({"Value": {"Fn::GetAtt": [logical_id, attribute]}}),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The YAML short form of the same declaration: `!Ref` and `!GetAtt <logical id>.<attribute>`,
/// with each `Properties` written as the flow mapping YAML shares with JSON.
fn yaml_template(estate: &[Standalone], row: &Deployment) -> String {
    let mut out = String::from("AWSTemplateFormatVersion: '2010-09-09'\nResources:\n");
    for index in &row.declared {
        let resource = &estate[*index];
        out.push_str(&format!(
            "  {}:\n    Type: {}\n    Properties: {}\n",
            resource.logical_id, resource.resource_type, resource.properties
        ));
    }
    out.push_str("Outputs:\n");
    for index in &row.declared {
        let resource = &estate[*index];
        let logical_id = resource.logical_id;
        out.push_str(&format!("  {logical_id}Ref:\n    Value: !Ref {logical_id}\n"));
        for (attribute, _) in resource.attributes {
            out.push_str(&format!(
                "  {logical_id}{attribute}:\n    Value: !GetAtt {logical_id}.{attribute}\n"
            ));
        }
    }
    out
}

/// Every output the settled stack reports, read member by member so a key stays paired with
/// its own value — and so a key reported with NO value is visible as the empty string instead
/// of silently borrowing the next one's.
async fn reported_outputs(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> BTreeMap<String, String> {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|entry| {
            let key = xml_text(entry, "OutputKey")?;
            Some((key, xml_text(entry, "OutputValue").unwrap_or_default()))
        })
        .collect()
}

/// CloudFront's own read of one declared resource, addressed by the physical resource id the
/// stack published for it.
async fn read_back(
    router: &MultiServiceRouter,
    resource: &Standalone,
    id: &str,
) -> (u16, String) {
    let (before, after) = resource.read_path;
    cloudfront(
        router,
        "GET",
        &format!("/{CLOUDFRONT_API_VERSION}/{before}{id}{after}"),
    )
    .await
}

/// One reported value with the trailing zeros of an RFC 3339 instant's fractional seconds
/// trimmed, so two serialisations of the SAME instant compare equal.
///
/// `2026-01-02T03:04:05.180Z` and `2026-01-02T03:04:05.18Z` are one instant written two ways,
/// and what the rule is about is the VALUE the stack published rather than how many digits the
/// answer it was read off wrote it with. Anything that is not such an instant is compared as it
/// reads.
fn same_instant_form(value: &str) -> String {
    let Some(head) = value.strip_suffix('Z') else {
        return value.to_string();
    };
    let Some((seconds, fraction)) = head.rsplit_once('.') else {
        return value.to_string();
    };
    if fraction.is_empty() || !fraction.chars().all(|held| held.is_ascii_digit()) {
        return value.to_string();
    }
    match fraction.trim_end_matches('0') {
        "" => format!("{seconds}Z"),
        trimmed => format!("{seconds}.{trimmed}Z"),
    }
}

/// A create whose every declared resource is created settles in `CREATE_COMPLETE` with every
/// declared output resolved against the resource Amazon CloudFront really holds, and rolls
/// nothing back.
#[tokio::test]
async fn a_standalone_cloudfront_estate_reaches_create_complete_with_its_outputs_resolved() {
    let router = router();
    let estate = estate();
    for row in deployments(&estate) {
        let case = row.case.as_str();
        let stack = row.stack.as_str();
        let (code, body) = create_stack(&router, stack, &template(&estate, &row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?}"
        );

        // Nothing failed, so nothing was rolled back: no resource of this stack is recorded in
        // a failed status, and none of what the create made was deleted again.
        let events = stack_event_members(&router, case, stack).await;
        let walked: Vec<(String, String)> = events
            .iter()
            .map(|event| {
                (
                    xml_text(event, "LogicalResourceId").unwrap_or_default(),
                    xml_text(event, "ResourceStatus").unwrap_or_default(),
                )
            })
            .collect();
        assert!(
            !walked
                .iter()
                .any(|(_, recorded)| recorded.ends_with("_FAILED")),
            "case {case:?}: a completed create records no failed resource, got {walked:?}"
        );
        assert!(
            !walked
                .iter()
                .any(|(_, recorded)| recorded.starts_with("DELETE_")),
            "case {case:?}: a completed create deletes nothing it made, got {walked:?}"
        );

        // Every declared output is a COMPLETE pair, and nothing beyond the declared keys is
        // reported.
        let outputs = reported_outputs(case, &router, stack).await;
        let declared = declared_output_keys(&estate, &row);
        assert_eq!(
            outputs.keys().cloned().collect::<Vec<String>>(),
            {
                let mut sorted = declared.clone();
                sorted.sort();
                sorted
            },
            "case {case:?}: expected exactly the declared outputs, got {outputs:?}"
        );
        for key in &declared {
            let value = &outputs[key];
            assert!(
                !value.trim().is_empty(),
                "case {case:?}: output {key} must carry a resolved value, got {value:?}"
            );
        }

        // ...and each value is the one the OWNING service reports for the resource the stack
        // published the identifier of.
        for index in &row.declared {
            let resource = &estate[*index];
            let logical_id = resource.logical_id;
            let id = physical_resource_id(&router, case, stack, logical_id).await;
            assert_eq!(
                outputs[&format!("{logical_id}Ref")], id,
                "case {case:?}: Ref {logical_id} must be the identifier the stack published"
            );
            let (code, held) = read_back(&router, resource, &id).await;
            assert_eq!(
                code, 200,
                "case {case:?}: CloudFront must hold {logical_id} under {id}, got {code} {held}"
            );
            for (attribute, reported_as) in resource.attributes {
                let published = &outputs[&format!("{logical_id}{attribute}")];
                let held_value = xml_text(&held, reported_as).unwrap_or_default();
                assert_eq!(
                    same_instant_form(&held_value),
                    same_instant_form(published),
                    "case {case:?}: {logical_id}.{attribute} must be the {reported_as} \
                     CloudFront reports, got {held}"
                );
            }
        }

        // The stage a connection function is in is CloudFront's to state, and a declaration
        // that asks for no publish leaves it at the DEVELOPMENT stage.
        if let Some(stage) = outputs.get("ConnFnStage") {
            assert_eq!(
                stage, STAGE_DEVELOPMENT,
                "case {case:?}: a connection function declared with AutoPublish false must be \
                 in the DEVELOPMENT stage, got {stage:?}"
            );
        }
    }
}
