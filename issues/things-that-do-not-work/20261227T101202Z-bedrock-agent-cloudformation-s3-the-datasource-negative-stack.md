Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-data-source-cfn-rejects-unknown-knowledge-base
Issue-Key: bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-data-source-cfn-rejects-unknown-knowledge-base|failed_reason#11|AssertionError|assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
Issue-Finder-Service: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agent__cloudformation__s3: the DataSource negative stack rolls back on its AWS::S3::Bucket before the AWS::Bedrock::DataSource is ever attempted, so no CREATE_FAILED row exists for the unknown-knowledge-base refusal

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares DsBucket = AWS::S3::Bucket {BucketName} plus Ds = AWS::Bedrock::DataSource (S3Configuration.BucketArn = Fn::GetAtt DsBucket.Arn) fails the AWS::S3::Bucket resource first, so the stack rolls back before the DataSource resource is ever provisioned and DescribeStackEvents carries no CREATE_FAILED row for Ds at all. Failing check: bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-data-source-cfn-rejects-unknown-knowledge-base.

AWS: recorded behavior only for the resource-type semantics (AWS::S3::Bucket/AWS::Bedrock::DataSource Properties are CloudFormation resource properties, not Smithy members). AWS creates DsBucket (CREATE_COMPLETE) and then attempts Ds; because the KnowledgeBaseId names a knowledge base Bedrock never issued, exactly the Ds row ends CREATE_FAILED with ResourceStatusReason of the registry-handler form `Resource handler returned message: "Resource of type 'AWS::Bedrock::KnowledgeBase' with identifier '<knowledge-base-id>' was not found." (RequestToken: <token>, HandlerErrorCode: NotFound)` — fixed text is everything but the identifier (taken from the request's KnowledgeBaseId) and the per-request RequestToken — and the stack then settles ROLLBACK_COMPLETE, having deleted the bucket it created (HeadBucket afterwards is a 404). Smithy: com.amazonaws.cloudformation#ResourceStatus carries CREATE_COMPLETE and CREATE_FAILED, com.amazonaws.cloudformation#StackStatus carries ROLLBACK_COMPLETE, so the enum values are well-formed; what is missing is the Ds event row.

Emulator: the stack does reach ROLLBACK_COMPLETE, but for the wrong reason — DescribeStackEvents has zero CREATE_FAILED rows for the logical id Ds (replay: `AssertionError: expected one CREATE_FAILED row for Ds, got []`). The rollback is attributable to the AWS::S3::Bucket resource: in the same run, the sibling check deploy-knowledge-base-data-source-cfn-lifecycle reports ('DsBucket','CREATE_FAILED') while every S3Vectors/IAM/Bedrock row in its template is CREATE_COMPLETE, and many already-open issues record the same AWS::S3::Bucket CREATE_FAILED under other service headings with the ResourceStatusReason being the emulator's own S3 refusing the handler's CreateBucket with 400 AuthorizationHeaderMalformed ("the region ... is wrong; expecting 'us-east-1'"). Hypothesis (stated by neither the Smithy model nor the recording): the bucket handler's in-process CreateBucket is refused, so the stack fails at its first resource and never reaches the DataSource arm.

Why: a client reading DescribeStackEvents to learn WHY its deploy failed is told nothing about the real defect in its template — the rolled-back stack carries no row for the resource that is actually wrong, and the HandlerErrorCode NotFound diagnosis for an unknown KnowledgeBaseId is never produced. The same bucket failure also blocks the positive control: no DataSource can be deployed over an S3 bucket at all.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (its CreateBucket call and its follow-up configuration/discard path) and the in-process S3 transport those calls ride on; once a named bucket creates, the AWS::Bedrock::DataSource arm must relay the bedrock-agent refusal for an unknown knowledge base as a Ds CREATE_FAILED row with the registry-handler reason and HandlerErrorCode NotFound. File and line citations are under Evidence.

Related open issues that do NOT cover this check (none carries its replay key, and the suite report marks it neither ALREADY FILED nor OWNED): 20261227T075453Z-cloudformation-s3-s3tables-s3vectors-every-stack-declaring-an.md, 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md and 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md — the same root bucket behavior under other service headings.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 120/127 checks passed (94.5%). The service bedrock-agent__cloudformation__s3 scored 0/1 with 1 failure, which this issue covers.

Expected (AWS) vs Actual (emulator):
- Expected: DescribeStackEvents for the negative stack contains exactly one CREATE_FAILED row for logical id Ds, whose ResourceStatusReason parses to (message, HandlerErrorCode) = ("Resource of type 'AWS::Bedrock::KnowledgeBase' with identifier '<fake-kb-id>' was not found.", "NotFound"), the bucket it created is gone afterwards (HeadBucket 404), and the control stack naming a real knowledge base id reaches CREATE_COMPLETE.
- Actual, verbatim from the replay: `check_bedrock_agent__cloudformation__iam__s3__s3vectors_deploy_data_source_cfn_rejects_unknown_knowledge_base.py", line 154, in failed_reason / AssertionError: expected one CREATE_FAILED row for Ds, got []` — the stack is ROLLBACK_COMPLETE but no Ds row was ever emitted.

Template under test (from the check): {"Resources": {"DsBucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name>}}, "Ds": {"Type": "AWS::Bedrock::DataSource", "Properties": {"KnowledgeBaseId": <id Bedrock never issued>, "Name": <name>, "DataSourceConfiguration": {"Type": "S3", "S3Configuration": {"BucketArn": {"Fn::GetAtt": ["DsBucket", "Arn"]}}}}}}, "Outputs": {"DsRef", "DsId", "DsBucketArn"}}.

Corroborating row set from the sibling check in the same run (deploy-knowledge-base-data-source-cfn-lifecycle): [('VecBucket','CREATE_COMPLETE'), ('DsBucket','CREATE_FAILED'), ('VecIndex','CREATE_COMPLETE'), ('KbRole','CREATE_COMPLETE'), ('Kb','CREATE_COMPLETE'), ...] — the AWS::S3::Bucket is the failing resource type.

Code the hypothesis points at, as cited by the already-open issues for the same behavior: services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs `create_bucket` (CreateBucket with CreateBucketConfiguration.location_constraint set whenever region != DEFAULT_REGION) and its follow-up configure/discard path, reached from services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (`provisioner_for`, S3_BUCKET); the AWS::Bedrock::DataSource arm is in the same provisioner tree.

The bucket name, stack name, knowledge-base id and RequestToken in these lines are per-run values filling the message template; the requirements are the Ds CREATE_FAILED row, its HandlerErrorCode NotFound and the fixed text of the reason.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-data-source-cfn-rejects-unknown-knowledge-base.
2. Or, minimally: CreateStack(StackName=<unique>, TemplateBody = {"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"DsBucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <unique lowercase name>}}, "Ds": {"Type": "AWS::Bedrock::DataSource", "Properties": {"KnowledgeBaseId": "<10-char id never issued>", "Name": <name>, "DataSourceConfiguration": {"Type": "S3", "S3Configuration": {"BucketArn": {"Fn::GetAtt": ["DsBucket", "Arn"]}}}}}}}).
3. Poll DescribeStacks(StackName=<stack id>) every 2 s until terminal: ROLLBACK_COMPLETE.
4. Call DescribeStackEvents(StackName=<stack id>) and filter LogicalResourceId == 'Ds', ResourceStatus == 'CREATE_FAILED': observe no rows at all; the only CREATE_FAILED row is DsBucket.
5. The requirement: DsBucket reaches CREATE_COMPLETE, Ds is then attempted and is the single CREATE_FAILED row with ResourceStatusReason `Resource handler returned message: "Resource of type 'AWS::Bedrock::KnowledgeBase' with identifier '<the KnowledgeBaseId sent>' was not found." (RequestToken: <token>, HandlerErrorCode: NotFound)`, the stack ends ROLLBACK_COMPLETE and the bucket it created is deleted (HeadBucket 404); the same template naming a knowledge base id Bedrock did issue reaches CREATE_COMPLETE with GetDataSource reporting status AVAILABLE and dataSourceConfiguration {type: S3, s3Configuration: {bucketArn: <the bucket arn>}}.
