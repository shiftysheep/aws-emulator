Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appintegrations__cloudformation__kms__s3.deploy-appintegrations-data-integration-with-kms-and-s3-round-trip-and-delete appintegrations__cloudformation__kms__s3.deploy-appintegrations-data-integration-source-uri-bucket-prefix-rejected
Issue-Key: appintegrations__cloudformation__kms__s3.deploy-appintegrations-data-integration-with-kms-and-s3-round-trip-and-delete|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: appintegrations__cloudformation__kms__s3.deploy-appintegrations-data-integration-source-uri-bucket-prefix-rejected|failed_reason#15|AssertionError|assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.appintegrations#AmazonAppIntegrationService com.amazonaws.cloudformation#CloudFormation com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: 950c744759884d531fedc428da4d427cc07697e8

# appintegrations__cloudformation__kms__s3: the DataIntegration stack rolls back because its AWS::S3::Bucket is CREATE_FAILED, so the SourceURI rejection and the round trip are both unreachable

> _Note: this issue was identified against the code base at commit `950c744759884d531fedc428da4d427cc07697e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new root cause under this service heading, reached by two checks.

Cause 1 of 1 — a CloudFormation stack holding an AWS::KMS::Key, an AWS::S3::Bucket and an AWS::AppIntegrations::DataIntegration cannot be created: the bucket resource is answered CREATE_FAILED and the stack rolls back. Failing checks: appintegrations__cloudformation__kms__s3.deploy-appintegrations-data-integration-with-kms-and-s3-round-trip-and-delete, appintegrations__cloudformation__kms__s3.deploy-appintegrations-data-integration-source-uri-bucket-prefix-rejected.
AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; the resource reaches CREATE_COMPLETE and the dependent AWS::AppIntegrations::DataIntegration (DependsOn DiBucket, DiKey) is then attempted, so the stack reaches CREATE_COMPLETE for a bucket-only SourceURI, and for a SourceURI carrying a bucket prefix the DataIntegration resource itself is the one answered CREATE_FAILED, with the handler reason 'Resource handler returned message: "Failed to create DataIntegration with name: <name>. Source S3 only supports bucket name. SourceURI: S3://<bucket>/prefix includes a bucket prefix. (Service: AppIntegrations, Status Code: 400, Request ID: <id>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — fixed text with the name, bucket and SourceURI taken from the request. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket PUT /{Bucket} models only BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409).
Emulator: resource DiBucket is CREATE_FAILED and the stack ends ROLLBACK_COMPLETE with the event sequence [('DiKey','CREATE_COMPLETE'), ('DiBucket','CREATE_FAILED'), ('DiBucket','DELETE_COMPLETE'), ('DiKey','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')]; in the rejection twin the stack likewise rolls back before the DataIntegration is ever attempted, so DescribeStackEvents carries no CREATE_FAILED row for logical id 'Di' at all (the check reads []). Hypothesis: this is the same CloudFormation→S3 signing-region mismatch already filed as 20261227T092052Z-codecommit-codepipeline-glue-iam-lambda-the-refarch-glue.md (ArtifactBucket CREATE_FAILED wrapping S3 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'"); that issue is filed under another service heading and does not carry these checks' replay keys.
Why: no AppIntegrations estate can be deployed through CloudFormation — a client gets a rolled-back stack for a perfectly valid template, and the one negative class the service owns (an S3 SourceURI with a bucket prefix must be refused by the DataIntegration handler with HandlerErrorCode InvalidRequest) is never exercised, so a caller cannot tell a template error from an emulator error.
Fix: the CloudFormation AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves, so the bucket reaches CREATE_COMPLETE and the DataIntegration handler is reached.
Traces: both checks above.

## Evidence
Expected (AWS): round-trip check — stack status CREATE_COMPLETE, outputs DiId/DiArn/KeyArn, GetDataIntegration reporting SourceURI 'S3://<bucket>' and KmsKey the stack's key ARN. Rejection check — stack ROLLBACK_COMPLETE with exactly one CREATE_FAILED row for logical id 'Di' whose handler reason is the InvalidRequest message quoted above.
Actual (emulator):
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('DiKey', 'CREATE_COMPLETE'), ('DiBucket', 'CREATE_FAILED'), ('DiBucket', 'DELETE_COMPLETE'), ('DiKey', 'DELETE_COMPLETE'), ('sim2real-appint-di-stack-<id>', 'ROLLBACK_COMPLETE')]
  AssertionError: expected one CREATE_FAILED row for Di, got []
The stack and bucket names and request ids above are per-run values; the requirement is that DiBucket reaches CREATE_COMPLETE and that the only CREATE_FAILED resource in the rejection stack is 'Di'.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with a template holding AWS::KMS::Key 'DiKey', AWS::S3::Bucket 'DiBucket' (explicit BucketName + Tags) and AWS::AppIntegrations::DataIntegration 'Di' (Name, KmsKey = GetAtt DiKey.Arn, SourceURI = Sub 'S3://${DiBucket}', DependsOn DiBucket/DiKey).
3. Poll DescribeStacks: the stack reaches ROLLBACK_COMPLETE; DescribeStackEvents shows DiBucket CREATE_FAILED and DiKey rolled back, and no event for Di.
4. Repeat with SourceURI = Sub 'S3://${DiBucket}/prefix': the stack again rolls back on DiBucket, so the DataIntegration handler never refuses the prefixed SourceURI.
5. Call S3 CreateBucket directly with the same session and region: it succeeds.
