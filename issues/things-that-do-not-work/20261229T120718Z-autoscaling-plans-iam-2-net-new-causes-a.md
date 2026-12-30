Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling-plans__iam.arn-scoped-scaling-plan-grant-denied autoscaling-plans__iam.service-prefixed-condition-key-grant-denied autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied
Issue-Key: autoscaling-plans__iam.arn-scoped-scaling-plan-grant-denied|_refusal#10|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling-plans__iam.service-prefixed-condition-key-grant-denied|_refusal#11|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied|_settled#10|AssertionError|raise AssertionError(f"plan never settled; last read {last!r}")
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# autoscaling-plans__iam: 2 net-new causes — a DescribeScalingPlans grant scoped by resource ARN or by a service condition key is honoured instead of denied, and an Auto Scaling group plan never becomes readable

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingPlans

## Description
This bundle has 2 causes; BOTH must be closed before submitting.

Cause 1 of 2: autoscaling-plans:DescribeScalingPlans is authorized on the Action alone — the statement's Resource scope and its Condition block are ignored, so a grant that cannot match is treated as an allow.
AWS: the AWS Auto Scaling (scaling plans) API defines NO resource ARNs and NO service-specific condition keys for its actions, so autoscaling-plans:DescribeScalingPlans can only be granted on Resource "*" with no service-prefixed condition. Recorded behavior (no model statement covers authorization, so recorded behavior only): an identity whose only DescribeScalingPlans statement names a scaling-plan ARN pattern (arn:<partition>:autoscaling-plans:<region>:<account>:scalingplan/*), or conditions the statement on a service-prefixed condition key, is refused HTTP 400 with Error.Code 'AccessDeniedException' and the message "User: <caller ARN> is not authorized to perform: autoscaling-plans:DescribeScalingPlans because no identity-based policy allows the autoscaling-plans:DescribeScalingPlans action" — fixed text "User: ", " is not authorized to perform: ", " because no identity-based policy allows the ", " action", with the caller's own user ARN and the action string as the variable parts. Re-granting the same action on Resource "*" (or conditioning only on global keys such as aws:RequestedRegion / Null) makes the identical call succeed with an empty ScalingPlans list.
Emulator: both unmatchable grants ALLOW the call — it answers 200 with {'ScalingPlans': []} — so the denial half of each scenario can never be observed. Both callers' live-ness is already proven in the same check by an unconditioned DescribeScalingPlanResources statement that works, so this is not a credential or propagation artefact.
Why: the emulator grants more than the policy does. Anyone using it to validate least-privilege policies, or to test the AccessDeniedException path of their client, is told an unmatchable grant is sufficient — the exact failure mode that passes in the emulator and is refused in AWS.
Fix: the authorization gate the autoscaling-plans operations are served behind must evaluate the matched statement's Resource and Condition, not only its Action, and must deny with AccessDeniedException (AWS's sentence above, built from the caller ARN and the action) when no statement matches — this service's actions match only Resource "*" and global condition keys, since it defines neither resource ARNs nor service condition keys.
Traces: autoscaling-plans__iam.arn-scoped-scaling-plan-grant-denied, autoscaling-plans__iam.service-prefixed-condition-key-grant-denied.

Cause 2 of 2: a scaling plan whose instruction names an Auto Scaling group never becomes readable through DescribeScalingPlans, so the aws:ResourceTag scenario reaches no verdict at all.
AWS: CreateScalingPlan over an application source of TagFilters with one instruction (ServiceNamespace 'autoscaling', ResourceId 'autoScalingGroup/<group>', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity') is accepted as version 1 and the plan then settles Active and is listed by DescribeScalingPlans(ScalingPlanNames=[plan]) within seconds (Smithy: ScalingPlan declares the required StatusCode; ScalingPlanStatusCode includes Active). The check needs that Active plan only as the setup for its real subject — a DescribeScalingPlans grant conditioned on aws:ResourceTag, which AWS denies because a scaling plan carries no tags.
Emulator: CreateScalingPlan returns, but the poll over DescribeScalingPlans(ScalingPlanNames=[plan]) never reads the plan at all — it ends with no plan read whatsoever (last read None) after burning the check's whole remaining budget, so the plan is never observable and nothing after the setup (the tag-conditioned denial, then the same read allowed once the condition is dropped) is exercised. The same create/poll pair converges for an instruction in the dynamodb namespace, so what distinguishes this one is the Auto Scaling group instruction. Hypothesis: the create's cross-service policy-install path for the 'autoscaling' namespace (src/state/application_auto_scaling.rs, whose OWNED_NAMESPACES excludes 'autoscaling') either stalls the call or leaves the plan unreportable; the same symptom is filed for service autoscaling__autoscaling-plans and should be fixed once.
Why: every scaling-plan flow over an Auto Scaling group — the single most common scaling-plan target — is dead in the emulator: the plan cannot be read back after it is created, so no client can wait for it, inspect it or build on it.
Fix: the CreateScalingPlan handler plus the plan store and its cross-service install path in the autoscaling-plans crate must make an autoscaling-namespace plan settle and be reported by DescribeScalingPlans exactly as a dynamodb-namespace plan is.
Traces: autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied.

## Evidence
Suite simparity-behavioral-aws-v1, service autoscaling-plans__iam: 0/3 passed, 3 failed (all [mismatch]).

Cause 1 — check autoscaling-plans__iam.arn-scoped-scaling-plan-grant-denied:
  AssertionError: expected the call to be refused, but it succeeded: {'ScalingPlans': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: ('AccessDeniedException', "User: <user ARN> is not authorized to perform: autoscaling-plans:DescribeScalingPlans because no identity-based policy allows the autoscaling-plans:DescribeScalingPlans action") while the only grant for that action names Resource 'arn:<partition>:autoscaling-plans:<region>:<account>:scalingplan/*'; after re-granting on Resource '*', the same call answers 200 with an empty ScalingPlans list.
  Actual: 200 with an empty ScalingPlans list under the ARN-scoped grant.

  check autoscaling-plans__iam.service-prefixed-condition-key-grant-denied:
  AssertionError: expected the call to be refused, but it succeeded: {'ScalingPlans': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: the same AccessDeniedException sentence for an identity whose DescribeScalingPlans statement is conditioned on a service-prefixed condition key, while the caller conditioned only on global keys (aws:RequestedRegion, Null) reads 200.
  Actual: the service-conditioned caller is served 200.
  In both checks an unconditioned autoscaling-plans:DescribeScalingPlanResources statement on the same identity is exercised FIRST and answers normally, proving the key and policy are live before the expected denial.

Cause 2 — check autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied:
  AssertionError: plan never settled; last read None (check_...py line 55, _settled)
  Expected: after CreateScalingPlan with ApplicationSource TagFilters {sim2real: <label>} and one 'autoscaling' / 'autoScalingGroup/<group>' / 'autoscaling:autoScalingGroup:DesiredCapacity' instruction, DescribeScalingPlans(ScalingPlanNames=[plan]) reports the plan and it settles StatusCode 'Active'.
  Actual: the poll never reads the plan at all for the whole remaining budget, so the tag-conditioned denial it was staging is never reached.

## Steps to Reproduce
1. Point the behavioral harness at the emulator and run the autoscaling-plans__iam checks.
2. Cause 1: create an IAM user with an inline policy of two statements — {Allow, autoscaling-plans:DescribeScalingPlanResources, Resource '*'} and {Allow, autoscaling-plans:DescribeScalingPlans, Resource 'arn:aws:autoscaling-plans:<region>:<account>:scalingplan/*'} — and call DescribeScalingPlans(ScalingPlanNames=['anything']) with its keys -> 200 with an empty list instead of AccessDeniedException. Repeat with the second statement granted on Resource '*' but Condition StringEquals on a service-prefixed autoscaling-plans condition key -> again 200 instead of AccessDeniedException. Then grant the action on Resource '*' with no condition -> 200 (correct).
3. Cause 2: create a VPC, subnet, launch template and an empty Auto Scaling group tagged {sim2real: <label>}, then CreateScalingPlan(ScalingPlanName=<plan>, ApplicationSource={'TagFilters': [{'Key': 'sim2real', 'Values': [<label>]}]}, ScalingInstructions=[{ServiceNamespace 'autoscaling', ResourceId 'autoScalingGroup/<group>', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity', MinCapacity 0, MaxCapacity 1, one ASGAverageCPUUtilization target-tracking configuration}]). Poll DescribeScalingPlans(ScalingPlanNames=[<plan>]) -> it never returns the plan.
