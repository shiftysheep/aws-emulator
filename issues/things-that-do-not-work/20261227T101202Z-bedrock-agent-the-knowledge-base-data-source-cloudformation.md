Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent.deploy-knowledge-base-cfn-behaves
Issue-Shape-Id: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Key: bedrock-agent.deploy-knowledge-base-cfn-behaves|_wait_stack_complete#14|AssertionError|raise AssertionError(f"stack {stack_name} reached {last_status}, expected {success_status}")
Issue-Finder-Service: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agent: the knowledge-base + data-source CloudFormation deploy rolls back — the template's AWS::S3::Bucket resource fails, so the whole KB/DS ingestion lifecycle is never exercised

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket alongside AWS::S3Vectors::VectorBucket, AWS::S3Vectors::Index, AWS::IAM::Role, AWS::Bedrock::KnowledgeBase and AWS::Bedrock::DataSource settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE. Failing check: bedrock-agent.deploy-knowledge-base-cfn-behaves.

AWS: recorded behavior only for the resource-type semantics (AWS::S3::Bucket Properties are CloudFormation resource properties, not Smithy members). An AWS::S3::Bucket declared with only BucketName is the documented minimal named form: CloudFormation calls S3 CreateBucket for that name in the stack's Region, the resource row reaches ResourceStatus CREATE_COMPLETE and Ref resolves to the bucket name. With every other resource in the template valid, the stack reaches StackStatus CREATE_COMPLETE, the knowledge base reaches an AVAILABLE status, and the DataSource's Fn::GetAtt DataSourceId resolves. Smithy: com.amazonaws.cloudformation#StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE and com.amazonaws.cloudformation#ResourceStatus carries both CREATE_COMPLETE and CREATE_FAILED, so the value served is a well-formed enum member — it is the terminal state that is wrong.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE, so the check never gets the stack Outputs (KnowledgeBaseId, DataSourceId, DataBucketName) and no ingestion step runs. Replay line: "AssertionError: stack <stack-name> reached ROLLBACK_COMPLETE, expected CREATE_COMPLETE" (the stack name is a per-run value; the requirement is the terminal status CREATE_COMPLETE). Hypothesis (stated by neither the Smithy model nor the recording, but grounded in the two sibling checks of this same run): the failing resource is the AWS::S3::Bucket. The sibling check bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-knowledge-base-data-source-cfn-lifecycle, whose template holds the same resource kinds, reports the decisive rows [('VecBucket','CREATE_COMPLETE'), ('DsBucket','CREATE_FAILED'), ('VecIndex','CREATE_COMPLETE'), ('KbRole','CREATE_COMPLETE'), ('Kb','CREATE_COMPLETE'), ...] — every S3Vectors, IAM and Bedrock resource creates and only the AWS::S3::Bucket row is CREATE_FAILED. Many already-open issues record the same AWS::S3::Bucket CREATE_FAILED under other service headings with the ResourceStatusReason being the emulator's own S3 refusing the handler's CreateBucket with 400 AuthorizationHeaderMalformed ("the region ... is wrong; expecting 'us-east-1'").

Why: a client cannot deploy a Bedrock knowledge base over an S3 data source through CloudFormation at all. The rollback also tears down the vector bucket, index, role and knowledge base that had already created, so an estate that declares a plain bucket beside Bedrock resources loses all of it; Ref/Fn::GetAtt outputs naming the knowledge base and data source never resolve, and nothing can be ingested or queried afterwards.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (its CreateBucket call and follow-up configuration calls) and the in-process S3 transport those calls ride on — a named bucket declaration must be created in S3 and reach CREATE_COMPLETE while S3Vectors/IAM/Bedrock resources in the same template succeed. File and line citations are under Evidence.

Related open issues that do NOT cover this check (none carries this check's replay key, and the suite report marks this check neither ALREADY FILED nor OWNED): 20261227T075453Z-cloudformation-s3-s3tables-s3vectors-every-stack-declaring-an.md, 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md, 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md and 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md — the same root behavior reported under other service headings.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 120/127 checks passed (94.5%). The service bedrock-agent scored 61/63 with 2 failures, one of which is OWNED by an already-filed issue; this issue covers the other.

Expected (AWS) vs Actual (emulator):
- Expected: DescribeStacks(StackName=<stack>) settles at StackStatus CREATE_COMPLETE, with a CREATE_COMPLETE ResourceStatus row for the AWS::S3::Bucket 'DataBucket'; Outputs KnowledgeBaseId, DataSourceId and DataBucketName resolve.
- Actual: the stack settles at ROLLBACK_COMPLETE. Replay detail: `check_bedrock_agent_deploy_knowledge_base_cfn_behaves.py", line 182, in _wait_stack_complete / AssertionError: stack sim2real-bkb-cfn-<suffix> reached ROLLBACK_COMPLETE, expected CREATE_COMPLETE`.

The template under test (abridged) declares: DataBucket = AWS::S3::Bucket {BucketName}, VectorBucket = AWS::S3Vectors::VectorBucket {VectorBucketName}, VectorIndex = AWS::S3Vectors::Index {VectorBucketArn: !Ref VectorBucket, IndexName, DataType float32, Dimension 1536, DistanceMetric cosine}, KnowledgeBaseRole = AWS::IAM::Role, KnowledgeBaseResource = AWS::Bedrock::KnowledgeBase, DataSourceResource = AWS::Bedrock::DataSource with S3Configuration.BucketArn = !GetAtt DataBucket.Arn; Outputs KnowledgeBaseId / DataSourceId / DataBucketName.

Corroborating row set from the sibling check in the same run (bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-knowledge-base-data-source-cfn-lifecycle): [('VecBucket','CREATE_COMPLETE'), ('DsBucket','CREATE_FAILED'), ('VecIndex','CREATE_COMPLETE'), ('KbRole','CREATE_COMPLETE'), ('Kb','CREATE_COMPLETE'), ('DsBucket','DELETE_COMPLETE'), ('Kb','DELETE_COMPLETE'), ('KbRole','DELETE_COMPLETE'), ('VecIndex','DELETE_COMPLETE'), ('VecBucket','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')] — only the AWS::S3::Bucket row fails.

Code the hypothesis points at, as cited by the already-open issues for the same behavior: services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs `create_bucket` (CreateBucket with CreateBucketConfiguration.location_constraint set whenever region != DEFAULT_REGION) and its follow-up configure/discard path, reached from services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (`provisioner_for`, S3_BUCKET).

Stack names, bucket names and index names in these lines are per-run values and are not part of the requirement; the requirements are the terminal StackStatus CREATE_COMPLETE and a CREATE_COMPLETE ResourceStatus row for each AWS::S3::Bucket resource.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running bedrock-agent.deploy-knowledge-base-cfn-behaves.
2. Or, minimally: CreateStack(StackName=<unique>, Capabilities=[CAPABILITY_NAMED_IAM], TemplateBody = a template whose Resources are DataBucket {Type: AWS::S3::Bucket, Properties: {BucketName: <unique lowercase name>}} plus VectorBucket (AWS::S3Vectors::VectorBucket), VectorIndex (AWS::S3Vectors::Index over !Ref VectorBucket, float32, Dimension 1536, cosine), KnowledgeBaseRole (AWS::IAM::Role trusting bedrock.amazonaws.com), KnowledgeBaseResource (AWS::Bedrock::KnowledgeBase of type VECTOR over that index) and DataSourceResource (AWS::Bedrock::DataSource with S3Configuration.BucketArn = !GetAtt DataBucket.Arn).
3. Poll DescribeStacks(StackName=<stack>) every 5 s until StackStatus leaves *_IN_PROGRESS.
4. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE; DescribeStackEvents shows the AWS::S3::Bucket row CREATE_FAILED — read its ResourceStatusReason for the S3 refusal the provisioner recorded.
5. The requirement: the bucket resource reaches CREATE_COMPLETE with the declared name as a real S3 bucket, the stack reaches CREATE_COMPLETE, Outputs KnowledgeBaseId / DataSourceId / DataBucketName resolve, GetKnowledgeBase reports the knowledge base and an object PUT into the bucket can be ingested by the data source.
