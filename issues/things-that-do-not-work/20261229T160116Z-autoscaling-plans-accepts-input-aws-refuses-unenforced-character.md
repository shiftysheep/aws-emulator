Issue-Source: trace-sweep-divergence
Issue-Trace: autoscalingplans-create-plan-stack-arn-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscalingplans-create-plan-stack-arn-pattern autoscalingplans-create-plan-tag-filter-key-pattern autoscalingplans-forecast-resource-id-character-class-boundaries autoscalingplans-describe-plan-name-filter-grammar autoscalingplans-customized-scaling-metric-statistic-enum-precedes-dimension-rule
Issue-Shape-Id: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Key: autoscaling-plans|CreateScalingPlan|4xx->2xx|$.__type
Issue-Key: autoscaling-plans|CreateScalingPlan|4xx->2xx|$.message
Issue-Key: autoscaling-plans|CreateScalingPlan|4xx->2xx|status
Issue-Key: autoscaling-plans|CreateScalingPlan|2xx->4xx|$.ScalingPlanVersion
Issue-Key: autoscaling-plans|CreateScalingPlan|2xx->4xx|status
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans[*].ApplicationSource.CloudFormationStackARN
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans[*].CreationTime
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans[*].LastMutatingRequestTime
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans[*].StatusStartTime
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans[*].ApplicationSource.TagFilters[*]
Issue-Key: autoscaling-plans|GetScalingPlanResourceForecastData|4xx->2xx|$.__type
Issue-Key: autoscaling-plans|GetScalingPlanResourceForecastData|4xx->2xx|$.message
Issue-Key: autoscaling-plans|GetScalingPlanResourceForecastData|4xx->2xx|status
Issue-Key: autoscaling-plans|DescribeScalingPlans|4xx->2xx|$.__type
Issue-Key: autoscaling-plans|DescribeScalingPlans|4xx->2xx|$.message
Issue-Key: autoscaling-plans|DescribeScalingPlans|4xx->2xx|status
Issue-Key: autoscaling-plans|CreateScalingPlan|4xx->2xx|$.Message
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans[*]
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$
Issue-Key: autoscaling-plans|DescribeScalingPlans|2xx->2xx|$.ScalingPlans
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Commit: 3270b5c251969970d629a7774d333cb45d3f781e

# autoscaling-plans accepts input AWS refuses: unenforced character-class patterns and the unsupported-dimension customized-metric rule

> _Note: this issue was identified against the code base at commit `3270b5c251969970d629a7774d333cb45d3f781e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScalingPlan

## Description
Four independent root causes in the autoscaling-plans service, all of the same family: a request AWS refuses with HTTP 400 ValidationException is ACCEPTED (HTTP 200), and in the CreateScalingPlan cases the invalid value is then persisted and echoed back, which also poisons every later step of the fixture. This bundle has 4 causes; ALL FOUR must be closed before submitting.

Related open issues that do NOT cover these: 20261229T120718Z-autoscaling-plans-3-net-new-causes-duplicate-plan.md (duplicate-name wording, predictive enum set order, ReplaceExternalPolicies semantics) and 20261022T175157Z-auto-scaling-plans-plan-lifecycle-has-no-application.md (plan status narrative / deferred resource validation). Neither concerns the input-shape patterns below nor the scalable-dimension rule of Cause 4.

Cause 1 of 4: CreateScalingPlan does not enforce the XML-string character-class pattern on ApplicationSource.CloudFormationStackARN or on ApplicationSource.TagFilters[].Key.
AWS: Smithy: ApplicationSource$CloudFormationStackARN targets XmlString with pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; TagFilter$Key targets XmlStringMaxLen128 with @length 1..128 and the same pattern; error ValidationException (errorKind client, httpError 400, awsQueryError code ValidationException). A value carrying a C0 control character other than CR/LF/TAB (e.g. U+0007 BEL in the stack ARN, U+0001 in a tag key) therefore fails the pattern, and the recorded response is HTTP 400 with __type 'ValidationException' and message "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*" — the fixed text is the whole envelope ("1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "), the variable parts are the lowerCamel member path built from the request (applicationSource.cloudFormationStackARN, the indexed tagFilters member path for a tag key) and the pattern itself; AWS omits the value for this member because it is not printable.
Emulator: answers HTTP 200 and creates the plan, storing the control character verbatim — a later DescribeScalingPlans echoes 'arn:aws:cloudformation:...:stack/<name>/<id>\x07' and TagFilters[0].Key 'sim2real\x01plan-src'. Because the plan name is then already taken, the fixture's NEXT CreateScalingPlan — the one carrying the legal value (a TAB inside the key, a clean ARN) that AWS accepts with ScalingPlanVersion 1 — is refused HTTP 400 by the emulator, so the accept/refuse verdicts are exactly inverted and the wrong plan is the one that exists.
Why: a client gets a plan created from input AWS rejects, then cannot create the legal plan it intended under the same name, and every subsequent read of that application source returns a control character AWS would never store — so any consumer that round-trips the ARN or the tag key (a CloudFormation lookup, a tag filter match) is driven off a value the service contract forbids.
Fix: the request-validation layer for CreateScalingPlan (services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/src/ops/create_scaling_plan.rs and the shared member checks it calls in src/ops/types.rs) must apply the modeled @pattern to ApplicationSource$CloudFormationStackARN and TagFilter$Key before any state mutation, emitting the standard constraint-violation envelope above.
Traces: autoscalingplans-create-plan-stack-arn-pattern#task#3 (400 expected, 200 got) with its consequences #task#4 (200 expected, 400 got) and #task#5 (stored ARN echoed with the control character), and autoscalingplans-create-plan-tag-filter-key-pattern#task#5 (stored tag key echoed as 'sim2real\x01plan-src' where the accepted plan should have carried 'sim2real\tplan-src').

Cause 2 of 4: GetScalingPlanResourceForecastData does not enforce the character-class pattern on ResourceId.
AWS: Smithy: GetScalingPlanResourceForecastDataRequest$ResourceId is required and targets XmlString with pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; the service-common error ValidationException applies (httpError 400). A resource id containing a character outside that class is refused HTTP 400 with __type 'ValidationException' and message "1 validation error detected: Value at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*" — fixed envelope, variable part the member path 'resourceId'.
Emulator: answers HTTP 200 with a forecast-data response and no __type/message at all, for a resource id AWS never admits.
Why: the operation's input contract is not enforced, so a client's malformed resource id silently yields an empty/invented forecast instead of the refusal that tells it the id is wrong — a bug in the caller is converted into plausible-looking data.
Fix: the input validation for GetScalingPlanResourceForecastData (src/ops/get_scaling_plan_resource_forecast_data.rs, before the lookup) must apply the modeled @pattern to ResourceId.
Traces: autoscalingplans-forecast-resource-id-character-class-boundaries#task#1 and #task#7 (both 400 expected, 200 got).

Cause 3 of 4: DescribeScalingPlans does not enforce the ScalingPlanNames member pattern for values outside POSIX \p{Print}.
AWS: Smithy: ScalingPlanNames is a list whose member is ScalingPlanName with @length 1..128 and pattern ^[\p{Print}&&[^|:/]]+$ — \p{Print} is the ASCII printable class, so a name containing a non-ASCII letter (e.g. 'é') fails it. Recorded behavior: HTTP 400, __type 'ValidationException', message "1 validation error detected: Value '[<the whole list>]' at 'scalingPlanNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\p{Print}&&[^|:/]]+]".
Emulator: answers HTTP 200 with a (empty) plan list and no error for the same request.
Why: a client passing a name the service cannot hold receives an empty result set indistinguishable from "no such plan", instead of the validation refusal that says the name itself is illegal.
Fix: the input validation for DescribeScalingPlans (src/ops/describe_scaling_plans.rs / the shared member checks) must apply the modeled @pattern to every ScalingPlanNames member, using the full ASCII-only semantics of \p{Print} rather than a printable/any-character approximation. (The message FORMAT for this same member is Cause 2 of the companion wording issue filed in this sweep.)
Traces: autoscalingplans-describe-plan-name-filter-grammar#task#2 (400 expected, 200 got).

Cause 4 of 4: CreateScalingPlan accepts a CustomizedScalingMetricSpecification on a scalable dimension that does not support one, instead of refusing the plan.
AWS: Smithy: TargetTrackingConfiguration$CustomizedScalingMetricSpecification (CustomizedScalingMetricSpecification: MetricName, Namespace, Dimensions, Statistic, Unit) and ScalingInstruction$ScalableDimension, whose documented dynamodb values are dynamodb:table:ReadCapacityUnits / WriteCapacityUnits etc.; error ValidationException (httpError 400). Recorded behavior: a plan whose instruction targets a dimension that supports only predefined metrics is refused HTTP 400 with __type 'ValidationException' and Message "Scalable dimension <ScalableDimension> does not support CustomizedMetricSpecification." — fixed text "Scalable dimension " and " does not support CustomizedMetricSpecification.", the single variable part being the instruction's own ScalableDimension value; note this class uses the 'Message' key, not 'message'. This refusal is reached only AFTER the per-member enum checks pass, so it is a semantic rule layered on top of input validation.
Emulator: answers HTTP 200, creates the plan, and DescribeScalingPlans then reports the whole plan (StatusCode CreationInProgress, then Active) where AWS reports ScalingPlans: []. The plan also survives teardown: the teardown poll for an empty plan list never converges (1 item after 37 attempts, capped at 180 s), because a plan that should never have existed is still there.
Why: a client is told its predictive/customized-metric configuration is valid for a dimension AWS refuses it on, so the plan it believes is scaling the resource is one AWS would never have created, and a cleanup loop that waits for the plan to disappear hangs.
Fix: the semantic validation of CreateScalingPlan/UpdateScalingPlan (src/ops/create_scaling_plan.rs, after member validation and before insertion into src/state.rs) must reject a TargetTrackingConfiguration carrying CustomizedScalingMetricSpecification when the instruction's ScalableDimension does not support customized metrics, with the sentence above.
Traces: autoscalingplans-customized-scaling-metric-statistic-enum-precedes-dimension-rule#task#4 (400 expected, 200 got), #task#5 (plan present where AWS returns none) and #teardown#7 (plan list never empties).

## Evidence
Trace set simparity-wire-aws-v1, service autoscaling-plans (22 fixtures replayed, 113/144 steps passed, 31 mismatched). No cluster in this bundle carries stub_path or owned_by.

Cause 1 — fixture autoscalingplans-create-plan-stack-arn-pattern, step task#3 (CreateScalingPlan):
  expected status 400, actual 200; $.__type missing (expected 'ValidationException'); $.message missing (expected "1 validation error detected: Value at 'applicationSource.cloudFormationStackARN' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*").
  Same cluster: autoscalingplans-create-plan-tag-filter-key-pattern#task#3.
  Consequence step task#4 (CreateScalingPlan with the LEGAL value): expected 200 with $.ScalingPlanVersion 1, actual 400 (plan name already consumed by the request that should have been refused); same for autoscalingplans-create-plan-tag-filter-key-pattern#task#4.
  Consequence step task#5 (DescribeScalingPlans): $.ScalingPlans[0].ApplicationSource.CloudFormationStackARN expected 'arn:aws:cloudformation:...:stack/<name>/<id>', got the same string with a trailing \x07; autoscalingplans-create-plan-tag-filter-key-pattern#task#5: TagFilters[0].Key expected 'sim2real\tplan-src', got 'sim2real\x01plan-src'.

Cause 2 — fixture autoscalingplans-forecast-resource-id-character-class-boundaries, steps task#1 and task#7 (GetScalingPlanResourceForecastData): expected 400 / 'ValidationException' / "1 validation error detected: Value at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*"; actual 200 with no __type and no message.

Cause 3 — fixture autoscalingplans-describe-plan-name-filter-grammar, step task#2 (DescribeScalingPlans): expected 400 / 'ValidationException' / "1 validation error detected: Value '[sim2real-probe-asp-dgram-<id>-é]' at 'scalingPlanNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\p{Print}&&[^|:/]]+]"; actual 200 with no error.

Cause 4 — fixture autoscalingplans-customized-scaling-metric-statistic-enum-precedes-dimension-rule:
  step task#4 (CreateScalingPlan): expected 400 / 'ValidationException' / Message "Scalable dimension dynamodb:table:ReadCapacityUnits does not support CustomizedMetricSpecification."; actual 200.
  step task#5 (DescribeScalingPlans): $.ScalingPlans[0] extra — expected no plan, got the created plan (StatusCode 'CreationInProgress').
  step teardown#7 (DescribeScalingPlans poll): expected {'ScalingPlans': []}; got 1 item (StatusCode 'Active') after 37 attempts, poll capped at 180 s.

Model evidence (services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice/smithy-model/com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice.json): ApplicationSource$CloudFormationStackARN -> XmlString @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; TagFilter$Key -> XmlStringMaxLen128 @length 1..128 + same pattern; GetScalingPlanResourceForecastDataRequest$ResourceId required -> XmlString + same pattern; ScalingPlanNames member -> ScalingPlanName @length 1..128 @pattern ^[\p{Print}&&[^|:/]]+$; ValidationException errorKind client / httpError 400; CustomizedScalingMetricSpecification and ScalingInstruction$ScalableDimension as quoted.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus), or drive the steps below by hand against the autoscaling-plans endpoint.
2. Cause 1: CreateScalingPlan with ApplicationSource.CloudFormationStackARN = a well-formed stack ARN with a trailing U+0007 (fixture autoscalingplans-create-plan-stack-arn-pattern, task#3) -> 200 instead of 400 ValidationException. Then re-issue the same plan name with the clean ARN (task#4) -> 400 instead of 200, and DescribeScalingPlans (task#5) -> the stored ARN still carries the \x07. Repeat with ApplicationSource.TagFilters[0].Key = 'sim2real\x01plan-src' (fixture autoscalingplans-create-plan-tag-filter-key-pattern) for the TagFilter$Key member.
3. Cause 2: GetScalingPlanResourceForecastData with ServiceNamespace 'autoscaling', ScalableDimension 'autoscaling:autoScalingGroup:DesiredCapacity' and a ResourceId containing a character outside [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t] -> 200 instead of 400 ValidationException on 'resourceId'.
4. Cause 3: DescribeScalingPlans with ScalingPlanNames = ['<name>-é'] -> 200 with an empty list instead of 400 ValidationException on 'scalingPlanNames'.
5. Cause 4: CreateScalingPlan with one instruction on ScalableDimension 'dynamodb:table:ReadCapacityUnits' whose TargetTrackingConfigurations[0] carries a CustomizedScalingMetricSpecification (Statistic 'Sum') -> 200 and the plan is created; DescribeScalingPlans then returns it, and deleting/awaiting an empty plan list never converges.
