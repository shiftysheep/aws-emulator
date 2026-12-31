// SPDX-License-Identifier: CC0-1.0

//! Which resource types a web ACL may ask for each body-inspection limit for, end to end
//! over the wire.
//!
//! The rule asserted here: `AssociationConfig$RequestBody` maps an
//! `AssociatedResourceType` to the `DefaultSizeInspectionLimit` the resources of that type
//! forward, and "you can specify `KB_8` only for Application Load Balancer, with the
//! `APPLICATION_LOAD_BALANCER` resource type"
//! (`smithy_query(query="doc",shape="RequestBodyAssociatedResourceTypeConfig",member="DefaultSizeInspectionLimit")`)
//! — 8 KB being the default an Application Load Balancer forwards, where every other type
//! forwards 16 KB. So an entry keyed for any other type at that limit asks the edge to
//! inspect less of a body than the resource forwards, and the save is refused with
//! `WAFInvalidParameterException` (HTTP 400) naming the resource type as the `Field`, the
//! offending key as the `Parameter` and the unsupported-value reason, with nothing
//! stored.
//!
//! The rows span every value `AssociatedResourceType` declares
//! (`smithy_query(query="shape",shape="AssociatedResourceType")`) crossed with every value
//! `SizeInspectionLimit` declares
//! (`smithy_query(query="shape",shape="SizeInspectionLimit")`), each in the namespace that
//! covers its resource type, over both operations that save a web ACL — so the rule is
//! about the PAIR and not about the one resource type the recorded request named.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::{
    ASSOCIATED_RESOURCE_TYPE_VALUES, SIZE_INSPECTION_LIMIT_VALUES,
};

use crate::web_acl_lifecycle::{visibility, Waf};

/// The error code every refusal below carries.
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// The `ParameterExceptionField` value naming the resource type an entry is keyed by
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists
/// `ASSOCIATED_RESOURCE_TYPE` among its values). Written out here rather than imported.
const FIELD_ASSOCIATED_RESOURCE_TYPE: &str = "ASSOCIATED_RESOURCE_TYPE";

/// The `ErrorReason` WAF carries for a value a parameter does not take.
const VALUE_NOT_SUPPORTED: &str = "The parameter value isn't supported.";

/// The one resource type `KB_8` may be keyed for.
const APPLICATION_LOAD_BALANCER: &str = "APPLICATION_LOAD_BALANCER";

/// The limit only that type may be keyed for.
const KB_8: &str = "KB_8";

/// The `AssociatedResourceType` of the one GLOBAL resource type, which the global
/// namespace covers and the regional one does not.
const CLOUDFRONT: &str = "CLOUDFRONT";

/// The namespace that covers `resource_type`: `Scope` `CLOUDFRONT` is "for a global
/// resource type, such as a Amazon CloudFront distribution" and `REGIONAL` for every
/// other.
fn scope_of(resource_type: &str) -> &'static str {
    if resource_type == CLOUDFRONT {
        "CLOUDFRONT"
    } else {
        "REGIONAL"
    }
}

/// The error body's message member, whichever casing the shape models.
fn error_message(body: &Value) -> &str {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// An `AssociationConfig` asking for `limit` at `resource_type`.
fn association_config(resource_type: &str, limit: &str) -> Value {
    json!({
        "RequestBody": { resource_type: { "DefaultSizeInspectionLimit": limit } }
    })
}

/// Every pair of resource type and inspection limit is accepted, except `KB_8` outside
/// Application Load Balancer — by both operations that save a web ACL.
#[tokio::test]
async fn kb_8_is_accepted_only_for_an_application_load_balancer() {
    for (index, resource_type) in ASSOCIATED_RESOURCE_TYPE_VALUES.iter().enumerate() {
        let scope = scope_of(resource_type);
        for (offset, limit) in SIZE_INSPECTION_LIMIT_VALUES.iter().enumerate() {
            let waf = Waf::new();
            let host = format!("limit-host-{index}-{offset}");
            let created = waf
                .ok(
                    "CreateWebACL",
                    json!({
                        "Name": &host,
                        "Scope": scope,
                        "DefaultAction": { "Allow": {} },
                        "VisibilityConfig": visibility(&host),
                        "Rules": [],
                    }),
                )
                .await;
            let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();
            let lock = created["Summary"]["LockToken"]
                .as_str()
                .expect("Summary.LockToken")
                .to_string();
            let config = association_config(resource_type, limit);
            let accepted = *limit != KB_8 || *resource_type == APPLICATION_LOAD_BALANCER;
            let acl_name = format!("limit-acl-{index}-{offset}");

            for (operation, request) in [
                (
                    "CreateWebACL",
                    json!({
                        "Name": &acl_name,
                        "Scope": scope,
                        "DefaultAction": { "Allow": {} },
                        "VisibilityConfig": visibility(&acl_name),
                        "Rules": [],
                        "AssociationConfig": config.clone(),
                    }),
                ),
                (
                    "UpdateWebACL",
                    json!({
                        "Name": &host,
                        "Scope": scope,
                        "Id": &id,
                        "LockToken": &lock,
                        "DefaultAction": { "Allow": {} },
                        "VisibilityConfig": visibility(&host),
                        "Rules": [],
                        "AssociationConfig": config.clone(),
                    }),
                ),
            ] {
                let case = format!("{operation}: {limit} for {resource_type} in {scope}");
                let (status, body) = waf.call(operation, request).await;
                if accepted {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: the pair must be stored, got status {status} and \
                         body {body}"
                    );
                    continue;
                }
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the unsupported-value refusal, got status \
                     {status} and body {body}"
                );
                assert_eq!(
                    (
                        body["__type"].as_str().unwrap_or_default().rsplit('#').next(),
                        body["Field"].as_str(),
                        body["Parameter"].as_str(),
                        body["Reason"].as_str(),
                    ),
                    (
                        Some(INVALID_PARAMETER),
                        Some(FIELD_ASSOCIATED_RESOURCE_TYPE),
                        Some(*resource_type),
                        Some(VALUE_NOT_SUPPORTED),
                    ),
                    "case {case:?}: the refusal must name the resource type at fault, got \
                     {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!(
                        "Error reason: {VALUE_NOT_SUPPORTED}, field: \
                         {FIELD_ASSOCIATED_RESOURCE_TYPE}, parameter: {resource_type}"
                    ),
                    "case {case:?}: the message must read the way WAF composes it, got {body}"
                );

                // Nothing was stored: no web ACL is listed under the name the refused
                // create asked for, and the host keeps its own configuration and token.
                let listed = waf.ok("ListWebACLs", json!({ "Scope": scope })).await;
                assert!(
                    !listed.to_string().contains(acl_name.as_str()),
                    "case {case:?}: a refused create must leave no web ACL behind, got \
                     {listed}"
                );
                let got = waf
                    .ok(
                        "GetWebACL",
                        json!({ "Name": &host, "Scope": scope, "Id": &id }),
                    )
                    .await;
                assert!(
                    got["WebACL"]["AssociationConfig"].is_null(),
                    "case {case:?}: a refused update must store no association config, got \
                     {got}"
                );
                assert_eq!(
                    got["LockToken"].as_str(),
                    Some(lock.as_str()),
                    "case {case:?}: a refused update must not rotate the token, got {got}"
                );
            }
        }
    }
}

/// An accepted entry reads back through `GetWebACL` exactly as submitted, so the stored
/// configuration is the one the request asked for and not a value this emulator chose.
#[tokio::test]
async fn an_accepted_limit_reads_back_as_submitted() {
    let waf = Waf::new();
    let config = json!({
        "RequestBody": {
            APPLICATION_LOAD_BALANCER: { "DefaultSizeInspectionLimit": KB_8 },
            "API_GATEWAY": { "DefaultSizeInspectionLimit": "KB_32" },
        }
    });
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": "limit-round-trip",
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("limit-round-trip"),
                "Rules": [],
                "AssociationConfig": config.clone(),
            }),
        )
        .await;
    let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();
    let got = waf
        .ok(
            "GetWebACL",
            json!({ "Name": "limit-round-trip", "Scope": "REGIONAL", "Id": &id }),
        )
        .await;
    assert_eq!(
        got["WebACL"]["AssociationConfig"], config,
        "the accepted configuration must read back as submitted, got {got}"
    );
}
