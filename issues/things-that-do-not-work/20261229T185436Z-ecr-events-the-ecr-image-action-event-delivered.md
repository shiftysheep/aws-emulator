Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__events.ecr-image-push-event-reaches-the-rule-queue-with-the-digest-and-tag
Issue-Key: ecr__events.ecr-image-push-event-reaches-the-rule-queue-with-the-digest-and-tag|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecr__events: the 'ECR Image Action' event delivered to an EventBridge rule target omits manifest-media-type and artifact-media-type from its detail

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Cause 1 of 1: the ECR image-push event that reaches an EventBridge rule's target carries an incomplete detail.
AWS: a PutImage push publishes an event on the default bus with source "aws.ecr" and detail-type "ECR Image Action" whose detail contains result, action-type, repository-name, image-digest, image-tag AND the two media-type fields of the pushed artifact: manifest-media-type (for a Docker v2 schema-2 push, "application/vnd.docker.distribution.manifest.v2+json") and artifact-media-type (the manifest's config mediaType, here "application/vnd.docker.container.image.v1+json"). Recorded behavior only — the event payload is not in the Smithy model; the fixed parts are the member names and the detail-type, while repository-name, image-digest, image-tag and the two media types are values taken from the request and the stored manifest.
Emulator: the delivered detail is {'result': 'SUCCESS', 'repository-name': ..., 'image-digest': ..., 'action-type': 'PUSH', 'image-tag': ...} — manifest-media-type and artifact-media-type are absent.
Why: EventBridge rules that filter image pushes by artifact type (for example matching only OCI vs Docker manifests, or only image configs rather than attestations/SBOM artifacts) never match, and consumers that read the media types off the event to decide how to pull the pushed object get nothing.
Fix: the ECR event publisher's 'ECR Image Action' detail construction, which must populate manifest-media-type from the image's stored manifest media type and artifact-media-type from the manifest's config mediaType.
Note: the open issue 20261229T143005Z-ecr-events-stepfunctions-ecr-the-ecr-image-action-event-published-on.md describes the same omission for the ecr__events__stepfunctions check; it does not carry this check's replay key, so this check is filed here and the two should be closed together.
Traces: ecr__events.ecr-image-push-event-reaches-the-rule-queue-with-the-digest-and-tag.

## Evidence
Expected detail: {'result': 'SUCCESS', 'repository-name': '<repo>', 'image-digest': 'sha256:<hex>', 'action-type': 'PUSH', 'image-tag': 'push-0', 'manifest-media-type': 'application/vnd.docker.distribution.manifest.v2+json', 'artifact-media-type': 'application/vnd.docker.container.image.v1+json'}
Actual detail (phase 3/3 far_end): {'result': 'SUCCESS', 'repository-name': '<repo>', 'image-digest': 'sha256:<hex>', 'action-type': 'PUSH', 'image-tag': 'push-0'} — both media-type members missing.

## Steps to Reproduce
1. Boot the emulator; create an ECR repository (imageTagMutability=IMMUTABLE).
2. Create an EventBridge rule on the default bus matching source 'aws.ecr' / detail-type 'ECR Image Action' with an SQS queue target (and the queue policy allowing events).
3. Upload the config and layer blobs and PutImage a Docker v2 schema-2 manifest under a new tag.
4. Receive the message from the queue and read the event's detail: manifest-media-type and artifact-media-type are absent.
5. Or replay ecr__events.ecr-image-push-event-reaches-the-rule-queue-with-the-digest-and-tag.
