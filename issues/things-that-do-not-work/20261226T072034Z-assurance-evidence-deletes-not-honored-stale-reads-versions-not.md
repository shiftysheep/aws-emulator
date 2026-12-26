Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-evidence-delete-and-reupload
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-evidence-delete-and-reupload assurance-evidence-annotations-of-unassessed-version assurance-evidence-metadata-update-keeps-version assurance-evidence-text-upload-lifecycle assurance-evidence-read-scoped-to-project assurance-evidence-upload-versions-and-read
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetEvidence|4xx->2xx|$
Issue-Key: assurance|GetEvidence|4xx->2xx|$.__type
Issue-Key: assurance|GetEvidence|4xx->2xx|$.message
Issue-Key: assurance|GetEvidence|4xx->2xx|status
Issue-Key: assurance|PutEvidence|2xx->2xx|$.version
Issue-Key: assurance|GetEvidence|4xx->4xx|$.message
Issue-Key: assurance|PutEvidence|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: df46cebb54e632787ec056672d38aaa879a24c98

# Evidence deletes not honored: stale reads, versions not reset, reworded error messages

> _Note: this issue was identified against the code base at commit `df46cebb54e632787ec056672d38aaa879a24c98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEvidence

## Description
DeleteEvidence leaves the evidence readable, a re-upload after a delete continues the old version counter instead of restarting it, and the two evidence error messages are worded differently from AWS. Five causes, all in the assurance evidence handlers. No open assurance issue covers evidence.

Cause 1 of 5: GetEvidence still returns the evidence after DeleteEvidence.
AWS: Smithy DeleteEvidence is @idempotent with empty output and GetEvidence models ResourceNotFoundException (httpError 404). Once the evidence is deleted, the recording shows GetEvidence answering 404 with __type 'com.amazon.truenorthfrontendservice#ResourceNotFoundException' and the message 'Evidence not found'.
Emulator: GetEvidence keeps answering 200 with the full evidence body; the step polled 30 times and never saw the 404.
Why: a client that deletes evidence and confirms removal never observes the deletion, and deleted evidence stays visible and assessable - a correctness and data-governance failure, not a timing one.
Fix: the DeleteEvidence handler must remove the evidence record (all versions) from the evidence state the GetEvidence read consults.
Traces: assurance-evidence-delete-and-reupload#task#6.

Cause 2 of 5: GetEvidence returns 200 where AWS raises ResourceNotFoundException with no body shape at all.
AWS: GetEvidence models ResourceNotFoundException (404); the recordings expect status 404 with body __type 'com.amazon.truenorthfrontendservice#ResourceNotFoundException' and message 'Evidence not found' (fixed text, no variable part) for evidence that is not present under the addressed environment/project.
Emulator: status 200 and neither __type nor message - it serves an evidence body for an item that should not resolve.
Why: the SDK deserializes a success where it must throw ResourceNotFoundException, so error handling around missing evidence never runs and callers act on phantom evidence.
Fix: the GetEvidence handler's lookup must fail closed - when the evidence id (or the requested version) does not resolve in the addressed environment/project, return ResourceNotFoundException 404 instead of a synthesized 200.
Traces: assurance-evidence-annotations-of-unassessed-version#task#8 (cluster also covers assurance-evidence-metadata-update-keeps-version#task#9 and assurance-evidence-text-upload-lifecycle#task#8).

Cause 3 of 5: PutEvidence does not restart versioning after the evidence was deleted.
AWS: Smithy PutEvidenceOutput.version (Integer, required) is "The version number of the evidence". The recording deletes an evidence item and re-uploads it under the same evidenceId; AWS returns version 1, because the delete removed the item and the re-upload creates it afresh.
Emulator: returns version 2 - the counter from the deleted item is still live - and the following GetEvidence likewise reports version 2 where AWS reports 1.
Why: a client that pins or records the version it just wrote addresses a version number that does not exist in AWS, and version-scoped reads/annotations of the re-uploaded evidence resolve to the wrong version.
Fix: the evidence state behind PutEvidence must drop the per-evidence version counter when DeleteEvidence removes the item, so the next PutEvidence for that id starts at 1.
Traces: assurance-evidence-delete-and-reupload#task#9 (PutEvidence) and the read-back at assurance-evidence-delete-and-reupload#task#10.

Cause 4 of 5: the GetEvidence 404 message appends the evidence id.
AWS: the recorded ResourceNotFoundException message for a GetEvidence that does not resolve is exactly 'Evidence not found' - all fixed text, no variable part, and in particular no evidence id interpolated.
Emulator: 'Evidence not found: assurance://Incident-drill-notes' - the same fixed text followed by ': ' and the requested evidence id taken from the request.
Why: the status and __type are right but the message differs, so clients and tests that match on the exact AWS message text (the only thing that distinguishes this error class in logs and assertions) diverge; it also leaks the requested id into a message AWS keeps opaque.
Fix: the GetEvidence not-found error construction must emit the fixed message 'Evidence not found' with no interpolated request value.
Traces: assurance-evidence-read-scoped-to-project#task#9 (cluster also covers assurance-evidence-read-scoped-to-project#task#10, assurance-evidence-upload-versions-and-read#task#9 and #task#10).

Cause 5 of 5: the PutEvidence both-content-and-reference ValidationException is worded differently.
AWS: PutEvidence models content and reference as mutually exclusive inputs and raises ValidationException (400); the recorded message is exactly 'Cannot provide both content and reference' - entirely fixed text, with no value from the request.
Emulator: 400 with the message "You can't specify both content and reference." - a paraphrase with different wording and a trailing period.
Why: the status is right but the message is not AWS's, so message-matching clients and assertions on this validation class diverge.
Fix: the PutEvidence input validation must emit the fixed message 'Cannot provide both content and reference'.
Traces: assurance-evidence-upload-versions-and-read#task#11.

## Evidence
Cause 1 - assurance-evidence-delete-and-reupload#task#6, GetEvidence: expected 404 {'__type': 'com.amazon.truenorthfrontendservice#ResourceNotFoundException', 'message': 'Evidence not found'}, got 200 with a full evidence body ({'evidenceId': 'assurance://Vendor-risk-review', 'version': 1, 'status': 'VALID', ...}); poll: status 200 not in [404] after 30 attempts.
Cause 2 - assurance-evidence-annotations-of-unassessed-version#task#8, GetEvidence: status expected 404, got 200; $.__type missing (expected 'com.amazon.truenorthfrontendservice#ResourceNotFoundException'); $.message missing (expected 'Evidence not found'). Cluster affects 3 steps.
Cause 3 - assurance-evidence-delete-and-reupload#task#9, PutEvidence 200 vs 200: $.version expected 1, got 2; confirmed by assurance-evidence-delete-and-reupload#task#10, GetEvidence: $.version expected 1, got 2.
Cause 4 - assurance-evidence-read-scoped-to-project#task#9, GetEvidence 404 vs 404: $.message expected 'Evidence not found', got 'Evidence not found: assurance://Incident-drill-notes'. Cluster affects 4 steps.
Cause 5 - assurance-evidence-upload-versions-and-read#task#11, PutEvidence 400 vs 400: $.message expected 'Cannot provide both content and reference', got "You can't specify both content and reference."

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 corpus against the emulator.
2. Cause 1/3: fixture assurance-evidence-delete-and-reupload - PutEvidence content, DeleteEvidence, then GetEvidence (task#6, expect 404 ResourceNotFoundException), then PutEvidence the same evidenceId again (task#9, expect version 1) and GetEvidence it (task#10).
3. Cause 2: fixture assurance-evidence-annotations-of-unassessed-version, step task#8 - GetEvidence for evidence/version that does not resolve; expect 404 with __type ResourceNotFoundException and message 'Evidence not found'.
4. Cause 4: fixture assurance-evidence-read-scoped-to-project, step task#9 - GetEvidence for an evidence id that belongs to another project; compare the 404 message text.
5. Cause 5: fixture assurance-evidence-upload-versions-and-read, step task#11 - PutEvidence with both content and reference; compare the 400 ValidationException message text.
