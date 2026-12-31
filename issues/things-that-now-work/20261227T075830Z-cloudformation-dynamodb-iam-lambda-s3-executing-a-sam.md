Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dynamodb__iam__lambda__s3.sam-policies-shorthand-expansion-deny-probed
Issue-Key: cloudformation__dynamodb__iam__lambda__s3.sam-policies-shorthand-expansion-deny-probed|_execute_change_set#22|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack_name} ended in {status!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# cloudformation__dynamodb__iam__lambda__s3: executing a SAM-transform change set rolls the stack back — the AWS::S3::Bucket in it never creates, so no synthesized SAM policy is ever probed

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteChangeSet

## Description
One net-new root cause under the suite's `### cloudformation__dynamodb__iam__lambda__s3` heading, grounded in the single failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: a stack whose transformed template carries an AWS::S3::Bucket alongside DynamoDB tables, Lambda functions and synthesized IAM roles settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
AWS: the SAM transform runs at change-set creation (it does here — the change set reaches CREATE_COMPLETE and already lists the expanded set Assets, Decoy, Items, Probe, ProbeRole, Streamer, StreamerDdb, StreamerRole), and ExecuteChangeSet then creates every one of those resources, the stack reaching DescribeStacks StackStatus 'CREATE_COMPLETE'. Smithy (cloudformation): ExecuteChangeSet -> ExecuteChangeSetOutput; DescribeStacks -> Stack$StackStatus (enum, CREATE_COMPLETE). Resource-type properties are not Smithy members, so the provisioning is recorded behavior only.
Emulator: the execution ends at StackStatus 'ROLLBACK_COMPLETE'. The only S3 resource in the transformed set is the assets bucket, and in the sibling headings the emulator quotes the AWS::S3::Bucket handler's own reason verbatim — 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)' — i.e. the handler's S3 calls are refused by a credential-scope Region gate that expects us-east-1. AWS serves AuthorizationHeaderMalformed only when the signed Region differs from the addressed bucket's Region; the two Region names in that sentence are values, the rest is fixed text. This check's assertion captures only the terminal StackStatus, so re-read DescribeStackEvents' ResourceStatusReason for the 'Assets' row to confirm.
Why: the whole point of the check — that SAM `Policies` shorthand expands into exactly the documents the templates define, proven by calls the synthesized roles may make and deny probes they must fail — is unreachable: no role, function or table exists after the rollback, so an over-broad `Action: "*"` expansion would pass unnoticed.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region it resolves/signs for when calling S3 (or the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through the Region's own endpoint), plus the rollback path that discards the rest of the transformed set with it.
Traces (check ids): cloudformation__dynamodb__iam__lambda__s3.sam-policies-shorthand-expansion-deny-probed.

No open issue covers this: 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md is a different bucket cause (a bucket declared with no Properties at all) and carries a different replay key; 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md reports the same S3 sentence on the Service Catalog plane.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); this heading scored 0/1.

cloudformation__dynamodb__iam__lambda__s3.sam-policies-shorthand-expansion-deny-probed [mismatch]: the change set was created and its expanded resource list asserted equal to ['Assets','Decoy','Items','Probe','ProbeRole','Streamer','StreamerDdb','StreamerRole'] (that assertion passed), then AssertionError: stack sim2real-xsvc-stk-f599e750677e ended in 'ROLLBACK_COMPLETE' at _execute_change_set, expected 'CREATE_COMPLETE'. The stack name is a per-run value.

Corroborating handler reason from the same emulator build under the cloudformation__dynamodb__lambda heading: 'Resource updates failed: <toolkit stack>/StagingBucket (AWS::S3::Bucket StagingBucket) Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. CreateChangeSet with the SAM template (Transform: AWS::Serverless-2016-10-31) carrying an AWS::S3::Bucket 'Assets', two AWS::Serverless::SimpleTable resources and two AWS::Serverless::Function resources with `Policies` shorthand; confirm the change set reaches CREATE_COMPLETE with the eight expanded logical ids.
3. ExecuteChangeSet and poll DescribeStacks until terminal — AWS reaches CREATE_COMPLETE; the emulator settles at ROLLBACK_COMPLETE.
4. DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row whose LogicalResourceId is 'Assets'; its ResourceStatusReason is the S3 refusal the bucket handler relayed.
5. Minimal repro independent of SAM: CreateStack with {"Resources":{"Assets":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} — it must reach CREATE_COMPLETE.
