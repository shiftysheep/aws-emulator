// SPDX-License-Identifier: CC0-1.0

//! The snapshot-export estate's DECLARATION with every physical name left to CloudFormation, in
//! the two document forms a template is submitted in.
//!
//! The document [`crate::cloudformation_rds_export_estate_named_by_cloudformation`] deploys. It
//! lives beside that suite rather than inside it because the two forms are one declaration said
//! twice: a change to what the estate declares has to reach both, or the suite's document-form
//! axis would stop being an axis and become two different templates.
//!
//! Nothing here calls the emulator; the suite that deploys these templates asserts what they must
//! produce.

use serde_json::json;

use crate::cfn_custom_resource_rds_export_settles::{MASTER_PASSWORD, MASTER_USER};
use crate::cloudformation_completed_stack_output_values::ACCOUNT;

/// The estate in JSON, naming none of its resources: the bucket, the role and the DB instance each
/// take the physical name CloudFormation generates for it, and the role's policy and the key's
/// policy read the generated identities back with `Fn::GetAtt`.
pub(crate) fn json_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": {"Type": "AWS::S3::Bucket"},
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    // The principal that performs a snapshot export, which is the only one that
                    // can assume an export role.
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // The actions "to allow the transfer of files from Amazon RDS or Amazon
                    // Aurora to an S3 bucket" (`StartExportTask$IamRoleArn`), on the bucket this
                    // stack creates and the objects in it — reached through the ARN the bucket
                    // publishes, since the template states no name for it.
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "s3:PutObject*",
                                    "s3:GetObject*",
                                    "s3:ListBucket",
                                    "s3:DeleteObject*",
                                    "s3:GetBucketLocation",
                                ],
                                "Resource": [
                                    {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                    {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    // The account's own root, and the two operations the caller of an export
                    // "must be authorized to run" on the key (`StartExportTask$KmsKeyId`) granted
                    // to the export role itself.
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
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
                "Properties": {
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": MASTER_PASSWORD,
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// The SAME estate in YAML, with the short-form tags a CloudFormation template is written with
/// (`!Ref`, `!GetAtt`, `!Sub`): the document form is the axis, so what this declares is what
/// [`json_template`] declares.
pub(crate) fn yaml_template() -> String {
    format!(
        "AWSTemplateFormatVersion: '2010-09-09'\n\
         Resources:\n\
         \x20 GoodBucket:\n\
         \x20   Type: AWS::S3::Bucket\n\
         \x20 ExportRole:\n\
         \x20   Type: AWS::IAM::Role\n\
         \x20   Properties:\n\
         \x20     AssumeRolePolicyDocument:\n\
         \x20       Version: '2012-10-17'\n\
         \x20       Statement:\n\
         \x20         - Effect: Allow\n\
         \x20           Principal:\n\
         \x20             Service: export.rds.amazonaws.com\n\
         \x20           Action: sts:AssumeRole\n\
         \x20     Policies:\n\
         \x20       - PolicyName: export-to-s3\n\
         \x20         PolicyDocument:\n\
         \x20           Version: '2012-10-17'\n\
         \x20           Statement:\n\
         \x20             - Effect: Allow\n\
         \x20               Action:\n\
         \x20                 - s3:PutObject*\n\
         \x20                 - s3:GetObject*\n\
         \x20                 - s3:ListBucket\n\
         \x20                 - s3:DeleteObject*\n\
         \x20                 - s3:GetBucketLocation\n\
         \x20               Resource:\n\
         \x20                 - !GetAtt GoodBucket.Arn\n\
         \x20                 - !Sub '${{GoodBucket.Arn}}/*'\n\
         \x20 ExportKmsKey:\n\
         \x20   Type: AWS::KMS::Key\n\
         \x20   Properties:\n\
         \x20     Description: the export's own key\n\
         \x20     KeyPolicy:\n\
         \x20       Version: '2012-10-17'\n\
         \x20       Statement:\n\
         \x20         - Effect: Allow\n\
         \x20           Principal:\n\
         \x20             AWS: arn:aws:iam::{ACCOUNT}:root\n\
         \x20           Action: 'kms:*'\n\
         \x20           Resource: '*'\n\
         \x20         - Effect: Allow\n\
         \x20           Principal:\n\
         \x20             AWS: !GetAtt ExportRole.Arn\n\
         \x20           Action:\n\
         \x20             - kms:CreateGrant\n\
         \x20             - kms:DescribeKey\n\
         \x20           Resource: '*'\n\
         \x20 DbInstance:\n\
         \x20   Type: AWS::RDS::DBInstance\n\
         \x20   Properties:\n\
         \x20     Engine: postgres\n\
         \x20     DBInstanceClass: db.t3.micro\n\
         \x20     AllocatedStorage: '20'\n\
         \x20     MasterUsername: {MASTER_USER}\n\
         \x20     MasterUserPassword: {MASTER_PASSWORD}\n\
         \x20     BackupRetentionPeriod: 0\n\
         \x20     PubliclyAccessible: false\n\
         Outputs:\n\
         \x20 ExportRoleArn:\n\
         \x20   Value: !GetAtt ExportRole.Arn\n\
         \x20 ExportKmsKeyArn:\n\
         \x20   Value: !GetAtt ExportKmsKey.Arn\n\
         \x20 GoodBucketName:\n\
         \x20   Value: !Ref GoodBucket\n\
         \x20 DbInstanceId:\n\
         \x20   Value: !Ref DbInstance\n"
    )
}
