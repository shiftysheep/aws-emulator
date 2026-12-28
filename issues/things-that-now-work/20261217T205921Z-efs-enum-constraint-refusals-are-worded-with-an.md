Issue-Source: trace-sweep-divergence
Issue-Trace: efs-storage-transition-and-backup-status-enum-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: efs-storage-transition-and-backup-status-enum-refusals
Issue-Shape-Id: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Key: efs|PutLifecycleConfiguration|4xx->4xx|$.message
Issue-Key: efs|PutBackupPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# efs: enum-constraint refusals are worded with an emulator-authored "must satisfy enum value set" clause instead of AWS's "must be a valid enum value"

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleConfiguration

## Description
Two net-new root causes with one shared fault: when an EFS request carries a value outside a modeled enum, the emulator returns the right status and the right error class but states the constraint in its own words — it enumerates the permitted values — where AWS states only that the member must be a valid enum value. No open issue covers this (the open EFS issues cover pagination tokens, mount-target wiring and CloudFormation/backup behavior).

Cause 1 of 2: PutLifecycleConfiguration's TransitionToArchive enum refusal is re-worded.
AWS: Smithy (com.amazonaws.efs) — PutLifecycleConfiguration input LifecyclePolicies -> LifecyclePolicies (@length 0..3) of LifecyclePolicy, whose member TransitionToArchive targets the enum TransitionToArchiveRules with values [AFTER_1_DAY, AFTER_7_DAYS, AFTER_14_DAYS, AFTER_30_DAYS, AFTER_60_DAYS, AFTER_90_DAYS, AFTER_180_DAYS, AFTER_270_DAYS, AFTER_365_DAYS]; modeled error BadRequest, httpError 400. A value outside that set is refused with 400 and the message "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must be a valid enum value". Fixed text: "N validation error(s) detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must be a valid enum value"; variable parts: the rejected value and the member path, which for a list member is indexed as in the recording — lifecyclePolicies.2.member.transitionToArchive. AWS does NOT list the accepted values in this message.
Emulator: same 400 and same error class, but the clause after "failed to satisfy constraint: " is replaced with "Member must satisfy enum value set: [AFTER_1_DAY, AFTER_7_DAYS, AFTER_14_DAYS, AFTER_30_DAYS, AFTER_60_DAYS, AFTER_90_DAYS, AFTER_180_DAYS, AFTER_270_DAYS, AFTER_365_DAYS]" — an emulator-authored sentence that also leaks the whole value set.
Why: the message is part of the 400 contract. Clients, SDK integration tests and log assertions that match AWS's "Member must be a valid enum value" text do not match, and a caller reading the emulator's message learns a sentence AWS never emits.
Fix: the shared enum-constraint validator/message formatter used by the EFS restJson input validation — the enum clause must be the fixed string "Member must be a valid enum value", with only the value and the indexed member path substituted.
Traces: efs-storage-transition-and-backup-status-enum-refusals#task#3.

Cause 2 of 2: PutBackupPolicy's BackupPolicy.Status enum refusal is re-worded the same way.
AWS: Smithy — PutBackupPolicy input BackupPolicy (required) -> BackupPolicy{Status (required) -> enum Status with values [ENABLED, ENABLING, DISABLED, DISABLING]}; modeled errors BadRequest/ValidationException, httpError 400. A Status outside that set is refused with 400 and "1 validation error detected: Value '<value>' at 'backupPolicy.status' failed to satisfy constraint: Member must be a valid enum value" — same fixed text as above, with the rejected value and the member path backupPolicy.status as the variable parts.
Emulator: returns 400 with "1 validation error detected: Value 'PAUSED' at 'backupPolicy.status' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, ENABLING, DISABLED, DISABLING]".
Why: as above — a diverging error message on a refusal clients are expected to handle and assert on.
Fix: same component as cause 1 (the enum-constraint message formatter); the PutBackupPolicy validation path must route through the corrected clause for a nested structure member as well as a list member.
Traces: efs-storage-transition-and-backup-status-enum-refusals#task#9, efs-storage-transition-and-backup-status-enum-refusals#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up): 208 steps, 202 passed, 6 mismatched, score 97.1%.

Cause 1 — fixture efs-storage-transition-and-backup-status-enum-refusals, step task#3, service efs, operation PutLifecycleConfiguration, verdict mismatch, expected 400 / actual 400.
  Expected $.message: "1 validation error detected: Value 'AFTER_45_DAYS' at 'lifecyclePolicies.2.member.transitionToArchive' failed to satisfy constraint: Member must be a valid enum value"
  Actual   $.message: "1 validation error detected: Value 'AFTER_45_DAYS' at 'lifecyclePolicies.2.member.transitionToArchive' failed to satisfy constraint: Member must satisfy enum value set: [AFTER_1_DAY, AFTER_7_DAYS, AFTER_14_DAYS, AFTER_30_DAYS, AFTER_60_DAYS, AFTER_90_DAYS, AFTER_180_DAYS, AFTER_270_DAYS, AFTER_365_DAYS]"

Cause 2 — same fixture, steps task#9 and task#10, operation PutBackupPolicy, verdict mismatch, expected 400 / actual 400.
  Expected $.message: "1 validation error detected: Value 'PAUSED' at 'backupPolicy.status' failed to satisfy constraint: Member must be a valid enum value"
  Actual   $.message: "1 validation error detected: Value 'PAUSED' at 'backupPolicy.status' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, ENABLING, DISABLED, DISABLING]"

Model evidence: smithy_query on services/service-com-amazonaws-efs-magnolioapiservice-v20150201/smithy-model/com-amazonaws-efs-magnolioapiservice-v20150201.json — TransitionToArchiveRules values [AFTER_1_DAY, AFTER_7_DAYS, AFTER_14_DAYS, AFTER_30_DAYS, AFTER_60_DAYS, AFTER_90_DAYS, AFTER_180_DAYS, AFTER_270_DAYS, AFTER_365_DAYS] (AFTER_45_DAYS is not a member); Status values [ENABLED, ENABLING, DISABLED, DISABLING] (PAUSED is not a member); both operations model BadRequest httpError 400.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture efs-storage-transition-and-backup-status-enum-refusals, step task#3 — PUT /2015-02-01/file-systems/{FileSystemId}/lifecycle-configuration with a third LifecyclePolicy whose TransitionToArchive is 'AFTER_45_DAYS', and compare $.message of the 400 against "... failed to satisfy constraint: Member must be a valid enum value".
4. Cause 2: replay the same fixture, steps task#9 and task#10 — PUT /2015-02-01/file-systems/{FileSystemId}/backup-policy with BackupPolicy.Status = 'PAUSED', and compare $.message of the 400 the same way.
