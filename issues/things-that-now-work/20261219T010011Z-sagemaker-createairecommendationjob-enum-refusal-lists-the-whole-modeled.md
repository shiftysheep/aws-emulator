Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-ai-benchmark-recommendation-errors
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-ai-benchmark-recommendation-errors
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateAIRecommendationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: cc5d4f46ba22439b606391c5bfd2d0ab79c55121

# SageMaker CreateAIRecommendationJob enum refusal lists the whole modeled AIRecommendationMetric set instead of the context-permitted metrics

> _Note: this issue was identified against the code base at commit `cc5d4f46ba22439b606391c5bfd2d0ab79c55121`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAIRecommendationJob

## Description
Cause 1 of 1: CreateAIRecommendationJob's ValidationException for an out-of-enum PerformanceTarget.Constraints[].Metric enumerates every value of the modeled enum, where AWS enumerates only the metrics that are selectable in the request's context.

AWS: Smithy model services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json — CreateAIRecommendationJob.PerformanceTarget targets AIRecommendationPerformanceTarget, whose required member Constraints targets AIRecommendationConstraintList -> AIRecommendationConstraint; AIRecommendationConstraint.Metric targets the enum AIRecommendationMetric, whose full value list is [ttft-ms, throughput, cost, request-latency-ms, requests-per-second, cost-per-million-tokens]. The model's own docs on AIRecommendationConstraint.Metric say the last three — request-latency-ms, requests-per-second and cost-per-million-tokens — are usable only "where numeric performance targets are enabled", and AIRecommendationPerformanceTarget.Constraints documents a further restriction when AdapterSource is present. Accordingly AWS, for a request in which numeric performance targets are not available, refuses an unrecognized Metric with HTTP 400, __type ValidationException and the message:
  "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [ttft-ms, throughput, cost]"
Fixed text of that message class: "<N> validation error(s) detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts taken from the request: <N> the number of detected violations, <value> the rejected member value as sent, <memberPath> the lowerCamel member path of the offending member within the input (here performanceTarget.constraints.1.member.metric), and the bracketed list, which AWS populates with the metrics admissible for THIS request rather than the whole enum.

Emulator: answers the right status (400) and the right error shape, and the right member path, but always renders the complete modeled enum in the bracketed list: "1 validation error detected: Value 'invalid-metric' at 'performanceTarget.constraints.1.member.metric' failed to satisfy constraint: Member must satisfy enum value set: [ttft-ms, throughput, cost-per-million-tokens, requests-per-second, cost, request-latency-ms]" — six values, and in the model's declaration order rather than AWS's. So the emulator's Metric validation is a flat membership test against AIRecommendationMetric with no awareness of the contextual gating the member's own documentation states.

Hypothesis: because the check is a flat enum-membership test, the same code path also ACCEPTS request-latency-ms, requests-per-second and cost-per-million-tokens in contexts where AWS would reject them, so the wrong value list is the visible half of a validation rule that is missing its context predicate.

Why: a client that parses the enum value set out of the refusal — or that surfaces it to a user, or drives a retry/fallback off it — is told that cost-per-million-tokens, requests-per-second and request-latency-ms are acceptable metrics for this job, and a retry naming one of them is refused by real AWS. Conversely a client validating against the emulator never learns that those three metrics require numeric performance targets to be enabled, so code that passes against the emulator fails against AWS.

Fix: CreateAIRecommendationJob's input validation for PerformanceTarget.Constraints[].Metric — the handler's validation layer, not its serializer. The admissible set must be computed from the request's context (whether numeric performance targets are available for the named AIWorkloadConfigIdentifier/ComputeSpec, and whether AdapterSource is present) and the same computed set must be both enforced and rendered into the "Member must satisfy enum value set: [...]" list, in AWS's order.

Related but not covering: open issue 20261217T032737Z-sagemaker-validation-messages-elide-the-offending-value-instead.md covers the elision of the echoed VALUE in these messages, and 20261217T032737Z-sagemaker-name-and-arn-constraint-checks-are-skipped.md covers skipped name/ARN constraint checks; neither covers the enum value set rendered for this member, and the replay report attributes this cluster to no open issue.

Traces: sagemaker-ai-benchmark-recommendation-errors#task#4.

## Evidence
Fixture sagemaker-ai-benchmark-recommendation-errors, step task#4, operation CreateAIRecommendationJob (service sagemaker).

Status: expected 400, got 400 (agrees).
Error shape/__type: ValidationException (agrees).
Diverging key: $.message

Expected (recorded AWS response body $.message):
  "1 validation error detected: Value 'invalid-metric' at 'performanceTarget.constraints.1.member.metric' failed to satisfy constraint: Member must satisfy enum value set: [ttft-ms, throughput, cost]"

Actual (emulator $.message):
  "1 validation error detected: Value 'invalid-metric' at 'performanceTarget.constraints.1.member.metric' failed to satisfy constraint: Member must satisfy enum value set: [ttft-ms, throughput, cost-per-million-tokens, requests-per-second, cost, request-latency-ms]"

The only difference is the bracketed enum value set: AWS lists the three context-permitted metrics, the emulator lists all six values of the modeled enum AIRecommendationMetric. divergence_key: service=sagemaker|CreateAIRecommendationJob|status=400->400|keys=$.message; affected_count 1.

Model evidence (smithy_query on services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json):
- shape AIRecommendationMetric: enum, values [ttft-ms, throughput, cost, request-latency-ms, requests-per-second, cost-per-million-tokens].
- member AIRecommendationConstraint.Metric doc: "Valid values are ttft-ms ..., throughput, cost, request-latency-ms ..., requests-per-second, and cost-per-million-tokens. You can use the last three where numeric performance targets are enabled, and you must set a Target on them."
- member AIRecommendationPerformanceTarget.Constraints doc: "With AdapterSource, a Target on ttft-ms, throughput, or cost isn't applied, and a Target on any other metric is rejected."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (replay_wire_corpus).
2. Inspect fixture sagemaker-ai-benchmark-recommendation-errors, step task#4 — a CreateAIRecommendationJob call whose PerformanceTarget.Constraints[1].Metric is an unrecognized string ('invalid-metric'), in a request context where numeric performance targets are not available.
3. Equivalently, by hand: POST a CreateAIRecommendationJob request (X-Amz-Target SageMaker.CreateAIRecommendationJob) with required AIRecommendationJobName, ModelSource, OutputConfig, AIWorkloadConfigIdentifier, RoleArn, and PerformanceTarget.Constraints = [ {"Metric": "ttft-ms"}, {"Metric": "invalid-metric"} ].
4. Read $.message of the 400 ValidationException body.
5. Observe the bracketed set after "Member must satisfy enum value set: " is the whole modeled enum (six values) rather than AWS's context-permitted [ttft-ms, throughput, cost].
6. As a second probe of the same root cause, send Metric = "cost-per-million-tokens" in the same context and observe the emulator accepts it (flat enum-membership test) where AWS refuses it.
