Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-catalog-list-evaluators
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-catalog-list-evaluators
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListEvaluators|2xx->2xx|$.evaluators[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: fab85612ca9c90684859394b59d3ec37d18f426e

# bedrock-agentcore-control ListEvaluators serves a built-in evaluator catalog that diverges from AWS's

> _Note: this issue was identified against the code base at commit `fab85612ca9c90684859394b59d3ec37d18f426e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEvaluators

## Description
Cause 1 of 1: ListEvaluators returns the service's catalog of AWS-provided (Builtin) evaluators, but from list position 7 onward the emulator's catalog does not agree with AWS's - entries AWS publishes are absent at their positions and different ones appear there instead, so the whole tail of the list (positions 7 through 31 in the recording) diverges.
AWS: Smithy ListEvaluators (POST /evaluators, HTTP 200), output member evaluators -> EvaluatorSummaryList (required), plus nextToken; paginated (inputToken/outputToken nextToken, pageSize maxResults, items evaluators); modeled errors AccessDenied 403, InternalServer 500, Throttling 429, ValidationException 400. The catalog of Builtin evaluators is fixed, AWS-published data, not per-run state: each entry carries evaluatorId/evaluatorName/evaluatorArn of the form arn:aws:bedrock-agentcore:::evaluator/<evaluatorId>, evaluatorType "Builtin", provider "AWS", a level (TRACE or SESSION), status ACTIVE, lockedForModification true, and fixed createdAt/updatedAt stamps. The recording shows the full set AWS serves, which includes built-ins the emulator omits - e.g. Builtin.Refusal ("Response Quality Metric. Detects when agent evades questions or directly refuses to answer", level TRACE) at position 7 and Builtin.GoalSuccessRate ("Task Completion Metric. Evaluates whether the conversation successfully meets the user's goals", level SESSION) at position 8 - and orders the entries differently from the emulator.
Emulator: answers 200 with a list whose first 7 entries match but whose remaining entries are a different sequence: at position 7 it serves Builtin.Relevance and at position 8 Builtin.Completeness (both level TRACE), shifting or dropping every later entry; positions 7..31 of AWS's list are all reported missing by the replay.
Why: the built-in evaluator catalog is what a client enumerates to pick an evaluator before creating an evaluation job or reading evaluation results. A client that looks up a published built-in by id or by list position - Builtin.Refusal or the session-level Builtin.GoalSuccessRate, for example - does not find it, so evaluation configurations that are valid against AWS cannot be constructed against the emulator, and any consumer that pages the catalog (the operation is @paginated) sees a catalog of different membership and order than AWS's.
Fix: the static built-in evaluator catalog the ListEvaluators handler reads - the seeded catalog data in the service's state must carry the full AWS-published set of Builtin evaluators, with AWS's per-entry metadata (level, description, fixed createdAt/updatedAt) and AWS's list order.
Traces: bedrock-agentcore-control-catalog-list-evaluators#task#1.

## Evidence
Fixture bedrock-agentcore-control-catalog-list-evaluators, step task#1, ListEvaluators, expected HTTP 200 / actual HTTP 200, verdict mismatch. Diverging keys per the replay cluster: $.evaluators[7] through $.evaluators[31] (25 consecutive positions). Replay detail excerpt: "$.evaluators[7]: missing (expected {... 'evaluatorArn': 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Refusal', 'evaluatorId': 'Builtin.Refusal', 'evaluatorName': 'Builtin.Refusal', 'description': 'Response Quality Metric. Detects when agent evades questions or directly refuses to answer', 'evaluatorType': 'Builtin', 'provider': 'AWS', 'level': 'TRACE', 'status': 'ACTIVE', 'lockedForModification': True ...}, got {'evaluatorId': 'Builtin.Relevance', ... 'level': 'TRACE' ...})"; "$.evaluators[8]: missing (expected {... 'evaluatorId': 'Builtin.GoalSuccessRate', 'description': \"Task Completion Metric. Evaluates whether the conversation successfully meets the user's goals\", 'level': 'SESSION' ...}, got {'evaluatorId': 'Builtin.Completeness', ... 'level': 'TRACE' ...})"; the same 'missing' verdict repeats for positions 9 through 31. The entries are fixed catalog data (no per-run ids or clock values are involved): the createdAt/updatedAt stamps in the recording are the catalog's own constants.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus).
2. Fixture bedrock-agentcore-control-catalog-list-evaluators, step task#1 - call ListEvaluators (POST /evaluators) with no filter and compare $.evaluators element by element against the recording.
3. From index 7 onward the lists disagree: AWS's index 7 is Builtin.Refusal and index 8 is the SESSION-level Builtin.GoalSuccessRate, while the emulator serves Builtin.Relevance and Builtin.Completeness there; indices 9..31 of AWS's catalog are likewise absent from the emulator's response.
4. Look up a published built-in by id (e.g. Builtin.Refusal, Builtin.GoalSuccessRate) in the emulator's response: it is not present.
