Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__events__stepfunctions.ecr-image-push-event-starts-a-state-machine-whose-input-is-the-event
Issue-Key: ecr__events__stepfunctions.ecr-image-push-event-starts-a-state-machine-whose-input-is-the-event|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# ecr: the 'ECR Image Action' event published on an image push omits manifest-media-type and artifact-media-type from its detail

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Cause 1 of 1: the EventBridge event ECR emits when an image is pushed carries an incomplete `detail` object.

AWS: recorded behavior only (the event payload is not in the Smithy model; ECR's PutImage models imageManifest and imageManifestMediaType inputs, and the event is documented under ECR's EventBridge events). The recorded 'ECR Image Action' detail for a successful push is {result, repository-name, image-digest, action-type, image-tag, manifest-media-type, artifact-media-type} — manifest-media-type being the pushed manifest's own media type (here application/vnd.docker.distribution.manifest.v2+json) and artifact-media-type the media type named by that manifest's config descriptor (here application/vnd.docker.container.image.v1+json). Both are taken from the manifest the caller pushed.

Emulator: the event detail that reaches the EventBridge target holds only {result, repository-name, image-digest, action-type, image-tag}; manifest-media-type and artifact-media-type are absent.

Why: rules that filter on the manifest or artifact media type (the standard way to distinguish container images from Helm charts, SBOM/attestation artifacts and OCI artifacts) never match, so the targets they gate are never invoked; and a Step Functions state machine fed the raw event cannot read `$.detail.manifest-media-type` and fails or branches wrongly.

Fix: the ECR event emitter for the image-push path (the PutImage handler's event-publication step), which must copy the pushed manifest's mediaType and its config descriptor's mediaType onto the event detail.

Traces: ecr__events__stepfunctions.ecr-image-push-event-starts-a-state-machine-whose-input-is-the-event.

## Evidence
Expected detail: {'result': 'SUCCESS', 'repository-name': '<repo>', 'image-digest': 'sha256:<digest>', 'action-type': 'PUSH', 'image-tag': 'push-0', 'manifest-media-type': 'application/vnd.docker.distribution.manifest.v2+json', 'artifact-media-type': 'application/vnd.docker.container.image.v1+json'}
Actual detail: {'result': 'SUCCESS', 'repository-name': '<repo>', 'image-digest': 'sha256:<digest>', 'action-type': 'PUSH', 'image-tag': 'push-0'}
The repository name, digest and tag are values from the request; the two missing member names and the media-type values carried by the pushed manifest are the requirement.

## Steps to Reproduce
1. CreateRepository and put an EventBridge rule on source aws.ecr / detail-type 'ECR Image Action' targeting a Step Functions state machine.
2. PutImage a Docker v2 manifest (mediaType application/vnd.docker.distribution.manifest.v2+json, config mediaType application/vnd.docker.container.image.v1+json) under tag push-0.
3. Read the execution input the rule delivered.
4. Observe detail lacks manifest-media-type and artifact-media-type.
