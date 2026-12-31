Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public.response-shapes-omit-private-ecr-only-members
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public.response-shapes-omit-private-ecr-only-members|_assert_closed#14|AssertionError|assert not extra, (
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# ECR Public: DescribeImages stamps repositoryType on every ImageDetail, adding a member the ECR Public ImageDetail response shape does not carry for a free repository's image

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
Cause 1 of 1: DescribeImages reports an ImageDetail member (`repositoryType`) that an ECR Public image detail does not carry, so the response shape is a strict superset of the one the service answers.

AWS: The ECR Public API reference for ImageDetail (https://docs.aws.amazon.com/AmazonECRPublic/latest/APIReference/API_ImageDetail.html) documents the image detail an ECR Public DescribeImages answers as exactly {registryId, repositoryName, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType}; the recorded behavior the check replays shows a FREE repository's freshly pushed image answered with that member set and NO `repositoryType`. The checked-in Smithy model of this service (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json, shape com.amazonaws.ecrpublic#ImageDetail) does declare `repositoryType` (target RepositoryType, "The type of the repository.") alongside the premium-tier members `subjectManifestDigest`, `imageStatus` and `scheduledDeletionAt`, and DescribeImages's own input member `repositoryType` is documented "If you don't specify a type, Amazon ECR uses FREE." Hypothesis: the member is a premium-tier projection that the service populates only for an image of a repository whose tier it describes, and never for a plain free public repository described without a `repositoryType` — the model declaring a member does not mean the service emits it on every answer. The remaining premium-tier members are already handled this way by the emulator (they are omitted unless the state says otherwise); `repositoryType` is the one that is stamped unconditionally.

Emulator: every entry of DescribeImages.imageDetails carries `repositoryType`, including an image just pushed into a FREE repository created by CreateRepository and described with no `repositoryType` in the request. Replay output: `DescribeImages.imageDetails[0] carries unmodeled member(s) ['repositoryType']; the model allows exactly ['artifactMediaType', 'imageDigest', 'imageManifestMediaType', 'imagePushedAt', 'imageSizeInBytes', 'imageTags', 'registryId', 'repositoryName']`. The call itself is HTTP 200 with no error code — this is purely an over-populated success body.

Why: a client that validates the response against the published ECR Public ImageDetail shape, or that round-trips image details through a strict/closed deserializer or a schema-validating SDK or proxy, accepts the emulator's answer and then fails or mis-parses against real ECR Public (or the reverse: code written against the emulator learns to key off a field real ECR Public does not send for a free repository, e.g. branching on `detail['repositoryType'] == 'FREE'`, and gets a KeyError in production). It also advertises the premium-repository tier distinction on registries that have none.

Fix: the ImageDetail projection in this service's state, which builds the member unconditionally; it should state `repositoryType` only where the service does (no member for an ordinary free public repository described without a tier selection), the same way the sibling premium-tier members are already left absent. Note the failing check aborts at this first assertion, so the later closure assertions in the same check — on DescribeImageTags.imageTagDetails[0] (ImageTagDetail = {imageTag, createdAt, imageDetail}) and on ImageTagDetail.imageDetail (ReferencedImageDetail = {imageDigest, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType}, notably NO imageTags and NO repositoryName) — were never reached and may hide further over-population of the same kind; re-replay the check after the fix rather than assuming it is the only one.

Not covered by any open issue: the open ecr-public issues concern PutRegistryCatalogData (20261029T104628Z), the @pattern InvalidParameterException wording (20261029T173115Z), the AssociateRepositories / SetPremiumRepositoryPolicy stubs (20261217T063533Z), the published registry authority / repositoryUri host (20261218T130130Z, 20261224T162420Z, 20261225T014942Z), nextToken refusal wording (20261230T021621Z) and the UploadLayerPart Region gate (20261230T220805Z) — none of them touch the ImageDetail member set.

Traces: ecr-public.response-shapes-omit-private-ecr-only-members.

## Evidence
Check ecr-public.response-shapes-omit-private-ecr-only-members, [mismatch]:

  AssertionError: DescribeImages.imageDetails[0] carries unmodeled member(s) ['repositoryType']; the model allows exactly ['artifactMediaType', 'imageDigest', 'imageManifestMediaType', 'imagePushedAt', 'imageSizeInBytes', 'imageTags', 'registryId', 'repositoryName']

Expected (AWS / published ECR Public ImageDetail, and the recorded answer for a FREE repository's image): imageDetails[0] key set is a subset of {registryId, repositoryName, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType}; no `repositoryType`.
Actual (emulator): that set plus `repositoryType`, present on every entry.

Status/error channel: unaffected — the call is a 200 with no error code; only the body is a superset.

Source of the unconditional member (citation, not a patch): services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs lines 1053-1079, `StoredRepository::image_detail`, which sets `repository_type: self.reported_repository_type()` on every ImageDetail it builds, while the sibling premium members (`image_status`, `scheduled_deletion_at`, `subject_manifest_digest`) are projected from stored state and left absent when unset. Consumed by services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/describe_images.rs lines 288-325 (`repository.image_detail(image)` for both the full-listing and the imageIds-selected paths).

Model reference used: smithy_query(query="shape", shape="ImageDetail", model_path="services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json") -> members registryId, repositoryName, repositoryType, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType, subjectManifestDigest, imageStatus, scheduledDeletionAt.

## Steps to Reproduce
1. CreateRepository with a fresh repositoryName (no repositoryType parameter, i.e. the default FREE tier).
2. Push a synthetic image into it: InitiateLayerUpload / UploadLayerPart / CompleteLayerUpload for a config blob and a layer blob, then PutImage with a schemaVersion-2 manifest (imageManifestMediaType application/vnd.docker.distribution.manifest.v2+json) and an imageTag.
3. Call DescribeImages(repositoryName=<name>) with no repositoryType and no imageIds.
4. Inspect the key set of imageDetails[0] (the entry whose imageDigest is the pushed manifest digest), ignoring ResponseMetadata.
   Expected: a subset of {registryId, repositoryName, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType}.
   Actual: the same keys plus 'repositoryType'.
5. Re-replay ecr-public.response-shapes-omit-private-ecr-only-members to confirm; note the check aborts at this assertion, so the DescribeImageTags / ReferencedImageDetail closure assertions further down the same check only execute once this one passes.
