// SPDX-License-Identifier: CC0-1.0

//! The Secrets Manager transform's own expansion: the rotation function an
//! `AWS::SecretsManager::RotationSchedule` asks Secrets Manager to HOST, deployed as the
//! resources that function is.
//!
//! ## What the transform is
//!
//! `HostedRotationLambda` "creates a new Lambda rotation function based on one of the Secrets
//! Manager rotation function templates", and a template that states it "must specify" the
//! Secrets Manager transform ([`TRANSFORM`]). That transform is AWS's OWN — like the AWS SAM
//! macro ([`super::sam`]) and the language-extensions transform
//! ([`super::template::LANGUAGE_EXTENSIONS`]), and unlike a macro a client registered, whose
//! expansion is a Lambda function of the client's that nothing here runs. So it is applied
//! here, by this service, and a template that declares it is deployed rather than refused.
//!
//! ## What the expansion produces
//!
//! The declaration becomes the resources the hosted function IS, which is what makes the
//! rotation the stack reports configured one the secret can really be rotated by:
//!
//! * an `AWS::IAM::Role` the function runs as, trusted by AWS Lambda and allowed the calls a
//!   rotation makes on the secret;
//! * an `AWS::Lambda::Function` carrying the rotation function itself
//!   ([`ROTATION_FUNCTION_SOURCE`]) — the four documented steps, made through Secrets
//!   Manager's own operations;
//! * an `AWS::Lambda::Permission` letting Secrets Manager invoke it, which is what that
//!   service's own `RotateSecret` is refused without ("You also need `lambda:InvokeFunction`
//!   permissions on the rotation function");
//! * the schedule itself, with `HostedRotationLambda` replaced by the `RotationLambdaARN` of
//!   that function and held behind the grant, so the rotation is configured once the function
//!   can be invoked.
//!
//! The generated logical ids are composed from the declaration's own
//! ([`ROLE_SUFFIX`], [`FUNCTION_SUFFIX`], [`PERMISSION_SUFFIX`]), the way the AWS SAM macro
//! composes the ids of the resources IT synthesizes beside a declaration: a template cannot
//! state them, and a declaration of one of those ids keeps it — the template's own declaration
//! wins, exactly as it does in that expansion.
//!
//! ## What the hosted function does, and what it cannot
//!
//! The function performs the rotation PROTOCOL: it stakes a new value on the version Secrets
//! Manager staged, reads it back and moves `AWSCURRENT` onto it, which is the whole of what a
//! client sees of a rotation (`DescribeSecret`'s `LastRotatedDate` and the version the secret
//! then serves). What a rotation of a DATABASE credential also does — connect to the engine the
//! `RotationType` names and change the credential there — needs that engine, and the members
//! naming it (`MasterSecretArn` and the rest of [`HOSTED_MEMBERS`]) are carried on the
//! declaration rather than acted on: the credential in the secret is rotated, and no database
//! is contacted. A member the type does not publish is a declaration this transform cannot
//! expand, and the expansion fails with it named rather than dropping it.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// The transform a template declaring a `HostedRotationLambda` states: "You must specify
/// `Transform: AWS::SecretsManager-2024-09-16`" (the `HostedRotationLambda` property of
/// `AWS::SecretsManager::RotationSchedule`).
pub const TRANSFORM: &str = "AWS::SecretsManager-2024-09-16";

/// The same transform under the name it was published as before: the two are one transform,
/// and a template that declares either asks for this expansion.
pub const EARLIER_TRANSFORM: &str = "AWS::SecretsManager-2020-07-23";

/// Whether `name` is this transform, in either of the two names it is published under.
pub fn applies(name: &str) -> bool {
    name == TRANSFORM || name == EARLIER_TRANSFORM
}

/// How a FAILURE of this transform is reported: CloudFormation's own sentence for a transform
/// that could not be applied ("Transform `<name>` failed with: `<detail>`"), which is the same
/// wording the AWS SAM macro's failures are reported in
/// ([`super::sam::transform_failure`]). The name is the one the TEMPLATE declared, since the
/// transform is published under two of them ([`EARLIER_TRANSFORM`]) and what a client reads back
/// is the one it wrote.
fn transform_failure(declared: &str, detail: &str) -> String {
    format!("Transform {declared} failed with: {detail}")
}

/// The template section the expansion reads and writes.
const RESOURCES: &str = "Resources";

/// The type whose declaration this transform expands.
const ROTATION_SCHEDULE: &str = "AWS::SecretsManager::RotationSchedule";

/// The property that asks for a hosted rotation function, which the expansion replaces.
const HOSTED_ROTATION_LAMBDA: &str = "HostedRotationLambda";

/// The property the expanded schedule names the generated function in, which is
/// `RotateSecret`'s own member of the same name.
const ROTATION_LAMBDA_ARN: &str = "RotationLambdaARN";

/// The property naming the secret the schedule rotates.
const SECRET_ID: &str = "SecretId";

/// The members `HostedRotationLambda` publishes.
///
/// Source: the property's own member list, as the `AWS::SecretsManager::RotationSchedule`
/// resource reference publishes it. The four the expansion ACTS on are named below; the rest
/// describe the database engine a rotation of a database credential would connect to, which
/// this emulator does not host (see this module's header).
const HOSTED_MEMBERS: &[&str] = &[
    EXCLUDE_CHARACTERS,
    "KmsKeyArn",
    "MasterSecretArn",
    "MasterSecretKmsKeyArn",
    ROTATION_LAMBDA_NAME,
    ROTATION_TYPE,
    RUNTIME,
    "SuperuserSecretArn",
    "SuperuserSecretKmsKeyArn",
    VPC_SECURITY_GROUP_IDS,
    VPC_SUBNET_IDS,
];

/// The member naming the rotation this function performs, which is required of the property.
const ROTATION_TYPE: &str = "RotationType";

/// The member naming the function the transform creates, which is the function's own name.
const ROTATION_LAMBDA_NAME: &str = "RotationLambdaName";

/// The member stating "the Python runtime version associated with the Lambda function".
const RUNTIME: &str = "Runtime";

/// The Python runtime the generated function is deployed on when the declaration states none:
/// the newest one this emulator's AWS Lambda publishes
/// (`service_com_amazonaws_lambda_awsgirapiservice::state`), so a declaration that leaves the
/// runtime to the transform gets a function that runs.
const DEFAULT_RUNTIME: &str = "python3.13";

/// The member stating the characters the generated value must not contain, which the function
/// reads out of its environment ([`EXCLUDE_CHARACTERS_VARIABLE`]) and passes to the owning
/// service's own `GetRandomPassword`.
const EXCLUDE_CHARACTERS: &str = "ExcludeCharacters";

/// The environment variable the hosted rotation function reads that member as.
const EXCLUDE_CHARACTERS_VARIABLE: &str = "EXCLUDE_CHARACTERS";

/// The two members placing the function in a VPC, which are `AWS::Lambda::Function`'s own
/// `VpcConfig` members under other names.
const VPC_SUBNET_IDS: &str = "VpcSubnetIds";
/// See [`VPC_SUBNET_IDS`].
const VPC_SECURITY_GROUP_IDS: &str = "VpcSecurityGroupIds";

/// The suffixes the generated logical ids carry past the declaration's own id.
const ROLE_SUFFIX: &str = "RotationLambdaRole";
/// See [`ROLE_SUFFIX`].
const FUNCTION_SUFFIX: &str = "RotationLambda";
/// See [`ROLE_SUFFIX`].
const PERMISSION_SUFFIX: &str = "RotationLambdaPermission";

/// The handler the generated function declares, which is also the name the inline source is
/// archived under (`<stem>.py`) — the entry point AWS's own rotation functions publish.
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation of the generated function may run.
///
/// This emulator's own figure rather than a published one: a step of the rotation makes
/// several calls on the secret, and the default an `AWS::Lambda::Function` declaration gets
/// (three seconds) is a bound on work rather than a bound on a mistake. Generous, because the
/// only thing it protects against is a function that does not return at all.
const TIMEOUT_SECONDS: u64 = 30;

/// The service principal Secrets Manager invokes a rotation function as, which is who the
/// generated grant admits.
const SERVICE_PRINCIPAL: &str = "secretsmanager.amazonaws.com";

/// The action that grant allows.
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The service principal AWS Lambda assumes a function's execution role as.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The managed policy a function's execution role carries to write its own invocation logs,
/// which is the one every generated execution role here carries
/// ([`super::sam`] attaches the same one to the role IT generates).
const BASIC_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// The calls the rotation function makes ON the secret it rotates, which is what its execution
/// role allows it on that secret.
const SECRET_ACTIONS: &[&str] = &[
    "secretsmanager:DescribeSecret",
    "secretsmanager:GetSecretValue",
    "secretsmanager:PutSecretValue",
    "secretsmanager:UpdateSecretVersionStage",
];

/// The one call it makes that names no secret, which is allowed on every resource because
/// `GetRandomPassword` addresses none.
const PASSWORD_ACTION: &str = "secretsmanager:GetRandomPassword";

/// Expand the template document in place, where it declares [`TRANSFORM`].
///
/// `Err` is a declaration this transform cannot expand, reported as the failure of the
/// transform it is ([`transform_failure`]); `Ok(changed)` says whether the document moved, which
/// is what decides whether the stack has a processed stage of its own.
pub fn expand(document: &mut Value) -> Result<bool, String> {
    let Some(declared_transform) = declared_transform(document) else {
        return Ok(false);
    };
    let Some(resources) = document.get(RESOURCES).and_then(Value::as_object).cloned() else {
        return Ok(false);
    };
    let mut expanded: Map<String, Value> = Map::new();
    let mut added: BTreeMap<String, Value> = BTreeMap::new();
    for (logical_id, declaration) in &resources {
        let Some(hosted) = hosted_rotation(declaration) else {
            expanded.insert(logical_id.clone(), declaration.clone());
            continue;
        };
        refuse_unexpanded_members(logical_id, &hosted)
            .map_err(|detail| transform_failure(&declared_transform, &detail))?;
        let function_id = format!("{logical_id}{FUNCTION_SUFFIX}");
        let role_id = format!("{logical_id}{ROLE_SUFFIX}");
        let permission_id = format!("{logical_id}{PERMISSION_SUFFIX}");
        let secret = declaration
            .get("Properties")
            .and_then(|properties| properties.get(SECRET_ID))
            .cloned();
        added.insert(role_id.clone(), execution_role(secret.as_ref()));
        added.insert(function_id.clone(), rotation_function(&role_id, &hosted));
        added.insert(
            permission_id.clone(),
            invoke_permission(&function_id, secret.as_ref()),
        );
        expanded.insert(
            logical_id.clone(),
            expanded_schedule(declaration, &function_id, &permission_id),
        );
    }
    if expanded == resources {
        return Ok(false);
    }
    for (logical_id, resource) in added {
        // A resource the template itself declares under a generated id wins, exactly as it
        // does in the AWS SAM expansion beside this one.
        expanded.entry(logical_id).or_insert(resource);
    }
    match document.as_object_mut() {
        Some(sections) => {
            sections.insert(RESOURCES.to_string(), Value::Object(expanded));
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The name this transform is DECLARED under by the `Transform` section, read by the one reader
/// of that section ([`super::template::declared_transforms`]) so the two cannot disagree about
/// what a template declares — and `None` for a template that declares it under neither of its
/// names.
fn declared_transform(document: &Value) -> Option<String> {
    super::template::declared_transforms(document.get("Transform"))
        .into_iter()
        .find(|name| applies(name))
}

/// The `HostedRotationLambda` a declaration of the schedule type states, or `None` for every
/// other resource — including a schedule that names a rotation function of its own, which asks
/// for no hosted one.
fn hosted_rotation(declaration: &Value) -> Option<Value> {
    if declaration.get("Type").and_then(Value::as_str) != Some(ROTATION_SCHEDULE) {
        return None;
    }
    declaration
        .get("Properties")?
        .get(HOSTED_ROTATION_LAMBDA)
        .filter(|hosted| !hosted.is_null())
        .cloned()
}

/// The failure for a `HostedRotationLambda` member this transform does not know: the property's
/// members are the inputs the hosted function is created from, so a name that is none of them
/// describes a function this expansion cannot compose — reported as the transform's own failure
/// rather than dropped.
fn refuse_unexpanded_members(logical_id: &str, hosted: &Value) -> Result<(), String> {
    let Some(members) = hosted.as_object() else {
        return Ok(());
    };
    for member in members.keys() {
        if !HOSTED_MEMBERS.contains(&member.as_str()) {
            return Err(format!(
                "{HOSTED_ROTATION_LAMBDA} of {logical_id} states {member}, which is no member \
                 of that property"
            ));
        }
    }
    Ok(())
}

/// The declaration with its hosted rotation function replaced by the function the expansion
/// generated: the `RotationLambdaARN` of that function, and the grant it is held behind.
///
/// Every other member of the declaration travels as written — the schedule, whether the first
/// rotation happens at once, the secret — because what the transform expands is the hosted
/// function alone.
fn expanded_schedule(declaration: &Value, function_id: &str, permission_id: &str) -> Value {
    let mut expanded = declaration.as_object().cloned().unwrap_or_default();
    let mut properties = declaration
        .get("Properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    properties.remove(HOSTED_ROTATION_LAMBDA);
    properties.insert(
        ROTATION_LAMBDA_ARN.to_string(),
        json!({ "Fn::GetAtt": [function_id, "Arn"] }),
    );
    expanded.insert("Properties".to_string(), Value::Object(properties));
    // The rotation is CONFIGURED by a call Secrets Manager makes the function's own policy
    // decide, so the schedule waits for the grant: a schedule put in force before it would be
    // refused for a function that service may not invoke.
    expanded.insert(
        "DependsOn".to_string(),
        Value::Array(depends_on(declaration, permission_id)),
    );
    Value::Object(expanded)
}

/// The `DependsOn` the expanded schedule carries: the ones the declaration already states,
/// plus the grant.
fn depends_on(declaration: &Value, permission_id: &str) -> Vec<Value> {
    let mut stated = match declaration.get("DependsOn") {
        Some(Value::Array(declared)) => declared.clone(),
        Some(Value::String(declared)) => vec![Value::String(declared.clone())],
        _ => Vec::new(),
    };
    let grant = Value::String(permission_id.to_string());
    if !stated.contains(&grant) {
        stated.push(grant);
    }
    stated
}

/// The execution role the generated function runs as: trusted by AWS Lambda, writing its own
/// invocation logs, and allowed the calls a rotation makes on the secret it rotates.
///
/// The secret the grant names is the one the declaration states, where it states it as an ARN
/// or as a reference to a resource of the template (`Ref` of a secret "returns the ARN of the
/// secret") — a declaration naming the secret by NAME names no ARN a policy can be scoped by,
/// and the grant then names every secret of the account, exactly as a policy written for such
/// a declaration has to.
fn execution_role(secret: Option<&Value>) -> Value {
    let scope = secret
        .filter(|secret| names_an_arn(secret))
        .cloned()
        .unwrap_or_else(|| json!("*"));
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Action": ["sts:AssumeRole"],
                    "Effect": "Allow",
                    "Principal": { "Service": [LAMBDA_PRINCIPAL] },
                }],
            },
            "ManagedPolicyArns": [BASIC_EXECUTION_POLICY],
            "Policies": [{
                "PolicyName": "SecretsManagerRotation",
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Action": SECRET_ACTIONS,
                            "Effect": "Allow",
                            "Resource": scope,
                        },
                        {
                            "Action": [PASSWORD_ACTION],
                            "Effect": "Allow",
                            "Resource": "*",
                        },
                    ],
                },
            }],
        },
    })
}

/// The function the transform creates: the rotation function itself, on the Python runtime the
/// declaration states, running as the generated role.
fn rotation_function(role_id: &str, hosted: &Value) -> Value {
    let mut properties = Map::new();
    if let Some(name) = stated(hosted, ROTATION_LAMBDA_NAME) {
        properties.insert("FunctionName".to_string(), name.clone());
    }
    properties.insert("Handler".to_string(), json!(HANDLER));
    properties.insert(
        "Runtime".to_string(),
        stated(hosted, RUNTIME)
            .cloned()
            .unwrap_or_else(|| json!(DEFAULT_RUNTIME)),
    );
    properties.insert(
        "Role".to_string(),
        json!({ "Fn::GetAtt": [role_id, "Arn"] }),
    );
    properties.insert("Timeout".to_string(), json!(TIMEOUT_SECONDS));
    properties.insert(
        "Code".to_string(),
        json!({ "ZipFile": ROTATION_FUNCTION_SOURCE }),
    );
    if let Some(excluded) = stated(hosted, EXCLUDE_CHARACTERS) {
        properties.insert(
            "Environment".to_string(),
            json!({ "Variables": { EXCLUDE_CHARACTERS_VARIABLE: excluded } }),
        );
    }
    // "VpcSubnetIds / VpcSecurityGroupIds — a comma-separated list of" the subnets and the
    // security groups the function is placed in, which are `AWS::Lambda::Function`'s own
    // `VpcConfig` members under their own names.
    let mut vpc = Map::new();
    if let Some(subnets) = stated(hosted, VPC_SUBNET_IDS) {
        vpc.insert("SubnetIds".to_string(), listed(subnets));
    }
    if let Some(groups) = stated(hosted, VPC_SECURITY_GROUP_IDS) {
        vpc.insert("SecurityGroupIds".to_string(), listed(groups));
    }
    if !vpc.is_empty() {
        properties.insert("VpcConfig".to_string(), Value::Object(vpc));
    }
    json!({
        "Type": "AWS::Lambda::Function",
        "Properties": Value::Object(properties),
    })
}

/// The grant that lets Secrets Manager invoke the generated function for the secret the
/// schedule names, scoped to that secret wherever the declaration names it by ARN
/// ([`execution_role`] scopes its own grant the same way).
fn invoke_permission(function_id: &str, secret: Option<&Value>) -> Value {
    let mut properties = Map::new();
    properties.insert("Action".to_string(), json!(INVOKE_ACTION));
    properties.insert(
        "FunctionName".to_string(),
        json!({ "Fn::GetAtt": [function_id, "Arn"] }),
    );
    properties.insert("Principal".to_string(), json!(SERVICE_PRINCIPAL));
    if let Some(secret) = secret.filter(|secret| names_an_arn(secret)) {
        properties.insert("SourceArn".to_string(), secret.clone());
    }
    json!({
        "Type": "AWS::Lambda::Permission",
        "Properties": Value::Object(properties),
    })
}

/// Whether a declared `SecretId` names the secret by its ARN: an ARN outright, or an
/// intrinsic that resolves to one — `Ref` of an `AWS::SecretsManager::Secret` "returns the ARN
/// of the secret", and so does a `Fn::GetAtt` of its `Id`.
///
/// A plain name is not one: a policy scoped by it would name no resource at all.
fn names_an_arn(secret: &Value) -> bool {
    match secret {
        Value::String(stated) => stated.starts_with(super::template::ARN_PREFIX),
        Value::Object(_) => true,
        _ => false,
    }
}

/// One member of the property, or `None` for one it leaves out or states as null.
fn stated<'a>(hosted: &'a Value, member: &str) -> Option<&'a Value> {
    hosted.get(member).filter(|value| !value.is_null())
}

/// One member stated as "a comma-separated list" read as the LIST it names: the list it already
/// is, or the comma-separated text split into one entry per element with the surrounding space
/// of each dropped.
fn listed(value: &Value) -> Value {
    match value {
        Value::Array(_) => value.clone(),
        Value::String(text) => Value::Array(
            text.split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(|entry| Value::String(entry.to_string()))
                .collect(),
        ),
        other => json!([other]),
    }
}

/// The rotation function Secrets Manager hosts, as the inline source the generated
/// `AWS::Lambda::Function` carries.
///
/// It performs the four documented steps of a rotation — "createSecret, setSecret, testSecret,
/// finishSecret" — through that service's own operations, which is what every rotation function
/// does and the only way a version of the secret is written: `createSecret` stakes a value the
/// owning service generated on the version the rotation staged, `testSecret` reads that version
/// back, and `finishSecret` moves `AWSCURRENT` onto it. A step is refused for the same reasons
/// the published rotation functions refuse one — a secret with rotation turned off, a version
/// the call's token names no stage for, a version that is not the staged candidate — so a
/// rotation that cannot be carried out ends where the real service leaves it rather than
/// reporting a credential it did not rotate.
///
/// `setSecret` changes the credential in the service that HOLDS it, and a rotation this emulator
/// hosts has no such service to reach (see this module's header): the step is answered without
/// contacting one, and what the rotation changes is the secret.
const ROTATION_FUNCTION_SOURCE: &str = r#"import json
import os

import boto3

CURRENT = "AWSCURRENT"
PENDING = "AWSPENDING"
PASSWORD_KEY = "password"


def lambda_handler(event, context):
    arn = event["SecretId"]
    token = event["ClientRequestToken"]
    step = event["Step"]
    client = boto3.client("secretsmanager")
    metadata = client.describe_secret(SecretId=arn)
    if not metadata.get("RotationEnabled"):
        raise ValueError("Secret %s is not enabled for rotation" % arn)
    versions = metadata.get("VersionIdsToStages") or {}
    if token not in versions:
        raise ValueError(
            "Secret version %s has no stage for rotation of secret %s." % (token, arn))
    if CURRENT in versions[token]:
        return {"step": step}
    if PENDING not in versions[token]:
        raise ValueError(
            "Secret version %s not set as AWSPENDING for rotation of secret %s." % (token, arn))
    if step == "createSecret":
        create_secret(client, arn, token)
    elif step == "setSecret":
        pass
    elif step == "testSecret":
        client.get_secret_value(SecretId=arn, VersionId=token)
    elif step == "finishSecret":
        finish_secret(client, arn, token, versions)
    else:
        raise ValueError("Invalid step parameter %s" % step)
    return {"step": step}


def create_secret(client, arn, token):
    try:
        client.get_secret_value(SecretId=arn, VersionId=token)
        return
    except Exception:
        pass
    current = client.get_secret_value(SecretId=arn, VersionStage=CURRENT)
    excluded = os.environ.get("EXCLUDE_CHARACTERS") or ""
    generated = client.get_random_password(ExcludeCharacters=excluded)["RandomPassword"]
    client.put_secret_value(
        SecretId=arn,
        ClientRequestToken=token,
        SecretString=rotated_value(current.get("SecretString"), generated),
        VersionStages=[PENDING],
    )


def rotated_value(held, generated):
    try:
        document = json.loads(held)
    except Exception:
        return generated
    if not isinstance(document, dict):
        return generated
    document[PASSWORD_KEY] = generated
    return json.dumps(document)


def finish_secret(client, arn, token, versions):
    serving = None
    for version, stages in versions.items():
        if CURRENT in stages:
            serving = version
    if serving == token:
        return
    client.update_secret_version_stage(
        SecretId=arn,
        VersionStage=CURRENT,
        MoveToVersionId=token,
        RemoveFromVersionId=serving,
    )
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// The declaration every case expands: one schedule asking for a hosted rotation function.
    fn template(hosted: Value, secret: Value) -> Value {
        json!({
            "Transform": TRANSFORM,
            "Resources": {
                "Schedule": {
                    "Type": ROTATION_SCHEDULE,
                    "Properties": {
                        "SecretId": secret,
                        "RotationRules": { "AutomaticallyAfterDays": 30 },
                        "HostedRotationLambda": hosted,
                    },
                },
            },
        })
    }

    /// RULE: a schedule asking for a hosted rotation function becomes the resources that
    /// function IS — a role, the function, the grant Secrets Manager invokes it under — and a
    /// schedule naming the function itself, held behind that grant.
    #[test]
    fn a_hosted_rotation_becomes_the_function_it_asks_for() {
        let mut document = template(
            json!({ "RotationType": "PostgreSQLSingleUser" }),
            json!({ "Ref": "Secret" }),
        );
        let changed = expand(&mut document).expect("the expansion holds");
        assert!(changed, "expected the declaration to be expanded, got {document}");
        let resources = document["Resources"]
            .as_object()
            .expect("the expanded Resources section")
            .clone();
        let ids: Vec<&str> = resources.keys().map(String::as_str).collect();
        assert_eq!(
            ids,
            vec![
                "Schedule",
                "ScheduleRotationLambda",
                "ScheduleRotationLambdaPermission",
                "ScheduleRotationLambdaRole"
            ],
            "case \"one hosted rotation\": expected the schedule and the three resources its \
             function is, got {ids:?}"
        );
        let schedule = &resources["Schedule"]["Properties"];
        assert!(
            schedule.get(HOSTED_ROTATION_LAMBDA).is_none(),
            "case \"one hosted rotation\": expected the hosted property to be expanded away, \
             got {schedule}"
        );
        assert_eq!(
            schedule[ROTATION_LAMBDA_ARN],
            json!({ "Fn::GetAtt": ["ScheduleRotationLambda", "Arn"] }),
            "case \"one hosted rotation\": expected the schedule to name the generated \
             function, got {schedule}"
        );
        assert_eq!(
            resources["Schedule"]["DependsOn"],
            json!(["ScheduleRotationLambdaPermission"]),
            "case \"one hosted rotation\": expected the schedule to wait for the grant, got {}",
            resources["Schedule"]
        );
        let function = &resources["ScheduleRotationLambda"]["Properties"];
        assert_eq!(
            function["Runtime"],
            json!(DEFAULT_RUNTIME),
            "case \"a declaration stating no runtime\": expected the runtime the transform \
             deploys, got {function}"
        );
        assert_eq!(
            function["Handler"],
            json!(HANDLER),
            "case \"one hosted rotation\": expected the published entry point, got {function}"
        );
        assert!(
            function["Code"]["ZipFile"]
                .as_str()
                .is_some_and(|source| source.contains("finishSecret")),
            "case \"one hosted rotation\": expected the rotation function's own source, got \
             {function}"
        );
        let permission = &resources["ScheduleRotationLambdaPermission"]["Properties"];
        assert_eq!(
            permission["Principal"],
            json!(SERVICE_PRINCIPAL),
            "case \"one hosted rotation\": expected the grant to admit Secrets Manager, got \
             {permission}"
        );
        assert_eq!(
            permission["SourceArn"],
            json!({ "Ref": "Secret" }),
            "case \"a secret named by reference\": expected the grant to be scoped to it, got \
             {permission}"
        );
    }

    /// RULE: the members the property publishes are applied where they have an effect — the
    /// function's name, its runtime, the characters the generated value excludes and the VPC
    /// it is placed in — and a member the property does not publish fails the transform.
    ///
    /// The rows span what the rule generalises over: each member with an effect, stated alone
    /// and together, and a VPC list stated in both the forms the member takes.
    #[test]
    fn the_members_with_an_effect_reach_the_generated_function() {
        let key = "arn:aws:kms:us-west-2:000000000000:key/0123abcd-ef45-6789-abcd-ef0123456789";
        // (case, the stated property, what the generated function must carry)
        let rows: &[(&str, Value, Value)] = &[
            (
                "the function's own name",
                json!({"RotationType": "MySQLSingleUser", "RotationLambdaName": "rotate-db"}),
                json!({"FunctionName": "rotate-db"}),
            ),
            (
                "the runtime the declaration states",
                json!({"RotationType": "MySQLSingleUser", "Runtime": "python3.12"}),
                json!({"Runtime": "python3.12"}),
            ),
            (
                "the characters the generated value excludes",
                json!({"RotationType": "MySQLSingleUser", "ExcludeCharacters": "/@\"'\\"}),
                json!({"Environment": {"Variables": {"EXCLUDE_CHARACTERS": "/@\"'\\"}}}),
            ),
            (
                "a VPC stated as the comma-separated lists the members take",
                json!({
                    "RotationType": "MySQLSingleUser",
                    "VpcSubnetIds": "subnet-1111, subnet-2222",
                    "VpcSecurityGroupIds": "sg-3333"
                }),
                json!({"VpcConfig": {
                    "SubnetIds": ["subnet-1111", "subnet-2222"],
                    "SecurityGroupIds": ["sg-3333"]
                }}),
            ),
            (
                "a VPC stated as lists outright",
                json!({
                    "RotationType": "MySQLSingleUser",
                    "VpcSubnetIds": ["subnet-1111"],
                    "VpcSecurityGroupIds": ["sg-3333", "sg-4444"]
                }),
                json!({"VpcConfig": {
                    "SubnetIds": ["subnet-1111"],
                    "SecurityGroupIds": ["sg-3333", "sg-4444"]
                }}),
            ),
            (
                "a member describing the database a rotation would reach",
                json!({
                    "RotationType": "MySQLMultiUser",
                    "MasterSecretArn": "arn:aws:secretsmanager:us-west-2:000000000000:secret:m-AbCdEf",
                    "MasterSecretKmsKeyArn": key
                }),
                json!({"Handler": HANDLER}),
            ),
        ];
        for (case, hosted, expected) in rows {
            let mut document = template(hosted.clone(), json!("db-credentials"));
            expand(&mut document)
                .unwrap_or_else(|failure| panic!("case {case:?}: expected an expansion, got {failure}"));
            let function = document["Resources"]["ScheduleRotationLambda"]["Properties"].clone();
            for (member, value) in expected.as_object().expect("the expected members") {
                assert_eq!(
                    function.get(member),
                    Some(value),
                    "case {case:?}: expected {member} to be {value}, got {function}"
                );
            }
        }
        let mut unknown = template(
            json!({"RotationType": "MySQLSingleUser", "Elsewhere": "x"}),
            json!("db-credentials"),
        );
        let failure = expand(&mut unknown)
            .expect_err("case \"a member the property does not publish\": expected a failure");
        assert!(
            failure.contains("Elsewhere"),
            "case \"a member the property does not publish\": expected the failure to name it, \
             got {failure:?}"
        );
        // ...and the failure names the transform as the TEMPLATE declared it, whichever of the
        // two names that is.
        for (case, declared) in [
            ("the current name", TRANSFORM),
            ("the name it was published under before", EARLIER_TRANSFORM),
        ] {
            let mut document = template(
                json!({"RotationType": "MySQLSingleUser", "Elsewhere": "x"}),
                json!("db-credentials"),
            );
            document["Transform"] = json!(declared);
            let failure = expand(&mut document)
                .expect_err(&format!("case {case:?}: expected a failure"));
            assert!(
                failure.starts_with(&format!("Transform {declared} failed with: ")),
                "case {case:?}: expected the failure to name the declared transform, got \
                 {failure:?}"
            );
        }
    }

    /// RULE: nothing is expanded for a template that asks for no hosted rotation function —
    /// one declaring no such property, one that does not declare the transform at all, and a
    /// schedule that names a rotation function of its own.
    #[test]
    fn a_template_asking_for_no_hosted_function_is_left_alone() {
        let rows: &[(&str, Value)] = &[
            (
                "a schedule naming its own rotation function",
                json!({
                    "Transform": TRANSFORM,
                    "Resources": {"Schedule": {"Type": ROTATION_SCHEDULE, "Properties": {
                        "SecretId": "db-credentials",
                        "RotationLambdaARN": "arn:aws:lambda:us-west-2:000000000000:function:r"
                    }}},
                }),
            ),
            (
                "a hosted rotation in a template that declares no transform",
                json!({
                    "Resources": {"Schedule": {"Type": ROTATION_SCHEDULE, "Properties": {
                        "SecretId": "db-credentials",
                        "HostedRotationLambda": {"RotationType": "MySQLSingleUser"}
                    }}},
                }),
            ),
            (
                "a template declaring another transform entirely",
                json!({
                    "Transform": "AWS::LanguageExtensions",
                    "Resources": {"Secret": {"Type": "AWS::SecretsManager::Secret"}},
                }),
            ),
            (
                "a template with no resources at all",
                json!({ "Transform": TRANSFORM }),
            ),
        ];
        for (case, document) in rows {
            let mut expanded = document.clone();
            let changed = expand(&mut expanded)
                .unwrap_or_else(|failure| panic!("case {case:?}: expected no failure, got {failure}"));
            assert!(
                !changed,
                "case {case:?}: expected the document to be left alone, got {expanded}"
            );
            assert_eq!(
                &expanded, document,
                "case {case:?}: expected the document to be unchanged, got {expanded}"
            );
        }
    }

    /// RULE: a resource the template itself declares under one of the generated ids keeps its
    /// own declaration — the expansion adds what is not already there.
    #[test]
    fn a_declared_id_is_not_displaced_by_the_expansion() {
        let mut document = template(
            json!({ "RotationType": "MySQLSingleUser" }),
            json!("db-credentials"),
        );
        document["Resources"]["ScheduleRotationLambda"] = json!({
            "Type": "AWS::Lambda::Function",
            "Properties": {"Handler": "index.handler", "Runtime": "python3.12"},
        });
        expand(&mut document).expect("the expansion holds");
        assert_eq!(
            document["Resources"]["ScheduleRotationLambda"]["Properties"]["Handler"],
            json!("index.handler"),
            "case \"a declared generated id\": expected the template's own declaration to \
             stand, got {}",
            document["Resources"]["ScheduleRotationLambda"]
        );
    }
}
