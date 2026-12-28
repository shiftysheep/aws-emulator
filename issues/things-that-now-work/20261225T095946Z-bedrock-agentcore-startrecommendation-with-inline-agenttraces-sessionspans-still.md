Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.list-recommendations-pages-own-recommendations-once
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.list-recommendations-pages-own-recommendations-once|_walk_to_end#5|AssertionError|raise AssertionError(f"listing still had a nextToken after {len(pages)} pages")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 25e9b801885ed8116f4d59a9a3f9a5281a808b2d

# bedrock-agentcore: StartRecommendation with inline agentTraces.sessionSpans still blocks instead of answering 202, so ListRecommendations is never reached and its paging contract stays unobservable

> _Note: this issue was identified against the code base at commit `25e9b801885ed8116f4d59a9a3f9a5281a808b2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRecommendation

## Description
One net-new root cause (the same symptom a resolved issue claimed to fix; see the note below).

Cause 1 of 1: StartRecommendation carrying its agent traces inline (recommendationConfig.systemPromptRecommendationConfig.agentTraces.sessionSpans) does not answer promptly — three such calls consume the caller's whole remaining budget, so not even the first ListRecommendations page is ever fetched.

AWS: Smithy model — StartRecommendation POST /recommendations with @http code 202 and required output members recommendationId (@pattern ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$), recommendationArn, name, type, recommendationConfig, status (enum RecommendationStatus), createdAt/updatedAt (@timestampFormat date-time); the terminal status is then read through GetRecommendation GET /recommendations/{recommendationId}, whose output carries status and recommendationResult. A 202 with a polled status is by definition accept-and-poll: the call returns as soon as the job is recorded and the scoring happens afterwards. ListRecommendations GET /recommendations is @paginated (items recommendationSummaries, inputToken/outputToken nextToken, pageSize maxResults with @range 1-100). The recording shows three StartRecommendation calls returning accepted ids immediately, after which ListRecommendations at maxResults=2 pages by nextToken over at least two pages to a final page with no nextToken, each recommendation listed exactly once and each caller-started recommendation on exactly one page, with no nextToken value handed out twice.

Emulator: the three StartRecommendation calls are accepted (ids are returned and match the modeled pattern) but do not return until the check's time budget is spent, so the paging loop's remaining-time guard fires before a single ListRecommendations request is issued: `AssertionError: listing still had a nextToken after 0 pages` — zero pages were ever retrieved. Hypothesis: the handler performs the span evaluation synchronously on the request path instead of recording the job, answering 202, and scoring it in the background.

Why: a client issues StartRecommendation and then polls GetRecommendation, as the 202 contract tells it to. Here the call blocks for the whole scoring duration, so any SDK caller with a request or socket timeout shorter than that sees a failure for a job that was in fact accepted — and retries it, creating duplicate jobs. As a knock-on, the entire ListRecommendations pagination contract (bounded page size, a terminating page with no nextToken, every recommendation on exactly one page, no repeated token) is unreachable for a caller that just started jobs this way.

Fix: the StartRecommendation handler (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/start_recommendation.rs) — record the job and return 202 with its id/status at once, moving the inline-sessionSpans evaluation off the request path so GetRecommendation reports a pending status and then a terminal one, and so ListRecommendations is callable; no change is needed in the ListRecommendations handler itself, which is never reached.

NOTE on already-filed issues: the resolved issue 20261220T105856Z-bedrock-agentcore-startrecommendation-with-inline-agenttraces-sessionspans-does.md named exactly this cause and this check, and the check still fails identically (same site, same message, zero pages fetched), so that fix did not take effect on this path. The open issue 20261029T215145Z-bedrock-agentcore-startrecommendation-rejects-rfc3339-timestamps-modeled-as-timestampformat-date.md is a different cause and a different input shape — it covers StartRecommendation REFUSING RFC3339 timestamps on the cloudwatchLogs trace source, whereas here the traces are supplied inline as sessionSpans (no timestamp members), the call is accepted, and the divergence is that it does not return. The open issue 20261223T060241Z-bedrock-agentcore-kms-startrecommendation-accepts-a-disabled-customer.md covers the KMS key-state check on the same operation and not its latency.

Traces: bedrock-agentcore.list-recommendations-pages-own-recommendations-once.

## Evidence
Expected (recorded AWS run): three StartRecommendation calls return quickly with 202 and accepted recommendationIds matching ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$; ListRecommendations(maxResults=2) then walks nextToken over >= 2 pages of at most 2 summaries each to a page with no nextToken, every id appearing exactly once and each of the caller's three ids on exactly one page.

Actual (emulator): `File check_bedrock_agentcore_list_recommendations_pages_own_recommendations_once.py, line 116, in _walk_to_end -> AssertionError: listing still had a nextToken after 0 pages` — the loop's remaining-time guard fired before the first ListRecommendations request was issued, i.e. the budget had already been consumed by the preceding StartRecommendation calls and no page was ever retrieved. The specific number of seconds consumed is this run's value, not the requirement; the requirement is that StartRecommendation answers 202 without waiting for the scoring.

## Steps to Reproduce
1. Build and boot the emulator and replay simparity-behavioral-aws-v1 (check bedrock-agentcore.list-recommendations-pages-own-recommendations-once).
2. bedrock-agentcore: call StartRecommendation three times with type='SYSTEM_PROMPT_RECOMMENDATION' and recommendationConfig={'systemPromptRecommendationConfig': {'systemPrompt': {'text': ...}, 'agentTraces': {'sessionSpans': [<OTel spans plus their log events for 3 single-turn agent sessions>]}, 'evaluationConfig': {'evaluators': [{'evaluatorArn': 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness'}]}}}. Observe that each call blocks rather than answering 202 immediately with the accepted id.
3. bedrock-agentcore: call ListRecommendations(maxResults=2) and follow nextToken to the page that has none. Against the emulator the caller's budget is already exhausted and not one page is retrieved; against AWS the walk terminates with each of the three ids on exactly one page.
