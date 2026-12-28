Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-put-image-identifier-patterns
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-put-image-identifier-patterns put-image-manifest-length-lower-bound create-pull-through-cache-rule-custom-role-arn-length-bound ecr-list-images-identifier-patterns delete-repository-creation-template-prefix-pattern
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|PutImage|4xx->2xx|$.__type
Issue-Key: ecr|PutImage|4xx->2xx|$.message
Issue-Key: ecr|PutImage|4xx->2xx|status
Issue-Key: ecr|ListImages|2xx->2xx|$.imageIds[*]
Issue-Key: ecr|CreatePullThroughCacheRule|4xx->2xx|$.__type
Issue-Key: ecr|CreatePullThroughCacheRule|4xx->2xx|$.message
Issue-Key: ecr|CreatePullThroughCacheRule|4xx->2xx|status
Issue-Key: ecr|ListImages|4xx->4xx|$.__type
Issue-Key: ecr|ListImages|4xx->4xx|$.message
Issue-Key: ecr|DeleteRepositoryCreationTemplate|4xx->2xx|$.__type
Issue-Key: ecr|DeleteRepositoryCreationTemplate|4xx->2xx|$.message
Issue-Key: ecr|DeleteRepositoryCreationTemplate|4xx->2xx|status
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->4xx|$.registryId
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->4xx|$.repositoryCreationTemplate
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ECR accepts requests AWS refuses: pattern, upstream-registry, manifest and template-prefix checks missing

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Six divergences in which the emulator admits (or misclassifies) a request AWS refuses, and in two cases mutates state as a result. Each cause must be closed before this issue is submitted.

Cause 1 of 6: PutImage accepts an image manifest that declares no layers.
AWS: Smithy — PutImage.imageManifest is required, targets ImageManifest @length min 1 max 4194304; the operation models InvalidParameterException (client, HTTP 400). A manifest whose layers array is empty is refused with HTTP 400, __type 'InvalidParameterException' and the message "Invalid parameter at 'ImageManifest' failed to satisfy constraint: 'Image has to have at least 1 layer'" — entirely fixed text — and nothing is stored.
Emulator: answers HTTP 200 with a PutImage success body and no __type/message, storing the image.
Why: a layerless image is created in the registry; any pull of it fails in a way AWS would never have allowed to exist, and scan/replication flows operate on an artifact AWS rejected at push time.
Fix: PutImage's imageManifest validation in the operation's handler, ahead of the store write.
Traces: ecr-put-image-identifier-patterns#task#10 (same cluster: put-image-manifest-length-lower-bound#task#3).

Cause 2 of 6: ListImages then returns the image that push should never have created.
AWS: Smithy — ListImages returns imageIds (ImageIdentifierList @length 1..100); when a repository holds no images AWS omits the member rather than listing one. Because the layerless PutImage is refused, the repository is empty and imageIds is absent.
Emulator: answers HTTP 200 with one imageIds entry carrying the imageDigest and imageTag of the layerless manifest (recorded run: tag 'one-character' — a per-run value).
Why: inventory callers see an image AWS does not have; the divergence of cause 1 is now visible through every listing and lifecycle evaluation of the repository.
Fix: the image state written by PutImage (nothing stored on a refused manifest); ListImages itself serves what the store holds.
Traces: put-image-manifest-length-lower-bound#task#4.

Cause 3 of 6: CreatePullThroughCacheRule accepts an upstreamRegistryUrl that is the cache registry itself.
AWS: Smithy — CreatePullThroughCacheRule models UnsupportedUpstreamRegistryException (client, HTTP 400). When upstreamRegistryUrl names the same registry the rule is being created in, AWS refuses with HTTP 400, __type 'UnsupportedUpstreamRegistryException' and the fixed message 'Upstream registry URL cannot be the same as the cache registry.' — no interpolated values — and creates no rule.
Emulator: answers HTTP 200 and creates the self-referential rule.
Why: a rule that would make the registry its own upstream is persisted; any pull through that prefix recurses or dead-ends in a configuration AWS forbids outright.
Fix: CreatePullThroughCacheRule's upstreamRegistryUrl validation (self-reference check) in the operation's handler. Note the open issue 20261209T111205Z-ecr-createpullthroughcacherule-refuses-a-valid-cross-region-ecr.md owns the inverse fault (a VALID cross-region ECR upstream being refused, and that refusal's wording); it does not cover this acceptance.
Traces: create-pull-through-cache-rule-custom-role-arn-length-bound#task#2.

Cause 4 of 6: ListImages does not validate repositoryName against its pattern and misreports the fault as a missing repository.
AWS: Smithy — ListImages.repositoryName is required, @length 2..256 and @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$; the operation models both InvalidParameterException and RepositoryNotFoundException (client, HTTP 400). A name that violates the pattern (e.g. one ending in '-') is an input-validation failure, refused with __type 'InvalidParameterException' and the message "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must satisfy regular expression '[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*''" — fixed text carrying the member name and the modelled pattern.
Emulator: HTTP 400 but __type 'RepositoryNotFoundException' with "The repository with name '<name>' does not exist in the registry with id '<account>'" — the repository-lookup path runs before the name is validated.
Why: the client branches on the wrong error class: a not-found steer it toward creating the repository (which AWS also refuses, for the same pattern reason) instead of correcting a malformed name.
Fix: ListImages' input validation must run ahead of the repository lookup in the handler.
Traces: ecr-list-images-identifier-patterns#task#4.

Cause 5 of 6: DeleteRepositoryCreationTemplate normalizes away a trailing slash and deletes a template whose prefix does not match.
AWS: Smithy — DeleteRepositoryCreationTemplate.prefix is required, Prefix @length 1..256 with a pattern that permits an optional trailing '/'; the operation models TemplateNotFoundException (client, HTTP 400). AWS matches the stored template prefix exactly, so a request carrying '<prefix>/' when the template was registered as '<prefix>' is refused with HTTP 400, __type 'TemplateNotFoundException' and the message "A repository creation template with prefix '<prefix>' is not found in the registry with id '<registryId>'" — fixed text whose variable parts are the prefix from the request and the registry id of the caller's account — and nothing is deleted.
Emulator: answers HTTP 200, having matched and DELETED the template registered under the slash-less prefix.
Why: a prefix typo destroys a repository creation template and the caller is told the delete succeeded; every repository later created under that prefix silently loses the template's encryption, tag-mutability and replication settings.
Fix: DeleteRepositoryCreationTemplate's prefix lookup (exact match, no trailing-slash normalization) and its not-found refusal.
Traces: delete-repository-creation-template-prefix-pattern#task#5.

Cause 6 of 6: the subsequent delete of the template's ACTUAL prefix is then refused.
AWS: Smithy — DeleteRepositoryCreationTemplate returns registryId and repositoryCreationTemplate on success (HTTP 200); the echoed template carries the stored appliedFor, createdAt, description, encryptionConfiguration, imageTagMutability, prefix and updatedAt.
Emulator: answers HTTP 400 and serves neither registryId nor repositoryCreationTemplate, because cause 5 already removed the template.
Why: the caller cannot delete its own template and gets no record of what was deleted; the registry's template set diverges from what any AWS-targeted automation expects.
Fix: the repository-creation-template state keyed by exact prefix (follows from cause 5) and this operation's success serializer.
Traces: delete-repository-creation-template-prefix-pattern#task#6.

## Evidence
Cause 1: ecr-put-image-identifier-patterns#task#10 (also put-image-manifest-length-lower-bound#task#3) — expected status 400 with $.__type 'InvalidParameterException' and $.message "Invalid parameter at 'ImageManifest' failed to satisfy constraint: 'Image has to have at least 1 layer'"; got status 200 with both absent.
Cause 2: put-image-manifest-length-lower-bound#task#4 — status 200 both sides; $.imageIds[0] expected absent, got {'imageDigest': 'sha256:021fb596...', 'imageTag': 'one-character'} (the digest/tag are per-run values of the manifest pushed in cause 1).
Cause 3: create-pull-through-cache-rule-custom-role-arn-length-bound#task#2 — expected status 400 with $.__type 'UnsupportedUpstreamRegistryException' and $.message 'Upstream registry URL cannot be the same as the cache registry.'; got status 200 with both absent.
Cause 4: ecr-list-images-identifier-patterns#task#4 — status 400 both sides; $.__type expected 'InvalidParameterException', got 'RepositoryNotFoundException'; $.message expected "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must satisfy regular expression '[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*''", got "The repository with name 'sim2real-probe-ecr-lip-f0de647a-' does not exist in the registry with id '000000000000'" (the name is the request's, the id the account's).
Cause 5: delete-repository-creation-template-prefix-pattern#task#5 — expected status 400 with $.__type 'TemplateNotFoundException' and $.message "A repository creation template with prefix '<prefix>/' is not found in the registry with id '<registryId>'" (recorded: prefix 'sim2real-probe-ecr-tdel-6e6410a8/', registry id '000000000000'); got status 200 with both absent.
Cause 6: delete-repository-creation-template-prefix-pattern#task#6 — expected status 200 with $.registryId and $.repositoryCreationTemplate (appliedFor ['REPLICATION'], description 'prefix pattern target', encryptionConfiguration {'encryptionType': 'AES256'}, imageTagMutability 'MUTABLE', prefix as registered); got status 400 with both missing.

## Steps to Reproduce
1. Build and boot the emulator, then replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreateRepository, then PutImage with a manifest whose layers array is empty -> 200 instead of 400 InvalidParameterException ('Image has to have at least 1 layer'). Fixture ecr-put-image-identifier-patterns, step task#10.
3. Cause 2: ListImages on that repository -> one imageIds entry instead of none. Fixture put-image-manifest-length-lower-bound, step task#4.
4. Cause 3: CreatePullThroughCacheRule whose upstreamRegistryUrl is the registry's own <account>.dkr.ecr.<region>.amazonaws.com -> 200 instead of 400 UnsupportedUpstreamRegistryException. Fixture create-pull-through-cache-rule-custom-role-arn-length-bound, step task#2.
5. Cause 4: ListImages with a repositoryName ending in '-' -> RepositoryNotFoundException instead of InvalidParameterException naming the pattern. Fixture ecr-list-images-identifier-patterns, step task#4.
6. Cause 5: CreateRepositoryCreationTemplate with prefix '<p>', then DeleteRepositoryCreationTemplate with prefix '<p>/' -> 200 and the template is gone, instead of 400 TemplateNotFoundException. Fixture delete-repository-creation-template-prefix-pattern, step task#5.
7. Cause 6: DeleteRepositoryCreationTemplate with prefix '<p>' -> 400 instead of 200 echoing registryId and repositoryCreationTemplate. Step task#6 of the same fixture.
