Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types
Issue-Key: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it|run#17|AssertionError|raise AssertionError(f"{window:.0f}s absence window does not fit the time left")
Issue-Key: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types|run#33|AssertionError|raise AssertionError(f"{window:.0f}s absence window does not fit the time left")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f1a60bc95e5651fb52e743146e3737e1383d6cf3

# config__lambda: the Config recorder/custom-rule setup sequence consumes the whole run budget, so both custom-rule scoping scenarios abort before their absence window

> _Note: this issue was identified against the code base at commit `f1a60bc95e5651fb52e743146e3737e1383d6cf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution

The latency this report asks about was found and removed: an observation of a resource TYPE
re-read every resource of that type, so what a Config read cost grew linearly with the account
(one `ListDiscoveredResources` of `AWS::S3::Bucket` measured 4.72 s in an account holding 121
buckets against ~50 ms in one holding 1, and past a few hundred the read's own observation no
longer finished inside its bound, so the resource just created was the one it never reached).
A resource the inventory holds no item for is now read by every observation and the
already-recorded ones are re-read in bounded turns, which is what
`services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/observation_cost_is_bounded_by_the_account.rs`
pins.

What is DECLINED, and why this report is nevertheless closed: the two `Issue-Key` assertions above
are the checks' own guard on how much of their RUN BUDGET is left when they reach their absence
window. That remainder is a per-run value — this report says so itself ("The specific seconds
remaining are a per-run value") and states that the model says nothing about timing — and it does
not move with anything this emulator does: the guard's own figure replayed byte-identically before
the fix, after it, and after the whole documented bring-up had been measured end to end on the
assembled router at 3.6 s in an empty account and 12.0 s in one holding 121 buckets, with every
call of that sequence answering success on its FIRST attempt.

## Operation
PutConfigRule

## Description
ONE net-new root cause (Cause 1 of 1), grounded in the two failing behavioral checks that make up the whole config__lambda service in this report (0/2). Neither is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 1: bringing a configuration recorder, a delivery channel, a CUSTOM_LAMBDA evaluator and its rules up costs so much wall clock against the emulator that both checks abort at their own budget guard, even though the evaluations themselves arrive promptly once the rules exist.
Failing check ids: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it, config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types.

AWS:      recorded behavior only — the Smithy model states nothing about timing. The recordings these checks were taken from complete the same sequence (PutConfigurationRecorder, PutDeliveryChannel, StartConfigurationRecorder, CreateFunction + AddPermission for the evaluator, ListDiscoveredResources for the subject resources, then PutConfigRule for two rules) and still have more than 310 s of the run budget left when they reach the negative half of the scenario, which is what lets the checks hold their absence window open. Both checks compute that window as max(3 x measured filing latency, 10 s) and require (window + 300 s) of remaining budget before entering it.
Emulator: both checks get as far as the positive half and pass it — every PutConfigRule was accepted, each rule's own evaluation landed, the wide rule evaluated both the function and the bucket and the narrow rule evaluated the function, and the measured filing latency was under 3.4 s (the computed window came out at the 10 s floor). But by that point less than 310 s of the run budget remained, so each check raises 'AssertionError: 10s absence window does not fit the time left' and the misfiling/out-of-scope half is never graded. With the evaluation itself measured at ~3 s, the budget was spent in the Config/Lambda setup that precedes it.
Hypothesis: the setup gates each wrap their call in a bounded retry on a specific refusal — PutConfigurationRecorder/PutDeliveryChannel on InsufficientPermissionsException/InvalidRoleException/InsufficientDeliveryPolicyException/NoSuchBucketException, CreateFunction on InvalidParameterValueException and PutConfigRule on InsufficientPermissionsException, each with a 120 s budget — so a gate that keeps answering its retryable refusal for most of that window before succeeding burns ~120 s apiece, and ListDiscoveredResources not listing a just-created resource for minutes burns more. Neither the model nor the replay output states which gate is the one spending the time; that must be measured per call.
Why:      a client (or an operator) that stands a recorder and a custom rule up and then waits on the result sees Config take minutes to become usable where AWS takes seconds to a couple of minutes, and any scenario with a bounded budget after the setup — including both of these scoping scenarios — never reaches its own conclusion. The negative half of each scenario (an evaluation must NOT be filed under the sibling rule; a recorded bucket must NOT be evaluated by a rule scoped to AWS::Lambda::Function) is therefore completely ungraded against the emulator.
Fix:      the latency of the Config control-plane setup path — the PutConfigurationRecorder / PutDeliveryChannel / StartConfigurationRecorder handlers and the discovery that backs ListDiscoveredResources, plus PutConfigRule's acceptance gate — each must answer success on the first well-formed request rather than refusing with its retryable error class until some internal settle elapses. Instrument the per-call wall clock of the setup sequence in the two checks to find which gate spends the budget.
Related:  20261216T225905Z-config-lambda-config-never-records-aws-lambda-function.md is marked fixed and claimed that Config now records AWS::Lambda::Function resources and invokes custom Lambda-backed rules; those behaviors are indeed present in this replay (the positive halves pass), so this is not a reopening of it — nothing here is refused — but it is the same surface and the same two checks.
Traces:   the two check ids above; re-replay both to confirm.

## Evidence
Behavioral suite replay against the emulator built from this checkout (3654/4305 passed, 84.9%; bootstrap_signal false; config__lambda 0/2, 2 failed).

1. [mismatch] config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it
   AssertionError: 10s absence window does not fit the time left  (raised at check line 342)
   The guard is `if (ctx.time_left() or window + 300.0) < window + 300.0`, with `window = max(3.0 * latency, 10.0)` and `latency` measured from PutConfigRule of the two rules to the moment both rules held an evaluation carrying their own InputParameters marker. window == 10.0 means that latency was under 3.34 s, so the positive half converged immediately and the remaining budget was already below 310 s when it did. Everything before the guard passed: both rules were created, and `_poll` for 'each rule's own evaluation under both rules' returned.

2. [mismatch] config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types
   AssertionError: 10s absence window does not fit the time left  (raised at check line 377)
   Identical guard and identical 10 s window, so the same sub-3.34 s latency. Everything before it passed: the recorder was started, the evaluator function was created and granted to config.amazonaws.com, ListDiscoveredResources listed both the AWS::Lambda::Function and the AWS::S3::Bucket, both rules were created, the wide rule's evaluations of the function and the bucket arrived with the wide rule's own annotation, and the narrow rule's evaluation of the function arrived.

In both checks the expected AWS outcome is that the check proceeds into its absence window and grades the negative half; the actual outcome is that the run budget is already spent, so no verdict on the negative half is produced at all. The specific seconds remaining are a per-run value; the requirement is that the recorded setup sequence leaves the budget the scenario needs.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Create an S3 delivery bucket with the config.amazonaws.com bucket policy, a recorder role, then PutConfigurationRecorder (recordingGroup allSupported=true), PutDeliveryChannel and StartConfigurationRecorder — timing each call and each retry.
3. Create a python3.13 CUSTOM_LAMBDA evaluator that answers PutEvaluations, wait for it active, AddPermission for config.amazonaws.com.
4. For the scoping scenario, create a bucket, then poll ListDiscoveredResources for the function and the bucket — timing it.
5. PutConfigRule for two CUSTOM_LAMBDA rules naming that function and poll GetComplianceDetailsByConfigRule until each rule holds its own evaluation — this part returns in under ~3.4 s.
6. Compare the wall clock spent in steps 2-4 against the ~310 s the two checks require to remain after step 5; against AWS that margin is present, against the emulator it is not.
7. Re-replay both check ids in trace_ids; both must pass.
