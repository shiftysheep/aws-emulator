Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-call-with-bearer-token iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-put-trace-segments
Issue-Key: iam|CreateServiceSpecificCredential|NoSuchEntity
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.xray#AWSXRay
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# CreateServiceSpecificCredential rejects xray.amazonaws.com as an unsupported service

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServiceSpecificCredential

## Description
Cause 1 of 1: the IAM service-specific-credential service list does not include X-Ray.
AWS: `xray.amazonaws.com` is a supported ServiceName for CreateServiceSpecificCredential — IAM mints the API-key style credential (returning ServiceSpecificCredential with its ServiceUserName/ServicePassword or API-key equivalent, HTTP 200), which is what a client then presents as a bearer token to the X-Ray OTLP traces endpoint. Smithy (iam): CreateServiceSpecificCredential models NoSuchEntityException (awsQueryError `NoSuchEntity`, HTTP 404) for an unsupported service, so the shape is right but X-Ray is not an unsupported service.
Emulator: the call is refused with HTTP 404, error code `NoSuchEntity` and the message `No such service xray.amazonaws.com is supported for Service Specific Credentials`. Because no credential can be minted, both X-Ray bearer-token checks are blocked before they reach their subject (the OTLP endpoint's rejection of an API key whose user lacks xray:PutTraceSegments or the bearer-token call permission).
Why: the entire X-Ray API-key / bearer-token flow is unreachable — a client cannot create the credential at all, and the error it gets says the service does not exist rather than that something is unimplemented.
Fix: the supported-service table the iam CreateServiceSpecificCredential handler consults (it must accept xray.amazonaws.com and mint the credential).
Traces: iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-call-with-bearer-token, iam__xray.otlp-traces-endpoint-rejects-an-api-key-whose-user-lacks-put-trace-segments.

## Evidence
Expected (AWS): HTTP 200 with the minted ServiceSpecificCredential for ServiceName `xray.amazonaws.com`.
Actual (emulator): `NoSuchEntityException: An error occurred (NoSuchEntity) when calling the CreateServiceSpecificCredential operation: No such service xray.amazonaws.com is supported for Service Specific Credentials`.

## Steps to Reproduce
1. Create an IAM user.
2. Call CreateServiceSpecificCredential with UserName set to that user and ServiceName `xray.amazonaws.com`.
3. Observe HTTP 404 NoSuchEntity instead of a minted credential.
