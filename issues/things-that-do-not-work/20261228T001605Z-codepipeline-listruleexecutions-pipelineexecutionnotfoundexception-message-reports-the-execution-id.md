Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.list-rule-executions-unknown-execution-rejected
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.list-rule-executions-unknown-execution-rejected|run#19|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: a9c2f4f95c437fd63e428e52e52e346d7e7660c7

# codepipeline ListRuleExecutions PipelineExecutionNotFoundException message reports the execution id as 'null' instead of the id the filter named

> _Note: this issue was identified against the code base at commit `a9c2f4f95c437fd63e428e52e52e346d7e7660c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRuleExecutions

## Description
Cause 1 of 1: ListRuleExecutions refuses a filter that names a pipeline execution the pipeline never ran with the right error, but formats the error message with a literal placeholder in the execution-id slot instead of the id the request carried. Failing check: codepipeline.list-rule-executions-unknown-execution-rejected.

AWS: Smithy (com.amazonaws.codepipeline#ListRuleExecutions) models PipelineExecutionNotFoundException (client error, HTTP 400) and documents it as "The pipeline execution was specified in an invalid format or cannot be found, or an execution ID does not belong to the specified pipeline"; the input member `filter` targets RuleExecutionFilter, whose `pipelineExecutionId` is the id being resolved. AWS answers HTTP 400 with code PipelineExecutionNotFoundException and the message template "Pipeline Execution with id '<pipelineExecutionId>' does not exist in pipeline with name '<pipelineName>'". Fixed text: "Pipeline Execution with id '", "' does not exist in pipeline with name '", "'". Variable parts: the execution id taken from the request's filter (`filter.pipelineExecutionId`, or `filter.latestInPipelineExecution.pipelineExecutionId`) and the pipeline name taken from the request's required `pipelineName`. The recorded id/pipeline-name values are per-run and are NOT part of the requirement — only that both slots are filled from the request.

Emulator: the status (400), the error code (PipelineExecutionNotFoundException), and the pipeline-name slot are correct, but the execution-id slot is filled with the literal string `null` rather than the id the filter named, e.g. "Pipeline Execution with id 'null' does not exist in pipeline with name '<pipelineName>'". The surrounding behavior is otherwise right: the pipeline's own run is listed (one Gate/ReleaseIsGo rule evaluation) and the refused read leaves that listing unchanged, so this is purely the message's variable substitution.

Why: a client that parses or logs the refusal cannot tell WHICH execution id was rejected. Callers that resolve several filters (or that echo the AWS message to an operator, or match the id in the message to correlate a retry) see the same undiagnosable 'null' for every unknown id, and any assertion or regex on the documented message template fails against the emulator.

Fix: belongs in the ListRuleExecutions handler's error construction — the execution-id argument of the PipelineExecutionNotFoundException message formatter must be the id resolved from the request's filter (the value already in scope in the loop over the filtered ids), not the unresolved placeholder constant. The same formatter wording is shared with ListActionExecutions, so check that call site resolves the id from its request too.

Traces: codepipeline.list-rule-executions-unknown-execution-rejected. Handler: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_rule_executions.rs lines 251-272 (the `crate::state::UNRESOLVED_EXECUTION_ID` argument at line 264, inside the loop that already holds `execution_id`).

## Evidence
Check codepipeline.list-rule-executions-unknown-execution-rejected, assertion at line 229 of check_codepipeline_list_rule_executions_unknown_execution_rejected.py:

Expected (AWS): ('PipelineExecutionNotFoundException', "Pipeline Execution with id '<the uuid the filter named>' does not exist in pipeline with name '<the pipeline's name>'")
Actual (emulator): ('PipelineExecutionNotFoundException', "Pipeline Execution with id 'null' does not exist in pipeline with name 'sim2real-cpl-42505b002a48'")

AssertionError: unexpected refusal for an id the pipeline never ran: ('PipelineExecutionNotFoundException', "Pipeline Execution with id 'null' does not exist in pipeline with name 'sim2real-cpl-42505b002a48'")

The HTTP status (400) and the error code match AWS; only the execution-id slot of the message diverges — it carries the literal 'null' rather than the request's filter id. Source: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/list_rule_executions.rs:264 passes crate::state::UNRESOLVED_EXECUTION_ID into crate::state::pipeline_execution_not_found_message while the loop variable `execution_id` (line 251) holds the id the filter actually named.

## Steps to Reproduce
1. Create an S3 artifact store bucket and a versioned source bucket; upload a zip as the source object.
2. Create a CodePipeline service role allowing s3 read/write on both buckets.
3. CreatePipeline with pipelineType V2, executionMode SUPERSEDED, a variable `release` defaulting to 'hold', an S3 Source stage, and a 'Gate' stage with a beforeEntry condition (result FAIL) carrying a VariableCheck rule 'ReleaseIsGo' (Variable '#{variables.release}', Value 'go', Operator EQ).
4. StartPipelineExecution and wait for the run to end Failed (the entry condition fails).
5. Call ListRuleExecutions(pipelineName=<name>, filter={'pipelineExecutionId': <the run id>}) — this correctly returns the one Gate/ReleaseIsGo record.
6. Call ListRuleExecutions(pipelineName=<name>, filter={'pipelineExecutionId': <a uuid the pipeline never ran>}).
   Expected: 400 PipelineExecutionNotFoundException, message "Pipeline Execution with id '<that uuid>' does not exist in pipeline with name '<name>'".
   Actual: 400 PipelineExecutionNotFoundException, message "Pipeline Execution with id 'null' does not exist in pipeline with name '<name>'".
