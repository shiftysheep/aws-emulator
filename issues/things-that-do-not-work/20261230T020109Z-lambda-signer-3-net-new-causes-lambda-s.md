Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__signer.revoked-job-signature-refused-by-enforce-config-rejected lambda__signer.profile-revocation-splits-packages-at-effective-time-rejected lambda__signer.revoked-layer-signature-refused-on-attach-rejected
Issue-Key: lambda__signer.revoked-job-signature-refused-by-enforce-config-rejected|_refusal#35|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lambda__signer.profile-revocation-splits-packages-at-effective-time-rejected|_refusal#39|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lambda__signer.revoked-layer-signature-refused-on-attach-rejected|_refusal#38|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.signer#WallabyService
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# lambda__signer: 3 net-new causes — Lambda's Enforce code-signing config never consults Signer revocation, so a revoked signature, a profile revoked from a past effectiveTime and a revoked layer all deploy with HTTP 200 instead of CodeVerificationFailedException

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionCode

## Description
Lambda code-signing verification in the emulator checks only that a deployed artifact was signed by a signing profile version listed in the code signing config's AllowedPublishers. It never consults the Signer revocation state of that signature — neither a per-job RevokeSignature, nor a RevokeSigningProfile whose effectiveTime precedes the signature, nor the revocation state of a layer version's signing job. Under CodeSigningPolicies.UntrustedArtifactOnDeployment=Enforce all three deploys must be refused; the emulator serves HTTP 200 and applies the deploy. Three causes, all grounded in the three failing checks below.

Cause 1 of 3: UpdateFunctionCode accepts code whose signing job's signature was explicitly revoked with Signer RevokeSignature.
AWS: Smithy (com-amazonaws-lambda-awsgirapiservice) binds CodeVerificationFailedException (errorKind client, httpError 400) to UpdateFunctionCode (PUT /2015-03-31/functions/{FunctionName}/code). Per https://docs.aws.amazon.com/lambda/latest/dg/configuration-codesigning.html, with UntrustedArtifactOnDeployment=Enforce a deploy of an artifact whose signature was manually revoked is rejected; the recorded refusal is 400 CodeVerificationFailedException with the message "Lambda cannot deploy the function. The signature for the function or layer code was manually revoked. Check the provided signature for <arn>." — the two sentences before "Check the provided signature for" are fixed text, and <arn> is a value from the request/state (for a function-code deploy, the function's own FunctionArn).
Emulator: UpdateFunctionCode returns HTTP 200 with the full FunctionConfiguration (LastUpdateStatus 'InProgress', CodeSha256 moved to the revoked package's hash) after the job carrying the package was revoked via RevokeSignature and Signer's GetRevocationStatus already lists the job ARN in revokedEntities. No error at all is raised.
Why: a client that relies on Enforce as a supply-chain control sees a withdrawn/compromised artifact silently deployed and running. The policy appears configured but has no effect, and the Warn-vs-Enforce distinction the same check exercises collapses — there is no observable difference between the two policies.
Fix: the UpdateFunctionCode handler's code-signing verification step — before applying the new code it must resolve the artifact's signing job in Signer state and refuse with 400 CodeVerificationFailedException when that job carries a revocationRecord and the config's UntrustedArtifactOnDeployment is Enforce (leaving CodeSha256 and the running code untouched).
Traces: lambda__signer.revoked-job-signature-refused-by-enforce-config-rejected

Cause 2 of 3: UpdateFunctionCode ignores a signing-profile revocation's effectiveTime, so a package signed AFTER the effective time still deploys.
AWS: per https://docs.aws.amazon.com/signer/latest/developerguide/revocation.html, RevokeSigningProfile revokes the profile version from effectiveTime onward: signatures the profile produced at or after that instant are untrusted, signatures it produced before it remain trusted. Under Enforce, deploying a package signed after the effective time is refused 400 CodeVerificationFailedException with the same message class as Cause 1 (fixed text as quoted there; <arn> taken from the request/state — the function's FunctionArn), while deploying a package signed before it succeeds and ends LastUpdateStatus 'Successful'. Smithy: CodeVerificationFailedException, client error, httpError 400, bound to UpdateFunctionCode.
Emulator: after RevokeSigningProfile with an effectiveTime between the earlier and the later signing job — and with Signer itself reporting status 'Revoked', the matching revocationRecord.revocationEffectiveFrom, and the profile version ARN in GetRevocationStatus.revokedEntities — UpdateFunctionCode with the later-signed package answers HTTP 200 and applies it. The effective-time split is not evaluated at all on the deploy path.
Why: a client that rotates a compromised key by revoking the profile from the moment of compromise gets no protection: every artifact the compromised key signed still deploys, so the revocation is cosmetic. The time-split semantics, the only reason effectiveTime exists, are unobservable.
Fix: the UpdateFunctionCode handler's code-signing verification step — compare the artifact's signing-job signature timestamp against the signing profile version's revocationRecord.revocationEffectiveFrom held in Signer state, and refuse 400 CodeVerificationFailedException for signatures at or after it under Enforce while still admitting earlier ones.
Traces: lambda__signer.profile-revocation-splits-packages-at-effective-time-rejected

Cause 3 of 3: UpdateFunctionConfiguration attaches a layer version whose signing job was revoked instead of refusing it.
AWS: Smithy binds CodeVerificationFailedException (client, httpError 400) to UpdateFunctionConfiguration (PUT /2015-03-31/functions/{FunctionName}/configuration) as well. Per https://docs.aws.amazon.com/lambda/latest/dg/configuration-codesigning.html the code signing config covers layer code too: under Enforce, attaching a layer version whose signature was revoked is refused 400 CodeVerificationFailedException with the message "Lambda cannot deploy the function. The signature for the function or layer code was manually revoked. Check the provided signature for <arn>." — here the variable <arn> is the LAYER VERSION ARN named in the request's Layers, not the function ARN — and the function keeps its previously attached layer.
Emulator: after RevokeSignature on the layer package's signing job (Signer reports the revocationRecord and lists the job ARN in revokedEntities), UpdateFunctionConfiguration with Layers=[<revoked layer version ARN>] answers HTTP 200 and swaps the layer in.
Why: a layer is shared code with a wide blast radius; a client that withdraws a bad layer version by revoking its signature still has it attached to and executing inside every Enforce-protected function.
Fix: the UpdateFunctionConfiguration handler's code-signing verification step — resolve each requested layer version's signing job in Signer state and refuse 400 CodeVerificationFailedException naming the layer version ARN when it is revoked and the config is Enforce, leaving the existing Layers list in place.
Traces: lambda__signer.revoked-layer-signature-refused-on-attach-rejected

No open issue covers this surface: 20261229T142911Z-cloudwatch-lambda-the-aws-lambda-signaturevalidationerrors-metric-is.md is adjacent (it covers the missing AWS/Lambda SignatureValidationErrors datapoint on a WARN deploy) but is about metric emission, not about refusing the deploy.

## Evidence
Cause 1 — lambda__signer.revoked-job-signature-refused-by-enforce-config-rejected:
  Expected: UpdateFunctionCode(FunctionName=<fn>, ZipFile=<package signed by the revoked job>) -> 400 CodeVerificationFailedException, Message = "Lambda cannot deploy the function. The signature for the function or layer code was manually revoked. Check the provided signature for <fn_arn>."; CodeSha256 unchanged, the trusted package still running.
  Actual: HTTPStatusCode 200 with the FunctionConfiguration body; harness: AssertionError: expected a refusal, but the call succeeded: {... 'HTTPStatusCode': 200 ... 'LastUpdateStatus': 'InProgress', 'SigningJobArn': 'arn:aws:signer:<region>:<account>:/signing-jobs/<job-id>' ...}. The preceding DescribeSigningJob showed revocationRecord.reason == 'package withdrawn' and GetRevocationStatus already listed the job ARN in revokedEntities, so Signer state was correct — Lambda never read it.

Cause 2 — lambda__signer.profile-revocation-splits-packages-at-effective-time-rejected:
  Expected: after RevokeSigningProfile(effectiveTime=<between the two jobs>), UpdateFunctionCode with the later-signed package -> 400 CodeVerificationFailedException with the same message (variable part = the function ARN), CodeSha256 held at the earlier package; the earlier-signed package then deploys to LastUpdateStatus 'Successful'.
  Actual: HTTPStatusCode 200; harness: AssertionError: expected a refusal, but the call succeeded: {... 'HTTPStatusCode': 200 ... 'CodeSha256': '<late package hash>' ...}. GetSigningProfile already reported status 'Revoked' and the exact revocationEffectiveFrom requested, and GetRevocationStatus listed the profile version ARN as revoked.

Cause 3 — lambda__signer.revoked-layer-signature-refused-on-attach-rejected:
  Expected: UpdateFunctionConfiguration(FunctionName=<fn>, Layers=[<withdrawn layer version arn>]) -> 400 CodeVerificationFailedException, Message = "Lambda cannot deploy the function. The signature for the function or layer code was manually revoked. Check the provided signature for <withdrawn layer version arn>."; GetFunctionConfiguration still reports only the kept layer.
  Actual: HTTPStatusCode 200; harness: AssertionError: expected a refusal, but the call succeeded: {... 'HTTPStatusCode': 200 ... 'Layers': [{'Arn': 'arn:aws:lambda:<region>:<account>:layer:<layer>:2', ...}] ...} — the revoked layer version was attached.

## Steps to Reproduce
Common setup for all three causes:
1. Create a versioned S3 bucket and an IAM role assumable by lambda.amazonaws.com.
2. signer.PutSigningProfile(platformId='AWSLambda-SHA384-ECDSA') and note profileVersionArn / profileVersion.
3. lambda.CreateCodeSigningConfig(AllowedPublishers={SigningProfileVersionArns:[<profileVersionArn>]}, CodeSigningPolicies={UntrustedArtifactOnDeployment:'Enforce'}).
4. Sign zip packages with signer.StartSigningJob against that profile and download the signed objects.

Cause 1: CreateFunction with the first signed package and CodeSigningConfigArn=<csc>, wait Active. signer.RevokeSignature(jobId=<second package's job>). Poll GetRevocationStatus until the job ARN appears in revokedEntities. Call lambda.UpdateFunctionCode(FunctionName=<fn>, ZipFile=<second package>) -> emulator answers 200; AWS answers 400 CodeVerificationFailedException.

Cause 2: sign a first, second and (after the Signer clock advances a few seconds) a 'late' package with the same profile. CreateFunction with the first package under the Enforce config. signer.RevokeSigningProfile(profileName, profileVersion, effectiveTime=<instant between the second job's completedAt and the late job's createdAt>). Confirm GetSigningProfile reports status 'Revoked' with that revocationEffectiveFrom. Call lambda.UpdateFunctionCode(FunctionName=<fn>, ZipFile=<late package>) -> emulator answers 200; AWS answers 400 CodeVerificationFailedException. Then UpdateFunctionCode with the second (pre-effective-time) package, which must succeed on both.

Cause 3: sign a function package and two layer packages ('kept', 'withdrawn'); PublishLayerVersion both under one layer name. signer.RevokeSignature(jobId=<withdrawn layer's job>) and poll GetRevocationStatus until its job ARN is listed. CreateFunction with the function package, CodeSigningConfigArn=<csc> and Layers=[<kept layer version arn>], wait Active. Call lambda.UpdateFunctionConfiguration(FunctionName=<fn>, Layers=[<withdrawn layer version arn>]) -> emulator answers 200 and swaps the layer; AWS answers 400 CodeVerificationFailedException and keeps the kept layer.
