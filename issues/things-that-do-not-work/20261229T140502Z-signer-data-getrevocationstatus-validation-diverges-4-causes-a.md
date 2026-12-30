Issue-Source: trace-sweep-divergence
Issue-Trace: signerdata-certificate-hash-rules-and-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: signerdata-certificate-hash-rules-and-length-bounds
Issue-Shape-Id: com.amazonaws.signerdata#SignerDataPlane
Issue-Key: signer-data|GetRevocationStatus|2xx->4xx|$.revokedEntities
Issue-Key: signer-data|GetRevocationStatus|2xx->4xx|status
Issue-Key: signer-data|GetRevocationStatus|4xx->4xx|$.message
Issue-Key: signer-data|GetRevocationStatus|4xx->4xx|$.code
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Trace-Services: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# signer-data GetRevocationStatus validation diverges: 4 causes — a valid revocation query is refused, profileVersionArn is wrongly rejected, constraint refusals are mis-worded, and every ValidationException body carries a stray code member

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRevocationStatus

## Description
Four net-new causes, all on signer-data GetRevocationStatus (GET /revocations), all from fixture `signerdata-certificate-hash-rules-and-length-bounds`. They share one fault area: the order, the subject and the wire shape of this operation's input refusals. A fixer must close ALL FOUR before submitting.

Cause 1 of 4 — a well-formed revocation query is refused 400 instead of answered 200 (fixture signerdata-certificate-hash-rules-and-length-bounds, step task#1).
  AWS:      Smithy (com.amazonaws.signerdata#GetRevocationStatus) binds GET /revocations with HTTP 200 and output GetRevocationStatusResponse.revokedEntities (RevokedEntities list), documented "List of entity identifiers that have been revoked. Empty if no revocations found." Its required inputs are signatureTimestamp, platformId (@pattern ^[a-zA-Z0-9_-]+$), profileVersionArn and jobArn (Arn @length 20..2048) and certificateHashes (entries CertificateHash @length 1..2048). The model states NO hexadecimal or bit-length rule on a certificateHashes entry, so that rule is recorded behavior only: the recording shows AWS accepting a request whose certificateHashes entry is a hexadecimal certificate hash inside the admissible 128..256-bit range and answering 200 with a revokedEntities member always present (an empty list when nothing is revoked).
  Emulator: answers 400 for that same request and serves no revokedEntities at all (replay: `status: expected 200, got 400` / `$.revokedEntities: missing (expected [], got None)`), so the success path of this operation is unreachable.
  Why:      GetRevocationStatus is the only way a client learns that a signing profile, signing job or certificate behind a signature has been revoked. With a well-formed query refused, no caller can ever establish revocation state — every code-signing consumer that polls it fails closed on a request AWS answers.
  Fix:      the GetRevocationStatus handler's certificateHashes validation — the `signer_input_rules::certificate_hashes_refusal` gate the handler takes before reading any record (see Traces for the call site), whose rule lives in the Signer control plane's `state` module. A hexadecimal entry whose bit length (4 x the number of hex characters) is between 128 and 256 inclusive must pass.
  Related:  open issue `20261229T122240Z-lambda-signer-getrevocationstatus-refuses-a-valid-64-hex` reports the same refusal from the BEHAVIORAL corpus and diagnoses it as the bit-length check counting hex characters as bits. It carries no wire replay key, so it does not cover this fixture step; this cause is filed with the key so the wire fixture is re-replayed.
  Traces:   signerdata-certificate-hash-rules-and-length-bounds#task#1.

Cause 2 of 4 — a certificateHashes entry outside the modelled @length is refused with the wrong message (step task#3; same cluster also covers task#4).
  AWS:      Smithy: CertificateHashes member -> CertificateHash @length min 1 / max 2048, and ValidationException (HTTP 400). A request carrying an entry longer than the declared bound is refused 400 and AWS words it with the constraint-violation template the recording shows: fixed text `1 validation error detected: Value '` + the submitted value + `' at '<member>' failed to satisfy constraint: ...`. The variable parts are the submitted certificateHashes value and the member name; the recorded example carries the two submitted hex entries inside the `'[...]'` value.
  Emulator: answers 400 (status matches) with a message that is not that text (replay: `$.message: value_mismatch`, expected message beginning `1 validation error detected: Value '[2e2e2e...` ). The body carried no `code` member in this cluster — unlike causes 3 and 4 — so this refusal is produced by the framework's boundary constraint walk rather than by the handler's own `validation()` constructor. Hypothesis: that boundary walk renders a @length violation in its own phrasing instead of AWS's `N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: ...` template.
  Why:      the validation-framework message is a requirement of the error class, and clients, SDK tests and operators key on it to learn WHICH member and WHICH constraint a request broke. A refusal worded differently tells a caller nothing it can act on, and a request that violates a declared bound is reported as something other than a constraint violation.
  Fix:      the service's boundary constraint-violation wording (the `crate::service` boundary walk the handler's module docs name as refusing every modelled constraint before `handle` runs) — emit AWS's `N validation error(s) detected: ...` template with the member name and submitted value filled in.
  Traces:   signerdata-certificate-hash-rules-and-length-bounds#task#3, signerdata-certificate-hash-rules-and-length-bounds#task#4.

Cause 3 of 4 — a profileVersionArn AWS accepts is refused, so the certificateHashes rule is never reached (step task#5; same cluster also covers task#6 and task#7).
  AWS:      Smithy puts only `Arn @length 20..2048` on profileVersionArn; no further shape rule is modelled, so the admissible forms are recorded behavior only. The recording shows AWS accepting a signing-profile-version ARN of the form arn:aws:signer:<region>:<account-id>:/signing-profiles/<profileName>/<version> — including one whose region field is empty — and going on to judge certificateHashes: the recorded 400 is ValidationException whose body is message-only and reads `Certificate hash <value> must be hexadecimal and between 128 and 256 bits long` (fixed text `Certificate hash ` ... ` must be hexadecimal and between 128 and 256 bits long`, with <value> echoed verbatim from the offending certificateHashes entry).
  Emulator: answers 400 with `"code": "ValidationException"` and message `Invalid profileVersionArn: <the submitted ARN>` (replay: `$.code: type_mismatch (expected None, got 'ValidationException')`, `$.message: value_mismatch (expected 'Certificate hash ccc... must be hexadecimal and between 128 and 256 bits long', got 'Invalid profileVersionArn: arn:aws:signer::000000000000:/signing-profiles/limitprobe/vvvvvv')`). The recorded ARN values are the fixture's; the requirement is that an ARN of this shape is accepted and the refusal names the certificateHashes entry. Hypothesis: the emulator's ARN reader requires a non-empty region segment, which AWS does not.
  Why:      the emulator blames the wrong member and refuses a request AWS acts on. A client handed a profile-version ARN by Signer has it rejected as malformed, and because the ARN gate sits ahead of the certificateHashes gate, the genuine refusal a caller needs (which hash is unusable) is masked.
  Fix:      the GetRevocationStatus handler's profileVersionArn validation — the `signer_input_rules::profile_version_in_arn` gate (call site under Traces) must admit every ARN shape AWS admits for a signing-profile version, including an empty region field, so the certificateHashes rule produces the refusal; and the handler's `validation()` constructor must stop setting `code` (see cause 4).
  Traces:   signerdata-certificate-hash-rules-and-length-bounds#task#5, signerdata-certificate-hash-rules-and-length-bounds#task#6, signerdata-certificate-hash-rules-and-length-bounds#task#7.

Cause 4 of 4 — every handler-produced ValidationException body carries a `code` member AWS leaves absent (step task#9).
  AWS:      Smithy models com.amazonaws.signerdata#ValidationException with BOTH `message` and `code` members (HTTP 400), but the recording shows AWS populating only `message` on a GetRevocationStatus validation refusal — `code` is absent from the body (the error's type travels in the x-amzn-errortype header). Recorded behavior only for the omission; the status (400) and message text matched exactly in this step.
  Emulator: adds `"code": "ValidationException"` to the body of every refusal it builds in the handler (replay: `$.code: type_mismatch (expected None, got 'ValidationException')`, with nothing else diverging). The handler's `validation()` helper unconditionally sets `code` to the modelled shape's own name.
  Why:      a client that round-trips or compares the error body sees a member AWS never sends; strict error-shape assertions and any consumer that distinguishes "code present" from "code absent" diverge from AWS on every validation refusal this operation makes. It also travels with causes 1 and 3, so it is visible on every refusal path.
  Fix:      the operation's error construction / serialization for ValidationException — leave `code` unset on a validation refusal so the body is message-only (the same question applies to the handler's InternalServiceErrorException constructor, which sets `code` the same way).
  Traces:   signerdata-certificate-hash-rules-and-length-bounds#task#9.

## Evidence
Replay of fixture `signerdata-certificate-hash-rules-and-length-bounds` against the emulator (trace set simparity-wire-aws-v1): 7 of its steps diverged, clustering into the 4 causes above. All 4 clusters report service=signer-data, operation=GetRevocationStatus, stub_path empty and owned_by empty (nothing already filed owns them).

Cause 1 — step task#1
  expected: HTTP 200, body {"revokedEntities": []}
  actual:   HTTP 400, no revokedEntities member
  replay detail: "status: expected 200, got 400 / $.revokedEntities: missing (expected [], got None)"

Cause 2 — steps task#3, task#4
  expected: HTTP 400, message beginning `1 validation error detected: Value '[2e2e2e2e...` (the submitted certificateHashes list, one entry of repeated hex pairs and one over-long entry), i.e. AWS's constraint-violation template `1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: ...`
  actual:   HTTP 400, a different message (replay detail: "$.message: value_mismatch"); no `code` member diverged, so the refusal came from the boundary constraint walk

Cause 3 — steps task#5, task#6, task#7
  expected: HTTP 400, body message-only: `Certificate hash <hex-entry> must be hexadecimal and between 128 and 256 bits long`
  actual:   HTTP 400, body `{"code": "ValidationException", "message": "Invalid profileVersionArn: arn:aws:signer::000000000000:/signing-profiles/limitprobe/vvvvvv"}`
  replay detail: "$.code: type_mismatch (expected None, got 'ValidationException') / $.message: value_mismatch (expected 'Certificate hash ccccc... must be hexadecimal and between 128 and 256 bits long', got 'Invalid profileVersionArn: arn:aws:signer::000000000000:/signing-profiles/limitprobe/vvvvvv')"
  (The ARN, account id, profile name and version in that message are the fixture's values; the requirement is that an ARN of this shape passes and the certificateHashes entry is what gets named.)

Cause 4 — step task#9
  expected: HTTP 400, body carrying `message` only
  actual:   HTTP 400, same message, plus `"code": "ValidationException"`
  replay detail: "$.code: type_mismatch (expected None, got 'ValidationException')"

Code sites (citations, not patches): services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:322-327 (profileVersionArn gate, `signer_input_rules::profile_version_in_arn`), :341-345 (certificateHashes gate, `signer_input_rules::certificate_hashes_refusal`), :430-436 and :450-452 (`validation()` and VALIDATION_EXCEPTION_CODE, which set the stray `code`), :23-32 (module docs describing the boundary constraint walk that produces cause 2's message). The rules themselves live in services/service-com-amazonaws-signer-wallabyservice/src/state.rs, imported as `signer_input_rules`.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; replay the wire corpus (trace set simparity-wire-aws-v1), fixture `signerdata-certificate-hash-rules-and-length-bounds`.
2. Cause 1 (step task#1): issue GET /revocations with required query parameters signatureTimestamp=<an instant at or before now>, platformId=<a platform Signer publishes, e.g. AWSLambda-SHA384-ECDSA>, profileVersionArn=arn:aws:signer:<region>:<account>:/signing-profiles/<profile>/<version>, jobArn=arn:aws:signer:<region>:<account>:/signing-jobs/<jobId>, certificateHashes=<one hexadecimal hash of 128..256 bits, e.g. 64 hex characters>. Observe HTTP 400; AWS answers HTTP 200 with {"revokedEntities": []}.
3. Cause 2 (steps task#3, task#4): repeat the call with a certificateHashes entry longer than the modelled CertificateHash @length max of 2048 characters. Observe a 400 whose message is not AWS's `1 validation error detected: Value '<submitted value>' at '<member>' failed to satisfy constraint: ...`.
4. Cause 3 (steps task#5, task#6, task#7): repeat the call with profileVersionArn=arn:aws:signer::<account>:/signing-profiles/<profile>/<version> (an empty region field, as AWS accepts) together with a certificateHashes entry outside the 128..256-bit range. Observe `{"code":"ValidationException","message":"Invalid profileVersionArn: <arn>"}`; AWS answers a message-only 400 reading `Certificate hash <that entry> must be hexadecimal and between 128 and 256 bits long`.
5. Cause 4 (step task#9): make any request this operation's handler refuses and inspect the JSON body. Observe the extra member `"code": "ValidationException"`; AWS's recorded body carries `message` only.
6. Re-replay the fixture's steps task#1, task#3, task#5 and task#9 to confirm all four causes are closed.
