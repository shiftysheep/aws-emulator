Issue-Source: trace-sweep-divergence
Issue-Trace: omics-get-s3-access-policy-own-store-vs-foreign-arn
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-get-s3-access-policy-own-store-vs-foreign-arn omics-s3-access-policy-put-read-and-delete
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetS3AccessPolicy|2xx->2xx|$.s3AccessPolicy
Issue-Key: omics|GetS3AccessPolicy|2xx->2xx|$.updateTime
Issue-Key: omics|GetS3AccessPolicy|4xx->4xx|$.message
Issue-Key: omics|GetS3AccessPolicy|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: omics|GetS3AccessPolicy|4xx->4xx|status
Issue-Key: omics|PutS3AccessPolicy|4xx->2xx|$.message
Issue-Key: omics|PutS3AccessPolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|PutS3AccessPolicy|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: c4b673903c4248d5fcd0e83e34a668549761db22

# omics S3 access-policy plane diverges: default document, authorization, round-trip and refusals

> _Note: this issue was identified against the code base at commit `c4b673903c4248d5fcd0e83e34a668549761db22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetS3AccessPolicy

## Description
The emulator's Amazon Omics S3 access-policy plane (GetS3AccessPolicy / PutS3AccessPolicy / DeleteS3AccessPolicy, all three bound to /s3accesspolicy/{s3AccessPointArn}) diverges from AWS in five independent ways: the document a new sequence store's access point is created with, the reported updateTime, the authorization verdict for an access point ARN this account's stores do not announce, the byte-for-byte round trip of a put document, the refusal of a restricted policy element, and the wording of the policy-not-found sentence. FIVE causes, each of which must be closed:

Cause 1 of 5: GetS3AccessPolicy reports the wrong created-with policy document and omits updateTime.
AWS: recorded behavior only — Smithy models GetS3AccessPolicyResponse.s3AccessPolicy as a required @mediaType("application/json") string (len 1..100000) and updateTime as a Timestamp, but says nothing about the document's content. The recording shows that the policy a sequence store's access point carries from creation has TWO statements, both naming the owning account's root principal (arn:aws:iam::<account>:root): (a) Effect Allow, Action ["s3:GetObject","s3:GetObjectTagging"], Resource "<accessPointArn>/object/<account>/sequenceStore/<storeId>/*", Condition StringEquals on "s3:ExistingObjectTag/omics:readSetStatus" = "ACTIVE"; and (b) Effect Allow, Action "s3:ListBucket", Resource "<accessPointArn>", Condition StringLike on "s3:prefix" = "<account>/sequenceStore/<storeId>/*". Fixed parts: the Version "2012-10-17", the action names, the condition keys and the ACTIVE tag value; variable parts taken from state: the account id, the region, the store id and the access point ARN built from them. The response also carries updateTime for that created-with document.
Emulator: returns a single-statement document — Action ["s3:ListBucket","s3:GetObject"] over Resource ["<accessPointArn>","<accessPointArn>/object/*"] with NO Condition, no read-set-status tag gate and no per-store object prefix — and omits updateTime entirely (reported as missing by the replay).
Why: a client that reads the access point policy to learn how store objects are reachable (which prefix, which tag state gates a read, whether listing is prefix-scoped) is told a different, broader policy than AWS grants, and a client that renders or diffs the policy's updateTime finds the field absent where AWS always supplies it.
Fix: the sequence store's created-with policy composer and the GetS3AccessPolicy handler's updateTime projection in this service's state (the default-policy builder and the stored policy's update-time field).
Traces: omics-get-s3-access-policy-own-store-vs-foreign-arn#task#2.

Cause 2 of 5: GetS3AccessPolicy on an access point ARN no store of this account announces answers 404 ResourceNotFoundException instead of 403.
AWS: Smithy models AccessDeniedException as the operation's only 403 error ("You do not have sufficient access to perform this action"). The recording shows that a well-formed, foreign S3 access point ARN is refused at authorization, BEFORE resolution: HTTP 403 with message "Unauthorized" — entirely fixed text, with no value from the request or state interpolated into it.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "The specified resource does not exist.", because the handler resolves the ARN against this emulator's stores first and reports the miss as a not-found.
Why: a client distinguishing "not my access point" (403, retry with other credentials / another account) from "deleted resource" (404, stop) gets the wrong class, and SDK retry/error-mapping keyed on AccessDeniedException never fires.
Fix: GetS3AccessPolicy's handler — refuse an access point ARN that is not one of this account's stores with the modeled 403 before the store lookup produces a not-found.
Traces: omics-get-s3-access-policy-own-store-vs-foreign-arn#task#3.

Cause 3 of 5: a put policy document does not round-trip; GetS3AccessPolicy re-serializes it.
AWS: recorded behavior only — s3AccessPolicy is a @mediaType("application/json") string, i.e. an opaque document, and the recording shows GetS3AccessPolicy returning the document a put supplied unchanged: a single "Statement" OBJECT stays an object and a scalar "Action" string stays a string.
Emulator: returns a structurally rewritten document — the Statement object is wrapped in a one-element array and the scalar Action is wrapped in a one-element array — so the value read back is not the value written.
Why: a client that stores, diffs or re-puts the document it read back (policy drift detection, infrastructure-as-code reconciliation, a checksum over the policy) sees a spurious change on every round trip, and an exact string comparison against the document it put never matches.
Fix: PutS3AccessPolicy's state write and GetS3AccessPolicy's serializer must carry the @mediaType string through verbatim rather than parsing and re-emitting it.
Traces: omics-s3-access-policy-put-read-and-delete#task#4 (and #task#6 in the same cluster).

Cause 4 of 5: PutS3AccessPolicy accepts a policy containing an invalid or restricted policy element.
AWS: Smithy models ValidationException (HTTP 400) on PutS3AccessPolicy. The recording shows a put whose document contains a policy element Omics does not permit on a store access point refused with HTTP 400 and the message "The specified S3 access policy contains invalid or restricted policy element." — fixed text with no request value interpolated.
Emulator: accepts the put and answers HTTP 200, storing the restricted document (no message, no x-amzn-errortype); its only put-time check is that the document parses as a JSON object.
Why: a client relying on the service to reject a policy it cannot honor believes a denied/over-broad or otherwise restricted element took effect, and the emulator then serves that document back as the store's access policy — the opposite of AWS's behavior, where the store keeps its previous policy.
Fix: PutS3AccessPolicy's validation — extend the document check beyond "is a JSON object" to the invalid/restricted policy elements Omics refuses, raising the modeled ValidationException.
Traces: omics-s3-access-policy-put-read-and-delete#task#5.

Cause 5 of 5: the policy-not-found message after a delete is worded wrongly.
AWS: Smithy models ResourceNotFoundException (HTTP 404) on GetS3AccessPolicy. The recording shows that a read of a store whose access policy was deleted answers 404 with the message "The specified s3 access policy does not exist." — entirely fixed text (note the lowercase "s3 access policy"), naming the policy, with nothing taken from the request.
Emulator: answers the right status and error type but the message "The specified access policy does not exist.", dropping the "s3" that identifies which policy class is missing.
Why: a client or test matching the service's documented error sentence (log scraping, error-message assertions, user-facing surfacing of the message) does not match, and the message does not identify the resource class AWS names.
Fix: the S3 access-policy not-found message constant this service's state holds (services/service-com-amazonaws-omics-omics/src/state/s3_access_policies.rs).
Traces: omics-s3-access-policy-put-read-and-delete#task#8.

None of these is covered by the open omics issues: 20261213T143000Z (the access point's addressability at the emulator endpoint) and 20261224T132214Z (workflow statusMessage) concern other surfaces.

## Evidence
Replay of trace set simparity-wire-aws-v1 (43 fixtures, 517 steps, score 95.7%):

Cause 1 — omics-get-s3-access-policy-own-store-vs-foreign-arn#task#2, GetS3AccessPolicy, 200 vs 200:
  $.s3AccessPolicy expected {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":["s3:GetObject","s3:GetObjectTagging"],"Resource":"<accessPointArn>/object/<account>/sequenceStore/<storeId>/*","Condition":{"StringEquals":{"s3:ExistingObjectTag/omics:readSetStatus":"ACTIVE"}}},{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"s3:ListBucket","Resource":"<accessPointArn>","Condition":{"StringLike":{"s3:prefix":"<account>/sequenceStore/<storeId>/*"}}}]}
  got {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":["s3:ListBucket","s3:GetObject"],"Resource":["<accessPointArn>","<accessPointArn>/object/*"]}]}
  $.updateTime: missing (expected a shaped timestamp, got none)

Cause 2 — omics-get-s3-access-policy-own-store-vs-foreign-arn#task#3, GetS3AccessPolicy:
  status: expected 403, got 404
  $.message: expected 'Unauthorized', got 'The specified resource does not exist.'
  $headers.x-amzn-errortype: got 'ResourceNotFoundException' where a 403 error type is expected (AccessDeniedException is the operation's only modeled 403)

Cause 3 — omics-s3-access-policy-put-read-and-delete#task#4 (cluster also covers #task#6), GetS3AccessPolicy, 200 vs 200:
  $.s3AccessPolicy expected {"Version":"2012-10-17","Statement":{"Sid":"OwnerReads","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"s3:GetObject","Resource":"<accessPointArn>/object/<account>/sequenceStore/<storeId>/*"}}
  got {"Version":"2012-10-17","Statement":[{"Sid":"OwnerReads",...,"Action":["s3:GetObject"],...}]}  (Statement object -> array, Action string -> array)

Cause 4 — omics-s3-access-policy-put-read-and-delete#task#5, PutS3AccessPolicy:
  status: expected 400, got 200
  $.message: expected 'The specified S3 access policy contains invalid or restricted policy element.', got none
  $headers.x-amzn-errortype: expected an error type, got none

Cause 5 — omics-s3-access-policy-put-read-and-delete#task#8, GetS3AccessPolicy, 404 vs 404:
  $.message: expected 'The specified s3 access policy does not exist.', got 'The specified access policy does not exist.'

Model consulted: services/service-com-amazonaws-omics-omics/smithy-model/com-amazonaws-omics-omics.json — GetS3AccessPolicy (GET /s3accesspolicy/{s3AccessPointArn}; output s3AccessPolicy required @mediaType application/json len 1..100000, updateTime Timestamp; errors AccessDeniedException 403, ResourceNotFoundException 404, ValidationException 400), PutS3AccessPolicy (PUT, same path; errors ValidationException 400, ResourceNotFoundException 404, AccessDeniedException 403).
Emulator source read: src/ops/get_s3_access_policy.rs (lines 183-224: store lookup -> ResourceNotFoundException, update_time projected only when a put set it), src/ops/put_s3_access_policy.rs (lines 176-216: only s3_access_policy_rejection, then verbatim store), src/state/s3_access_policies.rs (line 45 S3_ACCESS_POLICY_NOT_FOUND_MESSAGE, lines 67-99 default policy builder and JSON-object-only rejection).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay trace set simparity-wire-aws-v1.
2. Cause 1: create a sequence store, then GET /s3accesspolicy/{its announced access point ARN} (omics-get-s3-access-policy-own-store-vs-foreign-arn, task#2). Compare the returned s3AccessPolicy statements/conditions and the presence of updateTime against the recording.
3. Cause 2: GET /s3accesspolicy/{an access point ARN no store of this account announces} (same fixture, task#3). Observe 404 ResourceNotFoundException instead of 403 'Unauthorized'.
4. Cause 3: PUT /s3accesspolicy/{arn} with a document whose "Statement" is a single OBJECT and whose "Action" is a scalar string, then GET the same path (omics-s3-access-policy-put-read-and-delete, task#3 then task#4/#6). Observe both wrapped in arrays on read-back.
5. Cause 4: PUT /s3accesspolicy/{arn} with a document containing an invalid/restricted policy element (same fixture, task#5). Observe 200 instead of 400 'The specified S3 access policy contains invalid or restricted policy element.'
6. Cause 5: DELETE /s3accesspolicy/{arn}, then GET the same path (same fixture, task#7 then task#8). Observe the 404 message 'The specified access policy does not exist.' instead of 'The specified s3 access policy does not exist.'
