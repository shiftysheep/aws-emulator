Issue-Source: trace-sweep-divergence
Issue-Trace: compute-optimizer-recommendation-preferences-error-paths
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: compute-optimizer-recommendation-preferences-error-paths
Issue-Shape-Id: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Key: compute-optimizer|DeleteRecommendationPreferences|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Trace-Services: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 3cb80f5034847aaa77b31847ed662a9f24677ff2

# DeleteRecommendationPreferences applies PutRecommendationPreferences' creation-time admission gates, refusing a deletion AWS answers 200

> _Note: this issue was identified against the code base at commit `3cb80f5034847aaa77b31847ed662a9f24677ff2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRecommendationPreferences

## Description
Cause 1 of 1: a DeleteRecommendationPreferences request that AWS accepts is refused with HTTP 400 InvalidParameterValueException, because the delete handler runs PutRecommendationPreferences' creation-time admission rules before it clears anything.

AWS: Smithy model com.amazonaws.computeoptimizer#DeleteRecommendationPreferences — input resourceType (ResourceType, required), recommendationPreferenceNames (RecommendationPreferenceNames, required, members of enum RecommendationPreferenceName = EnhancedInfrastructureMetrics | InferredWorkloadTypes | ExternalMetricsPreference | LookBackPeriodPreference | PreferredResources | UtilizationPreferences), scope (Scope, optional); output DeleteRecommendationPreferencesResponse is an EMPTY structure, success status 200. The operation's scope member documents only "You can delete recommendation preferences that are created at the organization level (for management accounts of an organization only), account level, and resource level" — it states no restriction tying a preference name to a resourceType and no Auto-Scaling-group scope-level restriction. Those two restrictions are worded in the model for CREATION only: Scope's note and PutRecommendationPreferences$scope say "You cannot CREATE recommendation preferences for Auto Scaling groups at the organization and account levels…", and the per-preference notes ("This preference can only be SET for the Ec2Instance resource type", "You can only SET CPU and memory utilization preferences for the Amazon EC2 instance resource type") constrain what PutRecommendationPreferences writes. A deletion names preferences to clear; where there is nothing stored under the addressed (resourceType, scope) key the recorded AWS response for this step is a 200 with an empty body, not a refusal. The recording for this step: expected status 200.

Emulator: the step is answered HTTP 400 with the modeled client error InvalidParameterValueException (error code "InvalidParameterValueException", documented as "The value supplied for the input parameter is out of range or not valid."). Hypothesis for which gate fires: services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/delete_recommendation_preferences.rs calls, before touching the store, crate::state::auto_scaling_group_scope_rejection(resource_type, scope) — which refuses EVERY request whose resourceType is AutoScalingGroup unless scope.name is exactly "ResourceArn", including a request with no scope at all — and crate::state::preference_resource_type_rejection(resource_type, name) for each named preference, which refuses any (resourceType, preference-name) pair outside that preference's creation whitelist. Both are shared with the sibling writer and carry its creation-time wording, so a DELETE is answered with a sentence about creating: the fixed text "You cannot create a recommendation preference for an Auto Scaling Group with the \"Organization\" or \"AccountId\" scope name. Specify \"ResourceArn\" as the scope name, the Auto Scaling group ARN ID as the scope value, and try again." (wholly fixed, nothing taken from the request), or "The specified resource type is not valid for \"<preference>\" preference. Specify <quoted resource types> in your request and try again." whose fixed text is the frame and whose variable parts are the RecommendationPreferenceName from the request's recommendationPreferenceNames and the advised ResourceType list. Whichever of the handler's pre-store refusals fires, the step's requirement is the status/shape pair: 200 with an empty DeleteRecommendationPreferencesResponse body.

Why: a client that creates preferences and then tears them down — the normal cleanup path, and exactly what an SDK caller does after an error-path exercise — gets a 400 InvalidParameterValueException instead of a 200 and treats the deletion as rejected. Because the emulator decides this before the store is read, the preference is left in place AND reported as a bad parameter, so a client retrying with the same (resourceType, names) can never converge; a client reading the message is told to re-send with \"ResourceArn\" or a different resource type, advice that applies to creating a preference and not to deleting one.

Fix: the DeleteRecommendationPreferences handler's pre-store validation — the creation-time admission gates must not gate the deletion path. The deletion should validate only what its own model documents (scope well-formedness per Scope$value, the RecommendationPreferenceName vocabulary, and the management-account rule for an Organization-level scope) and then clear the named preferences from the addressed (resourceType, scope) record, answering 200 with an empty body when that record holds nothing to clear.

Traces: compute-optimizer-recommendation-preferences-error-paths#task#5 (expected 200, got 400).

## Evidence
Fixture compute-optimizer-recommendation-preferences-error-paths, step task#5, operation DeleteRecommendationPreferences, verdict mismatch, divergence_key service=compute-optimizer|DeleteRecommendationPreferences|status=200->400|keys=status.
Expected (recorded AWS): HTTP 200, empty DeleteRecommendationPreferencesResponse body (the model's output shape has no members).
Actual (emulator): HTTP 400, modeled client error InvalidParameterValueException. Detail reported by replay: "status: expected 200, got 400". No other step of the fixture diverged (69/70 steps passed), so the request is well formed by every rule the rest of the corpus exercises.
Source: services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/delete_recommendation_preferences.rs lines 196-254 run crate::state::auto_scaling_group_scope_rejection and crate::state::preference_resource_type_rejection (both defined in src/state/preference_admission.rs lines 30-37 and 171-178, whose own doc comments cite PutRecommendationPreferences' "You cannot create …" wording) before the store is read.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture compute-optimizer-recommendation-preferences-error-paths and let it reach step task#5, the DeleteRecommendationPreferences call.
3. Observe the response: the emulator answers HTTP 400 InvalidParameterValueException where the recording has HTTP 200 with an empty body.
4. Equivalently by hand: POST DeleteRecommendationPreferences with a required resourceType plus recommendationPreferenceNames naming a modeled RecommendationPreferenceName that the sibling writer's whitelist does not pair with that resourceType (or with resourceType=AutoScalingGroup and a scope whose name is not "ResourceArn"); AWS answers 200 with an empty body, the emulator answers 400 InvalidParameterValueException carrying PutRecommendationPreferences' creation-time sentence.
