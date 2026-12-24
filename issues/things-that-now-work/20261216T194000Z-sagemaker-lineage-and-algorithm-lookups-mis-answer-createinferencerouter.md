Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.list-associations-arn-filter-length-edge-rejected sagemaker.delete-association-arn-over-256-chars-rejected sagemaker.describe-algorithm-name-length-edge sagemaker.inference-router-repeated-destination-in-one-target-rejected sagemaker.inference-router-update-replaces-every-routing-target sagemaker.image-version-create-delete-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.list-associations-arn-filter-length-edge-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: sagemaker|DeleteAssociation|ResourceNotFound
Issue-Key: sagemaker.describe-algorithm-name-length-edge|run#14|AssertionError|assert msg.startswith("1 validation error detected: Value '") and msg.endswith(
Issue-Key: sagemaker.inference-router-repeated-destination-in-one-target-rejected|run#10|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code!r}"
Issue-Key: sagemaker.inference-router-update-replaces-every-routing-target|_create_model#8|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Key: sagemaker.image-version-create-delete-lifecycle|_push_minimal_base_image#7|AssertionError|assert m_status == 201, f"manifest PUT was refused: {m_status!r} {m_body[:300]!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# SageMaker lineage and algorithm lookups mis-answer, CreateInferenceRouter is NotImplemented, and the ECR registry refuses manifest PUT (5 net-new causes)

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAssociations

## Description
Five independent defects, each grounded in its own failing check. Each cause must be closed separately.

Cause 1 of 5: ListAssociations answers 200 with an empty list for an ARN filter naming no entity.
AWS: the SourceArn / DestinationArn filters are resolved, not merely matched. A well-formed ARN under the 256-character limit that names no lineage entity is refused with HTTP 400, error code ResourceNotFound and the message `Resource '<arn>' does not exist.` — fixed text `Resource '` ... `' does not exist.` with the ARN taken verbatim from the request. The one-character-longer neighbour is refused earlier, by length: ValidationException `1 validation error detected: Value '<arn>' at 'sourceArn' failed to satisfy constraint: Member must have length less than or equal to 256` (and 'destinationArn' for the other member). The filter on the ARN of a context that DOES exist and has no edges answers 200 with AssociationSummaries == []. Smithy: ListAssociations.SourceArn/DestinationArn -> AssociationEntityArn, @length max 256, pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:(experiment|experiment-trial-component|artifact|action|context)/; the only modeled error is ResourceNotFound.
Emulator: the 257-character refusal is already correct, but the 256-character ARN naming no entity answers HTTP 200 with {'AssociationSummaries': []} — indistinguishable from 'the entity exists and has no edges'.
Why: a client cannot tell a typo'd or deleted lineage entity from one with no associations; absence-checking logic reads a nonexistent ARN as an empty, healthy graph.
Fix: the ListAssociations handler — resolve each ARN filter against lineage state and refuse with ResourceNotFound before projecting results.
Traces: sagemaker.list-associations-arn-filter-length-edge-rejected.

Cause 2 of 5: DeleteAssociation refuses an association that was never added.
AWS: DeleteAssociation with two well-formed ARNs of exactly 256 characters passes validation and SUCCEEDS with HTTP 200, echoing SourceArn and DestinationArn as sent, even though no such association exists. (The 257-character neighbour is refused with ValidationException `1 validation error detected: Value '<arn>' at 'sourceArn' failed to satisfy constraint: Member must have length less than or equal to 256`, and likewise 'destinationArn'.) Smithy: DeleteAssociation.SourceArn/DestinationArn -> AssociationEntityArn @length max 256; DeleteAssociationResponse echoes both members; ResourceNotFound is modeled but, per the recording, is not raised for an absent edge between validated ARNs.
Emulator: answers HTTP 400 ResourceNotFound with `Could not find an association from "<sourceArn>" to "<destinationArn>".`
Why: a client's idempotent teardown (delete the edge, ignore the result) fails against the emulator where AWS returns success, and the echoed ARNs the caller reads back are missing.
Fix: the DeleteAssociation handler — make the delete of an absent edge a success that echoes the validated input ARNs.
Traces: sagemaker.delete-association-arn-over-256-chars-rejected.

Cause 3 of 5: DescribeAlgorithm skips the algorithmArn pattern check and falls through to the lookup.
AWS: AlgorithmName accepts either a bare name or an ARN (Smithy: ArnOrName, @length 1..170, pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-]*\/)?([a-zA-Z0-9]([a-zA-Z0-9-]){0,62})(?<!-)$). A value past 170 characters is refused with ValidationException `1 validation error detected: Value '<value>' at 'algorithmName' failed to satisfy constraint: Member must have length less than or equal to 170`. A value of exactly 170 characters that clears the length rule but is not a valid algorithm ARN is then refused by the ARN rule: ValidationException `1 validation error detected: Value '<value>' at 'algorithmArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:algorithm/[\S]{1,2048}$` — fixed text with the rejected value from the request and the pattern from the model (AlgorithmArn). Only a well-formed algorithm ARN reaches the lookup, which answers ValidationException `Algorithm <arn> does not exist.`
Emulator: the length rule is enforced, but the 170-character non-algorithm ARN is passed straight to the lookup, which answers the not-found message instead — recorded: `Algorithm arn:aws:sagemaker:us-west-2:000000000000:algorithm/<name> does not exist.` Note the emulator also rewrites the resource-type segment of the value it quotes rather than echoing what was sent.
Why: a client gets 'does not exist' for a malformed ARN and will retry or create instead of fixing the input; the two refusal classes are indistinguishable.
Fix: the DescribeAlgorithm handler's input validation — apply the algorithmArn pattern to an ARN-shaped AlgorithmName before the state lookup, and echo the value as sent.
Traces: sagemaker.describe-algorithm-name-length-edge.

Cause 4 of 5: CreateInferenceRouter answers NotImplemented.
AWS: CreateInferenceRouter validates RoutingTargets before creating anything. A routing target whose Destinations list the same ResourceArn twice is refused with HTTP 400, ValidationException and the message `Routing target <targetName> lists the destination <resourceArn> more than once. Each destination may appear at most once within a routing target.` — fixed text `Routing target ` ... ` lists the destination ` ... ` more than once. Each destination may appear at most once within a routing target.`, with the target name and the repeated destination ARN taken from the request. Nothing is created: DescribeInferenceRouter answers ResourceNotFound. The same request listing the destination once returns an InferenceRouterArn matching ^arn:aws[a-z-]*:sagemaker:<region>:<account>:inference-router/<name>$ (Smithy: CreateInferenceRouter.RoutingTargets required, @length 1..20; errors ConflictException / ResourceAlreadyExists / ResourceLimitExceeded).
Emulator: the call is refused with error code `NotImplemented`, so neither the duplicate-destination rule nor the happy path exists. A separate already-filed issue covers the unimplemented `CreateInferenceRouter` scaffold stub (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_inference_router.rs); these two checks were NOT marked as blocked by it, so they are recorded here — closing the stub issue does not by itself satisfy the duplicate-destination refusal wording graded by sagemaker.inference-router-repeated-destination-in-one-target-rejected.
Why: the whole inference-router surface is unreachable; a client gets NotImplemented where AWS returns either a precise ValidationException or a created router.
Fix: implement the CreateInferenceRouter handler and its RoutingTargets validation (duplicate destinations within one target), plus the DescribeInferenceRouter projection the checks read back.
Traces: sagemaker.inference-router-repeated-destination-in-one-target-rejected (NotImplemented from CreateInferenceRouter), sagemaker.inference-router-update-replaces-every-routing-target (times out at 60 s before completing the create/update/delete sequence on the same unimplemented surface).

Cause 5 of 5: the emulator's ECR Docker-registry endpoint refuses a manifest PUT with 405.
AWS: pushing an image to ECR over the Docker Registry HTTP API V2 ends with `PUT /v2/<repository>/manifests/<reference>` carrying the manifest body and Content-Type application/vnd.docker.distribution.manifest.v2+json; the registry answers HTTP 201 Created with the Docker-Content-Digest header. SageMaker's CreateImageVersion then resolves that pushed base image. Recorded behavior only for the registry status (it is the Docker registry protocol, not the Smithy model).
Emulator: the manifest PUT is answered with HTTP 405 and body `{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}`, so no image can be pushed over the registry endpoint and the CreateImage/CreateImageVersion lifecycle cannot even start. (The control-plane ecr:PutImage API does work — only the registry data plane is missing this verb.)
Why: any client that pushes with docker/podman or the registry API directly — the normal way to produce a SageMaker custom image — cannot push at all, and every downstream image-version flow is unreachable.
Fix: the ECR registry data-plane handler — implement PUT /v2/<name>/manifests/<reference>, returning 201 with Docker-Content-Digest and registering the manifest against the already-uploaded layers.
Traces: sagemaker.image-version-create-delete-lifecycle.

## Evidence
Cause 1 — sagemaker.list-associations-arn-filter-length-edge-rejected:
  expected: code == 'ResourceNotFound', message starting "Resource 'arn:" and ending "' does not exist."
  actual:   AssertionError: expected a refusal, but the call succeeded: {'AssociationSummaries': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  (the 257-character ValidationException in the same check is already correct)

Cause 2 — sagemaker.delete-association-arn-over-256-chars-rejected:
  expected: HTTP 200 echoing {'SourceArn': <256-char artifact ARN>, 'DestinationArn': <256-char context ARN>}
  actual:   botocore.errorfactory.ResourceNotFound: An error occurred (ResourceNotFound) when calling the DeleteAssociation operation: Could not find an association from "arn:aws:sagemaker:us-west-2:000000000000:artifact/..." to "arn:aws:sagemaker:us-west-2:000000000000:context/...".

Cause 3 — sagemaker.describe-algorithm-name-length-edge:
  expected: ValidationException, message "1 validation error detected: Value '<170-char value>' at 'algorithmArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\\-]*:sagemaker:[a-z0-9\\-]{9,16}:[0-9]{12}:algorithm/[\\S]{1,2048}$"
  actual:   AssertionError: at the maximum length the value was refused with 'Algorithm arn:aws:sagemaker:us-west-2:000000000000:algorithm/sim2real-behav-algo-8dfb082e5311 does not exist.', not by the ARN rule

Cause 4 — sagemaker.inference-router-repeated-destination-in-one-target-rejected:
  expected: ValidationException, 'Routing target scorer lists the destination <arn> more than once. Each destination may appear at most once within a routing target.'
  actual:   AssertionError: expected ValidationException, got 'NotImplemented'
  sagemaker.inference-router-update-replaces-every-routing-target: Check timed out after 60.0s

Cause 5 — sagemaker.image-version-create-delete-lifecycle:
  expected: manifest PUT answered 201 Created
  actual:   AssertionError: manifest PUT was refused: 405 b'{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}'

(ARNs, names and digests above are per-run values from one recording; statuses, error codes and message templates are the requirement.)

## Steps to Reproduce
Cause 1: sagemaker:CreateContext(ContextName=N, ContextType='DatasetVersion', Source={'SourceUri':'dataset-revision-1'}); take its ContextArn and build a same-prefix ARN padded to exactly 256 characters that names nothing. ListAssociations(SourceArn=<that ARN>) — expect ResourceNotFound "Resource '<arn>' does not exist."; the emulator answers 200 {'AssociationSummaries': []}. Repeat with DestinationArn. The 257-character neighbour already refuses correctly.

Cause 2: build an artifact ARN and a context ARN of exactly 256 characters that name nothing, then DeleteAssociation(SourceArn=<artifact>, DestinationArn=<context>). Expect HTTP 200 echoing both ARNs; the emulator raises ResourceNotFound.

Cause 3: DescribeAlgorithm(AlgorithmName='arn:aws:sagemaker:<region>:<account>:' + 'a'*k + '/' + <name>) sized to exactly 170 characters. Expect ValidationException naming 'algorithmArn' and the AlgorithmArn regex; the emulator answers 'Algorithm <arn> does not exist.'. The 171-character variant already refuses on length, and a well-formed ':algorithm/<name>' ARN correctly reaches the not-found lookup.

Cause 4: CreateInferenceRouter(InferenceRouterName=R, RoutingTargets=[{'Name':'scorer','Destinations':[{'ResourceArn':D},{'ResourceArn':D}]}]). Expect the duplicate-destination ValidationException and DescribeInferenceRouter -> ResourceNotFound; the emulator answers error code NotImplemented. Then CreateInferenceRouter with D listed once must return an inference-router ARN.

Cause 5: ecr:CreateRepository, upload a config blob and a layer blob, then PUT /v2/<repository>/manifests/v1 against the emulator's ECR registry endpoint with Content-Type application/vnd.docker.distribution.manifest.v2+json. Expect 201 Created; the emulator answers 405 with {"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}.
