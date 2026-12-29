Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__identitystore.duplicate-group-display-name-rejected-and-event-history-records-conflict
Issue-Key: cloudtrail__identitystore|CreateGroup|ConflictException
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IdentityStore error responses carry no request id, so ResponseMetadata has no RequestId for a refused call

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Cause 1 of 1: an error response from the identitystore service omits the request-id header, so an SDK client has no RequestId for the refused call.

AWS: recorded behavior only (the Smithy model declares no member for it — it is a protocol header). Every AWS JSON 1.1 response, success or error, carries the request id in the `x-amzn-RequestId` header; botocore surfaces it as `response['ResponseMetadata']['RequestId']` on both the success dict and the `ClientError`. The second `CreateGroup` with an already-taken DisplayName is refused HTTP 409 `ConflictException` / `Duplicate GroupDisplayName`, and that refusal carries its own request id — the value is per-call and never a fixed string, but its PRESENCE is the requirement.
Emulator: the refusal's parsed response has no `RequestId` at all — `exc.response['ResponseMetadata']['RequestId']` raises `KeyError: 'RequestId'`, so the error response was serialized without the request-id header.
Why: a client cannot correlate a refused call with its audit record or quote a request id in a support case; any code that reads `ResponseMetadata['RequestId']` off a `ClientError` (a very common retry/logging idiom, and what this check does) crashes with a KeyError instead of logging the failure. The CloudTrail side of this check — that Event history records the refusal beside the accepted create — was never reached, so nothing is claimed about it here.
Fix: the identitystore crate's error serialization path (the shared response envelope that emits `x-amzn-RequestId`), which must set the header on error responses as it does on success responses.
Traces: cloudtrail__identitystore.duplicate-group-display-name-rejected-and-event-history-records-conflict.

## Evidence
Replay output for cloudtrail__identitystore.duplicate-group-display-name-rejected-and-event-history-records-conflict:
```
File "check_cloudtrail__identitystore_duplicate_group_display_name_rejected_and_event_history_records_conflict.py", line 146, in run
    refused_request = exc.response["ResponseMetadata"]["RequestId"]
KeyError: 'RequestId'
```
The check had just made the duplicate call:
```python
try:
    extra = ids.create_group(IdentityStoreId=store, DisplayName=taken)
except ClientError as exc:
    refusal = (exc.response["Error"]["Code"], exc.response["Error"].get("Message"))
    refused_request = exc.response["ResponseMetadata"]["RequestId"]   # <- KeyError here
```
so the refusal itself arrived (the ClientError was raised) but its ResponseMetadata holds no RequestId: expected a request id string on every response, actual the key is absent on the error response.

## Steps to Reproduce
1. Boot the emulator; obtain an identity store id (sso-admin CreateInstance, wait for ACTIVE, or the seeded store).
2. POST / with X-Amz-Target: AWSIdentityStore.CreateGroup, body {"IdentityStoreId":"<store>","DisplayName":"taken-name"} -> 200.
3. POST the same CreateGroup again -> 409 ConflictException / 'Duplicate GroupDisplayName'. Inspect the response HEADERS: there is no `x-amzn-RequestId` (expected: one is present, as on the 200 in step 2).
4. With botocore: `except ClientError as exc: exc.response['ResponseMetadata']['RequestId']` raises KeyError instead of returning the id.
