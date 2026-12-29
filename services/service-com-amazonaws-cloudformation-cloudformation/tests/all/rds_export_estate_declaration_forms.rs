// SPDX-License-Identifier: CC0-1.0

//! Every FORM the Amazon RDS snapshot-export estate's declaration is written in deploys.
//!
//! RULE under test: **a stack create carries its declared resources to a terminal `StackStatus`
//! and publishes the outputs that name them, whatever FORM the declaration takes — a destination
//! bucket named by a template parameter rather than literally, a bucket carrying a resource
//! policy, a key carrying an alias and rotation, a role carrying a managed policy and a path, an
//! instance encrypted under the stack's own key or carrying its own S3 role association, every
//! resource carrying its deletion policies, and the whole estate written the way a template
//! author writes one (a description, metadata, constrained and no-echo parameters, a mapping, a
//! condition, intrinsic functions, exported outputs) — because what a declaration's form decides
//! is which calls the deployment makes, never whether the operation concludes. Each resource the
//! stack reports created is one its OWNING service answers for on the client's first read of
//! it.**
//!
//! Why it matters: a client provisioning a database and its snapshot-export estate by template
//! polls `DescribeStacks` for a terminal status and reads the role ARN, the key ARN, the bucket
//! name and the DB instance identifier out of the stack's outputs before it can make a single
//! Amazon RDS call. A deployment that concludes for one way of writing the template and hangs for
//! another leaves such a client polling a stack that is never terminal, with every value it
//! deployed for unreachable — and a hang is indistinguishable, from outside, from a deployment
//! that is merely slow.
//!
//! What the sibling suites pin and this one does not:
//! [`crate::rds_export_chain_client_read_budget`] bounds what this chain costs a client that
//! polls at a client's pace, [`crate::rds_s3_export_estate_stack`] the values the chain produces
//! (the fault's own sentence, the export the stack's own bucket accepts) and
//! [`crate::estate_deployed_outside_the_default_region`] the Region its internal calls are
//! addressed in. None of them varies the declaration's FORM, which is what a template author
//! varies and what this suite spans; it deploys in a Region that is not this emulator's default,
//! with request authentication on, because that is the setting a served emulator runs under.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or the
//! target's shared deadline passes — one far beyond every span this emulator gives these
//! transitions — so a loaded host cannot decide an outcome.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::callback_signature::sign_with_the_emulators_credentials;
use crate::harness::{
    member, router_with_engine, xml_blocks, xml_text, xml_unescape, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};

const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";
const IAM: &str = "CAPABILITY_IAM";
const MASTER_USER: &str = "formadmin";
const MASTER_PASSWORD: &str = "form-Secret-99";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
/// `DBInstance$DBInstanceStatus` — what an instance reports once it serves connections.
const DB_INSTANCE_AVAILABLE: &str = "available";
const REGION: &str = "us-west-2";

fn authenticating_router() -> MultiServiceRouter {
    let (mut router, _engine) = router_with_engine();
    router.set_request_authentication(true);
    router
}

async fn signed_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    body: String,
) -> (u16, String) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("a well-formed request");
    sign_with_the_emulators_credentials(region, &mut request, signing_name, region);
    let (parts, body) = request.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(body));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

fn query_body(action: &str, version: &str, members: &[(String, String)]) -> String {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", version);
    for (key, value) in members {
        form.append_pair(key, value);
    }
    form.finish()
}

async fn cfn(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let body = query_body(action, "2010-05-15", members);
    signed_call(router, "cloudformation", REGION, body).await
}

/// One Amazon RDS call in the same Region, signed (`Version: 2014-10-31`) — the wire the DB
/// instance a stack deployed is read back over.
async fn rds(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let members: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| member(name, value))
        .collect();
    let body = query_body(action, "2014-10-31", &members);
    signed_call(router, "rds", REGION, body).await
}

/// The stack's outputs, keyed by `OutputKey`: the answer carries one `OutputValue` per key, so
/// the two parallel lists zip.
fn outputs_of(case: &str, described: &str) -> std::collections::BTreeMap<String, String> {
    let keys = crate::harness::xml_texts(described, "OutputKey");
    let values = crate::harness::xml_texts(described, "OutputValue");
    assert_eq!(
        keys.len(),
        values.len(),
        "case {case:?}: expected one OutputValue per OutputKey {keys:?}, got {values:?}"
    );
    keys.into_iter().zip(values).collect()
}

/// Which form one row declares the estate in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The bucket named literally, nothing else on the instance.
    Plain,
    /// The destination bucket's name supplied as a template parameter.
    ParameterisedBucket,
    /// The instance encrypted under the key the same stack declares.
    EncryptedInstance,
    /// The export role associated with the instance by its `AssociatedRoles`.
    AssociatedExportRole,
    /// Every resource carrying its deletion and replace policies, both IAM capabilities
    /// acknowledged.
    PolicedResources,
    /// The destination bucket carrying a resource policy that grants the export role.
    BucketPolicy,
    /// The key carrying an alias and rotation, and trusting the export service principal.
    AliasedKey,
    /// The role carrying a managed policy, a path and tags.
    ManagedRole,
    /// The instance carrying the properties a deployed database is usually declared with.
    RichInstance,
    /// The whole estate as a template AUTHOR writes it: a description, metadata, constrained and
    /// no-echo parameters, a mapping, a condition, and outputs built by the intrinsic functions.
    AuthoredTemplate,
}

struct Row {
    case: &'static str,
    form: Form,
}

const ROWS: &[Row] = &[
    Row {
        case: "the bucket named literally",
        form: Form::Plain,
    },
    Row {
        case: "the bucket named by a template parameter",
        form: Form::ParameterisedBucket,
    },
    Row {
        case: "the instance encrypted under the stack's own key",
        form: Form::EncryptedInstance,
    },
    Row {
        case: "the export role associated with the instance",
        form: Form::AssociatedExportRole,
    },
    Row {
        case: "every resource carrying its policies",
        form: Form::PolicedResources,
    },
    Row {
        case: "the bucket carrying a policy that grants the role",
        form: Form::BucketPolicy,
    },
    Row {
        case: "the key carrying an alias and rotation",
        form: Form::AliasedKey,
    },
    Row {
        case: "the role carrying a managed policy and a path",
        form: Form::ManagedRole,
    },
    Row {
        case: "the instance carrying a deployed database's usual properties",
        form: Form::RichInstance,
    },
    Row {
        case: "the estate as a template author writes it",
        form: Form::AuthoredTemplate,
    },
];

struct Names {
    stack: String,
    bucket: String,
    role: String,
    instance: String,
}

impl Names {
    fn of(index: usize) -> Self {
        let stack = format!("estate-form-{index}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            stack,
        }
    }
}

/// The estate as a template AUTHOR writes it: the sections and intrinsic functions a hand-written
/// deployment template carries, around the same four resources.
fn authored_template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an RDS snapshot-export estate",
        "Metadata": {
            "AWS::CloudFormation::Interface": {
                "ParameterGroups": [{
                    "Label": {"default": "the estate"},
                    "Parameters": ["BucketName", "DbPassword", "DbInstanceClass"],
                }],
            },
        },
        "Parameters": {
            "BucketName": {
                "Type": "String",
                "Description": "where the export lands",
                "MinLength": 3,
                "MaxLength": 63,
                "AllowedPattern": "[a-z0-9.-]+",
            },
            "DbPassword": {
                "Type": "String",
                "NoEcho": true,
                "MinLength": 8,
                "MaxLength": 41,
            },
            "DbInstanceClass": {
                "Type": "String",
                "Default": "db.t3.micro",
                "AllowedValues": ["db.t3.micro", "db.t3.small"],
            },
            "Encrypted": {
                "Type": "String",
                "Default": "false",
                "AllowedValues": ["true", "false"],
            },
        },
        "Mappings": {
            "EngineByRegion": {
                "us-east-1": {"Engine": "postgres"},
                "us-west-2": {"Engine": "postgres"},
            },
        },
        "Conditions": {
            "IsEncrypted": {"Fn::Equals": [{"Ref": "Encrypted"}, "true"]},
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": {"Ref": "BucketName"}},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": {"Fn::Join": ["-", [{"Ref": "AWS::StackName"}, "role"]]},
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["s3:PutObject", "s3:GetObject", "s3:ListBucket"],
                                "Resource": [
                                    {"Fn::Sub": "arn:aws:s3:::${BucketName}"},
                                    {"Fn::Sub": "arn:aws:s3:::${BucketName}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKey": {
                "Type": "AWS::KMS::Key",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "Description": {"Fn::Sub": "${AWS::StackName} export key"},
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Principal": {
                                    "AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"},
                                },
                                "Action": "kms:*",
                                "Resource": "*",
                            },
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                                "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                "Resource": "*",
                            },
                        ],
                    },
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "DeletionPolicy": "Delete",
                "DependsOn": ["GoodBucket", "ExportRole", "ExportKey"],
                "Properties": {
                    "DBInstanceIdentifier": names.instance,
                    "Engine": {
                        "Fn::FindInMap": ["EngineByRegion", {"Ref": "AWS::Region"}, "Engine"],
                    },
                    "DBInstanceClass": {"Ref": "DbInstanceClass"},
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": {"Ref": "DbPassword"},
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                    "StorageEncrypted": {"Fn::If": ["IsEncrypted", true, false]},
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {
                "Value": {"Fn::GetAtt": ["ExportRole", "Arn"]},
                "Export": {"Name": {"Fn::Sub": "${AWS::StackName}-role"}},
            },
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
            "DbEndpoint": {"Value": {"Fn::GetAtt": ["DbInstance", "Endpoint.Address"]}},
        },
    })
    .to_string()
}

fn template(row: &Row, names: &Names) -> String {
    if row.form == Form::AuthoredTemplate {
        return authored_template(names);
    }
    let policy = |document: &mut serde_json::Map<String, Value>| {
        if row.form == Form::PolicedResources {
            document.insert("DeletionPolicy".to_string(), json!("Delete"));
            document.insert("UpdateReplacePolicy".to_string(), json!("Delete"));
        }
    };

    let bucket_name = if row.form == Form::ParameterisedBucket {
        json!({"Ref": "BucketName"})
    } else {
        json!(names.bucket)
    };
    let mut bucket = json!({
        "Type": "AWS::S3::Bucket",
        "Properties": {"BucketName": bucket_name},
    });
    policy(bucket.as_object_mut().expect("an object"));

    let mut key = json!({
        "Type": "AWS::KMS::Key",
        "Properties": {
            "Description": "the export's own key",
            "KeyPolicy": {
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Sid": "Default",
                        "Effect": "Allow",
                        "Principal": {"AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"}},
                        "Action": "kms:*",
                        "Resource": "*",
                    },
                    {
                        "Effect": "Allow",
                        "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                        "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                        "Resource": "*",
                    },
                ],
            },
        },
    });
    if row.form == Form::AliasedKey {
        key["Properties"]["EnableKeyRotation"] = json!(true);
        key["Properties"]["KeySpec"] = json!("SYMMETRIC_DEFAULT");
        key["Properties"]["KeyUsage"] = json!("ENCRYPT_DECRYPT");
        key["Properties"]["PendingWindowInDays"] = json!(7);
    }
    policy(key.as_object_mut().expect("an object"));

    let mut role = json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": names.role,
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": "export.rds.amazonaws.com"},
                    "Action": "sts:AssumeRole",
                }],
            },
            "Policies": [{
                "PolicyName": "export-to-s3",
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": ["s3:PutObject*", "s3:GetObject*", "s3:ListBucket"],
                        "Resource": [
                            {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                            {"Fn::Sub": "${GoodBucket.Arn}/*"},
                        ],
                    }],
                },
            }],
        },
    });
    if row.form == Form::ManagedRole {
        role["Properties"]["Path"] = json!("/service-role/");
        role["Properties"]["Description"] = json!("the export's own role");
        role["Properties"]["MaxSessionDuration"] = json!(3600);
        role["Properties"]["ManagedPolicyArns"] =
            json!(["arn:aws:iam::aws:policy/AmazonS3ReadOnlyAccess"]);
        role["Properties"]["Tags"] = json!([{"Key": "Estate", "Value": "export"}]);
    }
    if row.form == Form::AssociatedExportRole {
        // The principal that acts for a DB instance's own S3 feature, which is the one such an
        // association's role has to trust.
        role["Properties"]["AssumeRolePolicyDocument"]["Statement"][0]["Principal"]["Service"] =
            json!("rds.amazonaws.com");
    }
    policy(role.as_object_mut().expect("an object"));

    let mut properties = json!({
        "DBInstanceIdentifier": names.instance,
        "Engine": "postgres",
        "DBInstanceClass": "db.t3.micro",
        "AllocatedStorage": "20",
        "MasterUsername": MASTER_USER,
        "MasterUserPassword": MASTER_PASSWORD,
        "BackupRetentionPeriod": 0,
        "PubliclyAccessible": false,
    });
    if row.form == Form::EncryptedInstance {
        properties["StorageEncrypted"] = json!(true);
        properties["KmsKeyId"] = json!({"Fn::GetAtt": ["ExportKey", "Arn"]});
    }
    if row.form == Form::RichInstance {
        properties["DBName"] = json!("exported");
        properties["EngineVersion"] = json!("16.3");
        properties["StorageType"] = json!("gp2");
        properties["MultiAZ"] = json!(false);
        properties["AutoMinorVersionUpgrade"] = json!(true);
        properties["CopyTagsToSnapshot"] = json!(true);
        properties["DeletionProtection"] = json!(false);
        properties["Port"] = json!(5432);
        properties["Tags"] = json!([{"Key": "Estate", "Value": "export"}]);
    }
    if row.form == Form::AssociatedExportRole {
        properties["AssociatedRoles"] = json!([{
            "FeatureName": "s3Export",
            "RoleArn": {"Fn::GetAtt": ["ExportRole", "Arn"]},
        }]);
    }
    let mut instance = json!({
        "Type": "AWS::RDS::DBInstance",
        "Properties": properties,
    });
    policy(instance.as_object_mut().expect("an object"));

    let mut document = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": bucket,
            "ExportRole": role,
            "ExportKey": key,
            "DbInstance": instance,
        },
        "Parameters": {},
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    });
    if row.form == Form::ParameterisedBucket {
        document["Parameters"] = json!({
            "BucketName": {"Type": "String", "Description": "where the export lands"},
        });
    } else {
        document.as_object_mut().expect("an object").remove("Parameters");
    }
    if row.form == Form::BucketPolicy {
        document["Resources"]["BucketGrant"] = json!({
            "Type": "AWS::S3::BucketPolicy",
            "Properties": {
                "Bucket": {"Ref": "GoodBucket"},
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                        "Action": ["s3:PutObject", "s3:GetObject", "s3:ListBucket"],
                        "Resource": [
                            {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                            {"Fn::Sub": "${GoodBucket.Arn}/*"},
                        ],
                    }],
                },
            },
        });
    }
    if row.form == Form::AliasedKey {
        document["Resources"]["ExportKeyAlias"] = json!({
            "Type": "AWS::KMS::Alias",
            "Properties": {
                "AliasName": format!("alias/{}", names.stack),
                "TargetKeyId": {"Ref": "ExportKey"},
            },
        });
    }
    document.to_string()
}

/// The `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples the stack reports, for
/// a message that names the resource that did not come up and why.
async fn resource_statuses(router: &MultiServiceRouter, stack: &str) -> Vec<(String, String, String)> {
    let (_, body) = cfn(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason")
                    .map(|reason| xml_unescape(&reason))
                    .unwrap_or_default(),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_declaration_form_of_the_export_estate_settles() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let names = Names::of(index);
        let router = authenticating_router();

        let mut members = vec![
            member("StackName", &names.stack),
            member("TemplateBody", &template(row, &names)),
            member("Capabilities.member.1", NAMED_IAM),
        ];
        if row.form == Form::PolicedResources {
            members.push(member("Capabilities.member.2", IAM));
        }
        if row.form == Form::ParameterisedBucket || row.form == Form::AuthoredTemplate {
            members.push(member("Parameters.member.1.ParameterKey", "BucketName"));
            members.push(member(
                "Parameters.member.1.ParameterValue",
                &names.bucket,
            ));
        }
        if row.form == Form::AuthoredTemplate {
            members.push(member("Parameters.member.2.ParameterKey", "DbPassword"));
            members.push(member("Parameters.member.2.ParameterValue", MASTER_PASSWORD));
            members.push(member("Capabilities.member.2", IAM));
        }
        let (code, created) = cfn(&router, "CreateStack", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let deadline = Instant::now() + SETTLE_DEADLINE;
        let described = loop {
            let (code, body) = cfn(
                &router,
                "DescribeStacks",
                &[member("StackName", &names.stack)],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeStacks must answer 200, got {code} {body}"
            );
            let reported = xml_text(&body, "StackStatus").unwrap_or_default();
            if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
                break body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the stack to reach a terminal status, it is still \
                 {reported:?} with the resources {:?}",
                resource_statuses(&router, &names.stack).await
            );
            tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
        };
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the events {:?}",
            resource_statuses(&router, &names.stack).await
        );

        // ---- the OUTPUTS a deploying client reads the estate's identities out of, each held to
        // what this row's own declaration and this emulator's account and Region decide, never
        // read back out of the answer under test ----
        let outputs = outputs_of(case, &described);
        let account = engine::emulator_account_id();
        // An IAM role's ARN carries the PATH it was created under, which is `/` unless the
        // declaration states one ("arn:aws:iam::account:role/<path>/<name>").
        let expected_role = match row.form {
            Form::ManagedRole => format!("arn:aws:iam::{account}:role/service-role/{}", names.role),
            _ => format!("arn:aws:iam::{account}:role/{}", names.role),
        };
        assert_eq!(
            outputs.get("ExportRoleArn").map(String::as_str),
            Some(expected_role.as_str()),
            "case {case:?}: expected the export role's own ARN, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("GoodBucketName").map(String::as_str),
            Some(names.bucket.as_str()),
            "case {case:?}: expected the destination bucket's own name, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("DbInstanceId").map(String::as_str),
            Some(names.instance.as_str()),
            "case {case:?}: expected the DB instance's own identifier, got {outputs:?}"
        );
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.starts_with(&format!("arn:aws:kms:{REGION}:{account}:key/")),
            "case {case:?}: expected the key ARN AWS KMS minted, got {key_arn:?}"
        );

        // ---- and the instance the stack reports created is one Amazon RDS answers for on the
        // client's FIRST read of it: the export the estate exists for is taken on that instance,
        // so a resource reported created before its owning service will report it ready costs the
        // client an interval of its own that the stack's status already spent ----
        let (code, instance) = rds(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} \
             {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some(DB_INSTANCE_AVAILABLE),
            "case {case:?}: expected the deployed instance to be available on the first read a \
             client takes once the stack reports it created, got {instance}"
        );
    }
}
