Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__stepfunctions.cfn-state-machine-definition-s3-location-missing-key-rejected cloudformation__s3__stepfunctions.cfn-state-machine-definition-s3-location-substitutions-round-trip-and-execution
Issue-Key: cloudformation__s3__stepfunctions.cfn-state-machine-definition-s3-location-missing-key-rejected|run#23|AssertionError|assert got == _MISSING_KEY_REASON, (
Issue-Key: cloudformation__s3__stepfunctions.cfn-state-machine-definition-s3-location-substitutions-round-trip-and-execution|run#19|WaiterError|cfn.get_waiter("stack_create_complete").wait(
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 69e137ad8296741ecd0a9c9447070408db167b73

# cloudformation__s3__stepfunctions: AWS::StepFunctions::StateMachine's DefinitionS3Location read is refused with S3 "The authorization header is malformed; ... expecting 'us-east-1'" (400) instead of reading the object or answering NoSuchKey (404), so every S3-backed definition rolls the stack back with the wrong reason

> _Note: this issue was identified against the code base at commit `69e137ad8296741ecd0a9c9447070408db167b73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### cloudformation__s3__stepfunctions`, grounded in the two failing checks in trace_ids, neither of which the replay marked ALREADY FILED or OWNED. The heading scored 0/2.

=== Cause 1 of 1: the AWS::StepFunctions::StateMachine resource handler reads DefinitionS3Location through an S3 client whose credential scope is checked against us-east-1, so the object is never read and the real outcome (success, or S3's NoSuchKey) is displaced by a signing refusal ===
AWS: CloudFormation's Step Functions resource handler fetches the object named by DefinitionS3Location (Bucket/Key/Version) with the stack's credentials, applies DefinitionSubstitutions to the fetched text and creates the state machine, so the stack reaches CREATE_COMPLETE and the machine's definition reads back with the substitutions applied. When the key does not exist, the handler relays S3's own NoSuchKey verbatim as the resource's CREATE_FAILED ResourceStatusReason: `Resource handler returned message: "The specified key does not exist. (Service: S3, Status Code: 404, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: GeneralServiceException)` — "The specified key does not exist.", the Service/Status Code pair and the HandlerErrorCode are fixed text for this class; the ids, token and attempt count are per-run values. S3's AuthorizationHeaderMalformed (HTTP 400, "The authorization header is malformed; the region '<signed region>' is wrong; expecting '<bucket region>'") is served ONLY when the SigV4 credential-scope Region differs from the Region the addressed bucket lives in. Smithy: CreateStack's modeled errors are AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, so this outcome is carried by the stack's resource events, not by the CreateStack response.
Emulator: for a bucket the same check created and wrote into successfully in the request's own Region, the handler's read is refused with HTTP 400 and the resource's CREATE_FAILED reason becomes `Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)" (... HandlerErrorCode: GeneralServiceException)` — 'us-west-2' is the request Region and 'us-east-1' is the Region the emulator believes the bucket is in, both values; the surrounding sentence and the 400 are what diverge. The same refusal fires for a key that DOES exist, so the positive arm never creates the state machine and its stack ends in ROLLBACK_COMPLETE instead of CREATE_COMPLETE. Hypothesis: the resource handler's internal S3 client, or the S3 SigV4 credential-scope check answering it, resolves every bucket's Region as us-east-1 regardless of the LocationConstraint it was created with.
Why: a state machine definition held in S3 — the only way to exceed the inline DefinitionString limit, and the shape `aws cloudformation package` produces — can never be deployed; and a client reading the failure reason to tell "the key is missing" from anything else is handed a signing-error sentence with a 400 where AWS gives the key's 404.
Fix: the CloudFormation crate's AWS::StepFunctions::StateMachine resource handler, in the path that resolves and signs the DefinitionS3Location GetObject (the Region it resolves for the bucket) and in the way it relays an S3 refusal into ResourceStatusReason; equivalently the S3 crate's SigV4 credential-scope Region check that insists on us-east-1.
Traces (check ids): cloudformation__s3__stepfunctions.cfn-state-machine-definition-s3-location-missing-key-rejected (wrong reason/status on the negative arm) and cloudformation__s3__stepfunctions.cfn-state-machine-definition-s3-location-substitutions-round-trip-and-execution (the positive arm rolls back: Waiter StackCreateComplete matched ROLLBACK_COMPLETE).

No open issue carries these replay keys. The same Region gate is reported under other headings with disjoint check ids: 20261227T092406Z-cloudformation-iam-s3-createchangeset-with-a-templateurl-in.md and 20261227T075830Z-cloudformation-dynamodb-lambda-cdk-bootstrap-cannot-create-the.md.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1580/1650 passed (95.8%); `### cloudformation__s3__stepfunctions` scored 0/2.

- cfn-state-machine-definition-s3-location-missing-key-rejected [mismatch]: AssertionError: MyStateMachine's CREATE_FAILED reason: expected ('The specified key does not exist. (Service: S3, Status Code: 404, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)', 'GeneralServiceException'), got ("The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)", 'GeneralServiceException').
- cfn-state-machine-definition-s3-location-substitutions-round-trip-and-execution [error]: botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE" at least once — i.e. the stack whose DefinitionS3Location key DOES exist also fails, instead of reaching CREATE_COMPLETE with ${Greeting} substituted into the Pass state's Result and the execution returning that value.
- In both checks the bucket is created and the definition object written by the check itself, in the request's Region and under the same credentials, immediately before the stack create.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check ids in trace_ids.
2. With Region = us-west-2: CreateBucket (LocationConstraint='us-west-2') and PutObject a state machine definition JSON at <key>.
3. CreateStack with an AWS::StepFunctions::StateMachine whose DefinitionS3Location is {Bucket: <bucket>, Key: <key>} plus DefinitionSubstitutions. AWS reaches CREATE_COMPLETE and DescribeStateMachine returns the substituted definition; the emulator rolls the stack back.
4. Repeat step 3 with a Key that was never written. AWS's resource event reads `Resource handler returned message: "The specified key does not exist. (Service: S3, Status Code: 404, ...)" (... HandlerErrorCode: GeneralServiceException)`; the emulator reports the AuthorizationHeaderMalformed sentence with Status Code 400 instead.
