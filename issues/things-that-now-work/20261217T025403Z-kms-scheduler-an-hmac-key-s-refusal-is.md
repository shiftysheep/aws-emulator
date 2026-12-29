Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__scheduler.create-and-update-schedule-hmac-kms-key-rejected kms__scheduler.key-policy-on-schedule-arn-context-admits-named-schedule-and-other-schedule-rejected
Issue-Key: kms__scheduler.create-and-update-schedule-hmac-kms-key-rejected|run#22|AssertionError|assert on_create == expected, f"CreateSchedule with an HMAC_256 key answered {on_create!r}"
Issue-Key: kms__scheduler.key-policy-on-schedule-arn-context-admits-named-schedule-and-other-schedule-rejected|_refusal#42|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kms__scheduler: an HMAC key's refusal is worded as an access failure, and a key policy scoped to one schedule's encryption context does not stop a sibling schedule (2 causes)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Two causes in EventBridge Scheduler's handling of a customer managed key.

Cause 1 of 2: an HMAC (MAC) key is refused with the wrong message.
AWS: Smithy (scheduler): CreateSchedule and UpdateSchedule model ValidationException (client, 400). Scheduler requires a symmetric encryption key and words an HMAC key exactly as it words an asymmetric one: 400 ValidationException, message 'The KMS key <key-arn> you provided is an asymmetric key. EventBridge Scheduler requires symmetric keys to encrypt and decrypt your data at rest.' — fixed text apart from <key-arn>, copied from KmsKeyArn in the request. The refused create leaves GetSchedule answering ResourceNotFoundException 'Schedule <name> does not exist.', and the refused update leaves the schedule's KmsKeyArn and Target.Input untouched.
Emulator: returns the right code but the access-failure text instead: 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.'
Why: the two messages describe different faults — a client told its principal lacks permission will re-grant access and retry forever, when the real rule is that the key spec is unusable; message-matching clients and operators are both misled.
Fix: the CreateSchedule / UpdateSchedule key validation — classify a MAC key spec as the asymmetric/symmetric-requirement refusal and emit AWS's wording.
Traces: kms__scheduler.create-and-update-schedule-hmac-kms-key-rejected

Cause 2 of 2: the key policy's encryption-context scope is not enforced, so a sibling schedule is created on a key that excludes it.
AWS: Scheduler encrypts a schedule's payload under its key with an encryption context naming that schedule's ARN, so a key policy that allows the encryption only for one schedule ARN admits that schedule and refuses any other: the sibling CreateSchedule is refused (ValidationException) and no schedule ARN is returned.
Emulator: answers HTTP 200 with {'ScheduleArn': 'arn:aws:scheduler:<region>:<account>:schedule/<group>/<other-schedule>'} — it never calls KMS, so the context-scoped key policy has no effect.
Why: a customer that fences a key to a single schedule to isolate tenants finds the fence inert; a second schedule is created and reported as encrypted under a key whose policy forbids it.
Fix: the CreateSchedule handler — call KMS with the schedule-ARN encryption context and let the key policy's decision gate the create.
Traces: kms__scheduler.key-policy-on-schedule-arn-context-admits-named-schedule-and-other-schedule-rejected

## Evidence
Cause 1: "CreateSchedule with an HMAC_256 key answered ('ValidationException', 'Unable to access the KMS key arn:aws:kms:us-west-2:000000000000:key/abc1b2f9-...: Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.')" — expected ('ValidationException', 'The KMS key <key-arn> you provided is an asymmetric key. EventBridge Scheduler requires symmetric keys to encrypt and decrypt your data at rest.').
Cause 2: 'expected the call to be refused, but it succeeded: {... HTTPStatusCode 200 ..., \'ScheduleArn\': \'arn:aws:scheduler:us-west-2:000000000000:schedule/sim2real-xsvc-ctxg-be85ed67534c/sim2real-xsvc-ctxb-78707829eb9e\'}'.

## Steps to Reproduce
1. kms:CreateKey with KeySpec=HMAC_256, KeyUsage=GENERATE_VERIFY_MAC; scheduler:CreateSchedule(KmsKeyArn=<that key>) and UpdateSchedule on an existing schedule with the same key -> both answer ValidationException with the 'Unable to access the KMS key ...' text; AWS answers 'The KMS key <key-arn> you provided is an asymmetric key. EventBridge Scheduler requires symmetric keys to encrypt and decrypt your data at rest.'
2. kms:CreateKey (symmetric) with a key policy allowing the encryption only when kms:EncryptionContext names one schedule ARN; CreateSchedule for that schedule (accepted), then CreateSchedule for a sibling name in the same group with the same key -> the emulator returns 200 with a ScheduleArn; AWS refuses it.
