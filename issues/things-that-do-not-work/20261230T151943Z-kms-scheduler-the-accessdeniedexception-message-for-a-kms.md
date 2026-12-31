Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__scheduler.via-service-scoped-key-serves-schedule-create-and-read-while-direct-data-key-is-denied
Issue-Key: kms__scheduler.via-service-scoped-key-serves-schedule-create-and-read-while-direct-data-key-is-denied|run#26|AssertionError|assert _is_policy_denial(direct, tail), (
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService
Issue-Commit: c22fed611d30a1264d72dc17631fc20e4bb0fa8a

# kms__scheduler: the AccessDeniedException message for a kms:ViaService explicit deny does not use AWS's resource-based-policy denial wording for GenerateDataKey

> _Note: this issue was identified against the code base at commit `c22fed611d30a1264d72dc17631fc20e4bb0fa8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateDataKey

## Description
ONE net-new root cause under the suite heading `### kms__scheduler`, grounded in the single failing check there, which is neither stub-blocked nor marked OWNED in this replay.

=== Cause 1 of 1: a direct GenerateDataKey that a key policy's kms:ViaService-conditioned Deny excludes is refused with the right code (AccessDeniedException) but a message that is not AWS's explicit-deny sentence for a resource-based policy. Failing check id: kms__scheduler.via-service-scoped-key-serves-schedule-create-and-read-while-direct-data-key-is-denied ===

AWS: Smithy (services/service-com-amazonaws-kms-trentservice, com.amazonaws.kms#TrentService) models GenerateDataKey with input KeyId (required, @length 1-2048), KeySpec, EncryptionContext, NumberOfBytes (@range 1-1024) and output CiphertextBlob/Plaintext/KeyId; its modeled errors are DependencyTimeout(503), Disabled(409), DryRunOperation(412), InvalidGrantToken(400), InvalidKeyUsage(400), KeyUnavailable(500), KMSInternal(500), KMSInvalidState(409) and NotFound(404) — AccessDeniedException is an authorization-layer error the model does not enumerate, so its MESSAGE is recorded behavior only. The recording: when the key's own policy carries a Deny statement on kms:Encrypt/kms:Decrypt/kms:GenerateDataKey with Condition StringNotEquals kms:ViaService = scheduler.<region>.amazonaws.com, a GenerateDataKey the caller issues DIRECTLY (not through the Scheduler service principal) is refused HTTP 400 AccessDeniedException whose message is 'User: <caller arn> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy'. Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a resource-based policy'; variable text, taken from the request and the emulator's state: the caller's own ARN, the action name (the API being refused) and the key ARN named by KeyId. The message ENDS at '…resource-based policy' — nothing follows it in the botocore-surfaced Error.Message.

Emulator: the refusal classification is already right — the direct call is refused and the code is exactly 'AccessDeniedException' — but the message fails AWS's form: the check's predicate (message startswith 'User: ' AND endswith ' is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy') is False, i.e. the emulator's text either does not open with the caller-ARN frame or does not end with that explicit-deny clause for this action and this key ARN. Two sibling open issues record the shape of the same builder's output elsewhere and are the first places to look, but neither carries this check's replay key and so neither covers it: 20261229T125556Z-kms-sqs-kms-s-explicit-deny-accessdeniedexception-drops-the-authorization.md reports the explicit-deny message rendered with a trailing '(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: …; Proxy: null)' SDK suffix and no terminating period, and 20261229T143122Z-iam-kms-kms-accessdeniedexception-messages-omit-the-per-request-authorization.md reports the denial text stopping at the policy clause. Either deviation (an appended SDK/authorization trailer, or a different clause for the ViaService Deny) breaks the endswith contract above. Note that per-request values a message may carry (request id, authorization id) are per-run and are NOT the requirement here; the requirement is the sentence frame and its three substituted values.

Why: the explicit-deny message is the only signal distinguishing a resource-based-policy deny from a missing identity-based allow or a disabled/unavailable key. A client or runbook that keys on AWS's wording (greps for 'with an explicit deny in a resource-based policy', or parses the action and resource out of the sentence to decide whether to relax the key policy or the IAM policy) misclassifies this refusal, and tooling that trims the sentence from the end finds something other than the key ARN clause.

Fix: the KMS authorization-failure message builder, explicit-deny branch (the resource-based-policy deny path used when a key policy's Deny with a kms:ViaService condition excludes a direct caller) — emit the 'User: <caller arn> is not authorized to perform: <action> on resource: <key arn> with an explicit deny in a resource-based policy' frame with nothing appended after it, substituting the caller ARN, the refused action and the KeyId-resolved key ARN. It is NOT the key-policy evaluator: the ViaService condition is already evaluated correctly (the schedule path through the Scheduler principal is served, the direct call is denied, and the code is already AccessDeniedException).

Traces: kms__scheduler.via-service-scoped-key-serves-schedule-create-and-read-while-direct-data-key-is-denied.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 355/367 passed (96.7%), 12 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### kms__scheduler`: 2/3 passed, 1 failed; that failure is neither OWNED nor stub-blocked.

[mismatch] kms__scheduler.via-service-scoped-key-serves-schedule-create-and-read-while-direct-data-key-is-denied
  check_kms__scheduler_via_service_scoped_key_serves_schedule_create_and_read_while_direct_data_key_is_denied.py:153 in run
    assert _is_policy_denial(direct, tail), (...)
    AssertionError: a direct GenerateDataKey answered 'AccessDeniedException'; message as expected: False

The check's predicate (lines 1784-1787 of the replayed source):
    code == 'AccessDeniedException' and message.startswith('User: ') and message.endswith(tail)
with
    tail = f" is not authorized to perform: kms:GenerateDataKey on resource: {key_arn} with an explicit deny in a resource-based policy"

EXPECTED (recorded behavior only; AccessDeniedException is not a modeled error of GenerateDataKey): HTTP 400, code 'AccessDeniedException', message 'User: <caller arn> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy' — ending there.
ACTUAL (emulator): code 'AccessDeniedException' (correct), message not matching that frame.

Assertions that PASSED BEFORE the failure, so they are NOT at issue:
- CreateKey with a policy of [Allow kms:* to arn:aws:iam::<account>:root] + [Deny kms:Encrypt/kms:Decrypt/kms:GenerateDataKey to that root with Condition StringNotEquals kms:ViaService = scheduler.<region>.amazonaws.com] is accepted.
- scheduler CreateSchedule(KmsKeyArn=<key arn>, State='DISABLED', FlexibleTimeWindow={'Mode':'OFF'}, ScheduleExpression='rate(7 days)', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<payload>}) is accepted through the ViaService-scoped key.
- GetSchedule reads KmsKeyArn back as the key ARN and Target.Input back unchanged, i.e. the seal/reopen through the Scheduler principal works.
- The direct GenerateDataKey IS refused (the ViaService condition is enforced) and the code IS 'AccessDeniedException'.
The check never reached its final leg (dropping the ViaService Deny via PutKeyPolicy and expecting a 32-byte plaintext data key), so nothing is claimed about that leg here.

Related but non-covering open issues (named for the fixer, they do not carry this replay key): 20261229T125556Z-kms-sqs-kms-s-explicit-deny-accessdeniedexception-drops-the-authorization.md and 20261229T143122Z-iam-kms-kms-accessdeniedexception-messages-omit-the-per-request-authorization.md.

Model grounding — smithy_query query="operation" operation="GenerateDataKey" on services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json: input KeyId (required, @length 1-2048), KeySpec, EncryptionContext, NumberOfBytes (@range 1-1024), GrantTokens, DryRun; output CiphertextBlob/Plaintext/KeyId/KeyMaterialId; modeled errors DependencyTimeout(503), Disabled(409), DryRunOperation(412), InvalidGrantToken(400), InvalidKeyUsage(400), KeyUnavailable(500), KMSInternal(500), KMSInvalidState(409), NotFound(404) — no AccessDeniedException, hence 'recorded behavior only' for the denial message.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator, then replay simparity-behavioral-aws-v1 (or just the check id in trace_ids).
2. kms CreateKey(Description=<name>, Policy=json of {'Version':'2012-10-17','Statement':[{'Sid':'AccountAdministers','Effect':'Allow','Principal':{'AWS':'arn:aws:iam::<account>:root'},'Action':'kms:*','Resource':'*'},{'Sid':'UseOnlyThroughScheduler','Effect':'Deny','Principal':{'AWS':'arn:aws:iam::<account>:root'},'Action':['kms:Encrypt','kms:Decrypt','kms:GenerateDataKey'],'Resource':'*','Condition':{'StringNotEquals':{'kms:ViaService':'scheduler.<region>.amazonaws.com'}}}]}).
3. sqs CreateQueue and GetQueueAttributes(AttributeNames=['QueueArn']); iam CreateRole trusted by scheduler.amazonaws.com with an inline policy granting sqs:SendMessage on that queue and kms:Decrypt on the key.
4. scheduler CreateSchedule(Name=<name>, KmsKeyArn=<key arn>, State='DISABLED', FlexibleTimeWindow={'Mode':'OFF'}, ScheduleExpression='rate(7 days)', Target={'Arn':<queue arn>,'RoleArn':<role arn>,'Input':<payload>}) and GetSchedule — both already correct today (KmsKeyArn and Target.Input round-trip).
5. Call kms GenerateDataKey(KeyId=<key arn>, KeySpec='AES_256') directly with the account's own credentials and read the refusal. EXPECTED: code 'AccessDeniedException' with message exactly 'User: <caller arn> is not authorized to perform: kms:GenerateDataKey on resource: <key arn> with an explicit deny in a resource-based policy', ending there. OBSERVED: the right code with a message that does not match that frame (it does not both start with 'User: ' and end with the explicit-deny clause for this action and key ARN).
6. Then kms PutKeyPolicy dropping only the ViaService Deny and call GenerateDataKey again: it must return a 32-byte Plaintext with KeyId == the key ARN (this leg was never reached in the replay).
7. Re-replay kms__scheduler.via-service-scoped-key-serves-schedule-create-and-read-while-direct-data-key-is-denied end to end.
