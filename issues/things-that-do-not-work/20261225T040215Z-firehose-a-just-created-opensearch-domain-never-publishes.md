Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.opensearch-destination-without-domain-or-endpoint-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.opensearch-destination-without-domain-or-endpoint-rejected|_wait_domain_endpoint#16|AssertionError|raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: b17c393b96b324ba5d5d19c9b88bb7911d1daae2

# firehose: a just-created OpenSearch domain never publishes an Endpoint, so the OpenSearch-destination create-time validation (neither DomainARN nor ClusterEndpoint) is never reached

> _Note: this issue was identified against the code base at commit `b17c393b96b324ba5d5d19c9b88bb7911d1daae2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
ONE net-new root cause on service `firehose`, grounded in the single failing behavioral check the suite report marked neither ALREADY FILED nor OWNED under that heading. This bundle must close ONE cause before submitting; the cause below names its own failing check id, and `trace_ids` lists the check a fixer must re-replay.

Context a fixer needs (named only so this is not re-filed as a duplicate — none of it covers this check): the open issue 20261224T193120Z-firehose-opensearch-a-created-opensearch-domain-is-still.md describes the same non-settling-domain surface but carries ONLY the replay key firehose__opensearch.opensearch-destination-update-buffer-size-bounds under the `firehose__opensearch` heading; the report does not mark the check below as OWNED by it, so it is unowned work. This is NOT a REOPENS: every call here is answered 2xx — the check dies on its own assertion about the DescribeDomain body it keeps reading, not on a refusal.

=== Cause 1 of 1: a created OpenSearch domain is never reported settled (no Endpoint published) on the reads a client gets, so a Firehose AmazonopensearchserviceDestinationConfiguration can never be built against it and the create-time either/or validation is never exercised ===
Failing check: firehose.opensearch-destination-without-domain-or-endpoint-rejected (dies in _wait_domain_endpoint).
AWS: Smithy (opensearch): DescribeDomain answers the required DomainStatus, whose `Endpoint` is documented as the "Domain-specific endpoint used to submit index, search, and data upload requests", alongside `Created` ("True if domain creation is complete") and `Processing` ("True if OpenSearch Service is processing configuration changes. False if the configuration is active"). A one-node t3.small.search domain created with EngineVersion OpenSearch_2.19, EBSOptions gp3/10 GiB and DomainEndpointOptions.EnforceHTTPS leaves its creating state and is then reported with Created=true, Processing=false and an Endpoint present. Smithy (firehose): AmazonopensearchserviceDestinationConfiguration.ClusterEndpoint — "Specify either this ClusterEndpoint or the DomainARN field" (@pattern ^https:, @length 1..512); DomainARN is the alternative (@pattern ^arn:.*:es:[a-zA-Z0-9\\-]+:\\d{12}:domain/[a-z][-0-9a-z]{2,27}$). Recorded behavior: CreateDeliveryStream naming ClusterEndpoint only is accepted, reaches ACTIVE, and DescribeDeliveryStream reports AmazonopensearchserviceDestinationDescription.ClusterEndpoint equal to the endpoint given with NO DomainARN member; CreateDeliveryStream naming NEITHER is refused with InvalidArgumentException and the message "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." (that text is entirely fixed — it carries no request- or state-derived values), and the refused stream name does not appear in ListDeliveryStreams.
Emulator: every DescribeDomain read of the just-created domain answers 200 with a DomainStatus that has no `Endpoint` member (and is not reported settled), so the client's readiness wait never converges and the check aborts with `AssertionError: the domain published no endpoint within -360 s` before any Firehose call is made. Hypothesis: the settled descriptor (Processing=false + Endpoint) is owed on a stored wall-clock span that only a much later call materialises, so a client polling within a normal window never observes the settle.
Why: the documented setup path for a Firehose OpenSearch destination is create-domain -> wait for it to publish its endpoint -> create the delivery stream against that endpoint or ARN. On this emulator that sequence stalls at the readiness wait, so a client that follows AWS's own sequence hangs instead of proceeding, and everything behind the wait is unverified: the accepted ClusterEndpoint-only stream reaching ACTIVE, its description echoing ClusterEndpoint while omitting DomainARN, the InvalidArgumentException refusal (status 400, code InvalidArgumentException, the exact message above) for a destination naming neither target, and the effect-absent read showing the refused name absent from ListDeliveryStreams.
Fix: the opensearch CreateDomain handler's provisioning hand-off and the domain-settle pass behind the DescribeDomain projection — a read of a just-created domain must resolve the transition it already owes rather than leaving it on a wall-clock span a later call materialises, and the descriptor must not withhold the Endpoint. Once reads settle, the firehose CreateDeliveryStream validation for AmazonopensearchserviceDestinationConfiguration must enforce the either-ClusterEndpoint-or-DomainARN rule with the modeled InvalidArgumentException and must not create the stream.
Traces: firehose.opensearch-destination-without-domain-or-endpoint-rejected.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 371/391 passed (94.9%), 20 mismatched. Service `firehose`: 213/218 (98%), 5 failed — four of those are marked OWNED by 20261223T020840Z-firehose-a-just-created-delivery-stream-is-still.md; the check below is marked neither ALREADY FILED nor OWNED.

[mismatch] firehose.opensearch-destination-without-domain-or-endpoint-rejected
  File "check_firehose_opensearch_destination_without_domain_or_endpoint_rejected.py", line 255, in run
    endpoint = "https://" + _wait_domain_endpoint(ctx, aos, domain)
  File "...", line 120, in _wait_domain_endpoint
    raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
  AssertionError: the domain published no endpoint within -360 s

_wait_domain_endpoint polls DescribeDomain and returns only when DomainStatus has an Endpoint, is not Processing, and is Created.
Expected (AWS, recorded): DescribeDomain of the created domain reports Created=true, Processing=false and an Endpoint; the ARN has the documented form arn:aws:es:<region>:<account>:domain/<name> (fixed text "arn:aws:es:" / ":domain/" with region, account and domain name taken from the request and the caller's identity).
Actual (emulator): the read returns 200 with no Endpoint published, so the wait cannot converge — no refusal and no 4xx; the resource simply is not settled on the read the client gets.

Nothing behind that wait was compared on this emulator: the ClusterEndpoint-only control stream was never created, so its ACTIVE status and its description echoing ClusterEndpoint with no DomainARN are unverified, and the central assertion — CreateDeliveryStream with an AmazonopensearchserviceDestinationConfiguration naming neither DomainARN nor ClusterEndpoint must be refused InvalidArgumentException "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." and must leave no stream in ListDeliveryStreams — was never reached.

This is emulator-side: all calls go through botocore against the emulator's announced endpoints; no runner tool was missing, and no TLS or name-resolution failure of the runner is involved. The failing assertion depends on no account-specific or per-run value — the domain name and ARN are this run's values filling the documented template.

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. opensearch CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.19, ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1, DedicatedMasterEnabled: false, ZoneAwarenessEnabled: false}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}, DomainEndpointOptions={EnforceHTTPS: true}, AccessPolicies=<allow this account es:* on <domain-arn>/*>).
3. Create an S3 bucket and an IAM role trusted by firehose.amazonaws.com (sts:ExternalId = this account) with s3:PutObject/GetObject/ListBucket/AbortMultipartUpload/ListBucketMultipartUploads/GetBucketLocation on the bucket and es:DescribeDomain*/es:ESHttpGet/Post/Put on the domain ARN.
4. Poll DescribeDomain for a DomainStatus with Created=true, Processing=false and an Endpoint. Observe the reads never publish an Endpoint, so the wait never converges — this is where the check dies.
5. Only once that settles would the rest run: CreateDeliveryStream(DeliveryStreamType=DirectPut, AmazonopensearchserviceDestinationConfiguration={RoleARN, ClusterEndpoint="https://"+<endpoint>, IndexName:"readings", S3BackupMode:FailedDocumentsOnly, S3Configuration:{RoleARN, BucketARN}}) must reach ACTIVE and describe back ClusterEndpoint with no DomainARN; the same destination with NEITHER ClusterEndpoint nor DomainARN must be refused InvalidArgumentException "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." and that stream name must be absent from ListDeliveryStreams.
6. Replay: firehose.opensearch-destination-without-domain-or-endpoint-rejected.
