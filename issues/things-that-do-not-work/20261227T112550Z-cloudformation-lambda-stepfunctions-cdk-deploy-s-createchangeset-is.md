Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__stepfunctions.cdk-provider-framework-is-complete-error-fails-the-resource-and-rolls-back cloudformation__lambda__stepfunctions.cdk-provider-framework-is-complete-waiter-holds-create-until-complete
Issue-Key: cloudformation__lambda__stepfunctions|DescribeStacks|ValidationError
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 69e137ad8296741ecd0a9c9447070408db167b73

# cloudformation__lambda__stepfunctions: `cdk deploy`'s CreateChangeSet is refused with "S3 error: The authorization header is malformed; the region '<request region>' is wrong; expecting 'us-east-1'", so no custom-resource stack is ever created

> _Note: this issue was identified against the code base at commit `69e137ad8296741ecd0a9c9447070408db167b73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
One net-new root cause under the suite heading `### cloudformation__lambda__stepfunctions`, grounded in the two failing checks in trace_ids, neither of which the replay marked ALREADY FILED or OWNED.

=== Cause 1 of 1: CreateChangeSet resolves the uploaded template through an S3 client whose credential scope is checked against us-east-1, so every change set created from an asset bucket in the caller's own Region is refused and `cdk deploy` leaves no stack at all ===
AWS: CreateChangeSet reads the template named by TemplateURL with the caller's own credentials and answers with Id (pattern ^arn:[-a-zA-Z0-9:/]*$) and StackId; the stack then proceeds to CREATE_COMPLETE (or, for a failing custom resource, to ROLLBACK_COMPLETE with the resource's own CREATE_FAILED reason). Smithy: CreateChangeSet's modeled errors are only AlreadyExistsException, InsufficientCapabilitiesException and LimitExceededException, so a template-resolution failure surfaces as the awsQuery common error ValidationError, HTTP 400. S3's AuthorizationHeaderMalformed (HTTP 400, message "The authorization header is malformed; the region '<signed region>' is wrong; expecting '<bucket region>'" — the sentence is fixed text and the two Region names are the only values) is served ONLY when the SigV4 credential-scope Region of the request differs from the Region the addressed bucket actually lives in; a bucket created in, and addressed from, the request's own Region never produces it.
Emulator: after the CDK app has successfully published both the Lambda asset and the template into the asset bucket under the very same credential scope, the `creating CloudFormation changeset...` step is refused with "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html" (HTTP 400, ValidationError). 'us-west-2' is the request's Region and 'us-east-1' is the Region the emulator believes the bucket is in; both are per-run/per-config values, the rest of the sentence is the fixed text. `cdk deploy` exits 1 and the stack does not exist at all, so the subsequent DescribeStacks answers ValidationError "Stack with id <name> does not exist" instead of CREATE_COMPLETE / ROLLBACK_COMPLETE. Hypothesis: CloudFormation's internal S3 client, or the S3 SigV4 credential-scope check answering it, resolves every bucket's Region as us-east-1 regardless of the LocationConstraint it was created with.
Why: nothing can be deployed through the normal `cdk deploy` / `aws cloudformation deploy` path, which always stages the template in S3 and then calls CreateChangeSet. A client sees a signing-error sentence from S3 where AWS would have returned a change-set ARN, and no stack, no stack events and no custom-resource lifecycle (the Provider framework's isComplete waiter, its Step Functions waiter state machine and the rollback of the sibling resource) is exercised at all.
Fix: the CloudFormation crate's TemplateURL retrieval path used by the CreateChangeSet handler — the Region it resolves for the bucket and signs the GetObject with — or, equivalently, the S3 crate's SigV4 credential-scope Region check that insists on us-east-1 for a bucket created with LocationConstraint = the request Region.
Traces (check ids): cloudformation__lambda__stepfunctions.cdk-provider-framework-is-complete-waiter-holds-create-until-complete (happy path, expected CREATE_COMPLETE) and cloudformation__lambda__stepfunctions.cdk-provider-framework-is-complete-error-fails-the-resource-and-rolls-back (expected ROLLBACK_COMPLETE).

No open issue carries these replay keys. The same Region gate is reported elsewhere under other headings and with disjoint check ids: 20261227T092406Z-cloudformation-iam-s3-createchangeset-with-a-templateurl-in.md, 20261227T075830Z-cloudformation-dynamodb-lambda-cdk-bootstrap-cannot-create-the.md and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1580/1650 passed (95.8%). The `### cloudformation__lambda__stepfunctions` heading scored 1/7 with 4 reported failures; the other two are OWNED by 20261130T143800Z-cloudformation-lambda-stepfunctions-cdk-bootstrap-cannot-complete-for-the-cdk-lambda.md and are excluded.

- cdk-provider-framework-is-complete-waiter-holds-create-until-complete [mismatch]: AssertionError: `cdk deploy` exited 1 and left no stack '<stack>' (An error occurred (ValidationError) when calling the DescribeStacks operation: Stack with id <stack> does not exist); output tail: "... success: Published <stack> Template (...)\n... success: Published Provider/framework-onEvent/Code (...)\n<stack>: creating CloudFormation changeset...\nS3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html". Expected: StackStatus CREATE_COMPLETE, Outputs OkStarted/OkDone merged from onEvent and isComplete, and the resource's CREATE_COMPLETE timestamp at least 15 s after onEvent started.
- cdk-provider-framework-is-complete-error-fails-the-resource-and-rolls-back [mismatch]: identical refusal at the same `creating CloudFormation changeset...` step; expected StackStatus ROLLBACK_COMPLETE with the sibling resource showing CREATE_COMPLETE then DELETE_COMPLETE and the failing resource a CREATE_FAILED reason.
- Both asset publishes to the same bucket, in the same Region, under the same credentials, succeeded immediately before the refusal, so the object exists and the signing Region is the caller's. Stack names, bucket names and request ids are per-run values; the requirement is the status/code/message class.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check ids in trace_ids.
2. With Region = us-west-2, create an asset bucket (CreateBucket with CreateBucketConfiguration.LocationConstraint='us-west-2') and let the CDK app publish its Lambda asset and template into it — these PutObject calls succeed.
3. Call CreateChangeSet(StackName=<new name>, ChangeSetName=<n>, ChangeSetType='CREATE', TemplateURL=https://<bucket>.s3.us-west-2.amazonaws.com/<published template key>) as the same caller.
4. AWS answers 200 with Id and StackId and the stack proceeds; the emulator answers HTTP 400 ValidationError "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'..." and never creates the stack, so DescribeStacks answers "Stack with id <name> does not exist".
