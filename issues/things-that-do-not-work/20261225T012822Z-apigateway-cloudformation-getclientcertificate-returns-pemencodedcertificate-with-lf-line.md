Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip
Issue-Key: apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip|run#12|AssertionError|assert cert["pemEncodedCertificate"].startswith("-----BEGIN CERTIFICATE-----\r\n"), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 8d04428dbe43c4f5f68479a6bf0518631fca3cd4

# apigateway__cloudformation: GetClientCertificate returns pemEncodedCertificate with LF line endings instead of AWS's CRLF-separated PEM

> _Note: this issue was identified against the code base at commit `8d04428dbe43c4f5f68479a6bf0518631fca3cd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetClientCertificate

## Description
Cause 1 of 1: the PEM document API Gateway returns for a client certificate is rendered with bare LF line separators, not AWS's CRLF.

AWS: Smithy: apigateway ClientCertificate member `pemEncodedCertificate` — "The PEM-encoded public key of the client certificate, which can be used to configure certificate authentication in the integration endpoint." The model constrains only the type, so the line-ending is recorded behavior only: API Gateway emits the PEM armor and its base64 body joined with CRLF, i.e. the value begins with the fixed text `-----BEGIN CERTIFICATE-----\r\n` and every subsequent line is likewise CRLF-terminated through `-----END CERTIFICATE-----`. The armor strings and the separator are fixed text; only the base64 body is a per-certificate value. This holds for the value returned by GenerateClientCertificate, GetClientCertificate and GetClientCertificates alike, including a certificate created by CloudFormation as AWS::ApiGateway::ClientCertificate.

Emulator: GetClientCertificate on the certificate the stack created returns a value starting `-----BEGIN CERTIFICATE-----\nMIIDCDCCAfCg…` — LF-separated. Everything else in the round trip (the Ref matching the listed id, the description, expirationDate > createdDate, and the NotFoundException "Invalid client certificate id specified" after the stack delete) is correct, so the defect is confined to how the PEM text is serialized.

Why: a client that takes the returned PEM at face value gets a document whose bytes differ from AWS's. Anything that compares, hashes, signs or length-checks the PEM (truststore bundles assembled by concatenation, fingerprints computed over the exact text, fixtures that pin the first line) diverges, and a backend that is configured with this text for certificate authentication is given different bytes than AWS would have given it.

Fix: the apigateway client-certificate generator/serializer — wherever the generated X.509 certificate is PEM-encoded for the ClientCertificate `pemEncodedCertificate` member (shared by GenerateClientCertificate, GetClientCertificate, GetClientCertificates and the CloudFormation AWS::ApiGateway::ClientCertificate handler). It should join the armor and base64 lines with \r\n.

Traces: apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip (assertion at check line 188: `cert["pemEncodedCertificate"].startswith("-----BEGIN CERTIFICATE-----\r\n")`).

## Evidence
Expected: GetClientCertificate(clientCertificateId=<Ref of the AWS::ApiGateway::ClientCertificate>) returns pemEncodedCertificate beginning with the fixed text `-----BEGIN CERTIFICATE-----\r\n`, a CRLF-separated PEM.
Actual: AssertionError: pemEncodedCertificate '-----BEGIN CERTIFICATE-----\nMIIDCDCCAfCg' — LF-separated (the base64 body shown is this run's certificate, not part of the requirement).

## Steps to Reproduce
1. CreateStack with a template containing one resource `ClientCertificate` of Type AWS::ApiGateway::ClientCertificate with Properties {"Description": <unique description>} and Output ClientCertificateRef = {"Ref": "ClientCertificate"}.
2. Wait for CREATE_COMPLETE and read the ClientCertificateRef output.
3. Call apigateway GetClientCertificate(clientCertificateId=<that ref>).
4. Inspect pemEncodedCertificate: it starts with '-----BEGIN CERTIFICATE-----\n' where AWS starts it with '-----BEGIN CERTIFICATE-----\r\n'.
