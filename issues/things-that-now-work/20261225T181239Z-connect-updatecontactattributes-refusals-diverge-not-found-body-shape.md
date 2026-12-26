Issue-Source: trace-sweep-divergence
Issue-Trace: contact-attributes-unknown-contact-and-body-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: contact-attributes-unknown-contact-and-body-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|UpdateContactAttributes|4xx->4xx|$
Issue-Key: connect|UpdateContactAttributes|4xx->4xx|$.Message
Issue-Key: connect|UpdateContactAttributes|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|UpdateContactAttributes|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: f8ab0f3544187340c4c274cbc64a19c34c8ba42f

# connect UpdateContactAttributes refusals diverge: not-found body shape and missing-parameter validation order

> _Note: this issue was identified against the code base at commit `f8ab0f3544187340c4c274cbc64a19c34c8ba42f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContactAttributes

## Description
Both refusal paths of connect UpdateContactAttributes (POST /contact/attributes) diverge from AWS. The emulator reaches its contact lookup before it has validated the request body, and the body it serves for the not-found refusal is not the one AWS serves. 2 causes.

Cause 1 of 2 — the not-found refusal carries an error body AWS does not send (fixture contact-attributes-unknown-contact-and-body-refusals, step task#2).
AWS: recorded behavior only. Smithy (services/service-com-amazonaws-connect-amazonconnectservice) models UpdateContactAttributes with ResourceNotFoundException (client, httpError 404) whose only member is Message, but the recording for an UpdateContactAttributes naming a contact that does not exist in the instance shows HTTP 404 with an EMPTY JSON object as the whole response body — no `__type` discriminator and no `Message` member. The requirement here is the status (404) and the body shape (an empty JSON object); the error class is conveyed to the client out of band rather than in the payload.
Emulator: answers 404 but with the body {"__type": "ResourceNotFoundException", "Message": "Resource not found"} — it synthesizes both the discriminator and a message string of its own ("Resource not found" is emulator-authored prose, not an AWS sentence; it has no variable part and names neither the contact nor the instance).
Why: a client that deserializes the refusal body gets a populated error payload where AWS gives it none, so any assertion over the body members of this refusal (presence of `__type`, the text of `Message`) is satisfied against the emulator and fails against AWS; the inverse is true for clients that treat a non-empty error body as authoritative over the header.
Fix: the UpdateContactAttributes handler's not-found path and its error serializer — the 404 for an unresolvable InitialContactId must serialize an empty JSON body instead of a ResourceNotFoundException payload.
Traces: contact-attributes-unknown-contact-and-body-refusals#task#2.

Cause 2 of 2 — a request missing the mandatory attributes map is refused 404 not-found instead of 400 missing-parameter (fixture contact-attributes-unknown-contact-and-body-refusals, step task#3).
AWS: Smithy: UpdateContactAttributesRequest.Attributes is @required (as are InitialContactId @length 1..256 and InstanceId @length 1..100); the operation models InvalidParameterException / InvalidRequestException as client errors with httpError 400 and ResourceNotFoundException with httpError 404. The recording shows that when the required attributes map is absent from the body, AWS refuses with HTTP 400 and Message "Missing mandatory parameter ContactAttributes" (the step asserts a shaped x-amzn-errortype, i.e. one of the modeled 400 client error types). Message template: the fixed text is "Missing mandatory parameter " followed by the wire name of the absent required parameter — here "ContactAttributes", the name AWS uses for the attributes map on this operation; nothing in the sentence comes from the recorded run's ids or values. Required-member validation happens BEFORE any resource resolution, so the refusal is 400 even though the contact in the same request does not exist.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message "Resource not found" — it resolves (and fails to find) the contact first and never reports the missing required member at all, so the status, the error code and the message are all wrong.
Why: a client that omits a required member is told the contact does not exist. It retries or re-resolves the contact instead of fixing its request, and SDK/caller logic that branches on a 400 client-validation error versus a 404 resource error takes the wrong branch; the operation's required-member contract is unenforced, so a malformed request reaching an EXISTING contact would be accepted.
Fix: UpdateContactAttributes input validation — required-member checks (InitialContactId, InstanceId, Attributes) must run in the handler ahead of the contact/instance lookup and emit the 400 modeled client error with AWS's "Missing mandatory parameter <ParameterName>" sentence.
Traces: contact-attributes-unknown-contact-and-body-refusals#task#3.

Neither cause is covered by any open issue. The open connect issues that touch nearby ground — 20261222T153841Z-connect-4-net-new-causes-security-profile-reads.md (DescribeSecurityProfile / StartContactMediaProcessing) and 20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry.md (SearchQueues / DescribeQueue) — own other operations' steps and carry no replay key for either step above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200):

Cause 1 — fixture contact-attributes-unknown-contact-and-body-refusals step task#2, operation UpdateContactAttributes, verdict mismatch:
  expected status 404, actual status 404
  $: value_mismatch (expected {}, got {'__type': 'ResourceNotFoundException', 'Message': 'Resource not found'})
  Expected: 404 with an empty JSON object body.
  Actual:   404 with {"__type":"ResourceNotFoundException","Message":"Resource not found"}.

Cause 2 — fixture contact-attributes-unknown-contact-and-body-refusals step task#3, operation UpdateContactAttributes, verdict mismatch:
  status: expected 400, got 404
  $.Message: value_mismatch (expected 'Missing mandatory parameter ContactAttributes', got 'Resource not found')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  Expected: HTTP 400, a modeled 400 client error type, Message "Missing mandatory parameter ContactAttributes".
  Actual:   HTTP 400 -> 404, x-amzn-errortype ResourceNotFoundException, Message "Resource not found".

Model evidence (services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json):
  UpdateContactAttributes http POST /contact/attributes, success code 200
  UpdateContactAttributesRequest: InitialContactId @required @length(1,256), InstanceId @required @length(1,100), Attributes @required (map)
  errors: InvalidParameterException (400), InvalidRequestException (400), InvalidActiveRegionException (400), ResourceNotFoundException (404), InternalServiceException (500)
  ResourceNotFoundException members: Message only (no __type member is modeled; __type is the restJson1 discriminator)

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() and look at the two clusters keyed
   service=connect|UpdateContactAttributes|status=404->404|keys=$ and
   service=connect|UpdateContactAttributes|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status.
3. Cause 1: replay fixture contact-attributes-unknown-contact-and-body-refusals step task#2 — POST /contact/attributes with a well-formed body (InstanceId, InitialContactId, Attributes present) whose InitialContactId names a contact that does not exist in the instance. Observe HTTP 404 with a ResourceNotFoundException payload; AWS answers 404 with an empty JSON object body.
4. Cause 2: replay the same fixture's step task#3 — POST /contact/attributes with InstanceId and InitialContactId present but the required attributes map omitted. Observe HTTP 404 / ResourceNotFoundException / "Resource not found"; AWS answers HTTP 400 with a modeled 400 client error and Message "Missing mandatory parameter ContactAttributes".
5. Both steps pass when required-member validation precedes contact resolution and the not-found refusal serializes an empty body.
