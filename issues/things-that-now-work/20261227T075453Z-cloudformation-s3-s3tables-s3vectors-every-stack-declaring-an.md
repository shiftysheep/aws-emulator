Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3tables__s3vectors.cfn-s3-bucket-variant-physical-ids-resolve-in-owning-services cloudformation__s3__s3tables__s3vectors.cfn-s3-lookalike-s3-resource-types-do-not-make-a-stack-count cloudformation__s3__s3tables__s3vectors.cfn-s3-one-stack-declaring-all-three-variants-counts-once cloudformation__s3__s3tables__s3vectors.cfn-s3-template-summary-and-described-resources-agree-on-variants cloudformation__s3__s3tables__s3vectors.e2e-count-cfn-stacks-with-s3-buckets-lifecycle
Issue-Key: cloudformation__s3__s3tables__s3vectors.cfn-s3-bucket-variant-physical-ids-resolve-in-owning-services|run#6|AssertionError|assert _settle(cfn, stack) == "CREATE_COMPLETE", "the stack did not create"
Issue-Key: cloudformation__s3__s3tables__s3vectors.cfn-s3-lookalike-s3-resource-types-do-not-make-a-stack-count|run#5|AssertionError|assert _settle(cfn, owner) == "CREATE_COMPLETE", "the owning stack did not create"
Issue-Key: cloudformation__s3__s3tables__s3vectors.cfn-s3-one-stack-declaring-all-three-variants-counts-once|run#7|AssertionError|assert status == "CREATE_COMPLETE", f"stack {name} reached {status!r}"
Issue-Key: cloudformation__s3__s3tables__s3vectors.cfn-s3-template-summary-and-described-resources-agree-on-variants|run#5|AssertionError|assert _settle(cfn, name) == "CREATE_COMPLETE", f"stack {name} did not create"
Issue-Key: cloudformation__s3__s3tables__s3vectors.e2e-count-cfn-stacks-with-s3-buckets-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets com.amazonaws.s3vectors#S3Vectors
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# cloudformation__s3__s3tables__s3vectors: every stack declaring an AWS::S3::Bucket fails that resource and rolls back (ROLLBACK_COMPLETE), so no bucket-variant derivation over regular/vector/table buckets can be graded

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket — with no Properties at all (CloudFormation generates the name) or beside an AWS::S3Vectors::VectorBucket and an AWS::S3Tables::TableBucket — fails that bucket resource and drives the stack to ROLLBACK_COMPLETE. The vector-bucket and table-bucket variants in the same estate create normally, and a stack declaring no S3 resource at all creates normally, so the failure is specific to the AWS::S3::Bucket type. All five failing checks of this service are the same cause: cfn-s3-bucket-variant-physical-ids-resolve-in-owning-services, cfn-s3-lookalike-s3-resource-types-do-not-make-a-stack-count, cfn-s3-one-stack-declaring-all-three-variants-counts-once, cfn-s3-template-summary-and-described-resources-agree-on-variants and e2e-count-cfn-stacks-with-s3-buckets-lifecycle.

AWS: recorded behavior only for the resource-type semantics (AWS::S3::Bucket Properties are CloudFormation resource properties, not Smithy members). An AWS::S3::Bucket declared with no Properties is the documented minimal form: CloudFormation generates a physical bucket name from the stack name, logical id and a random suffix, calls S3 CreateBucket for it in the stack's Region, the resource reaches ResourceStatus CREATE_COMPLETE and Ref returns that bucket name. A stack declaring a regular bucket, a vector bucket and a table bucket together settles at StackStatus CREATE_COMPLETE with all three rows CREATE_COMPLETE. Smithy: cloudformation#StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE and cloudformation#ResourceStatus carries both CREATE_COMPLETE and CREATE_FAILED, so the reported values are well-formed enum members — it is the terminal state that is wrong. The one stack in this estate that AWS DOES roll back is the deliberate negative (BucketName 'Upper_Case_Name', a name S3 refuses), and the emulator gets that one right — which is what isolates the defect to the valid declarations.

Emulator: DescribeStacks settles every stack carrying an AWS::S3::Bucket at ROLLBACK_COMPLETE. In the six-stack e2e estate the settled statuses are {-reg-a: ROLLBACK_COMPLETE, -reg-b: ROLLBACK_COMPLETE, -vec: CREATE_COMPLETE, -tab: CREATE_COMPLETE, -plain: CREATE_COMPLETE, -dead: ROLLBACK_COMPLETE} where AWS gives {-reg-a: CREATE_COMPLETE, -reg-b: CREATE_COMPLETE, -vec: CREATE_COMPLETE, -tab: CREATE_COMPLETE, -plain: CREATE_COMPLETE, -dead: ROLLBACK_COMPLETE}: the two regular-bucket stacks (regular.json — one AWS::S3::Bucket with DeletionPolicy Delete and no Properties) are the only divergence, the bucketless stack and both non-S3 bucket variants are correct, and the intentionally invalid bucket name is correctly rolled back. The mixed stack of all three variants settles ROLLBACK_COMPLETE for the same reason. The replay output carries no ResourceStatusReason, so the exact S3 error code and message the provisioner recorded is not in the suite output; what is deterministic is that the AWS::S3::Bucket resource fails and the stack rolls back. Hypothesis (stated neither by the Smithy model nor by the recording): the AWS::S3::Bucket create arm is refused by the in-process S3 call it makes (or by a follow-up configuration call on the created bucket, whose refusal then discards the bucket again).

Why: a client cannot deploy a plain S3 bucket through CloudFormation at all, and so cannot build or audit any estate mixing bucket variants. Because the stack rolls back, every downstream read a client depends on is wrong rather than merely incomplete: ListStacks with StackStatusFilter=[CREATE_COMPLETE, UPDATE_COMPLETE] omits the rolled-back stacks, so a per-variant breakdown of which stacks hold which bucket kind under-counts regular buckets (here 0 instead of 2) while the vector and table counts are right; Ref/Fn::GetAtt outputs that would name the bucket never resolve; and ListStackResources / DescribeStackResources / GetTemplateSummary never agree on an AWS::S3::Bucket row for a live stack. Clients that declare a bucket beside resources of other services lose those resources too — the rollback tears down the vector bucket and table bucket that had already created.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (its create and its follow-up configuration calls) and the in-process S3 transport those calls ride on — a declaration with no Properties must have its generated name created in S3 and reach CREATE_COMPLETE, and must not be refused while a vector bucket or table bucket in the same template succeeds. File and line citations are under Evidence.

Related open issues that do NOT cover these checks (none of them carries any of the five replay keys, and the suite report marks none of these checks ALREADY FILED or OWNED): 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md and 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md (the same root behavior under other service headings), 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md (its cause 1 is the BucketNamespace/BucketNamePrefix naming form) and 20261227T070430Z-s3-sagemaker-a-cloudformation-stack-of-aws-s3.md (an unnamed bucket plus a named IAM role with Fn::GetAtt/Fn::Sub inline policies, s3__sagemaker heading).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 165/172 checks passed (95.9%), 7 mismatched. The service cloudformation__s3__s3tables__s3vectors scored 5/10 with these five failures.

Expected (AWS) vs Actual (emulator), per failing check:

1. e2e-count-cfn-stacks-with-s3-buckets-lifecycle
   AssertionError: [phase 1/5 deploy] the estate settled as {'...-reg-a': 'ROLLBACK_COMPLETE', '...-reg-b': 'ROLLBACK_COMPLETE', '...-vec': 'CREATE_COMPLETE', '...-tab': 'CREATE_COMPLETE', '...-plain': 'CREATE_COMPLETE', '...-dead': 'ROLLBACK_COMPLETE'}, expected {'...-reg-a': 'CREATE_COMPLETE', '...-reg-b': 'CREATE_COMPLETE', '...-vec': 'CREATE_COMPLETE', '...-tab': 'CREATE_COMPLETE', '...-plain': 'CREATE_COMPLETE', '...-dead': 'ROLLBACK_COMPLETE'}
   (-reg-a/-reg-b deploy deployments/cfn-s3-variants/regular.json: Resources.Data = {"Type": "AWS::S3::Bucket", "DeletionPolicy": "Delete"}, Outputs.BucketName = Ref Data. -dead deploys invalid-bucket.json with BucketName "Upper_Case_Name" and is CORRECTLY rolled back. -plain deploys bucketless.json, one AWS::CloudFormation::WaitConditionHandle, and is correct.)

2. cfn-s3-one-stack-declaring-all-three-variants-counts-once
   AssertionError: stack sim2real-cfns3-mix-bb6c13654821-mixed reached 'ROLLBACK_COMPLETE'
   (that stack declares Plain = AWS::S3::Bucket with no Properties, Vectors = AWS::S3Vectors::VectorBucket, Tables = AWS::S3Tables::TableBucket)

3. cfn-s3-template-summary-and-described-resources-agree-on-variants
   AssertionError: stack sim2real-cfns3-routes-ae7af64c24d1-reg did not create
   (that stack declares exactly one resource, Plain = AWS::S3::Bucket with no Properties; the -vec and -tab stacks beside it are fine)

4. cfn-s3-bucket-variant-physical-ids-resolve-in-owning-services
   AssertionError: the stack did not create
   (Plain = AWS::S3::Bucket, Vectors = AWS::S3Vectors::VectorBucket {VectorBucketName}, Tables = AWS::S3Tables::TableBucket {TableBucketName}, with Ref outputs for each)

5. cfn-s3-lookalike-s3-resource-types-do-not-make-a-stack-count
   AssertionError: the owning stack did not create
   (same three-variant owning stack as 4)

The stack names and generated bucket names in those lines are per-run values and are not part of the requirement; the requirements are the terminal StackStatus CREATE_COMPLETE and a CREATE_COMPLETE ResourceStatus row for each AWS::S3::Bucket resource.

Code the hypothesis points at, in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs: line 2626 `pub(super) async fn create_bucket` (CreateBucket, with CreateBucketConfiguration.location_constraint set whenever region != DEFAULT_REGION, line 2636), the follow-up `configure_bucket` calls and the discard path that deletes the bucket again when one is refused. The per-type arm is reached from services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (`provisioner_for`, S3_BUCKET at line 617), driven by src/state/provisioning.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the five checks listed in trace_ids.
2. Or, minimally: CreateStack(StackName=<unique>, TemplateBody = {"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"Data": {"Type": "AWS::S3::Bucket", "DeletionPolicy": "Delete"}}, "Outputs": {"BucketName": {"Value": {"Ref": "Data"}}}}).
3. Poll DescribeStacks(StackName=<stack name>) every 4 s until the StackStatus leaves *_IN_PROGRESS.
4. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE; DescribeStackEvents shows ('Data', 'CREATE_FAILED') — read that row's ResourceStatusReason for the S3 refusal the provisioner recorded.
5. Repeat with a template declaring all three variants together (AWS::S3::Bucket with no Properties + AWS::S3Vectors::VectorBucket {VectorBucketName} + AWS::S3Tables::TableBucket {TableBucketName}): the vector and table rows reach CREATE_COMPLETE and are then deleted by the rollback the bucket caused.
6. The requirement: each AWS::S3::Bucket resource reaches CREATE_COMPLETE with a CloudFormation-generated physical id that is a real S3 bucket; the stack reaches CREATE_COMPLETE; Ref resolves to that bucket name (and to the vector/table bucket ARNs for the other two variants); ListStackResources, DescribeStackResources and GetTemplateSummary all report the declared resource types; ListStacks(StackStatusFilter=[CREATE_COMPLETE, UPDATE_COMPLETE]) includes the stack so a regular/vector/table breakdown counts it; and a stack whose only bucket name is invalid (e.g. "Upper_Case_Name") still rolls back, as it already does.
