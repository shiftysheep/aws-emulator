// SPDX-License-Identifier: CC0-1.0

//! `AWS::Lambda::LayerVersionPermission`, as the grant lives in AWS Lambda itself.
//!
//! A resource of this type IS one statement of a layer version's resource-based policy:
//! `lambda:AddLayerVersionPermission` adds it, `lambda:GetLayerVersionPolicy` reports the
//! policy it lives in and `lambda:RemoveLayerVersionPermission` takes it back out. The grant
//! has no existence apart from that layer version, and no store of this service can hold it:
//! a grant made through this API has to be in the policy AWS Lambda serves, and a statement
//! that service no longer holds is one no read here reports. So every answer of this module
//! is a call on THAT service's own API, dispatched in process
//! ([`super::functions::in_process_lambda`]).
//!
//! ## The resource model and its primary identifier
//!
//! Catalog source: the `AWS::Lambda::LayerVersionPermission` resource provider schema's
//! `properties` — `Action`, `LayerVersionArn`, `OrganizationId` and `Principal`, which that
//! schema states under the names the owning service's own call takes them, plus the `Id` it
//! declares read-only and points `primaryIdentifier` at
//! ([`::service_common::cfn_provisioning::declared_identifiers`] holds that pointer).
//!
//! That `Id` is the grant's whole identity, and the grant is identified by WHAT IT IS ON and
//! WHICH statement of it: the layer version's ARN and the statement id, joined by
//! [`STATEMENT_DELIMITER`]. Nothing else can name one — the layer version ARN alone names
//! every grant on that version at once, and the statement id alone names a statement of no
//! particular policy — so the identifier reported for a create is derived from the
//! `LayerVersionArn` the desired state carried and the statement id the handler minted for
//! it, and a `GetResource`/`DeleteResource` takes that same value back.
//!
//! The statement id is the handler's to mint: the type's schema declares no property for it,
//! and the owning service requires one ("an identifier that distinguishes the policy from
//! others on the same layer version"), so the create draws one exactly as this service draws
//! every identity of its own ([`crate::state::mint_token`]).
//!
//! ## What a read reports
//!
//! The statement is the only state there is, so the model is read back OUT of it: the layer
//! version the statement is on is its `Resource`, the action and the principal are its own
//! members, and an organization is the `aws:PrincipalOrgID` its condition states. A principal
//! an account id was granted to is reported as that account id, which is the domain the
//! type's `Principal` publishes, rather than as the root-user ARN the policy language renders
//! an account principal as.
//!
//! ## What a refusal carries
//!
//! A call AWS Lambda refused is reported as that service's own verdict ([`refusal_of`]): the
//! error code it named decides the `HandlerErrorCode` the resource operation request fails
//! with, and the message it worded is the diagnostic. Nothing here re-words it.

use ::serde_json::{Map, Value};

use super::functions::in_process_lambda;
use super::{answered_error, text, Progress, Refusal};

/// The `TypeName` this module stands behind.
pub const TYPE_NAME: &str = "AWS::Lambda::LayerVersionPermission";

/// The property that carries the type's primary identifier, which its schema's
/// `primaryIdentifier` points at (`/properties/Id`): the grant's own id, which this handler
/// derives rather than takes.
pub const IDENTIFIER_PROPERTY: &str = "Id";

/// The remaining properties of the type's schema, each a member of the AWS Lambda call that
/// adds the grant.
const ACTION: &str = "Action";
const LAYER_VERSION_ARN: &str = "LayerVersionArn";
const ORGANIZATION_ID: &str = "OrganizationId";
const PRINCIPAL: &str = "Principal";

/// The character the grant's `Id` joins the layer version ARN and the statement id with.
///
/// Neither half can carry it — a layer version ARN is `:`-delimited and a statement id is
/// letters, digits, `-` and `_` — so the two are always recoverable from the identifier
/// ([`grant_of`]).
const STATEMENT_DELIMITER: char = '#';

/// The members of one statement of a resource-based policy, as the IAM policy language names
/// them, and the two forms a `Principal` is written in.
const STATEMENT_MEMBER: &str = "Statement";
const SID_MEMBER: &str = "Sid";
const ACTION_MEMBER: &str = "Action";
const PRINCIPAL_MEMBER: &str = "Principal";
const RESOURCE_MEMBER: &str = "Resource";
const CONDITION_MEMBER: &str = "Condition";
const AWS_PRINCIPAL_MEMBER: &str = "AWS";
const SERVICE_PRINCIPAL_MEMBER: &str = "Service";

/// The condition a grant narrowed to one organization states: the equality operator and the
/// key that carries the organization, as the policy language spells them.
const STRING_EQUALS_OPERATOR: &str = "StringEquals";
const PRINCIPAL_ORGANIZATION_KEY: &str = "aws:PrincipalOrgID";

/// The grant `identifier` names: the ARN of the layer version the statement is on, and the
/// statement's own id.
///
/// `None` for a value that names no grant at all — one carrying neither half, which addresses
/// no statement of any policy.
fn grant_of(identifier: &str) -> Option<(&str, &str)> {
    let (version_arn, statement_id) = identifier.split_once(STATEMENT_DELIMITER)?;
    (!version_arn.is_empty() && !statement_id.is_empty()).then_some((version_arn, statement_id))
}

/// The layer and the version number a layer version's ARN names: the layer as the ARN of the
/// layer itself, which is a form the owning service's `LayerName` takes ("the name or Amazon
/// Resource Name (ARN) of the layer"), and the version as the number beside it.
///
/// Reported as the layer's ARN rather than as the bare name so the partition, the Region and
/// the account the grant names travel into the call: a reference to another Region's layer is
/// then that service's to refuse rather than something resolved against a same-named layer
/// here.
///
/// `None` for a value that is not a layer version's ARN
/// (`arn:<partition>:lambda:<region>:<account>:layer:<name>:<version>`).
fn layer_version_of(version_arn: &str) -> Option<(String, i64)> {
    let segments: Vec<&str> = version_arn.split(':').collect();
    let ["arn", partition, "lambda", region, account, "layer", name, version] = segments[..] else {
        return None;
    };
    let number: i64 = version.parse().ok()?;
    Some((
        format!("arn:{partition}:lambda:{region}:{account}:layer:{name}"),
        number,
    ))
}

/// How this module words a reference that names no grant: what the value has to be, and the
/// value itself, because that is what the caller has to change.
fn not_a_grant(identifier: &str) -> String {
    format!(
        "{identifier} does not identify a resource of type {TYPE_NAME}: an identifier is the \
         layer version's ARN and the statement id, joined by '{STATEMENT_DELIMITER}'"
    )
}

/// How this module words a `LayerVersionArn` that is not one.
fn not_a_layer_version(version_arn: &str) -> String {
    format!("{version_arn} is not the ARN of a layer version")
}

/// The grant `identifier` names in `region`, as AWS Lambda's own read of the layer version's
/// policy reports it, or `None` when that policy holds no such statement.
pub async fn read(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> Option<Value> {
    let (version_arn, statement_id) = grant_of(identifier)?;
    let (layer_name, version_number) = layer_version_of(version_arn)?;
    let policy = in_process_lambda(ctx, region)
        .get_layer_version_policy()
        .layer_name(layer_name)
        .version_number(version_number)
        .send()
        .await
        .ok()?
        .policy?;
    let statement = statement_of(&policy, statement_id)?;
    Some(model(identifier, &statement))
}

/// The statement `statement_id` names in the policy document `policy`, or `None` when the
/// document holds no statement under that id.
///
/// The policy language writes the statements as a list, and admits a single statement written
/// on its own, so both are read here.
fn statement_of(policy: &str, statement_id: &str) -> Option<Value> {
    let document: Value = ::serde_json::from_str(policy).ok()?;
    let held = document.get(STATEMENT_MEMBER)?;
    let statements: Vec<&Value> = match held {
        Value::Array(statements) => statements.iter().collect(),
        single => vec![single],
    };
    statements
        .into_iter()
        .find(|statement| {
            statement.get(SID_MEMBER).and_then(Value::as_str) == Some(statement_id)
        })
        .cloned()
}

/// One grant as the resource model this service reports: the identifier it answers to, and the
/// properties the statement itself states — a property the statement carries nothing for is
/// absent rather than reported empty.
fn model(identifier: &str, statement: &Value) -> Value {
    let mut model = Map::new();
    model.insert(
        IDENTIFIER_PROPERTY.to_string(),
        Value::from(identifier.to_string()),
    );
    for (property, member) in [(LAYER_VERSION_ARN, RESOURCE_MEMBER), (ACTION, ACTION_MEMBER)] {
        if let Some(value) = statement.get(member).and_then(Value::as_str) {
            model.insert(property.to_string(), Value::from(value.to_string()));
        }
    }
    if let Some(principal) = statement.get(PRINCIPAL_MEMBER).and_then(granted_principal) {
        model.insert(PRINCIPAL.to_string(), Value::from(principal));
    }
    if let Some(organization) = statement
        .get(CONDITION_MEMBER)
        .and_then(|condition| condition.get(STRING_EQUALS_OPERATOR))
        .and_then(|equals| equals.get(PRINCIPAL_ORGANIZATION_KEY))
        .and_then(Value::as_str)
    {
        model.insert(
            ORGANIZATION_ID.to_string(),
            Value::from(organization.to_string()),
        );
    }
    Value::Object(model)
}

/// The principal a statement grants to, as the type's own `Principal` property states one.
///
/// The policy language writes a wildcard principal as the string itself and every other one as
/// an object keyed by the kind of principal it is, so both are read; an account principal is
/// rendered there as that account's root-user ARN, which is reported back as the account id
/// the property publishes ([`granted_account`]).
fn granted_principal(principal: &Value) -> Option<String> {
    match principal {
        Value::String(every) => Some(every.clone()),
        Value::Object(members) => members
            .get(AWS_PRINCIPAL_MEMBER)
            .or_else(|| members.get(SERVICE_PRINCIPAL_MEMBER))
            .and_then(Value::as_str)
            .map(granted_account),
        _ => None,
    }
}

/// The account id `principal` names, for the root-user ARN the policy language renders an
/// account principal as (`arn:<partition>:iam::<account>:root`); every other principal is
/// reported exactly as the statement states it.
fn granted_account(principal: &str) -> String {
    let segments: Vec<&str> = principal.split(':').collect();
    match segments[..] {
        ["arn", _, "iam", "", account, "root"] => account.to_string(),
        _ => principal.to_string(),
    }
}

/// Add the grant the resource model `properties` describes to the layer version's policy, in
/// `region`, and answer the `Id` it answers to — the primary identifier the resource then has.
pub async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &Value,
) -> Result<String, Refusal> {
    let desired = DesiredGrant::read(properties)?;
    let (layer_name, version_number) = layer_version_of(&desired.layer_version_arn)
        .ok_or_else(|| Refusal::invalid(not_a_layer_version(&desired.layer_version_arn)))?;
    // The statement the grant IS has to be distinguishable from every other one on the same
    // layer version, and the type's schema declares no property a caller states it in, so the
    // handler draws it.
    let statement_id = crate::state::mint_token();
    in_process_lambda(ctx, region)
        .add_layer_version_permission()
        .layer_name(layer_name)
        .version_number(version_number)
        .statement_id(&statement_id)
        .action(&desired.action)
        .principal(&desired.principal)
        .set_organization_id(desired.organization_id.clone())
        .send()
        .await
        .map_err(|error| refusal_of(error, Conflict::Duplicate))?;
    Ok(format!(
        "{}{STATEMENT_DELIMITER}{statement_id}",
        desired.layer_version_arn
    ))
}

/// Remove the grant `identifier` names from the layer version's policy, in `region`, leaving
/// the layer version and every other statement of that policy as they are.
pub async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> Result<(), Refusal> {
    let (version_arn, statement_id) =
        grant_of(identifier).ok_or_else(|| Refusal::invalid(not_a_grant(identifier)))?;
    let (layer_name, version_number) = layer_version_of(version_arn)
        .ok_or_else(|| Refusal::invalid(not_a_layer_version(version_arn)))?;
    in_process_lambda(ctx, region)
        .remove_layer_version_permission()
        .layer_name(layer_name)
        .version_number(version_number)
        .statement_id(statement_id)
        .send()
        .await
        .map_err(|error| refusal_of(error, Conflict::Rejected))
        .map(|_| ())
}

/// Where AWS Lambda's own lifecycle for the grant `identifier` names has got to, for a request
/// that is following it.
///
/// A statement is added to and taken out of a policy by the one call that does it, so there is
/// no span of that service's own to follow: what settles the request is that service's own read
/// of the policy reporting the statement — or, for a delete, no longer reporting it.
pub async fn progress(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
    operation: &str,
) -> Progress {
    let held = read(ctx, region, identifier).await;
    if operation == crate::state::OPERATION_DELETE {
        return match held {
            Some(_) => Progress::Running,
            None => Progress::Settled(None),
        };
    }
    match held {
        Some(model) => Progress::Settled(Some(model)),
        None => Progress::Failed(Refusal::NotFound),
    }
}

/// The resource model of one grant, as the create reads it: the properties the AWS Lambda call
/// that adds the statement carries.
#[derive(Debug, Default)]
struct DesiredGrant {
    /// The API action the grant allows, which the owning service takes as its `Action`.
    action: String,
    /// The layer version the grant is on.
    layer_version_arn: String,
    /// The principal the grant is made to.
    principal: String,
    /// The organization the grant is narrowed to, where the model names one.
    organization_id: Option<String>,
}

impl DesiredGrant {
    /// Read `properties` as the model of a grant — or state why AWS Lambda would not take it.
    ///
    /// The type's schema declares five properties and the `Id` among them is read-only: it is
    /// the identity this handler derives from the rest, so a model stating one describes a
    /// grant this service cannot make rather than one of its own choosing.
    fn read(properties: &Value) -> Result<Self, Refusal> {
        let Some(model) = properties.as_object() else {
            return Err(Refusal::invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut action = None;
        let mut layer_version_arn = None;
        let mut principal = None;
        let mut desired = Self::default();
        for (property, value) in model {
            match property.as_str() {
                ACTION => action = Some(text(property, value)?),
                LAYER_VERSION_ARN => layer_version_arn = Some(text(property, value)?),
                PRINCIPAL => principal = Some(text(property, value)?),
                ORGANIZATION_ID => desired.organization_id = Some(text(property, value)?),
                IDENTIFIER_PROPERTY => {
                    return Err(Refusal::invalid(format!(
                        "{IDENTIFIER_PROPERTY} is a read-only property of {TYPE_NAME}"
                    )))
                }
                other => {
                    return Err(Refusal::invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )))
                }
            }
        }
        let (Some(action), Some(layer_version_arn), Some(principal)) =
            (action, layer_version_arn, principal)
        else {
            return Err(Refusal::invalid(format!(
                "{ACTION}, {LAYER_VERSION_ARN} and {PRINCIPAL} are required to create a \
                 resource of type {TYPE_NAME}"
            )));
        };
        desired.action = action;
        desired.layer_version_arn = layer_version_arn;
        desired.principal = principal;
        Ok(desired)
    }
}

/// What a `ResourceConflictException` means for the call that was refused.
///
/// That service answers it for a statement id the policy already carries, which for the call
/// that ADDS one is the grant already being there — and for any other call is simply a call it
/// would not take in the policy's current state.
#[derive(Debug, Clone, Copy)]
enum Conflict {
    /// The grant the call would add is already on the layer version.
    Duplicate,
    /// That service would not take the call as the policy stands.
    Rejected,
}

/// A call AWS Lambda refused, as the refusal this service reports: the error code that service
/// NAMED decides which handler verdict the resource operation request fails with, and the
/// message it worded is the diagnostic, passed on rather than re-worded.
fn refusal_of<E>(
    error: ::aws_smithy_runtime_api::client::result::SdkError<
        E,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
    conflict: Conflict,
) -> Refusal
where
    ::aws_smithy_runtime_api::client::result::SdkError<
        E,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >: ::aws_smithy_types::error::metadata::ProvideErrorMetadata + ::std::fmt::Display,
{
    let (code, detail) = answered_error(error);
    match code.as_str() {
        // The modelled 404 of both policy calls: that service holds no such layer version, or
        // the policy holds no such statement. Reported with that service's own sentence, which
        // says WHICH of the two it is.
        "ResourceNotFoundException" => Refusal::missing(detail),
        // "The resource already exists, or another operation is in progress" — which of the two
        // it is follows from the call that was refused.
        "ResourceConflictException" => match conflict {
            Conflict::Duplicate => Refusal::already_exists(detail),
            Conflict::Rejected => Refusal::rejected(detail),
        },
        // The account's policy quota and the request rate: that service has no room for the
        // work.
        "PolicyLengthExceededException" | "TooManyRequestsException" => {
            Refusal::at_capacity(detail)
        }
        // "One of the parameters in the request is not valid", and a revision precondition the
        // policy is not at: a fault in what the request carried.
        "InvalidParameterValueException" | "PreconditionFailedException" => {
            Refusal::invalid(detail)
        }
        _ => Refusal::rejected(detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a grant's primary identifier names the layer version it is on and the statement it
    /// is, so the two halves come back out of it — and a value naming neither identifies no
    /// grant.
    ///
    /// The rows differ along what the rule generalises over: the partition, the Region, the
    /// account, the layer name and the version number the ARN carries, and the ways a value can
    /// fail to be one.
    #[test]
    fn a_grants_identifier_names_its_layer_version_and_its_statement() {
        let grants = [
            (
                "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1#one",
                "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
                "one",
                "arn:aws:lambda:us-east-1:000000000000:layer:a-layer",
                1_i64,
            ),
            (
                "arn:aws-us-gov:lambda:us-gov-west-1:123456789012:layer:other_layer-2:47#a-b_C9",
                "arn:aws-us-gov:lambda:us-gov-west-1:123456789012:layer:other_layer-2:47",
                "a-b_C9",
                "arn:aws-us-gov:lambda:us-gov-west-1:123456789012:layer:other_layer-2",
                47_i64,
            ),
        ];
        for (identifier, version_arn, statement_id, layer_name, version_number) in grants {
            assert_eq!(
                grant_of(identifier),
                Some((version_arn, statement_id)),
                "case {identifier:?}: expected the identifier to name the layer version and \
                 the statement, got {:?}",
                grant_of(identifier)
            );
            assert_eq!(
                layer_version_of(version_arn),
                Some((layer_name.to_string(), version_number)),
                "case {version_arn:?}: expected the layer's own ARN and the version number, \
                 got {:?}",
                layer_version_of(version_arn)
            );
        }
        for identifier in [
            // No statement id, no layer version, neither, and an empty value.
            "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
            "#a-statement",
            "a-statement",
            "",
        ] {
            assert_eq!(
                grant_of(identifier),
                None,
                "case {identifier:?}: expected a value that identifies no grant, got {:?}",
                grant_of(identifier)
            );
        }
        for version_arn in [
            // A layer rather than a layer version, a version that is no number, another
            // service's ARN, and another resource type of the same service.
            "arn:aws:lambda:us-east-1:000000000000:layer:a-layer",
            "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:latest",
            "arn:aws:s3:::a-bucket:1",
            "arn:aws:lambda:us-east-1:000000000000:function:a-function:1",
        ] {
            assert_eq!(
                layer_version_of(version_arn),
                None,
                "case {version_arn:?}: expected a value that is no layer version ARN, got {:?}",
                layer_version_of(version_arn)
            );
        }
    }

    /// RULE: the model reported for a grant is read out of the statement the policy holds —
    /// the layer version it is on, the action, the principal and the organization it is
    /// narrowed to — with the principal in the domain the type's `Principal` publishes.
    ///
    /// The rows differ along the forms a statement's principal takes: an account, the wildcard
    /// every account in an organization is granted through, a service, and a principal ARN
    /// that is not an account's root user.
    #[test]
    fn a_reported_model_is_the_statement_the_policy_holds() {
        let version_arn = "arn:aws:lambda:eu-west-2:000000000000:layer:a-layer:3";
        let identifier = format!("{version_arn}{STATEMENT_DELIMITER}a-statement");
        let rows = [
            (
                "an account id, rendered as that account's root user",
                ::serde_json::json!({ "AWS": "arn:aws:iam::123456789012:root" }),
                None,
                "123456789012",
            ),
            (
                "every account in an organization",
                ::serde_json::json!("*"),
                Some("o-abcdefghij"),
                "*",
            ),
            (
                "a service principal",
                ::serde_json::json!({ "Service": "logs.amazonaws.com" }),
                None,
                "logs.amazonaws.com",
            ),
            (
                "a principal ARN that is not a root user",
                ::serde_json::json!({ "AWS": "arn:aws:iam::123456789012:role/a-role" }),
                None,
                "arn:aws:iam::123456789012:role/a-role",
            ),
        ];
        for (case, principal, organization, expected) in rows {
            let mut statement = ::serde_json::json!({
                SID_MEMBER: "a-statement",
                "Effect": "Allow",
                PRINCIPAL_MEMBER: principal,
                ACTION_MEMBER: "lambda:GetLayerVersion",
                RESOURCE_MEMBER: version_arn,
            });
            if let Some(organization) = organization {
                statement[CONDITION_MEMBER] = ::serde_json::json!({
                    STRING_EQUALS_OPERATOR: { PRINCIPAL_ORGANIZATION_KEY: organization },
                });
            }
            let reported = model(&identifier, &statement);
            for (property, value) in [
                (IDENTIFIER_PROPERTY, identifier.as_str()),
                (LAYER_VERSION_ARN, version_arn),
                (ACTION, "lambda:GetLayerVersion"),
                (PRINCIPAL, expected),
            ] {
                assert_eq!(
                    reported.get(property).and_then(Value::as_str),
                    Some(value),
                    "case {case:?}: expected {property} reported as {value:?}, got {:?}",
                    reported.get(property)
                );
            }
            assert_eq!(
                reported.get(ORGANIZATION_ID).and_then(Value::as_str),
                organization,
                "case {case:?}: expected {ORGANIZATION_ID} reported as {organization:?}, got \
                 {:?}",
                reported.get(ORGANIZATION_ID)
            );
        }
    }

    /// RULE: the statement a read looks for is the one the policy holds under that id, whether
    /// the document writes its statements as a list or as the single statement the policy
    /// language also admits.
    #[test]
    fn the_statement_read_is_the_one_the_policy_holds_under_that_id() {
        let one = ::serde_json::json!({ SID_MEMBER: "first", ACTION_MEMBER: "lambda:GetLayerVersion" });
        let two = ::serde_json::json!({ SID_MEMBER: "second", ACTION_MEMBER: "lambda:GetLayerVersion" });
        let rows = [
            (
                "a document carrying a list of statements",
                ::serde_json::json!({ "Version": "2012-10-17", STATEMENT_MEMBER: [one, two] }).to_string(),
            ),
            (
                "a document carrying one statement on its own",
                ::serde_json::json!({ "Version": "2012-10-17", STATEMENT_MEMBER: one }).to_string(),
            ),
        ];
        for (case, policy) in rows {
            let held = statement_of(&policy, "first");
            assert_eq!(
                held.as_ref().and_then(|statement| statement
                    .get(SID_MEMBER)
                    .and_then(Value::as_str)),
                Some("first"),
                "case {case:?}: expected the statement under that id, got {held:?}"
            );
            assert_eq!(
                statement_of(&policy, "absent"),
                None,
                "case {case:?}: expected no statement under an id the policy does not carry, \
                 got {:?}",
                statement_of(&policy, "absent")
            );
        }
        assert_eq!(
            statement_of("not a policy document", "first"),
            None,
            "case \"a value that is no policy document\": expected no statement, got {:?}",
            statement_of("not a policy document", "first")
        );
    }

    /// RULE: a create reads the properties the type's schema declares and refuses everything
    /// else — a model missing one the grant cannot be made without, one naming the read-only
    /// identity, and one naming a property of no such type.
    #[test]
    fn a_create_reads_the_properties_the_schema_declares() {
        let complete = ::serde_json::json!({
            LAYER_VERSION_ARN: "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
            ACTION: "lambda:GetLayerVersion",
            PRINCIPAL: "123456789012",
            ORGANIZATION_ID: "o-abcdefghij",
        });
        let desired = DesiredGrant::read(&complete).expect("a complete model is read");
        assert_eq!(
            (
                desired.layer_version_arn.as_str(),
                desired.action.as_str(),
                desired.principal.as_str(),
                desired.organization_id.as_deref(),
            ),
            (
                "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
                "lambda:GetLayerVersion",
                "123456789012",
                Some("o-abcdefghij"),
            ),
            "case \"a complete model\": expected every property read, got {desired:?}"
        );
        let refused = [
            (
                "a model naming no principal",
                ::serde_json::json!({
                    LAYER_VERSION_ARN: "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
                    ACTION: "lambda:GetLayerVersion",
                }),
            ),
            (
                "a model naming the read-only identity",
                ::serde_json::json!({
                    IDENTIFIER_PROPERTY: "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1#s",
                    LAYER_VERSION_ARN: "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
                    ACTION: "lambda:GetLayerVersion",
                    PRINCIPAL: "123456789012",
                }),
            ),
            (
                "a model naming a property of no such type",
                ::serde_json::json!({
                    LAYER_VERSION_ARN: "arn:aws:lambda:us-east-1:000000000000:layer:a-layer:1",
                    ACTION: "lambda:GetLayerVersion",
                    PRINCIPAL: "123456789012",
                    "StatementId": "a-statement",
                }),
            ),
            ("a model that is no object at all", ::serde_json::json!("a grant")),
        ];
        for (case, properties) in refused {
            assert!(
                DesiredGrant::read(&properties).is_err(),
                "case {case:?}: expected the model to be refused, got {:?}",
                DesiredGrant::read(&properties)
            );
        }
    }
}
