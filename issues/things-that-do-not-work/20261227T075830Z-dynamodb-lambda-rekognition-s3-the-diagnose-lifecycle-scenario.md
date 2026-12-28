Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle
Issue-Key: dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.rekognition#RekognitionService com.amazonaws.s3#AmazonS3
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# dynamodb__lambda__rekognition__s3: the diagnose-lifecycle scenario stops in its first phase — the stack holding an AWS::S3::Bucket reaches ROLLBACK_COMPLETE instead of CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite's `### dynamodb__lambda__rekognition__s3` heading, grounded in the single failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: the scenario's deploy phase cannot stand up its estate — the CloudFormation stack carrying the image bucket (AWS::S3::Bucket) plus the Rekognition-invoking Lambda and the DynamoDB table settles at ROLLBACK_COMPLETE.
AWS: CreateStack provisions all resources and DescribeStacks reports StackStatus 'CREATE_COMPLETE', after which the remaining five phases (pre_invoke, solve, post_invoke, cleanup, destroy) run. Smithy (cloudformation): CreateStack -> StackId; DescribeStacks -> Stack$StackStatus (enum StackStatus, CREATE_COMPLETE). AWS::S3::Bucket's properties are CloudFormation resource properties, not Smithy members, so the provisioning is recorded behavior only.
Emulator: the stack reaches 'ROLLBACK_COMPLETE' and the scenario aborts at phase 1 of 6. The same emulator build quotes the AWS::S3::Bucket handler's own reason verbatim under a sibling heading — 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)' — the handler's S3 calls are refused by a credential-scope Region gate expecting us-east-1. AWS serves AuthorizationHeaderMalformed (HTTP 400) only when the request's signed Region differs from the addressed bucket's Region; the two Region names in that message are values, the rest is fixed text. This check's assertion captures only the terminal StackStatus (its own message says to read the stack events for the failing resource), so re-read DescribeStackEvents' ResourceStatusReason for the bucket row to confirm.
Why: the whole re-upload/stale-label lifecycle the scenario grades — Rekognition labels for a re-uploaded object, the table rows the Lambda writes, and the destroy phase — is unreachable; a client deploying an image-processing estate through CloudFormation gets a rollback for a template AWS accepts.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region it resolves/signs for when calling S3, or equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through the Region's own endpoint.
Traces (check ids): dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle.

No open issue covers this heading's failure: 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md is the no-Properties bucket cause and carries a different replay key.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); the `### dynamodb__lambda__rekognition__s3` heading scored 18/19 with this one failure.

dynamodb__lambda__rekognition__s3.e2e-diagnose-rekognition-reupload-stale-lifecycle [mismatch]: AssertionError: [phase 1/6 deploy] stack sim2real-scn-rekstack-4b564f6a20a6 reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE — read its stack events for the resource that failed. Expected: CREATE_COMPLETE and the remaining five phases executing. The stack name is a per-run value.

Corroborating handler reason from the same build (cloudformation__dynamodb__lambda heading): 'Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. CreateStack with the scenario's template (image AWS::S3::Bucket + AWS::IAM::Role + AWS::Lambda::Function + AWS::DynamoDB::Table) and poll DescribeStacks until terminal — AWS reaches CREATE_COMPLETE, the emulator settles at ROLLBACK_COMPLETE.
3. DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row for the bucket's logical id; its ResourceStatusReason is the S3 refusal the handler relayed.
4. Minimal repro: CreateStack with {"Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} in a non-us-east-1 Region — it must reach CREATE_COMPLETE.
