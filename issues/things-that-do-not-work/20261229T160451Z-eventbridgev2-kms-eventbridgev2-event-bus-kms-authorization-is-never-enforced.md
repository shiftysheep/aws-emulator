Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eventbridgev2__kms.create-event-bus-with-key-caller-cannot-decrypt-rejected eventbridgev2__kms.put-events-producer-without-key-access-rejected-and-never-delivered eventbridgev2__kms.put-raw-events-producer-without-key-decrypt-rejected-and-never-delivered eventbridgev2__kms.update-event-bus-key-change-without-decrypt-on-current-key-rejected eventbridgev2__kms.update-event-bus-key-change-without-encrypt-on-new-key-rejected eventbridgev2__kms.update-event-bus-key-change-rewraps-under-new-key-as-service-principal eventbridgev2__kms.update-event-bus-moves-between-owned-and-customer-keys-and-keeps-delivering
Issue-Key: eventbridgev2__kms.create-event-bus-with-key-caller-cannot-decrypt-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: eventbridgev2__kms.put-events-producer-without-key-access-rejected-and-never-delivered|_refused#36|AssertionError|raise AssertionError(f"expected PutEvents to be refused, but it answered {answer!r}")
Issue-Key: eventbridgev2__kms.put-raw-events-producer-without-key-decrypt-rejected-and-never-delivered|_refused#35|AssertionError|raise AssertionError(f"expected PutRawEvents to be refused, but it answered {answer!r}")
Issue-Key: eventbridgev2__kms.update-event-bus-key-change-without-decrypt-on-current-key-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: eventbridgev2__kms.update-event-bus-key-change-without-encrypt-on-new-key-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: eventbridgev2__kms.update-event-bus-key-change-rewraps-under-new-key-as-service-principal|run#21|AssertionError|raise AssertionError(
Issue-Key: eventbridgev2__kms.update-event-bus-moves-between-owned-and-customer-keys-and-keeps-delivering|run#22|AssertionError|assert "EncryptionConfiguration" not in bus, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2 com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# eventbridgev2: event-bus KMS authorization is never enforced — CreateEventBus/UpdateEventBus/PutEvents/PutRawEvents accept callers with no key access, no rewrap happens, and an empty EncryptionConfiguration never returns the bus to the AWS owned key (5 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
EventBridge v2 stores KmsKeyIdentifier but never exercises the key, so every KMS authorization class passes and the key-change lifecycle is not implemented.

Cause 1 of 5: CreateEventBus accepts a key the caller cannot decrypt with.
AWS: recorded behavior only — a caller whose policy omits kms:Decrypt on the named key is refused with HTTP 400, Error.Code "AccessDeniedException" and the fixed message "KMS_ACCESS_DENIED: The caller is not authorized to use the event bus's KMS key." (entirely fixed text), and the bus is not listed by ListEventBuses.
Emulator: HTTP 200 with the bus created (State CREATING) and the key echoed in EncryptionConfiguration.
Fix: the CreateEventBus handler's key authorization check.
Traces: eventbridgev2__kms.create-event-bus-with-key-caller-cannot-decrypt-rejected

Cause 2 of 5: PutEvents and PutRawEvents accept entries from a producer with no access to the bus's key.
AWS: recorded behavior only — both are refused with HTTP 400 AccessDeniedException and the same fixed message "KMS_ACCESS_DENIED: The caller is not authorized to use the event bus's KMS key.", and the event is never delivered.
Emulator: HTTP 200 with FailedEntryCount 0 and Entries [{'EventId': ..., 'SequenceNumber': '1', 'SuccessCode': 'PUBLISHED'}] — the event is accepted and published.
Why: a producer that AWS blocks writes to an encrypted bus here, so a deny in the key policy has no effect on the data plane.
Fix: key authorization in the PutEvents and PutRawEvents handlers.
Traces: eventbridgev2__kms.put-events-producer-without-key-access-rejected-and-never-delivered, eventbridgev2__kms.put-raw-events-producer-without-key-decrypt-rejected-and-never-delivered

Cause 3 of 5: UpdateEventBus accepts a key change when the caller lacks Decrypt on the current key or Encrypt on the new key.
AWS: recorded behavior only — both are refused with HTTP 400 AccessDeniedException and the same fixed message as above, and DescribeEventBus still reports the previous key.
Emulator: HTTP 200 with the bus re-pointed at the new key (State ACTIVE, LastModifiedTime advanced).
Fix: key authorization in the UpdateEventBus handler (both the outgoing and incoming key must be exercised).
Traces: eventbridgev2__kms.update-event-bus-key-change-without-decrypt-on-current-key-rejected, eventbridgev2__kms.update-event-bus-key-change-without-encrypt-on-new-key-rejected

Cause 4 of 5: an accepted key change performs no KMS call as the service principal, so nothing is rewrapped.
AWS: recorded behavior only — after UpdateEventBus moves a bus to a new key, EventBridge calls KMS Encrypt/GenerateDataKey under the new key as the regional EventBridge service principal; that call is observable on the key.
Emulator: no service-principal KMS call is seen on the new key within the window (harness: "no service-principal Encrypt on the new key after the update in 30s; service calls seen: []").
Why: stored events remain wrapped by the old key as far as any observer can tell, so revoking the old key does not behave as AWS documents.
Fix: the UpdateEventBus handler's re-encryption step.
Traces: eventbridgev2__kms.update-event-bus-key-change-rewraps-under-new-key-as-service-principal

Cause 5 of 5: an empty EncryptionConfiguration does not return the bus to the AWS owned key.
AWS: recorded behavior only — UpdateEventBus with an empty EncryptionConfiguration moves the bus back to the AWS owned key, and DescribeEventBus then reports no EncryptionConfiguration at all.
Emulator: DescribeEventBus reports EncryptionConfiguration {} — an empty member instead of its absence (harness: "after an empty EncryptionConfiguration the bus still described {}, expected none for the AWS owned key").
Why: a client cannot distinguish "AWS owned key" from "customer key withheld"; round-tripping the described configuration sends an empty structure AWS never emits.
Fix: the UpdateEventBus handler's state transition and the DescribeEventBus serializer (omit EncryptionConfiguration for the AWS owned key).
Traces: eventbridgev2__kms.update-event-bus-moves-between-owned-and-customer-keys-and-keeps-delivering

## Evidence
Causes 1-3 expected ('AccessDeniedException', "KMS_ACCESS_DENIED: The caller is not authorized to use the event bus's KMS key.").
Actual cause 1: 200 {'EventBusArn': ..., 'EncryptionConfiguration': {'KmsKeyIdentifier': '<key arn>'}, 'State': 'CREATING'}.
Actual cause 2: 200 {'FailedEntryCount': 0, 'Entries': [{'EventId': '74fdc0a2-...', 'SequenceNumber': '1', 'SuccessCode': 'PUBLISHED'}]} for PutEvents, same for PutRawEvents.
Actual cause 3: 200 with the bus's EncryptionConfiguration.KmsKeyIdentifier set to the new key and State 'ACTIVE'.
Cause 4 expected an Encrypt/GenerateDataKey call on the new key by the regional EventBridge service principal; actual: service calls seen [].
Cause 5 expected DescribeEventBus to carry no EncryptionConfiguration; actual {}.

## Steps to Reproduce
1. kms:CreateKey; create an IAM role/caller whose policy omits kms:Decrypt on it.
2. As that caller, eventbridgev2:CreateEventBus with EncryptionConfiguration.KmsKeyIdentifier = the key — 200 instead of 400 AccessDeniedException.
3. With a bus on a customer key, PutEvents and PutRawEvents as a producer without key access — entries are PUBLISHED instead of refused.
4. UpdateEventBus to a second key as a caller lacking Decrypt on the current key (and again lacking Encrypt on the new key) — both accepted.
5. After an accepted key change, inspect the new key's KMS calls — no service-principal Encrypt.
6. UpdateEventBus with EncryptionConfiguration={} and DescribeEventBus — EncryptionConfiguration is {} instead of absent.
