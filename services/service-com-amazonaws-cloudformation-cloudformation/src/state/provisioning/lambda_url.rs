// SPDX-License-Identifier: CC0-1.0

//! `AWS::Lambda::Url`: the function URL a stack declares, created in AWS Lambda itself — so a
//! client that deployed the template really has an HTTP endpoint in front of the function, and
//! `lambda get-function-url-config` reads the configuration back.
//!
//! This is the per-type half of provisioning for one resource type, reached through the same
//! seam as every other ([`super::Owner`]) and living in its own module for the reason
//! [`super::lambda_function`] records.
//!
//! The type's properties are `CreateFunctionUrlConfig`'s own members — `AuthType`, `Cors` and
//! `InvokeMode` travelling in the body, and the function and the qualifier ADDRESSING the call
//! (`FunctionName` is an `@httpLabel` and `Qualifier` an `@httpQuery`), which the type spells
//! `TargetFunctionArn` and `Qualifier`.
//!
//! ## What the resource IS, and what it publishes
//!
//! A function URL belongs to one qualifier of one function, and that qualifier has AT MOST ONE:
//! a second create on the same pair is refused with `ResourceConflictException`, which is this
//! resource's failure rather than a success that silently kept the first URL. So the resource's
//! identity is the function the URL is held on, which is the `FunctionArn` the create answers —
//! the type's primary identifier — and its `Fn::GetAtt` return values are that ARN and the
//! `FunctionUrl` AWS Lambda published, neither of which any naming rule could compute: the host
//! inside the URL is that service's to assign.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{call_rest_json, lambda_declaration, percent_encoded, Created, Refusal};
use crate::state::StoredResource;

/// The resource type this module provisions.
pub(in crate::state) const LAMBDA_URL: &str = "AWS::Lambda::Url";

/// The SigV4 signing name of the service that owns it, which is what routes the in-process
/// call to AWS Lambda's own handlers.
const LAMBDA_SIGNING_NAME: &str = "lambda";

/// The error code Lambda answers for a function, or a URL configuration, it does not hold
/// (`ResourceNotFoundException`, httpError 404), which is what says a delete has nothing left
/// to remove and a read has no configuration to report.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The property naming the function the URL is held on, which addresses the call rather than
/// travelling in its body.
const TARGET_FUNCTION_ARN_PROPERTY: &str = "TargetFunctionArn";

/// The property naming the alias it is held against, which addresses the call the same way —
/// `CreateFunctionUrlConfig$Qualifier` is an `@httpQuery` member.
const QUALIFIER_PROPERTY: &str = "Qualifier";

/// The members the create and the read answer the resource's two return values under.
const FUNCTION_ARN_MEMBER: &str = "FunctionArn";
const FUNCTION_URL_MEMBER: &str = "FunctionUrl";

/// Every property `AWS::Lambda::Url` publishes. A declared property this list does not carry
/// is REFUSED rather than dropped, so a URL is never reported as created with less than its
/// declaration asked for.
///
/// Source: the type's own property set, which is `CreateFunctionUrlConfig`'s member list
/// (`smithy_query(query="operation",operation="CreateFunctionUrlConfig")`) with the function
/// spelled as the type spells it.
const URL_PROPERTIES: &[&str] = &[
    "AuthType",
    "Cors",
    "InvokeMode",
    "Qualifier",
    "TargetFunctionArn",
];

/// The properties that ARE the create's own body members under the same name, so the declared
/// value travels into the request as written.
const CREATE_MEMBERS: &[&str] = &["AuthType", "Cors", "InvokeMode"];

/// The properties of the type a function URL cannot take a NEW VALUE for while it goes on
/// existing: the two that ADDRESS it. Every call about a function URL takes the function and
/// the qualifier, so a declaration stating either differently is about a DIFFERENT URL —
/// which CloudFormation deploys by creating one
/// ([`crate::state::template::replacement_properties`]).
pub(in crate::state) const CREATE_ONLY_PROPERTIES: &[&str] =
    &[TARGET_FUNCTION_ARN_PROPERTY, QUALIFIER_PROPERTY];

/// Create the function URL an `AWS::Lambda::Url` declares, in AWS Lambda itself.
///
/// `Err` is Lambda's own refusal of the create: a function it does not hold, a qualifier no
/// function URL can be created on, an `AuthType` outside the set the member admits, and the
/// `ResourceConflictException` a second URL on the same function and qualifier earns — so a
/// stack declaring one is failed rather than reported as having published an endpoint that
/// belongs to another resource.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource)?;
    let addressed = Addressed::of(&resource.properties)?;
    let answered = call_rest_json(
        ctx,
        LAMBDA_SIGNING_NAME,
        region,
        "POST",
        &addressed.uri(),
        Some(&configuration(&resource.properties)),
    )
    .await?;
    published(&answered, &addressed)
}

/// Whether Lambda reports the URL this create made ready.
///
/// Nothing is asked, and nothing waits: the endpoint answers from the moment
/// `CreateFunctionUrlConfig` does, so there is no transition to hold the resource's creation
/// open on.
pub(super) fn readiness() -> super::Readiness {
    super::Readiness::Ready
}

/// Apply a CHANGED declaration to the URL the stack already has, through Lambda's own
/// `UpdateFunctionUrlConfig` — the call a client makes for the same change.
///
/// The function and the qualifier are the URL's identity and cannot change on one that exists
/// ([`CREATE_ONLY_PROPERTIES`]), so a declaration stating either differently is a different
/// resource and never reaches this arm; everything else about a URL is applied in place.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let asked = StoredResource {
        properties: declared.clone(),
        ..resource.clone()
    };
    refuse_unmapped_properties(&asked)?;
    let addressed = Addressed::of(declared)?;
    let answered = call_rest_json(
        ctx,
        LAMBDA_SIGNING_NAME,
        region,
        "PUT",
        &addressed.uri(),
        Some(&configuration(declared)),
    )
    .await?;
    published(&answered, &addressed)
}

/// Delete the function URL a stack created, addressed by the function and the qualifier its
/// declaration names.
///
/// A URL — or a function — Lambda no longer holds is already in the state the delete asks for,
/// judged on the CODE and never on a message. Which is what leaves the function WITHOUT a URL
/// once the resource is taken out of the template: the next `GetFunctionUrlConfig` on it is
/// refused as a configuration that is not there.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Ok(addressed) = Addressed::of(&resource.properties) else {
        // A declaration that named no function addressed nothing, so there is no URL for this
        // delete to take away.
        return Ok(());
    };
    match call_rest_json(
        ctx,
        LAMBDA_SIGNING_NAME,
        region,
        "DELETE",
        &addressed.uri(),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The URL's configuration as Lambda reports it, for drift detection: the members
/// `GetFunctionUrlConfig` answers under the same names the type publishes as properties,
/// beside the two that address the call and are the resource's own identity. A configuration
/// that service no longer holds was deleted.
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Ok(addressed) = Addressed::of(&resource.properties) else {
        return Ok(None);
    };
    match call_rest_json(
        ctx,
        LAMBDA_SIGNING_NAME,
        region,
        "GET",
        &addressed.uri(),
        None,
    )
    .await
    {
        Ok(answered) => {
            let mut reported = Map::new();
            for member in CREATE_MEMBERS {
                if let Some(value) = answered.get(*member).filter(|value| !value.is_null()) {
                    reported.insert((*member).to_string(), value.clone());
                }
            }
            Ok(Some(Value::Object(reported)))
        }
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// What the resource publishes once the call that wrote the configuration has answered: the
/// `FunctionArn` as its identity, and that ARN and the `FunctionUrl` as its two return values.
///
/// A call that answered without either leaves a reference to this resource with nothing to
/// resolve to, so it is refused rather than reported as a URL nothing can be reached at.
fn published(answered: &Value, addressed: &Addressed) -> Result<Created, Refusal> {
    let function_arn = reported_text(answered, FUNCTION_ARN_MEMBER)
        .ok_or_else(|| unanswered(FUNCTION_ARN_MEMBER, addressed))?;
    let url = reported_text(answered, FUNCTION_URL_MEMBER)
        .ok_or_else(|| unanswered(FUNCTION_URL_MEMBER, addressed))?;
    let mut attributes = BTreeMap::new();
    attributes.insert(FUNCTION_ARN_MEMBER.to_string(), function_arn.clone());
    attributes.insert(FUNCTION_URL_MEMBER.to_string(), url);
    Ok(Created {
        physical_resource_id: Some(function_arn),
        attributes,
    })
}

/// The body the create and the update carry: the members the type publishes that are those
/// calls' own body members, read as the TYPES AWS Lambda models them as
/// ([`lambda_declaration`]) — a template's scalar is text wherever its author quoted it, and
/// the CORS settings carry a flag and a cache age.
fn configuration(properties: &Value) -> Value {
    let mut request = Map::new();
    for member in CREATE_MEMBERS {
        if let Some(value) = properties.get(*member).filter(|value| !value.is_null()) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    lambda_declaration(&Value::Object(request))
}

/// WHICH function URL a declaration is about: the function it is held on and the qualifier it
/// is held against, which together address every call about it.
struct Addressed {
    /// `TargetFunctionArn`: "the name or ARN of the Lambda function".
    function: String,
    /// `Qualifier`: the alias name, or `None` for the function's unpublished version.
    qualifier: Option<String>,
}

impl Addressed {
    /// The function a declaration names, with the qualifier where it states one, or the
    /// refusal for one that names no function — a URL with no function is held on nothing, so
    /// nothing is created anywhere for it.
    fn of(properties: &Value) -> Result<Self, Refusal> {
        let text = |property: &str| {
            properties
                .get(property)
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(ToString::to_string)
        };
        Ok(Self {
            function: text(TARGET_FUNCTION_ARN_PROPERTY).ok_or_else(|| Refusal {
                code: "InvalidRequest".to_string(),
                message: format!("{LAMBDA_URL} requires the {TARGET_FUNCTION_ARN_PROPERTY} property"),
            })?,
            qualifier: text(QUALIFIER_PROPERTY),
        })
    }

    /// The URI the function-URL operations of ONE qualifier bind: the `@httpLabel` carrying
    /// the function and the `@httpQuery` carrying the qualifier, each percent-encoded as a
    /// single value is sent.
    fn uri(&self) -> String {
        let function = percent_encoded(&self.function);
        match &self.qualifier {
            Some(qualifier) => format!(
                "/2021-10-31/functions/{function}/url?Qualifier={}",
                percent_encoded(qualifier)
            ),
            None => format!("/2021-10-31/functions/{function}/url"),
        }
    }
}

/// One member of an answer read as TEXT.
fn reported_text(answered: &Value, member: &str) -> Option<String> {
    answered
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The refusal for a call that answered without one of the two values this resource publishes.
fn unanswered(member: &str, addressed: &Addressed) -> Refusal {
    Refusal {
        code: "InvalidRequest".to_string(),
        message: format!(
            "AWS Lambda reported no {member} for the function URL of {}, which is what a \
             reference to this resource resolves to",
            addressed.function
        ),
    }
}

/// The refusal for a declared property this module does not apply, naming which property it
/// was: refusing is what keeps a URL from being reported as created with less than its
/// declaration asked for.
fn refuse_unmapped_properties(resource: &StoredResource) -> Result<(), Refusal> {
    let Value::Object(properties) = &resource.properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if URL_PROPERTIES.contains(&property.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: "NotImplemented".to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {}",
                resource.resource_type
            ),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One declaration as a stored resource, for the rows below.
    fn resource(properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Url".to_string(),
            resource_type: LAMBDA_URL.to_string(),
            physical_resource_id: String::new(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// Every member the arm sends is a published property of the type, and the properties that
    /// are not body members are the two that address the call.
    #[test]
    fn every_sent_member_is_a_published_property() {
        for member in CREATE_MEMBERS {
            assert!(
                URL_PROPERTIES.contains(member),
                "case {member:?}: expected the sent member to be a published property of \
                 {LAMBDA_URL}, got none"
            );
        }
        for property in URL_PROPERTIES {
            let placed = CREATE_MEMBERS.contains(property)
                || CREATE_ONLY_PROPERTIES.contains(property);
            assert!(
                placed,
                "case {property:?}: expected the property to be a body member or one of the two \
                 that address the call, got neither"
            );
        }
    }

    /// RULE: every call about a function URL is addressed by the function it is held on and
    /// the qualifier it is held against, so a declaration naming no function is refused rather
    /// than sent to a call that cannot be addressed. The rows differ along what the
    /// declaration states and how.
    #[test]
    fn the_call_is_addressed_by_the_declared_function_and_qualifier() {
        // (case, properties, the URI the call binds, or `None` for a refusal).
        let rows: &[(&str, Value, Option<&str>)] = &[
            (
                "a function ARN and no qualifier",
                serde_json::json!({
                    "TargetFunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "AuthType": "NONE",
                }),
                Some(
                    "/2021-10-31/functions/arn%3Aaws%3Alambda%3Aus-east-1%3A000000000000%3A\
                     function%3Aorders/url",
                ),
            ),
            (
                "a bare function name and an alias",
                serde_json::json!({ "TargetFunctionArn": "orders", "Qualifier": "live" }),
                Some("/2021-10-31/functions/orders/url?Qualifier=live"),
            ),
            (
                "an alias whose name needs escaping as one value",
                serde_json::json!({ "TargetFunctionArn": "orders", "Qualifier": "blue/green" }),
                Some("/2021-10-31/functions/orders/url?Qualifier=blue%2Fgreen"),
            ),
            (
                "an empty qualifier, which states none",
                serde_json::json!({ "TargetFunctionArn": "orders", "Qualifier": "" }),
                Some("/2021-10-31/functions/orders/url"),
            ),
            (
                "no function at all",
                serde_json::json!({ "AuthType": "AWS_IAM" }),
                None,
            ),
            (
                "an empty function",
                serde_json::json!({ "TargetFunctionArn": "" }),
                None,
            ),
            ("no properties at all", Value::Null, None),
        ];
        for (case, properties, expected) in rows {
            let addressed = Addressed::of(properties);
            match expected {
                Some(uri) => {
                    let answered = addressed
                        .map(|addressed| addressed.uri())
                        .unwrap_or_default();
                    assert_eq!(
                        answered, *uri,
                        "case {case:?}: expected the call to bind {uri}, got {answered:?}"
                    );
                }
                None => assert!(
                    addressed.is_err(),
                    "case {case:?}: expected a refusal naming the required property, got an \
                     addressed function URL"
                ),
            }
        }
    }

    /// RULE: the resource's identity is the `FunctionArn` the call answered and its return
    /// values are that ARN and the `FunctionUrl` beside it, so a call answering without either
    /// is refused rather than reported as a URL nothing can be reached at.
    #[test]
    fn the_published_values_are_the_two_the_call_answered() {
        let addressed = Addressed::of(&serde_json::json!({ "TargetFunctionArn": "orders" }))
            .expect("the declaration names the function");
        // (case, the answer, the id and the URL it publishes, or `None` for a refusal).
        type Row = (&'static str, Value, Option<(&'static str, &'static str)>);
        let rows: &[Row] = &[
            (
                "both values answered",
                serde_json::json!({
                    "FunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "FunctionUrl": "https://abc123.lambda-url.us-east-1.on.aws/",
                }),
                Some((
                    "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "https://abc123.lambda-url.us-east-1.on.aws/",
                )),
            ),
            (
                "a qualified function, which is the URL's own identity",
                serde_json::json!({
                    "FunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:orders:live",
                    "FunctionUrl": "https://def456.lambda-url.us-east-1.on.aws/",
                }),
                Some((
                    "arn:aws:lambda:us-east-1:000000000000:function:orders:live",
                    "https://def456.lambda-url.us-east-1.on.aws/",
                )),
            ),
            (
                "no URL answered",
                serde_json::json!({
                    "FunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:orders",
                }),
                None,
            ),
            (
                "no ARN answered",
                serde_json::json!({ "FunctionUrl": "https://abc.lambda-url.us-east-1.on.aws/" }),
                None,
            ),
            (
                "an empty URL, which is no address",
                serde_json::json!({
                    "FunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "FunctionUrl": "",
                }),
                None,
            ),
        ];
        for (case, answered, expected) in rows {
            let created = published(answered, &addressed);
            match expected {
                Some((id, url)) => {
                    let created = created.expect("both values answered");
                    assert_eq!(
                        created.physical_resource_id.as_deref(),
                        Some(*id),
                        "case {case:?}: expected the id {id}, got {:?}",
                        created.physical_resource_id
                    );
                    assert_eq!(
                        created.attributes.get(FUNCTION_URL_MEMBER).map(String::as_str),
                        Some(*url),
                        "case {case:?}: expected the URL {url}, got {:?}",
                        created.attributes
                    );
                    assert_eq!(
                        created.attributes.get(FUNCTION_ARN_MEMBER).map(String::as_str),
                        Some(*id),
                        "case {case:?}: expected the ARN {id}, got {:?}",
                        created.attributes
                    );
                }
                None => assert!(
                    created.is_err(),
                    "case {case:?}: expected a refusal naming the member the call did not \
                     answer, got {created:?}"
                ),
            }
        }
    }

    /// A declared property this module does not apply is refused, naming it, rather than
    /// dropped — and every property the type publishes is accepted.
    #[test]
    fn a_property_this_arm_does_not_apply_is_refused() {
        let accepted = resource(serde_json::json!({
            "TargetFunctionArn": "orders",
            "Qualifier": "live",
            "AuthType": "AWS_IAM",
            "InvokeMode": "RESPONSE_STREAM",
            "Cors": { "AllowOrigins": ["*"], "MaxAge": 60 },
        }));
        assert!(
            refuse_unmapped_properties(&accepted).is_ok(),
            "case \"every published property\": expected the declaration to be applied, got a \
             refusal"
        );
        let refused = resource(serde_json::json!({
            "TargetFunctionArn": "orders",
            "SomethingElse": true,
        }));
        assert!(
            refuse_unmapped_properties(&refused).is_err(),
            "case \"a property the type does not publish\": expected a refusal naming it, got \
             none"
        );
    }
}
