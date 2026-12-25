Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-version-update-length-edges
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-version-update-length-edges
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|UpdateMicrovmImageVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|UpdateMicrovmImageVersion|4xx->4xx|status
Issue-Related: 20261223T002441Z-lambda-microvms-imageversion-path-label-refusals-diverge-a-well-formed.md
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: c5b481ad243a7cab61fbb153bed187ef2deac43b

# UpdateMicrovmImageVersion answers an over-length imageVersion label as an absent version (404) instead of the modelled 400 refusal

> _Note: this issue was identified against the code base at commit `c5b481ad243a7cab61fbb153bed187ef2deac43b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMicrovmImageVersion

## Description
The configuration-status UPDATE judges its `imageVersion` path label by existence before it judges it against the label's own modelled constraints, so a label that is PAST the modelled maximum — a value this API can never address — is reported as a resource that merely does not exist instead of as a request that cannot be accepted. Status, error class and message all diverge from the one refusal AWS states for this condition.

Cause 1 of 1: UpdateMicrovmImageVersion — an `imageVersion` label longer than the modelled maximum is answered 404 ResourceNotFoundException instead of 400 ValidationException `Invalid microVMImageVersion '<value>'`.
  AWS: Smithy UpdateMicrovmImageVersion (PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}) models `imageVersion` -> NonBlankString, @httpLabel @required, @length {min:1, max:2048}, @pattern `^[^\s]+$`; the operation binds ValidationException (@error client, @httpError 400) and ResourceNotFoundException (@error client, @httpError 404). A label longer than 2048 characters violates the modelled @length maximum, so it is a request-level refusal and never a resource lookup. The recorded response is HTTP 400 whose `$.message` is `Invalid microVMImageVersion '` + the label + `'` — FIXED text `Invalid microVMImageVersion '` and the closing `'`, ONE variable part, the `imageVersion` value taken verbatim from the request path label — with the ValidationException `x-amzn-errortype` (message wording: recorded behavior only; the 400 class is modelled).
  Emulator: HTTP 404 — the status, the `x-amzn-errortype` and `$.message` all diverge. The handler resolves the version address first and, finding no version held under a 2048+ character label (nothing can be), answers its absent-version not-found path, so the label's modelled @length maximum is never the thing that decides the answer.
  Why: a client cannot tell an input it must fix from a resource it may create or wait for. 404 is the signal an SDK caller branches on to create-on-missing or to keep polling, so a caller that sent a malformed version label is driven into a create/poll loop that can never succeed, while the ValidationException branch that would surface the bad input to the operator is never reached. Error-class-based retry and alarm policies classify the call wrongly for the same reason.
  Fix: UpdateMicrovmImageVersion's request validation — the `imageVersion` label must be judged against its modelled @length/@pattern constraints BEFORE the version lookup, and a label failing them refused 400 ValidationException with this operation's own refusal sentence `Invalid microVMImageVersion '<the label exactly as sent>'`; only a label satisfying the constraints may reach the lookup and be answered 404. The read and the update bind the identical label, so both should share one label validator and one refusal builder rather than each deciding the order of validation and lookup for itself.
  Traces: lambda-microvms-image-version-update-length-edges#task#5. Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/update_microvm_image_version.rs (the label handling ahead of the version lookup), services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:396 (`invalid_image_version_message`, the `Invalid microVMImageVersion '<value>'` builder), src/state.rs:389 (`version_address_image_not_found_message`, the not-found sentence that must not cover this condition).

Relation to already-filed issues: open issue 20261223T002441Z-lambda-microvms-imageversion-path-label-refusals-diverge-a-well-formed.md describes this fixture step as a 400 whose MESSAGE was wrong. The emulator's behavior has since moved: this step now answers 404, diverging in status and error type as well, and the replay reports the cluster UNOWNED (owned_by empty) because its divergence key no longer matches that issue's keys. The sibling GetMicrovmImageVersion cluster (lambda-microvms-image-version-read-length-edges#task#5) IS still owned by that issue and is not re-filed here; fixing both ends of this label together is what keeps the read and the update from drifting apart again.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 41 fixtures, 232 steps, 12 mismatched, score 94.8%.

lambda-microvms-image-version-update-length-edges#task#5 (1 affected step, cluster representative):
  divergence_key: service=lambda-microvms|UpdateMicrovmImageVersion|status=400->404|keys=$.message,$headers.x-amzn-errortype,status
  status: expected 400, got 404
  $headers.x-amzn-errortype: expected the ValidationException form, got the ResourceNotFoundException form
  $.message: value_mismatch. Expected `Invalid microVMImageVersion '<imageVersion>'`, where the quoted part is the over-length label exactly as the request path carried it; this run's filler is a long run of `1` digits past the modelled 2048 maximum, which is the run's value for that one variable and not part of the template. Got the emulator's absent-version not-found sentence instead of that refusal.
  owned_by: [] — no open issue carries this replay key.

Smithy grounding (model: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json): UpdateMicrovmImageVersion input `imageVersion` -> NonBlankString, httpLabel, required, length {min:1,max:2048}, pattern `^[^\s]+$`; errors include ValidationException (client, httpError 400) and ResourceNotFoundException (client, httpError 404); http PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, success code 200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} with an existing `imageIdentifier` and an `imageVersion` path label longer than the modelled 2048-character maximum — fixture lambda-microvms-image-version-update-length-edges, step task#5.
3. Observe HTTP 404 with the ResourceNotFoundException error type and the absent-version message, where AWS answers HTTP 400 ValidationException with `Invalid microVMImageVersion '<the label exactly as sent>'`.
4. Re-replay lambda-microvms-image-version-update-length-edges#task#5: the step must answer 400, carry the ValidationException `x-amzn-errortype`, and carry that message before this is closed.
