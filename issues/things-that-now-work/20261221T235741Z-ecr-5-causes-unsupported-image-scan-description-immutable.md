Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.deploy-registry-scanning-configuration-enforced ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body ecr.registry-v2-nested-namespace-repository-round-trips
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.deploy-registry-scanning-configuration-enforced|run#11|AssertionError|assert scan_status == expected, f"expected imageScanStatus {expected!r}, got {scan_status!r}"
Issue-Key: ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable|run#28|AssertionError|assert json.loads(v2_body)["errors"][0]["code"] == "TAG_INVALID", (
Issue-Key: ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule|run#9|AssertionError|assert gold_first == {digests["one"]: 1}, (
Issue-Key: ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body|run#20|AssertionError|assert _distribution_error_code(bad_body) == "MANIFEST_INVALID", (
Issue-Key: ecr.registry-v2-nested-namespace-repository-round-trips|run#29|AssertionError|assert tl_status == 200, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ecr: 5 causes — unsupported-image scan description, immutable-tag re-push answered DENIED, lifecycle preview ignores rule priority shielding, by-digest manifest PUT answered DIGEST_INVALID, and tags/list unrouted for a nested repository name

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Five independent net-new root causes in the ECR emulator. Every cause below must be closed before this issue is submitted.

Cause 1 of 5: the image-scan status description for an unsupported image is emulator-worded.
AWS: Smithy (com.amazonaws.ecr) ImageScanStatus = {status: ScanStatus enum IN_PROGRESS|COMPLETE|FAILED|UNSUPPORTED_IMAGE|ACTIVE|PENDING|SCAN_ELIGIBILITY_EXPIRED|FINDINGS_UNAVAILABLE|LIMIT_EXCEEDED|IMAGE_ARCHIVED|IMAGE_SIZE_EXCEEDED, description: ScanStatusDescription}. Recorded behavior: when BASIC registry scanning (SCAN_ON_PUSH) runs over an image that carries no recognised operating system or package manager, DescribeImageScanFindings reports imageScanStatus {status: 'FAILED', description: 'UnsupportedImageError: The operating system and/or package manager are not supported.'}. That sentence is entirely fixed text — it has no variable parts drawn from the request or state.
Emulator: status 'FAILED' (correct) with description 'UnsupportedImageError: The image is not supported.'
Why: a client that reads the description to tell an unsupported OS/package manager apart from the other FAILED reasons (and that gates a CI push gate or a vulnerability report on it) cannot classify the failure; a generic sentence reads as an unspecified scan error.
Fix: the image-scan evaluation/state that records imageScanStatus for a scan-on-push run, and the DescribeImageScanFindings projection of it.
Traces: ecr.deploy-registry-scanning-configuration-enforced.

Cause 2 of 5: the registry v2 refusal of a re-push to an immutable tag carries the distribution code DENIED instead of TAG_INVALID.
AWS: Smithy models the AWS-API counterpart as PutImage error ImageTagAlreadyExistsException (client error, HTTP 400): 'The specified image is tagged with a tag that already exists. The repository is configured for tag immutability.' Over the OCI distribution (registry v2) endpoint, recorded behavior: PUT /v2/<name>/manifests/<existing tag> in an IMMUTABLE repository is refused HTTP 400 with body {"errors":[{"code":"TAG_INVALID", ...}]}.
Emulator: answers HTTP 400 (correct status) with {"errors":[{"code":"DENIED","message":"the image tag already exists and cannot be overwritten because the tag is immutable"}]} — the code is DENIED, which in the distribution spec means the requested access is forbidden.
Why: docker, containerd, buildx, skopeo and crane branch on the distribution error code: TAG_INVALID means 'this tag cannot be moved, push a new tag', DENIED means 'you are not authorized'. A push client therefore reports a permissions problem and re-authenticates (or asks the operator to fix IAM) for a condition no credential can fix.
Fix: the registry v2 manifest-PUT handler's tag-immutability refusal path — map it onto the TAG_INVALID distribution error.
Traces: ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable.

Cause 3 of 5: a lifecycle policy preview lets a lower-priority rule expire images matched by a higher-priority rule.
AWS: Smithy LifecyclePolicyPreviewResult carries imageDigest, imageTags, imagePushedAt, action (LifecyclePolicyRuleAction) and appliedRulePriority (LifecyclePolicyRulePriority, @range min 1) — 'The priority of the applied rule'. AWS evaluates lifecycle rules in ascending rulePriority order and an image already selected by a higher-priority rule is not evaluated by any lower-priority rule (documented at AmazonECR/latest/userguide/LifecyclePolicies.html and lifecycle_policy_examples.html). For the general shape exercised here — three images pushed oldest-first, tagged (gold-1, alpha-1), (gold-2, alpha-2) and (alpha-3), previewed against rules [{rulePriority 1, selection {tagStatus 'tagged', tagPatternList ['gold*'], countType 'imageCountMoreThan', countNumber 1}, action expire}, {rulePriority 2, same selection with tagPatternList ['alpha*']}] — the gold* rule keeps the newest gold image and expires the oldest one, and the alpha* rule never reconsiders either gold-tagged image: the preview returns exactly one EXPIRE result, the oldest image, with appliedRulePriority 1. Swapping the two priorities makes the preview expire the two oldest alpha-matching images, both with appliedRulePriority 1.
Emulator: the preview reaches COMPLETE but returns TWO EXPIRE results for the gold-first ordering — the oldest image with appliedRulePriority 1 and the second image with appliedRulePriority 2. The second image carries gold-2, i.e. it matches the higher-priority gold* rule's tagPatternList and must be shielded from the priority-2 alpha* rule; the emulator evaluates each rule over all images independently.
Why: a lifecycle preview is the dry-run a client runs before PutLifecyclePolicy. It reports that an image the policy is designed to keep will be expired, so tooling either refuses a correct policy or — if the same evaluation drives real expiry — deletes images the highest-priority rule retains.
Fix: the lifecycle-policy evaluation behind StartLifecyclePolicyPreview/GetLifecyclePolicyPreview — evaluate rules in rulePriority order and exclude from each rule the images already selected by a higher-priority rule, recording appliedRulePriority of the rule that actually applied.
Note: the open issue 20261217T125308Z-ecr-lifecycle-policy-preview-never-settles-getlifecyclepolicypreview-stays.md covers the preview never leaving IN_PROGRESS; it does NOT cover this. In this replay the preview completes and serves previewResults with appliedRulePriority, and the remaining divergence is the priority semantics.
Traces: ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule.

Cause 4 of 5: a by-digest manifest PUT whose body does not hash to the URL reference is refused DIGEST_INVALID instead of MANIFEST_INVALID, with a message that does not name the digest that failed to match.
AWS: recorded behavior — PUT /v2/<name>/manifests/<sha256:...> carrying a well-formed manifest whose bytes hash to a different digest is refused HTTP 400 with {"errors":[{"code":"MANIFEST_INVALID","message":"... does not match the image digest that Amazon ECR has calculated ..."}]}; the message names the digest taken from the request URL. ECR overloads MANIFEST_INVALID for both a malformed manifest and a body/digest mismatch, and only the message separates them. The AWS-API counterpart is modelled: Smithy ImageDigestDoesNotMatchException (client error, HTTP 400) — 'The specified image digest does not match the digest that Amazon ECR calculated for the image.' Fixed text: 'does not match the image digest that Amazon ECR has calculated'; variable part: the sha256 digest copied from the request URL (one run's sha256 value fills that slot, it is not part of the template).
Emulator: answers HTTP 400 (correct status) with {"errors":[{"code":"DIGEST_INVALID","message":"provided digest did not match uploaded content"}]} — the blob-upload code, and a message naming no digest.
Why: a client cannot tell a rejected manifest reference from a rejected blob upload, and cannot report which digest mismatched; multi-arch pushes (which address every child by digest) surface an unactionable error.
Fix: the registry v2 manifest-PUT by-digest verification branch — its error classification and the distribution error serializer for the mismatch message.
Traces: ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body.

Cause 5 of 5: the registry v2 tag listing is unrouted for a repository name containing '/' segments.
AWS: GET /v2/<name>/tags/list answers HTTP 200 with {"name": "<the repository name verbatim>", "tags": [...]}, and the repository name may contain embedded '/' segments — Smithy RepositoryName is @length(min 2, max 256) @pattern(^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$), so 'team/project/app' is a legal name and the registry path must treat every '/' before the trailing '/tags/list' as part of the name.
Emulator: GET /v2/<a>/<b>/<c>/tags/list answers HTTP 405 with {"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}, while the blob push, manifest PUT by tag, manifest GET and manifest HEAD under the same nested name all succeed (201/200/200).
Why: skopeo, crane, oras and every image scanner enumerate a repository through tags/list; a namespaced repository looks empty or unsupported to all of them.
Fix: the registry v2 tag-listing route and handler — greedy (multi-segment) matching of the repository name component, and a 200 listing body echoing the name verbatim.
Note on overlap, stated plainly: the open issue 20261217T001232Z-ecr-the-oci-distribution-registry-v2-endpoint-refuses.md names tags/list answering 405 as its Cause 3 and owns the flat-name check ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag, which still fails the same way on a flat name. This check was NOT marked owned by the replay, and its surviving divergence is the nested-name listing; if the fixer's tags/list fix routes only single-segment names this check stays red, so the multi-segment routing must be covered explicitly.
Traces: ecr.registry-v2-nested-namespace-repository-round-trips.

## Evidence
Cause 1 — ecr.deploy-registry-scanning-configuration-enforced [mismatch]: AssertionError: expected imageScanStatus {'status': 'FAILED', 'description': 'UnsupportedImageError: The operating system and/or package manager are not supported.'}, got {'status': 'FAILED', 'description': 'UnsupportedImageError: The image is not supported.'}

Cause 2 — ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable [mismatch]: assert json.loads(v2_body)["errors"][0]["code"] == "TAG_INVALID" -> AssertionError: unexpected distribution error code for an immutable-tag re-push: b'{"errors":[{"code":"DENIED","message":"the image tag already exists and cannot be overwritten because the tag is immutable"}]}'. The HTTP status (400) matched; only the code and message diverge.

Cause 3 — ecr.lifecycle-preview-higher-priority-rule-shields-its-images-from-a-lower-rule [mismatch]: AssertionError: with gold* at priority 1 the preview should expire only image one (by rule 1), since image two matches the gold rule's tags; got {<digest of image two>: 2, <digest of image one>: 1}. Expected {<digest of image one>: 1}. (This run's digests were sha256:6ff1d4e6... for image two and sha256:ff2810e7... for image one; they fill the template, the requirement is the priority-ordered selection.)

Cause 4 — ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body [mismatch]: AssertionError: the distribution error code for a body/digest mismatch is 'DIGEST_INVALID', expected 'MANIFEST_INVALID'; body b'{"errors":[{"code":"DIGEST_INVALID","message":"provided digest did not match uploaded content"}]}'. The body-verification itself works (the valid by-digest PUT answered 201 with the right Docker-Content-Digest, and neither digest was stored); the refusal's code and message are wrong, and the message names no digest.

Cause 5 — ecr.registry-v2-nested-namespace-repository-round-trips [mismatch]: AssertionError: GET of the tag listing under the nested name '<a>/<b>/<c>' answered 405: b'{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}'. The preceding beats under the same nested name passed: monolithic blob pushes, PUT manifests/v1 -> 201, GET manifests/v1 -> 200 with the exact bytes, HEAD -> 200 with the correct Docker-Content-Digest.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (checks listed in trace_ids).
2. Cause 1: put a registry scanning configuration with scanType BASIC and a WILDCARD rule matching the repository prefix with ScanFrequency SCAN_ON_PUSH (here via an AWS::ECR::RegistryScanningConfiguration stack), push a synthetic single-layer image, then poll DescribeImageScanFindings until imageScanStatus.status leaves PENDING/IN_PROGRESS and read imageScanStatus.description.
3. Cause 2: CreateRepository with imageTagMutability=IMMUTABLE, push a manifest as tag v1, then PUT a different manifest to /v2/<name>/manifests/v1 with a Basic token from GetAuthorizationToken; inspect the 400 body's errors[0].code (expect TAG_INVALID, observe DENIED).
4. Cause 3: create a repository, push three single-layer images oldest-first tagged (gold-1, alpha-1), (gold-2, alpha-2), (alpha-3); StartLifecyclePolicyPreview with rules [{rulePriority 1, tagPatternList ['gold*'], imageCountMoreThan 1, expire}, {rulePriority 2, tagPatternList ['alpha*'], imageCountMoreThan 1, expire}] and page GetLifecyclePolicyPreview to COMPLETE; expect exactly one EXPIRE result (the oldest image) at appliedRulePriority 1, observe a second result at appliedRulePriority 2 for the gold-2-tagged image. Repeat with the priorities swapped and confirm the expiring set becomes the two oldest alpha-matching images, both at appliedRulePriority 1, and that DescribeImages still lists all three images.
5. Cause 4: push a layer and two configs over /v2, build two valid Docker manifest v2 bodies 'alpha' and 'beta' differing only in their config blob, PUT alpha at its own digest (201), then PUT beta's bytes to /v2/<name>/manifests/<alpha digest>; inspect the 400 body's errors[0].code and message (expect MANIFEST_INVALID whose message contains 'does not match the image digest' and the URL's digest).
6. Cause 5: CreateRepository with a three-segment name 'a/b/c', push a blob and PUT /v2/a/b/c/manifests/v1, then GET /v2/a/b/c/tags/list; expect 200 with {"name":"a/b/c","tags":["v1"]}, observe 405 UNSUPPORTED.
