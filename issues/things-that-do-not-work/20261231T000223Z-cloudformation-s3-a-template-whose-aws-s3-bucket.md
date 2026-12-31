Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.cfn-s3-bucket-cors-allowed-methods-duplicate-rejected
Issue-Key: cloudformation__s3.cfn-s3-bucket-cors-allowed-methods-duplicate-rejected|run#18|AssertionError|assert status == "ROLLBACK_COMPLETE", f"duplicate method: expected ROLLBACK_COMPLETE, got {status!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# cloudformation__s3: a template whose AWS::S3::Bucket CorsConfiguration lists the same AllowedMethods entry twice is provisioned CREATE_COMPLETE instead of failing the uniqueItems pre-provisioning check

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation does not apply the resource schema's uniqueItems constraint to AWS::S3::Bucket CorsConfiguration/CorsRules/*/AllowedMethods, so a stack declaring a duplicate method deploys the bucket instead of rolling back before provisioning.

AWS: recorded behavior only (this is a CloudFormation resource-schema check, not an S3 API shape). A CreateStack whose AWS::S3::Bucket declares `CorsRules: [{AllowedMethods: ['GET','GET'], AllowedOrigins: ['*']}]` fails CloudFormation's pre-provisioning schema validation: the stack reaches terminal status `ROLLBACK_COMPLETE`, DescribeEvents reports exactly one VALIDATION_ERROR operation event for the logical id with ValidationStatusReason `#/CorsConfiguration/CorsRules/0/AllowedMethods: array items are not unique` and ValidationPath `/Resources/<logical id>/Properties/CorsConfiguration/CorsRules/0/AllowedMethods`, ListStackResources lists NO resources (the stack was refused before anything was provisioned), and HeadBucket on the declared bucket name answers 404 `Not Found`. Fixed text of the reason: `: array items are not unique`; its variable part is the JSON pointer to the offending array, built from the template; the ValidationPath's variable part is the logical resource id. The positive control in the same check — two distinct methods — deploys CREATE_COMPLETE and the rule reads back whole from GetBucketCors.

Emulator: the duplicate-method stack reaches terminal status `CREATE_COMPLETE`; the bucket is created and no VALIDATION_ERROR event is emitted.

Why: a client that relies on CloudFormation to reject an invalid template before touching any resource gets a provisioned bucket carrying a CORS rule the service schema forbids, and no validation event to diagnose it; a stack that should have been rolled back is reported as a successful deployment, so a deploy pipeline gated on stack status proceeds on an invalid estate.

Fix: CloudFormation's pre-provisioning resource-schema validation for AWS::S3::Bucket (the uniqueItems constraint on CorsRules.AllowedMethods) and the VALIDATION_ERROR operation-event emission that accompanies the resulting rollback.

Traces: cloudformation__s3.cfn-s3-bucket-cors-allowed-methods-duplicate-rejected.

## Evidence
AssertionError at check line 117: "duplicate method: expected ROLLBACK_COMPLETE, got 'CREATE_COMPLETE'".
The check first proves the control path works (two distinct methods -> CREATE_COMPLETE, GetBucketCors reads back [(['GET','PUT'], ['*'])]), then submits the identical template with AllowedMethods ['GET','GET'] and polls DescribeStacks to a terminal status.
Expected terminal status: ROLLBACK_COMPLETE, with DescribeEvents VALIDATION_ERROR == [(<logical id>, '#/CorsConfiguration/CorsRules/0/AllowedMethods: array items are not unique', '/Resources/<logical id>/Properties/CorsConfiguration/CorsRules/0/AllowedMethods')], ListStackResources == [], HeadBucket == (404, 'Not Found').
Actual: CREATE_COMPLETE.

## Steps to Reproduce
1. cloudformation.create_stack with TemplateBody {"Resources": {"B": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name>, "CorsConfiguration": {"CorsRules": [{"AllowedMethods": ["GET", "GET"], "AllowedOrigins": ["*"]}]}}}}}.
2. Poll DescribeStacks until the stack status is terminal.
Expected: ROLLBACK_COMPLETE, one VALIDATION_ERROR event naming '#/CorsConfiguration/CorsRules/0/AllowedMethods: array items are not unique', no stack resources, and HeadBucket 404 for the declared bucket name.
Actual: CREATE_COMPLETE with the bucket created.
