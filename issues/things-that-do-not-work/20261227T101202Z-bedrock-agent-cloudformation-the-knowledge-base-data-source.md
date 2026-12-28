Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-knowledge-base-data-source-cfn-lifecycle
Issue-Key: bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-knowledge-base-data-source-cfn-lifecycle|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda com.amazonaws.cloudformation#CloudFormation
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agent__cloudformation: the knowledge-base/data-source stack ends ROLLBACK_COMPLETE because its AWS::S3::Bucket resource ends CREATE_FAILED, tearing down the vector bucket, index, role and knowledge base that had already created

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares DsBucket = AWS::S3::Bucket {BucketName} beside VecBucket (AWS::S3Vectors::VectorBucket), VecIndex (AWS::S3Vectors::Index), KbRole (AWS::IAM::Role), Kb (AWS::Bedrock::KnowledgeBase) and Ds (AWS::Bedrock::DataSource) fails only the AWS::S3::Bucket resource and drives the stack to ROLLBACK_COMPLETE. Failing check: bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-knowledge-base-data-source-cfn-lifecycle.

AWS: recorded behavior only for the resource-type semantics (AWS::S3::Bucket Properties are CloudFormation resource properties, not Smithy members). An AWS::S3::Bucket declared with only BucketName is the documented minimal named form: CloudFormation calls S3 CreateBucket for that name in the stack's Region, the resource row reaches ResourceStatus CREATE_COMPLETE, Ref resolves to the bucket name and Fn::GetAtt Arn to arn:<partition>:s3:::<name>. With every other resource in the template valid the stack settles at StackStatus CREATE_COMPLETE with a CREATE_COMPLETE row per resource. Smithy: com.amazonaws.cloudformation#StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE, com.amazonaws.cloudformation#ResourceStatus carries both CREATE_COMPLETE and CREATE_FAILED — the served values are well-formed enum members; the terminal state is wrong.

Emulator: the stack settles ROLLBACK_COMPLETE with decisive rows [('VecBucket','CREATE_COMPLETE'), ('DsBucket','CREATE_FAILED'), ('VecIndex','CREATE_COMPLETE'), ('KbRole','CREATE_COMPLETE'), ('Kb','CREATE_COMPLETE'), ('DsBucket','DELETE_COMPLETE'), ('Kb','DELETE_COMPLETE'), ('KbRole','DELETE_COMPLETE'), ('VecIndex','DELETE_COMPLETE'), ('VecBucket','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')]. Every S3Vectors, IAM and Bedrock resource creates; the single AWS::S3::Bucket is the only CREATE_FAILED row, and the rollback then deletes all of them. The replay output carries no ResourceStatusReason, so the exact S3 error code and message the provisioner recorded is not in the suite output; what is deterministic is that the AWS::S3::Bucket resource fails and the stack rolls back. Hypothesis (stated by neither the Smithy model nor the recording): the handler's own CreateBucket is refused by the emulator's in-process S3 — many already-open issues for this same row report the ResourceStatusReason as 400 AuthorizationHeaderMalformed ("the region ... is wrong; expecting 'us-east-1'").

Why: a client cannot deploy a Bedrock knowledge base with an S3 data source through CloudFormation, and loses the co-declared vector store, index, role and knowledge base to the rollback. Because the stack rolls back, every downstream read is wrong rather than merely incomplete: Outputs (KbRef, KbArn, RoleArn, VecBucketArn, VecIndexArn, DsBucketArn, DsRef, DsId) never resolve; the subsequent UPDATE that removes only the DataSource, and the DeleteStack that must remove the knowledge base from bedrock-agent, are never graded.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (its CreateBucket call and its follow-up configuration/discard path) and the in-process S3 transport those calls ride on — a named bucket declaration must be created in S3 and reach CREATE_COMPLETE while the S3Vectors/IAM/Bedrock resources in the same template succeed. File and line citations are under Evidence.

Related open issues that do NOT cover this check (none carries this check's replay key, and the suite report marks it neither ALREADY FILED nor OWNED): 20261227T075453Z-cloudformation-s3-s3tables-s3vectors-every-stack-declaring-an.md, 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md, 20261227T092519Z-cloudformation-wafv2-a-stack-carrying-an-aws-s3.md and 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md — the same root behavior under other service headings.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 120/127 checks passed (94.5%). The service bedrock-agent__cloudformation scored 8/12 with 4 failures; three are OWNED by 20261209T124555Z-bedrock-agent-cloudformation-cloudformation-does-not-register-aws-bedrock-retrievalinstruction-so.md and are skipped — this issue covers the fourth.

Expected (AWS) vs Actual (emulator):
- Expected: StackStatus CREATE_COMPLETE with a CREATE_COMPLETE row for every resource, including DsBucket.
- Actual, verbatim from the replay: `check_bedrock_agent__cloudformation__iam__s3__s3vectors_deploy_knowledge_base_data_source_cfn_lifecycle.py", line 294, in run / AssertionError: expected CREATE_COMPLETE, got 'ROLLBACK_COMPLETE': [('VecBucket', 'CREATE_COMPLETE'), ('DsBucket', 'CREATE_FAILED'), ('VecIndex', 'CREATE_COMPLETE'), ('KbRole', 'CREATE_COMPLETE'), ('Kb', 'CREATE_COMPLETE'), ('DsBucket', 'DELETE_COMPLETE'), ('Kb', 'DELETE_COMPLETE'), ('KbRole', 'DELETE_COMPLETE'), ('VecIndex', 'DELETE_COMPLETE'), ('VecBucket', 'DELETE_COMPLETE'), ('sim2real-kbcfn-stack-3db4eedd04e8', 'ROLLBACK_COMPLETE')]`.

Template under test (from the check): Resources KbRole (AWS::IAM::Role), VecBucket {VectorBucketName}, VecIndex {VectorBucketArn: Ref VecBucket, IndexName, DataType float32, Dimension 1024, DistanceMetric cosine}, DsBucket {Type: AWS::S3::Bucket, Properties: {BucketName}}, Kb (AWS::Bedrock::KnowledgeBase over the index), Ds (AWS::Bedrock::DataSource, S3Configuration.BucketArn = Fn::GetAtt DsBucket.Arn); Outputs KbRef/KbArn/RoleArn/VecBucketArn/VecIndexArn/DsBucketArn (+DsRef/DsId when the data source is present).

Code the hypothesis points at, as cited by the already-open issues for the same behavior: services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs `create_bucket` (CreateBucket with CreateBucketConfiguration.location_constraint set whenever region != DEFAULT_REGION) and its follow-up configure/discard path, reached from services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (`provisioner_for`, S3_BUCKET).

The stack name and the generated bucket/index/kb names in that row list are per-run values and are not part of the requirement; the requirements are the terminal StackStatus CREATE_COMPLETE and a CREATE_COMPLETE ResourceStatus row for each AWS::S3::Bucket resource.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running bedrock-agent__cloudformation__iam__s3__s3vectors.deploy-knowledge-base-data-source-cfn-lifecycle.
2. Or, minimally: CreateStack(StackName=<unique>, Capabilities=[CAPABILITY_IAM], TemplateBody = {"Resources": {"VecBucket": {"Type": "AWS::S3Vectors::VectorBucket", "Properties": {"VectorBucketName": <name>}}, "DsBucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <lowercase name>}}}, "Outputs": {"DsBucketArn": {"Value": {"Fn::GetAtt": ["DsBucket", "Arn"]}}}}).
3. Poll DescribeStacks(StackName=<stack id>) every 2 s until StackStatus is terminal.
4. Observe ROLLBACK_COMPLETE; DescribeStackEvents shows ('VecBucket','CREATE_COMPLETE') and ('DsBucket','CREATE_FAILED') — read the DsBucket row's ResourceStatusReason for the S3 refusal.
5. The requirement: DsBucket reaches CREATE_COMPLETE with the declared name as a real S3 bucket, Fn::GetAtt DsBucket.Arn resolves to arn:<partition>:s3:::<name>, the stack reaches CREATE_COMPLETE, and in the full template GetKnowledgeBase/GetDataSource report the stack's knowledge base and data source (status AVAILABLE, dataSourceConfiguration {type: S3, s3Configuration: {bucketArn: <that arn>}}); removing only Ds in an UPDATE deletes the data source and leaves the knowledge base; DeleteStack removes the knowledge base from bedrock-agent.
