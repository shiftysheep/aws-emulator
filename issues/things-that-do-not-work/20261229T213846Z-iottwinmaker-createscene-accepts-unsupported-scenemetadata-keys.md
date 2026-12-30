Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-scene-metadata-entry-count
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-scene-metadata-entry-count
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|CreateScene|4xx->2xx|$.message
Issue-Key: iottwinmaker|CreateScene|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|CreateScene|4xx->2xx|status
Issue-Key: iottwinmaker|GetScene|4xx->2xx|$.message
Issue-Key: iottwinmaker|GetScene|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iottwinmaker|GetScene|4xx->2xx|status
Issue-Key: iottwinmaker|CreateScene|2xx->4xx|$.arn
Issue-Key: iottwinmaker|CreateScene|2xx->4xx|$.creationDateTime
Issue-Key: iottwinmaker|CreateScene|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker CreateScene accepts unsupported sceneMetadata keys

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScene

## Description
Three net-new causes sharing one fault: CreateScene does not enforce the supported `sceneMetadata` key set, so a scene AWS refuses is created -- and the state divergence then makes the fixture's 404 probe answer 200 and the following legitimate create answer 409. No open iottwinmaker issue covers CreateScene.

AWS: Smithy: CreateScene.sceneMetadata targets SceneMetadataMap, a map with @length min 0 max 50 whose key targets Name (@length 1..256, @pattern "^[a-zA-Z_\\-0-9]+$") and whose value targets SceneMetadataValue (@length 0..2048). The map-size and key-shape constraints are all the model states, so beyond them: recorded behavior only -- AWS additionally restricts WHICH metadata keys a scene may carry, and refuses an unrecognised set with 400 and the message "Unsupported SceneMetadata: [<the unsupported keys, comma-joined, in brackets>]" (fixed text "Unsupported SceneMetadata: [" and "]"; the variable part is the list of offending keys taken from the request, in request order). CreateScene models ValidationException at httpError 400 and GetScene models ResourceNotFoundException at httpError 404.
Emulator: answers 200 and creates the scene. No `message`, no `x-amzn-errortype` header. Because the scene now exists, the recording's existence probe and its following create both diverge.
Why: a client receives a scene object that cannot exist on AWS, carrying metadata the console and the scene renderer will not understand; the client's own validation path (which relies on the service to reject unknown metadata keys) never fires, and the id is then burned in the emulator's namespace so the legitimate scene the client actually wants cannot be created at all (409).
Fix: the CreateScene handler's sceneMetadata validation in the iottwinmaker crate -- reject a request whose sceneMetadata contains keys outside the supported set with 400 ValidationException and the "Unsupported SceneMetadata: [...]" message, before any state is written. Causes 2 and 3 need no independent fix (they are the same state divergence) but each must be re-replayed.

Cause 1 of 3: CreateScene with 50 single-character metadata keys ('0'..'n') is accepted. Expected 400 with message "Unsupported SceneMetadata: [0, 1, 2, ... , n]"; got 200 with no message and no x-amzn-errortype. Fixture iottwinmaker-scene-metadata-entry-count step task#6.
Cause 2 of 3: GetScene for that sceneId answers 200 instead of 404 ResourceNotFoundException with message "Scene: <sceneId> cannot be found in workspace <workspaceId>" (fixed text "Scene: " / " cannot be found in workspace "; the variables are the requested sceneId and workspaceId -- note this message has no trailing period, unlike the entity and component-type not-found messages). Fixture iottwinmaker-scene-metadata-entry-count step task#7.
Cause 3 of 3: the subsequent legitimate CreateScene with the same sceneId answers 409 ConflictException instead of 200 with `arn` and `creationDateTime`. Fixture iottwinmaker-scene-metadata-entry-count step task#8.

Traces: the three fixture#step bindings above. The same fixture's task#5 (the sceneMetadata @length max 50 refusal message) is a message-rendering defect filed separately as "iottwinmaker ValidationException messages abbreviate the rejected value...", and task#9 carries the timestamp precision defect.

## Evidence
Replay of simparity-wire-aws-v1: 298 steps, 250 passed, 48 mismatched.

Cause 1 -- iottwinmaker-scene-metadata-entry-count#task#6 (CreateScene):
  status: expected 400, got 200
  $.message: missing -- expected 'Unsupported SceneMetadata: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z, a, b, c, d, e, f, g, h, i, j, k, l, m, n]'
  $headers.x-amzn-errortype: missing

Cause 2 -- #task#7 (GetScene):
  status: expected 404, got 200
  $.message: missing -- expected 'Scene: sim2real-probe-twin-scene-1e5459f9 cannot be found in workspace sim2real-probe-twin-ws-4dd49700'
  $headers.x-amzn-errortype: missing

Cause 3 -- #task#8 (CreateScene):
  status: expected 200, got 409
  $.arn: missing -- expected 'arn:aws:iottwinmaker:us-west-2:000000000000:workspace/sim2real-probe-twin-ws-4dd49700/scene/sim2real-probe-twin-scene-1e5459f9'
  $.creationDateTime: missing

The scene id, workspace id and the particular 50 keys are per-recording values filling the templates; the requirements are the 400 / 404 / 409 statuses, the ValidationException and ResourceNotFoundException codes, and the two message templates.

## Steps to Reproduce
1. CreateWorkspace, and create the S3 content location the scene points at.
2. CreateScene(workspaceId, sceneId, contentLocation='s3://.../scene.json', sceneMetadata={k: 'x' for k in '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmn'}) -- 50 entries, so the @length max 50 bound is satisfied but none of the keys is a supported metadata key. Expect 400 with message 'Unsupported SceneMetadata: [0, 1, ... , n]'; the emulator returns 200 and creates the scene.
3. GetScene(workspaceId, sceneId) -- expect 404 ResourceNotFoundException 'Scene: <sceneId> cannot be found in workspace <workspaceId>'; the emulator returns 200.
4. CreateScene(workspaceId, sceneId, contentLocation=...) with no sceneMetadata -- expect 200 with arn and creationDateTime; the emulator returns 409 ConflictException.
Replay fixture iottwinmaker-scene-metadata-entry-count (task#6, task#7, task#8).
