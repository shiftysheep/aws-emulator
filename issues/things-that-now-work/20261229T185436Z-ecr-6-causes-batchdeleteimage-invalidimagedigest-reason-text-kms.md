Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.batch-delete-image-malformed-digest-rejected-beside-a-deleted-tag ecr.create-repository-with-kms-dsse-encryption-rejected ecr.layer-upload-session-from-a-deleted-repository-rejected-by-its-recreated-namesake ecr.put-image-manifest-media-type-field-overrides-the-request-parameter ecr.registry-v2-basic-credential-under-a-username-other-than-aws-rejected ecr.registry-v2-manifest-delete-by-digest-removes-only-that-image
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.batch-delete-image-malformed-digest-rejected-beside-a-deleted-tag|run#15|AssertionError|assert [(f["imageId"], f["failureCode"], f["failureReason"]) for f in answer["failures"]] == [
Issue-Key: ecr.create-repository-with-kms-dsse-encryption-rejected|_refused#12|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: ecr.layer-upload-session-from-a-deleted-repository-rejected-by-its-recreated-namesake|_refusal_of#15|AssertionError|raise AssertionError(f"the call should have been refused, it returned {value!r}")
Issue-Key: ecr.put-image-manifest-media-type-field-overrides-the-request-parameter|run#14|AssertionError|assert put["imageManifestMediaType"] == OCI_MANIFEST, (
Issue-Key: ecr.registry-v2-basic-credential-under-a-username-other-than-aws-rejected|run#19|AssertionError|assert (status, body) == (401, b"Not Authorized\n"), (
Issue-Key: ecr.registry-v2-manifest-delete-by-digest-removes-only-that-image|run#14|AssertionError|assert (status, body) == (202, b""), (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecr: 6 causes — BatchDeleteImage InvalidImageDigest reason text, KMS_DSSE accepted, stale uploadId resumable after repository recreate, PutImage media-type precedence, registry v2 Basic username not checked, registry v2 manifest DELETE unsupported

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteImage

## Description
Six independent net-new root causes in the ECR emulator, found by replaying the behavioral suite. All six are in the `ecr` service and are listed separately below; each must be closed before this issue is done.

Cause 1 of 6: BatchDeleteImage's InvalidImageDigest failureReason quotes the wrong regex.
AWS: BatchDeleteImage reports an imageId whose imageDigest is not `algorithm:hex` as a failure entry with failureCode `InvalidImageDigest` (Smithy: ImageFailureCode enum includes InvalidImageDigest; BatchDeleteImage output member `failures` -> ImageFailureList) and the failureReason is the fixed text "Invalid request parameters: image digest should satisfy the regex " followed by the bounded digest regex AWS quotes, '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}' (recorded behavior; the fixed part is the whole sentence, the only variable part is none — the regex is a constant of the error class). The tagged image named beside it in the same request is still deleted.
Emulator: the failure entry carries failureCode InvalidImageDigest but the reason "Invalid request parameters: image digest should satisfy the regex '[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+'" — the unbounded `+` quantifiers instead of AWS's {1,20}/{1,128} bounds.
Why: a client that parses or asserts on the documented refusal text (or surfaces it to a user to explain the digest bounds) sees a different, weaker constraint than AWS states, and parity assertions on the message fail.
Fix: the BatchDeleteImage handler's imageId validation message construction.
Traces: ecr.batch-delete-image-malformed-digest-rejected-beside-a-deleted-tag.

Cause 2 of 6: CreateRepository accepts dual-layer KMS_DSSE encryption instead of refusing it.
AWS: although EncryptionType models AES256|KMS|KMS_DSSE (Smithy: EncryptionConfiguration.encryptionType -> EncryptionType), CreateRepository refuses an ECR repository asking for dual-layer server-side encryption and answers HTTP 400 KmsException (Smithy: CreateRepository errors include KmsException, errorKind client, httpError 400) with the message "The Amazon ECR action failed due to a KMS exception: Invalid repository encryption type." (recorded behavior) and creates NO repository — a following DescribeRepositories for that name answers RepositoryNotFoundException "The repository with name '<name>' does not exist in the registry with id '<registryId>'" (fixed text; '<name>' and '<registryId>' come from the request/state). The same request with encryptionType KMS succeeds.
Emulator: the request is accepted with HTTP 200 and a repository is created whose encryptionConfiguration reports encryptionType KMS_DSSE with a generated kmsKey ARN.
Why: a client probing which encryption modes a registry supports concludes dual-layer SSE is available and proceeds, and a negative test that relies on the refusal silently leaves a stray repository behind.
Fix: CreateRepository's encryptionConfiguration validation (refuse KMS_DSSE with KmsException before any state is written).
Traces: ecr.create-repository-with-kms-dsse-encryption-rejected.

Cause 3 of 6: a layer upload session survives deletion of its repository and is resumable in the recreated namesake.
AWS: an upload session belongs to the repository it was initiated in; deleting the repository destroys it. After the repository is deleted and recreated under the same name, UploadLayerPart and CompleteLayerUpload with the OLD uploadId are refused with HTTP 400 UploadNotFoundException (Smithy: UploadLayerPart errors include UploadNotFoundException — "The upload could not be found, or the specified upload ID is not valid for this repository") and the message "The upload with id '<uploadId>' in the repository with name '<repositoryName>' in registry with id '<registryId>' does not exist" (fixed text; the three quoted values come from the request and the registry). The layer the old session was building reads back UNAVAILABLE from BatchCheckLayerAvailability, and a freshly initiated upload completes normally.
Emulator: UploadLayerPart with the stale uploadId answers HTTP 200 with registryId/repositoryName/uploadId and lastByteReceived advanced, i.e. the session is carried across the delete/recreate and keeps accumulating bytes.
Why: a pusher that is interrupted by a repository delete/recreate appears to keep making progress and can commit a layer assembled from parts of the dead repository's session, so the emulator's upload-session scoping and its not-found refusal path cannot be exercised at all.
Fix: the layer-upload state (upload sessions keyed by repository identity, dropped with the repository) and UploadLayerPart/CompleteLayerUpload's session lookup.
Traces: ecr.layer-upload-session-from-a-deleted-repository-rejected-by-its-recreated-namesake.

Cause 4 of 6: PutImage lets the request's imageManifestMediaType override the manifest's own mediaType.
AWS: the manifest's own `mediaType` field decides the stored type; the request parameter only types a manifest that carries none. Smithy documents exactly this on PutImageRequest.imageManifestMediaType: "The media type of the image manifest. If you push an image manifest that does not contain the mediaType field, you must specify the imageManifestMediaType in the request." So a manifest declaring application/vnd.oci.image.manifest.v1+json pushed with imageManifestMediaType=application/vnd.docker.distribution.manifest.v2+json is stored, returned by PutImage and reported by DescribeImages as the OCI type.
Emulator: PutImage returns image.imageManifestMediaType = the request parameter's value ('application/vnd.docker.distribution.manifest.v2+json'), discarding the declared mediaType in the manifest body.
Why: a client that pushes OCI manifests through a Docker-typed parameter (or inspects DescribeImages to decide which Accept header to pull with) sees the wrong media type and negotiates the wrong manifest representation.
Fix: the PutImage handler's media-type resolution (parse the manifest body's mediaType first, fall back to the parameter only when absent) and the stored image record it writes.
Traces: ecr.put-image-manifest-media-type-field-overrides-the-request-parameter.

Cause 5 of 6: the registry (OCI Distribution v2) data plane does not check the Basic credential's username.
AWS: the authorization token is base64 of "AWS:<password>"; the registry accepts that pair and refuses a Basic credential that pairs the same password with any other username. The refusal is HTTP 401 with body "Not Authorized\n", a WWW-Authenticate challenge of the form Basic realm="<proxyEndpoint>/",service="ecr.amazonaws.com" (the realm is the registry's own published endpoint, the service string is fixed), and NO Docker-Content-Digest header; no manifest bytes are served (recorded behavior — the registry data plane is not in the Smithy model).
Emulator: GET /v2/<repo>/manifests/<tag> under Basic "puller:<password>" answers HTTP 200 and serves the manifest body, i.e. only the password is checked and the username is ignored.
Why: this is an authorization bypass on the pull path — any credential carrying the password is honoured regardless of principal, so a client (or test) that relies on the registry rejecting non-AWS usernames, and anything asserting on the 401 challenge, gets the opposite answer.
Fix: the registry v2 endpoint's Basic-auth verification (require the decoded username to be AWS) and its 401 response construction (body and WWW-Authenticate challenge).
Traces: ecr.registry-v2-basic-credential-under-a-username-other-than-aws-rejected.

Cause 6 of 6: the registry v2 endpoint does not implement DELETE of a manifest by digest.
AWS: DELETE /v2/<repositoryName>/manifests/<digest> with a valid Basic token answers HTTP 202 with an empty body and removes exactly that image: a subsequent GET of that digest and a repeat DELETE answer 404 with body {"errors":[{"code":"MANIFEST_UNKNOWN","message":"Requested image not found"}]}, DescribeImages for the digest answers ImageNotFoundException "The image with imageId {imageDigest:'<digest>', imageTag:'null'} does not exist within the repository with name '<repositoryName>' in the registry with id '<registryId>'" (fixed text; the digest, repository name and registry id come from the request and state), ListImages no longer reports it, and the other image in the repository still pulls 200 (recorded behavior).
Emulator: the DELETE answers HTTP 405 with body {"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]} and deletes nothing.
Why: `docker`/`oras`-style clients and any tool that cleans up images through the registry protocol cannot delete an image at all, and the per-image (as opposed to per-repository) deletion semantics of the registry plane are unobservable.
Fix: the registry v2 endpoint's manifest route — add the DELETE-by-digest handler, wire it to the image state BatchDeleteImage uses, and return 202/404 MANIFEST_UNKNOWN as above.
Traces: ecr.registry-v2-manifest-delete-by-digest-removes-only-that-image.

## Evidence
Cause 1 — expected failures == [({'imageDigest': 'sha256:zz-not-a-hex-digest'}, 'InvalidImageDigest', "Invalid request parameters: image digest should satisfy the regex '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}'")]; got failureReason "Invalid request parameters: image digest should satisfy the regex '[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+'".

Cause 2 — expected ('KmsException', 'The Amazon ECR action failed due to a KMS exception: Invalid repository encryption type.'); got HTTP 200 with repository {... 'encryptionConfiguration': {'encryptionType': 'KMS_DSSE', 'kmsKey': 'arn:aws:kms:<region>:<account>:key/<uuid>'}}.

Cause 3 — expected ('UploadNotFoundException', "The upload with id '<uploadId>' in the repository with name '<repo>' in registry with id '<account>' does not exist"); got HTTP 200 {'registryId': ..., 'repositoryName': ..., 'uploadId': <old id>, 'lastByteReceived': 1439}.

Cause 4 — expected image.imageManifestMediaType == 'application/vnd.oci.image.manifest.v1+json' (declared in the manifest body); got 'application/vnd.docker.distribution.manifest.v2+json' (the request parameter).

Cause 5 — expected (401, b'Not Authorized\n') plus WWW-Authenticate Basic realm="<proxyEndpoint>/",service="ecr.amazonaws.com" and no Docker-Content-Digest; got 200 with the manifest JSON body for Basic 'puller:<token password>'.

Cause 6 — expected (202, b'') for DELETE /v2/<repo>/manifests/<digest>; got 405 b'{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}'.

## Steps to Reproduce
1. Boot the emulator and point an ECR client at it.
2. Cause 1: create a repository, push two tagged images, then BatchDeleteImage with imageIds=[{imageDigest:'sha256:zz-not-a-hex-digest'},{imageTag:'toss'}] and read failures[0].failureReason.
3. Cause 2: CreateRepository with encryptionConfiguration={'encryptionType':'KMS_DSSE'} — observe HTTP 200 instead of KmsException, then DescribeRepositories for that name.
4. Cause 3: InitiateLayerUpload + UploadLayerPart for the first half of a blob, DeleteRepository(force=true), CreateRepository under the same name, then UploadLayerPart with the OLD uploadId.
5. Cause 4: PutImage with a manifest that declares mediaType application/vnd.oci.image.manifest.v1+json while passing imageManifestMediaType=application/vnd.docker.distribution.manifest.v2+json; read image.imageManifestMediaType (and DescribeImages).
6. Cause 5: GetAuthorizationToken, decode AWS:<password>, then GET {proxyEndpoint}/v2/<repo>/manifests/<tag> with Authorization: Basic base64('puller:<password>').
7. Cause 6: push two tagged images and DELETE {proxyEndpoint}/v2/<repo>/manifests/<digest-of-one> with the token's Basic credential.
8. Or replay the check ids in trace_ids.
