Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected|run#14|AssertionError|assert refused == [("t-b", 400, _BAD_JSON), ("t-d", 400, _MISSING_KEY)], (
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: b9cb540ec21247968c886987d62f11d3c06cc30b

# customer-profiles: BatchPutProfileObject reports a generic "Object is invalid." message for an item whose Object is malformed JSON instead of AWS's parser diagnosis

> _Note: this issue was identified against the code base at commit `b9cb540ec21247968c886987d62f11d3c06cc30b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutProfileObject

## Description
ONE net-new cause on the customer-profiles ingest surface.

Cause 1 of 1: BatchPutProfileObject answers an item whose `Object` is not well-formed JSON with a generic catch-all sentence instead of AWS's parse diagnosis (failing check: customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected).

AWS: Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json): BatchPutProfileObject PUT /domains/{DomainName}/profiles/objects/batch-put-profile-object, success code 200; output members Successful:BatchPutProfileObjectResponseList and Failed:BatchPutProfileObjectErrorList. BatchPutProfileObjectErrorItem = {Id (@required, len 1..64), Code (@required, integer, range 200..599, doc "The HTTP status code for the error."), Message (len 1..1000, doc "A message describing the error.")}. The model does not fix the message text, so recorded behavior only: an item whose `Object` string is not parseable JSON is reported under its own `Id` with Code 400 and a Message that states WHERE the JSON parse failed — for a body that stops inside an object (e.g. `{"member": "m", "ticket": `) AWS reports the fixed text "Unexpected end-of-input within/between Object entries". That sentence carries no values from the request; it is the fixed diagnosis AWS emits for the class "input ended inside/between object entries" (a different malformation class yields that class's own diagnosis, which is the requirement — never this one recording's sentence reused for every malformation). The sibling refusal class in the same reply is already correct in the emulator: an otherwise well-formed object carrying no UNIQUE/PROFILE key value is reported with Code 400 and the fixed text "The UNIQUE key or PROFILE key does not exist in the profile object".

Emulator: for the malformed-JSON item the `Id` (t-b) and the Code (400) are right, but Message is "Failed to put profile object due to the Object is invalid." — a generic sentence that appears nowhere in AWS's reply and says nothing about what is wrong with the JSON or where it ended. The keyless item (t-d) in the same reply is answered correctly, so only the unparseable-JSON classification is diverging.

Why: a client cannot tell a malformed payload from any other item-level rejection, and cannot locate the malformation. Per-item batch ingest is precisely where callers parse/branch on `Failed[].Message` to decide whether to re-serialize and resend an entry versus treat it as a mapping/key problem; an operator reading the emulator's text gets no offset, no token and no diagnosis, and any log assertion or runbook that matches AWS's parser sentence never matches.

Fix: the per-item ingest refusal classification and its message rendering behind BatchPutProfileObject (and PutProfileObject, which shares it) in the customer-profiles service crate — classify an `Object` that fails JSON parsing separately from the generic "object is invalid" fallback, and render the parser's own diagnosis for the malformation class (input ending within/between object entries) as the item's Message, keeping Code 400.

Traces: failing check customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected; the refusal text is produced by the ingest path reached from `crate::state::ingest_profile_object` / `refusal.message(..)` used at services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/batch_put_profile_object.rs:233-272.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 109/123 passed; service customer-profiles 93/96 (3 failed, two of them already owned by 20261223T125041Z-customer-profiles-2-net-new-causes-batchgetintentforprofile-generates.md).

[mismatch] customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected:
  check_customer_profiles_batch_put_profile_object_mixed_refusals_answer_per_item_rejected.py line 178:
  assert refused == [("t-b", 400, _BAD_JSON), ("t-d", 400, _MISSING_KEY)]
  AssertionError: Failed should hold t-b (malformed JSON) and t-d (no UNIQUE key) with their reasons, got [('t-b', 400, 'Failed to put profile object due to the Object is invalid.'), ('t-d', 400, 'The UNIQUE key or PROFILE key does not exist in the profile object')]

  Expected Failed entries (Id, Code, Message):
    ('t-b', 400, 'Unexpected end-of-input within/between Object entries')
    ('t-d', 400, 'The UNIQUE key or PROFILE key does not exist in the profile object')
  Actual Failed entries:
    ('t-b', 400, 'Failed to put profile object due to the Object is invalid.')
    ('t-d', 400, 'The UNIQUE key or PROFILE key does not exist in the profile object')

  Fixed vs variable text: both expected sentences are entirely fixed text for their refusal class — neither interpolates the item Id, the domain, the object type or any field name. The diverging one is t-b's: AWS states the parse failure ("Unexpected end-of-input within/between Object entries"), the emulator states a generic "Failed to put profile object due to the Object is invalid.". Status (HTTP 200 on the call, item Code 400) and the per-item correlation by Id are correct, as is the accepted/refused split (Successful held t-a and t-c with distinct 43-char base64 ProfileObjectUniqueKeys).

Model evidence: BatchPutProfileObjectErrorItem.Message is a free `text` member (len 1..1000) — the wording is not modelled, so the requirement is the recorded AWS text for the malformation class.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Replay check customer-profiles.batch-put-profile-object-mixed-refusals-answer-per-item-rejected:
   a. CreateDomain(DomainName=<unique>, DefaultExpirationDays=1).
   b. PutProfileObjectType(ObjectTypeName='ServiceTicket', AllowProfileCreation=true, Fields={member->_profile.AccountNumber, ticket->_profile.Attributes.ticket, note->_profile.Attributes.note}, Keys={memberNo:[{StandardIdentifiers:[PROFILE],FieldNames:[member]}], ticketNo:[{StandardIdentifiers:[UNIQUE],FieldNames:[ticket]}]}).
   c. BatchPutProfileObject(ObjectTypeName='ServiceTicket', Items=[{Id:'t-b', Object:'{"member": "<m-b>", "ticket": '}, {Id:'t-a', Object:'{"note":"first","member":"<m-a>","ticket":"<t-a>"}'}, {Id:'t-c', Object:'{"note":"third","member":"<m-c>","ticket":"<t-c>"}'}, {Id:'t-d', Object:'{"note":"keyless","member":"<m-d>"}'}]) (retry while every item is answered 'The ObjectTypeName ServiceTicket is not found in the domain').
3. Inspect the reply's Failed list: entry t-b carries Message 'Failed to put profile object due to the Object is invalid.' instead of the JSON parse diagnosis 'Unexpected end-of-input within/between Object entries'. Entry t-d's message is already correct, and Successful correctly holds t-a and t-c.
