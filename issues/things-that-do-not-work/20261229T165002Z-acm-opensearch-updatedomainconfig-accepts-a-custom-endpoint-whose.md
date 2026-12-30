Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__opensearch.custom-endpoint-with-failed-certificate-rejected
Issue-Key: acm__opensearch.custom-endpoint-with-failed-certificate-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 2de79975b426de8e504ffa1585d2ea6282e1c02f

# acm__opensearch: UpdateDomainConfig accepts a custom endpoint whose ACM certificate is FAILED instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `2de79975b426de8e504ffa1585d2ea6282e1c02f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDomainConfig

## Description
Cause 1 of 1: OpenSearch UpdateDomainConfig does not check the state of the ACM certificate named by DomainEndpointOptions.CustomEndpointCertificateArn, so a certificate ACM failed to issue is accepted and the custom endpoint change is applied. Failing check: acm__opensearch.custom-endpoint-with-failed-certificate-rejected.
AWS: Smithy com.amazonaws.opensearch#UpdateDomainConfig (POST /2021-01-01/opensearch/domain/{DomainName}/config) takes DomainEndpointOptions{EnforceHTTPS, CustomEndpointEnabled, CustomEndpoint, CustomEndpointCertificateArn} and DryRun/DryRunMode, and declares the modeled error ValidationException (client, httpError 400). Recorded behavior for the sentence: naming a certificate that is not ISSUED is refused with code ValidationException and message 'Certificate <CustomEndpointCertificateArn> is not ISSUED. Current status is <certificate status>. Please provide a valid certificate.' — the fixed text is 'Certificate ', ' is not ISSUED. Current status is ', '. Please provide a valid certificate.'; the variable parts are the certificate ARN taken from the request and the certificate's current ACM status taken from service state (FAILED in this recording). AWS applies the same refusal to the Verbose DRY RUN and to the real change, and the domain's DomainEndpointOptions (both DescribeDomain's DomainStatus and DescribeDomainConfig's Options) stay unchanged, while a dry run naming an ISSUED certificate ends DryRunStatus 'succeeded' with no ValidationFailures.
Emulator: both calls answer HTTP 200 with a full DomainConfig body ('expected a refusal, but the call succeeded: {... DomainConfig: {EngineVersion ..., ClusterConfig ..., EBSOptions ...}}'), i.e. neither the dry run nor the real change is refused, and the custom endpoint is configured on a certificate that can never terminate TLS. The precondition is reached in this run: the imported certificate reads ISSUED, the requested one reaches Status FAILED, the domain is active, and the control dry run with the ISSUED certificate succeeds — only the certificate-state gate is missing.
Why: a client that wires a custom endpoint to a certificate whose validation failed is told the change is valid. On AWS the call is refused and the domain keeps serving its default endpoint; in the emulator the domain is reconfigured onto an unusable certificate, so the failure surfaces (if at all) as an unexplained TLS outage rather than a 400 at request time, and the dry-run feature — whose whole purpose is to predict refusals — reports a clean result.
Fix: UpdateDomainConfig's DomainEndpointOptions validation in the opensearch crate — when CustomEndpointEnabled is true, resolve CustomEndpointCertificateArn in ACM and refuse any certificate whose status is not ISSUED with the ValidationException message template above, applying the check on the DryRun path as well as the real one, before any pending change is written to the domain config.
Note: open issue 20261229T160451Z-kms-opensearch-opensearch-an-updatedomainconfig-dry-run-that-changes-nothing.md concerns a dry run's reported DeploymentType, not the certificate-state gate, and is not listed as the owner of this check.
Traces: acm__opensearch.custom-endpoint-with-failed-certificate-rejected.

## Evidence
acm__opensearch.custom-endpoint-with-failed-certificate-rejected:
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '5819', ...}}, 'DomainConfig': {'EngineVersion': {'Options': 'OpenSearch_2.17', ...}, 'ClusterConfig': {...}, 'EBSOptions': {...}, 'AccessPolicies': {...}, ...}}
  Failing call (dry run): opensearch.update_domain_config(DomainName=<domain>, DryRun=True, DryRunMode='Verbose', DomainEndpointOptions={'EnforceHTTPS': True, 'CustomEndpointEnabled': True, 'CustomEndpoint': '<host>', 'CustomEndpointCertificateArn': '<arn of the FAILED certificate>'})
  Expected (recorded AWS), for the dry run AND for the same call without DryRun: ('ValidationException', 'Certificate <that arn> is not ISSUED. Current status is FAILED. Please provide a valid certificate.'), HTTP 400, and afterwards DescribeDomain().DomainStatus.DomainEndpointOptions has no CustomEndpointEnabled/CustomEndpoint and DescribeDomainConfig().DomainConfig.DomainEndpointOptions.Options is likewise unchanged.
  In the same run the preconditions held: ImportCertificate -> ISSUED, RequestCertificate for the example.com host -> Status FAILED, the domain reached Created/Processing=false with an Endpoint, and the control dry run with the ISSUED certificate ended DryRunStatus 'succeeded' with no ValidationFailures. The ARN, host, domain name and timestamps are per-run values; the status, code and message template are the requirement.

Smithy (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json):
  UpdateDomainConfig: http POST /2021-01-01/opensearch/domain/{DomainName}/config, code 200; input includes DomainEndpointOptions, DryRun, DryRunMode; output DomainConfig (required), DryRunResults, DryRunProgressStatus; errors BaseException(400), InternalException(500), InvalidTypeException(409), LimitExceededException(409), ResourceNotFoundException(409), ValidationException(400).

## Steps to Reproduce
1. acm.import_certificate(<self-signed PEM for host>) -> ISSUED certificate ARN; acm.request_certificate(DomainName=<same host under example.com>, ValidationMethod='DNS') -> poll acm.describe_certificate until Status is FAILED.
2. opensearch.create_domain(DomainName=<name>, EngineVersion='OpenSearch_2.17', ClusterConfig={'InstanceType': 't3.small.search', 'InstanceCount': 1}, EBSOptions={'EBSEnabled': True, 'VolumeType': 'gp3', 'VolumeSize': 10}); wait until DescribeDomain reports Created=true, Processing=false and an Endpoint.
3. Verbose dry run with the ISSUED certificate: opensearch.update_domain_config(DomainName=<name>, DryRun=True, DryRunMode='Verbose', DomainEndpointOptions={'EnforceHTTPS': True, 'CustomEndpointEnabled': True, 'CustomEndpoint': <host>, 'CustomEndpointCertificateArn': <issued arn>}) -> succeeds (correct).
4. Repeat step 3 with CustomEndpointCertificateArn = <the FAILED certificate's arn>: observed HTTP 200 with a DomainConfig body; expected HTTP 400 ValidationException 'Certificate <arn> is not ISSUED. Current status is FAILED. Please provide a valid certificate.'
5. Repeat the same request without DryRun: observed HTTP 200 (the change is applied); expected the identical refusal and no change to DomainEndpointOptions in DescribeDomain / DescribeDomainConfig.
6. Re-replay acm__opensearch.custom-endpoint-with-failed-certificate-rejected.
