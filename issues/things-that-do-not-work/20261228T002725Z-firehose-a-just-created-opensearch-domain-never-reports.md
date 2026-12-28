Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.opensearch-destination-without-domain-or-endpoint-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.opensearch-destination-without-domain-or-endpoint-rejected|_wait_domain_endpoint#16|AssertionError|raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 2913ee797aaf6616de498cc5a937470cd758ca45

# firehose: a just-created OpenSearch domain never reports a published Endpoint on the client's first read, so the AmazonopensearchserviceDestinationConfiguration create/refusal legs are never exercised

> _Note: this issue was identified against the code base at commit `2913ee797aaf6616de498cc5a937470cd758ca45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
ONE net-new root cause on the service the suite report heads `### firehose`, grounded in the single failing check under that heading that the report marked neither ALREADY FILED nor OWNED (the other four `### firehose` failures are OWNED by 20261225T183944Z-firehose-delivery-streams-rest-in-creating-and-never.md and are skipped here).

Open issues that do NOT cover this one (named only so this is not read as a duplicate): 20261226T212828Z-firehose-opensearch-the-opensearch-domain-a-firehose-destination.md describes the same surface but carries ONLY the replay key firehose__opensearch.opensearch-destination-update-buffer-size-bounds; 20261226T212828Z-opensearch-5-net-new-causes-a-created-domain.md carries the `### opensearch` check ids; 20261220T053438Z-logs-opensearch-a-just-created-domain-is-not.md carries the `logs__opensearch` keys. The report marked firehose.opensearch-destination-without-domain-or-endpoint-rejected neither OWNED nor ALREADY FILED, so none of them carries its replay key and a fixer closing them would leave this check failing.

=== Cause 1 of 1: DescribeDomain of a domain CreateDomain just accepted reports no Endpoint and Processing=true on the client's first read, so a Firehose client can never reach the OpenSearch-destination legs behind that wait ===
Failing check: firehose.opensearch-destination-without-domain-or-endpoint-rejected.
AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService): DescribeDomain GET /2021-01-01/opensearch/domain/{DomainName}, success 200, output DomainStatus @required; DomainStatus.Endpoint is the "Domain-specific endpoint used to submit index, search, and data upload requests" and DomainStatus.Processing is "True if OpenSearch Service is processing configuration changes. False if the configuration is active". Recorded behavior only for the timing: a single-node t3.small.search / gp3 domain leaves its creating state and is then reported with Created=true, Processing=false and an Endpoint published, and stays reportable that way on every later read; a client that polls DescribeDomain for `Endpoint and not Processing` converges. Behind that wait, Smithy (com.amazonaws.firehose#Firehose_20150804): AmazonopensearchserviceDestinationConfiguration has DomainARN and ClusterEndpoint both OPTIONAL (ClusterEndpoint doc: "Specify either this ClusterEndpoint or the DomainARN field"), so naming neither is a service-level, not a model-level, refusal: CreateDeliveryStream must answer InvalidArgumentException with the message "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." (that sentence is entirely fixed text — it carries no request or state values), the stream must NOT appear in ListDeliveryStreams, and the control stream created with ClusterEndpoint only must reach ACTIVE and report AmazonopensearchserviceDestinationDescription.ClusterEndpoint equal to the endpoint given with NO DomainARN member fabricated.
Emulator: the readiness read never converges. The check's `_wait_domain_endpoint` polls describe_domain and requires `status.get("Endpoint") and not status.get("Processing") and status.get("Created")`; the first (and, with the check's remaining budget, only) poll does not satisfy it and the check dies at check line 255 with `AssertionError: the domain published no endpoint within -360 s` raised from `_wait_domain_endpoint` at check line 120. In this checkout the settled record is owed on a stored wall-clock span rather than resolved by the read: services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs sets `DOMAIN_WORK = Duration::from_secs(3)` (line 922) and `DOMAIN_PROVISIONING = DOMAIN_WORK` (line 947), and the doc comment at lines 924-946 states the domain "rests `Processing` with the `Creating` status for this long", that the due instant "is stored on the record and materialised by whichever later call reads it", and that the descriptors "withhold [the address] until the cluster behind it is up ([`Domain::cluster_exists`])". A client's first read after CreateDomain therefore reports neither a settled Processing flag nor an Endpoint.
Why: a Firehose client cannot name an OpenSearch destination until the domain is active with a published endpoint, so every client that follows AWS's documented pattern (create domain, poll DescribeDomain until Processing=false with an Endpoint, then create the delivery stream) stalls on a domain the emulator already holds. Everything behind the wait is therefore unverified: the control CreateDeliveryStream with ClusterEndpoint only, its ACTIVE status, the stored AmazonopensearchserviceDestinationDescription (ClusterEndpoint echoed, no DomainARN invented), the InvalidArgumentException refusal of a destination naming neither target, and the ListDeliveryStreams assertion that the refused name took no effect.
Fix: the opensearch CreateDomain handler's provisioning hand-off and the domain settle pass behind the DescribeDomain projection — a read of a just-created domain must resolve the transition the record already owes instead of leaving it due on a wall-clock span a later call materialises, and the projection must not withhold Endpoint behind a separate cluster-exists gate once the record is settled. File and line citations are under Evidence.
Honest scope note for the fixer: the check was cut inside its domain-readiness wait, so no Firehose response in this check was ever compared against the recording. The only emulator-side fact established here is that the settled domain descriptor is not reported on the reads the client gets; whether the InvalidArgumentException sentence, the control stream's stored description and the ListDeliveryStreams behavior also diverge is unknown and must be re-checked once the wait converges.
Traces: firehose.opensearch-destination-without-domain-or-endpoint-rejected.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 378/391 passed (96.7%), 13 mismatched, 0 errored, 0 skipped. Service `firehose` 213/218 (98%), 5 failed — four of them OWNED by 20261225T183944Z-firehose-delivery-streams-rest-in-creating-and-never.md and skipped; this issue covers the fifth.

firehose.opensearch-destination-without-domain-or-endpoint-rejected — verdict `mismatch`.
  Error:
    File "check_firehose_opensearch_destination_without_domain_or_endpoint_rejected.py", line 255, in run
      endpoint = "https://" + _wait_domain_endpoint(ctx, aos, domain)
    File "check_firehose_opensearch_destination_without_domain_or_endpoint_rejected.py", line 120, in _wait_domain_endpoint
      raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
    AssertionError: the domain published no endpoint within -360 s
  (the -360 s is this run's remaining-budget arithmetic, not a requirement; the requirement is the SHAPE of the read — Created=true, Processing=false and an Endpoint member present on the read a client takes after CreateDomain returns.)
  The check's wait (`_wait_domain_endpoint`, check lines 112-125) calls `aos.describe_domain(DomainName=name)["DomainStatus"]` and returns `status["Endpoint"]` once `status.get("Endpoint") and not status.get("Processing") and status.get("Created")`; the emulator's DomainStatus does not satisfy that on the read the client gets.
  Emulator-side cause visible in the checkout, services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs:
    line 922: `pub const DOMAIN_WORK: Duration = Duration::from_secs(3);`
    line 947: `pub const DOMAIN_PROVISIONING: Duration = DOMAIN_WORK;`
    lines 924-946 (doc comment): the domain "rests `Processing` with the `Creating` status for this long"; "the due instant is stored on the record and materialised by whichever later call reads it — nothing sleeps"; "the descriptors withhold it until the cluster behind it is up ([`Domain::cluster_exists`])".
  Never reached, and therefore never compared against the recording:
    - CreateDeliveryStream(DeliveryStreamType=DirectPut, AmazonopensearchserviceDestinationConfiguration={RoleARN, IndexName=readings, S3BackupMode=FailedDocumentsOnly, S3Configuration, ClusterEndpoint=https://<endpoint>}) must succeed and the stream must reach ACTIVE, with Destinations[0].AmazonopensearchserviceDestinationDescription.ClusterEndpoint equal to the endpoint supplied and NO DomainARN member present.
    - The same destination with NEITHER DomainARN nor ClusterEndpoint must be refused with code `InvalidArgumentException` and message `Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster.` — the whole message is fixed text, with no request- or state-derived parts.
    - ListDeliveryStreams must list the control stream and must NOT list the refused name.

## Steps to Reproduce
1. git_clone the repo, then run run_behavioral_suite so the emulator is built and serving.
2. opensearch CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.19, ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1, DedicatedMasterEnabled: false, ZoneAwarenessEnabled: false}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}, AccessPolicies=<account-root policy>, DomainEndpointOptions={EnforceHTTPS: true}).
3. Create the S3 backup bucket and the IAM delivery role (s3:PutObject etc. on the bucket, es:ESHttp*/es:DescribeDomain* on the domain ARN) that the Firehose OpenSearch destination needs.
4. GET /2021-01-01/opensearch/domain/<name> once, as a client does immediately after those calls: DomainStatus comes back without an Endpoint member and with Processing=true. Required: the read resolves the transition the record already owes — Created=true, Processing=false and an Endpoint published.
5. Only once that settles does the rest run: CreateDeliveryStream with AmazonopensearchserviceDestinationConfiguration naming ClusterEndpoint=https://<endpoint> only (must reach ACTIVE and echo ClusterEndpoint with no DomainARN), then the same configuration with neither DomainARN nor ClusterEndpoint (must be refused InvalidArgumentException, "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster."), then ListDeliveryStreams (control present, refused name absent).
6. Confirm the fix by re-replaying firehose.opensearch-destination-without-domain-or-endpoint-rejected.
