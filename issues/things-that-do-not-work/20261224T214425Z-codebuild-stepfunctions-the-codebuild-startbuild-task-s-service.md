Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__stepfunctions.start-build-task-on-a-missing-project-is-caught-by-its-error-name-rejected
Issue-Key: codebuild__stepfunctions.start-build-task-on-a-missing-project-is-caught-by-its-error-name-rejected|run#21|AssertionError|assert len(request_id) >= 16, f"cause trailer carries a request id of shape {request_id!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 2b114f3d20ff626c78a99cd13c5569d6a29996f9

# codebuild__stepfunctions: the codebuild:startBuild task's service-exception Cause trailer omits the Request ID field

> _Note: this issue was identified against the code base at commit `2b114f3d20ff626c78a99cd13c5569d6a29996f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: a Task state's optimized `arn:aws:states:::codebuild:startBuild` integration that fails on a non-existent project produces a Cause whose service trailer has no `Request ID` field.

AWS: StartBuild on a project that does not exist is refused with CodeBuild's modeled ResourceNotFoundException (Smithy: codebuild StartBuild errors = AccountLimitExceededException | InvalidInputException | ResourceNotFoundException; ResourceNotFoundException errorKind client, httpError 400). Step Functions surfaces that refusal on the Task as error `CodeBuild.ResourceNotFoundException` with a Cause of the standard AWS-SDK service-exception form:
`Project cannot be found: <project ARN> (Service: AWSCodeBuild; Status Code: 400; Error Code: ResourceNotFoundException; Request ID: <request id>; Proxy: null)`.
Fixed text of that template: the sentence prefix `Project cannot be found: `, and the trailer keys/values `Service: AWSCodeBuild`, `Status Code: 400`, `Error Code: ResourceNotFoundException`, `Request ID: `, `Proxy: null`, joined by `; ` inside one parenthesis. Variable parts taken from the request and from state: the project ARN (partition/region/account of the request and the ProjectName the task passed), and the request id of the refused CodeBuild call — an opaque per-call id, so only its presence and shape (a non-empty id of at least 16 characters) is a requirement, never its literal value.

Emulator: the Cause is produced with the sentence and the rest of the trailer, but the `Request ID` key is absent (or empty) — the check's parse of the trailer reads a request id of shape `''` while every other trailer field is present enough to reach that assertion. Everything else in the scenario behaves: the control execution starts a build, the missing project is caught by `CodeBuild.ResourceNotFoundException`, and the catch routes.

Why: clients and operators parse this trailer. Support tooling, log scrapers and retry logic key on `Request ID` to correlate a Step Functions task failure with the underlying service call; a trailer without it cannot be correlated, and any client that extracts the field (regex or split on `Request ID: `) gets no match or an empty string where AWS always gives an id.

Fix: in the Step Functions optimized `codebuild:startBuild` integration's error-to-Cause builder — it must carry the request id of the refused downstream call into the trailer; if the id is not available there, the CodeBuild error path must surface one (the `x-amzn-RequestId` of the refused response) for the integration to copy.

Traces: codebuild__stepfunctions.start-build-task-on-a-missing-project-is-caught-by-its-error-name-rejected.

## Evidence
Expected (AWS): Cause = `Project cannot be found: arn:<partition>:codebuild:<region>:<account>:project/<name> (Service: AWSCodeBuild; Status Code: 400; Error Code: ResourceNotFoundException; Request ID: <>=16-char id>; Proxy: null)`; the parsed trailer is {Service: AWSCodeBuild, Status Code: 400, Error Code: ResourceNotFoundException, Proxy: null} plus a non-empty Request ID.

Actual (emulator): AssertionError at check line 276 — `cause trailer carries a request id of shape ''`, i.e. the trailer parsed out of the Cause contains no `Request ID` entry at all. Error name and routing were correct (`CodeBuild.ResourceNotFoundException`, Catch taken), so only the trailer field diverges.

## Steps to Reproduce
1. Create a CodeBuild project P and a STANDARD state machine with one Task on `arn:aws:states:::codebuild:startBuild`, Parameters {"ProjectName.$": "$.project"}, and a Catch on ["CodeBuild.ResourceNotFoundException"] with ResultPath $.caught routing to a Pass that emits $.caught.Error and $.caught.Cause.
2. StartExecution with input {"project": "<a project name that was never created>"} and poll DescribeExecution to a terminal status.
3. Read the execution output's `cause` and split it at " (Service: ": the parenthesised trailer contains Service/Status Code/Error Code/Proxy but no `Request ID: <id>` field.
4. AWS returns the same sentence and trailer WITH `Request ID: <id>` (an opaque id of at least 16 characters).
