Issue-Source: trace-sweep-divergence
Issue-Trace: api-repository-deletion-and-non-empty-error-paths
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-repository-deletion-and-non-empty-error-paths ecr-public-image-push-idempotent-replay-and-layer-reupload
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|DescribeImages|2xx->2xx|$.imageDetails[*]
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# ECR Public DescribeImages omits the modelled repositoryType member from every imageDetails entry

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (73 fixtures, 425 steps, 331 passed, score 77.9%; emulator_up=true, bootstrap_signal=false; ecr-public IS bootstrapped as service-com-amazonaws-ecrpublic-spencerfrontendservice, so this is NOT a bootstrap gap). ONE cause.

=== Cause 1 of 1: DescribeImages success body drops ImageDetail.repositoryType (fixture api-repository-deletion-and-non-empty-error-paths, step task#10) ===
AWS: Smithy DescribeImages output member imageDetails -> ImageDetailList of com.amazonaws.ecrpublic#ImageDetail. ImageDetail models the member repositoryType -> com.amazonaws.ecrpublic#RepositoryType, an enum with values FREE and PREMIUM, documented "The type of the repository." AWS populates it on every entry of a 200 DescribeImages response: FREE for a repository created by CreateRepository, PREMIUM for one created by CreatePremiumRepository. The value is derived from the repository's own recorded type in service state, not from the request.
Emulator: the response is 200 with the right entry count and every other ImageDetail member present and correct (registryId, repositoryName, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType), but repositoryType is absent from the serialized object entirely — the replay reports it as both a `missing` and an `extra` key diff on $.imageDetails[0] because the object shape differs by exactly that member.
Why: repositoryType is how a client distinguishes a free public repository from a premium (Marketplace-entitled) one when it enumerates images; an SDK deserialises it as absent/None and a caller that branches on FREE vs PREMIUM — for example to decide whether SetImageStatus / entitlement APIs apply to the image — takes the wrong branch or NPEs. It also makes DescribeImages inconsistent with DescribePremiumRepositories, which does report repository type.
Fix: the DescribeImages response serializer for ecr-public (the ImageDetail projection in that operation's handler) must emit repositoryType, reading the repository's type from the emulator's repository state rather than defaulting or omitting it. Both enum legs must be served: FREE for repositories created via CreateRepository, PREMIUM for those created via CreatePremiumRepository.
Traces: api-repository-deletion-and-non-empty-error-paths#task#10, ecr-public-image-push-idempotent-replay-and-layer-reupload#task#10.

## Evidence
Replay simparity-wire-aws-v1: steps_total 425, steps_passed 331, steps_mismatched 94, steps_errored 0, steps_blocked 0, score_pct 77.9, divergence_count 18, emulator_up true (/__admin/health 200, :39201 data listener accepts), bootstrap_signal false. This cluster carries no stub_path and no owned_by.

[mismatch] api-repository-deletion-and-non-empty-error-paths#task#10 (DescribeImages), 2 steps in cluster, divergence_key service=ecr-public|DescribeImages|status=200->200|keys=$.imageDetails[0]; expected_status 200, actual_status 200.
  detail: "$.imageDetails[0]: missing" / "$.imageDetails[0]: extra"
  expected object members: artifactMediaType, imageDigest, imageManifestMediaType, imagePushedAt (<shaped-not-asserted>), imageSizeInBytes, imageTags, registryId, repositoryName, repositoryType ('FREE')
  actual object members:   registryId, repositoryName, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType
  i.e. the sole structural difference is the absent repositoryType member; imagePushedAt is not asserted on value, so the per-run timestamp is not part of this finding.
Second cluster member: ecr-public-image-push-idempotent-replay-and-layer-reupload#task#10 — same missing member on a repository populated by an image push.

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): shape com.amazonaws.ecrpublic#ImageDetail declares member repositoryType targeting com.amazonaws.ecrpublic#RepositoryType (enum, values [FREE, PREMIUM]); DescribeImages output imageDetails -> ImageDetailList.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Replay fixture api-repository-deletion-and-non-empty-error-paths step task#10: create a repository with CreateRepository, push an image into it, then call DescribeImages for that repositoryName.
3. Assert 200 and that every element of imageDetails carries repositoryType with the value "FREE" for a CreateRepository-created repository.
4. Replay ecr-public-image-push-idempotent-replay-and-layer-reupload step task#10 and assert the same member is present.
5. Also exercise the PREMIUM leg: create a repository with CreatePremiumRepository and assert DescribeImages reports repositoryType "PREMIUM" for its images.
6. Regression guard: the other ImageDetail members (registryId, repositoryName, imageDigest, imageTags, imageSizeInBytes, imagePushedAt, imageManifestMediaType, artifactMediaType) must keep their current values, and the 331 currently passing steps must still pass.
