Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500
Issue-Key: apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500|run#29|AssertionError|assert answers == want, f"the failing integrations answered {answers!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.s3#AmazonS3
Issue-Commit: 012f4ac0c85e9ad844763f3d23dec2c71d527554

# apigateway__s3: an HTTP_PROXY integration whose backend certificate does not name the target host is proxied through instead of answering 500 InternalServerErrorException, and insecureSkipVerification is treated as disabling hostname validation

> _Note: this issue was identified against the code base at commit `012f4ac0c85e9ad844763f3d23dec2c71d527554`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegration

## Description
Cause 1 of 1: the REST data plane performs no backend TLS identity check on an HTTP_PROXY integration, so a request to an HTTPS backend whose certificate does not name the target host is forwarded and the backend's own answer is returned to the caller, and setting tlsConfig.insecureSkipVerification does not change that.
Check: apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500
AWS: Smithy: PutIntegration input carries `tlsConfig` -> TlsConfig, whose only member `insecureSkipVerification` (Boolean, default false) is documented as making API Gateway skip verification that the integration endpoint's certificate is issued by a SUPPORTED CERTIFICATE AUTHORITY, while "API Gateway still performs basic certificate validation, which includes checking the certificate's expiration date, HOSTNAME, and presence of a root certificate authority". Recorded behavior: when the integration URI names a host the backend certificate does not cover (an S3 virtual-hosted-style URL for a bucket whose name contains a dot, so it falls outside the regional wildcard certificate), the gateway cannot complete the handshake and answers HTTP 500 with header x-amzn-ErrorType: InternalServerErrorException and body `{"message": "Internal server error"}` — the same answer it gives for a backend that never responds. `{"message": "Internal server error"}` is the whole fixed text of that body; it has no variable part. Enabling insecureSkipVerification does NOT admit such a certificate: the answer stays 500 / InternalServerErrorException, because hostname validation is still performed.
Emulator: for both the `mismatched` resource (no tlsConfig) and the `skipverify` resource (tlsConfig {"insecureSkipVerification": true}) the gateway completes the connection to the virtual-hosted-style host and relays S3's own refusal to the caller: HTTP 403, no x-amzn-ErrorType header, body `<Error><Code>AccessDenied</Code><Message>Access Denied</Message><RequestId>...</RequestId><HostId>...</HostId></Error>`. Only the `unroutable` resource (http://192.0.2.10/) answered correctly with 500 / InternalServerErrorException / {"message": "Internal server error"}, which shows the integration-failure path exists and is simply never entered for a certificate-identity failure.
Why: a client relying on AWS's behavior treats an HTTP_PROXY backend reached over a certificate that does not name it as an INTEGRATION_FAILURE — a 500 with x-amzn-ErrorType InternalServerErrorException that can be mapped by a gateway response and alerted on. Against the emulator that same misconfiguration is silently successful at the transport layer and the backend's status, headers and XML body leak straight through, so a 403 AccessDenied is indistinguishable from an authorization problem in the caller's own request and the security property that insecureSkipVerification does not waive hostname checking is not reproduced at all.
Fix: the HTTP_PROXY/HTTP integration egress client in the REST data-plane handler — it must verify the backend certificate against the integration URI's host, honour tlsConfig.insecureSkipVerification as "skip CA-chain trust only" (never as "skip hostname"), and convert a TLS identity failure into the integration-failure answer (500, x-amzn-ErrorType: InternalServerErrorException, body {"message": "Internal server error"}) exactly as it already does for an unroutable address.
Traces: apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500. The neighbouring facts in the same check passed and bound this cause: PutIntegration refused only the `.invalid` host (BadRequestException "Invalid HTTP endpoint specified for URI"), the path-style control reached the bucket and answered 403 AccessDenied as expected, and the unroutable address answered 500.

## Evidence
Check apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500, assertion at line 123 of the check:
  AssertionError: the failing integrations answered {...}, expected {...}

Expected (all three):
  mismatched: (500, 'InternalServerErrorException', '{"message": "Internal server error"}')
  skipverify: (500, 'InternalServerErrorException', '{"message": "Internal server error"}')
  unroutable: (500, 'InternalServerErrorException', '{"message": "Internal server error"}')

Actual:
  mismatched: (403, None, '<Error><Code>AccessDenied</Code><Message>Access Denied</Message><RequestId>...</RequestId><HostId>...</HostId></Error>')
  skipverify: (403, None, '<Error><Code>AccessDenied</Code><Message>Access Denied</Message><RequestId>...</RequestId><HostId>...</HostId></Error>')
  unroutable: (500, 'InternalServerErrorException', '{"message": "Internal server error"}')   <- correct

(The RequestId/HostId values in the relayed S3 body are per-run and are not part of the requirement; the divergence is the 403 + absent x-amzn-ErrorType + relayed backend body where AWS answers 500 InternalServerErrorException.)

Smithy citation: PutIntegration.tlsConfig -> TlsConfig.insecureSkipVerification (Boolean, default false), documented as skipping only the supported-CA check while "API Gateway still performs basic certificate validation, which includes checking the certificate's expiration date, hostname, and presence of a root certificate authority".

## Steps to Reproduce
1. CreateBucket for a bucket whose name contains a dot (e.g. `<prefix>.dotted`) with LocationConstraint set to the run region, so `https://<bucket>.s3.<region>.amazonaws.com/` is a host the regional wildcard certificate does not cover.
2. CreateRestApi with endpointConfiguration {"types": ["REGIONAL"]}.
3. Under the root resource create resources and PUT a GET method (authorizationType NONE) plus an HTTP_PROXY integration with integrationHttpMethod GET and timeoutInMillis 5000 for each of:
   - `pathstyle`  -> https://s3.<region>.amazonaws.com/<bucket>/   (control; certificate names the host)
   - `mismatched` -> https://<bucket>.s3.<region>.amazonaws.com/   (no tlsConfig)
   - `skipverify` -> https://<bucket>.s3.<region>.amazonaws.com/   (tlsConfig {"insecureSkipVerification": true})
   - `unroutable` -> http://192.0.2.10/                            (control; nothing answers)
4. CreateDeployment to a stage; poll GET <stage>/pathstyle until S3 itself answers (403 AccessDenied, no x-amzn-ErrorType).
5. GET <stage>/mismatched and GET <stage>/skipverify.
6. AWS answers both 500 with x-amzn-ErrorType: InternalServerErrorException and body {"message": "Internal server error"}; the emulator instead relays S3's 403 AccessDenied XML.
7. GetIntegration on the `skipverify` resource and confirm tlsConfig round-trips as {"insecureSkipVerification": true}.
