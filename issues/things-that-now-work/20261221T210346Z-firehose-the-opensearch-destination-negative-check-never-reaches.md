Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.opensearch-destination-without-domain-or-endpoint-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.opensearch-destination-without-domain-or-endpoint-rejected|_wait_domain_endpoint#16|AssertionError|raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: c1e0bcbb9f15076d1c08dbfc808202e0226b819a

# firehose: the OpenSearch-destination negative check never reaches a verdict — a just-created OpenSearch domain is never reported settled (DescribeDomain rests Processing=true with no Endpoint), so CreateDeliveryStream's "neither DomainARN nor ClusterEndpoint" refusal is unverified

> _Note: this issue was identified against the code base at commit `c1e0bcbb9f15076d1c08dbfc808202e0226b819a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
ONE net-new root cause on the service heading `firehose`, grounded in the one failing check under that heading whose symptom is NOT the runner's per-check budget colliding with an inherently asynchronous AWS status (see the note at the end).

Open issues that do NOT cover this one (named so it is not re-filed as a duplicate, and so a fixer sees the shared surface): 20261221T122854Z-firehose-opensearch-a-created-opensearch-domain-is-never.md describes the SAME underlying emulator behaviour (DescribeDomain resting Processing=true with no Endpoint) but carries only the replay key `firehose__opensearch.opensearch-destination-update-buffer-size-bounds`; the suite report marked the check below neither ALREADY FILED nor OWNED, so no open issue carries its key and the Firehose-side contract it covers (the create-time refusal below, not the OpenSearch buffering-hint bounds) is a different, still-unverified requirement. Also not covering it: 20261217T024104Z-firehose-updatedestination-and-untagdeliverystream-validation-accepts-refused-values.md (UpdateDestination/UntagDeliveryStream validation) and 20261216T210510Z-firehose-s3-createdeliverystream-accepts-a-partitionkeyfromquery-namespace-in.md (S3 prefix namespaces). The check does not fail on a refusal of an operation a fixed issue claimed to fix, so nothing is being reopened.

=== Cause 1 of 1: the domain-readiness wait that gates the whole Firehose OpenSearch-destination flow is never satisfiable, so CreateDeliveryStream is never asked the question the check exists to ask ===
Failing check: firehose.opensearch-destination-without-domain-or-endpoint-rejected (cut in `_wait_domain_endpoint`, before any Firehose call is made).

AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService) DescribeDomain answers the required `DomainStatus`, whose `Processing` member is documented "The status of the domain configuration. True if OpenSearch Service is processing configuration changes. False if the configuration is active", whose `Created` member is "True if domain creation is complete", and whose `Endpoint` member is the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain". A single-node t3.small.search / gp3 domain created with DomainEndpointOptions.EnforceHTTPS=true converges: a later DescribeDomain reports Created=true, Processing=false and a published Endpoint (recorded behavior). Smithy (com.amazonaws.firehose#Firehose_20150804): CreateDeliveryStream models InvalidArgumentException (client, HTTP 400) among its errors; recorded behavior for an AmazonopensearchserviceDestinationConfiguration naming NEITHER DomainARN NOR ClusterEndpoint is HTTP 400, code InvalidArgumentException, message "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." — that whole sentence pair is fixed text with no variable parts — and no stream of that name appears in ListDeliveryStreams afterwards, while the same destination naming an existing domain's ClusterEndpoint is accepted, reaches ACTIVE, reads back that ClusterEndpoint and reports NO DomainARN.

Emulator: the flow stops at the first wait. Every DescribeDomain poll for the freshly created domain answers a DomainStatus with Processing=true and no `Endpoint` member at all, so the client-side predicate `Endpoint present AND not Processing AND Created` is never true; the check raised "the domain published no endpoint within -360 s" without issuing a single Firehose call. The negative span in that message is the check's own remaining-budget arithmetic, not a measurement — the substantive emulator fact is the one the already-open sibling issue proves by polling for minutes: the domain never reports itself settled, so the endpoint a client must hand to Firehose is never obtainable.

Why: a client follows AWS's documented sequence — create a domain, wait for Created=true/Processing=false and read its Endpoint, then create a Firehose stream whose AmazonopensearchserviceDestinationConfiguration names that endpoint. On this emulator step 2 never completes, so an OpenSearch-destination stream can never be built from an emulator-created domain at all, and every behaviour behind that wait is unverified: that CreateDeliveryStream REFUSES a destination naming neither DomainARN nor ClusterEndpoint with HTTP 400 / InvalidArgumentException and the exact message above; that the refused stream name is absent from ListDeliveryStreams (the create left nothing behind); and that the accepted twin describes ClusterEndpoint back verbatim with DomainARN absent. A client that relies on the refusal to validate its own configuration instead gets no answer, and one that waits for the domain hangs forever.

Fix: the CreateDomain handler's provisioning hand-off and the domain settle pass behind the DescribeDomain projection in the opensearch service — a read of a just-created domain must materialise the transition it already owes and publish the endpoint members with it, instead of resting Processing with the endpoint withheld indefinitely. Once that converges, the CreateDeliveryStream handler's AmazonopensearchserviceDestinationConfiguration validation (the "exactly one of DomainARN / ClusterEndpoint" requirement and its message) and the destination's description projection must be re-checked — neither was exercised in this run.

Traces: firehose.opensearch-destination-without-domain-or-endpoint-rejected. Same emulator surface as the open issue 20261221T122854Z-firehose-opensearch-a-created-opensearch-domain-is-never.md, whose Traces section cites services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs lines ~913-936 (`DOMAIN_PROVISIONING = DOMAIN_WORK`, the descriptors withholding the endpoint behind `Domain::cluster_exists`, and the due instant being materialised only by a later read).

Scope note for the fixer: the four other failing checks under the `firehose` heading in this run (put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext, update-destination-append-only-on-iceberg-stream-rejected, update-destination-expression-prefix-without-error-prefix-rejected, update-destination-gzip-applies-to-records-delivered-after-it) were deliberately NOT bundled here: each computes its readiness wait as min(X, time_left - H) with H of 90-120 s while the runner caps a check at 60 s, so the wait budget is non-positive before any emulator work and the check fails on its FIRST poll of a status AWS itself reports as CREATING/ENABLING. The emulator's own TRANSITION_DELAY (services/service-com-amazonaws-firehose-firehose-20150804/src/state.rs line ~61) is 3 s and is materialised by the next read, so those are runner-budget artifacts, not emulator defects.

## Evidence
Failing check: [mismatch] firehose.opensearch-destination-without-domain-or-endpoint-rejected

  File "check_firehose_opensearch_destination_without_domain_or_endpoint_rejected.py", line 255, in run
    endpoint = "https://" + _wait_domain_endpoint(ctx, aos, domain)
  File "check_firehose_opensearch_destination_without_domain_or_endpoint_rejected.py", line 120, in _wait_domain_endpoint
    raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
  AssertionError: the domain published no endpoint within -360 s

The polling predicate is `status.get("Endpoint") and not status.get("Processing") and status.get("Created")`.

Expected (AWS, model + recorded):
  - opensearch DescribeDomain on the just-created domain eventually answers DomainStatus with Created=true, Processing=false and a published Endpoint (Smithy: DomainStatus.Processing "False if the configuration is active"; DomainStatus.Endpoint "Domain-specific endpoint used to submit index, search, and data upload requests to the domain").
  - firehose CreateDeliveryStream(DeliveryStreamType=DirectPut, AmazonopensearchserviceDestinationConfiguration={RoleARN, IndexName:"readings", S3BackupMode:FailedDocumentsOnly, S3Configuration:{...}, ClusterEndpoint:"https://<domain endpoint>"}) is ACCEPTED; the stream reaches ACTIVE and its AmazonopensearchserviceDestinationDescription reports ClusterEndpoint equal to the value supplied, with NO DomainARN member.
  - the same destination with NEITHER DomainARN NOR ClusterEndpoint is REFUSED: HTTP 400, Error.Code "InvalidArgumentException", Error.Message "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." (entirely fixed text — no request- or state-derived parts), and the refused stream name does not appear in ListDeliveryStreams.

Actual (emulator): DescribeDomain answers Processing=true with the Endpoint member absent for every poll, so no endpoint is ever obtainable; not one Firehose request was issued and none of the three expectations above was compared. The already-open sibling issue 20261221T122854Z-firehose-opensearch-a-created-opensearch-domain-is-never.md records the same answer shape ({'Created': True, 'Deleted': False, 'Processing': True, ... no 'Endpoint' member}) observed over minutes of polling, confirming the domain genuinely never settles rather than merely not settling inside this check's budget.

## Steps to Reproduce
1. git_clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. opensearch:CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.19, ClusterConfig={InstanceType:t3.small.search, InstanceCount:1, DedicatedMasterEnabled:false, ZoneAwarenessEnabled:false}, EBSOptions={EBSEnabled:true, VolumeType:gp3, VolumeSize:10}, DomainEndpointOptions={EnforceHTTPS:true}, AccessPolicies=<Allow arn:aws:iam::<account>:root es:* on <domain-arn>/*>).
3. s3:CreateBucket a backup bucket; iam:CreateRole a role trusted by firehose.amazonaws.com and iam:PutRolePolicy granting s3:PutObject/GetBucketLocation/ListBucket/AbortMultipartUpload/ListBucketMultipartUploads on the bucket and es:DescribeDomain*/es:ESHttpGet/Post/Put on the domain ARN.
4. Poll opensearch:DescribeDomain until DomainStatus has Created=true, Processing=false and an Endpoint (back off 2s -> 30s). Observe that every read answers Processing=true with NO Endpoint member — the readiness state a polling client waits for is never reported, so the flow cannot continue.
5. Only once that settles would the rest run: firehose:CreateDeliveryStream(DeliveryStreamType=DirectPut, AmazonopensearchserviceDestinationConfiguration={RoleARN, IndexName:"readings", S3BackupMode:FailedDocumentsOnly, S3Configuration:{RoleARN, BucketARN}, ClusterEndpoint:"https://"+<endpoint>}) must be accepted, reach ACTIVE and describe that ClusterEndpoint back with no DomainARN; the same call with neither ClusterEndpoint nor DomainARN must be refused with HTTP 400 / InvalidArgumentException / "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster endpoint for cross account Elasticsearch cluster." and must leave no stream of that name in ListDeliveryStreams.
6. Replay: firehose.opensearch-destination-without-domain-or-endpoint-rejected.
