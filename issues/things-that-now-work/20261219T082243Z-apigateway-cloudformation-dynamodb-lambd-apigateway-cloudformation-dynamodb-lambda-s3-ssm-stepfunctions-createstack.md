Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys
Issue-Key: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys|_run_cli#13|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0 com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions com.amazonaws.ssm#AmazonSSM
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions: CreateStack refuses a CDK-synthesised reference-estate template with 'Template format error: Unrecognized resource', so `cdk deploy --all` exits 1

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation rejects a CDK-synthesised multi-stack reference estate at template validation because it does not recognise one of the resource types the template declares.

AWS: CreateStack/CreateChangeSet accept every resource type in the AWS resource-type registry. `Template format error: Unrecognized resource <Type>` (HTTP 400, error code ValidationError) is AWS's refusal for a template naming a type that does NOT exist — the fixed text is 'Template format error: Unrecognized resource ' followed by the offending type name (or a comma-separated list of them) from the request's template. A CDK app synthesised from aws-cdk-lib constructs declares only registered types (here an estate spanning API Gateway, DynamoDB, Lambda, S3, SSM, Step Functions, ECS Fargate with EFS, and a CodePipeline-deployed Fargate service), so `cdk deploy --all` completes and every stack reaches CREATE_COMPLETE. (recorded behavior only: the refusal text and status come from the recorded response; the Smithy model does not enumerate supported resource types.)

Emulator: `cdk deploy --all` exits 1; the CLI output tail ends with 'Template format error: Unrecognized resource', i.e. CloudFormation answered the ValidationError refusal for a type that aws-cdk-lib legitimately emits. The estate is never created, so nothing downstream in the check (serving the deployed API, then destroying the estate) is reached. The CDK warnings that precede the error in the tail (minHealthyPercent, circuitBreaker, CloudFormation-Validate::W2531 on an aws_lambda.CfnFunction) are synth-time annotations, not failures — the deploy dies on the CloudFormation refusal.

Why: a CDK user cannot deploy this reference estate at all. Any construct whose underlying CfnResource type is missing from the emulator's resource-type registry makes the whole stack un-deployable rather than degrading only that resource, and because CDK deploys stacks in dependency order one unrecognised type blocks the stacks that follow.

Fix: CloudFormation's resource-type registry and the template-validation step of the CreateStack/CreateChangeSet handler — the types this estate declares (the ECS Fargate service with EFS, the CodePipeline-deployed Fargate service and the Lambda CfnFunction the W2531 annotation names among them) must be registered rather than refused, and the refusal message must name the type it did not recognise so a client can tell which one is missing.

Traces: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys.

## Evidence
Expected: `cdk deploy --all` exits 0 and every stack of the reference estate reaches CREATE_COMPLETE.

Actual (replay of apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys):
  AssertionError: `cdk deploy --all` exited 1, expected 0; output tail: "...orFunction158D8708) aws-cdk-lib.aws_lambda.CfnFunction\n   Acknowledge with 'CloudFormation-Validate::W2531'\n ... WARNING minHealthyPercent has not been configured ... sim2real-ref-<id>-CodePipelineDeploy/FargateService ... sim2real-ref-<id>-EcsFargateEfs/Service/Service ... WARNING Enable the 'circuitBreaker' property ... Template format error: Unrecognized resource"

The refusal text is truncated at the point where AWS would name the offending type, which is itself part of the divergence: AWS's message carries the unrecognised type name after the fixed 'Template format error: Unrecognized resource ' lead. Stack names and construct ids in the tail are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point the AWS CDK CLI (and the SDK) at it.
2. Synthesise the reference-estate CDK app (API Gateway + DynamoDB + Lambda + S3 + SSM + Step Functions, plus an ECS Fargate service with EFS and a CodePipeline-deployed Fargate service).
3. Run `cdk deploy --all`.
4. AWS deploys every stack and exits 0; the emulator's CloudFormation answers ValidationError 'Template format error: Unrecognized resource <Type>' and the CLI exits 1.
5. To isolate the type, submit each synthesised template to CreateStack directly and compare the status, error code and message against the AWS behavior described above.
