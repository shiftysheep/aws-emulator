Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied
Issue-Key: autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied|_settled#10|AssertionError|raise AssertionError(f"plan never settled; last read {last!r}")
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 6f4ca288a35f3a66151788f0b2fb7537749cc2a2

# autoscaling-plans__iam: a scaling plan over an Auto Scaling group is never readable by DescribeScalingPlans, so the aws:ResourceTag grant differential is unreachable

> _Note: this issue was identified against the code base at commit `6f4ca288a35f3a66151788f0b2fb7537749cc2a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScalingPlan

## Description
This bundle has 1 cause.

Cause 1 of 1: CreateScalingPlan whose instruction names an Amazon EC2 Auto Scaling group is accepted, but DescribeScalingPlans never reports the plan at all, so the whole permissions scenario built on that plan never starts. Failing check: autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied.

AWS: CreateScalingPlan(ScalingPlanName=<plan>, ApplicationSource={TagFilters:[{Key,Values}]}, ScalingInstructions=[{ServiceNamespace 'autoscaling', ResourceId 'autoScalingGroup/<group>', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity', MinCapacity, MaxCapacity, TargetTrackingConfigurations=[{PredefinedScalingMetricSpecification ASGAverageCPUUtilization, TargetValue}]}]) is accepted and returns the required ScalingPlanVersion (Smithy: CreateScalingPlan input requires ScalingPlanName/ApplicationSource/ScalingInstructions, output requires ScalingPlanVersion; errors are ConcurrentUpdateException, InternalServiceException, LimitExceededException, ValidationException — none of which is returned here). DescribeScalingPlans(ScalingPlanNames=[<plan>]) then reports that plan, whose required StatusCode leaves CreationInProgress and settles 'Active' within seconds (recorded behavior; Smithy: ScalingPlan.StatusCode is required, ScalingPlanStatusCode includes CreationInProgress and Active).

Emulator: the create returns without error, but the DescribeScalingPlans poll reads NO plan for the whole remaining budget — the check fails with AssertionError 'plan never settled; last read None', i.e. ScalingPlans came back empty on every poll, never even CreationInProgress. The identical create-then-poll sequence does converge for an instruction in the 'dynamodb' namespace (the autoscaling-plans-only checks do observe their plans), so what distinguishes this one is the 'autoscaling'-namespace instruction. Hypothesis: the create's cross-service install path for a namespace the Application Auto Scaling state module does not own (src/state/application_auto_scaling.rs, whose OWNED_NAMESPACES excludes 'autoscaling') either aborts the install or leaves the plan unrecorded in the plan store that DescribeScalingPlans reads.

Why: an Auto Scaling group is the canonical scaling-plan target. A client that creates such a plan can never read it back — it cannot wait for Active, cannot inspect what the plan covers, and cannot drive any dependent step. Here it makes the entire autoscaling-plans/IAM authorization differential unobservable: the check can never reach the DescribeScalingPlanResources read by a scoped caller, nor the AccessDeniedException expected from a DescribeScalingPlans grant conditioned on aws:ResourceTag/<key> (a scaling plan carries no tags, so AWS denies that call with code 'AccessDeniedException' and the message 'User: <caller ARN> is not authorized to perform: autoscaling-plans:DescribeScalingPlans because no identity-based policy allows the autoscaling-plans:DescribeScalingPlans action' — the fixed text is everything but the caller ARN, which comes from the request's signing principal, and the action name, which comes from the operation), nor the re-granted unconditioned read that must then list the plan Active. Those authorization behaviors are therefore unverified by this run, not shown to be correct.

Fix: the CreateScalingPlan handler and the plan store in the autoscaling-plans crate (plus the cross-service install path it calls) must record and report an 'autoscaling'-namespace plan through DescribeScalingPlans exactly as a 'dynamodb'-namespace plan is, settling it out of CreationInProgress into Active. Related open issue 20261229T120718Z-autoscaling-autoscaling-plans-a-scaling-plan-over-an.md reports the same symptom under service autoscaling__autoscaling-plans and names this check in its text, but it does not carry this check's replay key, so this check is filed here under its own service; the two should be fixed together.

Traces: autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied.

## Evidence
Suite simparity-behavioral-aws-v1, service autoscaling-plans__iam: 2/3 passed, 1 failed ([mismatch]).

check autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied:
  AssertionError: plan never settled; last read None
  (check_autoscaling_plans__iam_resource_tag_grant_on_a_scaling_plan_denied.py line 55 in _settled, reached from run line 217)

  Expected: after CreateScalingPlan over a tag-filter application source with one instruction on 'autoScalingGroup/<group>' (ScalableDimension autoscaling:autoScalingGroup:DesiredCapacity, ASGAverageCPUUtilization, TargetValue 50.0), DescribeScalingPlans(ScalingPlanNames=[<plan>]) returns the plan and its StatusCode leaves CreationInProgress/UpdateInProgress and is 'Active'.
  Actual: every DescribeScalingPlans poll returns an empty ScalingPlans list (last read None) until the check's budget is exhausted; the plan is never visible in any state.

  Blocked downstream (never reached, hence unverified): the scoped caller's DescribeScalingPlanResources read; the AccessDeniedException refusal of DescribeScalingPlans granted only under Condition StringEquals aws:ResourceTag/<key>; the subsequent unconditioned grant listing the plan Active.

## Steps to Reproduce
1. Point the behavioral harness at the emulator and run check autoscaling-plans__iam.resource-tag-grant-on-a-scaling-plan-denied.
2. Create a VPC, a subnet, a launch template and an Auto Scaling group (MinSize 0, MaxSize 1, DesiredCapacity 0) tagged {sim2real: <label>}.
3. Call autoscaling-plans CreateScalingPlan(ScalingPlanName=<plan>, ApplicationSource={'TagFilters':[{'Key':'sim2real','Values':[<label>]}]}, ScalingInstructions=[{ServiceNamespace 'autoscaling', ResourceId 'autoScalingGroup/<group>', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity', MinCapacity 0, MaxCapacity 1, TargetTrackingConfigurations=[{PredefinedScalingMetricSpecification {'PredefinedScalingMetricType':'ASGAverageCPUUtilization'}, TargetValue 50.0}]}]) — it is accepted.
4. Poll DescribeScalingPlans(ScalingPlanNames=[<plan>]) -> ScalingPlans is empty on every call; the plan never appears as CreationInProgress or Active.
5. For contrast, repeat steps 3-4 with ServiceNamespace 'dynamodb' / ResourceId 'table/<table>' / ScalableDimension 'dynamodb:table:ReadCapacityUnits' -> that plan is reported and settles, showing the divergence is specific to the 'autoscaling' namespace.
