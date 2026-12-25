Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-complete-layer-upload-digest-count-bound
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-complete-layer-upload-digest-count-bound upload-layer-part-last-byte-lower-bound
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|CompleteLayerUpload|4xx->2xx|$.__type
Issue-Key: ecr|CompleteLayerUpload|4xx->2xx|$.message
Issue-Key: ecr|CompleteLayerUpload|4xx->2xx|status
Issue-Key: ecr|CompleteLayerUpload|2xx->4xx|$.layerDigest
Issue-Key: ecr|CompleteLayerUpload|2xx->4xx|$.registryId
Issue-Key: ecr|CompleteLayerUpload|2xx->4xx|$.repositoryName
Issue-Key: ecr|CompleteLayerUpload|2xx->4xx|$.uploadId
Issue-Key: ecr|CompleteLayerUpload|2xx->4xx|status
Issue-Key: ecr|UploadLayerPart|4xx->2xx|$.__type
Issue-Key: ecr|UploadLayerPart|4xx->2xx|$.message
Issue-Key: ecr|UploadLayerPart|4xx->2xx|status
Issue-Key: ecr|UploadLayerPart|2xx->4xx|$.lastByteReceived
Issue-Key: ecr|UploadLayerPart|2xx->4xx|status
Issue-Key: ecr|BatchCheckLayerAvailability|2xx->2xx|$.layers[*].layerAvailability
Issue-Key: ecr|BatchCheckLayerAvailability|2xx->2xx|$.layers[*].layerSize
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ECR layer upload validation missing: duplicate digests and inverted byte ranges accepted, corrupting upload state

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteLayerUpload

## Description
Five independent divergences in the ECR layer-upload path. The emulator accepts two upload requests AWS refuses, and the state those wrongly-accepted calls leave behind then breaks the valid calls that follow. Each cause must be closed before this issue is submitted.

Cause 1 of 5: CompleteLayerUpload accepts a layerDigests list that contains the same digest twice.
AWS: Smithy — CompleteLayerUpload.layerDigests is required and targets LayerDigestList @length min 1 max 100; the operation models InvalidParameterException (client, HTTP 400). AWS refuses a list whose digests are not unique with HTTP 400, __type 'InvalidParameterException' and the message "Invalid parameter at 'LayerDigestList' failed to satisfy constraint: 'Contains non-unique digests'" — the whole sentence is fixed text; the only substituted part is the name of the offending list member ('LayerDigestList'). The upload is left open and no layer is committed.
Emulator: answers HTTP 200 with a CompleteLayerUpload success body and no __type/message at all.
Why: a push client whose retry logic repeats a digest is told the layer committed. On AWS it would have to correct the request; here it proceeds with an upload AWS would never have accepted, so the resulting repository content is unreproducible against AWS.
Fix: CompleteLayerUpload's layerDigests validation — the uniqueness check must run ahead of the commit path in the operation's handler.
Traces: ecr-complete-layer-upload-digest-count-bound#task#5.

Cause 2 of 5: after an invalid completion is wrongly accepted, the NEXT, valid CompleteLayerUpload on the same upload is refused.
AWS: Smithy — CompleteLayerUpload returns registryId, repositoryName, uploadId and layerDigest on success (HTTP 200). A completion naming the digest of the parts actually uploaded succeeds and echoes the request's repositoryName and uploadId and the committed layerDigest; the registryId is the caller's account id.
Emulator: answers HTTP 400 and serves none of those four members.
Why: the only correct way to finish the upload is refused, so no layer can ever be committed on that upload id — the whole push flow dead-ends.
Fix: the layer-upload state (an invalid completion must not consume or close the upload) plus CompleteLayerUpload's handler.
Traces: ecr-complete-layer-upload-digest-count-bound#task#6 (the same cluster also covers upload-layer-part-last-byte-lower-bound#task#6).

Cause 3 of 5: UploadLayerPart accepts a part whose partFirstByte is greater than its partLastByte.
AWS: Smithy — UploadLayerPart.partFirstByte and .partLastByte are both required PartSize longs @range min 0, and the operation models InvalidParameterException (client, HTTP 400) alongside InvalidLayerPartException. AWS refuses an inverted range with HTTP 400, __type 'InvalidParameterException' and the message "Invalid parameter at 'FirstByte and LastByte' failed to satisfy constraint: 'FirstByte smaller than LastByte'" — entirely fixed text, no values interpolated — and records no bytes.
Emulator: answers HTTP 200 and no __type/message, i.e. it records the inverted part.
Why: a client that computes a bad range gets a success and keeps uploading, producing a layer whose byte accounting cannot match AWS's.
Fix: UploadLayerPart's part-range validation in the operation's handler.
Traces: upload-layer-part-last-byte-lower-bound#task#4.

Cause 4 of 5: the valid UploadLayerPart that follows is then refused.
AWS: Smithy — UploadLayerPart returns lastByteReceived (PartSize, @range min 0) on success (HTTP 200); it is the partLastByte of the part just accepted.
Emulator: answers HTTP 400 and serves no lastByteReceived.
Why: after one invalid part the upload's offset state is unusable, so the correct part is rejected and the push cannot continue.
Fix: the layer-upload offset state written by UploadLayerPart (a refused part must leave the offset untouched).
Traces: upload-layer-part-last-byte-lower-bound#task#5.

Cause 5 of 5: BatchCheckLayerAvailability reports a committed layer as UNAVAILABLE and omits its size.
AWS: Smithy — BatchCheckLayerAvailability returns layers (LayerList); for a layer that has been committed by CompleteLayerUpload, layerAvailability is 'AVAILABLE' and layerSize carries the layer's byte count.
Emulator: serves layerAvailability 'UNAVAILABLE' and omits layerSize entirely (HTTP 200 in both cases).
Why: a push client uses this call to decide whether a layer must be uploaded; being told an existing layer is unavailable makes it re-upload indefinitely, and the missing layerSize breaks any client that reports or verifies layer sizes.
Fix: the layer state written on upload completion, and BatchCheckLayerAvailability's lookup/serializer which must report AVAILABLE with the stored size.
Traces: upload-layer-part-last-byte-lower-bound#task#7.

## Evidence
Cause 1: ecr-complete-layer-upload-digest-count-bound#task#5 — expected status 400 with $.__type 'InvalidParameterException' and $.message "Invalid parameter at 'LayerDigestList' failed to satisfy constraint: 'Contains non-unique digests'"; got status 200 with both members absent.
Cause 2: ecr-complete-layer-upload-digest-count-bound#task#6 — expected status 200 with $.layerDigest, $.registryId, $.repositoryName and $.uploadId present (recorded run: layerDigest 'sha256:c412de7c...', repositoryName 'sim2real-probe-ecr-ldone-7a365163', uploadId 'fc04b5ee-...' — per-run values, only their presence and derivation are the requirement); got status 400 with all four missing. Same cluster: upload-layer-part-last-byte-lower-bound#task#6.
Cause 3: upload-layer-part-last-byte-lower-bound#task#4 — expected status 400, $.__type 'InvalidParameterException', $.message "Invalid parameter at 'FirstByte and LastByte' failed to satisfy constraint: 'FirstByte smaller than LastByte'"; got status 200 with neither member.
Cause 4: upload-layer-part-last-byte-lower-bound#task#5 — expected status 200 with $.lastByteReceived = the part's partLastByte (1 in the recording); got status 400 with $.lastByteReceived missing.
Cause 5: upload-layer-part-last-byte-lower-bound#task#7 — $.layers[0].layerAvailability expected 'AVAILABLE', got 'UNAVAILABLE'; $.layers[0].layerSize expected the layer's byte count (2 in the recording), got absent.

## Steps to Reproduce
1. git_clone, build and boot the emulator, then replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreateRepository, InitiateLayerUpload, UploadLayerPart one part, then CompleteLayerUpload with layerDigests listing the same digest twice -> 200 instead of 400 InvalidParameterException ('Contains non-unique digests'). Fixture ecr-complete-layer-upload-digest-count-bound, step task#5.
3. Cause 2: on that same upload, CompleteLayerUpload with the correct single digest -> 400 instead of 200 echoing registryId/repositoryName/uploadId/layerDigest. Step task#6 of the same fixture.
4. Cause 3: InitiateLayerUpload, then UploadLayerPart with partFirstByte > partLastByte -> 200 instead of 400 InvalidParameterException ('FirstByte smaller than LastByte'). Fixture upload-layer-part-last-byte-lower-bound, step task#4.
5. Cause 4: follow it with a well-formed UploadLayerPart -> 400 instead of 200 with lastByteReceived. Step task#5.
6. Cause 5: complete the upload, then BatchCheckLayerAvailability for that digest -> layerAvailability UNAVAILABLE and no layerSize instead of AVAILABLE with the layer's size. Step task#7.
