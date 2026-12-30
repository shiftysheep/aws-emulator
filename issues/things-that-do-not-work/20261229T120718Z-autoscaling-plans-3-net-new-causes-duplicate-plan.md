Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling-plans.asp-duplicate-plan-name-rejected autoscaling-plans.asp-predictive-settings-enums-refused-beside-forecast-only-plan autoscaling-plans.asp-replace-external-policies-scoped-to-instructed-dimension
Issue-Shape-Id: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Key: autoscaling-plans.asp-duplicate-plan-name-rejected|run#18|AssertionError|assert message == f"A scaling plan with name {plan} already exists", (
Issue-Key: autoscaling-plans.asp-predictive-settings-enums-refused-beside-forecast-only-plan|run#27|AssertionError|assert msg == want, f"expected the message {want!r}, got {msg!r}"
Issue-Key: autoscaling-plans.asp-replace-external-policies-scoped-to-instructed-dimension|run#21|AssertionError|assert read_names == plan_policies, (
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling-plans: 3 net-new causes — duplicate-plan-name and enum-violation refusal wording diverge, and ReplaceExternalPolicies neither deletes the external policy nor installs the plan's own

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScalingPlan

## Description
Three independent root causes in the autoscaling-plans service, all reached on an otherwise-healthy plan over a DynamoDB table. This bundle has 3 causes; ALL THREE must be closed before submitting.

Related open issue: 20261022T175157Z-auto-scaling-plans-plan-lifecycle-has-no-application.md covers the plan status narrative, the deferred resource validation, the concurrency interlock and the bare existence of an Application Auto Scaling registration. It does NOT cover the two refusal sentences below, nor the ReplaceExternalPolicies semantics of Cause 3 (the emulator DOES now register a target and report a derived policy name on the describe side; what it never does is honour ReplaceExternalPolicies).

Cause 1 of 3: the duplicate-plan-name ValidationException is worded by the emulator instead of as AWS words it.
AWS: CreateScalingPlan models ValidationException (Smithy: shape ValidationException, errorKind client, httpError 400, awsQueryError code ValidationException). Recorded behavior: a second CreateScalingPlan reusing a live plan's name is refused HTTP 400 / Error.Code 'ValidationException' with the message "A scaling plan with name <ScalingPlanName> already exists" — fixed text "A scaling plan with name " and " already exists", with the single variable part being the request's own ScalingPlanName, unquoted.
Emulator: same code and status, but the sentence reads "A scaling plan named '<ScalingPlanName>' already exists" — different fixed text and the name wrapped in single quotes.
Why: an error message is part of the contract. A client (or an operator's log grep / test assertion) that matches AWS's sentence to distinguish a name collision from the other ValidationException classes this operation raises does not match here, and the collision is indistinguishable from an input-shape violation.
Fix: the duplicate-name branch of the CreateScalingPlan handler (services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/src/ops/create_scaling_plan.rs, the `state.scaling_plans.contains_key(...)` refusal) must emit AWS's sentence; the string belongs beside this service's other refusal wording in state.rs rather than inline.
Traces: autoscaling-plans.asp-duplicate-plan-name-rejected.

Cause 2 of 3: an enum-constraint violation lists the allowed value set in a different ORDER than AWS does.
AWS: PredictiveScalingMode is a modeled enum (Smithy: shape PredictiveScalingMode, values ForecastAndScale, ForecastOnly). Recorded behavior: an off-list value is refused HTTP 400 ValidationException with "1 validation error detected: Value '<value>' at '<path>' failed to satisfy constraint: Member must satisfy enum value set: [ForecastOnly, ForecastAndScale]" — the fixed text is the whole constraint sentence, the variable parts are the rejected value, the member path built from the request (here scalingInstructions.1.member.predictiveScalingMode) and the enum's value set, and AWS renders that set in the API's own value order, which puts ForecastOnly FIRST. The recording is the oracle for the order: the on-disk model happens to list the two values alphabetically, AWS's message does not.
Emulator: identical except the set is rendered sorted — "...enum value set: [ForecastAndScale, ForecastOnly]".
Why: a client asserting on the refusal sentence of an enum member (the standard AWS constraint-violation envelope every SDK surfaces verbatim) sees a message AWS never emits, and the divergence is systematic for every enum this service renders this way, not specific to one request.
Fix: the shared constraint-violation renderer this service's enum checks feed (the enum value-set clause built from <ENUM>_VALUES in state.rs / ops/types.rs) must emit the values in the API's declared order for the message rather than a sorted set.
Traces: autoscaling-plans.asp-predictive-settings-enums-refused-beside-forecast-only-plan.

Cause 3 of 3: ScalingPolicyUpdateBehavior=ReplaceExternalPolicies has no effect — the pre-existing external policy on the instructed dimension is left in place and the plan's own derived policy is never installed in Application Auto Scaling.
AWS: ScalingInstruction$ScalingPolicyUpdateBehavior is documented "The default value is KeepExternalPolicies. If the parameter is set to ReplaceExternalPolicies, any scaling policies that are external to AWS Auto Scaling are deleted and new target tracking scaling policies created" (Smithy: shape ScalingInstruction, member ScalingPolicyUpdateBehavior), scoped to the instructed resource/dimension only. Recorded behavior: with an external TargetTrackingScaling policy on a table's read dimension and another on its write dimension, a plan instructing only the read dimension with ReplaceExternalPolicies leaves Application Auto Scaling DescribeScalingPolicies for the read dimension reporting exactly one policy — the plan's derived one (name derived as AutoScaling-<plan>-<generated id>; only the derivation is a requirement) carrying the instruction's TargetValue — while the write dimension still carries the untouched external policy, and the scalable targets end at the instruction's bounds on the instructed dimension and the caller's bounds on the other.
Emulator: the plan settles Active and DescribeScalingPlanResources reports one derived policy name, but Application Auto Scaling's read dimension still holds ONLY the external policy: the external one was not deleted and the plan's own was never put. The crate's installer (src/state/application_auto_scaling.rs::install) only diffs the policies a PREVIOUS instruction set installed; it has no notion of external policies at all, and it discards whatever the in-process put answers.
Why: the plan reports a policy that does not exist in the service that owns it, and the resource keeps being driven by the policy the caller asked to have replaced — so the target value the plan declares never reaches the resource, and a client reconciling plan state against Application Auto Scaling sees two services disagreeing about the same resource.
Fix: the plan-application path (src/state/application_auto_scaling.rs::install, called from the CreateScalingPlan/UpdateScalingPlan handlers) must, for an instruction whose ScalingPolicyUpdateBehavior is ReplaceExternalPolicies and that configures dynamic scaling, delete the policies already on exactly that (ServiceNamespace, ResourceId, ScalableDimension) that the plan did not install, before putting its own — and must not silently swallow a failed put, since the derived policy it reports is only real once that service holds it.
Traces: autoscaling-plans.asp-replace-external-policies-scoped-to-instructed-dimension.

## Evidence
Suite simparity-behavioral-aws-v1, service autoscaling-plans: 9/13 passed, 4 failed. One failure excluded: asp-absent-resource-plan-is-rejected-asynchronously (OWNED by 20261022T175157Z-auto-scaling-plans-plan-lifecycle-has-no-application.md).

Cause 1 — check autoscaling-plans.asp-duplicate-plan-name-rejected:
  AssertionError: duplicate name refusal message was "A scaling plan named 'sim2real-behav-aspdup-plan-<id>' already exists"
  Expected: Error.Code 'ValidationException' (the emulator gets the code and the 400 right) with message "A scaling plan with name <plan> already exists".
  Actual: "A scaling plan named '<plan>' already exists" (emulator source: ops/create_scaling_plan.rs formats exactly this string on the contains_key branch).

Cause 2 — check autoscaling-plans.asp-predictive-settings-enums-refused-beside-forecast-only-plan:
  AssertionError: expected the message "1 validation error detected: Value 'Forecast' at 'scalingInstructions.1.member.predictiveScalingMode' failed to satisfy constraint: Member must satisfy enum value set: [ForecastOnly, ForecastAndScale]", got "...: [ForecastAndScale, ForecastOnly]".
  Only the order of the rendered value set differs; value, path and the whole fixed sentence match.

Cause 3 — check autoscaling-plans.asp-replace-external-policies-scoped-to-instructed-dimension:
  AssertionError: read dimension holds ['sim2real-behav-aspext-<id>']; expected only the plan's ['AutoScaling-sim2real-behav-asprep-plan-<id>-<uuid>']
  Expected: after the plan settles Active, application-autoscaling DescribeScalingPolicies(ServiceNamespace='dynamodb', ResourceId='table/<t>', ScalableDimension='dynamodb:table:ReadCapacityUnits') returns exactly the plan's derived policy with TargetValue 65.0; the write dimension still returns the external policy at 40.0; scalable targets read (read,1,2) and (write,1,1).
  Actual: the read dimension returns only the external policy; the plan's derived policy is reported by DescribeScalingPlanResources but exists nowhere in Application Auto Scaling.

Model evidence (services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/smithy-model/...json): ValidationException errorKind client / httpError 400; PredictiveScalingMode values [ForecastAndScale, ForecastOnly]; ScalingInstruction$ScalingPolicyUpdateBehavior documents the delete-and-recreate semantics quoted above.

## Steps to Reproduce
1. Point the behavioral harness at the emulator and run the autoscaling-plans checks (crate services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice).
2. Cause 1: create a PROVISIONED DynamoDB table, CreateScalingPlan over it (TagFilters application source, one dynamodb:table:ReadCapacityUnits instruction), wait for Active, then CreateScalingPlan again with the SAME ScalingPlanName and a different application source -> observe ValidationException with "A scaling plan named '<plan>' already exists" instead of "A scaling plan with name <plan> already exists".
3. Cause 2: CreateScalingPlan with a predictive-scaling instruction whose PredictiveScalingMode is an off-list value such as 'Forecast' -> observe the constraint-violation message rendering the allowed set as [ForecastAndScale, ForecastOnly] instead of [ForecastOnly, ForecastAndScale].
4. Cause 3: register scalable targets on both the read and write dimensions of a PROVISIONED table and PutScalingPolicy a TargetTrackingScaling policy on each (TargetValue 40.0). Then CreateScalingPlan with one instruction on the READ dimension only, ScalingPolicyUpdateBehavior='ReplaceExternalPolicies', TargetValue 65.0. Wait for the plan to settle Active, read DescribeScalingPlanResources (it names one AutoScaling-<plan>-* policy), then application-autoscaling DescribeScalingPolicies on the read dimension -> only the external policy is there; the plan's policy was never installed and the external one was never deleted.
