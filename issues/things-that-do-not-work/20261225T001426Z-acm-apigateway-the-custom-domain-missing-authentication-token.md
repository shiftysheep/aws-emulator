Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|run#29|AssertionError|assert got == want, f"an unmapped path on the custom domain answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 87f7f0026556b192785a4abb0e989ece9f2e43d7

# acm__apigateway: the custom-domain MISSING_AUTHENTICATION_TOKEN gateway response is still served without its terminating newline

> _Note: this issue was identified against the code base at commit `87f7f0026556b192785a4abb0e989ece9f2e43d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: a GET to a REGIONAL REST custom domain on a path that matches no base-path mapping is answered with the MISSING_AUTHENTICATION_TOKEN gateway response, but the emulator serves the body without its terminating LF. Failing check: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

NOTE ON PRIOR FILINGS: the resolved issue 20261219T194101Z-acm-apigateway-the-missing-authentication-token-gateway-response.md described exactly this cause and is marked fixed, yet the check still fails byte-identically, so the defect is not closed. The open issue 20261222T180212Z-apigateway-2-net-new-causes-the-default-missing.md covers the same renderer on the execute-api host under the `apigateway` heading; it does not carry this check's replay key and the suite does not mark this check as owned by it, so this is filed separately — if one renderer serves both the execute-api host and the custom-domain leg, the two should be closed together.

AWS: recorded behavior only for the body bytes. The Smithy model (services/service-com-amazonaws-apigateway-backplanecontrolservice) covers the gateway-response surface — PutGatewayResponse.responseType targets GatewayResponseType, whose enum values include MISSING_AUTHENTICATION_TOKEN — but it does not model the default body bytes. The recording shows that an unmapped path on a REST custom domain is answered HTTP 403 with header x-amzn-ErrorType: MissingAuthenticationTokenException and body `{"message":"Missing Authentication Token"}` followed by exactly one LF. Message rule: the JSON object is entirely FIXED text for this error class — there is no variable part taken from the request or from state — and the single terminating LF is part of what AWS serves (43 bytes total).

Emulator: the same request is answered 403 with the same status and the same x-amzn-ErrorType header, but the body is `{"message":"Missing Authentication Token"}` with no trailing LF (42 bytes). Replay output: `an unmapped path on the custom domain answered (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), expected (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n')`.

Why: a client that compares the gateway-response body byte-for-byte, hashes it, or reads Content-Length / $context.responseLength sees one byte fewer than AWS serves. Any fixture pinned to the AWS body fails, and a length-sensitive consumer (an access-log responseLength assertion, a checksum, a proxy buffering on Content-Length) is off by one. Because the status and the error type are already correct, the divergence is invisible until a byte-exact comparison is made.

Fix: the gateway-response serializer on the custom-domain leg of the execute-api invoke path in the apigateway crate. Every default GatewayResponseType body must be terminated with a single LF, whether the request arrives on the execute-api host or on a custom domain, and the reported body length must count that byte.

Traces: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

## Evidence
Check acm__apigateway.rest-custom-domain-base-path-routing-at-runtime [mismatch]
  AssertionError: an unmapped path on the custom domain answered (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), expected (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n')

  Expected (real AWS): status 403; x-amzn-ErrorType: MissingAuthenticationTokenException; body '{"message":"Missing Authentication Token"}' + LF (43 bytes)
  Actual (emulator):   status 403; x-amzn-ErrorType: MissingAuthenticationTokenException; body '{"message":"Missing Authentication Token"}' (42 bytes)
  Difference: the single trailing LF only. Status and error type match.

  Fixed-text / variable split: the whole JSON object is fixed text for the MISSING_AUTHENTICATION_TOKEN gateway response; nothing in it is derived from the request or from emulator state, so no per-run value is involved in this comparison.

  All other legs of the same check pass: the empty base path routes to API A, base path v2 routes to API B at /x, $context.domainName/domainPrefix resolve to the custom name, and GetBasePathMappings lists exactly the two mappings.

## Steps to Reproduce
1. ImportCertificate an ACM certificate whose subject/SAN is the custom domain name.
2. apigateway CreateDomainName for a REGIONAL REST custom domain with regionalCertificateArn set to that certificate and securityPolicy TLS_1_2; wait for domainNameStatus AVAILABLE.
3. CreateRestApi (REGIONAL) with a MOCK-backed GET /x method and CreateDeployment to stage 'live'.
4. CreateBasePathMapping on the custom domain for the empty base path to that API/stage (and optionally a second API under base path 'v2').
5. Issue an HTTPS GET to the published regionalDomainName with the custom domain as SNI and Host, on a path matching no mapping (e.g. /v3/x).
6. AWS answers 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' terminated by a single LF. The emulator answers the same status and header with the LF omitted.
