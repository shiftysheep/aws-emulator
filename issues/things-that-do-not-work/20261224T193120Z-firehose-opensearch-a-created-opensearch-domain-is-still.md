Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__opensearch.opensearch-destination-update-buffer-size-bounds
Issue-Key: firehose__opensearch.opensearch-destination-update-buffer-size-bounds|_domain_ready#19|AssertionError|raise AssertionError(f"domain still processing with {(ctx.time_left() or 900.0):.0f}s left: {status!r}")
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 7474ebfa2b942ab42937549098b12cf8bfdf294b

# firehose__opensearch: a created OpenSearch domain is still never reported settled (DescribeDomain rests Created=true/Processing=true with no Endpoint), so the whole OpenSearch-destination buffering-hints flow reaches no verdict

> _Note: this issue was identified against the code base at commit `7474ebfa2b942ab42937549098b12cf8bfdf294b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
ONE net-new root cause on service `firehose__opensearch`, grounded in the single failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. This bundle must close ONE cause before submitting; the cause below names its own failing check id, and `trace_ids` lists the check a fixer must re-replay.

Context a fixer needs (named only so this is not re-filed as a duplicate, none of it covers the cause): 20261221T122854Z-firehose-opensearch-a-created-opensearch-domain-is-never.md carried this exact check's replay key and is marked FIXED, but the check still fails with the same wait and the report no longer marks it OWNED, so it is unowned work again. This is NOT a REOPENS: the check does not fail on a refusal — every call is answered, and it dies on its own assertion about the DescribeDomain body it keeps reading. The open issue 20261220T053438Z-logs-opensearch-a-just-created-domain-is-not.md describes the same convergence surface seen from CloudWatch Logs and carries only the two `logs__opensearch` check keys, not this one; the open `opensearch`-service bundle filed alongside this one covers nine OTHER checks under a different service heading.

=== Cause 1 of 1: a created domain never leaves Processing inside a client's poll window, so Firehose's OpenSearch destination can never be configured against it ===
Failing check: firehose__opensearch.opensearch-destination-update-buffer-size-bounds (dies in _domain_ready).
AWS: Smithy (opensearch): DescribeDomain (GET /2021-01-01/opensearch/domain/{DomainName}, 200) answers the required DomainStatus, whose Processing is documented as "True if OpenSearch Service is processing configuration changes. False if the configuration is active", alongside Created ("True if domain creation is complete"), Endpoint ("Domain-specific endpoint used to submit index, search, and data upload requests") and the ARN. Recorded behavior: a single-node t3.small.search domain created with DomainEndpointOptions.EnforceHTTPS leaves its creating state and is reported Processing=false with an Endpoint published and ARN arn:aws:es:<region>:<account>:domain/<name> (fixed text "arn:aws:es:" / ":domain/" with region, account and domain name taken from the request and the caller's identity); only then can a Firehose delivery stream with an AmazonopensearchserviceDestinationConfiguration naming that DomainARN be created, reach ACTIVE, and have UpdateDestination refuse SizeInMBs 101 and 0 with ValidationException ("1 validation error detected: Value at 'amazonopensearchserviceDestinationUpdate.bufferingHints.sizeInMBs' failed to satisfy constraint: Member must have value less than or equal to 100" / "... greater than or equal to 1" — fixed text with the member path and the bound as its variable parts) while leaving the stored SizeInMBs and VersionId unchanged.
Emulator: DescribeDomain keeps answering 200 with DomainStatus.Created=true, Processing=true and no Endpoint member for the entire window the client polls (exponential backoff from 1 s to 30 s), so the check aborts with `AssertionError: domain still processing with 60s left: {... 'Created': True, 'Deleted': False, 'Processing': True, ...}`. Hypothesis: the settled descriptor is owed on a stored wall-clock span that only a LATER call materialises, so a polling client pays a whole poll interval per transition and never observes the settle.
Why: the documented Firehose-to-OpenSearch setup is create-domain -> wait-for-active -> create-delivery-stream against its ARN. On this emulator that sequence never gets past the readiness wait, so everything behind it is unverified: the stream reaching ACTIVE, the created BufferingHints reading back as {SizeInMBs: 100, IntervalInSeconds: 60} at VersionId "1", the two UpdateDestination ValidationException refusals and their exact messages, the accepted 1 MB update bumping VersionId to "2", and the effect-absent reads showing a refused update changed nothing.
Fix: the opensearch CreateDomain handler's provisioning hand-off and the domain settle pass behind the DescribeDomain projection — a read of a just-created domain must resolve the transition it already owes rather than leaving it on a wall-clock span a later call materialises, and the descriptor must not withhold the Endpoint behind a separate cluster-exists gate.
Traces: firehose__opensearch.opensearch-destination-update-buffer-size-bounds.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 364/409 passed (89.0%). Service `firehose__opensearch`: 0/1 (0%), 1 failed — the only check under that heading, and it is marked neither ALREADY FILED nor OWNED.

[mismatch] firehose__opensearch.opensearch-destination-update-buffer-size-bounds
  File "check_firehose__opensearch_opensearch_destination_update_buffer_size_bounds.py", line 184, in run
    assert _domain_ready(ctx, es, domain) == domain_arn, "domain ARN differs from its documented form"
  File "...", line 69, in _domain_ready
    raise AssertionError(f"domain still processing with {(ctx.time_left() or 900.0):.0f}s left: {status!r}")
  AssertionError: domain still processing with 60s left: {'DomainId': '<account>/<domain>', 'DomainName': '<domain>', 'ARN': 'arn:aws:es:<region>:<account>:domain/<domain>', 'Created': True, 'Deleted': False, 'Processing': True, 'UpgradeProcessing': False, 'EngineVersion': 'OpenSearch_2.11', 'ClusterConfig': {...}, 'EBSOptions': {...}, 'AccessPolicies': '...', 'IPAddressType': 'ipv4', ...}

_domain_ready polls DescribeDomain with backoff from 1 s to 30 s and returns only when DomainStatus has an Endpoint and Processing is falsy.
Expected (AWS, recorded): DomainStatus reports Processing=false with an Endpoint published and the ARN in its documented form within a normal client poll window.
Actual (emulator): every read across the window answers 200 with Created=true, Processing=true and NO Endpoint member — no refusal, no 4xx; the resource simply never settles on the reads the client gets.

Nothing behind that wait was compared: the delivery stream was never created, so the ValidationException wording for SizeInMBs 101 and 0, the VersionId progression 1 -> 2, and the effect-absent reads after each refusal are all unverified on this emulator.

This is emulator-side: all calls go through botocore against the emulator's announced endpoints; no runner tool was missing, no TLS or name-resolution failure is involved, and the failing assertion does not depend on an account-specific or per-run value (the quoted account id, domain name and ARN are this run's values filling the documented template).

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. Create an S3 bucket and an IAM role trusted by firehose.amazonaws.com with s3:PutObject/GetObject/ListBucket/AbortMultipartUpload/GetBucketLocation on the bucket and es:DescribeDomain*/es:ESHttpPost/Put/Get on the domain ARN about to be created.
3. CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.11, ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1}, EBSOptions={EBSEnabled:true, VolumeType:gp3, VolumeSize:10}, DomainEndpointOptions={EnforceHTTPS:true}, AccessPolicies=<allow the role es:ESHttp* on <domain-arn>/*>).
4. Poll DescribeDomain for DomainStatus with Processing=false and Endpoint present. Observe every read answers Created=true, Processing=true with no Endpoint, so the wait never converges.
5. Only once that settles would the rest run: CreateDeliveryStream(DeliveryStreamType=DirectPut, AmazonopensearchserviceDestinationConfiguration={RoleARN, DomainARN, IndexName:"readings", BufferingHints:{SizeInMBs:100, IntervalInSeconds:60}, S3BackupMode:FailedDocumentsOnly, S3Configuration:{...}}); wait for DeliveryStreamStatus ACTIVE and expect BufferingHints {SizeInMBs:100, IntervalInSeconds:60} at VersionId "1"; UpdateDestination with SizeInMBs 101 must be refused ValidationException "1 validation error detected: Value at 'amazonopensearchserviceDestinationUpdate.bufferingHints.sizeInMBs' failed to satisfy constraint: Member must have value less than or equal to 100" and change nothing; SizeInMBs 1 must be accepted and bump VersionId to "2"; SizeInMBs 0 must be refused with the matching "greater than or equal to 1" message and change nothing.
6. Replay: firehose__opensearch.opensearch-destination-update-buffer-size-bounds.
