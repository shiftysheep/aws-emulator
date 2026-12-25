Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-test-execution-result-surfaces-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-test-execution-result-surfaces-refusals test-execution-result-items-end-to-end-filter-values
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListTestExecutionResultItems|2xx->4xx|$.testExecutionResults
Issue-Key: lexv2-models|ListTestExecutionResultItems|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 3ae700f186fd891b703f5cf2cde43ea081c681f1

# ListTestExecutionResultItems refuses an existing test execution with 404

> _Note: this issue was identified against the code base at commit `3ae700f186fd891b703f5cf2cde43ea081c681f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTestExecutionResultItems

## Description
Cause 1 of 1: ListTestExecutionResultItems answers HTTP 404 (resource not found) for a test set execution that exists in the emulator's own store, instead of HTTP 200 with the requested view of the execution's results.

AWS: Smithy (com.amazonaws.lexmodelsv2#ListTestExecutionResultItems) binds POST /testexecutions/{testExecutionId}/results with success code 200; the output is `testExecutionResults` (TestExecutionResultItems) plus `nextToken`, and ResourceNotFoundException (HTTP 404, "You asked to describe a resource that doesn't exist. Check the resource that you are requesting and try again.") is modelled only for a testExecutionId the service holds no execution under. The recorded responses show AWS serving 200 for an execution that has been started but has taken no turns yet: `testExecutionResults` carries ONLY the member the request's `resultFilterBy.resultTypeFilter` names — for the overall view, `overallTestResults.items` as an EMPTY list — and every other member of TestExecutionResultItems (conversationLevelTestResults, intentClassificationTestResults, intentLevelSlotResolutionTestResults, utteranceLevelTestResults) absent. An execution with no results yet is therefore an empty aggregate, not a missing resource; a 404 is reserved for an unknown testExecutionId.

Emulator: every replayed ListTestExecutionResultItems step answers HTTP 404 with no `testExecutionResults` in the body, for a testExecutionId that the same replayed session created through StartTestExecution (which answers 202 and records the execution). Replay detail for the representative step: "status: expected 200, got 404" and "$.testExecutionResults: missing (expected {'conversationLevelTestResults': None, 'intentClassificationTestResults': None, 'intentLevelSlotResolutionTestResults': None, 'overallTestResults': {'items': []}, 'utteranceLevelTestResults': None}, got None)". Both recorded steps that exercise this operation diverge the same way, including the one that only varies `conversationLevelTestResultsFilterBy.endToEndResult`, so the refusal does not depend on the filter the request asks for.

Hypothesis (not stated by the model or the recording): the read resolves no execution for the id the request path carries — either the POST /testexecutions/{testExecutionId}/results route never reaches `crate::ops::list_test_execution_result_items`, or the id the handler looks up in `state.test_executions` is not the key StartTestExecution inserted under. The handler itself serves ResourceNotFoundException with `crate::state::RESOURCE_NOT_FOUND_MESSAGE` ("Failed to retrieve resource since it does not exist") on a store miss, and the run task only mutates the record in place, so nothing in the slice deletes the execution.

Why: a client that starts a test set execution and then reads its results — the documented way to consume a Lex V2 test run — can never read them. Every view of the results (overall, conversation level, intent classification, slot resolution, utterance level) and all of its paging is unreachable, and the 404 reads to a client as "this test execution does not exist", so it stops polling and discards an execution that the service does hold.

Fix: the ListTestExecutionResultItems request path — the operation's routing/handler entry and the store lookup it does of `state.test_executions` for the `testExecutionId` path label — must resolve the execution StartTestExecution recorded, and then serve 200 with exactly the `testExecutionResults` member that `resultFilterBy.resultTypeFilter` selects, with an empty `items` list for an execution that has taken no turns. 404 ResourceNotFoundException must be served only for a testExecutionId the store holds nothing under.

Traces: lex-models-v2-test-execution-result-surfaces-refusals#task#3 and test-execution-result-items-end-to-end-filter-values#task#1 are examples of the defect, not its definition. No open issue covers this operation (list_existing_issues for "testexecution" returns none).

## Evidence
Fixture lex-models-v2-test-execution-result-surfaces-refusals, step task#3 (operation ListTestExecutionResultItems, service lexv2-models):
  expected status 200, actual status 404
  detail: "status: expected 200, got 404"
          "$.testExecutionResults: missing (expected {'conversationLevelTestResults': None, 'intentClassificationTestResults': None, 'intentLevelSlotResolutionTestResults': None, 'overallTestResults': {'items': []}, 'utteranceLevelTestResults': None}, got None)"
Same cluster, also diverging: test-execution-result-items-end-to-end-filter-values#task#1 (same operation, same 200 -> 404, same missing $.testExecutionResults).

Model evidence (smithy_query, services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json):
  ListTestExecutionResultItems http { method: POST, uri: /testexecutions/{testExecutionId}/results, code: 200 }
  output { testExecutionResults: TestExecutionResultItems, nextToken: NextToken }
  errors include ResourceNotFoundException (client, httpError 404) - "You asked to describe a resource that doesn't exist. Check the resource that you are requesting and try again."
  TestExecutionResultItems members: overallTestResults, conversationLevelTestResults, intentClassificationTestResults, intentLevelSlotResolutionTestResults, utteranceLevelTestResults

Code read: services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_test_execution_result_items.rs:218-229 returns ResourceNotFoundException with crate::state::RESOURCE_NOT_FOUND_MESSAGE when store.test_executions has no entry for input.test_execution_id; src/ops/start_test_execution.rs:328 inserts the execution under the minted id; src/state/test_execution_run.rs:506,519 only mutate that record in place.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture lex-models-v2-test-execution-result-surfaces-refusals, step task#3: after the fixture's setup has created the bot, bot alias/locale, test set and has started a test set execution (StartTestExecution -> 202, testExecutionId X), send POST /testexecutions/X/results with resultFilterBy.resultTypeFilter selecting the overall view.
3. Observed: HTTP 404 with no testExecutionResults in the body.
4. Expected (recorded AWS response): HTTP 200 with testExecutionResults.overallTestResults.items = [] and the other TestExecutionResultItems members absent.
5. test-execution-result-items-end-to-end-filter-values#task#1 reproduces the same 200 -> 404 with resultFilterBy.conversationLevelTestResultsFilterBy.endToEndResult set.
