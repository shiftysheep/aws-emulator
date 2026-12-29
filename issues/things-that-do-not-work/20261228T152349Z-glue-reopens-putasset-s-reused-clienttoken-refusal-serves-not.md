Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.put-asset-client-token-reused-for-changed-request-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.put-asset-client-token-reused-for-changed-request-rejected|run#15|AssertionError|assert got == ("InvalidInputException", _REUSED), f"a reused token on a changed put drew {got!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 35be591d944e563f8ce5d646632c9e6aa71d1d0f

# REOPENS: PutAsset's reused-ClientToken refusal serves 'Not fully identical request' instead of AWS's ClientToken sentence

> _Note: this issue was identified against the code base at commit `35be591d944e563f8ce5d646632c9e6aa71d1d0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAsset

## Description
REOPENS 20261216T225108Z-glue-asset-attachment-identifiers-clienttoken-idempotency-iterable-forms.md: its fix left the call refused. That issue's cause 2 claimed PutAsset's @idempotencyToken ClientToken handling, and it carries this exact check id; the write-twice behaviour it recorded is gone (the reused token no longer applies the changed put), but the refusal the fix now serves carries a message AWS never emits, so the check still fails on the refusal.

Cause 1 of 1: the refusal message for a ClientToken reused with a CHANGED PutAsset request is emulator-authored.
AWS: Smithy: PutAsset.ClientToken -> HashString, @idempotencyToken, @length min 1 max 255, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$; PutAsset binds InvalidInputException (client, HTTP 400). Recorded behavior: re-sending a ClientToken that was already used for a different PutAsset body is refused HTTP 400 with error code InvalidInputException and Error.Message "ClientToken was already used for a different request, or has expired. Use a new ClientToken." — that sentence is entirely FIXED text for this error class; it has no variable parts (neither the token, the asset Identifier nor the changed member is interpolated), and the stored asset is left untouched.
Emulator: same HTTP 400 and the same error code InvalidInputException, but Error.Message is the three-word fragment "Not fully identical request".
Why: the error message is a requirement of this error class. A client that matches, logs or surfaces the documented sentence (to tell 'reuse a token with a different body' apart from the other InvalidInputException causes PutAsset can raise, all of which share code and status) does not recognise the refusal, and an operator reading the log is given a fragment that names neither ClientToken nor the remedy of minting a new one.
Fix: the PutAsset handler's client-token store — the message emitted when the recorded request digest differs from the replayed one.
Traces: glue.put-asset-client-token-reused-for-changed-request-rejected.

## Evidence
glue.put-asset-client-token-reused-for-changed-request-rejected: after a first PutAsset(AssetTypeIdentifier='amazon::ReferenceLink', Identifier=<id>, Name=<id>, Forms={'amazon::ReferenceLink': {...}}, ClientToken=<uuid>) settles, re-sending the SAME ClientToken with a changed Description answered ('InvalidInputException', 'Not fully identical request'). Expected ('InvalidInputException', 'ClientToken was already used for a different request, or has expired. Use a new ClientToken.'). AssertionError from the check: "a reused token on a changed put drew ('InvalidInputException', 'Not fully identical request')". The code and the fact of refusal are correct — only the message text diverges; the earlier recorded symptom for this check ("the put was applied: description now ...") no longer reproduces.

## Steps to Reproduce
1. glue.put_asset(AssetTypeIdentifier='amazon::ReferenceLink', Identifier=<fresh id>, Name=<fresh id>, Forms={'amazon::ReferenceLink': {'FormTypeIdentifier': 'amazon::ReferenceLink', 'Content': '{"uri": "https://example.com/x"}'}}, ClientToken=T) with T a fresh uuid4; poll get_asset until it reflects the put.
2. glue.put_asset(same AssetTypeIdentifier/Identifier/Name/Forms, Description='orders guide', ClientToken=T) — the call must be refused InvalidInputException with Error.Message exactly 'ClientToken was already used for a different request, or has expired. Use a new ClientToken.'; the emulator answers that code with 'Not fully identical request'.
3. Confirm get_asset still shows the first put's Description (unchanged) — that part already matches.
