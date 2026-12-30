Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__stepfunctions.step-functions-action-starts-its-state-machine-with-the-literal-input codepipeline__stepfunctions.step-functions-action-without-state-machine-arn-rejected codepipeline__stepfunctions.step-functions-file-path-input-reads-the-file-from-each-source-revision
Issue-Key: codepipeline__stepfunctions.step-functions-action-starts-its-state-machine-with-the-literal-input|run#39|AssertionError|assert status == "Succeeded", (
Issue-Key: codepipeline__stepfunctions.step-functions-action-without-state-machine-arn-rejected|run#40|AssertionError|assert status == "Succeeded", f"the corrected pipeline's execution ended {status!r}"
Issue-Key: codepipeline__stepfunctions.step-functions-file-path-input-reads-the-file-from-each-source-revision|_finished#33|AssertionError|assert status == "Succeeded", f"execution {execution_id} ended {status!r}; Run rows {rows!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# codepipeline: the StepFunctions Invoke action is never executed — every Step Functions action ends Failed with an emulator-authored ConfigurationError

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: a pipeline action with actionTypeId {category: Invoke, owner: AWS, provider: StepFunctions, version: 1} is not run at all; the emulator terminates the action with an error it authors itself.

AWS: recorded behavior only for the action semantics (the CodePipeline Smithy model types the action generically: ActionDeclaration.actionTypeId -> ActionTypeId{category,owner,provider,version}, configuration -> ActionConfigurationMap, and ActionExecutionDetail.output -> ActionExecutionOutput{outputArtifacts, executionResult{externalExecutionSummary, errorDetails}, outputVariables}; nothing in the model names the StepFunctions provider). Per the published action reference, the StepFunctions Invoke action starts an execution of the configured StateMachineArn named `<ExecutionNamePrefix>-<actionExecutionId>`, passes `Input` through (InputType Literal verbatim, InputType FilePath read from the named file inside the input artifact for each source revision), waits for that execution, publishes the namespace variables StateMachineArn and ExecutionArn, writes the execution output as output.json into the declared output artifact, and the pipeline execution reaches Succeeded.

Emulator: the action is marked Failed within ~40 ms of start, and ListActionExecutions reports output.executionResult.errorDetails = {code: 'ConfigurationError', message: 'this emulator does not run Invoke actions provided by StepFunctions, so the action cannot be performed'}, with the identical text in externalExecutionSummary; outputArtifacts is [] and outputVariables is {}. The pipeline execution ends 'Failed'. The same refusal is served for InputType Literal, for InputType FilePath, and for the corrected declaration in the no-StateMachineArn check after the invalid one is refused — i.e. the action never runs regardless of configuration.

Why: a client that orchestrates Step Functions from CodePipeline sees every pipeline fail. The state machine is never started, so no execution exists to describe, the `Machine.ExecutionArn` / `Machine.StateMachineArn` namespace variables that downstream actions consume are never published, and no output artifact is produced. The error text is not an AWS error code either — 'ConfigurationError' with emulator-authored prose cannot be matched by a client that handles the provider's real failure modes.

Fix: the CodePipeline action-execution engine — the Invoke-category action dispatcher needs a StepFunctions provider that resolves StateMachineArn/ExecutionNamePrefix/InputType/Input, calls states:StartExecution, polls DescribeExecution, and maps the terminal status onto the action result, output variables and output artifact.

Traces: codepipeline__stepfunctions.step-functions-action-starts-its-state-machine-with-the-literal-input, codepipeline__stepfunctions.step-functions-file-path-input-reads-the-file-from-each-source-revision, codepipeline__stepfunctions.step-functions-action-without-state-machine-arn-rejected (the declaration refusal itself is correct; the corrected pipeline still ends 'Failed' on the same unperformed action).

## Evidence
Expected: pipeline execution status 'Succeeded'; Run action output.outputVariables == {StateMachineArn: <sm arn>, ExecutionArn: arn:<p>:states:<region>:<account>:execution:<sm name>:<ExecutionNamePrefix>-<actionExecutionId>}; the state machine lists exactly one execution named `<ExecutionNamePrefix>-<actionExecutionId>` whose input is the Literal Input verbatim; the output artifact holds output.json carrying the execution output.

Actual (all three checks): status 'Failed'; Run row output == {'outputArtifacts': [], 'executionResult': {'externalExecutionSummary': 'this emulator does not run Invoke actions provided by StepFunctions, so the action cannot be performed', 'errorDetails': {'code': 'ConfigurationError', 'message': 'this emulator does not run Invoke actions provided by StepFunctions, so the action cannot be performed'}}, 'outputVariables': {}}. In that message the whole sentence is emulator-authored text with no AWS counterpart; only the provider name 'StepFunctions' comes from the request's actionTypeId.

## Steps to Reproduce
1. Create an S3 artifact bucket (versioned) and a STANDARD state machine.
2. CreatePipeline, pipelineType V2, with a Source stage (AWS/S3 provider) and an Invoke stage holding one action with actionTypeId {category: Invoke, owner: AWS, provider: StepFunctions, version: 1} and configuration {StateMachineArn: <arn>, ExecutionNamePrefix: 'relay', InputType: 'Literal', Input: '{"token":"..."}'}.
3. Wait for the CreatePipeline-triggered execution to reach a terminal status and read GetPipelineExecution + ListActionExecutions.
4. Observe status 'Failed' and the ConfigurationError above; sfn ListExecutions on the state machine shows no execution.
