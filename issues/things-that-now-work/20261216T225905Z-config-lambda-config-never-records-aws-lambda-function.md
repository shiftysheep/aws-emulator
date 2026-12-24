Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__lambda.evaluator-lists-discovered-functions-and-evaluates-each-of-its-own config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it config__lambda.periodic-custom-rule-delivers-input-parameters-as-rule-parameters
Issue-Key: config__lambda.evaluator-lists-discovered-functions-and-evaluates-each-of-its-own|_discovered#15|AssertionError|raise AssertionError(f"the recorder did not list the check's own {rtype} in "
Issue-Key: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types|_discovered#18|AssertionError|raise AssertionError(f"the recorder did not list the check's own {rtype} in "
Issue-Key: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it|_poll#14|AssertionError|raise AssertionError(f"{what} not seen within {budget:.0f}s; last read: {value!r}"[:900])
Issue-Key: config__lambda.periodic-custom-rule-delivers-input-parameters-as-rule-parameters|_poll#17|AssertionError|raise AssertionError(f"{what} not seen within {budget:.0f}s; last read: {value!r}"[:900])
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# config__lambda: Config never records AWS::Lambda::Function resources and never invokes custom (Lambda-backed) rules, so no custom evaluation ever lands (2 causes)

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
TWO distinct net-new root causes behind all four failing checks of service heading `config__lambda`. TWO CAUSES must be closed before submitting.

No open issue covers them. Nearest neighbours checked: 20261216T212303Z-acm-config-acm-certificates-are-never-recorded-as.md is the same FAMILY as cause 1 but for ACM certificates under service heading `acm__config`; 20261108T194913Z-config-a-cloudformation-deployed-custom-lambda-aws-config.md (named in an earlier filing) is about a CloudFormation-deployed custom rule, not the Config→Lambda invocation path exercised here; 20261216T182542Z-config-sqs-the-unrecorded-vs-recorded-read-path--r2.md and 20261208T013732Z-config-sqs-a-stopped-then-restarted-configuration-recorder--r4.md cover SQS-queue recording and recorder stop/restart.

--- Cause 1 of 2: a running configuration recorder whose recording group covers AWS::Lambda::Function never produces a configuration item or a discovered-resource row for a Lambda function.
AWS: with a started recorder (DescribeConfigurationRecorderStatus reporting recording=true, lastStatus Success) whose recording group includes the type, creating a Lambda function makes Config discover it: ListDiscoveredResources(resourceType='AWS::Lambda::Function') lists the function (resourceId/resourceName naming it) and GetResourceConfigHistory returns a configuration item for it (recorded behavior; Config's documented supported-resource-type coverage).
Emulator: the recorder is created, started and reports ('Success', None), but the check's own function is never listed — the discovered-resource read stays empty for the whole budget.
Why: every Config workflow built on Lambda inventory (rules scoped to AWS::Lambda::Function, resource-compliance reads keyed by the function's resourceId, config-history audits) has nothing to evaluate, and a client cannot distinguish "not yet recorded" from "never recorded".
Fix: the configuration recorder's resource-discovery/recording path for AWS::Lambda::Function — emit the discovered-resource row and the configuration item when a function is created/updated under a recording group that covers the type.
Traces: config__lambda.evaluator-lists-discovered-functions-and-evaluates-each-of-its-own, config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types.

--- Cause 2 of 2: a custom rule backed by a Lambda function is never invoked, so no evaluation it would deliver with PutEvaluations ever appears under the rule.
AWS: PutConfigRule with Source {Owner: CUSTOM_LAMBDA, SourceIdentifier: <function arn>, SourceDetails} makes Config INVOKE that function with an invoking event carrying a ResultToken and the rule's InputParameters as `ruleParameters`; the function calls PutEvaluations with that token, and the evaluation is filed under the rule whose event carried it — GetComplianceDetailsByConfigRule for the rule then lists it (here: exactly one AWS::::Account result per rule, whose Annotation echoes that rule's own marker/parameters), and DescribeComplianceByConfigRule reports the rule COMPLIANT. A periodic custom rule invoked on its MaximumExecutionFrequency delivers the rule's current InputParameters as ruleParameters, and an updated parameter set appears in the next invocation. (Recorded behavior; documented for Lambda-backed Config rules.)
Emulator: no evaluation ever lands. Reading the two token-scoped rules returns {'<rule-east>': [], '<rule-west>': []} and the periodic rule's evaluation list stays []; neither rule is ever invoked, so no result token is minted and no annotation/parameters are delivered. The downstream requirements (an evaluation is filed only under the rule whose token carried it; the rule's InputParameters arrive as ruleParameters) are unreachable.
Why: Lambda-backed custom rules are the main extension point of AWS Config; with no invocation a client's evaluator is never exercised, rules stay without verdicts forever, and the compliance summary never converges — a caller cannot tell a broken evaluator from an emulator that never calls it.
Fix: the Config rule evaluation engine — invoke the CUSTOM_LAMBDA source function (on rule creation, on StartConfigRulesEvaluation, on configuration-item changes for the rule's scope, and on the periodic MaximumExecutionFrequency cadence), mint a per-invocation ResultToken bound to that rule, pass the rule's InputParameters as ruleParameters in the invoking event, and file PutEvaluations results under the rule the presented token belongs to.
Traces: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it, config__lambda.periodic-custom-rule-delivers-input-parameters-as-rule-parameters.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 193/237 passed, bootstrap_signal false (the emulator was serving — 177/199 `config` checks and 2/2 `config__lambda__sqs` checks passed). Service heading `config__lambda`: 0/4 passed.

Cause 1 — config__lambda.evaluator-lists-discovered-functions-and-evaluates-each-of-its-own [mismatch]:
  Recorder created with a role and delivery bucket and started; CreateFunction for the check's own evaluator; then ListDiscoveredResources for the type.
  File "check_config__lambda_evaluator_lists_discovered_functions_and_evaluates_each_of_its_own.py", line 328, in _discovered
  AssertionError: the recorder did not list the check's own AWS::Lambda::Function; recorder status (last, error): [('Success', None)]
  expected: the function listed as a discovered AWS::Lambda::Function with a configuration item.
  Identical failure in config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types.

Cause 2 — config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it [mismatch]:
  Two custom rules (Source Owner CUSTOM_LAMBDA, one function, InputParameters {'marker': <per-rule marker>}); each invocation's function calls PutEvaluations with the token from its own event.
  File "check_config__lambda_evaluation_lands_only_under_the_rule_whose_result_token_carried_it.py", line 292, in _poll
  AssertionError: each rule's own evaluation under both rules not seen; last read: {'<rule-east>': [], '<rule-west>': []}
  expected: each rule holds exactly one AWS::::Account evaluation whose Annotation carries that rule's own marker and rule name, and DescribeComplianceByConfigRule reports COMPLIANT for both.
  config__lambda.periodic-custom-rule-delivers-input-parameters-as-rule-parameters [mismatch]: "an evaluation carrying the first parameters not seen; last read: []" — expected an evaluation whose delivered ruleParameters equal the rule's InputParameters, then the updated set after the parameters change.

Note on timing: both Cause 2 checks and both Cause 1 checks report a negative remaining budget (e.g. "not seen within -63s", "in -245s"), i.e. the Config/IAM/S3/Lambda bring-up before the polling consumed the whole wall budget, so the polls got little or no time. The grounded divergence is nevertheless the empty read against a recorder reporting lastStatus Success and rules that exist: nothing was ever recorded and no evaluation was ever filed. Per-run values (function/rule/bucket/role names from ctx.unique_name, the account id, markers, timestamps) are not part of any requirement.

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. Cause 1: put and start a configuration recorder (role + delivery channel bucket) with a recording group covering AWS::Lambda::Function, create a Lambda function, then poll ListDiscoveredResources(resourceType='AWS::Lambda::Function') and GetResourceConfigHistory for it — the function must be listed with a configuration item while the recorder reports recording=true / lastStatus Success.
3. Cause 2: create a Lambda evaluator that calls config:PutEvaluations with the ResultToken from its invoking event and annotates the event's ruleParameters; PutConfigRule twice with Source {Owner:'CUSTOM_LAMBDA', SourceIdentifier:<function arn>} and a distinct InputParameters marker per rule. Each rule must be invoked, and GetComplianceDetailsByConfigRule for each must hold exactly one AWS::::Account evaluation whose Annotation carries that rule's own marker — never the sibling's — with DescribeComplianceByConfigRule reporting COMPLIANT for both.
4. Also create a PERIODIC custom rule with InputParameters and confirm the invocation delivers them as ruleParameters, and that updating InputParameters changes the parameters delivered to the next invocation.
5. Re-replay the four check ids in trace_ids to confirm the fix.
