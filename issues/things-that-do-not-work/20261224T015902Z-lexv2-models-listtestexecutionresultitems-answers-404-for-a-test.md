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
Issue-Commit: 742447c51da7a1472ce7450defca356b5f277ab6

# lexv2-models ListTestExecutionResultItems answers 404 for a test execution the service holds instead of the 200 result view

> _Note: this issue was identified against the code base at commit `742447c51da7a1472ce7450defca356b5f277ab6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTestExecutionResultItems

## Description
Cause 1 of 1: ListTestExecutionResultItems refuses a read of a test set execution that this service itself recorded, answering HTTP 404 with no result view at all, where AWS answers HTTP 200 with the requested view of the execution's results.

AWS: Smithy model (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/...json) — operation ListTestExecutionResultItems, POST /testexecutions/{testExecutionId}/results, success status 200, output ListTestExecutionResultItemsResponse { testExecutionResults: TestExecutionResultItems, nextToken: NextToken }. TestExecutionResultItems carries the five views overallTestResults / conversationLevelTestResults / intentClassificationTestResults / intentLevelSlotResolutionTestResults / utteranceLevelTestResults, and only the view the required resultFilterBy.resultTypeFilter names is populated; the other members are absent. The modelled ResourceNotFoundException (HTTP 404, "You asked to describe a resource that doesn't exist. Check the resource that you are requesting and try again.") is for a testExecutionId the service holds no execution under — NOT for an execution it just handed out. A run that has produced no result rows yet is still a 200: the named view is served with an EMPTY items list (the recording shows testExecutionResults.overallTestResults.items = [] and the four sibling views null), not a refusal.

Emulator: the same request is answered HTTP 404 and the response carries no testExecutionResults member at all. The handler's only 404 path is the branch that reports a test execution the store does not hold, which words the refusal with this service's resource-absent sentence — fixed text "Failed to retrieve resource since it does not exist", with no variable part (crate::state::RESOURCE_NOT_FOUND_MESSAGE). Hypothesis: the execution recorded by StartTestExecution is not visible to this read under the testExecutionId that start handed out (or the operation's /testexecutions/{testExecutionId}/results route is not reached at all, in which case the 404 is a routing refusal rather than the modelled ResourceNotFoundException) — the replay only establishes that a 200 result view became a 404.

Why: a client that starts a test set execution and then polls its results — the documented flow for reading test-set results — can never read them. Every result view (overall tally, per-conversation items, per-intent and per-slot tallies, utterance-level turns) is unreachable, the paginated nextToken walk over them never begins, and an SDK caller sees ResourceNotFoundException for a testExecutionId the service's own StartTestExecution response returned, so the failure looks like a client bug rather than a missing result set. Tooling that distinguishes "no results yet" (200 with an empty items list) from "no such execution" (404) draws the wrong conclusion and gives up.

Fix: ListTestExecutionResultItems' handler and the test-execution state it reads — the store lookup that decides between the result view and the resource-absent refusal must find every execution StartTestExecution recorded, and a found execution with no result rows must be served 200 with the requested view holding an empty items list rather than a 404. If the request never reaches the handler, the operation's route binding for POST /testexecutions/{testExecutionId}/results is what is missing.

Traces: lex-models-v2-test-execution-result-surfaces-refusals#task#3 (representative) and test-execution-result-items-end-to-end-filter-values#task#1 — both expected 200, both got 404.

## Evidence
Replay cluster service=lexv2-models|ListTestExecutionResultItems|status=200->404|keys=$.testExecutionResults,status (2 affected steps).
Expected (recorded AWS): HTTP 200, body $.testExecutionResults = {"overallTestResults": {"items": []}, "conversationLevelTestResults": null, "intentClassificationTestResults": null, "intentLevelSlotResolutionTestResults": null, "utteranceLevelTestResults": null}.
Actual (emulator): HTTP 404; $.testExecutionResults missing (got None).
Replay detail verbatim: "status: expected 200, got 404\n$.testExecutionResults: missing (expected {'conversationLevelTestResults': None, 'intentClassificationTestResults': None, 'intentLevelSlotResolutionTestResults': None, 'overallTestResults': {'items': []}, 'utteranceLevelTestResults': None}, got None)".
Affected steps: lex-models-v2-test-execution-result-surfaces-refusals#task#3, test-execution-result-items-end-to-end-filter-values#task#1.
The only 404 the handler can author is ResourceNotFoundException carrying the fixed sentence "Failed to retrieve resource since it does not exist" (no variable part), which is the service's statement for a resource it does not hold — wrong for an execution it recorded.
Note: no open issue owns this replay key (the replay reports owned_by empty and no blocking stub); the nearby open issues 20261216T213422Z-lexv2-models-10-net-new-causes-refusals-aws.md and 20261218T104945Z-lexv2-models-describeimport-of-a-deleted-import-answers.md concern other operations' refusal wording, not this read.

## Steps to Reproduce
1. Replay fixture lex-models-v2-test-execution-result-surfaces-refusals against the emulator and observe step task#3; likewise fixture test-execution-result-items-end-to-end-filter-values step task#1.
2. Equivalently, by hand: StartTestExecution with a READY testSetId and a target bot alias/locale the store holds, and note the testExecutionId in the 202 response.
3. POST /testexecutions/<thatTestExecutionId>/results with body {"resultFilterBy": {"resultTypeFilter": "OVERALL_RESULTS"}}.
4. Observe HTTP 404 with no testExecutionResults member. Expected: HTTP 200 with testExecutionResults.overallTestResults.items present (an empty list while the run has produced no rows) and the other four views absent.
