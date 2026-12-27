Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.opensearch-destination-without-domain-or-endpoint-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.opensearch-destination-without-domain-or-endpoint-rejected|_wait_domain_endpoint#16|AssertionError|raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: b68cc61af0a5059f39d99ff6783f10a6d29107e3

# firehose: a just-created OpenSearch domain is never reported settled (DescribeDomain rests Processing=true with no Endpoint), so the OpenSearch-destination "neither DomainARN nor ClusterEndpoint" refusal is never reached

> _Note: this issue was identified against the code base at commit `b68cc61af0a5059f39d99ff6783f10a6d29107e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
ONE net-new root cause on service `firehose`, grounded in the single failing behavioral check the suite report listed under `### firehose` and marked neither ALREADY FILED nor OWNED (every other `firehose` failure in this run is OWNED by 20261225T183944Z-firehose-delivery-streams-rest-in-creating-and-never.md).

This bundle must close ONE cause before submitting.

Open issues that do NOT cover this one (named only so it is not re-filed as a duplicate): 20261220T053438Z-logs-opensearch-a-just-created-domain-is-not.md (the same convergence surface seen from CloudWatch Logs; it carries the two `logs__opensearch` check keys, not this one), 20261217T093707Z-opensearch-6-net-new-domain-rest-data-plane--r2.md (domain REST data-plane limits, a different surface) and 20261211T174125Z-opensearch-route53-domainstatus-endpoint-is-published-as-a.md (the FORM of a published Endpoint, not its absence). The report marked this check neither ALREADY FILED nor OWNED, so no open issue carries its replay key. Note also the FIXED issue 20261221T122854Z-firehose-opensearch-a-created-opensearch-domain-is-never.md, which claimed to fix exactly this settle behaviour for a sibling check: the behaviour is unchanged here, so that fix did not land for this flow. The check does not fail on a refusal (DescribeDomain answers 200 throughout), so this is not filed as a reopened refusal.

=== Cause 1 of 1: the domain-readiness wait that gates the whole OpenSearch-destination validation flow is never satisfiable from the reads a client gets ===
Failing check: firehose.opensearch-destination-without-domain-or-endpoint-rejected (cut in its `_wait_domain_endpoint` poll, before any Firehose call is made).
AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService): DescribeDomain (GET /2021-01-01/opensearch/domain/{DomainName}) answers the required DomainStatus; `DomainStatus$Processing` is documented "The status of the domain configuration. True if OpenSearch Service is processing configuration changes. False if the configuration is active", and `DomainStatus$Endpoint` is the "Domain-specific endpoint used to submit index, search, and data upload requests". Recorded behavior: a one-node t3.small.search / gp3 domain created with DomainEndpointOptions.EnforceHTTPS=true converges, and DescribeDomain then answers Created=true, Processing=false and a published Endpoint. Smithy (com.amazonaws.firehose#Firehose_20150804): AmazonopensearchserviceDestinationConfiguration$ClusterEndpoint is documented "Specify either this ClusterEndpoint or the DomainARN field" — recorded behavior: a configuration naming NEITHER is refused with HTTP 400, code InvalidArgumentException, message "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." (that sentence is fixed text, no request-derived parts), and the refused stream name never appears in ListDeliveryStreams; the same configuration naming an existing domain's https endpoint is accepted, reaches ACTIVE, and reads back ClusterEndpoint with no DomainARN member.
Emulator: DescribeDomain never reports the domain settled. The poll the check runs after CreateDomain (predicate `Endpoint present and not Processing and Created`) is never satisfied on any read inside the client's window, and the check raises "the domain published no endpoint within -360 s" — the readiness budget it derives from its remaining time is already exhausted because the state a client polls for is owed on a later call rather than reported on the read it takes.
Why: a client follows AWS's own sequence — create the domain, wait for it to be active, then create a delivery stream whose AmazonopensearchserviceDestinationConfiguration names that domain's endpoint, then assert the negative case. On this emulator the first wait never completes, so the entire Firehose-side contract behind it is unverified: the InvalidArgumentException refusal (and its exact message) for a destination naming neither DomainARN nor ClusterEndpoint, the fact that the refused create leaves no stream in ListDeliveryStreams, the ACTIVE control stream, and that the control stream's AmazonopensearchserviceDestinationDescription echoes ClusterEndpoint and reports no DomainARN it was never given.
Fix: the CreateDomain handler's provisioning hand-off and the domain settle pass behind the DescribeDomain projection in the opensearch service — a read of a just-created domain must resolve the transition it already owes and publish the endpoint members with it, instead of resting Processing with the endpoint withheld until some later call materialises it. (Emulator-side constants live in services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs, around the `DOMAIN_PROVISIONING` / `Domain::cluster_exists` gate.)
Honest scope note for the fixer: the check never issued a Firehose call, so no Firehose response was compared against the recording. Whether the destination-validation refusal, its message and the ClusterEndpoint read-back diverge as well is unknown and must be re-checked once the domain wait converges.
Traces: firehose.opensearch-destination-without-domain-or-endpoint-rejected.

## Evidence
Failing check: [mismatch] firehose.opensearch-destination-without-domain-or-endpoint-rejected

  File "check_firehose_opensearch_destination_without_domain_or_endpoint_rejected.py", line 255, in run
    endpoint = "https://" + _wait_domain_endpoint(ctx, aos, domain)
  File "...", line 120, in _wait_domain_endpoint
    raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
  AssertionError: the domain published no endpoint within -360 s

The polling predicate is `status.get("Endpoint") and not status.get("Processing") and status.get("Created")` on opensearch:DescribeDomain, with the pause backing off 2s -> 30s.

Expected (AWS, recorded):
  - DescribeDomain answers DomainStatus with Created=true, Processing=false and a published Endpoint for a one-node t3.small.search/gp3 domain.
  - CreateDeliveryStream(DeliveryStreamType=DirectPut, AmazonopensearchserviceDestinationConfiguration={RoleARN, IndexName:"readings", S3BackupMode:FailedDocumentsOnly, S3Configuration:{...}, ClusterEndpoint:"https://<domain endpoint>"}) is accepted and the stream reaches ACTIVE; its AmazonopensearchserviceDestinationDescription reports that ClusterEndpoint and NO DomainARN member.
  - The same configuration with neither ClusterEndpoint nor DomainARN is refused: HTTP 400, code InvalidArgumentException, message "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." (entirely fixed text for this error class).
  - ListDeliveryStreams then contains the control stream and does NOT contain the refused name.

Actual (emulator): the flow stops at the very first wait — no DescribeDomain read inside the client's window reports Processing=false with an Endpoint, so not one Firehose call was issued and none of the above was compared.

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. opensearch:CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.19, ClusterConfig={InstanceType:t3.small.search, InstanceCount:1, DedicatedMasterEnabled:false, ZoneAwarenessEnabled:false}, EBSOptions={EBSEnabled:true, VolumeType:gp3, VolumeSize:10}, DomainEndpointOptions={EnforceHTTPS:true}, AccessPolicies=<account-root es:* on <domain-arn>/*>).
3. Poll opensearch:DescribeDomain for DomainStatus with Created=true, Processing=false AND Endpoint present. Observe that the reads a client takes never report that state — the settled descriptor is owed to a later call, so the wait cannot converge inside the client's window.
4. s3:CreateBucket a backup bucket and iam:CreateRole a role trusted by firehose.amazonaws.com with s3:PutObject/ListBucket/GetBucketLocation/AbortMultipartUpload on the bucket and es:DescribeDomain*/es:ESHttpGet/Post/Put on the domain ARN.
5. Only once the domain settles would the rest run: firehose:CreateDeliveryStream with AmazonopensearchserviceDestinationConfiguration naming ClusterEndpoint="https://<endpoint>" must reach ACTIVE and read back that ClusterEndpoint with no DomainARN; the same configuration naming NEITHER ClusterEndpoint nor DomainARN must be refused InvalidArgumentException "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster.", and ListDeliveryStreams must not list the refused name.
6. Replay: firehose.opensearch-destination-without-domain-or-endpoint-rejected.
