Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-amplifygen3
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-amplifygen3 service-quotas-catalog-list-aws-default-service-quotas-assurance service-quotas-catalog-list-aws-default-service-quotas-cloudwatchprofiles service-quotas-catalog-list-aws-default-service-quotas-end-user-messaging service-quotas-catalog-list-aws-default-service-quotas-network-security-manager service-quotas-catalog-list-aws-default-service-quotas-osm service-quotas-catalog-list-aws-default-service-quotas-emr-serverless service-quotas-catalog-list-aws-default-service-quotas-outposts service-quotas-catalog-list-aws-default-service-quotas-rbin service-quotas-catalog-list-aws-default-service-quotas-resource-explorer-2 service-quotas-catalog-list-aws-default-service-quotas-rum service-quotas-catalog-list-aws-default-service-quotas-s3-outposts service-quotas-catalog-list-aws-default-service-quotas-s3files service-quotas-catalog-list-aws-default-service-quotas-shield service-quotas-catalog-list-aws-default-service-quotas-sms service-quotas-catalog-list-aws-default-service-quotas-snowball service-quotas-catalog-list-aws-default-service-quotas-vmimportexport service-quotas-catalog-list-aws-default-service-quotas-workspaces-instances service-quotas-catalog-list-aws-default-service-quotas-inspector2 service-quotas-catalog-list-aws-default-service-quotas-license-manager-linux-subscriptions service-quotas-catalog-list-aws-default-service-quotas-opensearch service-quotas-catalog-list-aws-default-service-quotas-pcs service-quotas-catalog-list-aws-default-service-quotas-private-networks service-quotas-catalog-list-aws-default-service-quotas-resource-groups service-quotas-catalog-list-aws-default-service-quotas-thinclient service-quotas-catalog-list-aws-default-service-quotas-timestream-influxdb service-quotas-catalog-list-aws-default-service-quotas-kinesisanalytics service-quotas-catalog-list-aws-default-service-quotas-launchwizard service-quotas-catalog-list-aws-default-service-quotas-license-manager-user-subscriptions service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement service-quotas-catalog-list-aws-default-service-quotas-migrationhubstrategy service-quotas-catalog-list-aws-default-service-quotas-qapps service-quotas-catalog-list-aws-default-service-quotas-refactor-spaces service-quotas-catalog-list-aws-default-service-quotas-route53profiles service-quotas-catalog-list-aws-default-service-quotas-scn service-quotas-catalog-list-aws-default-service-quotas-tnb service-quotas-catalog-list-aws-default-service-quotas-wam service-quotas-catalog-list-aws-default-service-quotas-license-manager service-quotas-catalog-list-aws-default-service-quotas-macie2 service-quotas-catalog-list-aws-default-service-quotas-repostspace service-quotas-catalog-list-aws-default-service-quotas-security-ir service-quotas-catalog-list-aws-default-service-quotas-logs service-quotas-catalog-list-aws-default-service-quotas-wisdom service-quotas-catalog-list-aws-default-service-quotas-workspaces-web service-quotas-catalog-list-aws-default-service-quotas-lookoutvision service-quotas-catalog-list-aws-default-service-quotas-mediapackagev2 service-quotas-catalog-list-aws-default-service-quotas-ssm-quicksetup service-quotas-catalog-list-aws-default-service-quotas-m2 service-quotas-catalog-list-aws-default-service-quotas-networkinsights service-quotas-catalog-list-aws-default-service-quotas-mediaconnect service-quotas-catalog-list-aws-default-service-quotas-mediastore service-quotas-catalog-list-aws-default-service-quotas-rolesanywhere service-quotas-catalog-list-aws-default-service-quotas-route53-recovery-readiness service-quotas-catalog-list-aws-default-service-quotas-rtbfabric service-quotas-catalog-list-aws-default-service-quotas-medialive service-quotas-catalog-list-aws-default-service-quotas-robomaker
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->4xx|$.Quotas
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->4xx|status
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[*]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# ListAWSDefaultServiceQuotas answers 400 or an empty Quotas list for ten catalogued service codes

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
The emulator's seeded default-quota catalog carries no rows at all for a set of service codes that Service Quotas does publish quotas for. For one group of codes the request is additionally REJECTED with HTTP 400 instead of being answered. This issue bundles 10 distinct causes, one per service code (the 400 cause covers six codes in one cluster).

Shared Smithy grounding (services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json): ListAWSDefaultServiceQuotas takes a required ServiceCode (length 1-63, pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$) and returns {Quotas: ServiceQuotaListDefinition, NextToken}; its modelled errors are AccessDeniedException(403), IllegalArgumentException(400), InvalidPaginationTokenException(400), NoSuchResourceException(404), ServiceException(500), TooManyRequestsException(429). A ServiceQuota row carries ServiceCode, ServiceName, QuotaArn, QuotaCode, QuotaName, Value, Unit, Adjustable, GlobalQuota, UsageMetric, Period, QuotaContext and Description. AWS answers 200 with one row per published default quota for every ServiceCode that ListServices returns; a ServiceCode AWS does not know is refused 404 NoSuchResourceException ("The specified resource does not exist."), never 400.

Cause 1 of 10: amplifygen3 (and, in the same cluster, assurance, cloudwatchprofiles, end-user-messaging, network-security-manager, osm).
AWS: 200 with the code's default quota rows, e.g. amplifygen3 L-2C5A1F23 'Max timeout per hosting compute function invocation' Unit Seconds Value 60, L-886D63B5 'Max total source upload storage per account' Unit Gigabytes Value 50 Period {MINUTE,5} (recorded response).
Emulator: HTTP 400 and no body rows at all — the whole $.Quotas member is absent (replay: "status: expected 200, got 400", "$.Quotas: missing"). A 400 for a ServiceCode AWS publishes quotas for is wrong twice over: the status, and the error class — the only status AWS uses for an unrecognised ServiceCode is 404 NoSuchResourceException with message "The specified resource does not exist." (fixed text; no variable parts).
Why: a client enumerating quotas for these services gets a client-error exception instead of the quota list, so quota-driven logic aborts rather than reading a limit.
Fix: the ListAWSDefaultServiceQuotas handler's service-code lookup plus the seeded default-quota catalog for these six codes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-amplifygen3#task#1.

Cause 2 of 10: emr-serverless (same empty-catalog cluster also covers outposts, rbin, resource-explorer-2, rum, s3-outposts, s3files, shield, sms, snowball, vmimportexport, workspaces-instances).
AWS: 200 with rows, e.g. L-D05C8A75 'Max concurrent vCPUs per account' Value 16 Adjustable true with UsageMetric {AWS/Usage, ResourceCount, Sum, dims Resource=vCPU Service='EMR Serverless' Type=Resource}, and L-1F2073CE 'Max concurrent flex vCPUs per account' Value 16 (recorded response).
Emulator: 200 with an empty Quotas list — every recorded element is reported missing ($.Quotas[0], $.Quotas[1] ...).
Why: callers see the service as having no quotas, so any limit check silently passes or divides by nothing.
Fix: seed the default-quota catalog for these service codes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-emr-serverless#task#1.

Cause 3 of 10: inspector2 (cluster also covers license-manager-linux-subscriptions, opensearch, pcs, private-networks, resource-groups, thinclient, timestream-influxdb).
AWS: 200 with rows, e.g. L-3CFEE10A 'Number of Suppression Rules' Value 500 Adjustable false (recorded response).
Emulator: 200 with an empty Quotas list ($.Quotas[0] missing).
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-inspector2#task#1.

Cause 4 of 10: kinesisanalytics (cluster also covers launchwizard, license-manager-user-subscriptions, marketplaceagreement, migrationhubstrategy, qapps, refactor-spaces, route53profiles, scn, tnb, wam).
AWS: 200 with rows, e.g. L-3729A2EF 'Application count' Value 100 Adjustable true, L-59171AE6 'Input Parallelism in input streams for SQL applications' Value 64, L-90BEDB9D 'SQL Kinesis Processing Units (KPUs)' Value 8, L-3A88E041 'Apache Flink Kinesis Processing Units (KPUs)' Value 64 (recorded response).
Emulator: 200 with an empty Quotas list.
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-kinesisanalytics#task#1.

Cause 5 of 10: license-manager (cluster also covers macie2, repostspace, security-ir).
AWS: 200 with 25 rows, e.g. L-30F617EC 'Number of instances aggregated per license asset group per organization' Value 50000, L-CDB75D7A 'License configurations' Value 25, L-A6872F54 'Rules per custom license asset ruleset' Value 5 (recorded response).
Emulator: 200 with an empty Quotas list ($.Quotas[0]..$.Quotas[24] missing).
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-license-manager#task#1.

Cause 6 of 10: logs (cluster also covers wisdom, workspaces-web).
AWS: 200 with 69 rows, e.g. L-FB8CE9B0 'PutBearerTokenAuthentication throttle limit in transactions per second in a burst' Value 10, L-9D43025B 'DescribeSubscriptionFilters throttle limit in transactions per second' Value 5 Period {SECOND,1} with UsageMetric CallCount (recorded response).
Emulator: 200 with an empty Quotas list.
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-logs#task#1.

Cause 7 of 10: lookoutvision (cluster also covers mediapackagev2, ssm-quicksetup).
AWS: 200 with 15 rows, e.g. L-64685F61 'Maximum number of projects' Value 100, L-9A58AC7A 'Maximum number of DetectAnomalies API requests per second' Value 10 Period {SECOND,1} (recorded response).
Emulator: 200 with an empty Quotas list.
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-lookoutvision#task#1.

Cause 8 of 10: m2 (cluster also covers networkinsights).
AWS: 200 with rows, e.g. L-5D943D0B 'Max number of EFS filesystems per environment' Value 1, L-24ACBEAE 'Max Instances Per High Availability Environment' Value 12, L-00464274 'Max Applications Per AWS Account' Value 20 (recorded response).
Emulator: 200 with an empty Quotas list.
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-m2#task#1.

Cause 9 of 10: mediaconnect (cluster also covers mediastore, rolesanywhere, route53-recovery-readiness, rtbfabric).
AWS: 200 with rows, e.g. L-A99016A8 'Flows' Value 20 Adjustable true, L-6C50CD26 'RouterNetworkInterfaces' Value 10, L-1D9B2049 'StandardTypeDestinationEndpoints' Value 1000 (recorded response).
Emulator: 200 with an empty Quotas list.
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-mediaconnect#task#1.

Cause 10 of 10: medialive (cluster also covers robomaker).
AWS: 200 with 24 rows, e.g. L-D1AFAF75 'Channels' Value 5, L-9E4BC4C0 'CloudWatch Alarm Templates' Value 200, L-019F695A 'EventBridge Rule Template Groups' Value 20 (recorded response).
Emulator: 200 with an empty Quotas list.
Why/Fix: as cause 2.
Traces: service-quotas-catalog-list-aws-default-service-quotas-medialive#task#1.

Note: open issue 20261206T074357Z-service-quotas-default-quota-catalog-group-t-application-signals-cassandra.md and 20261216T033417Z-service-quotas-default-quota-catalogs-pair-quotacodes-with.md own other clusters of this corpus; none of the ten causes above is carried by them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, operation ListAWSDefaultServiceQuotas, service service-quotas:
- amplifygen3 (+assurance, cloudwatchprofiles, end-user-messaging, network-security-manager, osm): expected status 200, actual 400; '$.Quotas: missing (expected [ ...L-2C5A1F23 'Max timeout per hosting compute function invocation' Unit Seconds Value 60.0..., L-886D63B5 'Max total source upload storage per account' Unit Gigabytes Value 50.0... ], got None)'.
- emr-serverless (+11 codes): status 200/200 but '$.Quotas[0]: missing (expected L-D05C8A75 Max concurrent vCPUs per account, Value 16.0, got None)', '$.Quotas[1]: missing (expected L-1F2073CE Max concurrent flex vCPUs per account, Value 16.0, got None)'.
- inspector2 (+7 codes): '$.Quotas[0]: missing (expected L-3CFEE10A Number of Suppression Rules, Value 500.0, got None)'.
- kinesisanalytics (+10 codes): '$.Quotas[0..3]: missing (expected L-3729A2EF/L-59171AE6/L-90BEDB9D/L-3A88E041, Values 100.0/64.0/8.0/64.0, got None)'.
- license-manager (+3 codes): '$.Quotas[0..24]: missing (expected L-30F617EC Value 50000.0, L-CDB75D7A Value 25.0, L-A6872F54 Value 5.0, L-9FC671A7 Value 25.0, ...)'.
- logs (+2 codes): '$.Quotas[0..68]: missing (expected L-FB8CE9B0 Value 10.0, L-9D43025B Value 5.0, L-F738B5C5 Value 5.0, L-4A1D48B1 ...)'.
- lookoutvision (+2 codes): '$.Quotas[0..14]: missing (expected L-64685F61 Value 100.0, L-A2F581AB Value 3.0, L-9A58AC7A Value 10.0, L-D146B80F Value 4000.0, ...)'.
- m2 (+1 code): '$.Quotas[0..5]: missing (expected L-5D943D0B Value 1.0, L-24ACBEAE Value 12.0, L-536F13DF Value 10.0, L-00464274 Value 20.0, L-6851C542 Value 20.0, ...)'.
- mediaconnect (+4 codes): '$.Quotas[0..9]: missing (expected L-25EA13F4 Value 50.0, L-A99016A8 Value 20.0, L-6C50CD26 Value 10.0, L-1D9B2049 Value 1000.0, ...)'.
- medialive (+1 code): '$.Quotas[0..23]: missing (expected L-9E4BC4C0 Value 200.0, L-D1AFAF75 Value 5.0, L-019F695A Value 20.0, L-BDF24E14 Value 100.0, ...)'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. For each cause, issue the fixture's single step task#1: POST / with X-Amz-Target ServiceQuotasV20190624.ListAWSDefaultServiceQuotas and body {"ServiceCode":"<code>"} for <code> in amplifygen3, emr-serverless, inspector2, kinesisanalytics, license-manager, logs, lookoutvision, m2, mediaconnect, medialive.
3. Observe HTTP 400 for amplifygen3 (and assurance, cloudwatchprofiles, end-user-messaging, network-security-manager, osm) and a 200 with an empty Quotas array for the rest; the recorded responses carry 200 with the full default-quota row set.
