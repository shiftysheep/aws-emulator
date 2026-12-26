Issue-Source: trace-sweep-divergence
Issue-Trace: kms-create-key-policy-counted-size-limit
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-create-key-policy-counted-size-limit
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|CreateKey|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd

# kms CreateKey policy-size refusal reports the raw document length instead of AWS's counted policy size

> _Note: this issue was identified against the code base at commit `f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
One root cause: when CreateKey refuses an over-large key policy, the number the emulator puts in the LimitExceededException message is the raw character count of the submitted document, not the size KMS actually counts for the policy quota.

Cause 1 of 1: the "The supplied policy was <N> characters long." clause carries the wrong N.
AWS: Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): CreateKey.Policy targets PolicyType, a string with @length(min 1, max 131072) and @pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$; CreateKey models LimitExceededException (errorKind client, httpError 400, awsQueryError code LimitExceeded), documented as "The request was rejected because a length constraint or quota was exceeded." The per-region key-policy quota itself and the counted size are recorded behavior only: the recording shows a 400 whose body message is "Keys support only policies up to 32768 characters long in this region. The supplied policy was <counted-size> characters long." The fixed text is the two sentences, including the per-region policy limit 32768; the only variable part is <counted-size>, the size KMS counts for the policy document submitted in the request. The recording shows that counted size is SMALLER than the document's raw character count — KMS counts the policy after discarding insignificant whitespace, so a document padded with formatting whitespace counts less than its literal length (Hypothesis: the counted size is the policy's whitespace-normalised/compacted form; the recording states only that the two numbers differ for the same document).
Emulator: returns the right status (400) and the right error type, but fills the clause with the document's raw length, so the second sentence reports a larger number than AWS does for the identical request body.
Why: a client that parses the refusal to learn how far over quota it is — the standard way tooling decides how many statements to drop before retrying — is told its policy is bigger than KMS considers it, so it trims more than necessary or, worse, reports a size that does not match the limit arithmetic in the same sentence. Assertions on the message text (SDK error-message matching, policy-packing test suites) fail against the emulator while passing against AWS.
Fix: the CreateKey policy size check — the value rendered into the LimitExceededException message must come from the same counted size the quota is evaluated against (the normalised policy document), not from the raw request string. The same counting routine is what the already-open issue "KMS accepts eight request classes AWS refuses and refuses two AWS accepts" (20261218T221715Z-kms-accepts-eight-request-classes-aws-refuses-and.md, its Cause 7) blames for refusing a policy AT the limit; that issue only covers the accept/refuse boundary at kms-create-key-policy-counted-size-limit#task#1 and does NOT cover this message-text divergence, which the replay reports as unowned.
Traces: kms-create-key-policy-counted-size-limit#task#3 (cluster also covers #task#4).

## Evidence
Fixture kms-create-key-policy-counted-size-limit, step task#3 (verdict mismatch; status 400 expected and 400 returned, so only the body diverges). $.message: expected "Keys support only policies up to 32768 characters long in this region. The supplied policy was 32770 characters long.", got "Keys support only policies up to 32768 characters long in this region. The supplied policy was 32806 characters long." The same divergence cluster covers #task#4 (divergence_key service=kms|CreateKey|status=400->400|keys=$.message, affected_count 2).

Message anatomy: fixed text = "Keys support only policies up to " + the region's key-policy limit + " characters long in this region. The supplied policy was " + <counted size> + " characters long." The limit sentence matches already (32768). The diverging part is <counted size>: AWS counted 32770 for the submitted document while the emulator counted 32806 — 36 characters more, the formatting whitespace in the submitted document. The specific numbers 32770/32806 belong to this recording's padded policy and are not part of the requirement; the requirement is that the reported size equals the size KMS counts for the request's policy.

Model facts used (smithy_query on services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): PolicyType {length 1..131072, pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$}; LimitExceededException {errorKind client, httpError 400, awsQueryError LimitExceeded, member message: ErrorMessageType}.

## Steps to Reproduce
1. kms:CreateKey with a Policy document that is valid JSON but padded with formatting whitespace so that its raw character count exceeds the 32768-character per-region key-policy limit while its whitespace-normalised size exceeds it only slightly.
2. Observe the 400 LimitExceededException body. AWS reports "The supplied policy was <normalised size> characters long."; the emulator reports the raw character count of the submitted document instead (in the recording, 32806 instead of 32770).
3. Re-replay kms-create-key-policy-counted-size-limit#task#3 (and #task#4 in the same cluster) to confirm the fix.
