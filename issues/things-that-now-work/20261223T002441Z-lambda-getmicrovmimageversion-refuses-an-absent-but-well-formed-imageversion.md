Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda|GetMicrovmImageVersion|4xx->4xx|$.message
Issue-Key: lambda|GetMicrovmImageVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetMicrovmImageVersion|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# GetMicrovmImageVersion refuses an absent but well-formed imageVersion 400 ValidationException instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImageVersion

## Description
Cause 1 of 1: reading a version of an existing MicroVM image by a version label that satisfies every modelled constraint but that the image does not hold is refused as a bad request instead of reported absent.
  AWS: Smithy GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}) models `imageVersion` -> NonBlankString, @httpLabel @required, @length {min:1, max:2048}, @pattern `^[^\s]+$`, and binds ResourceNotFoundException (@error client, @httpError 404) alongside ValidationException (@error client, @httpError 400). A label that is non-blank, carries no whitespace and is at most 2048 characters breaks none of those constraints — the model states no narrower form for it. The recorded response for such a label on an image that does not hold it is HTTP 404, with `$headers.x-amzn-errortype` the ResourceNotFoundException form and `$.message` = fixed text `MicroVMImage not found for MicroVMImage: ` + the `imageIdentifier` exactly as the request spelled it (here the image ARN) + fixed text `, Version: ` + the `imageVersion` exactly as sent. The message wording is recorded behavior only; the model documents ResourceNotFoundException as "The specified resource does not exist."
  Emulator: HTTP 400 ValidationException with `$headers.x-amzn-errortype` = `ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/` and `$.message` = `Invalid microVMImageVersion '<the label>'`. The label is rejected on FORM before the version lookup ever runs: the handler accepts only a `major.minor` pair (two non-empty all-decimal components separated by one `.`), so a single-component label is declared unaddressable and the 404 path is unreachable for it.
  Why: 400 and 404 mean opposite things to a caller. 400 is terminal — the request can never succeed — while 404 is the condition a client polls through or creates into. A client walking an image's versions, or waiting on a version it expects to appear, is driven down the validation-error branch and aborts for a version string the service accepts, and never reaches its create-on-missing or retry-on-missing handling. Any code keyed on ResourceNotFoundException for "no such version" is dead.
  Fix: the GetMicrovmImageVersion handler's label validation — the `major.minor` form test applied ahead of the lookup must stop acting as a validation gate; a label that satisfies the modelled @length/@pattern must reach the version lookup and, finding nothing, be answered with this read's own 404 not-found sentence naming the address the request gave. Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/get_microvm_image_version.rs:264-273 (the `is_addressable_image_version` gate, ahead of the `image.versions.get` lookup at :291) and services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:380-387 (the form test) / :396-398 (`invalid_image_version_message`).
  Traces: lambda-microvms-image-lifecycle#task#8.

This cluster is reported by the replay under service `lambda` and is unowned (no stub_path, no owned_by). The same root cause is also reported under service `lambda-microvms` on a different fixture and is filed there as its own issue, because an issue carries one service token; both must be closed. It is NOT covered by 20261217T061416Z-lambda-microvms-over-long-imageversion-path-label-answered-404-instead.md (resolved, and the opposite direction: a 404 where AWS sends 400) nor by 20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md (resolved, about the `imageIdentifier` label's echoed value).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

GetMicrovmImageVersion, fixture lambda-microvms-image-lifecycle step task#8 (1 affected step):
  status: expected 404, got 400
  $headers.x-amzn-errortype: expected `ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/`, got `ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/`
  $.message: expected `MicroVMImage not found for MicroVMImage: arn:aws:lambda:us-west-2:000000000000:microvm-image:sim2real-probe-lambda-microvms-microvmimg-9a120e37-sim2real-probe-lambda-microvms-missing-9a120e37, Version: 1`; got `Invalid microVMImageVersion '1'`
  divergence_key: service=lambda|GetMicrovmImageVersion|status=404->400|keys=$.message,$headers.x-amzn-errortype,status

Message-template split: the FIXED text is `MicroVMImage not found for MicroVMImage: ` and `, Version: `. The VARIABLE parts are the `imageIdentifier` as the request spelled it (an ARN here) and the `imageVersion` as sent. The ARN body and the `1` above are this run's values for those variables — a generated name and a label the request chose — not literals of the requirement. The requirement is the 404 status, the ResourceNotFoundException error type, and that template filled from the request.

Smithy grounding (services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json): GetMicrovmImageVersion.imageVersion -> NonBlankString, @httpLabel @required, @length {min:1, max:2048}, @pattern `^[^\s]+$`; errors AccessDeniedException (403), InternalServerException (500), ResourceNotFoundException (404), ThrottlingException (429), ValidationException (400); http GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, success 200. The model nowhere constrains the label to `major.minor`, so a one-component label is a valid input that simply names nothing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Create a MicroVM image and then GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} on it with an `imageVersion` that satisfies the modelled constraints (non-blank, no whitespace, <= 2048 characters) but that the image does not hold and that is not of the form `<digits>.<digits>` — fixture lambda-microvms-image-lifecycle, step task#8.
3. Observe HTTP 400 with error type ValidationException and `$.message` = `Invalid microVMImageVersion '<label>'`.
4. Expected: HTTP 404 with error type ResourceNotFoundException and `$.message` = `MicroVMImage not found for MicroVMImage: <imageIdentifier exactly as the request spelled it>, Version: <imageVersion exactly as sent>`.
5. Re-replay lambda-microvms-image-lifecycle#task#8 to confirm the status, the error type and the message all match before closing.
