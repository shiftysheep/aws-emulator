Issue-Source: trace-sweep-divergence
Issue-Trace: s3outposts-create-endpoint-access-type-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3outposts-create-endpoint-access-type-enum s3outposts-list-endpoints-next-token-length-bound s3outposts-list-outposts-with-s3-next-token-charset
Issue-Shape-Id: com.amazonaws.s3outposts#S3Outposts
Issue-Key: s3-outposts|CreateEndpoint|4xx->4xx|$.message
Issue-Key: s3-outposts|ListEndpoints|4xx->4xx|$.message
Issue-Key: s3-outposts|ListEndpoints|4xx->4xx|$.Message
Issue-Key: s3-outposts|ListOutpostsWithS3|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.s3outposts#S3Outposts
Issue-Trace-Services: com.amazonaws.s3outposts#S3Outposts
Issue-Commit: 5bef733fa97b4c3df2e691d54985df890dc9e565

# s3-outposts refusal messages diverge from AWS wording in four validation paths

> _Note: this issue was identified against the code base at commit `5bef733fa97b4c3df2e691d54985df890dc9e565`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
The s3-outposts emulator refuses four distinct invalid inputs with the right HTTP status (400) and the right error class (ValidationException), but the message text it serves is not the text AWS serves. Clients and SDK integration tests that assert on refusal wording therefore see emulator-authored sentences. This issue bundles 4 causes, ALL of which must be fixed and re-replayed before closing.

Cause 1 of 4 — CreateEndpoint AccessType enum-constraint message omits the 'Substrate' member from the enum value set. Fixture s3outposts-create-endpoint-access-type-enum, step task#1 (cluster also covers task#2).
  AWS: recorded behavior only. Smithy: CreateEndpoint.AccessType targets enum EndpointAccessType, whose MODELLED values are only [Private, CustomerOwnedIp]; the recorded 400 ValidationException message, however, enumerates three accepted members. AWS answers HTTP 400, ValidationException, with the standard framework constraint sentence: "1 validation error detected: Value '<value>' at 'accessType' failed to satisfy constraint: Member must satisfy enum value set: [Substrate, Private, CustomerOwnedIp]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [Substrate, Private, CustomerOwnedIp]". Variable parts: the rejected value (from the request) and the member path 'accessType'. The bracketed set is FIXED text for this member — it is the live service's accepted set, which is wider than the published model (Hypothesis: 'Substrate' is an internal access type the service accepts but does not publish in the model).
  Emulator: same status and class, but renders the set from the Smithy enum: "... Member must satisfy enum value set: [Private, CustomerOwnedIp]".
  Why: a client probing which access types the service supports, or a test asserting the documented refusal text, reads a narrower accepted set than AWS reports and cannot distinguish 'Substrate rejected' from 'Substrate unknown'.
  Fix: CreateEndpoint's input validation / enum-constraint message rendering for AccessType — the value set printed for this member must be the service's set, not the model's enum values.

Cause 2 of 4 — ListEndpoints nextToken length refusal abbreviates the rejected value instead of reproducing it. Fixture s3outposts-list-endpoints-next-token-length-bound, step task#1.
  AWS: Smithy: ListEndpoints.NextToken @length min 1 max 1024 (httpQuery nextToken). AWS answers HTTP 400, ValidationException, with "1 validation error detected: Value '<the entire rejected value>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024". Fixed text: the "1 validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must have length less than or equal to 1024" frame and the bound 1024 (from the model). Variable parts: the rejected token value, quoted IN FULL however long it is, and the member path 'nextToken'.
  Emulator: truncates the quoted value and appends a byte-count marker, e.g. "Value 'AAAA...AAAA... [1025 bytes]' at 'nextToken' failed to satisfy constraint: ...". The elision marker and the "[N bytes]" suffix are emulator-authored and appear nowhere in AWS's message.
  Why: a client that echoes or parses the offending value out of the message gets a mutilated value, and any assertion on the refusal text fails against a real service response.
  Fix: the shared ValidationException message formatter / constraint-message serializer — it must not abbreviate the offending value for length violations.

Cause 3 of 4 — ListEndpoints refuses an unrecognised (well-formed) nextToken with emulator-authored wording. Fixture s3outposts-list-endpoints-next-token-length-bound, step task#2.
  AWS: recorded behavior only (the model constrains NextToken's length and charset but says nothing about unissued tokens). The recording shows HTTP 400 with a ValidationException whose Message is the FIXED sentence, with no variable part at all: "Invalid NextToken. Please make sure that the token is correct." The rejected token is NOT echoed.
  Emulator: HTTP 400 with 'NextToken "<token>" is not a token returned by ListEndpoints' — a different sentence that additionally echoes the rejected token and names the operation.
  Why: a paginating client that keys its retry/restart logic on AWS's fixed sentence never matches, and the echoed token leaks the caller's input back into the message where AWS emits none.
  Fix: ListEndpoints' pagination-token validation in the operation handler — refuse an unissued token with the service's fixed sentence and no interpolated value.

Cause 4 of 4 — ListOutpostsWithS3 refuses an off-charset nextToken with the same emulator-authored wording. Fixture s3outposts-list-outposts-with-s3-next-token-charset, step task#2.
  AWS: Smithy: ListOutpostsWithS3.NextToken @length 1-1024, @pattern ^[A-Za-z0-9\+\:\/\=\?\#-_]+$. For a token the service did not issue, the recording shows HTTP 400 ValidationException with the same fixed, value-free sentence: "Invalid NextToken. Please make sure that the token is correct."
  Emulator: HTTP 400 with 'NextToken "<token>" is not a token returned by ListOutpostsWithS3'.
  Why: same as cause 3 — the wording a client matches on is wrong and the rejected value is echoed.
  Fix: ListOutpostsWithS3' pagination-token validation; the fixed sentence should come from one shared helper so both list operations agree.

No open issue covers these: the only other s3-outposts issues on file (20261022T204421Z-s3-outposts-seeds-phantom-outposts-reported-by-listoutpostswiths3, 20261022T204421Z-s3-outposts-unknown-op-outpost-masked-as-access-denied-in) are both already resolved and concern phantom seeded Outposts and an AccessDenied/ResourceNotFound mix-up, not refusal wording.

## Evidence
Replay of trace set simparity-wire-aws-v1 (14 fixtures, 30 steps, 25 passed, 5 mismatched, score 83.3%). All four clusters: expected_status 400, actual_status 400 — status and error class agree, only the message body diverges.

Cause 1 — s3outposts-create-endpoint-access-type-enum#task#1 (affects task#1, task#2), CreateEndpoint, $.message value_mismatch:
  expected: "1 validation error detected: Value 'Public' at 'accessType' failed to satisfy constraint: Member must satisfy enum value set: [Substrate, Private, CustomerOwnedIp]"
  actual:   "1 validation error detected: Value 'Public' at 'accessType' failed to satisfy constraint: Member must satisfy enum value set: [Private, CustomerOwnedIp]"
  ('Public' is the request's value; the divergence is the missing 'Substrate' member of the fixed value set.)

Cause 2 — s3outposts-list-endpoints-next-token-length-bound#task#1, ListEndpoints, $.message value_mismatch:
  expected: "1 validation error detected: Value '<1025 'A' characters, quoted in full>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024"
  actual:   "1 validation error detected: Value '<value truncated>... [1025 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024"
  (The 1025-character token is this fixture's filler value; the requirement is that the value is reproduced in full, not the specific characters.)

Cause 3 — s3outposts-list-endpoints-next-token-length-bound#task#2, ListEndpoints, $.Message value_mismatch:
  expected: 'Invalid NextToken. Please make sure that the token is correct.'
  actual:   'NextToken "<the submitted token>" is not a token returned by ListEndpoints'

Cause 4 — s3outposts-list-outposts-with-s3-next-token-charset#task#2, ListOutpostsWithS3, $.Message value_mismatch:
  expected: 'Invalid NextToken. Please make sure that the token is correct.'
  actual:   'NextToken "Qm9ndXM@" is not a token returned by ListOutpostsWithS3' ('Qm9ndXM@' is this fixture's token value, not part of the requirement).

Model references used: smithy_query operation=CreateEndpoint,ListEndpoints,ListOutpostsWithS3 and shape=EndpointAccessType,ValidationException on services/service-com-amazonaws-s3outposts-s3outposts/smithy-model/com-amazonaws-s3outposts-s3outposts.json — EndpointAccessType values [Private, CustomerOwnedIp]; NextToken @length 1-1024 and @pattern ^[A-Za-z0-9\+\:\/\=\?\#-_]+$ on both list operations; ValidationException httpError 400 with a single Message member.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. replay_wire_corpus() and observe the four s3-outposts mismatch clusters below (score 83.3%).
3. Cause 1: POST /S3Outposts/CreateEndpoint with a valid OutpostId/SubnetId/SecurityGroupId and AccessType set to a value outside the accepted set (e.g. 'Public'). Expect 400 ValidationException whose message prints the enum value set as [Substrate, Private, CustomerOwnedIp]; the emulator prints [Private, CustomerOwnedIp]. Replay fixture s3outposts-create-endpoint-access-type-enum, step task#1.
4. Cause 2: GET /S3Outposts/ListEndpoints?nextToken=<1025-character token>. Expect 400 ValidationException quoting the whole rejected value; the emulator truncates it and appends '... [1025 bytes]'. Replay s3outposts-list-endpoints-next-token-length-bound, step task#1.
5. Cause 3: GET /S3Outposts/ListEndpoints?nextToken=<well-formed token the service never issued>. Expect 400 ValidationException with Message exactly 'Invalid NextToken. Please make sure that the token is correct.'; the emulator answers 'NextToken "..." is not a token returned by ListEndpoints'. Replay s3outposts-list-endpoints-next-token-length-bound, step task#2.
6. Cause 4: GET /S3Outposts/ListOutpostsWithS3?nextToken=<token the service never issued, e.g. containing an off-pattern character>. Expect the same fixed sentence; the emulator answers 'NextToken "..." is not a token returned by ListOutpostsWithS3'. Replay s3outposts-list-outposts-with-s3-next-token-charset, step task#2.
7. Re-replay all four fixture#step bindings after the fix; all 30 steps should pass.
