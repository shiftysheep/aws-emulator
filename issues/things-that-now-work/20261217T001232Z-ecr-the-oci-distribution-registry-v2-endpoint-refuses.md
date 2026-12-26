Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.ecr-docker-registry-api-round-trip ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable ecr.registry-v2-nested-namespace-repository-round-trips ecr.registry-v2-image-index-accept-negotiation-and-child-sizes ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag ecr.registry-v2-cancelled-upload-session-is-dead-and-leaves-no-blob ecr.registry-v2-blob-get-returns-the-exact-layer-bytes ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works ecr.registry-v2-push-is-visible-through-the-aws-api ecr.cross-repository-blob-mount-falls-back-to-a-full-upload ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected ecr.registry-v2-request-without-credentials-rejected-authenticated-request-succeeds ecr.get-authorization-token-ttl-expiry ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.ecr-docker-registry-api-round-trip|_push_minimal_image#11|AssertionError|assert status == 201, f"manifest PUT returned {status!r}, expected 201: {body[:300]!r}"
Issue-Key: ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable|run#27|AssertionError|assert v2_status == 400, (
Issue-Key: ecr.registry-v2-nested-namespace-repository-round-trips|run#20|AssertionError|assert m_status == 201, (
Issue-Key: ecr.registry-v2-image-index-accept-negotiation-and-child-sizes|run#11|AssertionError|assert status == 201, (
Issue-Key: ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body|run#16|AssertionError|assert a_status == 201, (
Issue-Key: ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag|_tags_list#14|AssertionError|assert status == 200, (
Issue-Key: ecr.registry-v2-cancelled-upload-session-is-dead-and-leaves-no-blob|run#14|AssertionError|assert d_status == 404, (
Issue-Key: ecr.registry-v2-blob-get-returns-the-exact-layer-bytes|run#14|AssertionError|assert status == 307, (
Issue-Key: ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob|_fetch_blob#20|AssertionError|assert status == 307, f"blob GET for {digest} answered {status!r}: {body[:300]!r}"
Issue-Key: ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere|_fetch_blob#23|AssertionError|assert status == 307, f"blob GET for {digest} answered {status!r}: {body[:300]!r}"
Issue-Key: ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time|_real_pull#11|AssertionError|assert b_status == 307, (
Issue-Key: ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works|run#20|AssertionError|assert base_blob_status == 307, (
Issue-Key: ecr.registry-v2-push-is-visible-through-the-aws-api|run#11|AssertionError|assert start_headers.get("range", "").startswith("bytes=0-"), (
Issue-Key: ecr.cross-repository-blob-mount-falls-back-to-a-full-upload|run#16|AssertionError|assert mount_headers.get("range", "").startswith("bytes=0-"), (
Issue-Key: ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected|run#14|AssertionError|assert open_headers["location"].startswith(f"{base}/v2/{repo}/blobs/uploads/"), (
Issue-Key: ecr.registry-v2-request-without-credentials-rejected-authenticated-request-succeeds|run#22|AssertionError|assert anon_body == b"Not Authorized\n", (
Issue-Key: ecr.get-authorization-token-ttl-expiry|run#25|AssertionError|assert status_bad == 400, f"expected 400 for a tampered token, got {status_bad}"
Issue-Key: ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull|run#25|AssertionError|assert headers.get("content-type") == OCI_INDEX, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ecr: the OCI distribution (registry v2) endpoint refuses manifest and tag operations with 405 UNSUPPORTED, serves blob GETs inline instead of redirecting, and omits the upload-session headers a chunking client needs (10 net-new causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
The emulator's /v2 registry surface diverges from the ECR registry on ten distinct points. Every cause below is independent and must be closed before this issue is submitted.

Cause 1 of 10: manifest PUT by tag answers HTTP 405 UNSUPPORTED.
AWS: PUT /v2/<name>/manifests/<tag> on the ECR registry stores the manifest and answers 201 Created with a Docker-Content-Digest header carrying the sha256 of the submitted bytes (OCI distribution spec v1.1, which ECR implements; the AWS-API equivalent is PutImage, whose response carries image.imageId.imageDigest). Recorded behavior: 201 with Docker-Content-Digest.
Emulator: answers 405 with body {"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]} for every manifest PUT, including a nested namespace name and a child manifest of an index.
Why: docker push, buildx, skopeo, crane, oras and ECS/Lambda image builds cannot push an image at all; nothing can be pulled afterwards.
Fix: the registry v2 manifest handler (PUT by reference) and its manifest store.
Traces: ecr.ecr-docker-registry-api-round-trip, ecr.immutable-tag-repush-rejected-and-the-original-digest-is-still-pullable, ecr.registry-v2-nested-namespace-repository-round-trips, ecr.registry-v2-image-index-accept-negotiation-and-child-sizes.

Cause 2 of 10: manifest PUT addressed by digest answers 405 UNSUPPORTED.
AWS: PUT /v2/<name>/manifests/<sha256:...> verifies the body hashes to the reference and answers 201 Created (or 400 DIGEST_INVALID when it does not).
Emulator: 405 UNSUPPORTED, so a by-digest push cannot be distinguished from a body-verification refusal.
Why: multi-arch pushes address each child by digest; they fail.
Fix: the registry v2 manifest handler's by-digest reference branch (digest verification).
Traces: ecr.registry-v2-manifest-put-by-digest-reference-verifies-the-body.

Cause 3 of 10: tag listing answers 405 UNSUPPORTED.
AWS: GET /v2/<name>/tags/list answers 200 with {"name":"<repository>","tags":[...]} agreeing with ListImages/DescribeImages, and follows a retag.
Emulator: 405 with the UNSUPPORTED error body.
Why: skopeo, crane, oras and every image scanner enumerate a repository through tags/list; they see an empty/unsupported registry.
Fix: the registry v2 tag-listing handler.
Traces: ecr.registry-v2-tags-list-agrees-with-list-images-and-follows-a-retag.

Cause 4 of 10: DELETE of a live upload session answers 405 instead of 404.
AWS (recorded behavior only): DELETE /v2/<name>/blobs/uploads/<session> on the ECR registry answers 404 — ECR does not implement upload cancellation — and the session stays unusable, leaving no blob.
Emulator: 405 with the UNSUPPORTED error body.
Why: a client that cancels an upload reads 405 (method not allowed on the resource) rather than ECR's 404, so cancellation handling branches wrongly.
Fix: the registry v2 blob-upload-session handler's method routing.
Traces: ecr.registry-v2-cancelled-upload-session-is-dead-and-leaves-no-blob.

Cause 5 of 10: blob GET serves the bytes inline with 200 instead of a 307 redirect.
AWS: GET /v2/<name>/blobs/<digest> answers 307 Temporary Redirect with a Location header naming a presigned object URL; the bytes are fetched from that URL, not from the registry host. (The AWS-API analogue is GetDownloadUrlForLayer, which returns downloadUrl.)
Emulator: answers 200 and writes the layer bytes in the response body, with no Location header.
Why: clients that follow ECR's redirect contract (and anything that authorizes the pull at the redirect step, including the repository-policy Deny path and the pull-time-recording path) never see the redirect, so a pull is served from the wrong host and the authorization/recording step is skipped entirely.
Fix: the registry v2 blob-GET handler and the presigned-URL serializer it should redirect to.
Traces: ecr.registry-v2-blob-get-returns-the-exact-layer-bytes, ecr.concurrent-uploads-of-the-same-layer-digest-yield-one-intact-blob, ecr.force-deleting-a-repository-removes-its-manifest-but-not-a-shared-blob-elsewhere, ecr.pull-time-update-exclusion-withholds-the-recorded-pull-time, ecr.repository-policy-deny-blocks-the-registry-pull-rejected-blob-get-still-works.

Cause 6 of 10: the opened upload session carries no Range header.
AWS: POST /v2/<name>/blobs/uploads/ answers 202 Accepted with Range: 0-0 (the bytes already received) plus Docker-Upload-UUID, so a chunking client knows where to start; the same holds for the session opened as a fallback after a failed cross-repository mount.
Emulator: the 202 omits Range entirely (reported as None), and the mount-fallback session likewise reports no starting byte.
Why: a chunked/resumable push cannot compute its first Content-Range, and a client cannot tell that a failed mount means "send the whole body".
Fix: the registry v2 blob-upload POST handler's response headers.
Traces: ecr.registry-v2-push-is-visible-through-the-aws-api, ecr.cross-repository-blob-mount-falls-back-to-a-full-upload.

Cause 7 of 10: the upload session Location is a bare path, not an absolute URL.
AWS: the Location header of an opened upload session is an absolute URL on the registry authority, i.e. https://<registry-host>/v2/<name>/blobs/uploads/<session>.
Emulator: Location is the relative path '/v2/<name>/blobs/uploads/<session>'.
Why: a client that uses Location verbatim (not joined against the request URL) sends the chunks nowhere.
Fix: the registry v2 blob-upload POST handler's Location serialization.
Traces: ecr.registry-v2-chunked-blob-upload-resumes-and-a-noncontiguous-patch-is-rejected.

Cause 8 of 10: the unauthenticated refusal body is an OCI error document instead of ECR's.
AWS (recorded behavior only): an unauthenticated /v2 request is refused with the body 'Not Authorized\n'.
Emulator: the body is {"errors":[{"code":"UNAUTHORIZED","message":"authentication required"}]}.
Why: tooling that keys off the ECR refusal body (and the auth-challenge shape generally) misclassifies the refusal.
Fix: the registry v2 authentication filter's refusal serializer.
Traces: ecr.registry-v2-request-without-credentials-rejected-authenticated-request-succeeds.

Cause 9 of 10: a tampered authorization token is refused 401 instead of 400.
AWS (recorded behavior only): a /v2 request whose Basic token is the GetAuthorizationToken token with its payload tampered is refused with HTTP 400 — the token is malformed, not merely unaccepted; an expired-but-well-formed token is what yields 401.
Emulator: answers 401.
Why: a client cannot distinguish "this token is corrupt, re-encode it" from "this token expired, call GetAuthorizationToken again", so a refresh loop is entered on an unfixable request.
Fix: the registry v2 authorization-token decoder's error classification.
Traces: ecr.get-authorization-token-ttl-expiry.

Cause 10 of 10: a pull-through cache serves a single-platform manifest for a multi-platform upstream tag.
AWS: on first pull through a pull-through cache rule, ECR fetches the upstream artifact and serves it unchanged — for a multi-platform upstream tag that is an image index (application/vnd.oci.image.index.v1+json, or the Docker manifest-list media type), whose children are then pulled individually.
Emulator: serves the tag as application/vnd.oci.image.manifest.v1+json — a fabricated single-platform manifest, not the upstream index.
Why: a client on a non-matching architecture pulls an image whose platform it cannot run, and nothing can select a platform from the cached tag.
Fix: the pull-through-cache fetch/serve path (upstream artifact passthrough and its Content-Type).
Traces: ecr.pull-through-cache-serves-a-real-upstream-manifest-on-first-pull.

Related open issues that do NOT cover these: 20261213T235953Z-ecr-a-20-mib-chunked-patch-to-a.md (a 413 on a 20 MiB PATCH) and 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md (names the same 405 manifest PUT, but is filed against the sagemaker service).

## Evidence
Cause 1: manifest PUT returned 405, expected 201: b'{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}'; nested name PUT answered 405; the amd64 child manifest at its own digest answered 405; a re-push of an immutable tag answered 405 (AWS: 201 Created + Docker-Content-Digest, or ImageTagAlreadyExistsException for the immutable re-push).
Cause 2: 'the registry refused a well-formed manifest PUT addressed by its own digest ...: 405'.
Cause 3: 'GET https://<registry>/v2/<repo>/tags/list returned HTTP 405'.
Cause 4: 'DELETE on a live upload session returned 405, expected 404'.
Cause 5: 'assert status == 307' -> 'blob GET for sha256:... answered 200' with the gzip layer bytes in the body; 'the registry answered 200 for a blob GET instead of the 307 redirect real ECR serves'; 'the baseline blob pull did not redirect: 200'; 'the blob GET during the pull returned 200, expected a 307 to a presigned URL'.
Cause 6: 'the upload session reported no starting byte range, so a chunking client cannot resume: None'; 'the fallback session does not start at byte 0 ...: None'.
Cause 7: "session Location was '/v2/<repo>/blobs/uploads/<uuid>', expected it under https://<registry-host>/v2/<repo>/blobs/uploads/".
Cause 8: assert anon_body == b'Not Authorized\n' -> got b'{"errors":[{"code":"UNAUTHORIZED","message":"authentication required"}]}'.
Cause 9: 'expected 400 for a tampered token, got 401'.
Cause 10: "the cache served the upstream tag as 'application/vnd.oci.image.manifest.v1+json'; this upstream tag is a multi-platform OCI index".

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Per cause, against a repository created with CreateRepository and a Basic token from GetAuthorizationToken: (a) PUT /v2/<name>/manifests/<tag> with a docker manifest v2 body -> observe 405 instead of 201; (b) PUT the same body to /v2/<name>/manifests/<sha256 of the body> -> 405; (c) GET /v2/<name>/tags/list -> 405; (d) POST /v2/<name>/blobs/uploads/ then DELETE the session -> 405 instead of 404; (e) push a layer, then GET /v2/<name>/blobs/<digest> -> 200 with bytes instead of 307+Location; (f)(g) inspect the POST /v2/<name>/blobs/uploads/ response -> no Range header and a relative Location; (h) issue any /v2 request with no Authorization header -> OCI error JSON instead of b'Not Authorized\n'; (i) issue a /v2 request with a tampered Basic token -> 401 instead of 400; (j) create a pull-through cache rule for a multi-platform upstream tag and pull it -> an OCI image manifest instead of the upstream index.
