Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate
Issue-Key: acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate|run#25|AssertionError|assert job["status"] == "Succeeded", f"job ended {job['status']!r}: {job.get('statusReason')!r}"
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.signer#WallabyService
Issue-Commit: 9b33fe85146bd3bbe46eba4fc9a11b4454790ee6

# acm__signer: the code-signing job data plane is platform-blind — a FreeRTOS (JSONEmbedded) signing job Fails because every source object is required to be a .zip, and the signed object is always a zip instead of the JSON signature envelope

> _Note: this issue was identified against the code base at commit `9b33fe85146bd3bbe46eba4fc9a11b4454790ee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSigningJob

## Description
The signing-job data plane of the signer crate implements exactly ONE signing image format — the AWS Lambda zip-archive one — and applies it to every signing platform. A signing job started on a profile whose platform publishes `JSONEmbedded` (the two AmazonFreeRTOS platforms) therefore never succeeds, and could not produce the right artifact even if it did. 2 causes, both grounded in the single failing check acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate.

Cause 1 of 2: the source object is required to be a readable zip archive on EVERY platform, so a raw FreeRTOS firmware image signs nothing.
AWS: Smithy: StartSigningJob.source -> Source, documented as "The S3 bucket that contains the object to sign or a BLOB that contains your raw code"; DescribeSigningJob returns status (SigningStatus) and statusReason. The catalog the emulator itself publishes marks AmazonFreeRTOS-Default / AmazonFreeRTOS-TI-CC3220SF with signingImageFormat defaultFormat `JSONEmbedded` (not `JSONDetached` as AWSLambda-SHA384-ECDSA), i.e. the source for those platforms is a raw firmware binary that gets EMBEDDED in a signature envelope — there is no archive to open. Recorded behavior only for the end state: a FreeRTOS job over a raw binary object in a versioned S3 bucket reaches DescribeSigningJob status `Succeeded` with a signedObject under the requested destination prefix and no statusReason.
Emulator: the job settles `Failed` with statusReason "The source object is not a valid zip archive: invalid Zip archive: Could not find EOCD" — the fixed text "The source object is not a valid zip archive: " plus the zip reader's own words as the variable tail. No signedObject is reported. Nothing about the profile's platform is consulted before the archive is opened.
Why: a client that signs device firmware (the entire FreeRTOS/IoT code-signing workflow, including the ACM-imported-certificate flow) gets a permanently Failed job for a request AWS completes, and never receives a signed image. The failure is reported as a caller fault ("not a valid zip archive") for a source object that is exactly what the platform expects.
Fix: the signing-job work in the signer crate's code-signing state module — the source-reading/entry-parsing step must be selected by the profile's platform signing image format rather than hardcoded to the zip reader; the platform catalog already carries the format.
Traces: acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate

Cause 2 of 2: the signed object is always a zip carrying an added signature entry, ignoring the platform's signingImageFormat, so a `JSONEmbedded` platform's artifact has the wrong form.
AWS: the platform entry for AmazonFreeRTOS-Default publishes encryptionAlgorithms [ECDSA, RSA] and hashAlgorithms [SHA256] with image format `JSONEmbedded`. Recorded behavior only: the object written at destination.s3 for such a job is a single JSON document whose members are `payload` (base64 of the UNCHANGED source bytes), `rawPayloadSize` (the source object's byte length), `signatureAlgorithm` ("SHA256withECDSA" — hash + "with" + encryption algorithm of the platform/profile, so it varies by platform, e.g. SHA1withRSA on AmazonFreeRTOS-TI-CC3220SF) and `signature` (base64 of the signature made with the signing material's private key over the raw payload bytes, verifying against the ACM-imported certificate's public key and NOT verifying over altered bytes). DescribeSigningJob for a certificate-based job reports signingMaterial = the profile's certificateArn, platformId = the profile's platform, and carries NO signatureExpiresAt.
Emulator: the artifact is assembled unconditionally as a zip of the source archive's entries plus one extra entry holding the envelope (the AWSLambda `JSONDetached` shape), so a JSONEmbedded job would publish an artifact no FreeRTOS/OTA consumer can parse. Masked today by Cause 1 — the job never gets that far — but it is the second half of the same platform-blindness and a fix to Cause 1 alone leaves the check failing at the envelope assertions.
Why: a device-side verifier reads `payload`/`signature`/`signatureAlgorithm` out of a JSON envelope; handed a zip it cannot verify or flash the image, so the whole OTA handoff this workflow exists for breaks.
Fix: the same code-signing state module — the artifact assembly must branch on the platform's signing image format (and on any overrides.signingImageFormat the profile carries), emitting the embedded-JSON envelope for `JSONEmbedded` and the archive-plus-entry form only for the formats that take it; the signatureAlgorithm string must be derived from the profile's hash and encryption algorithms.
Traces: acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate

Note on scope: no open issue covers this. 20261229T122240Z-signer-startsigningjob-refusals-diverge-2-causes-a-canceled.md covers StartSigningJob REFUSALS (canceled/unknown profile error classification), not the job's work or artifact form; the ACM half of this check (import_certificate ARN shape, InUseBy listing the profile, ResourceInUseException on delete, ResourceNotFoundException after cancel+delete) is not reached but is not itself diverging as far as it ran.

## Evidence
Check acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate, at the assertion `assert job["status"] == "Succeeded"`:

Expected (AWS): DescribeSigningJob -> status "Succeeded", no statusReason, signedObject.s3 = {bucketName: <source bucket>, key: "signed/..."}; GetObject of that key returns a JSON envelope {payload: base64(<raw image>), rawPayloadSize: <len(image)>, signatureAlgorithm: "SHA256withECDSA", signature: base64(<ECDSA/SHA-256 signature over the raw image>)}; job.signingMaterial == {certificateArn: <imported cert ARN>}; job.platformId == "AmazonFreeRTOS-Default"; no signatureExpiresAt member.

Actual (emulator): AssertionError: job ended 'Failed': 'The source object is not a valid zip archive: invalid Zip archive: Could not find EOCD'. No signedObject is reported, so nothing is written at the destination prefix.

The source object is a raw firmware image (b"\x7fFW-image:" + bytes(range(64)) + b":end"), uploaded to a versioned bucket and named by bucketName/key/version; the profile is created with platformId "AmazonFreeRTOS-Default", signingMaterial.certificateArn pointing at an ACM-imported code-signing certificate, and signingParameters {certname: "/device/publisher.pem"}. StartSigningJob itself returns 200 with a UUID jobId and the correct jobOwner; the divergence is entirely in the job's work.

In the checkout, services/service-com-amazonaws-signer-wallabyservice/src/state/code_signing.rs:248 (`source_entries`) opens every source with `zip::ZipArchive::new` and :428 (`not_an_archive`) words the exact statusReason above; :317 (`archive_of`) assembles every artifact as a zip with one added SIGNATURE_ENTRY_NAME entry. services/service-com-amazonaws-signer-wallabyservice/src/ops/start_signing_job.rs:476 (`sign_source_object`) calls that path for any platform whose workflow is CodeSigningJob, having already resolved the profile's platform_id at :353. The published per-platform image format exists in state.rs:2184 (`image_formats: &["JSONEmbedded"]` for AmazonFreeRTOS-Default) and state.rs:2029 (`signing_image_format`) but is never read by the data plane.

## Steps to Reproduce
1. Create a versioned S3 bucket and PutObject a raw (non-zip) firmware image at images/app.bin, keeping the returned VersionId.
2. ACM ImportCertificate a self-signed P-256 certificate with ExtendedKeyUsage code-signing, plus its PKCS#8 private key.
3. signer PutSigningProfile with platformId "AmazonFreeRTOS-Default", signingMaterial.certificateArn = the imported certificate, signingParameters {certname: "/device/publisher.pem"}.
4. signer StartSigningJob with source.s3 = {bucketName, key: "images/app.bin", version}, destination.s3 = {bucketName, prefix: "signed/"}, a fresh clientRequestToken, and that profileName.
5. Poll DescribeSigningJob until status is terminal.
Observed: status "Failed", statusReason "The source object is not a valid zip archive: invalid Zip archive: Could not find EOCD", no signedObject.
Expected: status "Succeeded" with signedObject.s3 under the "signed/" prefix, and GetObject of that key returning the JSON envelope described above whose base64 signature verifies with the imported certificate's public key over the raw image bytes (and fails over altered bytes).
Replay: run_behavioral_suite and re-check acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate.
