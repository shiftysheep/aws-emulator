Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-public-upload-layer-part-region-gate
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-public-upload-layer-part-region-gate
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|UploadLayerPart|4xx->4xx|$.__type
Issue-Key: ecr-public|UploadLayerPart|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# ECR Public: UploadLayerPart skips the Region gate and answers RepositoryNotFoundException instead of UnsupportedCommandException outside us-east-1

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadLayerPart

## Description
Cause 1 of 1: UploadLayerPart does not apply the ecr-public Region gate at all. A caller whose SigV4 credential scope names a Region that does not serve the action is run straight through to repository resolution, so the request is answered with the repository-lookup error for the name it carries instead of the modelled Region refusal. (fixture ecr-public-upload-layer-part-region-gate, steps task#2 and task#4 — the same wrong answer on both legs of the gate fixture.)

AWS: ecr-public's public-registry data plane is served only from the single supporting Region; every bound operation, UploadLayerPart included, models UnsupportedCommandException for a caller outside it. Smithy (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): UploadLayerPart errors = InvalidLayerPartException, InvalidParameterException, LimitExceededException, RegistryNotFoundException, RepositoryNotFoundException, ServerException, UnsupportedCommandException, UploadNotFoundException (all client/httpError 400 except ServerException/500). UnsupportedCommandException doc: "The action isn't supported in this Region. Check that the action is available in the Amazon Web Services Region that you're using, and try again in a supported Region." RepositoryNotFoundException doc: "The specified repository can't be found. Check the spelling of the specified repository and ensure that you're performing operations on the correct registry." The Region check is an endpoint-level precondition and is therefore decided BEFORE any registry/repository/upload lookup: an out-of-Region UploadLayerPart is refused whether or not the named repository exists. Recorded response for that refusal: HTTP 400, __type "UnsupportedCommandException", message "UploadLayerPart command is only supported in us-east-1." — fixed text is "<Operation> command is only supported in us-east-1.", with the operation name taken from the request; the string carries no per-run value.

Emulator: the step is answered HTTP 400 with __type "RepositoryNotFoundException" and message "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'" (the repository name is the one from the request and the registry id is the emulator's account id — both substituted values, the rest fixed text). The status matches only incidentally: both error classes default to httpError 400. The Region refusal is never produced, which shows the gate is not evaluated on this operation; what the caller sees is whatever the repository lookup decides, so the same out-of-Region request against an EXISTING repository would be served outright rather than refused.

Why: a client relying on AWS's behavior mis-diagnoses an unsupported-Region condition as a missing repository. UnsupportedCommandException tells the caller to retarget its endpoint; RepositoryNotFoundException tells it the repository is absent, so push tooling reacts by calling CreateRepository and retrying the layer upload in a loop that can never succeed, and error handling that branches on the error code takes the wrong arm. Conversely, because the gate is absent rather than merely late, an out-of-Region caller with an existing repository gets a successful layer-part upload the real service would refuse, so the emulator cannot be used to verify Region-scoping behavior of the image-push path at all.

Fix: the UploadLayerPart handler in the ecr-public service crate (services/service-com-amazonaws-ecrpublic-spencerfrontendservice) must consult the same Region/support gate the other ecr-public operations use, and must evaluate it as the first precondition — before registry, repository and upload resolution — returning HTTP 400 / UnsupportedCommandException with AWS's message template for the operation. Note the opposite-direction open issue 20261029T104628Z-ecr-public-putregistrycatalogdata-still-refuses-the-suite-s.md, where that same gate over-fires on PutRegistryCatalogData for a caller the emulator IS serving; it does not cover UploadLayerPart. Both directions must hold at once: the served Region stays served, and the non-serving Region is refused with the Region error rather than a lookup error.

Traces: ecr-public-upload-layer-part-region-gate#task#2 (representative) and ecr-public-upload-layer-part-region-gate#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200, 385/425 steps passed). Divergence cluster service=ecr-public|UploadLayerPart|status=400->400|keys=$.__type,$.message; verdict mismatch; stub_path empty and owned_by empty, so it is neither blocked by an unimplemented operation nor already owned by an open issue.

Fixture: ecr-public-upload-layer-part-region-gate
Step:    task#2 (affected: task#2, task#4; affected_count 2)
Operation: UploadLayerPart

Expected (recorded AWS response): HTTP 400
  $.__type  = "UnsupportedCommandException"
  $.message = "UploadLayerPart command is only supported in us-east-1."
    fixed text: "<Operation> command is only supported in us-east-1."
    variable part: the operation name from the request ("UploadLayerPart"); no per-run values.

Actual (emulator): HTTP 400
  $.__type  = "RepositoryNotFoundException"
  $.message = "The repository with name 'sim2real-probe-ecr-public-region-d5c139a4' does not exist in the registry with id '000000000000'"
    fixed text: "The repository with name '" ... "' does not exist in the registry with id '" ... "'"
    variable parts: the repositoryName from the request and the emulator's registry/account id; the recorded name suffix is a per-run probe value and is not part of the requirement.

Detail as reported:
  $.__type: value_mismatch (expected 'UnsupportedCommandException', got 'RepositoryNotFoundException')
  $.message: value_mismatch (expected 'UploadLayerPart command is only supported in us-east-1.', got "The repository with name '...' does not exist in the registry with id '000000000000'")

The emulator reaching repository resolution at all is the evidence that no Region precondition ran: AWS decides the Region refusal before the repository is looked up, so the repository's existence can never influence the answer to an out-of-Region UploadLayerPart.

Smithy model consulted: services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json — UploadLayerPart input {registryId -> RegistryIdOrAlias @length 2..50; repositoryName @required @length 2..205 @pattern; repositoryType; uploadId @required @pattern uuid; partFirstByte/partLastByte @required @range min 0; layerPartBlob @required @length 0..20971520}; errors include both UnsupportedCommandException (client, httpError 400, defaulted) and RepositoryNotFoundException (client, httpError 400, defaulted).

Bootstrap gate: ecr-public is served by the bootstrapped crate service-com-amazonaws-ecrpublic-spencerfrontendservice (get_bootstrap_status reports no pending services), and the step was answered with a parsed modelled error body rather than a transport failure — so this is a fidelity divergence, not a bootstrap gap.

## Steps to Reproduce
1. git_clone() the repo, then replay_wire_corpus() to build and boot the emulator and replay trace set simparity-wire-aws-v1.
2. Observe the divergence cluster for fixture ecr-public-upload-layer-part-region-gate, step task#2 (and the identically-answered task#4).
3. Manual reproduction: build an 'ecr-public' client signed for a Region that does NOT serve the action (any Region other than the one the emulator serves ecr-public on), pointed at the emulator endpoint.
4. Call UploadLayerPart with a well-formed input whose repositoryName names a repository that does NOT exist (any name matching ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$, length 2..205), a uuid-shaped uploadId, partFirstByte=0, partLastByte=len(blob)-1 and a small layerPartBlob.
   Expected: HTTP 400, __type "UnsupportedCommandException", message "UploadLayerPart command is only supported in us-east-1."
   Actual:   HTTP 400, __type "RepositoryNotFoundException", message "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'"
5. Second leg, which shows the gate is absent rather than merely ordered late: from the SAME out-of-Region client, CreateRepository (from a serving-Region client) so the repository exists, then re-issue the UploadLayerPart above. It must still be refused with UnsupportedCommandException; a 200 or any upload-specific error (UploadNotFoundException / InvalidLayerPartException) proves no Region precondition ran.
6. Regression guard: a client signed for the serving Region must remain served for UploadLayerPart (repository/upload errors still decided normally), so fixing this does not reproduce the over-firing gate tracked by 20261029T104628Z-ecr-public-putregistrycatalogdata-still-refuses-the-suite-s.md.
7. Replay to confirm: ecr-public-upload-layer-part-region-gate#task#2 and ecr-public-upload-layer-part-region-gate#task#4.
