Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.activate-certificate-authority-before-distribution-complete-rejected eks.activate-certificate-authority-wrong-state-rejected eks.certificate-authority-premature-activation-rejected eks.create-certificate-authority-out-of-range-validity-rejected eks.concurrent-certificate-authority-delete-during-activation-conflict eks.certificate-authority-activate-before-distribution-complete-rejected eks.delete-certificate-authority-repeated-token-returns-the-first-update
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.activate-certificate-authority-before-distribution-complete-rejected|_error#13|AssertionError|raise AssertionError("call succeeded but was expected to fail")
Issue-Key: eks.activate-certificate-authority-wrong-state-rejected|_expect_error#7|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: eks.certificate-authority-premature-activation-rejected|_error#7|AssertionError|raise AssertionError(f"expected this call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: eks.create-certificate-authority-out-of-range-validity-rejected|run#14|AssertionError|assert code == "ResourceInUseException", f"expected ResourceInUseException, got {code}"
Issue-Key: eks.concurrent-certificate-authority-delete-during-activation-conflict|run#23|AssertionError|assert mid_flight["signingStatus"] == "ACTIVATING", (
Issue-Key: eks.certificate-authority-activate-before-distribution-complete-rejected|run#10|AssertionError|raise AssertionError(
Issue-Key: eks|DeleteCertificateAuthority|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# eks: 4 net-new causes — certificate-authority updates are neither serialised nor asynchronous

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ActivateCertificateAuthority

## Description
Four net-new root causes in the EKS certificate-authority surface. All of them share one shape: the emulator treats a CertificateAuthorityUpdate as an instantaneous, unguarded mutation, where EKS runs it as one asynchronous cluster update that holds the cluster while it is in flight. None of these checks is marked ALREADY FILED or OWNED in the suite report; the open issues 20261228T050623Z-eks-4-net-new-causes-the-published-oidc.md and 20261229T083346Z-eks-3-net-new-causes-the-published-oidc.md cover the OIDC issuer and DeleteCertificateAuthority-in-use, not the causes below.

Cause 1 of 4: ActivateCertificateAuthority is not gated on the cluster's in-flight update.
AWS: Smithy (com-amazonaws-eks-awswesleyfrontend) models ActivateCertificateAuthority POST /clusters/{clusterName}/certificate-authorities/{certificateAuthorityId}/activate with ResourceInUseException (409) on the service-common error set, and CreateCertificateAuthority returns an `update` that is `InProgress`. Only one cluster update may be open at a time, so activating a successor CA while its append update is still InProgress is refused with ResourceInUseException and the message "Cannot CertificateAuthorityUpdate because cluster <clusterName> currently has update <updateId> in progress" — fixed text "Cannot CertificateAuthorityUpdate because cluster " / " currently has update " / " in progress", with the cluster name from the request and the update id from the open update; the CA stays signingStatus NOT_USED with no activatedAt.
Emulator: the call returns HTTP 200 with a fresh update (`{'update': {'status': 'InProgress', 'type': 'CertificateAuthorityUpdate', 'params': [{'type': 'SigningStatus', 'value': 'IN_USE'}]}, 'certificateAuthority': {'signingStatus': 'ACTIVATING', ...}}`) — no refusal at all.
Why: a client that appends a successor CA and then activates it immediately believes both updates were accepted; on AWS the second call is a 409 it must retry after the append settles. Rotation code written against the emulator skips the wait and, on real AWS, fails.
Fix: the ActivateCertificateAuthority handler's validation, which must consult the cluster's open-update state before admitting a CertificateAuthorityUpdate.
Traces: eks.activate-certificate-authority-before-distribution-complete-rejected, eks.activate-certificate-authority-wrong-state-rejected, eks.certificate-authority-premature-activation-rejected.

Cause 2 of 4: CreateCertificateAuthority answers the wrong error code for the same conflict.
AWS: Smithy models ResourceInUseException (409) on CreateCertificateAuthority. A second CreateCertificateAuthority while the first successor's cluster update is in flight is refused ResourceInUseException with the same message template as Cause 1, and the CA set is left unchanged (still exactly two CAs).
Emulator: the call is refused, but with code InvalidRequestException.
Why: callers branch on the error code — ResourceInUseException is the retry-after-settle signal, InvalidRequestException reads as a permanently bad request, so a client gives up instead of retrying.
Fix: the CreateCertificateAuthority handler's refusal path (error classification plus the message template).
Traces: eks.create-certificate-authority-out-of-range-validity-rejected ("expected ResourceInUseException, got InvalidRequestException").

Cause 3 of 4: CA signingStatus/distributionStatus settle synchronously, so the intermediate states are never observable.
AWS: recorded behavior only for the timing; the model's CertificateAuthoritySummary carries signingStatus and distributionStatus precisely because they move through intermediate values — a freshly appended successor is NOT_USED with distribution still in progress, and an activation in flight reads signingStatus ACTIVATING until its update completes.
Emulator: a just-appended successor already reads distributionStatus 'COMPLETE', and a CA whose activation update is still open reads signingStatus 'IN_USE' instead of 'ACTIVATING'.
Why: no client can observe or wait on CA rotation; polling loops that wait for ACTIVATING/COMPLETE transitions, and any test of the pre-COMPLETE refusal, cannot be written against the emulator.
Fix: the certificate-authority state in the EKS cluster state machine — transitions must be driven by the update's completion, not applied at request time.
Traces: eks.concurrent-certificate-authority-delete-during-activation-conflict ("expected ca_b's own signingStatus to read ACTIVATING while its activation update is in flight, got 'IN_USE'"), eks.certificate-authority-activate-before-distribution-complete-rejected ("successor CA distributed to the trust bundle faster than this check could race it").

Cause 4 of 4: DeleteCertificateAuthority is not idempotent on clientRequestToken.
AWS: Smithy models DeleteCertificateAuthority DELETE /clusters/{clusterName}/certificate-authorities/{certificateAuthorityId} with clientRequestToken bound as an httpQuery parameter and carrying @idempotencyToken. A repeat of the same delete with the same token returns the FIRST update, not an error.
Emulator: the repeated call is refused ResourceNotFoundException "Certificate authority <certificateAuthorityId> not found for cluster <clusterName>" (fixed text "Certificate authority " / " not found for cluster ", ids from the request) — the CA was already removed outright and the token was never recorded.
Why: a client that retries a delete after a timeout (the exact case idempotency tokens exist for) gets a 404 instead of the original update, and cannot distinguish its own retry from a CA that never existed.
Fix: the DeleteCertificateAuthority handler — record the clientRequestToken with the update it created and replay that update for a repeat of the same token.
Traces: eks.delete-certificate-authority-repeated-token-returns-the-first-update.

## Evidence
Cause 1 — eks.activate-certificate-authority-wrong-state-rejected: "AssertionError: expected the call to be rejected, but it SUCCEEDED and returned {'ResponseMetadata': {'HTTPStatusCode': 200 ...}, 'update': {'status': 'InProgress', 'type': 'CertificateAuthorityUpdate', 'params': [{'type': 'SigningStatus', 'value': 'IN_USE'}]}, 'certificateAuthority': {'signingStatus': 'ACTIVATING', 'distributionStatus': 'COMPLETE'}}". Expected: ResourceInUseException / "Cannot CertificateAuthorityUpdate because cluster <name> currently has update <id> in progress".
Cause 2 — eks.create-certificate-authority-out-of-range-validity-rejected: "AssertionError: expected ResourceInUseException, got InvalidRequestException".
Cause 3 — eks.concurrent-certificate-authority-delete-during-activation-conflict: "AssertionError: expected ca_b's own signingStatus to read ACTIVATING while its activation update is in flight, got 'IN_USE'"; eks.certificate-authority-activate-before-distribution-complete-rejected: the successor's distributionStatus was COMPLETE before the check could observe it in flight.
Cause 4 — eks.delete-certificate-authority-repeated-token-returns-the-first-update: "botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DeleteCertificateAuthority operation: Certificate authority 8c81372d-... not found for cluster sim2real-eks-..." (ids are per-run values filling the template, not requirements).

## Steps to Reproduce
1. CreateCluster and wait for ACTIVE.
2. CreateCertificateAuthority(clusterName) — note the returned update id and that update.status is InProgress.
3. While that update is open, call ActivateCertificateAuthority(clusterName, certificateAuthorityId=<successor>) → emulator answers 200; AWS answers 409 ResourceInUseException "Cannot CertificateAuthorityUpdate because cluster <name> currently has update <id> in progress" (Cause 1).
4. In the same window call CreateCertificateAuthority(clusterName) again → emulator answers InvalidRequestException; AWS answers ResourceInUseException (Cause 2).
5. DescribeCertificateAuthority on the successor immediately after step 2/3 → distributionStatus is already COMPLETE and signingStatus jumps to IN_USE instead of ACTIVATING (Cause 3).
6. DeleteCertificateAuthority(clusterName, certificateAuthorityId, clientRequestToken=T), then repeat the identical call with the same T → emulator answers ResourceNotFoundException; AWS replays the first update (Cause 4).
