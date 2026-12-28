Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__s3.e2e-csv-to-tables-lifecycle
Issue-Key: dynamodb__s3.e2e-csv-to-tables-lifecycle|_poll#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.s3#AmazonS3
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# dynamodb__s3: the CSV-to-tables lifecycle never gets past its deploy phase — a stack of AWS::S3::Bucket + AWS::S3::BucketPolicy never reaches CREATE_COMPLETE and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite's `### dynamodb__s3` heading, grounded in the single failing check in trace_ids, which the replay marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: a stack whose resources are an AWS::S3::Bucket (BucketName from a template Parameter, BucketEncryption AES256, PublicAccessBlockConfiguration all true) and an AWS::S3::BucketPolicy on it never reaches CREATE_COMPLETE, so the scenario's first phase never finishes and the check is killed at the harness's 60 s budget with nothing graded.
AWS: CreateStack provisions the bucket and its bucket policy and DescribeStacks reports StackStatus 'CREATE_COMPLETE' within seconds; the stack's CsvBucketName output then carries the bucket name and GetBucketLocation on it returns LocationConstraint = the request's Region (the empty string only for us-east-1). Smithy (cloudformation): CreateStack.TemplateBody/Parameters -> StackId; DescribeStacks -> Stack$StackStatus (enum StackStatus, CREATE_COMPLETE) and Stack$Outputs. AWS::S3::Bucket/AWS::S3::BucketPolicy properties are CloudFormation resource properties, not Smithy members, so the provisioning is recorded behavior only.
Emulator: the deploy phase does not complete inside the check budget — the run is killed with 'Check timed out after 60.0s' while waiting for the stack to settle, so the estate is never produced and the remaining six phases (setup, pre_invoke, solve, post_invoke, cleanup, destroy) never run. Hypothesis, from the same emulator build: AWS::S3::Bucket resources in this build fail to create and their stacks settle at ROLLBACK_COMPLETE, whose handler reason is quoted verbatim in a sibling heading — 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)'; AWS serves that 400 AuthorizationHeaderMalformed only when the signed Region differs from the addressed bucket's Region (the two Region names are values, the rest of the sentence is fixed text). Either way the stack does not reach CREATE_COMPLETE within the budget.
Why: a client that deploys an encrypted, public-access-blocked CSV source bucket with an SSL-enforcing bucket policy — the single most ordinary CloudFormation S3 template — gets no terminal stack status it can act on, and every behaviour layered on the bucket (seeding CSV objects, the GetObject/table round trip, the reset idempotency and the stack destroy) is unreachable.
Fix: the AWS::S3::Bucket and AWS::S3::BucketPolicy resource handlers in the CloudFormation crate — the Region they resolve/sign for when calling S3 (or the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created through the Region's own endpoint) — and the stack engine's settling so a failed resource produces a terminal status promptly.
Traces (check ids): dynamodb__s3.e2e-csv-to-tables-lifecycle.

No open issue covers this: 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md is the no-Properties bucket cause and carries a different replay key.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 2710/2829 passed (95.8%); the `### dynamodb__s3` heading scored 15/16 with this one failure.

dynamodb__s3.e2e-csv-to-tables-lifecycle [mismatch]: 'Check timed out after 60.0s'. The check's first phase calls cloudformation.create_stack(StackName=<n>, TemplateBody=<cfn-csv-source/template.json>, Parameters=[{ParameterKey: 'BucketName', ParameterValue: <unique>}]) and then waits for the stack, asserting est['bucket'] (the CsvBucketName output) is non-empty and that GetBucketLocation on it reports ctx.region. The template's Resources are exactly {CsvBucket: AWS::S3::Bucket with DeletionPolicy Delete, BucketName from the parameter, BucketEncryption SSEAlgorithm AES256, PublicAccessBlockConfiguration all true; EnforceSslPolicy: AWS::S3::BucketPolicy denying s3:* when aws:SecureTransport is false}. Expected: StackStatus 'CREATE_COMPLETE' and the CsvBucketName output; actual: no terminal status inside the budget, so nothing after phase 1 was graded. Stack and bucket names are per-run values.

Corroborating evidence that bucket resources do not create in this build: under `### cloudformation__dynamodb__s3` five bucket-bearing stacks ended ROLLBACK_COMPLETE, and under `### cloudformation__dynamodb__lambda` the AWS::S3::Bucket handler's reason is 'The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400 ...)' with HandlerErrorCode InvalidRequest.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. CreateStack with deployments/cfn-csv-source/template.json and Parameters=[{ParameterKey:'BucketName',ParameterValue:'<unique>'}], then poll DescribeStacks(StackName=<StackId>) — AWS reports CREATE_COMPLETE promptly; the emulator does not produce a usable terminal status before the check's 60 s budget.
3. Once it settles, read DescribeStackEvents(StackName=<StackId>) and the ResourceStatusReason of the CsvBucket / EnforceSslPolicy rows.
4. Minimal repro: CreateStack with {"Resources":{"B":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>","BucketEncryption":{"ServerSideEncryptionConfiguration":[{"ServerSideEncryptionByDefault":{"SSEAlgorithm":"AES256"}}]}}},"P":{"Type":"AWS::S3::BucketPolicy","Properties":{"Bucket":{"Ref":"B"},"PolicyDocument":{...DenyInsecureTransport...}}}} in a non-us-east-1 Region — both resources must reach CREATE_COMPLETE, the stack CREATE_COMPLETE, and GetBucketLocation on the Ref value must report that Region.
