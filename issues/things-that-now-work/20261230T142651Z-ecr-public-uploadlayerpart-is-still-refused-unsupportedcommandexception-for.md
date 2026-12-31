Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public.batch-check-layer-availability ecr-public.batch-delete-image-partial-failure ecr-public.complete-layer-upload-digest-mismatch-rejected ecr-public.complete-layer-upload-empty ecr-public.complete-layer-upload-not-found ecr-public.data-plane-accepts-registry-alias-and-normalizes-to-account-id ecr-public.delete-repository-force ecr-public.delete-repository-not-empty ecr-public.describe-images-not-found ecr-public.image-push-lifecycle ecr-public.put-image-duplicate-rejected ecr-public.put-image-duplicate-tag-moves-tag ecr-public.put-image-invalid-manifest ecr-public.put-image-rejects-manifest-with-unuploaded-layer ecr-public.response-shapes-omit-private-ecr-only-members ecr-public.upload-layer-part-offset-gap-rejected ecr-public.upload-layer-part-unknown-upload-id-rejected
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|UploadLayerPart|UnsupportedCommandException
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# ECR Public: UploadLayerPart is still refused UnsupportedCommandException for the suite's default-region client, so the entire image push data plane is unreachable (17 checks)

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadLayerPart

## Description
REOPENS 20261225T070118Z-ecr-public-the-blanket-us-east-1-sigv4.md: its fix left the call refused.

That issue reported the Region admission wrapper refusing EVERY ECR Public operation for the suite's default-region client. Its fix widened the served Region set (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs: ENDPOINT_REGIONS now holds two Regions) so CreateRepository, GetAuthorizationToken, GetRegistryCatalogData, InitiateLayerUpload, DescribeRepositories and the rest are served again for that client — but it left UploadLayerPart enumerated in REGION_SCOPED_OPERATIONS, so that one action is STILL answered UnsupportedCommandException on the very same client and socket. 17 behavioral checks that were blocked by the blanket gate are still blocked, now by its residue. This issue carries exactly ONE cause.

=== Cause 1 of 1: the Region admission refuses UploadLayerPart for the Region the emulator serves every other ECR Public action on, so a push can be initiated and completed but never fed ===

Failing check ids for this cause: ecr-public.batch-check-layer-availability, ecr-public.batch-delete-image-partial-failure, ecr-public.complete-layer-upload-digest-mismatch-rejected, ecr-public.complete-layer-upload-empty, ecr-public.complete-layer-upload-not-found, ecr-public.data-plane-accepts-registry-alias-and-normalizes-to-account-id, ecr-public.delete-repository-force, ecr-public.delete-repository-not-empty, ecr-public.describe-images-not-found, ecr-public.image-push-lifecycle, ecr-public.put-image-duplicate-rejected, ecr-public.put-image-duplicate-tag-moves-tag, ecr-public.put-image-invalid-manifest, ecr-public.put-image-rejects-manifest-with-unuploaded-layer, ecr-public.response-shapes-omit-private-ecr-only-members, ecr-public.upload-layer-part-offset-gap-rejected, ecr-public.upload-layer-part-unknown-upload-id-rejected.

AWS: UploadLayerPart appends one part of a layer to an upload opened by InitiateLayerUpload. Smithy (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): UploadLayerPart input = repositoryName (RepositoryName, @required, @length 2..205, @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$), uploadId (@required, UUID @pattern), partFirstByte / partLastByte (PartSize, @required, @range min 0), layerPartBlob (@required, @length 0..20971520), registryId (RegistryIdOrAlias, @length 2..50), repositoryType; output = registryId, repositoryName, repositoryType, uploadId, lastByteReceived. Its modelled errors are InvalidLayerPartException, InvalidParameterException, LimitExceededException, RegistryNotFoundException, RepositoryNotFoundException, UploadNotFoundException (all client/400), ServerException (500) and UnsupportedCommandException (client/400, documented "The action isn't supported in this Region."). The model says nothing about WHICH Region performs which action — recorded behavior only settles that, and the recordings settle it against this gate: in all 17 of these checks the client is the harness default, `ecr = ctx.client("ecr-public")` with NO region override, and against real AWS the whole push sequence on that client is SERVED — initiate_layer_upload -> upload_layer_part (HTTP 200, lastByteReceived echoing the part's last byte) -> complete_layer_upload -> put_image — and the negative legs reach their own modelled refusals: a part whose partFirstByte is not consecutive to the bytes already received is answered InvalidLayerPartException, and a part naming an upload id this repository never had is answered UploadNotFoundException ("The upload with id '<uploadId>' in the repository with name '<repositoryName>' in registry with id '<registryId>' does not exist"). UnsupportedCommandException is reserved for a caller whose Region genuinely does not perform the action; it is never the answer on an endpoint that serves that caller's InitiateLayerUpload and CompleteLayerUpload for the same upload.

Emulator: every UploadLayerPart issued by the default-region client is refused with a parsed modelled awsJson1_1 error body — HTTP 400, Error.Code "UnsupportedCommandException", Error.Message "UploadLayerPart command is only supported in us-east-1." (botocore raises botocore.errorfactory.UnsupportedCommandException out of client.py _make_api_call, i.e. a modelled error body, not a transport failure). In that diverging message "<Operation> command is only supported in <Region>." is the fixed text, with the operation name taken from the request's routing key and the Region being the service's one configured primary Region; it carries no per-run values, so the divergence is not the wording but that this error class is produced at all for a caller the endpoint is otherwise serving. The refusal is pre-dispatch and pre-validation, so nothing of the request is read. The split is the SigV4 credential scope and nothing else: on the very same socket, the InitiateLayerUpload that opened the upload microseconds earlier on the same client was answered 200, and every control-plane call of the same check (CreateRepository, DescribeRepositories, DeleteRepository, BatchDeleteImage, …) is served; only this one action is gated off. Checks that pin `ctx.client("ecr-public", region="us-east-1")` pass, which is the same Region-string dependence the reopened issue describes.

Why: a client relying on AWS's behavior cannot push an image to ECR Public at all. UnsupportedCommandException is a terminal client-side 400, so SDK and docker-push retry policies do not retry it; a push that has already opened an upload is abandoned mid-flight with an in-flight upload left behind, and the caller is told the action is unavailable in its Region while the surrounding calls of the same push succeed. Correctness is made to depend on the client's configured `region_name` rather than on the request, even though the emulator serves one local endpoint for all Regions. Every guarantee downstream of a layer upload becomes unreachable and unverifiable in one stroke: the part-ordering rule (InvalidLayerPartException with lastValidByteReceived), the unknown-upload rule (UploadNotFoundException), CompleteLayerUpload's digest-mismatch and empty-digest-list refusals, PutImage's duplicate/invalid-manifest/unuploaded-layer refusals and tag-move behavior, BatchCheckLayerAvailability's AVAILABLE/layerSize reporting, DescribeImages, force-delete of a non-empty repository, registry-alias normalization on the data plane, and the private-ECR-only member omissions.

Fix: the Region admission in front of the dispatch — services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/service/region_gate.rs (`RegionAdmitted::run` -> `refusal_for_region`) and the predicates it consults in services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs (`performed_only_in_the_api_region` / `performs_in_region` / `unsupported_for_region` / `unsupported_in_region`, over `REGION_SCOPED_OPERATIONS`, `ENDPOINT_REGIONS` and `API_REGION`). UploadLayerPart must be served for the Region the emulator serves this caller's InitiateLayerUpload and CompleteLayerUpload on, and a served request must reach the model's input validation, the IAM decision and the UploadLayerPart handler so the part is appended and lastByteReceived is reported, with the part-ordering and unknown-upload refusals reachable. Both directions must hold at once before this is closed — a caller signed for a Region that genuinely does not perform the action must still be answered HTTP 400 / UnsupportedCommandException with "UploadLayerPart command is only supported in us-east-1." — which is the invariant the seven previous rounds of this gate each broke in one direction or the other. Open issue 20261229T161840Z-ecr-public-uploadlayerpart-resolves-the-repository-before-the.md does NOT cover this: it asks only that the Region refusal be evaluated AHEAD of repository resolution; it does not license refusing the Region that serves the rest of this caller's push, and satisfying it must not keep that Region refused. Open issue 20261029T104628Z-ecr-public-putregistrycatalogdata-still-refuses-the-suite-s.md covers the same gate on PutRegistryCatalogData only.

Traces: the 17 check ids above; representative examples are ecr-public.image-push-lifecycle (error, dies on the first UploadLayerPart of the push), ecr-public.upload-layer-part-offset-gap-rejected (error, never reaches the InvalidLayerPartException it asserts) and ecr-public.upload-layer-part-unknown-upload-id-rejected (error, never reaches UploadNotFoundException).

## Evidence
Suite: simparity-behavioral-aws-v1. Overall 112/140 (80.0%); mismatched 10, errored 18, skipped 0, unloadable 0. Per-service: ecr-public 112/139 (81%) with 27 failures, ecr-public__iam 0/1. The emulator IS serving — 112 checks pass and the control plane answers 200/400 normally on the same clients — so this is not a bootstrap gap. Of the 27 ecr-public failures, 2 are marked ALREADY FILED (unimplemented AssociateRepositories, SetPremiumRepositoryPolicy), 6 are marked OWNED by open issues, and the remaining 17 errored checks all fail with the identical tail below; the single ecr-public__iam failure is OWNED and excluded.

Actual — the identical tail on all 17 errored checks:
  File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.UnsupportedCommandException: An error occurred (UnsupportedCommandException) when calling the UploadLayerPart operation: UploadLayerPart command is only supported in us-east-1.

That is a parsed modelled awsJson1_1 error body (HTTP 400, Error.Code "UnsupportedCommandException"), not a connection or transport failure.

Expected (AWS / the recordings), for the blob-upload helper every one of these checks runs on its default-region client:
    upload_id = ecr.initiate_layer_upload(repositoryName=name)["uploadId"]          # served 200 by the emulator
    ecr.upload_layer_part(repositoryName=name, uploadId=upload_id,
                          partFirstByte=0, partLastByte=len(data) - 1,
                          layerPartBlob=data)                                       # AWS: 200
    ecr.complete_layer_upload(repositoryName=name, uploadId=upload_id,
                              layerDigests=[digest])
  Expected UploadLayerPart response: HTTP 200 with registryId, repositoryName, repositoryType, uploadId and lastByteReceived == partLastByte.
  Actual: HTTP 400 UnsupportedCommandException, "UploadLayerPart command is only supported in us-east-1."

The refusal is decided by the client's SigV4 credential scope alone, on one shared socket:
  - FAILING checks use the harness default: `ecr = ctx.client("ecr-public")` (no region override). Their CreateRepository / InitiateLayerUpload / DescribeRepositories / DeleteRepository calls on that client are all SERVED; only UploadLayerPart is refused.
  - PASSING checks pin the Region and say so in their own source:
        def _ecr_public(ctx):
            """ECR Public is a us-east-1-ONLY API ... The region is pinned through
            `ctx.client(..., region=)` so an emulator run still reaches the emulator's
            endpoint (only `region_name` changes) ..."""
            return ctx.client("ecr-public", region="us-east-1")
  Both clients address the SAME emulator endpoint; only `region_name` differs.

Refusals the blocked checks assert and that are now unreachable (each would require UploadLayerPart to be served first):
  - ecr-public.upload-layer-part-offset-gap-rejected: a second part whose partFirstByte leaves a gap must be answered InvalidLayerPartException carrying registryId, repositoryName, uploadId and lastValidByteReceived — fixed text "First byte of the layer part is <partFirstByte> instead of <expected first byte>", both values taken from the request and the upload's ledger.
  - ecr-public.upload-layer-part-unknown-upload-id-rejected: a well-formed uploadId this repository never had must be answered UploadNotFoundException, "The upload with id '<uploadId>' in the repository with name '<repositoryName>' in registry with id '<registryId>' does not exist" — the quoted values come from the request and the registry, the rest is fixed text.
  - ecr-public.complete-layer-upload-digest-mismatch-rejected / -empty / -not-found, ecr-public.put-image-* , ecr-public.batch-check-layer-availability, ecr-public.batch-delete-image-partial-failure, ecr-public.describe-images-not-found, ecr-public.delete-repository-force / -not-empty, ecr-public.data-plane-accepts-registry-alias-and-normalizes-to-account-id, ecr-public.response-shapes-omit-private-ecr-only-members, ecr-public.image-push-lifecycle: all need at least one layer in the repository, so none of them reaches its assertion.

Emulator code the refusal comes from (file/line citations):
  services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/service/region_gate.rs:74-118 — `RegionAdmitted::run` wraps the whole routing table and refuses before dispatch.
  .../src/service/region_gate.rs:124-133 — `refusal_for_region` builds Refused{code: "UnsupportedCommandException", message}.
  .../src/state.rs:125 — `pub const ENDPOINT_REGIONS: &[&str] = &["us-east-1", "us-west-2"];`
  .../src/state.rs:130 — `pub const API_REGION: &str = ENDPOINT_REGIONS[0];`
  .../src/state.rs:147 — `pub const REGION_SCOPED_OPERATIONS: &[&str] = &["PutRegistryCatalogData", "UploadLayerPart"];`  <- the residue of the reopened fix
  .../src/state.rs:152-176 — `performed_only_in_the_api_region` / `performs_in_region`: an operation in REGION_SCOPED_OPERATIONS is served ONLY when the credential scope is literally API_REGION.
  .../src/state.rs:183-217 — `unsupported_for_region` formats "{operation} command is only supported in {API_REGION}."; `unsupported_in_region` reads the Region from `emulator_server::sigv4_credential_scope`.
  .../src/ops/upload_layer_part.rs:190-192 — the handler documents that the Region was "admitted at the front door", confirming the refusal never reaches it.

Smithy model consulted: services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json
  UploadLayerPart input: repositoryName (@required, @length 2..205, @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$), uploadId (@required, @pattern ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$), partFirstByte / partLastByte (PartSize, @required, @range min 0), layerPartBlob (@required, @length 0..20971520), registryId (RegistryIdOrAlias, @length 2..50), repositoryType (RepositoryType: FREE|PREMIUM).
  UploadLayerPart output: registryId, repositoryName, repositoryType, uploadId, lastByteReceived.
  UploadLayerPart errors: InvalidLayerPartException, InvalidParameterException, LimitExceededException, RegistryNotFoundException, RepositoryNotFoundException, UploadNotFoundException (client/400), ServerException (server/500), UnsupportedCommandException (client/400, "The action isn't supported in this Region.").
  The model declares no mapping from Region to operation, so which Region performs UploadLayerPart is recorded behavior only.

## Steps to Reproduce
1. git_clone() the repo, then run_behavioral_suite() to build and boot the emulator.
2. Build a boto3/botocore 'ecr-public' client against the emulator endpoint using the harness's DEFAULT signing Region — exactly what the 17 failing checks do: `ecr = ctx.client("ecr-public")`, with NO region override.
3. On that client, create a repository and open a layer upload. Observe both are SERVED (HTTP 200):
     name = "sim2real-behav-ecrpub-repro"
     ecr.create_repository(repositoryName=name)
     upload_id = ecr.initiate_layer_upload(repositoryName=name)["uploadId"]
4. On the SAME client, upload the first part of the layer:
     data = b"layer-bytes"
     ecr.upload_layer_part(repositoryName=name, uploadId=upload_id,
                           partFirstByte=0, partLastByte=len(data) - 1,
                           layerPartBlob=data)
   Expected: HTTP 200 with lastByteReceived == len(data) - 1, plus registryId, repositoryName, repositoryType and uploadId echoed.
   Actual:   HTTP 400, Error.Code = "UnsupportedCommandException", Error.Message = "UploadLayerPart command is only supported in us-east-1."
5. Confirm the split is the signing Region and nothing else: repeat step 4 against the SAME emulator endpoint with a client built as ctx.client("ecr-public", region="us-east-1") — it is served. Only the SigV4 credential scope differs between the two clients, and step 3's InitiateLayerUpload was served on the refused one.
6. Once step 4 is served again, confirm the behavior the blocked checks assert is reachable on the default-region client:
   a. complete_layer_upload(repositoryName=name, uploadId=upload_id, layerDigests=["sha256:" + sha256(data).hexdigest()]) succeeds, and a mismatched digest is refused.
   b. A second upload whose first part declares partFirstByte != 0, or a later part that leaves a gap, is refused InvalidLayerPartException with "First byte of the layer part is <partFirstByte> instead of <expected first byte>" and carries lastValidByteReceived.
   c. upload_layer_part naming a well-formed but never-issued uploadId is refused UploadNotFoundException with "The upload with id '<uploadId>' in the repository with name '<repositoryName>' in registry with id '<registryId>' does not exist".
   d. put_image over the completed layer succeeds, and batch_check_layer_availability reports the layer AVAILABLE with layerSize == len(data).
7. Regression guard for the eighth round of this one gate: a client whose SigV4 credential scope names a Region that genuinely does not perform the action must STILL be refused HTTP 400 / UnsupportedCommandException with "UploadLayerPart command is only supported in us-east-1.", and that refusal must be emitted BEFORE repository resolution (open issue 20261229T161840Z). Both directions — the served Region and the refused Region — must hold at once before this is closed.
8. Replay to confirm: the 17 check ids in trace_ids.
