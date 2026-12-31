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
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# ECR Public UploadLayerPart resolves the repository before the us-east-1 region gate, returning RepositoryNotFoundException instead of UnsupportedCommandException

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadLayerPart

## Description
Cause 1 of 1: the ecr-public UploadLayerPart handler evaluates repository existence before it evaluates the operation's region restriction, so a call made against a Region other than us-east-1 is answered with a repository-resolution error rather than the region refusal AWS returns.

AWS: ECR Public's write data-plane is served only from the us-east-1 endpoint. For a request to UploadLayerPart that does not reach the supported Region, AWS short-circuits before any registry/repository lookup and returns the modelled client error UnsupportedCommandException (Smithy: UploadLayerPart errors include UnsupportedCommandException, errorKind client, httpError 400 — alongside RepositoryNotFoundException and RegistryNotFoundException; UnsupportedCommandException is documented "The action isn't supported in this Region. Check that the action is available in the Amazon Web Services Region that you're using, and try again in a supported Region."). The recorded response is HTTP 400 with `__type` `UnsupportedCommandException` and the message `UploadLayerPart command is only supported in us-east-1.` The fixed text of that message is `<Command> command is only supported in us-east-1.`; its only variable part is the operation name taken from the request's target (`UploadLayerPart` here), and the supported Region is the constant `us-east-1` for this API. Because the gate precedes resolution, whether the named repository exists is irrelevant to the outcome.

Emulator: the step is answered HTTP 400 — the status matches — but with `__type` `RepositoryNotFoundException` and the message `The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'` (the recorded run filled that template with the generated probe repository name and the account id; the names/ids themselves are per-run values, not requirements). That is the body the handler produces after it has already attempted repository resolution, which proves the region restriction is never consulted on this path. Both recorded steps of the fixture (task#2 and task#4) diverge identically.

Why: a client calling ECR Public outside us-east-1 is told the repository does not exist instead of that it is talking to the wrong endpoint. SDK and tooling retry/branch logic distinguishes these: UnsupportedCommandException steers a caller to re-target the us-east-1 endpoint, while RepositoryNotFoundException reads as a missing resource and drives a create-repository or abort path. Push tooling and any code that treats "not found" as "provision it" will loop or create resources it does not need, and nothing surfaces the real cause (the endpoint Region).

Fix: the ecr-public UploadLayerPart handler's request-validation stage. The region check belongs ahead of registry/repository resolution so the refusal is emitted before the state lookup runs, and the error serializer must emit `UnsupportedCommandException` with the `<Command> command is only supported in us-east-1.` message. The same ordering should be applied to the other ECR Public write/proxy operations that carry UnsupportedCommandException in their modelled error set, since they share the gate.

Traces: fixture ecr-public-upload-layer-part-region-gate, steps task#2 and task#4 (one divergence cluster, affected_count 2).

## Evidence
Replay of fixture `ecr-public-upload-layer-part-region-gate`, step `task#2` (cluster also covers `task#4`), operation UploadLayerPart, verdict mismatch.

Expected status: 400. Actual status: 400 (status agrees; the body does not).

  $.__type:   expected 'UnsupportedCommandException', got 'RepositoryNotFoundException'
  $.message:  expected 'UploadLayerPart command is only supported in us-east-1.',
              got "The repository with name '<generated-repo-name>' does not exist in the registry with id '<account-id>'"

(The recorded actual message carried the run's generated repository name and the emulator's account id; those values are per-run and are not part of the requirement. The requirement is the error code and the region-refusal sentence.)

Model evidence (Smithy, com-amazonaws-ecrpublic-spencerfrontendservice): UploadLayerPart declares errors InvalidLayerPartException, InvalidParameterException, LimitExceededException, RegistryNotFoundException, RepositoryNotFoundException, ServerException, UnsupportedCommandException, UploadNotFoundException — all client errors at httpError 400. UnsupportedCommandException documentation: "The action isn't supported in this Region...". So both codes are modelled for this operation; the divergence is purely which one wins, i.e. the ordering of the region gate against repository resolution.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) and look at fixture `ecr-public-upload-layer-part-region-gate`.
3. Step `task#1` provisions/targets an ECR Public repository probe; step `task#2` issues an ecr-public UploadLayerPart against an endpoint Region other than us-east-1 (step `task#4` repeats the same call later in the fixture).
4. Observe the response to `task#2`: HTTP 400 with `__type` `RepositoryNotFoundException` and the "The repository with name '...' does not exist in the registry with id '...'" message.
5. Expected: HTTP 400 with `__type` `UnsupportedCommandException` and message `UploadLayerPart command is only supported in us-east-1.`, emitted before any repository lookup — so the same refusal must appear whether or not the named repository exists.
6. Re-replay `ecr-public-upload-layer-part-region-gate#task#2` and `#task#4` to confirm a fix.
