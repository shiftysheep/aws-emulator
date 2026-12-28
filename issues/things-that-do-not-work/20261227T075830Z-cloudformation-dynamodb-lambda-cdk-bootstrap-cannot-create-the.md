Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dynamodb__lambda.cdk-custom-resource-provider-waits-for-iscomplete cloudformation__dynamodb__lambda.cdk-nested-stack-output-feeds-a-parent-function-that-writes-the-nested-table
Issue-Key: cloudformation__dynamodb__lambda.cdk-custom-resource-provider-waits-for-iscomplete|_bootstrap#14|AssertionError|assert result.returncode == 0, (
Issue-Key: cloudformation__dynamodb__lambda.cdk-nested-stack-output-feeds-a-parent-function-that-writes-the-nested-table|run#16|AssertionError|assert rc == 0, f"`cdk deploy` exited {rc}; output tail {out[-800:]!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# cloudformation__dynamodb__lambda: `cdk bootstrap` cannot create the toolkit StagingBucket and `cdk deploy`'s CreateChangeSet is refused — both answer S3 'authorization header is malformed; expecting us-east-1' (2 causes)

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes under the suite's `### cloudformation__dynamodb__lambda` heading, grounded in the two failing checks in trace_ids that the replay marked neither ALREADY FILED nor OWNED (the heading's other three failures are OWNED by 20261130T144759Z-cloudformation-dynamodb-lambda-cloudformation-iam-21-further-cdk-checks-none-carried.md). Both causes must be closed before this issue is submitted.

=== Cause 1 of 2: the CDK toolkit stack's AWS::S3::Bucket StagingBucket cannot be created — the handler's own S3 calls are answered AuthorizationHeaderMalformed, so `cdk bootstrap` exits 1 ===
AWS: `cdk bootstrap` deploys the toolkit stack (CDKToolkit), whose StagingBucket is an AWS::S3::Bucket; it reaches CREATE_COMPLETE/UPDATE_COMPLETE and the CLI exits 0. S3 serves 400 AuthorizationHeaderMalformed with message "The authorization header is malformed; the region '<signed region>' is wrong; expecting '<bucket region>'" ONLY when the SigV4 credential-scope Region of the request differs from the Region the addressed bucket is in; the two Region names are values and the rest of the sentence is fixed text. Smithy (cloudformation): DescribeStacks -> Stack$StackStatus; resource-type properties are not Smithy members, so the provisioning itself is recorded behavior only.
Emulator: the StagingBucket resource fails with 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ..." (HandlerErrorCode: InvalidRequest)', the CDK reports deploymentErrorCode 'S3Bucket:InvalidRequest' and `cdk bootstrap` exits 1. Note the handler DID create a bucket and then could not address it again — so the Region the emulator attributes to a bucket it just created is not the Region of the request that created it. Request/extended-request ids and the toolkit stack name are per-run values.
Why: nothing CDK-based can be deployed: without a toolkit stack there is no asset staging, so no `cdk deploy` of any app is reachable, and the custom-resource provider framework behaviour this check exists to grade (isComplete polling) is never exercised.
Traces (check ids): cloudformation__dynamodb__lambda.cdk-custom-resource-provider-waits-for-iscomplete.

=== Cause 2 of 2: `cdk deploy`'s CreateChangeSet against a published template in the staging bucket is refused with ValidationError 'S3 error: The authorization header is malformed; the region ... is wrong; expecting us-east-1' ===
AWS: after the CLI publishes the stack and nested-stack templates to the staging bucket, CreateChangeSet with that TemplateURL reads the object and returns the change-set id. Smithy (cloudformation): CreateChangeSet.TemplateURL @length 1..5120 -> CreateChangeSetOutput{Id, StackId}; the refusal class here is the query-protocol common error ValidationError (HTTP 400, <ErrorResponse><Error><Type>Sender</Type><Code>ValidationError</Code>).
Emulator: immediately after 'success: Published <stack> Template', the CLI's 'creating CloudFormation changeset...' step is answered "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html" and `cdk deploy` exits 1 — the very objects the emulator accepted on upload cannot be read back by CloudFormation. Fixed text is the sentence apart from the two Region names, which are values (the request's signing Region and the Region the emulator believes the bucket is in).
Why: a CDK app whose assets uploaded successfully still cannot be deployed, so nested-stack outputs, cross-stack Fn::ImportValue wiring and the Lambda that writes the nested table are all unreachable.
Traces (check ids): cloudformation__dynamodb__lambda.cdk-nested-stack-output-feeds-a-parent-function-that-writes-the-nested-table.

Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the CloudFormation TemplateURL retrieval path — the Region each resolves and signs for — or equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through the Region's own endpoint. A bucket the emulator itself created must be addressable with the same credential scope that created it.

No open issue covers these: 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md reports the same sentence on the Service Catalog provisioning plane and carries neither replay key; the CDK-bootstrap issues already filed for other headings (e.g. 20261130T123411Z-cloudformation-iam-2-causes-the-aws-managed-policy.md, 20261130T143536Z-cloudformation-dynamodb-lambda-sqs-cdk-bootstrap-fails-at.md) name different causes and do not carry these two check ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); the `### cloudformation__dynamodb__lambda` heading scored 5/11 with 5 failures, of which these two are net-new.

Cause 1 — cdk-custom-resource-provider-waits-for-iscomplete [mismatch]: AssertionError: `cdk bootstrap` for qualifier 'q91733a1fb' exited 1, expected 0. Output tail: "... deploymentErrorCode: 'S3Bucket:InvalidRequest' } Resource updates failed: sim2real-cdktk-0b88403b1dc2/StagingBucket (AWS::S3::Bucket StagingBucket) Resource handler returned message: \"The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: A1CE9D32FB7FAFDB, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' ...\" (RequestToken: 46cdf762-..., HandlerErrorCode: InvalidRequest)". Expected: exit 0 with the toolkit stack CREATE_COMPLETE.

Cause 2 — cdk-nested-stack-output-feeds-a-parent-function-that-writes-the-nested-table [mismatch]: AssertionError: `cdk deploy` exited 1; output tail "...: success: Published Data Nested Stack Template (<acct>-us-west-2-b77b4a94)\n...: success: Published <stack> Template (<acct>-us-west-2-adb2a4e0)\n...: creating CloudFormation changeset...\nS3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html". Expected: rc 0 and a deployed stack whose parent function writes the nested stack's table.

Qualifiers, stack names, request ids and asset hashes above are per-run values; the requirement is that the bootstrap bucket is created and that CreateChangeSet reads a template the emulator just stored.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running exactly the two check ids in trace_ids.
2. Cause 1: run `cdk bootstrap --qualifier <q> --toolkit-stack-name <name> aws://<account>/us-west-2` against the emulator. It must exit 0; the emulator fails the StagingBucket resource. Then CreateStack with just {"Resources":{"B":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} and read DescribeStackEvents' ResourceStatusReason for logical id B to see the same AuthorizationHeaderMalformed text.
3. Cause 2: with a bootstrapped (or manually created) staging bucket in us-west-2, PutObject a template into it, then CreateChangeSet(StackName=<n>, ChangeSetName=<c>, ChangeSetType=CREATE, TemplateURL=<that object's URL>). AWS returns Id/StackId; the emulator answers HTTP 400 ValidationError "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'...".
4. Equivalently, `cdk deploy` the nested-stack app and confirm it gets past 'creating CloudFormation changeset...'.
