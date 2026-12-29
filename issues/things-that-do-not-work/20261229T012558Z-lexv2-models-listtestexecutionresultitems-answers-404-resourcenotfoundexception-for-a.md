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
Issue-Commit: 927bb94851b0fb3e5e4e23f59f47b239a9532a66

# lexv2-models ListTestExecutionResultItems answers 404 ResourceNotFoundException for a test execution the store holds instead of 200 with testExecutionResults

> _Note: this issue was identified against the code base at commit `927bb94851b0fb3e5e4e23f59f47b239a9532a66`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTestExecutionResultItems

## Description
Cause 1 of 1: a valid ListTestExecutionResultItems read of a test set execution that the control plane is holding is refused as a resource that does not exist, so no view of a test execution's results can ever be read.

AWS: Smithy: ListTestExecutionResultItems, POST /testexecutions/{testExecutionId}/results, success status 200, output ListTestExecutionResultItemsResponse { testExecutionResults: TestExecutionResultItems, nextToken: NextToken }. Input members: testExecutionId (@httpLabel, required, Id @length 10..10, @pattern ^[0-9a-zA-Z]+$) and resultFilterBy (required, TestExecutionResultFilterBy { resultTypeFilter required, conversationLevelTestResultsFilterBy }). Modelled errors: InternalServerException (500), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429), ValidationException (400). ResourceNotFoundException is documented as "You asked to describe a resource that doesn't exist. Check the resource that you are requesting and try again." — i.e. it is reserved for a testExecutionId the account holds NO execution under. For a testExecutionId that DOES resolve, AWS answers 200 and populates exactly the one member of testExecutionResults that resultFilterBy.resultTypeFilter selected, leaving the other four members absent; the selected member's `items` list is legitimately EMPTY when the execution has not yet graded any turn. The recorded responses show precisely that: HTTP 200 with $.testExecutionResults = {overallTestResults: {items: []}} and conversationLevelTestResults / intentClassificationTestResults / intentLevelSlotResolutionTestResults / utteranceLevelTestResults all absent.

Emulator: the same request is answered HTTP 404 with no $.testExecutionResults member at all (replay: "status: expected 200, got 404" and "$.testExecutionResults: missing"). The 404 is the operation's ResourceNotFoundException, whose message is this service's fixed, variable-free sentence "Failed to retrieve resource since it does not exist" (crate::state::RESOURCE_NOT_FOUND_MESSAGE) — the whole message is fixed text, it interpolates nothing from the request or from state. So the emulator is classifying a test execution it is holding as one it is not. Note the refusal paths of the same operation are reached correctly (the ValidationException steps of the same fixture pass), so only the success path is affected — the operation never serves a 200 for any of the five resultTypeFilter views.

Hypothesis: the handler resolves the execution with `store.test_executions.get(&input.test_execution_id)` after all request-shape validation has run, and that lookup misses for an execution that StartTestExecution recorded and that DescribeTestExecution/ListTestExecutions report — i.e. the key the read looks under does not match the key the start inserted under, or the record is no longer present by the time the read runs. The replay evidence establishes the status/body divergence; this sentence about the mechanism is a hypothesis, not something the model or the recording states.

Why: a client that starts a test set execution and then reads its results — the entire Lex V2 test-workbench grading flow — gets a 404 for an execution it just created and can still describe. ResourceNotFoundException is a non-retryable client error, so SDKs and polling loops treat it as "the execution is gone" and abort rather than retry; no caller can ever obtain overallTestResults, conversationLevelTestResults, intentClassificationTestResults, intentLevelSlotResolutionTestResults or utteranceLevelTestResults, and paging through them (nextToken) is unreachable too. It also makes a genuinely-missing testExecutionId indistinguishable from an existing one.

Fix: the ListTestExecutionResultItems handler's execution resolution — the store lookup that gates the success path and the ResourceNotFoundException it falls through to — so that a testExecutionId the test-execution store holds is served the modelled 200 with exactly the resultFilterBy-selected member of testExecutionResults populated (an empty `items` list where the run has graded no turns yet), and 404 ResourceNotFoundException with "Failed to retrieve resource since it does not exist" is answered only for an id the store genuinely holds no execution under.

Traces: lex-models-v2-test-execution-result-surfaces-refusals#task#3 (the representative) and test-execution-result-items-end-to-end-filter-values#task#1. Handler: services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_test_execution_result_items.rs lines 217-229 (the `store.test_executions.get(...)` miss that returns ResourceNotFoundException) and lines 289-292 (the 200 answer that is never reached); the writer it has to agree with is src/ops/start_test_execution.rs line 328 (`store.test_executions.insert(...)`); the sentence is src/state.rs line 1056.

## Evidence
Fixture lex-models-v2-test-execution-result-surfaces-refusals, step task#3 (cluster also covers test-execution-result-items-end-to-end-filter-values#task#1), operation ListTestExecutionResultItems, verdict mismatch.

Expected (recorded AWS): HTTP 200, body $.testExecutionResults = {"conversationLevelTestResults": null, "intentClassificationTestResults": null, "intentLevelSlotResolutionTestResults": null, "overallTestResults": {"items": []}, "utteranceLevelTestResults": null}.

Actual (emulator): HTTP 404, $.testExecutionResults missing (None). The 404 body is the operation's modelled ResourceNotFoundException carrying this service's fixed sentence "Failed to retrieve resource since it does not exist" — entirely fixed text with no variable part, so nothing of the request or of state appears in it.

Replay detail, verbatim:
  status: expected 200, got 404
  $.testExecutionResults: missing (expected {'conversationLevelTestResults': None, 'intentClassificationTestResults': None, 'intentLevelSlotResolutionTestResults': None, 'overallTestResults': {'items': []}, 'utteranceLevelTestResults': None}, got None)

divergence_key: service=lexv2-models|ListTestExecutionResultItems|status=200->404|keys=$.testExecutionResults,status

The Smithy model binds success status 200 to this operation and reserves 404/ResourceNotFoundException for a resource that does not exist; the execution being read was recorded by StartTestExecution in the same fixture, so 404 is the wrong classification. No open lexv2-models issue covers this operation (the open ones concern CloudFormation resource policies, descriptive bot-builder generation, DescribeBotRecommendation URLs, and lexv2-runtime dialog code hooks / slot `shape`), and the cluster reported no owning issue and no stub.

## Steps to Reproduce
1. Boot the emulator and replay the bound wire corpus: replay_wire_corpus().
2. Fixture lex-models-v2-test-execution-result-surfaces-refusals, step task#3 — the fixture's earlier steps establish a bot, a built DRAFT locale, a bot alias, an imported test set and a started test execution, and exercise the operation's ValidationException refusals (those steps pass).
3. At task#3 the fixture issues POST /testexecutions/{testExecutionId}/results for the testExecutionId StartTestExecution returned, with resultFilterBy.resultTypeFilter = "Overall".
4. Observe HTTP 404 ResourceNotFoundException ("Failed to retrieve resource since it does not exist") instead of HTTP 200 with testExecutionResults.overallTestResults.items = [].
5. The same divergence reproduces at fixture test-execution-result-items-end-to-end-filter-values, step task#1, which exercises the conversation-level view with resultFilterBy.conversationLevelTestResultsFilterBy.endToEndResult set.
6. Cross-check that the execution really is held: DescribeTestExecution / ListTestExecutions for the same testExecutionId answer 200 and report the record.
