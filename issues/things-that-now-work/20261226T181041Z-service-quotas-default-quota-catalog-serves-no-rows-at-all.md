Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement service-quotas-catalog-list-aws-default-service-quotas-migrationhubstrategy service-quotas-catalog-list-aws-default-service-quotas-qapps service-quotas-catalog-list-aws-default-service-quotas-refactor-spaces service-quotas-catalog-list-aws-default-service-quotas-route53profiles service-quotas-catalog-list-aws-default-service-quotas-scn service-quotas-catalog-list-aws-default-service-quotas-tnb service-quotas-catalog-list-aws-default-service-quotas-wam service-quotas-catalog-list-aws-default-service-quotas-neptune service-quotas-catalog-list-aws-default-service-quotas-social-messaging service-quotas-catalog-list-aws-default-service-quotas-supportauthz service-quotas-catalog-list-aws-default-service-quotas-networkmonitor service-quotas-catalog-list-aws-default-service-quotas-securityagent service-quotas-catalog-list-aws-default-service-quotas-serverlessrepo service-quotas-catalog-list-aws-default-service-quotas-ssm-sap service-quotas-catalog-list-aws-default-service-quotas-support service-quotas-catalog-list-aws-default-service-quotas-translate service-quotas-catalog-list-aws-default-service-quotas-oam service-quotas-catalog-list-aws-default-service-quotas-polly service-quotas-catalog-list-aws-default-service-quotas-profile service-quotas-catalog-list-aws-default-service-quotas-sdb service-quotas-catalog-list-aws-default-service-quotas-observabilityadmin service-quotas-catalog-list-aws-default-service-quotas-omics service-quotas-catalog-list-aws-default-service-quotas-opensearch service-quotas-catalog-list-aws-default-service-quotas-pcs service-quotas-catalog-list-aws-default-service-quotas-private-networks service-quotas-catalog-list-aws-default-service-quotas-resource-groups service-quotas-catalog-list-aws-default-service-quotas-thinclient service-quotas-catalog-list-aws-default-service-quotas-timestream-influxdb service-quotas-catalog-list-aws-default-service-quotas-osm service-quotas-catalog-list-aws-default-service-quotas-outposts service-quotas-catalog-list-aws-default-service-quotas-rbin service-quotas-catalog-list-aws-default-service-quotas-resource-explorer-2 service-quotas-catalog-list-aws-default-service-quotas-rum service-quotas-catalog-list-aws-default-service-quotas-s3-outposts service-quotas-catalog-list-aws-default-service-quotas-s3files service-quotas-catalog-list-aws-default-service-quotas-shield service-quotas-catalog-list-aws-default-service-quotas-sms service-quotas-catalog-list-aws-default-service-quotas-snowball service-quotas-catalog-list-aws-default-service-quotas-vmimportexport service-quotas-catalog-list-aws-default-service-quotas-workspaces-instances service-quotas-catalog-list-aws-default-service-quotas-panorama
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[*]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 39526caf290c4d9dac32db2166d520bf60cc7343

# Default-quota catalog serves no rows at all for marketplaceagreement neptune networkmonitor and seven more service codes

> _Note: this issue was identified against the code base at commit `39526caf290c4d9dac32db2166d520bf60cc7343`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
TEN causes, one shared fault class: for ten ServiceCodes the seeded default-quota catalog that backs service-quotas ListAWSDefaultServiceQuotas publishes NONE of the rows AWS publishes. In every case the emulator answers HTTP 200 with a well-formed ListAWSDefaultServiceQuotasResponse — there is no status divergence and no error-code divergence — but `Quotas` does not contain any of the recorded rows, so every expected element is reported by the replay as `missing ... got None` against positional keys $.Quotas[0]..$.Quotas[N]. ALL TEN causes must be closed: each ServiceCode is seeded independently in the catalog, so closing one leaves the other nine diverging.

Ownership note: this replay produced 102 divergence clusters, all of them service-quotas/ListAWSDefaultServiceQuotas; 65 are already owned by an open issue that carries their replay key and none is blocked by a stub. The 37 remaining clusters are net-new and are filed as four bundles (this one plus three siblings). No open service-quotas issue carries any of the replay keys below: 20261217T091354Z-...-drops-published-quota-rows-for.md (chime/cloudwatch/cognito-idp and seven more), 20261217T091354Z-...-re-words-descriptions-drops-rows.md (firehose/rds/sso and six more), 20261217T091354Z-...-binds-a-quota-row-s-name-value.md, 20261217T091613Z-...-omits-every-healthlake-elasticmapreduce-kms-iotthingsgraph-row.md, 20261223T065503Z-...-drops-rows-and-serves-null.md, 20261225T053337Z-...-binds-row-fields-to-the.md, 20261225T053337Z-...-omits-every-published-row-for.md (application-signals/chime/monitoring/quicksight), 20261225T121612Z-...-for-kendra-lex-license-manager.md, 20261225T231702Z-...-for nine service codes, 20261226T105638Z-...-codecatalyst-and-dataexchange-are.md, 20261226T112853Z-...-omits-acm-textract-and-verifiedpermissions.md, 20261111T000000Z-...-residual-misbound-rows-....md — every one of them covers DIFFERENT ServiceCodes.

AWS (common to all ten causes): Smithy, services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json — ListAWSDefaultServiceQuotas(ServiceCode required, @length 1..63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$; MaxResults @range 1..100; NextToken @length 0..2048, @pattern ^[a-zA-Z0-9/+]*={0,2}$) -> ListAWSDefaultServiceQuotasResponse{Quotas: ServiceQuotaListDefinition, NextToken}; modeled errors AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, TooManyRequestsException 429, ServiceException 500; the operation is @paginated (inputToken NextToken / outputToken NextToken / items Quotas / pageSize MaxResults). Smithy: ServiceQuota members ServiceCode (@length 1..63), ServiceName, QuotaArn, QuotaCode (@length 1..128), QuotaName, Value (QuotaValue double, @range 0..10000000000), Unit, Adjustable (boolean, @default false), GlobalQuota (boolean, @default false), UsageMetric (MetricInfo), Period (QuotaPeriod), Description (@length 0..350). The model enumerates NO per-service quota rows, so which rows a ServiceCode publishes and their field content is recorded behavior only; QuotaArn follows the template arn:aws:servicequotas:<region>::<ServiceCode>/<QuotaCode> (the region/account segments are environment values, not requirements).

Fix (common to all ten causes): the service-quotas default-quota catalog SEED DATA — the per-ServiceCode row table that ListAWSDefaultServiceQuotas reads (services/service-com-amazonaws-servicequotas-servicequotasv20190624/src/state.rs and the ListAWSDefaultServiceQuotas handler under services/service-com-amazonaws-servicequotas-servicequotasv20190624/src/ops/). It is NOT the serializer and NOT the handler's status path: the response is already HTTP 200 and correctly shaped; the catalog simply has no rows registered for these ServiceCodes.

Why (common to all ten causes): ListAWSDefaultServiceQuotas is the discovery call a capacity-planning, quota-increase or guardrail tool makes before it sizes work or files a RequestServiceQuotaIncrease. With the catalog empty for a ServiceCode, the client cannot distinguish 'this service publishes no quota' from 'this quota does not exist', so it either reports the service as unquota'd or substitutes a limit it invented. Because the operation is @paginated, a paginating consumer also sees zero pages where AWS returns one or more for the same MaxResults, and any code that asserts a non-empty first page breaks.

Cause 1 of 10 — ServiceCode 'marketplaceagreement' (fixture service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement, step task#1; this cluster also covers the migrationhubstrategy, qapps, refactor-spaces, route53profiles, scn, tnb and wam fixtures, 8 affected steps).
AWS: as quoted above. The recording answers HTTP 200 with four rows for ServiceName 'AWS Marketplace Agreement Service': L-F1BF419D 'Active agreements per resource' (Adjustable true, GlobalQuota false, Unit 'None', Value 100.0), L-A67D6489 'Agreement value for targeted proposal' (Adjustable true, Value 1000000000.0), L-C00A36D2 'Agreement value for general proposal' (Adjustable true, Value 1000000.0) and L-1D52CF88 'Free trials per resource' (Adjustable false, Value 1.0), each with QuotaArn arn:aws:servicequotas:<region>::marketplaceagreement/<QuotaCode>.
Emulator: HTTP 200 with none of those rows — all four keys $.Quotas[0]..$.Quotas[3] report `missing ... got None`.
Why: as above — and the three 'agreement value' ceilings are exactly the bounds a proposal-creation client validates against before calling the Marketplace Agreement APIs.
Fix: as above, for ServiceCode 'marketplaceagreement'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement#task#1 (representative of an 8-step cluster).

Cause 2 of 10 — ServiceCode 'neptune' (fixture service-quotas-catalog-list-aws-default-service-quotas-neptune, step task#1; cluster also covers the social-messaging and supportauthz fixtures, 3 affected steps).
AWS: as quoted above. The recording answers HTTP 200 with 13 rows for ServiceName 'Amazon Neptune', among them L-368A3E00 'DB instances' (Adjustable true, Unit 'None', Value 40.0), L-A425F59F 'Cluster endpoints per DB cluster' (Value 5.0), L-22818E49 'Reserved DB instances' (Value 40.0), L-6D17A5A2 'DB clusters' (Value 40.0) and L-D6543DBD 'DB cluster manuals snapshots' (Value 100.0).
Emulator: HTTP 200 with an empty catalog for the code — keys $.Quotas[0]..$.Quotas[12] all report `missing ... got None`.
Why: as above; a client provisioning Neptune clusters reads no DB-instance/DB-cluster ceiling at all.
Fix: as above, for ServiceCode 'neptune'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-neptune#task#1 (representative of a 3-step cluster).

Cause 3 of 10 — ServiceCode 'networkmonitor' (fixture service-quotas-catalog-list-aws-default-service-quotas-networkmonitor, step task#1; cluster also covers securityagent, serverlessrepo, ssm-sap, support and translate, 6 affected steps).
AWS: as quoted above. The recording answers HTTP 200 with three rows for ServiceName 'Amazon CloudWatch Network Monitor': L-A8FA6DFE 'Number of probes per subnet for each monitor' (Adjustable true, Value 4.0, Period {PeriodUnit MINUTE, PeriodValue 5}, UsageMetric {MetricNamespace 'AWS/Usage', MetricName 'ResourceCount', MetricStatisticRecommendation 'Maximum', MetricDimensions {Class 'None', Resource 'ActiveNetworkMonitorProbesPerSubnet', Service 'NetworkMonitor', Type 'Resource'}}), L-F192A8D6 'Number of probes per monitor' (Value 24.0, Resource dimension 'ActiveNetworkMonitorProbes') and L-A4298AB9 'Number of monitors per account per AWS region'.
Emulator: HTTP 200 with none of them — $.Quotas[0]..$.Quotas[2] all `missing ... got None`.
Why: as above; the absent UsageMetric dimensions also break the CloudWatch AWS/Usage lookup each row is supposed to point at.
Fix: as above, for ServiceCode 'networkmonitor'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-networkmonitor#task#1 (representative of a 6-step cluster).

Cause 4 of 10 — ServiceCode 'oam' (fixture service-quotas-catalog-list-aws-default-service-quotas-oam, step task#1; cluster also covers polly, profile and sdb, 4 affected steps).
AWS: as quoted above. The recording answers HTTP 200 with 18 rows for ServiceName 'Amazon CloudWatch Observability Access Manager', among them L-1DA9A53C 'Rate of DeleteLink requests' (Adjustable false, Value 10.0, Period {SECOND,1}, UsageMetric MetricDimensions {Class 'None', Resource 'DeleteLink', Service 'Observability Access Manager', Type 'API'}), L-022081A8 'Rate of ListSinks requests' (Value 10.0) and L-143B6A4E 'Rate of DeleteSink requests' (Value 10.0).
Emulator: HTTP 200 with an empty catalog — $.Quotas[0]..$.Quotas[17] all `missing ... got None`.
Why: as above; these are the per-second API ceilings an OAM link/sink management client throttles itself against.
Fix: as above, for ServiceCode 'oam'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-oam#task#1 (representative of a 4-step cluster).

Cause 5 of 10 — ServiceCode 'observabilityadmin' (fixture service-quotas-catalog-list-aws-default-service-quotas-observabilityadmin, step task#1).
AWS: as quoted above. The recording answers HTTP 200 with 47 rows for ServiceName 'Amazon CloudWatch Observability Admin', among them L-EAAAE20E 'GetThirdPartyTelemetryEnrichment throttle limit in transactions per second' (Adjustable false, Value 5.0, Period {SECOND,1}, UsageMetric MetricDimensions {Resource 'GetThirdPartyTelemetryEnrichment', Service 'CloudWatch', Type 'API'}), L-4E76C898 'ListConnectors throttle limit in transactions per second' (Value 5.0, no UsageMetric) and L-A819B6E7 'StopThirdPartyTelemetryEnrichment throttle limit in transactions per second'.
Emulator: HTTP 200 with none of them — all 47 positional keys $.Quotas[0]..$.Quotas[46] report `missing ... got None`.
Fix: as above, for ServiceCode 'observabilityadmin'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-observabilityadmin#task#1.

Cause 6 of 10 — ServiceCode 'omics' (fixture service-quotas-catalog-list-aws-default-service-quotas-omics, step task#1).
AWS: as quoted above. The recording answers HTTP 200 with 26 rows for ServiceName 'AWS HealthOmics', among them L-A30FD31B 'Workflows - Maximum concurrent active runs using static run storage' (Adjustable true, Value 10.0), L-911E26A1 'Storage - Maximum concurrent read set activation jobs' (Value 25.0), L-C9679DBC 'Workflows - Maximum runs (active or inactive)' (Value 100000.0) and L-899DA104 'Analytics - Maximum variant stores' (Value 10.0).
Emulator: HTTP 200 with an empty catalog — $.Quotas[0]..$.Quotas[25] all `missing ... got None`.
Fix: as above, for ServiceCode 'omics'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-omics#task#1.

Cause 7 of 10 — ServiceCode 'opensearch' (fixture service-quotas-catalog-list-aws-default-service-quotas-opensearch, step task#1; cluster also covers pcs, private-networks, resource-groups, thinclient and timestream-influxdb, 6 affected steps).
AWS: as quoted above. The recording answers HTTP 200 with the row L-B9142967 'OpenSearch Applications per region' (ServiceName 'OpenSearch Application', Adjustable true, GlobalQuota false, Unit 'None', Value 30.0, QuotaArn arn:aws:servicequotas:<region>::opensearch/L-B9142967).
Emulator: HTTP 200 with that row absent — $.Quotas[0] reports `missing ... got None`.
Fix: as above, for ServiceCode 'opensearch'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-opensearch#task#1 (representative of a 6-step cluster).

Cause 8 of 10 — ServiceCode 'osm' (fixture service-quotas-catalog-list-aws-default-service-quotas-osm, step task#1).
AWS: as quoted above. The recording answers HTTP 200 with 28 rows for ServiceName 'Amazon OpenSearch Memory', among them L-5D738FD4 'Rate of ListEvents requests' (Adjustable true, Value 50.0, Period {SECOND,1}, UsageMetric MetricDimensions {Resource 'ListEvents', Service 'OpenSearch Memory', Type 'API'}), L-7DEFFDDB 'Rate of GetEvent requests' (Value 100.0) and L-EED20E3E 'Rate of CreateSpace requests'.
Emulator: HTTP 200 with none of them — $.Quotas[0]..$.Quotas[27] all `missing ... got None`.
Fix: as above, for ServiceCode 'osm'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-osm#task#1.

Cause 9 of 10 — ServiceCode 'outposts' (fixture service-quotas-catalog-list-aws-default-service-quotas-outposts, step task#1; cluster also covers rbin, resource-explorer-2, rum, s3-outposts, s3files, shield, sms, snowball, vmimportexport and workspaces-instances, 11 affected steps).
AWS: as quoted above. The recording answers HTTP 200 with two rows for ServiceName 'AWS Outposts': L-3D389D34 'Outpost sites' (Adjustable true, Unit 'None', Value 100.0) and L-0B277C74 'Outposts per site' (Adjustable true, Value 10.0).
Emulator: HTTP 200 with both absent — $.Quotas[0] and $.Quotas[1] report `missing ... got None`.
Fix: as above, for ServiceCode 'outposts'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-outposts#task#1 (representative of an 11-step cluster).

Cause 10 of 10 — ServiceCode 'panorama' (fixture service-quotas-catalog-list-aws-default-service-quotas-panorama, step task#1).
AWS: as quoted above. The recording answers HTTP 200 with 21 rows for ServiceName 'AWS Panorama', among them L-060C17BA 'Node packages' (Adjustable false, Value 50.0), L-90577688 'Applications per device' (Value 10.0), L-BB504503 'Package artifact size' (Unit 'Gigabytes', Value 8.0), L-F66DA511 'Rate of deployments' (Value 200.0) and L-02C701B0 'Rate of DescribePackage API requests'.
Emulator: HTTP 200 with none of them — $.Quotas[0]..$.Quotas[20] all `missing ... got None`.
Fix: as above, for ServiceCode 'panorama'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-panorama#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the :37927 data listener accepts), bootstrap_signal false, 256 fixtures replayed, 277 steps (132 passed / 145 mismatched / 0 errored / 0 blocked), score_pct 47.7, divergence_count 102. Every cluster is service-quotas/ListAWSDefaultServiceQuotas; 65 carry a non-empty owned_by and none carries a stub_path, leaving 37 net-new clusters, of which the ten below are bundled here. Every cluster below has owned_by: [] and stub_path: "".

Cause 1 — fixture service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement, step task#1, verdict mismatch, expected_status 200, actual_status 200, affected_count 8, 4 diverging keys.
  $.Quotas[0]: missing (expected {'Adjustable': True, 'Description': 'The maximum number of active agreements that you can create per resource per account.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::marketplaceagreement/L-F1BF419D', 'QuotaCode': 'L-F1BF419D', 'QuotaName': 'Active agreements per resource', 'ServiceCode': 'marketplaceagreement', 'ServiceName': 'AWS Marketplace Agreement Service', 'Unit': 'None', 'Value': 100.0}, got None)
  $.Quotas[1]: missing (expected L-A67D6489 'Agreement value for targeted proposal', Value 1000000000.0, got None)
  $.Quotas[2]: missing (expected L-C00A36D2 'Agreement value for general proposal', Value 1000000.0, got None)
  $.Quotas[3]: missing (expected L-1D52CF88 'Free trials per resource', Adjustable False, Value 1.0, got None)
  divergence_key: service=service-quotas|ListAWSDefaultServiceQuotas|status=200->200|keys=$.Quotas[0],$.Quotas[1],$.Quotas[2],$.Quotas[3]
  affected: marketplaceagreement#task#1, migrationhubstrategy#task#1, qapps#task#1, refactor-spaces#task#1, route53profiles#task#1, scn#task#1, tnb#task#1, wam#task#1

Cause 2 — fixture ...-neptune, step task#1, mismatch, 200 -> 200, affected_count 3, 13 diverging keys ($.Quotas[0]..$.Quotas[12], all `missing ... got None`).
  $.Quotas[0]: missing (expected {'Adjustable': True, 'Description': 'The maximum number of DB instances.', 'QuotaArn': 'arn:aws:servicequotas:us-west-2::neptune/L-368A3E00', 'QuotaCode': 'L-368A3E00', 'QuotaName': 'DB instances', 'ServiceCode': 'neptune', 'ServiceName': 'Amazon Neptune', 'Unit': 'None', 'Value': 40.0}, got None)
  $.Quotas[1]: missing (expected L-A425F59F 'Cluster endpoints per DB cluster', Value 5.0, got None); $.Quotas[2]: L-22818E49 'Reserved DB instances' 40.0; $.Quotas[3]: L-6D17A5A2 'DB clusters' 40.0; $.Quotas[4]: L-D6543DBD 'DB cluster manuals snapshots' 100.0; $.Quotas[5]: event subscriptions.
  affected: neptune#task#1, social-messaging#task#1, supportauthz#task#1

Cause 3 — fixture ...-networkmonitor, step task#1, mismatch, 200 -> 200, affected_count 6, keys $.Quotas[0],$.Quotas[1],$.Quotas[2].
  $.Quotas[0]: missing (expected {'Adjustable': True, 'Description': 'The maximum number of probes that a subnet in a monitor can have.', 'Period': {'PeriodUnit': 'MINUTE', 'PeriodValue': 5}, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::networkmonitor/L-A8FA6DFE', 'QuotaCode': 'L-A8FA6DFE', 'QuotaName': 'Number of probes per subnet for each monitor', 'ServiceName': 'Amazon CloudWatch Network Monitor', 'UsageMetric': {'MetricDimensions': {'Class': 'None', 'Resource': 'ActiveNetworkMonitorProbesPerSubnet', 'Service': 'NetworkMonitor', 'Type': 'Resource'}, 'MetricName': 'ResourceCount', 'MetricNamespace': 'AWS/Usage', 'MetricStatisticRecommendation': 'Maximum'}, 'Value': 4.0}, got None)
  $.Quotas[1]: L-F192A8D6 'Number of probes per monitor' 24.0; $.Quotas[2]: L-A4298AB9 'Number of monitors per account per AWS region'.
  affected: networkmonitor#task#1, securityagent#task#1, serverlessrepo#task#1, ssm-sap#task#1, support#task#1, translate#task#1

Cause 4 — fixture ...-oam, step task#1, mismatch, 200 -> 200, affected_count 4, 18 keys $.Quotas[0]..$.Quotas[17] all `missing ... got None`.
  $.Quotas[0]: missing (expected L-1DA9A53C 'Rate of DeleteLink requests', Adjustable False, Value 10.0, Period {SECOND,1}, UsageMetric MetricDimensions {Resource 'DeleteLink', Service 'Observability Access Manager', Type 'API'}, got None); $.Quotas[1]: L-022081A8 'Rate of ListSinks requests' 10.0; $.Quotas[2]: L-143B6A4E 'Rate of DeleteSink requests' 10.0.
  affected: oam#task#1, polly#task#1, profile#task#1, sdb#task#1

Cause 5 — fixture ...-observabilityadmin, step task#1, mismatch, 200 -> 200, 47 keys $.Quotas[0]..$.Quotas[46] all `missing ... got None`.
  $.Quotas[0]: missing (expected L-EAAAE20E 'GetThirdPartyTelemetryEnrichment throttle limit in transactions per second', Adjustable False, Value 5.0, got None); $.Quotas[1]: L-4E76C898 'ListConnectors throttle limit in transactions per second' 5.0; $.Quotas[2]: L-A819B6E7 'StopThirdPartyTelemetryEnrichment throttle limit in transactions per second'.

Cause 6 — fixture ...-omics, step task#1, mismatch, 200 -> 200, 26 keys $.Quotas[0]..$.Quotas[25] all `missing ... got None`.
  $.Quotas[0]: L-A30FD31B 'Workflows - Maximum concurrent active runs using static run storage' 10.0; $.Quotas[1]: L-911E26A1 'Storage - Maximum concurrent read set activation jobs' 25.0; $.Quotas[2]: L-C9679DBC 'Workflows - Maximum runs (active or inactive)' 100000.0; $.Quotas[3]: L-899DA104 'Analytics - Maximum variant stores' 10.0.

Cause 7 — fixture ...-opensearch, step task#1, mismatch, 200 -> 200, affected_count 6, key $.Quotas[0].
  $.Quotas[0]: missing (expected {'Adjustable': True, 'Description': 'The maximum number of applications per account per region.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::opensearch/L-B9142967', 'QuotaCode': 'L-B9142967', 'QuotaName': 'OpenSearch Applications per region', 'ServiceCode': 'opensearch', 'ServiceName': 'OpenSearch Application', 'Unit': 'None', 'Value': 30.0}, got None)
  affected: opensearch#task#1, pcs#task#1, private-networks#task#1, resource-groups#task#1, thinclient#task#1, timestream-influxdb#task#1

Cause 8 — fixture ...-osm, step task#1, mismatch, 200 -> 200, 28 keys $.Quotas[0]..$.Quotas[27] all `missing ... got None`.
  $.Quotas[0]: L-5D738FD4 'Rate of ListEvents requests' 50.0; $.Quotas[1]: L-7DEFFDDB 'Rate of GetEvent requests' 100.0; $.Quotas[2]: L-EED20E3E 'Rate of CreateSpace requests' (ServiceName 'Amazon OpenSearch Memory').

Cause 9 — fixture ...-outposts, step task#1, mismatch, 200 -> 200, affected_count 11, keys $.Quotas[0],$.Quotas[1].
  $.Quotas[0]: missing (expected L-3D389D34 'Outpost sites', Adjustable True, Value 100.0, got None); $.Quotas[1]: missing (expected L-0B277C74 'Outposts per site', Value 10.0, got None)
  affected: outposts#task#1, rbin#task#1, resource-explorer-2#task#1, rum#task#1, s3-outposts#task#1, s3files#task#1, shield#task#1, sms#task#1, snowball#task#1, vmimportexport#task#1, workspaces-instances#task#1

Cause 10 — fixture ...-panorama, step task#1, mismatch, 200 -> 200, 21 keys $.Quotas[0]..$.Quotas[20] all `missing ... got None`.
  $.Quotas[0]: L-060C17BA 'Node packages' Adjustable False 50.0; $.Quotas[1]: L-90577688 'Applications per device' 10.0; $.Quotas[2]: L-BB504503 'Package artifact size' Unit 'Gigabytes' 8.0; $.Quotas[3]: L-F66DA511 'Rate of deployments' 200.0; $.Quotas[4]: L-02C701B0 'Rate of DescribePackage API requests'.

Smithy consulted: services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json — ListAWSDefaultServiceQuotas input/output signature, modeled errors and @paginated config, plus the ServiceQuota structure (Adjustable/GlobalQuota @default false, Description @length 0..350, Value @range 0..10000000000). The model enumerates no per-service quota rows, so the published row set is recorded behavior only.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. For each of the ten ServiceCodes below, call service-quotas ListAWSDefaultServiceQuotas with that ServiceCode and no NextToken: marketplaceagreement, neptune, networkmonitor, oam, observabilityadmin, omics, opensearch, osm, outposts, panorama.
3. Each call returns HTTP 200 with a well-formed ListAWSDefaultServiceQuotasResponse, but `Quotas` contains none of the recorded rows (e.g. ServiceCode='outposts' should contain L-3D389D34 'Outpost sites' Value 100.0 and L-0B277C74 'Outposts per site' Value 10.0, and contains neither; ServiceCode='opensearch' should contain L-B9142967 'OpenSearch Applications per region' Value 30.0 and does not).
4. Index the returned Quotas by QuotaCode and compare with the QuotaCodes quoted in the evidence for each cause — every one is absent.
5. After fixing, re-replay the fixture named in Issue-Trace AND every fixture named in Issue-Trace-Ids: each ServiceCode is seeded independently, so closing one cause does not close the other nine.
