Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize-events.put-users-user-id-property-key-rejected
Issue-Shape-Id: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Key: personalize-events.put-users-user-id-property-key-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Trace-Services: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: ab003680fbfa6a15ecf55019bb651decdc69451d

# PutUsers accepts a user whose properties carry a reserved userId key, instead of refusing it with InvalidInputException

> _Note: this issue was identified against the code base at commit `ab003680fbfa6a15ecf55019bb651decdc69451d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutUsers

## Description
Cause 1 of 1: the reserved-property-key rule is applied to the two event streams only, so the three metadata puts (PutUsers, and by the same shared pass PutItems and PutActions) accept a `properties` map carrying a key that names a reserved field. Failing check: personalize-events.put-users-user-id-property-key-rejected.

AWS: Amazon Personalize refuses a metadata record whose `properties` map carries a key naming the field the record's own identifier member fills. Smithy: PutUsers (POST /users) models InvalidInputException (client, httpError 400) alongside ResourceInUseException (409) and ResourceNotFoundException (404); User$properties is an `application/json` string map of key-value pairs, and User$userId is the member that carries the user's id. Recorded behavior: PutUsers on an ACTIVE Users dataset with users=[{userId: <id>, properties: "{\"planTier\":\"standard\",\"userId\":\"<id>\"}"}] is refused with HTTP 400, error code `InvalidInputException` and message `userid is not allowed in properties. Please refer to documentation to include userid`. In that message the fixed text is `<keyword> is not allowed in properties. Please refer to documentation to include <keyword>`; the one variable part is the reserved keyword the submitted key named, written lower-cased (here `userid` — the request spelled it `userId`), and it carries nothing else from the request or from state (no user id, no dataset ARN). The identical request with the `userId` key removed from properties answers 200, both before and after the refusal, so the refusal is per-record validation and leaves the dataset usable.

Emulator: the same PutUsers call answers HTTP 200 with an empty body and stores the record, including the reserved key in its properties. The metadata ingestion pass invokes the shared properties parser with the reserved-key half switched OFF (`parse_properties(member, raw, false)`), so no key is screened against the reserved-keyword list for PutUsers/PutItems/PutActions; the crate states this as a deliberate restriction to the event streams, on the grounding that item/user/action metadata "document NO reserved keys". The recorded AWS behavior contradicts that grounding for the record's own identifier field at least.

Why: a client that writes a user's id into the properties map (a common mistake, and precisely what the documentation's "please refer to documentation to include userid" sentence steers callers away from) gets a 200 from the emulator and a 400 from AWS, so code that handles or surfaces InvalidInputException is never exercised, and the emulator's dataset ends up holding a user record whose properties contain a column Personalize fills from the member — data real Personalize would never have ingested. Any test asserting the refusal's code or message passes against AWS and fails against the emulator.

Fix: the metadata put's validation — the per-record properties step of the shared metadata ingestion pass in this crate's state module, where the properties parser is called with the reserved-key screening disabled — must apply the reserved-key screening (at minimum for the field the record's own identifier member names) and render the refusal through the existing reserved-key message builder as InvalidInputException/400. Note the open issue 20261227T174752Z-personalize-events-putusers-maintainability.md describes the duplication between the metadata pass and the event-stream pass and names the same flag; it is a maintainability issue and does not cover this rejection gap. The crate comment asserting that metadata records have no reserved keys must be corrected with the behavior above.

Traces: personalize-events.put-users-user-id-property-key-rejected — PutUsers with a `userId` key in User$properties answered 200 where AWS answers InvalidInputException/400.

## Evidence
Check personalize-events.put-users-user-id-property-key-rejected, assertion at line 848-852 of check_personalize_events_put_users_user_id_property_key_rejected.py:

  got = _refusal(lambda: _put(with_id))
  assert got == ("InvalidInputException", _RESERVED_MESSAGE)

with _RESERVED_MESSAGE = "userid is not allowed in properties. Please refer to documentation to include userid".

Expected: ClientError with Error.Code == "InvalidInputException" (HTTP 400) and Error.Message == "userid is not allowed in properties. Please refer to documentation to include userid".

Actual (emulator): no exception —
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}

Code grounding in the checkout (commit on the finder branch):
- services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:928-934 — the metadata per-record loop calls `parse_properties(member, raw, false)`, i.e. reserved_keys_apply = false.
- src/state.rs:237-255 — `parse_properties` only screens `reserved_property_key` when `reserved_keys_apply` is true.
- src/state.rs:120-134 — `RESERVED_PROPERTY_KEYS` includes "userId", with the comment "Item, user and action metadata (PutItems / PutUsers / PutActions) document NO reserved keys, so the rule is applied to the two event streams only."
- src/state.rs:218-224 — `reserved_property_key_message` already renders exactly the recorded sentence, lower-casing the keyword.
- Smithy (services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/smithy-model/com-amazonaws-personalizeevents-amazonpersonalizeevents.json): PutUsers errors = InvalidInputException (400), ResourceInUseException (409), ResourceNotFoundException (404).

## Steps to Reproduce
1. Create a dataset group and wait for ACTIVE; create a Users schema with fields USER_ID (string) and PLAN_TIER (categorical string); create a Users dataset in the group with that schema and wait for ACTIVE.
2. Call personalize-events PutUsers with datasetArn = the Users dataset and users = [{"userId": "subscriber-0042", "properties": "{\"planTier\": \"standard\"}"}]. Observe 200 (correct).
3. Call PutUsers again with the same user but properties = "{\"planTier\": \"standard\", \"userId\": \"subscriber-0042\"}".
   Expected: ClientError InvalidInputException, HTTP 400, message "userid is not allowed in properties. Please refer to documentation to include userid".
   Actual: HTTP 200, empty body, and the record is stored with the reserved key in its properties.
4. Repeat step 2; it answers 200 against both AWS and the emulator (the refusal must not disturb the dataset).
