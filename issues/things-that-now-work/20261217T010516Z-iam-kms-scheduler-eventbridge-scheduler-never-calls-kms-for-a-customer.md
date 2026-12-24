Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kms__scheduler.create-schedule-caller-without-kms-generate-data-key-rejected-until-granted iam__kms__scheduler.get-schedule-caller-without-kms-decrypt-rejected-until-granted
Issue-Key: iam__kms__scheduler.create-schedule-caller-without-kms-generate-data-key-rejected-until-granted|_refusal#28|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: iam__kms__scheduler.get-schedule-caller-without-kms-decrypt-rejected-until-granted|_refusal#29|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# EventBridge Scheduler never calls KMS for a customer-managed-key schedule, so callers without kms:GenerateDataKey/kms:Decrypt are served

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: Scheduler does not exercise the caller's KMS grants when a schedule is sealed with a customer managed key.
AWS: CreateSchedule with `KmsKeyArn` makes Scheduler encrypt the schedule's payload on the caller's behalf, so the caller must hold kms:GenerateDataKey* on that key; GetSchedule decrypts it, so the caller must hold kms:Decrypt. A caller whose policy (or the key's policy) withholds either grant is refused with HTTP 400 and error code `AccessDeniedException`, message of the form `User: <caller-arn> is not authorized to perform: kms:GenerateDataKey on resource: <key-arn> because no identity-based policy allows the kms:GenerateDataKey action` (and the kms:Decrypt analogue for the read) — fixed text as quoted, with the caller ARN, action and key ARN taken from the request and the referenced key. Smithy (scheduler): CreateSchedule/GetSchedule model ValidationException, ConflictException and ResourceNotFoundException; the KMS-derived denial arrives as the service-common AccessDeniedException — recorded behavior only for the wording.
Emulator: both calls are served. CreateSchedule answers HTTP 200 with a ScheduleArn and GetSchedule answers HTTP 200 with the full schedule including `KmsKeyArn` and the plaintext `Target.Input`, with no KMS call and no refusal.
Why: a client that relies on KMS key policy plus identity policy to gate who may create or read an encrypted schedule gets no gate at all — a caller with no KMS grant both seals and reads the payload.
Fix: the KMS integration of the scheduler CreateSchedule and GetSchedule handlers (they must perform GenerateDataKey/Decrypt as the caller and surface the resulting denial).
Traces: iam__kms__scheduler.create-schedule-caller-without-kms-generate-data-key-rejected-until-granted, iam__kms__scheduler.get-schedule-caller-without-kms-decrypt-rejected-until-granted.

## Evidence
Expected (AWS): HTTP 400 `AccessDeniedException` naming kms:GenerateDataKey (create) or kms:Decrypt (read) on the key ARN.
Actual (emulator): CreateSchedule -> HTTP 200 `{'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/<name>'}`; GetSchedule -> HTTP 200 with `{'KmsKeyArn': 'arn:aws:kms:us-west-2:000000000000:key/<key-id>', 'Target': {'Input': '<plaintext>', ...}, 'State': 'DISABLED', ...}`. The checks report `the call was expected to be refused but returned ...`. Names, key ids and timestamps are this run's values only.

## Steps to Reproduce
1. Create a KMS customer managed key and an SQS target plus an execution role.
2. Create a role whose policy allows scheduler:CreateSchedule/GetSchedule but NOT kms:GenerateDataKey* / kms:Decrypt on that key; assume it.
3. As that session call CreateSchedule with KmsKeyArn set, then GetSchedule on a sealed schedule.
4. Observe HTTP 200 on both instead of AccessDeniedException naming the KMS action.
