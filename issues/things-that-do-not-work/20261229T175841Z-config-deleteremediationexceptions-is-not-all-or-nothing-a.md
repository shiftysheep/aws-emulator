Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.delete-remediation-exceptions-batch-with-a-missing-key-rejected-whole
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.delete-remediation-exceptions-batch-with-a-missing-key-rejected-whole|_refused#28|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 659f070a46b4938e8a0c6cfc706d1ea5edd6d006

# config: DeleteRemediationExceptions is not all-or-nothing — a batch pairing a held key with one holding no exception answers 200 with FailedBatches instead of refusing whole with NoSuchRemediationExceptionException

> _Note: this issue was identified against the code base at commit `659f070a46b4938e8a0c6cfc706d1ea5edd6d006`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRemediationExceptions

## Description
ONE net-new root cause in the Config (StarlingDoveService) emulator, grounded in a failing behavioral check that is marked neither ALREADY FILED nor OWNED by an open issue. ONE CAUSE must be closed before submitting.

Cause 1 of 1: DeleteRemediationExceptions treats a mixed batch as partially-applicable instead of refusing it whole.
AWS: Smithy — DeleteRemediationExceptions(ConfigRuleName required, ResourceKeys required, list @length 1..100) models exactly one operation error, NoSuchRemediationExceptionException (errorKind client, httpError 400, documented 'You tried to delete a remediation exception that does not exist.'). Recorded behavior: when the ResourceKeys list pairs a key that HOLDS a remediation exception on the rule with a key that holds none, the whole call is refused — code NoSuchRemediationExceptionException with the message 'Specified RemediationException could not be found.' (that sentence is entirely fixed text; it echoes no resource id, resource type or rule name) — and nothing is removed: three consecutive DescribeRemediationExceptions reads still list the held key's exception alone. The same held key sent ALONE is then accepted with FailedBatches == [] and its exception disappears. The FailedDeleteRemediationExceptionsBatch member exists for per-item service-side failures ('Config creates an exception due to an internal error'), not for a caller-named key that holds no exception.
Emulator: the mixed batch is NOT refused. It answers HTTP 200 with a body reporting the missing key as a failed batch — {'FailedBatches': [{'FailureMessage': 'Specified RemediationException could not be found.', 'FailedItems': [{'ResourceType': 'AWS::SSM::Parameter', 'ResourceId': '<bare key id>'}]}]} — so the correct sentence is served as a per-item failure payload on a success response rather than as the 400 error of the whole call, and the batch's other (held) key is processed rather than left untouched.
Why: a client cannot distinguish 'nothing was deleted' from 'some of the batch was deleted'. Code that drives deletions in batches and branches on the ClientError NoSuchRemediationExceptionException (to re-send the batch minus the unknown key, or to abort) never takes that branch, sees a 2xx, and treats the whole batch as done — while the held exception may already have been removed by the same call, which AWS guarantees does not happen on a refused batch. Teardown and idempotency helpers that catch NoSuchRemediationExceptionException break for the same reason.
Fix: the validation/handler of the operation in the configservice crate (src/ops/delete_remediation_exceptions.rs): every key in ResourceKeys must be resolved against the stored remediation exceptions for ConfigRuleName BEFORE any deletion; if any one key holds no exception, refuse the entire request with NoSuchRemediationExceptionException / 'Specified RemediationException could not be found.' (HTTP 400) and mutate no state; only when every key resolves may the deletions be applied and FailedBatches returned empty.
Traces: config.delete-remediation-exceptions-batch-with-a-missing-key-rejected-whole.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this branch (emulator serving, bootstrap_signal false; 217/249 checks passed, 28 mismatched, 4 errored). The check below is in the failing list and is marked neither 'ALREADY FILED' nor 'OWNED by'.

[mismatch] config.delete-remediation-exceptions-batch-with-a-missing-key-rejected-whole:
  File "check_config_delete_remediation_exceptions_batch_with_a_missing_key_rejected_whole.py", line 288, in run
    mixed = _refused(lambda: cfg.delete_remediation_exceptions(
  File "...", line 96, in _refused
    raise AssertionError(f"expected a refusal, the call answered {answer!r}")
  AssertionError: expected a refusal, the call answered {'FailedBatches': [{'FailureMessage': 'Specified RemediationException could not be found.', 'FailedItems': [{'ResourceType': 'AWS::SSM::Parameter', 'ResourceId': 'sim2real-remexc-bare-b5eebdad09d5'}]}]}

Expected (check source, lines 4647-4658 of the replay report):
  mixed = _refused(cfg.delete_remediation_exceptions(ConfigRuleName=rule, ResourceKeys=[held, bare]))
  assert mixed == ("NoSuchRemediationExceptionException", "Specified RemediationException could not be found.")
  reads = [_held(cfg, rule) for _ in range(3)]
  assert reads == [[held["ResourceId"]]] * 3   # the refusal removes nothing
  alone = cfg.delete_remediation_exceptions(ConfigRuleName=rule, ResourceKeys=[held])
  assert alone["FailedBatches"] == []

Setup that got there (all accepted by the emulator): a Config recorder owned for the run; a CUSTOM_LAMBDA rule whose function rates two AWS::SSM::Parameter ids NON_COMPLIANT; an SSM Automation runbook plus PutRemediationConfigurations (FailedBatches == []); PutRemediationExceptions for the 'held' key only (FailedBatches == []), confirmed by DescribeRemediationExceptions listing that key alone. The divergence is on the next call. The resource ids ('sim2real-remexc-held-…', 'sim2real-remexc-bare-…') are per-run names and are not part of the requirement; the requirement is the 400/NoSuchRemediationExceptionException refusal, its fixed message text, and that no exception is removed.

Related open issue, named for overlap but NOT relied on as cover (it does not carry this check id): 20261025T133755Z-config-aggregate-compliance-summary-still-never-converges-deleteevaluationresults.md (remediation EXECUTION state, a different surface).

## Steps to Reproduce
1. git clone the repo, build and boot the emulator, replay simparity-behavioral-aws-v1 and re-replay the check id in trace_ids.
2. Stand up a Config recorder, then `config put-config-rule` for any rule, and `config put-remediation-configurations` for it (TargetType=SSM_DOCUMENT).
3. `config put-remediation-exceptions --config-rule-name <rule> --resource-keys ResourceType=AWS::SSM::Parameter,ResourceId=<held> --message 'exempt while under review'` and confirm with `config describe-remediation-exceptions --config-rule-name <rule>` that only <held> is listed.
4. `config delete-remediation-exceptions --config-rule-name <rule> --resource-keys ResourceType=AWS::SSM::Parameter,ResourceId=<held> ResourceType=AWS::SSM::Parameter,ResourceId=<bare>` where <bare> holds no exception.
   Observed: HTTP 200 with FailedBatches naming <bare> ('Specified RemediationException could not be found.').
   Expected: HTTP 400 ClientError NoSuchRemediationExceptionException, message 'Specified RemediationException could not be found.'.
5. Re-read `config describe-remediation-exceptions --config-rule-name <rule>` three times: AWS still lists <held>'s exception on every read (nothing was removed). Then delete <held> alone — that call must succeed with FailedBatches == [] and the exception must be gone.
