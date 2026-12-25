Issue-Source: trace-sweep-divergence
Issue-Trace: s3-subresource-deletes-torrents-and-delete-markers
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-subresource-deletes-torrents-and-delete-markers
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|DeleteBucket|4xx->4xx|$.Error.ResourceType
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.ResourceType
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1a465565efebaa76b532ba9dd77bdeaa982493a6

# s3 MethodNotAllowed refusals name the subresource with an uppercased query key instead of AWS's ResourceType token (2 causes)

> _Note: this issue was identified against the code base at commit `1a465565efebaa76b532ba9dd77bdeaa982493a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
A DELETE aimed at an S3 subresource that does not support the method is correctly refused 405 MethodNotAllowed, but the <ResourceType> element of the error document carries a token the emulator synthesizes by upper-casing the raw query-string key and dropping its word boundaries. AWS names the subresource with its canonical S3 resource-type token, which is word-separated with underscores and is NOT always the query key: the status (405) and the error Code (MethodNotAllowed) agree; only the ResourceType value diverges. 2 causes, both on the same error-document builder.

Cause 1 of 2 — the bucket request-payment subresource (DeleteBucket, fixture s3-subresource-deletes-torrents-and-delete-markers step task#13; same cluster also covers task#15, task#16, task#17).
AWS: recorded behavior only — the Smithy model binds DeleteBucket to DELETE /{Bucket} with HTTP 204 and declares no errors, so the MethodNotAllowed document and its ResourceType member are not modeled (Smithy: DeleteBucket, http DELETE /{Bucket}, code 204, errors []). The recording shows HTTP 405 with Error.Code 'MethodNotAllowed', Error.Message 'The specified method is not allowed against this resource.' and Error.ResourceType 'REQUEST_PAYMENT'. In that document the Code and Message are fixed text for this error class; ResourceType is the variable part and is taken from the subresource addressed by the request — for ?requestPayment that value is the underscore-separated 'REQUEST_PAYMENT'.
Emulator: answers 405 with Error.ResourceType 'REQUESTPAYMENT' — the query key upper-cased with the word boundary lost.
Why: a client (or an SDK/test harness) that branches on ResourceType to tell which subresource was refused never matches AWS's token, so the refusal is unattributable; anything comparing the error document byte-for-byte against AWS sees a mismatch on an element AWS always populates.
Fix: the S3 MethodNotAllowed error serializer / the subresource-to-ResourceType mapping it uses — it must resolve the addressed subresource to AWS's canonical token rather than upper-casing the query key.
Traces: s3-subresource-deletes-torrents-and-delete-markers#task#13 (also task#15, task#16, task#17).

Cause 2 of 2 — the object-lock retention subresource (DeleteObject, fixture s3-subresource-deletes-torrents-and-delete-markers step task#21; same cluster also covers task#22).
AWS: recorded behavior only — the model binds DeleteObject to DELETE /{Bucket}/{Key+} with HTTP 204 and declares no errors (Smithy: DeleteObject, http DELETE /{Bucket}/{Key+}?x-id=DeleteObject, code 204, errors []), so again the refusal document is recorded-only. The recording shows HTTP 405, Error.Code 'MethodNotAllowed', the same fixed message text, and Error.ResourceType 'OBJECT_LOCK_RETENTION' for a DELETE against the object's ?retention subresource. The variable ResourceType here is the canonical name of the resource (object-lock retention), not the literal query key 'retention'.
Emulator: answers 405 with Error.ResourceType 'RETENTION'.
Why: same client impact as cause 1, and it additionally shows the mapping is not merely a separator bug — the emulator has no notion of the canonical token at all, so any subresource whose AWS name differs from its query key is reported wrongly.
Fix: same component as cause 1 — the mapping must be a table of subresource -> AWS ResourceType token covering the names that differ from the query key (retention -> OBJECT_LOCK_RETENTION, legal-hold, requestPayment -> REQUEST_PAYMENT, etc.), not a string transform.
Traces: s3-subresource-deletes-torrents-and-delete-markers#task#21 (also task#22).

No open issue owns these steps: the replay marks both clusters unowned (owned_by empty, no blocking stub). The nearby open s3 refusal issues (e.g. '20261224T182622Z-s3-refusals-answer-the-wrong-error-code-and.md', '20261223T053450Z-s3-request-validation-misclassifies-errors-and-checks-them.md') concern wrong codes/statuses on other operations and do not cover the ResourceType element of MethodNotAllowed.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — fixture s3-subresource-deletes-torrents-and-delete-markers, step task#13, operation DeleteBucket:
  expected_status 405, actual_status 405
  $.Error.ResourceType: value_mismatch (expected 'REQUEST_PAYMENT', got 'REQUESTPAYMENT')
  cluster also affects task#15, task#16, task#17 of the same fixture
  divergence_key service=s3|DeleteBucket|status=405->405|keys=$.Error.ResourceType

Cause 2 — fixture s3-subresource-deletes-torrents-and-delete-markers, step task#21, operation DeleteObject:
  expected_status 405, actual_status 405
  $.Error.ResourceType: value_mismatch (expected 'OBJECT_LOCK_RETENTION', got 'RETENTION')
  cluster also affects task#22 of the same fixture
  divergence_key service=s3|DeleteObject|status=405->405|keys=$.Error.ResourceType

In both clusters the HTTP status and Error.Code/Error.Message compare equal; the only diverging element is Error.ResourceType, i.e. the emulator emits the upper-cased query key ('REQUESTPAYMENT', 'RETENTION') where AWS emits the canonical underscore-separated resource token ('REQUEST_PAYMENT', 'OBJECT_LOCK_RETENTION').

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay fixture 's3-subresource-deletes-torrents-and-delete-markers' from trace set simparity-wire-aws-v1.
3. Cause 1: at step task#13 (also task#15/16/17) a DELETE addressing the bucket's ?requestPayment subresource is answered 405 MethodNotAllowed; read the XML error document and compare Error.ResourceType — the emulator returns 'REQUESTPAYMENT' where the recording has 'REQUEST_PAYMENT'.
4. Cause 2: at step task#21 (also task#22) a DELETE addressing an object's ?retention subresource is answered 405 MethodNotAllowed; Error.ResourceType is 'RETENTION' where the recording has 'OBJECT_LOCK_RETENTION'.
5. Re-replay both steps after the fix to confirm Error.ResourceType matches the recorded token in each.
