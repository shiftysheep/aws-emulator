Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.list-recommendations-pages-own-recommendations-once
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.list-recommendations-pages-own-recommendations-once|_walk_to_end#5|AssertionError|raise AssertionError(f"listing still had a nextToken after {len(pages)} pages")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a

# bedrock-agentcore: a ListRecommendations nextToken walk at maxResults=2 never reaches a token-less last page carrying the caller's just-started recommendations

> _Note: this issue was identified against the code base at commit `ac317f8d2ba1bc4ab7a6010cd7f37df960e08f3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommendations

## Description
Cause 1 of 1: following ListRecommendations' nextToken chain from the first page never arrives at a page without a nextToken that, together with the pages before it, reports the recommendations the caller has just started. Failing check: bedrock-agentcore.list-recommendations-pages-own-recommendations-once.

AWS: Smithy (com.amazonaws.bedrockagentcore) — ListRecommendations GET /recommendations answers 200 with required `recommendationSummaries` and an OPTIONAL `nextToken`; it is @paginated with items=recommendationSummaries, inputToken/outputToken=nextToken, pageSize=maxResults, and maxResults is @range(1..100). The contract of that pagination is that the token is present only while results remain, so following the chain terminates on a page that carries none; the docs for nextToken say it is returned only "if the total number of results is greater than the maxResults value provided". StartRecommendation POST /recommendations answers 202 with a required recommendationId matching ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$ and a required status, and ListRecommendations "Lists all recommendations in the account" — so a job StartRecommendation has just accepted is among the summaries a walk of that account reports, exactly once, on exactly one page, and each page holds at most maxResults summaries.

Emulator: after three StartRecommendation calls are accepted (each returning an id matching the modeled pattern — those assertions pass), the walk at maxResults=2 does not converge: the check re-walks from the first page because a completed walk's pages did not contain the three recommendationIds it had just started, and the walk then runs out of its budget without ever reaching a token-less last page — it ends with AssertionError "listing still had a nextToken after 0 pages". So, observably: a walk of this account's recommendations either never terminates on a token-less page or terminates on a page set that omits recommendations the service has just accepted and reports as started. Hypothesis (neither the model nor the recording states which): either a nextToken is minted for a page even when no job remains after it, making the chain unbounded, or a just-started job is not placed where the walk's ordering says it is (the handler documents a newest-first total order), so the walk must traverse the entire accumulated account list before reaching it.

Why: a client that pages ListRecommendations the way the SDK paginators do — follow nextToken until it is absent — never finishes the listing, and cannot see the recommendation job it has just started. Both the "list all recommendations in the account" guarantee and the pagination termination guarantee are broken, which is what every paginating client and every `aws bedrock-agentcore list-recommendations` invocation relies on.

Fix: the ListRecommendations page/token computation in the bedrock-agentcore service — the page cut and the decision to emit a nextToken (it must be emitted only while jobs remain after the page), together with the total order the page is cut from and the point at which a StartRecommendation-accepted job becomes visible to that order.

Traces: bedrock-agentcore.list-recommendations-pages-own-recommendations-once; handler at services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/list_recommendations.rs (page_kind / paginate_with / recommendations_newest_first, lines 212-265) and the insert in src/ops/start_recommendation.rs (line 340).

## Evidence
Expected (AWS): with three recommendations started by the caller, ListRecommendations(maxResults=2) returns pages of at most 2 summaries, each page after the first resumed by the previous page's nextToken, ending on a page that carries no nextToken; every recommendationId appears exactly once across the walk and each of the caller's three ids appears on exactly one page.

Actual (emulator): the walk never reaches a token-less page within the check's budget and the caller's own ids are not reported by a completed walk — AssertionError: "listing still had a nextToken after 0 pages" (raised from the walk after a prior full walk failed the "all three recommendations reached by paging" condition). The three StartRecommendation calls themselves are accepted and return ids matching ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$.

## Steps to Reproduce
1. Call StartRecommendation three times with type=SYSTEM_PROMPT_RECOMMENDATION and a recommendationConfig.systemPromptRecommendationConfig carrying a systemPrompt, agentTraces.sessionSpans and evaluationConfig.evaluators=[arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness]; keep the three returned recommendationIds.
2. Call ListRecommendations(maxResults=2), then keep calling it with nextToken set to the previous response's nextToken until a response carries none.
3. Observe that the chain does not reach a response without a nextToken, and that the union of the recommendationSummaries returned does not contain the three ids from step 1.
