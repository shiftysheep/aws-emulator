Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository|_confirm_tag_pinned#66|AssertionError|assert digest == expected_digest, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: f77849ea209804cc5b2a37ef2dfa353a8fa1b725

# ecr: a MUTABLE pull-through-cache repository lets an explicit PutImage permanently re-point a cache-origin tag, instead of keeping it refreshed to the cached upstream manifest

> _Note: this issue was identified against the code base at commit `f77849ea209804cc5b2a37ef2dfa353a8fa1b725`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Cause 1 of 1: a pull-through-cache (PTC) repository with imageTagMutability=MUTABLE does not keep its cache-origin tag bound to the upstream manifest after a customer PutImage aims a different manifest at that same tag. Failing check: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository.

AWS: recorded behavior only for the tag-resolution outcome; the Smithy model does not model pull-through-cache refresh (Smithy: PutImage input imageTag -> ImageTag @length 1..300, errors ImageAlreadyExistsException / ImageTagAlreadyExistsException / InvalidParameterException; BatchGetImage carries UnableToGetUpstreamImageException, i.e. the read path for a PTC repository is modeled as resolving through the upstream). AWS documents the governing rule for the mutability side of it: "Turning on image tag immutability for repositories using a pull through cache rule will prevent Amazon ECR from updating images using the same tag." The contrapositive is the behavior under test: in a MUTABLE PTC repository that refresh mechanism stays ENABLED and wins over an explicit push. The recording shows PutImage is ACCEPTED (HTTP 200, response echoes the pushed manifest's content digest in image.imageId.imageDigest — no error code, no refusal), yet BatchGetImage for that tag keeps resolving to the digest ECR's own cache sync wrote, held stable across 45 consecutive reads over 90s. The two halves are both requirements: the write is accepted, and the read does not move.

Emulator: PutImage into the un-templated MUTABLE PTC repository is accepted (correct), but BatchGetImage then resolves the cache-origin tag to the pushed rival manifest's digest instead of the cached upstream one. The replay's freeze-detector — three independent BatchGetImage reads spaced 3s apart — failed on the first read: "tag '<upstream tag>' in '<ptc-prefix>/<upstream repo>' resolved to '<pushed rival digest>' on a freeze-detector read, expected it to still be pinned to '<cached upstream digest>'". Here the tag name, repository name and both digests are values from the request and the emulator's state; the fixed text of the assertion belongs to the check, not to an AWS message — no AWS error code or status is involved, because nothing was refused on either side. The emulator is simply treating a PTC repository's tag like an ordinary mutable tag: the last writer wins and there is no upstream refresh that re-pins it.

Note: the emulator passes the templated IMMUTABLE legs of this scenario (first explicit overwrite accepted, second refused with ImageTagAlreadyExistsException), so the defect is confined to the MUTABLE/refresh-enabled path. The open issue 20261024T014332Z-ecr-asynchronous-effects-never-occur-and-several-enforcement.md names "pull-through mirroring" among absent asynchronous effects but does not carry this check's replay key, and this check is not marked OWNED by it; it is filed here as a distinct cause and that issue is named for context only.

Why: a client that relies on a MUTABLE pull-through cache cannot distinguish an ECR-managed mirror tag from a tag it owns. On real AWS, pushing over a cache-origin tag in a MUTABLE PTC repository looks like it worked but does not durably change what consumers pull — ECR keeps refreshing the tag from upstream. Against the emulator the push sticks, so tooling that "pins" or patches a mirrored tag (or a test that asserts the mirror is authoritative) appears to succeed here and silently regresses on AWS, and conversely tooling that deliberately relies on the mirror winning gets the wrong image. It also removes the only observable difference between the MUTABLE and IMMUTABLE pull-through-cache configurations, which is the whole point of turning immutability on for a PTC repository.

Fix: belongs in the ECR image/tag state and the PutImage handler's interaction with it — specifically the pull-through-cache repository state must record which tags are cache-origin (written by the PTC sync rather than by a customer) and, while the repository is MUTABLE, keep resolving those tags to the cached upstream manifest on the read path (BatchGetImage / the registry manifest GET) even after an accepted customer PutImage; turning imageTagMutability to IMMUTABLE is what must disable that refresh and hand the tag to the customer's write.

Traces: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository (the mismatch is raised at the final twin-control leg, after the templated IMMUTABLE legs 1-4b have already passed).

## Evidence
Failing check: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository [mismatch]

Setup, as replayed: two pull-through cache rules are created against public.ecr.aws (upstreamRegistry=ecr-public), one under a prefix matching a RepositoryCreationTemplate authoring imageTagMutability=IMMUTABLE, one under an un-templated prefix. A /v2/ manifest GET for the same upstream repo:tag through each prefix makes ECR auto-create both repositories and populate the tag. DescribeRepositories confirms IMMUTABLE on the templated one and the MUTABLE default on the control. A rival manifest is then built locally in each repository (distinct digest from the cached one).

Expected (real AWS): on the un-templated MUTABLE control, PutImage(repositoryName=<ptc-prefix>/<upstream repo>, imageManifest=<rival>, imageManifestMediaType=application/vnd.docker.distribution.manifest.v2+json, imageTag=<upstream tag>) returns 200 and echoes the rival content digest, AND every subsequent BatchGetImage(imageIds=[{imageTag: <upstream tag>}]) still returns the cached upstream digest — observed stable across 45 consecutive reads / 90s on the recording.

Actual (emulator): PutImage returns 200 and echoes the rival digest (matches), but the very first freeze-detector BatchGetImage 3s later returns the rival digest:

  AssertionError: tag '3.20' in 'rct-b-<suffix>/docker/library/alpine' resolved to
  'sha256:bac0cd…f05b' (the digest just pushed) on a freeze-detector read, expected it to still be
  pinned to 'sha256:728f60…98de' (the digest ECR's own cache sync wrote)

(the prefix suffix, repository name, tag and both digests above are per-run values from the request and emulator state, not part of the requirement; the requirement is that the cache-origin tag still resolves to the cached upstream digest.)

No HTTP error code or status is involved on either side — both calls succeed on AWS and on the emulator. The divergence is purely which manifest the tag resolves to afterwards.

Corroborating model evidence: BatchGetImage is modeled with UnableToGetUpstreamImageException, i.e. the read path of a pull-through-cache repository is expected to consult the upstream; the emulator's read path consults only locally stored tag state.

## Steps to Reproduce
1. CreatePullThroughCacheRule(ecrRepositoryPrefix=<prefix>, upstreamRegistryUrl=public.ecr.aws, upstreamRegistry=ecr-public) for a prefix with NO matching RepositoryCreationTemplate, so the auto-created repository takes the ECR default imageTagMutability=MUTABLE.
2. Pull <prefix>/docker/library/alpine:3.20 through the registry /v2/ manifest endpoint so ECR auto-creates the repository and populates the tag from upstream.
3. DescribeRepositories(repositoryNames=[<prefix>/docker/library/alpine]) and confirm imageTagMutability == "MUTABLE".
4. BatchGetImage(repositoryName=<prefix>/docker/library/alpine, imageIds=[{imageTag: "3.20"}]) and record the cache-origin digest D.
5. Build a different manifest in that repository (InitiateLayerUpload / UploadLayerPart / CompleteLayerUpload for a layer and a config blob, then assemble a Docker v2 manifest) whose digest R != D.
6. PutImage(repositoryName=<prefix>/docker/library/alpine, imageManifest=<that manifest>, imageManifestMediaType=application/vnd.docker.distribution.manifest.v2+json, imageTag="3.20"). It must be ACCEPTED and echo R — the emulator does this correctly.
7. BatchGetImage for imageTag "3.20" three times, 3s apart. Real AWS returns D on every read (ECR keeps refreshing the cache-origin tag from upstream because the repository is MUTABLE). The emulator returns R on the first read.
8. Contrast with the templated prefix in the same run: there imageTagMutability=IMMUTABLE disables the refresh, the first explicit overwrite takes hold and only the second is refused with ImageTagAlreadyExistsException — the emulator already matches that leg, which is what isolates the defect to the MUTABLE refresh path.
