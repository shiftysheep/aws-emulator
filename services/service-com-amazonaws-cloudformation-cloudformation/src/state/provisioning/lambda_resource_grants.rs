// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::Lambda::*` types whose resource is a POLICY DOCUMENT AWS Lambda holds about
//! another resource: `AWS::Lambda::LayerVersionPermission`, one statement of the policy of a
//! layer version, and `AWS::Lambda::ResourcePolicy`, the whole resource-based policy of the
//! resource its declaration names.
//!
//! This is the per-type half of provisioning for those types, reached through the same seam as
//! every other ([`super::Owner`]) and living in its own module for the reason
//! [`super::lambda_function`] records. Both are here because they are the same KIND of
//! resource — a document the owning service keeps against something else — so the question
//! each arm answers ("which resource, and what is written there") is one question, asked of
//! two calls.
//!
//! ## A statement of a layer version's policy
//!
//! Its properties are `AddLayerVersionPermission`'s own members — `Action`, `Principal` and
//! `OrganizationId` in the body — beside the `LayerVersionArn` that ADDRESSES the call, which
//! the layer and the version number inside it are read off. The `StatementId` is NOT a
//! property of the type: the statement is added under the identifier CloudFormation computed
//! for the resource, which is what `RemoveLayerVersionPermission` takes it away by, and the
//! resource's identity is the layer version and that statement id joined.
//!
//! Nothing about such a statement can be CHANGED in place: the type publishes no property that
//! is a member of any call but the add, so a changed declaration is a different statement and
//! the resource is replaced.
//!
//! ## The resource-based policy of a Lambda resource
//!
//! Its properties are `PutResourcePolicy`'s own: the `ResourceArn` that ADDRESSES the call and
//! the policy document itself, which that call takes as `Policy`. A policy a template states
//! as a JSON OBJECT is written as the TEXT the member takes, because that is the member's
//! modelled type (`smithy_query(query="operation",operation="PutResourcePolicy")`: `Policy`
//! targets `ResourcePolicy`, a string). The put writes the WHOLE policy of the resource it
//! addresses, so a changed declaration is applied by putting it again, and the resource's
//! identity is the ARN every call about it takes.

use serde_json::{Map, Value};

use super::{call_rest_json, percent_encoded, Created, Refusal};
use crate::state::StoredResource;

/// The resource types this module provisions.
pub(in crate::state) const LAMBDA_LAYER_VERSION_PERMISSION: &str =
    "AWS::Lambda::LayerVersionPermission";
pub(in crate::state) const LAMBDA_RESOURCE_POLICY: &str = "AWS::Lambda::ResourcePolicy";

/// The SigV4 signing name of the service that owns them, which is what routes the in-process
/// call to AWS Lambda's own handlers.
const LAMBDA_SIGNING_NAME: &str = "lambda";

/// The error code Lambda answers for a resource, or a policy, it does not hold
/// (`ResourceNotFoundException`, httpError 404), which is what says a delete has nothing left
/// to remove.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Which of the two types a declaration is, resolved once by [`kind_of`] so the arms below
/// branch on a value rather than on the type's spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::Lambda::LayerVersionPermission`.
    LayerVersionPermission,
    /// `AWS::Lambda::ResourcePolicy`.
    ResourcePolicy,
}

/// Which of the two types `resource_type` is, or `None` for any other type.
pub(in crate::state) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        LAMBDA_LAYER_VERSION_PERMISSION => Some(Kind::LayerVersionPermission),
        LAMBDA_RESOURCE_POLICY => Some(Kind::ResourcePolicy),
        _ => None,
    }
}

/// The property of a layer-version permission that ADDRESSES the call: the layer version the
/// statement is added to the policy of.
const LAYER_VERSION_ARN_PROPERTY: &str = "LayerVersionArn";

/// Every property `AWS::Lambda::LayerVersionPermission` publishes. A declared property this
/// list does not carry is REFUSED rather than dropped, so a grant is never reported as made
/// with less than its declaration asked for.
///
/// Source: the type's own property set, which is `AddLayerVersionPermission`'s member list
/// (`smithy_query(query="operation",operation="AddLayerVersionPermission")`) without the
/// statement id the resource's own identifier is.
const LAYER_PERMISSION_PROPERTIES: &[&str] =
    &["Action", "LayerVersionArn", "OrganizationId", "Principal"];

/// The properties that ARE `AddLayerVersionPermission`'s own body members under the same name.
const LAYER_PERMISSION_MEMBERS: &[&str] = &["Action", "OrganizationId", "Principal"];

/// The member that call takes the statement's own identifier under, which is this resource's
/// half of its identity.
const STATEMENT_ID_MEMBER: &str = "StatementId";

/// How the layer version and the statement id are joined into the identifier this resource
/// publishes, which is the type's own primary identifier.
const STATEMENT_SEPARATOR: char = '#';

/// The property of a resource policy that ADDRESSES the call: the Lambda resource the policy
/// is held against.
const RESOURCE_ARN_PROPERTY: &str = "ResourceArn";

/// The property carrying the policy itself, and the member `PutResourcePolicy` takes it under.
const POLICY_DOCUMENT_PROPERTY: &str = "PolicyDocument";
const POLICY_MEMBER: &str = "Policy";

/// Every property `AWS::Lambda::ResourcePolicy` publishes, read the same way: the resource the
/// policy is held against and the document held there.
const RESOURCE_POLICY_PROPERTIES: &[&str] = &[POLICY_DOCUMENT_PROPERTY, RESOURCE_ARN_PROPERTY];

/// The properties of each type a resource of it cannot take a NEW VALUE for while it goes on
/// existing — for each, the property that ADDRESSES the resource, plus every property of a
/// layer-version statement, which no call but the add carries (see the module header).
pub(in crate::state) fn create_only_properties(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::LayerVersionPermission => LAYER_PERMISSION_PROPERTIES,
        Kind::ResourcePolicy => &[RESOURCE_ARN_PROPERTY],
    }
}

/// Write the policy a declaration of either type states, in AWS Lambda itself — so a client
/// that deployed the stack reads it back with `lambda get-layer-version-policy` or
/// `lambda get-resource-policy`, and the principals it names really may make the calls it
/// admits.
///
/// `Err` is Lambda's own refusal: a layer version or a resource it does not hold, a principal
/// or an action outside the form the member admits, a statement id already taken, a policy
/// past the length the service allows.
pub(in crate::state) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(kind, resource)?;
    match kind {
        Kind::LayerVersionPermission => {
            let addressed = LayerVersion::of(resource)?;
            let statement = statement_id(resource)?;
            let mut request = Map::new();
            for member in LAYER_PERMISSION_MEMBERS {
                if let Some(value) = declared(&resource.properties, member) {
                    request.insert((*member).to_string(), value.clone());
                }
            }
            request.insert(STATEMENT_ID_MEMBER.to_string(), Value::String(statement.clone()));
            call_rest_json(
                ctx,
                LAMBDA_SIGNING_NAME,
                region,
                "POST",
                &addressed.policy_uri(),
                Some(&Value::Object(request)),
            )
            .await?;
            Ok(Created {
                physical_resource_id: Some(addressed.statement_identity(&statement)),
                ..Created::default()
            })
        }
        Kind::ResourcePolicy => {
            let arn = resource_arn(resource)?;
            put_resource_policy(ctx, region, &arn, &resource.properties).await?;
            Ok(Created {
                physical_resource_id: Some(arn),
                ..Created::default()
            })
        }
    }
}

/// Whether Lambda reports the document this create wrote in force.
///
/// Nothing is asked, and nothing waits: a policy is in force the moment the call that wrote it
/// answers, so there is no transition to hold the resource's creation open on.
pub(in crate::state) fn readiness() -> super::Readiness {
    super::Readiness::Ready
}

/// Apply a CHANGED declaration to the document the stack already wrote.
///
/// `PutResourcePolicy` writes the WHOLE policy of the resource it addresses, so a changed
/// declaration of that type is applied by putting it: the policy in force ends up being
/// exactly what the declaration states. A layer-version STATEMENT has no such call — every
/// property of the type is one only the add carries ([`create_only_properties`]) — so a
/// changed declaration of it never reaches this arm, and a request that somehow does is
/// reported as not applied rather than as a success that dropped the caller's change.
pub(in crate::state) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared_properties: &Value,
) -> Result<Option<Created>, Refusal> {
    match kind {
        Kind::LayerVersionPermission => Ok(None),
        Kind::ResourcePolicy => {
            let asked = StoredResource {
                properties: declared_properties.clone(),
                ..resource.clone()
            };
            refuse_unmapped_properties(kind, &asked)?;
            let arn = resource_arn(&asked)?;
            put_resource_policy(ctx, region, &arn, declared_properties).await?;
            Ok(Some(Created {
                physical_resource_id: Some(arn),
                ..Created::default()
            }))
        }
    }
}

/// Take the document a stack wrote away again, addressed by what its physical id names: the
/// layer version and the statement id for a grant, and the resource ARN for a policy.
///
/// A document — or a resource — Lambda no longer holds is already in the state the delete asks
/// for, judged on the CODE and never on a message.
pub(in crate::state) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = match kind {
        Kind::LayerVersionPermission => {
            let Some((addressed, statement)) = LayerVersion::of_identity(resource) else {
                // An id that is no layer version's with a statement id names nothing this
                // delete could remove — a create that never answered.
                return Ok(());
            };
            format!(
                "{}/{}",
                addressed.policy_uri(),
                percent_encoded(&statement)
            )
        }
        Kind::ResourcePolicy => {
            let Ok(arn) = resource_arn(resource) else {
                return Ok(());
            };
            resource_policy_uri(&arn)
        }
    };
    match call_rest_json(ctx, LAMBDA_SIGNING_NAME, region, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// `PutResourcePolicy` with the document the declaration states, on the resource `arn` names.
async fn put_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    let document = policy_document(properties)?;
    let request = Value::Object(
        [(POLICY_MEMBER.to_string(), Value::String(document))]
            .into_iter()
            .collect::<Map<String, Value>>(),
    );
    call_rest_json(
        ctx,
        LAMBDA_SIGNING_NAME,
        region,
        "PUT",
        &resource_policy_uri(arn),
        Some(&request),
    )
    .await?;
    Ok(())
}

/// The URI the resource-based policy of ONE Lambda resource binds: the `@httpLabel` carrying
/// the ARN, percent-encoded as a single value is sent.
fn resource_policy_uri(arn: &str) -> String {
    format!("/2026-07-09/resource-policy/{}", percent_encoded(arn))
}

/// The policy document as the member that carries it is TYPED: the text a declaration states
/// outright, and the JSON text of a document a template wrote as an object — `Policy` is
/// modelled as a string, so an object carried through as written is no request AWS Lambda
/// could deserialize.
fn policy_document(properties: &Value) -> Result<String, Refusal> {
    match declared(properties, POLICY_DOCUMENT_PROPERTY) {
        Some(Value::String(document)) if !document.is_empty() => Ok(document.clone()),
        Some(document @ (Value::Object(_) | Value::Array(_))) => Ok(document.to_string()),
        _ => Err(Refusal {
            code: "InvalidRequest".to_string(),
            message: format!(
                "{LAMBDA_RESOURCE_POLICY} requires the {POLICY_DOCUMENT_PROPERTY} property"
            ),
        }),
    }
}

/// The Lambda resource a policy is held against, as the declaration names it.
fn resource_arn(resource: &StoredResource) -> Result<String, Refusal> {
    match declared(&resource.properties, RESOURCE_ARN_PROPERTY).and_then(Value::as_str) {
        Some(arn) if !arn.is_empty() => Ok(arn.to_string()),
        _ => Err(Refusal {
            code: "InvalidRequest".to_string(),
            message: format!("{LAMBDA_RESOURCE_POLICY} requires the {RESOURCE_ARN_PROPERTY} property"),
        }),
    }
}

/// The statement id the grant is added under: the identifier CloudFormation computed for the
/// resource, which is what every later call about the statement takes.
fn statement_id(resource: &StoredResource) -> Result<String, Refusal> {
    match resource.physical_resource_id.as_str() {
        "" => Err(Refusal {
            code: "InvalidRequest".to_string(),
            message: format!(
                "{LAMBDA_LAYER_VERSION_PERMISSION} is added under the identifier CloudFormation \
                 computed for the resource, and this one has none"
            ),
        }),
        statement => Ok(statement.to_string()),
    }
}

/// WHICH layer version a grant is made on: the layer and the version number the declared ARN
/// carries, which together address the policy calls of one version.
struct LayerVersion {
    /// The ARN itself, exactly as it was read: half of the identifier this resource publishes.
    arn: String,
    /// The layer's bare name, as the ARN names it.
    name: String,
    /// The version number the ARN qualifies it with.
    version: i64,
}

impl LayerVersion {
    /// The version a declaration names, or the refusal for one that names none — a statement
    /// with no layer version is held on nothing, so nothing is added anywhere for it.
    ///
    /// Read the way AWS Lambda itself reads a layer version ARN, so the two can never disagree
    /// about which version one names.
    fn of(resource: &StoredResource) -> Result<Self, Refusal> {
        let declared_arn = declared(&resource.properties, LAYER_VERSION_ARN_PROPERTY)
            .and_then(Value::as_str)
            .unwrap_or_default();
        Self::of_arn(declared_arn).ok_or_else(|| Refusal {
            code: "InvalidRequest".to_string(),
            message: format!(
                "{LAMBDA_LAYER_VERSION_PERMISSION} requires the {LAYER_VERSION_ARN_PROPERTY} \
                 property to name a published layer version"
            ),
        })
    }

    /// The version one ARN names, or `None` for a value that is no published version's ARN —
    /// a layer AWS Lambda itself provides belongs to no account, so no policy of one is a
    /// stack's to write.
    fn of_arn(arn: &str) -> Option<Self> {
        match ::service_com_amazonaws_lambda_awsgirapiservice::state::parse_layer_version_arn(arn) {
            Some(
                ::service_com_amazonaws_lambda_awsgirapiservice::state::LayerVersionReference::Published {
                    name,
                    version,
                    ..
                },
            ) => Some(Self {
                arn: arn.to_string(),
                name,
                version,
            }),
            _ => None,
        }
    }

    /// The version and the statement id a resource's own identifier names, or `None` for an id
    /// that is neither.
    fn of_identity(resource: &StoredResource) -> Option<(Self, String)> {
        let (arn, statement) = resource
            .physical_resource_id
            .rsplit_once(STATEMENT_SEPARATOR)?;
        let addressed = Self::of_arn(arn)?;
        match statement.is_empty() {
            true => None,
            false => Some((addressed, statement.to_string())),
        }
    }

    /// The URI the policy of ONE layer version binds: the two `@httpLabel`s the calls declare,
    /// the layer percent-encoded as a non-greedy label is sent.
    fn policy_uri(&self) -> String {
        format!(
            "/2018-10-31/layers/{}/versions/{}/policy",
            percent_encoded(&self.name),
            self.version
        )
    }

    /// What this resource publishes as its identity: the layer version the statement belongs
    /// to and the statement's own id, which is the type's own primary identifier.
    fn statement_identity(&self, statement: &str) -> String {
        format!("{}{STATEMENT_SEPARATOR}{statement}", self.arn)
    }
}

/// One declared property, as the template evaluated it.
fn declared<'a>(properties: &'a Value, name: &str) -> Option<&'a Value> {
    properties.get(name).filter(|value| !value.is_null())
}

/// The refusal for a declared property this module does not apply, naming which property it
/// was: refusing is what keeps a document from being reported as written with less than its
/// declaration asked for.
fn refuse_unmapped_properties(kind: Kind, resource: &StoredResource) -> Result<(), Refusal> {
    let published = match kind {
        Kind::LayerVersionPermission => LAYER_PERMISSION_PROPERTIES,
        Kind::ResourcePolicy => RESOURCE_POLICY_PROPERTIES,
    };
    let Value::Object(properties) = &resource.properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if published.contains(&property.as_str()) {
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
    fn resource(resource_type: &str, physical: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Grant".to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: physical.to_string(),
            attributes: ::std::collections::BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// Every member a grant's add sends is a published property of the type, and the one
    /// property that is not a body member is the one that addresses the call.
    #[test]
    fn every_sent_member_is_a_published_property() {
        for member in LAYER_PERMISSION_MEMBERS {
            assert!(
                LAYER_PERMISSION_PROPERTIES.contains(member),
                "case {member:?}: expected the sent member to be a published property of \
                 {LAMBDA_LAYER_VERSION_PERMISSION}, got none"
            );
        }
        for property in LAYER_PERMISSION_PROPERTIES {
            let placed = LAYER_PERMISSION_MEMBERS.contains(property)
                || *property == LAYER_VERSION_ARN_PROPERTY;
            assert!(
                placed,
                "case {property:?}: expected the property to be a body member or the one that \
                 addresses the call, got neither"
            );
        }
    }

    /// RULE: each type is resolved to its own kind by the type a template declares, and no
    /// other type is one of them.
    #[test]
    fn each_type_resolves_to_its_own_kind() {
        let rows: &[(&str, &str, Option<Kind>)] = &[
            (
                "a layer version's permission",
                LAMBDA_LAYER_VERSION_PERMISSION,
                Some(Kind::LayerVersionPermission),
            ),
            (
                "a resource's own policy",
                LAMBDA_RESOURCE_POLICY,
                Some(Kind::ResourcePolicy),
            ),
            ("a function's permission", "AWS::Lambda::Permission", None),
            ("another service's policy", "AWS::Logs::ResourcePolicy", None),
        ];
        for (case, resource_type, expected) in rows {
            let answered = kind_of(resource_type);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a grant's calls are addressed by the layer and the version number its declared
    /// `LayerVersionArn` carries, and the identity it publishes is that ARN joined to the
    /// statement id CloudFormation computed — so a declaration naming no PUBLISHED version is
    /// refused rather than sent to a call that cannot be addressed.
    ///
    /// The rows differ along the form of the declared value: a published version, one whose
    /// layer name and number differ, a layer AWS Lambda itself provides, a value that is no
    /// ARN, and no value at all.
    #[test]
    fn a_grant_is_addressed_by_the_layer_version_its_arn_names() {
        // (case, the declared ARN, the URI the add binds, or `None` for a refusal).
        let rows: &[(&str, Value, Option<&str>)] = &[
            (
                "a published version",
                serde_json::json!("arn:aws:lambda:us-east-1:000000000000:layer:shared:1"),
                Some("/2018-10-31/layers/shared/versions/1/policy"),
            ),
            (
                "another layer at a later version",
                serde_json::json!("arn:aws:lambda:eu-west-2:000000000000:layer:deps_2-x:17"),
                Some("/2018-10-31/layers/deps_2-x/versions/17/policy"),
            ),
            (
                "a layer AWS Lambda itself provides",
                serde_json::json!("arn:aws:lambda:::awslayer:AWSLambdaInsights"),
                None,
            ),
            ("a value that is no ARN", serde_json::json!("shared:1"), None),
            ("no value at all", Value::Null, None),
        ];
        for (case, arn, expected) in rows {
            let declared = resource(
                LAMBDA_LAYER_VERSION_PERMISSION,
                "stack-Grant-ABC123",
                serde_json::json!({ "LayerVersionArn": arn, "Action": "lambda:GetLayerVersion" }),
            );
            let addressed = LayerVersion::of(&declared);
            match expected {
                Some(uri) => {
                    let addressed = addressed.expect("the declaration names a published version");
                    let answered = addressed.policy_uri();
                    assert_eq!(
                        answered, *uri,
                        "case {case:?}: expected the add to bind {uri}, got {answered}"
                    );
                    let identity = addressed.statement_identity("stack-Grant-ABC123");
                    let expected_identity = format!(
                        "{}#stack-Grant-ABC123",
                        arn.as_str().expect("the row states the ARN as text")
                    );
                    assert_eq!(
                        identity, expected_identity,
                        "case {case:?}: expected the identity {expected_identity}, got {identity}"
                    );
                    // ...and that identity is read back as the same pair, which is what the
                    // delete addresses the statement by.
                    let round_tripped =
                        resource(LAMBDA_LAYER_VERSION_PERMISSION, &identity, Value::Null);
                    let (read, statement) = LayerVersion::of_identity(&round_tripped)
                        .expect("the identity names the version and the statement");
                    assert_eq!(
                        (read.policy_uri(), statement.as_str()),
                        ((*uri).to_string(), "stack-Grant-ABC123"),
                        "case {case:?}: expected the identity to read back as the pair it was \
                         built from"
                    );
                }
                None => assert!(
                    addressed.is_err(),
                    "case {case:?}: expected a refusal naming the required property, got an \
                     addressed layer version"
                ),
            }
        }
    }

    /// RULE: the policy a declaration states travels to `PutResourcePolicy` as the TEXT that
    /// member takes, whatever form the template wrote it in, and a declaration stating none is
    /// refused.
    ///
    /// The rows differ along the form of the declared document: a JSON object, text, a list,
    /// and the two forms that state nothing.
    #[test]
    fn a_declared_policy_travels_as_the_text_the_member_takes() {
        let rows: &[(&str, Value, Option<&str>)] = &[
            (
                "a document written as JSON",
                serde_json::json!({ "PolicyDocument": { "Version": "2012-10-17" } }),
                Some(r#"{"Version":"2012-10-17"}"#),
            ),
            (
                "a document written as text",
                serde_json::json!({ "PolicyDocument": "{\"Version\":\"2012-10-17\"}" }),
                Some(r#"{"Version":"2012-10-17"}"#),
            ),
            (
                "a document written as a list",
                serde_json::json!({ "PolicyDocument": ["a"] }),
                Some(r#"["a"]"#),
            ),
            (
                "an empty document",
                serde_json::json!({ "PolicyDocument": "" }),
                None,
            ),
            (
                "no document at all",
                serde_json::json!({ "ResourceArn": "arn:aws:lambda:us-east-1:0:function:f" }),
                None,
            ),
        ];
        for (case, properties, expected) in rows {
            let answered = policy_document(properties);
            match expected {
                Some(document) => {
                    let answered = answered.expect("the declaration states a document");
                    assert_eq!(
                        answered, *document,
                        "case {case:?}: expected the member to carry {document}, got {answered}"
                    );
                }
                None => assert!(
                    answered.is_err(),
                    "case {case:?}: expected a refusal naming the required property, got \
                     {answered:?}"
                ),
            }
        }
    }

    /// A declared property this module does not apply is refused, naming it, rather than
    /// dropped — and every property each type publishes is accepted.
    #[test]
    fn a_property_this_arm_does_not_apply_is_refused() {
        // (case, kind, the type, the properties, whether the declaration is applied).
        let rows: &[(&str, Kind, &str, Value, bool)] = &[
            (
                "every published property of a grant",
                Kind::LayerVersionPermission,
                LAMBDA_LAYER_VERSION_PERMISSION,
                serde_json::json!({
                    "LayerVersionArn": "arn:aws:lambda:us-east-1:000000000000:layer:shared:1",
                    "Action": "lambda:GetLayerVersion",
                    "Principal": "000000000000",
                    "OrganizationId": "o-abcdefghij",
                }),
                true,
            ),
            (
                "a grant stating the statement id the resource's identifier is",
                Kind::LayerVersionPermission,
                LAMBDA_LAYER_VERSION_PERMISSION,
                serde_json::json!({ "StatementId": "mine" }),
                false,
            ),
            (
                "every published property of a policy",
                Kind::ResourcePolicy,
                LAMBDA_RESOURCE_POLICY,
                serde_json::json!({
                    "ResourceArn": "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "PolicyDocument": { "Version": "2012-10-17" },
                }),
                true,
            ),
            (
                "a policy stating a property the type does not publish",
                Kind::ResourcePolicy,
                LAMBDA_RESOURCE_POLICY,
                serde_json::json!({ "SomethingElse": true }),
                false,
            ),
        ];
        for (case, kind, resource_type, properties, applied) in rows {
            let declared = resource(resource_type, "stack-Grant-ABC123", properties.clone());
            let answered = refuse_unmapped_properties(*kind, &declared);
            assert_eq!(
                answered.is_ok(),
                *applied,
                "case {case:?}: expected the declaration to be {}, got {answered:?}",
                if *applied { "applied" } else { "refused" }
            );
        }
    }
}
