Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back
Issue-Key: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back|run#9|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# cloudformation__s3__s3tables: an AWS::S3::Bucket declared with BucketName + Tags ends CREATE_FAILED, so the V1-metadata control stack rolls back (ROLLBACK_COMPLETE) and the metadata-table refusal is never graded

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket with an explicit, valid lower-case BucketName and a one-entry Tags list, beside an AWS::S3Tables::TableBucket, fails the bucket resource and drives the whole stack to ROLLBACK_COMPLETE. Failing check: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back.

AWS: recorded behavior only for the resource-type semantics (AWS::S3::Bucket Properties are CloudFormation resource properties, not Smithy members). A declaration carrying only BucketName and Tags is the plainest named form of that type: CloudFormation issues S3 CreateBucket for that name in the stack's Region, sets the declared tags plus the three aws:cloudformation:* reserved tags with PutBucketTagging, the resource reaches ResourceStatus CREATE_COMPLETE and Ref returns the bucket name. With the table bucket beside it the stack settles at StackStatus CREATE_COMPLETE. Smithy: cloudformation#StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE and cloudformation#ResourceStatus carries both CREATE_COMPLETE and CREATE_FAILED, so the reported values are well-formed enum members — it is the terminal state that is wrong. AWS has no reason to refuse a CreateBucket for an unused, syntactically valid, lower-case bucket name.

Emulator: DescribeStacks settles the control stack at ROLLBACK_COMPLETE. The decisive (non *_IN_PROGRESS) DescribeStackEvents rows are, in order: (Destination, CREATE_COMPLETE), (Source, CREATE_FAILED), (Source, DELETE_COMPLETE), (Destination, DELETE_COMPLETE), (<stack name>, ROLLBACK_COMPLETE) — i.e. the AWS::S3Tables::TableBucket creates fine and only the AWS::S3::Bucket (logical id Source) is refused, after which the rollback tears the table bucket down too. The replay output carries no ResourceStatusReason for the CREATE_FAILED row, so the exact S3 error code and message the provisioner recorded is not in the suite output; what is deterministic is that the bucket resource fails and the stack rolls back. Hypothesis (stated neither by the Smithy model nor by the recording): the AWS::S3::Bucket create arm is refused by the in-process S3 call it makes, or by one of the follow-up calls made on the created bucket (for this declaration the only follow-up reached is the propagated-tag PutBucketTagging), whose refusal then discards the bucket again — which is consistent with the rollback leaving no bucket under the name.

Why: a client cannot deploy the documented S3-Tables metadata-table estate. The check's POSITIVE CONTROL stack — a table bucket plus a twin general-purpose bucket with no MetadataTableConfiguration — is lost before the negative class is even reached, so nothing downstream is observable: the table bucket's Ref/ListTableBuckets agreement, the bucket's Ref and GetBucketTagging read-back, and then the actual behavior under test (an AWS::S3::Bucket whose MetadataTableConfiguration.S3TablesDestination names a CUSTOMER-managed table bucket must fail in its resource handler with a 'Resource handler returned message: "..." (RequestToken: <uuid>, HandlerErrorCode: <code>)' CREATE_FAILED reason and NOT be refused by early validation, per https://docs.aws.amazon.com/AmazonS3/latest/userguide/metadata-tables-restrictions.html) are all unreachable. More generally every template that declares an S3 bucket beside resources of another service is unusable: the client gets ROLLBACK_COMPLETE with every created resource torn down instead of a working estate.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (its create and its follow-up configuration calls) and the in-process S3 transport those calls ride on — a declaration carrying only BucketName and Tags must create the bucket, apply the tags and reach CREATE_COMPLETE. File and line citations are under Evidence.

Related open issues that do NOT cover this check (none of them carries its replay key, and the suite report marks this check neither ALREADY FILED nor OWNED): 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md (same root behavior, filed under the cloudformation__ivs-realtime heading), 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md (the no-Properties form, cloudformation__transfer heading), 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md (its cause 1 is the BucketNamespace/BucketNamePrefix naming form, not an explicit BucketName) and 20261227T070430Z-s3-sagemaker-a-cloudformation-stack-of-aws-s3.md (an unnamed bucket plus a named IAM role, s3__sagemaker heading).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 165/172 checks passed (95.9%), 7 mismatched. The service cloudformation__s3__s3tables scored 0/1 with this one failure.

Expected (AWS): DescribeStacks(StackName=<control stack id>).Stacks[0].StackStatus == "CREATE_COMPLETE", with Outputs DestinationArn (Ref of the AWS::S3Tables::TableBucket) equal to the ARN ListTableBuckets reports for it and SourceRef (Ref of the AWS::S3::Bucket) equal to the declared bucket name, the bucket listed by ListBuckets and GetBucketTagging reporting the declared metadata-source tag.

Actual (emulator):
  File "check_cloudformation__s3__s3tables_deploy_bucket_v1_metadata_table_configuration_refused_and_rolled_back.py", line 242, in run
    assert status == "CREATE_COMPLETE", (
  AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Destination', 'CREATE_COMPLETE'), ('Source', 'CREATE_FAILED'), ('Source', 'DELETE_COMPLETE'), ('Destination', 'DELETE_COMPLETE'), ('sim2real-v1meta-dest-2f1c6decb0d7', 'ROLLBACK_COMPLETE')]

The stack name and the generated bucket/table-bucket names in that line are per-run values and are not part of the requirement; the requirements are the terminal StackStatus CREATE_COMPLETE and a CREATE_COMPLETE ResourceStatus row for the AWS::S3::Bucket resource.

The template the control stack deploys (both resources tagged alike):
  Resources.Destination = {"Type": "AWS::S3Tables::TableBucket", "Properties": {"TableBucketName": "<unique>"}}
  Resources.Source     = {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case>", "Tags": [{"Key": "metadata-source", "Value": "<that bucket name>"}]}}

Code the hypothesis points at, in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs: line 2626 `pub(super) async fn create_bucket` (CreateBucket, with CreateBucketConfiguration.location_constraint set whenever region != DEFAULT_REGION, line 2636), the follow-up `configure_bucket` and the propagated-tag `put_bucket_tagging` it makes, and the discard path that deletes the bucket again when any of those is refused. The per-type arm is reached from services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (`provisioner_for`, S3_BUCKET at line 617), driven by src/state/provisioning.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back.
2. Or, directly: CreateStack(StackName=<unique>, Tags=[{Key: sim2real, Value: <stack name>}], TemplateBody = JSON with Resources = {"Destination": {"Type": "AWS::S3Tables::TableBucket", "Properties": {"TableBucketName": "<unique>"}}, "Source": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case, <=63 chars>", "Tags": [{"Key": "metadata-source", "Value": "<that bucket name>"}]}}} and Outputs {"DestinationArn": {"Value": {"Ref": "Destination"}}, "SourceRef": {"Value": {"Ref": "Source"}}}.
3. Poll DescribeStacks(StackName=<StackId>) every 2 s until the StackStatus is terminal.
4. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE, with ('Source', 'CREATE_FAILED') in DescribeStackEvents while ('Destination', 'CREATE_COMPLETE') succeeded. Read that CREATE_FAILED row's ResourceStatusReason to see the S3 refusal the provisioner recorded.
5. The requirement: the Source resource reaches CREATE_COMPLETE, the stack reaches CREATE_COMPLETE, Ref Source equals the declared bucket name, ListBuckets(Prefix=<bucket>) lists it and GetBucketTagging reports metadata-source=<bucket>. Only then is the negative class under test reachable: a second stack re-declaring that bucket with MetadataTableConfiguration.S3TablesDestination = {TableBucketArn: <the customer table bucket ARN>, TableName: object_journal} must settle ROLLBACK_COMPLETE with NO VALIDATION_ERROR OperationEvents and a CREATE_FAILED ResourceStatusReason of the handler form 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)', leaving no bucket under that name (HeadBucket -> 404 "Not Found") and no namespace or table in the table bucket.
