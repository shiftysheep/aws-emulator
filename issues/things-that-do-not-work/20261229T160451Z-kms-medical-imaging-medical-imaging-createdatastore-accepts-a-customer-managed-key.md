Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__medical-imaging.create-datastore-on-disabled-key-rejected kms__medical-imaging.create-datastore-on-key-pending-deletion-rejected
Issue-Key: kms__medical-imaging.create-datastore-on-disabled-key-rejected|run#19|AssertionError|raise AssertionError(f"CreateDatastore accepted a disabled key: {accepted!r}")
Issue-Key: kms__medical-imaging.create-datastore-on-key-pending-deletion-rejected|run#19|AssertionError|raise AssertionError(f"CreateDatastore accepted a key pending deletion: {accepted!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.medicalimaging#AHIGatewayService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# medical-imaging: CreateDatastore accepts a customer managed key that is disabled or pending deletion

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatastore

## Description
Cause 1 of 1: CreateDatastore never checks the state of the kmsKeyArn it is given.
AWS: recorded behavior only — CreateDatastore exercises the named key before creating anything: a key whose state is Disabled, and a key whose state is PendingDeletion, are both refused with HTTP 400, Error.Code "ValidationException" and the fixed message "The provided KMS key for datastore is disabled or in an invalid state." (no variable part), no data store is listed under the requested name, the key's state is unchanged and no grant is left on it. The twin case in the same check shows a well-formed key ARN naming no key draws the distinct refusal "The provided KMS key for datastore cannot be located.", so the answer depends on the key's state rather than on any key.
Emulator: HTTP 200 with {'datastoreId': ..., 'datastoreStatus': 'CREATING'} for both the disabled key and the key pending deletion.
Why: a client gets a data store whose key cannot wrap its images; the state-versus-existence distinction AWS draws in these two messages is lost, so error handling that branches on them never fires.
Fix: the CreateDatastore handler's kmsKeyArn validation (resolve the key and check its KeyState before any data-store state is written).
Traces: kms__medical-imaging.create-datastore-on-disabled-key-rejected, kms__medical-imaging.create-datastore-on-key-pending-deletion-rejected

## Evidence
Expected: ('ValidationException', 'The provided KMS key for datastore is disabled or in an invalid state.') with no data store created.
Actual (both checks): 200 {'datastoreId': '975835de1c9756cebdf14e3acdd9906f', 'datastoreStatus': 'CREATING'} — harness: "CreateDatastore accepted a disabled key" / "CreateDatastore accepted a key pending deletion".

## Steps to Reproduce
1. kms:CreateKey, then kms:DisableKey (or kms:ScheduleKeyDeletion) and confirm the state via DescribeKey.
2. medical-imaging:CreateDatastore with kmsKeyArn = that key — observe 200 CREATING instead of 400 ValidationException 'The provided KMS key for datastore is disabled or in an invalid state.'
3. ListDatastores shows the data store AWS would not have created; ListGrants on the key shows whatever the emulator left.
