Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.failed-variable-check-rule-reports-error-details
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.failed-variable-check-rule-reports-error-details|run#26|AssertionError|assert result.get("externalExecutionSummary") == (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: ae1018a785e73946426f2b5e67cf1054379ab0a8

# codepipeline: a failed VariableCheck rule reports a re-worded externalExecutionSummary instead of AWS's "VariableCheck rule failed for the operator ..." sentence

> _Note: this issue was identified against the code base at commit `ae1018a785e73946426f2b5e67cf1054379ab0a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRuleExecutions

## Description
Cause 1 of 1: the summary a failed AWS/VariableCheck stage-condition rule publishes in its rule execution result is the emulator's own sentence, not AWS's.

AWS: a V2 pipeline stage with a beforeEntry condition containing an AWS/VariableCheck rule (configuration Variable / Value / Operator) evaluates the resolved variable against Value. When the comparison does not hold, the rule execution ends Failed and ListRuleExecutions reports, under ruleExecutionDetails[].output.executionResult, errorDetails {code: "JobFailed"} and an externalExecutionSummary of the form:
  "VariableCheck rule failed for the operator <Operator>. Expected the value <Value> but instead got <resolved Variable>"
Fixed text: "VariableCheck rule failed for the operator ", ". Expected the value " and " but instead got ". Variable parts, all taken from the request's rule configuration and the execution's resolved variables: <Operator> is the rule's configured Operator (EQ here), <Value> is the rule's configured Value, and <resolved Variable> is the value the rule's Variable reference (e.g. #{SourceVariables.ObjectKey}) resolved to for that execution. The matching sibling rule's result is the fixed sentence "VariableCheck rule succeeded." Smithy: RuleExecutionResult.externalExecutionSummary (target ExternalExecutionSummary) is documented only as "The external provider summary for the rule execution", and ErrorDetails.code/message carry the classification — the wording itself is recorded behavior only, per the VariableCheck rule reference (https://docs.aws.amazon.com/codepipeline/latest/userguide/rule-reference-VariableCheck.html) the check cites.

Emulator: the rule does fail and does carry errorDetails {code: "JobFailed"} (those assertions passed), but externalExecutionSummary reads:
  "The VariableCheck rule compared the variable value src/app.zip with src/other.zip using the EQ operator, which does not hold."
That is a different sentence entirely — different fixed text, different ordering of the two values (it puts the resolved variable first and the expected Value second, the opposite of AWS), and a trailing clause AWS does not emit.

Why: the summary is the only human- and machine-readable explanation a stage-condition failure surfaces. A client that greps or parses it to tell which side of the comparison was expected and which was observed — a CI gate, a notification formatter, or a test asserting the documented sentence — reads the wrong operand as the expected value, or matches nothing at all and reports an unexplained gate failure.

Fix: belongs in the VariableCheck rule evaluator in the codepipeline crate — the code that builds the RuleExecutionResult for a failed condition rule, which then feeds the ListRuleExecutions serializer. The success-path sentence ("VariableCheck rule succeeded.") should be checked against AWS at the same time, since the check asserts it immediately after and was never reached.

Traces: codepipeline.failed-variable-check-rule-reports-error-details.

## Evidence
Check codepipeline.failed-variable-check-rule-reports-error-details, assertion at line 267 of check_codepipeline_failed_variable_check_rule_reports_error_details.py:

  assert result.get("externalExecutionSummary") == (
      f"VariableCheck rule failed for the operator EQ. Expected the value {wrong_key} "
      f"but instead got {source_key}")

Expected (AWS, with Operator=EQ, Value=src/other.zip, resolved Variable=src/app.zip):
  "VariableCheck rule failed for the operator EQ. Expected the value src/other.zip but instead got src/app.zip"

Actual (emulator):
  AssertionError: the failed rule's summary is 'The VariableCheck rule compared the variable value src/app.zip with src/other.zip using the EQ operator, which does not hold.'

Everything up to this point matched: the execution ended Failed, both rules (KeyMatches, KeyDiffers) were listed, KeyDiffers read Failed, and its errorDetails were {"code": "JobFailed"}. Only the summary text diverges. The specific keys above are this run's values filling the template, not part of the requirement.

## Steps to Reproduce
1. Create an S3 bucket with versioning enabled and put a zip at key src/app.zip.
2. Create a V2 codepipeline whose Source stage has an AWS/S3 source action (S3ObjectKey=src/app.zip, PollForSourceChanges=false) with namespace SourceVariables and output artifact Src.
3. Give the second stage ("Gate") a beforeEntry condition with result FAIL and two AWS/VariableCheck rules, each with configuration {Variable: "#{SourceVariables.ObjectKey}", Operator: "EQ", Value: ...} — one with Value=src/app.zip (matches) and one with Value=src/other.zip (does not).
4. Let the pipeline's initial execution run to a terminal status; it ends Failed.
5. Call ListRuleExecutions(pipelineName, filter={pipelineExecutionId}) and read ruleExecutionDetails for the mismatching rule: output.executionResult.externalExecutionSummary is the emulator's "The VariableCheck rule compared the variable value ... which does not hold." sentence instead of AWS's "VariableCheck rule failed for the operator EQ. Expected the value src/other.zip but instead got src/app.zip".
