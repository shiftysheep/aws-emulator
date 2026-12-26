Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.acm-certificate-on-two-stages-delete-rejected-until-the-last-stage-is-deleted acm__apigateway.client-certificate-delete-and-update-on-a-stage-acm-arn-rejected
Issue-Key: acm__apigateway|UpdateStage|BadRequestException
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__apigateway: UpdateStage refuses an ACM certificate ARN for /clientCertificateId with BadRequestException "Invalid client certificate id specified"

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
Cause 1 of 1: a REST stage cannot be given an ACM certificate as its client certificate.
AWS: recorded behavior only (documented at apigateway/rest-api-acm-client-certificates). UpdateStage with patchOperations [{op: replace, path: /clientCertificateId, value: <acm certificate arn>}] is accepted; GetStage then reports clientCertificateId equal to that ARN, ACM reports the stage as a user of the certificate (DeleteCertificate is refused ResourceInUseException "Certificate <arn> is in use."), and UpdateClientCertificate/DeleteClientCertificate on that ARN answer NotFoundException while the stage keeps the association.
Emulator: the UpdateStage call itself is refused HTTP 400 BadRequestException "Invalid client certificate id specified" — the handler only accepts a six-character generated client-certificate id, so every scenario that attaches an ACM certificate to a stage stops at its first call and neither the ACM in-use linkage nor the NotFound behaviour of the client-certificate operations can be reached.
Why: a client following AWS's ACM-backed mTLS flow for REST APIs cannot configure a stage at all, and the ACM certificate never becomes in-use, so it is deletable when AWS would refuse the delete.
Fix: the clientCertificateId patch handling in the apigateway UpdateStage handler (accept an ACM certificate ARN and record the stage in ACM's in-use set).
Traces: acm__apigateway.acm-certificate-on-two-stages-delete-rejected-until-the-last-stage-is-deleted, acm__apigateway.client-certificate-delete-and-update-on-a-stage-acm-arn-rejected.

The open issue 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md describes a similar clientCertificateId refusal on the apigateway service; it does not carry these two acm__apigateway check keys, so they are filed here.

## Evidence
botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the UpdateStage operation: Invalid client certificate id specified — raised while replacing /clientCertificateId with an ACM certificate ARN on a freshly deployed stage. AWS accepts this call (HTTP 200) and GetStage then reports clientCertificateId = the ACM ARN.

## Steps to Reproduce
1. ImportCertificate into ACM and note the certificate ARN.
2. CreateRestApi, put a MOCK GET method/integration on /, CreateDeployment and a stage.
3. UpdateStage(restApiId=<id>, stageName=<stage>, patchOperations=[{op: 'replace', path: '/clientCertificateId', value: <acm arn>}]) — the emulator answers 400 BadRequestException 'Invalid client certificate id specified'.
4. Expected: HTTP 200; GetStage reports the ACM ARN; acm DeleteCertificate is then refused ResourceInUseException, and apigateway UpdateClientCertificate/DeleteClientCertificate on that ARN answer NotFoundException.
