Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.cfn-deploy-sagemaker-endpoint-config-stack-positive
Issue-Key: s3__sagemaker.cfn-deploy-sagemaker-endpoint-config-stack-positive|_deploy_cfn#4|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: da08f150e648b0e83f4999f1bc55ac693d57bfb1

# s3__sagemaker: a CloudFormation stack of AWS::S3::Bucket + a named AWS::IAM::Role with inline policies built from Fn::GetAtt/Fn::Sub on the bucket Arn rolls back (ROLLBACK_COMPLETE) instead of reaching CREATE_COMPLETE, blocking the whole S3-backed endpoint-config deployment

> _Note: this issue was identified against the code base at commit `da08f150e648b0e83f4999f1bc55ac693d57bfb1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares only an unnamed AWS::S3::Bucket and an AWS::IAM::Role (named via a template Parameter, carrying an sts:AssumeRole trust policy for sagemaker.amazonaws.com and two inline Policies whose Resource entries are built with Fn::GetAtt <Bucket>.Arn and Fn::Sub '${<Bucket>.Arn}/*'), submitted with Capabilities [CAPABILITY_IAM, CAPABILITY_NAMED_IAM) and two Outputs (Ref of the bucket, Fn::GetAtt of the role Arn), is accepted and then driven to ROLLBACK_COMPLETE by the emulator. Failing check: s3__sagemaker.cfn-deploy-sagemaker-endpoint-config-stack-positive.

AWS: CloudFormation creates both resources for this template and settles the stack at StackStatus CREATE_COMPLETE, with the two Outputs resolved (BucketName = the generated bucket name, RoleArn = the role's arn:aws:iam::<account>:role/<RoleName>), and only then does the dependent SageMaker work (CreateTrainingJob with that RoleArn against s3://<bucket>/train/) proceed. Both resource types, the YAML short-form intrinsics (!Ref/!GetAtt/!Sub), inline IAM Policies, and Fn::GetAtt of AWS::S3::Bucket's Arn attribute are supported first-party behavior; a template using only those has no AWS-side reason to fail. Smithy: cloudformation#StackStatus includes both CREATE_COMPLETE and ROLLBACK_COMPLETE, so the status itself is well-formed — it is the wrong terminal state. ROLLBACK_COMPLETE is reserved for a stack whose creation genuinely failed, and AWS always accompanies it with a resource-level CREATE_FAILED event naming the offending LogicalResourceId and its ResourceStatusReason.

Emulator: CreateStack is accepted (a StackId is returned), the stack is polled to a terminal status, and DescribeStacks reports StackStatus = ROLLBACK_COMPLETE, so the stack publishes no usable Outputs and the check aborts at `Stack <name> ended in ROLLBACK_COMPLETE` before any SageMaker call is made. Nothing in the replay output identifies which logical resource the emulator failed.

Hypothesis (not stated by the model or the recording): the provisioner fails one of the two resources — most likely the AWS::IAM::Role path (parameter-supplied RoleName plus inline Policies) or the resolution of the bucket's Arn attribute through Fn::GetAtt / Fn::Sub '${Logical.Attr}' inside a policy document — and rolls the stack back rather than completing it.

Why: every client that deploys its S3 bucket and its SageMaker execution role as one stack — the standard first step of an S3-backed training/endpoint pipeline — gets no bucket name and no role ARN and cannot proceed. Because the rollback is silent about which resource failed, the client also cannot tell a template defect from an emulator gap, and an entire class of cross-service (S3 + SageMaker) deployments is unreachable behind one stack create.

Fix: the CloudFormation stack provisioner — the resource handlers for AWS::S3::Bucket and AWS::IAM::Role (named role, trust policy, inline Policies) and the intrinsic-function resolver that must answer Fn::GetAtt <Bucket>.Arn and Fn::Sub '${<Bucket>.Arn}/*' during resource creation — plus the stack-event writer, which must emit a CREATE_FAILED event whose LogicalResourceId is the failing resource and whose ResourceStatusReason states the refusal, so a rollback is diagnosable.

## Evidence
Expected (AWS): DescribeStacks -> Stacks[0].StackStatus == "CREATE_COMPLETE"; Outputs contains OutputKey "BucketName" with the created bucket's name and OutputKey "RoleArn" with the created role's ARN.

Actual (emulator): DescribeStacks -> Stacks[0].StackStatus == "ROLLBACK_COMPLETE", no resolved Outputs. Replay detail:
  File "check_s3__sagemaker_cfn_deploy_sagemaker_endpoint_config_stack_positive.py", line 108, in run
    result = _deploy_cfn(
  File "check_s3__sagemaker_cfn_deploy_sagemaker_endpoint_config_stack_positive.py", line 515, in _deploy_cfn
    raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
  AssertionError: Stack sim2real-xsvc-stk-f1fe4bc7b3d2 ended in ROLLBACK_COMPLETE

The stack name in that line is a per-run generated value and is not part of the requirement; the requirement is the terminal status CREATE_COMPLETE and the two resolved Outputs. No resource-level CREATE_FAILED event with a LogicalResourceId/ResourceStatusReason was observable for the rollback.

## Steps to Reproduce
1. CreateStack with TemplateBody = the YAML template of the check: Parameters {RoleName: String}; Resources {DataBucket: AWS::S3::Bucket (no properties); ExecRole: AWS::IAM::Role with RoleName: !Ref RoleName, an AssumeRolePolicyDocument allowing sts:AssumeRole to Service sagemaker.amazonaws.com, and Policies [s3-scoped-access with Resource [!GetAtt DataBucket.Arn, !Sub '${DataBucket.Arn}/*'], logs-and-ecr with Resource '*']}; Outputs {BucketName: !Ref DataBucket, RoleArn: !GetAtt ExecRole.Arn}. Pass Parameters [{ParameterKey: RoleName, ParameterValue: <any valid role name>}] and Capabilities [CAPABILITY_IAM, CAPABILITY_NAMED_IAM].
2. Poll DescribeStacks(StackName=<name>) until StackStatus is terminal (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED).
3. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE, and no BucketName/RoleArn Outputs.
4. Call DescribeStackEvents(StackName=<name>) and observe no CREATE_FAILED event identifying the failing LogicalResourceId and its ResourceStatusReason.
