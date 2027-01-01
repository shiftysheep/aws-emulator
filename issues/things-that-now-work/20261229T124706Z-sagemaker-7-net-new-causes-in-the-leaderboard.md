Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.add-candidate-rag-dimension-without-its-pair-rejected sagemaker.add-candidate-rag-number-of-results-out-of-range-rejected sagemaker.add-candidate-repeated-dimension-key-rejected sagemaker.add-candidate-unsupported-dimension-key-rejected sagemaker.list-candidates-metric-sort-without-sort-metric-rejected sagemaker.list-candidates-next-token-with-changed-sort-order-rejected sagemaker.list-candidates-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.add-candidate-rag-dimension-without-its-pair-rejected|_refused#5|AssertionError|raise AssertionError(f"AddCandidate accepted dimensions {dims!r}: {answer!r}")
Issue-Key: sagemaker.add-candidate-rag-number-of-results-out-of-range-rejected|_refused#8|AssertionError|raise AssertionError(f"AddCandidate accepted dimensions {dims!r}: {answer!r}")
Issue-Key: sagemaker.add-candidate-repeated-dimension-key-rejected|_refused#6|AssertionError|raise AssertionError(f"AddCandidate accepted dimensions {dims!r}: {answer!r}")
Issue-Key: sagemaker.add-candidate-unsupported-dimension-key-rejected|_refused#6|AssertionError|raise AssertionError(f"AddCandidate accepted dimensions {dims!r}: {answer!r}")
Issue-Key: sagemaker.list-candidates-metric-sort-without-sort-metric-rejected|run#16|AssertionError|assert (code, message) == ("ValidationException", want), (
Issue-Key: sagemaker.list-candidates-next-token-with-changed-sort-order-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: sagemaker.list-candidates-unissued-next-token-rejected|run#12|AssertionError|assert (code, message) == ("ValidationException", "Unsupported NextToken version."), (
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# sagemaker: 7 net-new causes in the leaderboard candidate surface — AddCandidate applies none of the documented Dimensions rules, and ListCandidates' pagination/sort refusals diverge

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddCandidate

## Description
7 net-new causes across AddCandidate and ListCandidates. Causes 1-4 are four separate validation rules of LeaderboardCustomerModelConfig.Dimensions that AddCandidate does not apply at all (every one of them is answered HTTP 200 with a CandidateId); causes 5-7 are three ListCandidates refusals that are miscoded or misworded. Note: open issue 20261225T085906Z-sagemaker-addcandidate-stub.md asks for AddCandidate to be implemented at all — the operation now answers 200, and the report marks none of these checks ALREADY FILED or OWNED, so that issue does not cover the validation rules below.

AWS, shared by causes 1-4: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) documents the Dimensions contract on LeaderboardCustomerModelConfig itself: "Dimensions supports the following keys. If you specify another key, AddCandidate returns a ValidationException error", and lists RAG_KNOWLEDGE_BASE_ARN, RAG_NUMBER_OF_RESULTS ("from 1 to 100, with no leading zeros. Required when you specify RAG_KNOWLEDGE_BASE_ARN"), RAG_PROMPT_TEMPLATE_ARN, RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME and PROMPT_TEMPLATE_ARN; the Dimensions member doc adds "Each key can appear at most once" and the list itself carries @uniqueItems with @length 0..50. AddCandidate's modelled errors are ConflictException, ResourceLimitExceeded and ResourceNotFound, so ValidationException is the service-common error and the exact sentences below are recorded behavior.

Cause 1 of 7: RAG_KNOWLEDGE_BASE_ARN and RAG_NUMBER_OF_RESULTS must be given together. Failing check: sagemaker.add-candidate-rag-dimension-without-its-pair-rejected.
AWS: either one alone is refused HTTP 400 ValidationException; with only the knowledge base the message is `Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set.` and with only the count it is the mirror sentence for the other key. Fixed text: the whole sentence apart from the two dimension KEY names, which are the dimension keys present/absent in the request.
Emulator: HTTP 200 with a CandidateId.

Cause 2 of 7: RAG_NUMBER_OF_RESULTS must be an integer 1..100 with no leading zeros. Failing check: sagemaker.add-candidate-rag-number-of-results-out-of-range-rejected.
AWS: values '0', '101' and '05' are each refused HTTP 400 ValidationException with `Dimension RAG_NUMBER_OF_RESULTS has an invalid value.` — fixed text apart from the dimension key name; the value itself is NOT echoed. '1' and '100' are accepted and are stored verbatim (ListCandidates reports them back as '1' and '100').
Emulator: HTTP 200 with a CandidateId for '0' (and for the other out-of-range forms).

Cause 3 of 7: a dimension key given twice is refused. Failing check: sagemaker.add-candidate-repeated-dimension-key-rejected.
AWS: `Dimension key RAG_NUMBER_OF_RESULTS appears more than once.` — fixed text apart from the repeated key name, taken from the request. The refused call must also add NO evaluation result to the candidate its first occurrence would name: after the refusal that candidate still holds only the results of the accepted calls.
Emulator: HTTP 200 with a CandidateId.

Cause 4 of 7: an unsupported dimension key is refused and the supported set is named. Failing check: sagemaker.add-candidate-unsupported-dimension-key-rejected.
AWS: `Unsupported dimension key: RAG_TOP_K. Supported keys: RAG_KNOWLEDGE_BASE_ARN, RAG_PROMPT_TEMPLATE_ARN, RAG_NUMBER_OF_RESULTS, RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME, PROMPT_TEMPLATE_ARN.` Fixed text: "Unsupported dimension key: ", "Supported keys: ", the comma-separated supported-key list in that order, and the trailing period; variable part: the offending key from the request.
Emulator: HTTP 200 with a CandidateId.

Why (causes 1-4): Dimensions are part of a candidate's IDENTITY — the model doc states "two candidates that differ only in their dimensions are distinct candidates". Accepting a malformed or unsupported dimension set mints a candidate AWS would never have created and silently splits or merges leaderboard identities, so a client's leaderboard contains entries it cannot reproduce against AWS and the only validation feedback it would have received is gone.
Fix (causes 1-4): AddCandidate's input validation must hold CandidateConfig.CustomerModelConfig.Dimensions against the documented key set, the pairing rule, the 1..100/no-leading-zero value rule and the at-most-once key rule, refusing with ValidationException and AWS's sentence BEFORE any candidate or evaluation result is written, so a refused call leaves the leaderboard and the candidate's EvaluationResults untouched.

Cause 5 of 7: ListCandidates with SortBy=METRIC and no SortMetric is refused with the wrong message. Failing check: sagemaker.list-candidates-metric-sort-without-sort-metric-rejected.
AWS: Smithy: ListCandidates.SortBy is the LeaderboardSortBy enum (CREATION_TIME, METRIC) whose METRIC value is documented as "Sort by the value of the metric in SortMetric", and SortMetric is LeaderboardSortMetric with required CriterionName and MetricName; the rule itself is recorded behavior — HTTP 400, code ValidationException, message `SortMetric with CriterionName and MetricName is required when SortBy is METRIC.`, fixed text in full with no variable part.
Emulator: status 400 and code ValidationException are right; the message is `SortMetric is required when SortBy is METRIC: name the criterion and the metric to sort the candidates by.` — emulator-authored wording.
Why: a client that branches on AWS's sentence does not match and surfaces a generic 400.
Fix: ListCandidates' sort validation must emit AWS's sentence verbatim.

Cause 6 of 7: a ListCandidates NextToken replayed under a different SortOrder is accepted instead of refused. Failing check: sagemaker.list-candidates-next-token-with-changed-sort-order-rejected.
AWS: Smithy: ListCandidates is @paginated (inputToken/outputToken NextToken, items Items, pageSize MaxResults) and NextToken is @length 0..8192, @pattern .* — so the token carries the sort/filter context and the check is the handler's. Recorded behavior: a token issued by a SortOrder=DESCENDING page, re-sent with SortOrder=ASCENDING, is refused HTTP 400 ValidationException with `NextToken does not match the request's leaderboard, sort or filters; restart listing without a token.` — fixed text in full, echoing neither the token nor the leaderboard.
Emulator: the call is ACCEPTED — HTTP 200 with an EMPTY Items list (`{'Items': []}`) and no error.
Why: a paginating client that changes sort mid-walk is told by AWS to restart; the emulator answers an empty page, which reads as "end of results". The walk silently truncates and the client concludes the leaderboard has no further candidates.
Fix: ListCandidates must bind the issued NextToken to the leaderboard, sort (SortBy/SortMetric/SortOrder) and filters that produced it, and refuse a token presented under a different context with ValidationException and AWS's sentence; the same token re-sent with the SAME sorting must continue the ranking with no repeat.

Cause 7 of 7: an unissued ListCandidates NextToken is refused with the crate's templated pagination sentence. Failing check: sagemaker.list-candidates-unissued-next-token-rejected.
AWS: a well-formed NextToken (inside the 0..8192/.* bound, so the refusal is the handler's) that ListCandidates never issued is refused HTTP 400, code ValidationException, message `Unsupported NextToken version.` — fixed text in full, no variable part, with the trailing period.
Emulator: status 400 and code ValidationException are right; the message is `Invalid pagination token because "{0}".` — the crate-wide pagination constant, including its literal unsubstituted `{0}` placeholder.
Why: the message is the only discriminator for "this token is unusable, restart the walk"; a client matching AWS's sentence falls through to a generic 400, and anything logging the message shows users an unfilled template.
Fix: make the pagination-token refusal operation-scoped and have ListCandidates emit AWS's own sentence. Note: open issue 20261227T213957Z-sagemaker-2-net-new-causes-one-shared-refusal.md (Cause 2) and Cause 3 of 20261227T075814Z-sagemaker-4-net-new-causes-describe-payloads-and.md record the SAME shared `{0}` constant diverging for ListPipelineExecutions / ListPipelineParametersForExecution / ListTransformJobs with DIFFERENT required wordings; neither owns this check (the report marks it neither ALREADY FILED nor OWNED). Together they show the requirement is per-operation wording, not another flip of the shared constant.

Traces: the seven failing checks listed in trace_ids.

## Evidence
Cause 1 — check sagemaker.add-candidate-rag-dimension-without-its-pair-rejected, assertion at check line 11739:
  expected: ('ValidationException', 'Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set.')
  actual:   AssertionError at line 186: "AddCandidate accepted dimensions [('RAG_KNOWLEDGE_BASE_ARN', 'arn:aws:bedrock:<region>:<account>:knowledge-base/<kb-id>')]: {'CandidateId': '<id>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}".

Cause 2 — check sagemaker.add-candidate-rag-number-of-results-out-of-range-rejected, assertion at check line 11982:
  expected for each of RAG_NUMBER_OF_RESULTS in ('0','101','05'): ('ValidationException', 'Dimension RAG_NUMBER_OF_RESULTS has an invalid value.')
  actual:   AssertionError at line 196: "AddCandidate accepted dimensions [('RAG_KNOWLEDGE_BASE_ARN', ...), ('RAG_NUMBER_OF_RESULTS', '0')]: {'CandidateId': '<id>', ... 'HTTPStatusCode': 200 ...}". The check's earlier assertions that '1' and '100' are accepted and stored verbatim passed.

Cause 3 — check sagemaker.add-candidate-repeated-dimension-key-rejected, assertion at check line 12201:
  expected: ('ValidationException', 'Dimension key RAG_NUMBER_OF_RESULTS appears more than once.')
  actual:   AssertionError at line 188: "AddCandidate accepted dimensions [('RAG_KNOWLEDGE_BASE_ARN', ...), ('RAG_NUMBER_OF_RESULTS', '4'), ('RAG_NUMBER_OF_RESULTS', '9')]: {'CandidateId': '<id>', ... 'HTTPStatusCode': 200 ...}".

Cause 4 — check sagemaker.add-candidate-unsupported-dimension-key-rejected, assertion at check line 12427:
  expected: ('ValidationException', 'Unsupported dimension key: RAG_TOP_K. Supported keys: RAG_KNOWLEDGE_BASE_ARN, RAG_PROMPT_TEMPLATE_ARN, RAG_NUMBER_OF_RESULTS, RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME, PROMPT_TEMPLATE_ARN.')
  actual:   AssertionError at line 189: "AddCandidate accepted dimensions [('RAG_TOP_K', '8')]: {'CandidateId': '<id>', ... 'HTTPStatusCode': 200 ...}".

Cause 5 — check sagemaker.list-candidates-metric-sort-without-sort-metric-rejected, assertion at check line 14295:
  expected: ('ValidationException', 'SortMetric with CriterionName and MetricName is required when SortBy is METRIC.')
  actual:   ('ValidationException', 'SortMetric is required when SortBy is METRIC: name the criterion and the metric to sort the candidates by.')
  Status 400 and the code are correct; only the message diverges, and it is fixed text in full on both sides.

Cause 6 — check sagemaker.list-candidates-next-token-with-changed-sort-order-rejected, assertion at check line 14496:
  expected: ('ValidationException', "NextToken does not match the request's leaderboard, sort or filters; restart listing without a token.")
  actual:   AssertionError at line 173: "the call was accepted where a refusal was expected: {'Items': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}". The preceding assertions passed: the DESCENDING MaxResults=1 page held the top-ranked candidate and carried a NextToken within 1..8192 characters.

Cause 7 — check sagemaker.list-candidates-unissued-next-token-rejected, assertion at check line 14683:
  expected: ('ValidationException', 'Unsupported NextToken version.')
  actual:   ('ValidationException', 'Invalid pagination token because "{0}".')
  Status 400 and the code are correct; the emulator's string is a different fixed sentence carrying an unsubstituted '{0}'.

## Steps to Reproduce
Setup for all seven causes: register an evaluation-criteria hub-content JsonDoc and call CreateLeaderboard(Name=<name>, Type='CUSTOMER_MODEL') to get the leaderboard Arn.

Cause 1: AddCandidate(LeaderboardArn=<arn>, CandidateConfig={'CustomerModelConfig': {'ModelRef': 'paired-model', 'EvalCriteriaArn': <criteria>, 'Dimensions': [{'Key': 'RAG_KNOWLEDGE_BASE_ARN', 'Value': 'arn:aws:bedrock:<region>:<account>:knowledge-base/<kb-id>'}]}}, EvaluationResults=[one result]) -> expect 400 ValidationException 'Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set.'; observed 200 + CandidateId. Repeat with only RAG_NUMBER_OF_RESULTS for the mirror refusal, then send the pair — that must be accepted.

Cause 2: same call with Dimensions = the knowledge base plus RAG_NUMBER_OF_RESULTS '0' (then '101', then '05') -> expect 400 ValidationException 'Dimension RAG_NUMBER_OF_RESULTS has an invalid value.'; observed 200 + CandidateId. Values '1' and '100' must be accepted and read back verbatim from ListCandidates.

Cause 3: same call with Dimensions = [RAG_KNOWLEDGE_BASE_ARN, RAG_NUMBER_OF_RESULTS '4', RAG_NUMBER_OF_RESULTS '9'] -> expect 400 ValidationException 'Dimension key RAG_NUMBER_OF_RESULTS appears more than once.'; observed 200 + CandidateId. Then confirm GetCandidate on the candidate the first occurrence names holds no EvaluationResult from the refused call.

Cause 4: same call with Dimensions = [{'Key': 'RAG_TOP_K', 'Value': '8'}] -> expect 400 ValidationException 'Unsupported dimension key: RAG_TOP_K. Supported keys: RAG_KNOWLEDGE_BASE_ARN, RAG_PROMPT_TEMPLATE_ARN, RAG_NUMBER_OF_RESULTS, RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME, PROMPT_TEMPLATE_ARN.'; observed 200 + CandidateId.

Cause 5: add two candidates with metric scores, then ListCandidates(LeaderboardArn=<arn>, SortBy='METRIC', SortOrder='DESCENDING') with NO SortMetric -> read the 400 message.

Cause 6: add three candidates with distinct metric values; call ListCandidates(LeaderboardArn=<arn>, SortBy='METRIC', SortMetric={'CriterionName': <c>, 'MetricName': <m>}, SortOrder='DESCENDING', MaxResults=1) and keep the NextToken; re-send the identical call with SortOrder='ASCENDING' and that token -> expect 400 ValidationException "NextToken does not match the request's leaderboard, sort or filters; restart listing without a token."; observed 200 with Items: []. The same token re-sent with SortOrder='DESCENDING' must continue the walk.

Cause 7: ListCandidates(LeaderboardArn=<arn>, MaxResults=1, NextToken=<a well-formed token the operation never issued>) -> read the 400 message.
