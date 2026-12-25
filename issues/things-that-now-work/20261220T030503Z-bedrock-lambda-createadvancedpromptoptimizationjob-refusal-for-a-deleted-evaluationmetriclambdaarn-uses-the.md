Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected
Issue-Key: bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected|run#19|AssertionError|assert (code, head) == ("ValidationException", expected), (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f1304ee68cb70d40de5d977301607e70afd372a8

# CreateAdvancedPromptOptimizationJob refusal for a deleted evaluationMetricLambdaArn uses the wrong message wording

> _Note: this issue was identified against the code base at commit `f1304ee68cb70d40de5d977301607e70afd372a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAdvancedPromptOptimizationJob

## Description
REOPENS 20261216T195316Z-bedrock-lambda-prompt-optimization-lambda-evaluator-config-is-not-validated.md: its fix left the call refused with a message that diverges from AWS's wording. The refusal now happens (ValidationException, so cause 1 of that issue's class of defect is otherwise closed), but the message text the emulator serves is not the text AWS serves for this error class.

Cause 1 of 1: the ValidationException message for an unreachable evaluationMetricLambdaArn is worded differently from AWS's.
AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) models CreateAdvancedPromptOptimizationJob POST /advanced-prompt-optimization-jobs with error ValidationException (client, httpError 400); the model does not state the message text, so recorded behavior only: when an entry's evaluationMetricLambdaArn names a function that does not exist, the create is refused 400 ValidationException with the message "Entry <i> evaluationMetricLambdaArn is not accessible: Cannot access Lambda function '<arn>': Function not found: <arn>:$LATEST". Fixed text: "Entry ", " evaluationMetricLambdaArn is not accessible: Cannot access Lambda function '", "': Function not found: ", ":$LATEST". Variable parts: <i>, the zero-based ordinal of the offending entry in the input config, and <arn>, the evaluationMetricLambdaArn taken verbatim from the request — note the ARN is single-quoted in the first clause and bare-plus-":$LATEST" in the second.
Emulator: same status and same error code, but the message reads "Entry 0 evaluationMetricLambdaArn is not accessible: Cannot access Lambda function <arn>. Error: Function not found: <arn> (Service: Lambda, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: 1)". Three divergences in fixed text: (a) the ARN in the first clause is not wrapped in single quotes, (b) ". Error: " appears where AWS has "': ", and (c) the ARN in the "Function not found: " clause lacks the ":$LATEST" unqualified-version suffix. It additionally appends a raw SDK/service tail "(Service: Lambda, Status Code: 404, Request ID: ...) (SDK Attempt Count: 1)"; the per-run request id inside that tail is not itself a requirement and the check tolerates the tail, but the asserted head still diverges on (a), (b) and (c).
Why: a client that matches or surfaces this refusal — error-message parsing in CI, a wizard that extracts the offending ARN, or a test asserting the documented text — reads a different string against the emulator than against AWS, and the missing ":$LATEST" hides which function version was resolved. The refusal is classified correctly, so only the human/parsed text is wrong; impact is confined to clients that read the message.
Fix: the message formatting in CreateAdvancedPromptOptimizationJob's validation of evaluationMetricLambdaArn (the Lambda-resolution failure path in the bedrock control-plane handler) — emit AWS's template with the entry index and request ARN substituted, and do not pass the downstream SDK exception's rendering through verbatim.
Traces: bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected.

## Evidence
Check bedrock__lambda.prompt-optimization-job-naming-a-deleted-lambda-metric-rejected, assertion at line 271 of the check:
AssertionError: refusal was ('ValidationException', 'Entry 0 evaluationMetricLambdaArn is not accessible: Cannot access Lambda function arn:aws:lambda:<region>:<account>:function:<fn>. Error: Function not found: arn:aws:lambda:<region>:<account>:function:<fn> (Service: Lambda, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: 1)'), expected ValidationException "Entry 0 evaluationMetricLambdaArn is not accessible: Cannot access Lambda function 'arn:aws:lambda:<region>:<account>:function:<fn>': Function not found: arn:aws:lambda:<region>:<account>:function:<fn>:$LATEST"

Expected (AWS): quoted ARN, "': " separator, ":$LATEST" suffix on the not-found ARN.
Actual (emulator): unquoted ARN, ". Error: " separator, no ":$LATEST" suffix, plus an appended "(Service: Lambda, Status Code: 404, Request ID: ...) (SDK Attempt Count: 1)" tail.
Status (400) and error code (ValidationException) match; only the message text diverges. The account/region/function-name/request-id values above are per-run and are not part of the requirement — the template is.

## Steps to Reproduce
1. Create an IAM role assumable by lambda.amazonaws.com and a python3.13 Lambda function with it; wait for the function to become Active and grant bedrock.amazonaws.com lambda:InvokeFunction on it.
2. Put a prompt-optimization template object in S3 whose evaluationMetricLambdaArn is that function's ARN and which carries customEvaluationMetricLabel.
3. DeleteFunction on that function and poll GetFunction until it answers ResourceNotFoundException.
4. Call bedrock CreateAdvancedPromptOptimizationJob with inputConfig.s3Uri pointing at that object, an outputConfig s3Uri and one modelConfigurations entry.
5. Read Error.Code and Error.Message from the ClientError: the code is ValidationException as AWS gives, but the message is not AWS's "Entry 0 evaluationMetricLambdaArn is not accessible: Cannot access Lambda function '<arn>': Function not found: <arn>:$LATEST".
