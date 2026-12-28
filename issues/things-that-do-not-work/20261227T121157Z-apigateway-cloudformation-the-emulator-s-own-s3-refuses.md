Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-sam-api-definition-body-aws-include-expands-into-rest-api apigateway__cloudformation.sam-api-include-of-absent-s3-key-change-set-execute-rejected apigateway__cloudformation.deploy-cdk-restapi-request-validator-model-rejects-invalid-body-test-invoke
Issue-Key: apigateway__cloudformation.deploy-sam-api-definition-body-aws-include-expands-into-rest-api|run#20|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set {cs['Status']!r}: {cs.get('StatusReason')!r}"
Issue-Key: apigateway__cloudformation.sam-api-include-of-absent-s3-key-change-set-execute-rejected|run#12|AssertionError|assert (good["Status"], good["ExecutionStatus"]) == ("CREATE_COMPLETE", "AVAILABLE"), (
Issue-Key: apigateway__cloudformation.deploy-cdk-restapi-request-validator-model-rejects-invalid-body-test-invoke|_run_cli#12|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# apigateway__cloudformation: the emulator's own S3 refuses us-west-2-signed reads with AuthorizationHeaderMalformed, so AWS::Include transforms fail and `cdk bootstrap` cannot create its staging bucket (2 causes)

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
2 net-new root causes in this service.

Cause 1 of 2: an AWS::Include transform whose Location is an S3 object in the caller's own Region fails the change set.
AWS: S3 authorizes a SigV4 request when the Credential scope Region matches the Region of the bucket the request addresses. A bucket created in us-west-2 is read with us-west-2-scoped signatures and answers 200. AWS returns `AuthorizationHeaderMalformed` (HTTP 400, message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text with the signed Region and the bucket's Region taken from the request and from the bucket's stored location) ONLY when those two differ. Smithy: s3 CreateBucket carries no us-east-1-only constraint; CreateBucketConfiguration.LocationConstraint defaults the bucket to the endpoint Region. For a present object AWS::Include expands it, and for an absent key CloudFormation words the change-set StatusReason "Transform AWS::Include failed with: S3 key [<key>] could not be read: NoSuchKey." (recorded behavior only for the handler wrapping).
Emulator: every S3 read CloudFormation makes for the transform is refused and the change set settles FAILED/UNAVAILABLE with StatusReason "Transform AWS::Include failed with: S3 key [<key>] could not be read: AuthorizationHeaderMalformed." — both for an object that EXISTS (deploy-sam-api-definition-body-aws-include-expands-into-rest-api) and for one that does not, so the negative check cannot tell the two apart.
Why: no SAM/CFN template in any Region other than us-east-1 can use AWS::Include, and a client cannot distinguish "key missing" from "signature wrong" because both answer the same reason.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, and the S3 client CloudFormation's AWS::Include transform uses.
Traces: apigateway__cloudformation.deploy-sam-api-definition-body-aws-include-expands-into-rest-api, apigateway__cloudformation.sam-api-include-of-absent-s3-key-change-set-execute-rejected

Cause 2 of 2: `cdk bootstrap` cannot stand up the toolkit stack, so every CDK-based check in this service never starts.
AWS: `cdk bootstrap` creates the toolkit stack whose StagingBucket is an AWS::S3::Bucket; in a real account it reaches CREATE_COMPLETE and the CLI exits 0.
Emulator: the StagingBucket resource ends CREATE_FAILED with HandlerErrorCode InvalidRequest and the handler message "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ...", the bootstrap stack rolls back and `cdk bootstrap` exits 1 with deploymentErrorCode 'S3Bucket:InvalidRequest'.
Why: no CDK application can be deployed against the emulator outside us-east-1, so the whole CDK surface of this service is unreachable.
Fix: the same S3 Region gate, reached through the AWS::S3::Bucket resource handler.
Traces: apigateway__cloudformation.deploy-cdk-restapi-request-validator-model-rejects-invalid-body-test-invoke

Related open issues describe the same S3 Region gate for other services (e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T092406Z-cloudformation-iam-s3-createchangeset-with-a-templateurl-in.md); none of them carries these checks' replay keys.

## Evidence
deploy-sam-api-definition-body-aws-include-expands-into-rest-api:
  expected: change set CREATE_COMPLETE (object openapi.yml exists and is expanded)
  actual:   AssertionError: change set 'FAILED': 'Transform AWS::Include failed with: S3 key [openapi.yml] could not be read: AuthorizationHeaderMalformed.'

sam-api-include-of-absent-s3-key-change-set-execute-rejected:
  expected: the control (key present.yml present) change set CREATE_COMPLETE/AVAILABLE
  actual:   AssertionError: control change set 'FAILED'/'UNAVAILABLE': 'Transform AWS::Include failed with: S3 key [present.yml] could not be read: AuthorizationHeaderMalformed.'

deploy-cdk-restapi-request-validator-model-rejects-invalid-body-test-invoke:
  expected: `cdk bootstrap` exits 0
  actual:   exits 1; StagingBucket (AWS::S3::Bucket) CREATE_FAILED — 'The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400)' (HandlerErrorCode: InvalidRequest), deploymentErrorCode 'S3Bucket:InvalidRequest'

## Steps to Reproduce
1. Point an SDK client at the emulator with region us-west-2.
2. s3:CreateBucket a bucket (no LocationConstraint), PutObject an OpenAPI document into it.
3. CreateChangeSet on a template whose AWS::ApiGateway::RestApi Body is {"Fn::Transform": {"Name": "AWS::Include", "Parameters": {"Location": "s3://<bucket>/openapi.yml"}}} with CAPABILITY_AUTO_EXPAND.
4. DescribeChangeSet: Status is FAILED with the AuthorizationHeaderMalformed reason instead of CREATE_COMPLETE.
5. Separately run `cdk bootstrap aws://<account>/us-west-2`: it exits 1 on the StagingBucket.
