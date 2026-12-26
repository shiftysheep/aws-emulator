Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-assurance
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-assurance service-quotas-catalog-list-aws-default-service-quotas-cloudwatchprofiles service-quotas-catalog-list-aws-default-service-quotas-end-user-messaging service-quotas-catalog-list-aws-default-service-quotas-migrationhuborchestrator service-quotas-catalog-list-aws-default-service-quotas-networkmonitor service-quotas-catalog-list-aws-default-service-quotas-securityagent service-quotas-catalog-list-aws-default-service-quotas-serverlessrepo service-quotas-catalog-list-aws-default-service-quotas-ssm-sap service-quotas-catalog-list-aws-default-service-quotas-support service-quotas-catalog-list-aws-default-service-quotas-translate service-quotas-catalog-list-aws-default-service-quotas-launchwizard service-quotas-catalog-list-aws-default-service-quotas-license-manager-user-subscriptions service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement service-quotas-catalog-list-aws-default-service-quotas-migrationhubstrategy service-quotas-catalog-list-aws-default-service-quotas-qapps service-quotas-catalog-list-aws-default-service-quotas-refactor-spaces service-quotas-catalog-list-aws-default-service-quotas-route53profiles service-quotas-catalog-list-aws-default-service-quotas-scn service-quotas-catalog-list-aws-default-service-quotas-tnb service-quotas-catalog-list-aws-default-service-quotas-wam service-quotas-catalog-list-aws-default-service-quotas-license-manager-linux-subscriptions service-quotas-catalog-list-aws-default-service-quotas-opensearch service-quotas-catalog-list-aws-default-service-quotas-pcs service-quotas-catalog-list-aws-default-service-quotas-private-networks service-quotas-catalog-list-aws-default-service-quotas-resource-groups service-quotas-catalog-list-aws-default-service-quotas-thinclient service-quotas-catalog-list-aws-default-service-quotas-timestream-influxdb service-quotas-catalog-list-aws-default-service-quotas-macie2 service-quotas-catalog-list-aws-default-service-quotas-repostspace service-quotas-catalog-list-aws-default-service-quotas-security-ir service-quotas-catalog-list-aws-default-service-quotas-mediapackage service-quotas-catalog-list-aws-default-service-quotas-ssm-contacts service-quotas-catalog-list-aws-default-service-quotas-waf-regional service-quotas-catalog-list-aws-default-service-quotas-mediapackagev2 service-quotas-catalog-list-aws-default-service-quotas-network-security-manager service-quotas-catalog-list-aws-default-service-quotas-ssm-quicksetup service-quotas-catalog-list-aws-default-service-quotas-mediastore service-quotas-catalog-list-aws-default-service-quotas-rolesanywhere service-quotas-catalog-list-aws-default-service-quotas-route53-recovery-readiness service-quotas-catalog-list-aws-default-service-quotas-rtbfabric service-quotas-catalog-list-aws-default-service-quotas-mediatailor service-quotas-catalog-list-aws-default-service-quotas-mgn service-quotas-catalog-list-aws-default-service-quotas-signer
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[*]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 82902cd86b2716e5c1975167976af1eba9b88abe

# Default-quota catalog serves an empty Quotas list for assurance cloudwatchprofiles end-user-messaging and seven more codes

> _Note: this issue was identified against the code base at commit `82902cd86b2716e5c1975167976af1eba9b88abe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ListAWSDefaultServiceQuotas answers HTTP 200 for these ServiceCodes but returns a Quotas list that contains NONE of the rows AWS publishes for them: every expected element compares as `$.Quotas[<n>]: missing (expected {...}, got None)`, i.e. the seeded default-quota catalog has no entry at all for the ServiceCode. The status, the shape and the envelope are correct; the body is empty where AWS returns the whole published catalog.

Smithy (services/service-com-amazonaws-servicequotas-servicequotasv20190624, shared by all ten causes): ListAWSDefaultServiceQuotas takes a required ServiceCode (@length 1-63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$) plus optional NextToken/MaxResults and returns Quotas: ServiceQuotaListDefinition + NextToken; it is @paginated(inputToken=NextToken, outputToken=NextToken, items=Quotas, pageSize=MaxResults, MaxResults @range 1-100). Each ServiceQuota carries ServiceCode, ServiceName, QuotaArn, QuotaCode (@length 1-128), QuotaName, Value (QuotaValue @range 0-10000000000), Unit, Adjustable (default false), GlobalQuota (default false), UsageMetric, Period, QuotaContext and Description (@length 0-350). Modelled errors are AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, ServiceException 500, TooManyRequestsException 429 — none applies, every diverging step is 200/200. The model does not enumerate catalog CONTENTS, so the row sets below are recorded behavior only: they are the rows the recorded AWS responses return for each ServiceCode.

This bundle carries TEN separate causes, one per ServiceCode cluster; ALL TEN must be closed before submitting.

Cause 1 of 10 - ServiceCode 'assurance' (fixture service-quotas-catalog-list-aws-default-service-quotas-assurance, step task#1).
AWS: returns the full AWS Assurance catalog - 95 rows, one per API throttle, e.g. L-E57C7FF8 'Transactions per second (TPS) for the UpdateEvidence API' (Adjustable false, Period 1 SECOND, Unit None, Value 20, UsageMetric AWS/Usage CallCount with MetricDimensions Resource 'UpdateEvidence', Service 'Assurance', Type 'API'), L-7C319118 CreateFramework (Value 2) and L-DF998DFF GetComment, each with QuotaArn arn:aws:servicequotas:<region>::assurance/<QuotaCode>, ServiceCode 'assurance', ServiceName 'AWS Assurance'.
Emulator: 200 with $.Quotas[0] .. $.Quotas[94] all missing - the list is empty for this ServiceCode.
Why: a client enumerating Assurance default quotas discovers nothing, so quota lookups and increase-request flows report that no quota exists for codes AWS does publish, and usage-vs-quota dashboards built on the AWS/Usage CallCount dimensions resolve nothing.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'assurance' (no rows are seeded) and the ListAWSDefaultServiceQuotas handler that projects seed rows into ServiceQuota members.
Traces: service-quotas-catalog-list-aws-default-service-quotas-assurance#task#1.

Cause 2 of 10 - ServiceCode 'cloudwatchprofiles' (fixture service-quotas-catalog-list-aws-default-service-quotas-cloudwatchprofiles, step task#1).
AWS: returns 9 Amazon CloudWatch Profiles rows, e.g. L-F78D421D 'Rate of SelectProfileSeries requests' (Adjustable true, Period 1 SECOND, Value 5, UsageMetric MetricDimensions Resource 'SelectProfileSeries', Service 'CloudWatch', Type 'API'), L-3ABA75C1 GetProfileLabelValues (Value 5) and L-A2AE7ACB GetProfileSeries, ServiceName 'Amazon CloudWatch Profiles'.
Emulator: 200 with $.Quotas[0] .. $.Quotas[8] all missing.
Why: the whole per-API request-rate catalog for CloudWatch Profiles is undiscoverable, so client-side throttling and capacity planning have no limits to read.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'cloudwatchprofiles'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-cloudwatchprofiles#task#1.

Cause 3 of 10 - ServiceCode 'end-user-messaging' and the seven codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-end-user-messaging, step task#1; the same cluster also covers migrationhuborchestrator, networkmonitor, securityagent, serverlessrepo, ssm-sap, support and translate).
AWS: returns the AWS End User Messaging rows, e.g. L-983B073D 'BrandProfiles' (Adjustable true, Period 5 MINUTE, Value 25, UsageMetric AWS/Usage ResourceCount, MetricDimensions Resource 'BrandProfiles', Service 'End User Messaging', Type 'Resource'), L-DFB27F64 'NotifyCodeConfigurations' (Value 25) and L-5EA12AFB (attributes per brand profile, carrying QuotaContext with ContextScope RESOURCE / AdjustableAtLevel PER_RESOURCE); the other seven ServiceCodes in this cluster likewise return their published rows.
Emulator: 200 with $.Quotas[0..2] missing for end-user-messaging, and the same empty-catalog result for each of the seven clustered ServiceCodes.
Why: resource-count quotas (and their QuotaContext) are what a client uses to know whether a create call will be refused; with no rows at all the client cannot tell a quota exists, let alone that it is adjustable per resource.
Fix: the service-quotas default-quota catalog seed data for these eight ServiceCodes, including the QuotaContext projection.
Traces: service-quotas-catalog-list-aws-default-service-quotas-end-user-messaging#task#1 (cluster of 8 fixtures).

Cause 4 of 10 - ServiceCode 'launchwizard' and the nine codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-launchwizard, step task#1; cluster also covers license-manager-user-subscriptions, marketplaceagreement, migrationhubstrategy, qapps, refactor-spaces, route53profiles, scn, tnb, wam).
AWS: returns the AWS Launch Wizard rows L-B644EE89 'Settings Set' (Adjustable true, Value 50), L-E64920AC 'Active deployments' (75), L-0DE2E185 'In-Progress Deployments' (10) and L-067B0AC5 'Deployments' (300), ServiceName 'AWS Launch Wizard'; each clustered ServiceCode likewise returns its own published rows.
Emulator: 200 with $.Quotas[0..3] missing, and an empty catalog for each of the nine clustered ServiceCodes.
Why: ten service catalogs are entirely undiscoverable, so any console/SDK flow that lists default quotas for them renders an empty table instead of the published limits.
Fix: the service-quotas default-quota catalog seed data for these ten ServiceCodes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-launchwizard#task#1 (cluster of 10 fixtures).

Cause 5 of 10 - ServiceCode 'license-manager-linux-subscriptions' and the six codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-license-manager-linux-subscriptions, step task#1; cluster also covers opensearch, pcs, private-networks, resource-groups, thinclient, timestream-influxdb).
AWS: returns L-5373D1AB 'Number of discovered resources' (Adjustable false, Unit None, Value 5000, Description 'The total number of resources (EC2 instances) that can be discovered and displayed.', ServiceName 'AWS License Manager Linux Subscriptions'), and the published rows for each clustered ServiceCode.
Emulator: 200 with $.Quotas[0] missing, and an empty catalog for each clustered ServiceCode.
Why: the discovered-resource ceiling is what tells a client when discovery output will be truncated; absent, the client assumes no ceiling.
Fix: the service-quotas default-quota catalog seed data for these seven ServiceCodes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-license-manager-linux-subscriptions#task#1 (cluster of 7 fixtures).

Cause 6 of 10 - ServiceCode 'macie2' and the two codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-macie2, step task#1; cluster also covers repostspace and security-ir).
AWS: returns 25 Amazon Macie rows, e.g. L-08803FD0 'Preventative control monitoring' (Adjustable false, Value 10000), L-FEB8D34D 'Sensitive data discovery per month per account' (Adjustable true, Unit Terabytes, Value 5), L-6C7B3990 'Portable Document Format (.pdf) file size' (Unit Megabytes, Value 1024) and L-A8D2158C 'Sensitive data finding occurrences' (Value 15).
Emulator: 200 with $.Quotas[0] .. $.Quotas[24] missing, and an empty catalog for repostspace and security-ir.
Why: Macie's analysis-size and monitoring ceilings drive cost and coverage decisions; with no rows the client cannot read them, and Unit (Terabytes/Megabytes) is never surfaced at all.
Fix: the service-quotas default-quota catalog seed data for these three ServiceCodes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-macie2#task#1 (cluster of 3 fixtures).

Cause 7 of 10 - ServiceCode 'mediapackage' and the two codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-mediapackage, step task#1; cluster also covers ssm-contacts and waf-regional).
AWS: returns 22 AWS Elemental MediaPackage rows, e.g. L-81A8E99B 'Tracks per ingest stream (VOD)' (Value 10), L-258E8DBA 'Tracks per ingest stream (Live)' (10), L-66FFDBE4 'Packaging groups' (Adjustable true, 10) and L-1E11547D 'Rate of manifest egress requests per asset' (1000).
Emulator: 200 with $.Quotas[0] .. $.Quotas[21] missing, and an empty catalog for ssm-contacts and waf-regional.
Fix: the service-quotas default-quota catalog seed data for these three ServiceCodes.
Why: the three catalogs are empty, so no MediaPackage, Incident Manager Contacts or WAF Regional default quota can be discovered.
Traces: service-quotas-catalog-list-aws-default-service-quotas-mediapackage#task#1 (cluster of 3 fixtures).

Cause 8 of 10 - ServiceCode 'mediapackagev2' and the two codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-mediapackagev2, step task#1; cluster also covers network-security-manager and ssm-quicksetup).
AWS: returns 15 AWS Elemental MediaPackage v2 rows, e.g. L-A7040149 'Channel Groups' (Adjustable true, Value 3), L-628CF433 'Active harvest jobs per channel group' (10), L-305BEE26 'Origin endpoints per channel' (10) and L-DC0E43E8 (ingest requests per second per channel, Adjustable false).
Emulator: 200 with $.Quotas[0] .. $.Quotas[14] missing, and an empty catalog for the two clustered codes.
Why: as above - the whole published catalog is unreadable for three ServiceCodes.
Fix: the service-quotas default-quota catalog seed data for these three ServiceCodes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-mediapackagev2#task#1 (cluster of 3 fixtures).

Cause 9 of 10 - ServiceCode 'mediastore' and the three codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-mediastore, step task#1; cluster also covers rolesanywhere, route53-recovery-readiness, rtbfabric).
AWS: returns 10 AWS Elemental MediaStore rows, e.g. L-CAF2EF73 'Rate of PutObject API requests for chunked transfer encoding (also known as streaming upload availability)' (Adjustable true, Value 10), L-2FCDD326 'Rate of DeleteObject API requests' (100), L-DB1D877F 'Rate of GetObject API requests for standard upload availability' (1000) and L-97AEAA6B 'Rate of ListItems API requests'.
Emulator: 200 with $.Quotas[0] .. $.Quotas[9] missing, and an empty catalog for the three clustered codes.
Why: per-API request-rate limits are what a client uses to pace itself; absent, it cannot distinguish 'no quota published' from 'quota unknown'.
Fix: the service-quotas default-quota catalog seed data for these four ServiceCodes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-mediastore#task#1 (cluster of 4 fixtures).

Cause 10 of 10 - ServiceCode 'mediatailor' and the two codes clustered with it (fixture service-quotas-catalog-list-aws-default-service-quotas-mediatailor, step task#1; cluster also covers mgn and signer).
AWS: returns 19 AWS Elemental MediaTailor rows, e.g. L-BE3CDF89 'Session expiration' (Adjustable false, Value 10), L-2290981E 'Source Locations' (Adjustable true, 100), L-7946CFE6 'Programs Per Channel' (400) and L-C13EFDBD 'Channel Manifest Requests' (50).
Emulator: 200 with $.Quotas[0] .. $.Quotas[18] missing, and an empty catalog for mgn and signer.
Why: same as above - three published catalogs return nothing.
Fix: the service-quotas default-quota catalog seed data for these three ServiceCodes.
Traces: service-quotas-catalog-list-aws-default-service-quotas-mediatailor#task#1 (cluster of 3 fixtures).

Related open issues (none of them covers these ServiceCodes; each names a different code set in its replay key): 20261217T091354Z-service-quotas-default-quota-catalog-drops-published-quota-rows-for.md, 20261217T091613Z-service-quotas-listawsdefaultservicequotas-omits-every-healthlake-elasticmapreduce-kms-iotthingsgraph-row.md, 20261220T231928Z-service-quotas-listawsdefaultservicequotas-catalog-omits-quota-rows-and-re-words.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (/__admin/health 200, data listener accepting): 277 steps total, 119 passed, 158 mismatched, 0 errored, 0 blocked, score 43.0%, 100 divergence clusters. All ten clusters below are service=service-quotas, operation=ListAWSDefaultServiceQuotas, verdict=mismatch, expected_status 200 / actual_status 200 (body-only), with empty stub_path and empty owned_by.

1) fixture ...-assurance step task#1 - detail: "$.Quotas[0]: missing (expected {'Adjustable': False, 'Description': 'The maximum number of UpdateEvidence API requests per second per account', 'QuotaArn': 'arn:aws:servicequotas:us-west-2::assurance/L-E57C7FF8', 'QuotaCode': 'L-E57C7FF8', 'QuotaName': 'Transactions per second (TPS) for the UpdateEvidence API', 'Period': {'PeriodUnit': 'SECOND', 'PeriodValue': 1}, 'Value': 20.0}, got None)", "$.Quotas[1]: missing (... L-7C319118 CreateFramework, Value 2.0)", "$.Quotas[2]: missing (... L-DF998DFF GetComment)"; divergence_key lists $.Quotas[0] .. $.Quotas[94] (95 whole-row misses).
2) fixture ...-cloudwatchprofiles step task#1 - "$.Quotas[0]: missing (... L-F78D421D 'Rate of SelectProfileSeries requests', Value 5.0)", "$.Quotas[1]: missing (... L-3ABA75C1 GetProfileLabelValues, 5.0)", "$.Quotas[2]: missing (... L-A2AE7ACB GetProfileSeries)"; divergence_key $.Quotas[0..8].
3) fixture ...-end-user-messaging step task#1, affected_count 8 - "$.Quotas[0]: missing (... L-983B073D 'BrandProfiles', Period 5 MINUTE, Value 25.0)", "$.Quotas[1]: missing (... L-DFB27F64 'NotifyCodeConfigurations', 25.0)", "$.Quotas[2]: missing (... L-5EA12AFB with QuotaContext AdjustableAtLevel PER_RESOURCE)"; affected also lists migrationhuborchestrator, networkmonitor, securityagent, serverlessrepo, ssm-sap, support, translate.
4) fixture ...-launchwizard step task#1, affected_count 10 - "$.Quotas[0]: missing (... L-B644EE89 'Settings Set', 50.0)", "$.Quotas[1]: missing (... L-E64920AC 'Active deployments', 75.0)", "$.Quotas[2]: missing (... L-0DE2E185 'In-Progress Deployments', 10.0)", "$.Quotas[3]: missing (... L-067B0AC5 'Deployments', 300.0)".
5) fixture ...-license-manager-linux-subscriptions step task#1, affected_count 7 - "$.Quotas[0]: missing (... L-5373D1AB 'Number of discovered resources', 5000.0)".
6) fixture ...-macie2 step task#1, affected_count 3 - "$.Quotas[0]: missing (... L-08803FD0 'Preventative control monitoring', 10000.0)", "$.Quotas[1]: missing (... L-FEB8D34D, Unit Terabytes, 5.0)", "$.Quotas[2]: missing (... L-6C7B3990, Unit Megabytes, 1024.0)", "$.Quotas[3]: missing (... L-A8D2158C, 15.0)"; divergence_key $.Quotas[0..24].
7) fixture ...-mediapackage step task#1, affected_count 3 - "$.Quotas[0]: missing (... L-81A8E99B 'Tracks per ingest stream (VOD)', 10.0)", "$.Quotas[2]: missing (... L-66FFDBE4 'Packaging groups', 10.0)", "$.Quotas[3]: missing (... L-1E11547D, 1000.0)"; divergence_key $.Quotas[0..21].
8) fixture ...-mediapackagev2 step task#1, affected_count 3 - "$.Quotas[0]: missing (... L-A7040149 'Channel Groups', 3.0)", "$.Quotas[1]: missing (... L-628CF433, 10.0)", "$.Quotas[2]: missing (... L-305BEE26, 10.0)"; divergence_key $.Quotas[0..14].
9) fixture ...-mediastore step task#1, affected_count 4 - "$.Quotas[0]: missing (... L-CAF2EF73, 10.0)", "$.Quotas[1]: missing (... L-2FCDD326, 100.0)", "$.Quotas[2]: missing (... L-DB1D877F, 1000.0)"; divergence_key $.Quotas[0..9].
10) fixture ...-mediatailor step task#1, affected_count 3 - "$.Quotas[0]: missing (... L-BE3CDF89 'Session expiration', 10.0)", "$.Quotas[1]: missing (... L-2290981E 'Source Locations', 100.0)", "$.Quotas[2]: missing (... L-7946CFE6 'Programs Per Channel', 400.0)"; divergence_key $.Quotas[0..18].

No status or error-code divergence in any cluster: expected 200, actual 200, so the defect is wholly in the response body.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus); the ten clusters above come back as mismatches with empty owned_by/stub_path.
2. Or drive each cause directly against the running emulator: POST ServiceQuotas.ListAWSDefaultServiceQuotas with {"ServiceCode":"<code>"} for code in assurance, cloudwatchprofiles, end-user-messaging, launchwizard, license-manager-linux-subscriptions, macie2, mediapackage, mediapackagev2, mediastore, mediatailor (and the clustered codes migrationhuborchestrator, networkmonitor, securityagent, serverlessrepo, ssm-sap, support, translate, license-manager-user-subscriptions, marketplaceagreement, migrationhubstrategy, qapps, refactor-spaces, route53profiles, scn, tnb, wam, opensearch, pcs, private-networks, resource-groups, thinclient, timestream-influxdb, repostspace, security-ir, ssm-contacts, waf-regional, network-security-manager, ssm-quicksetup, rolesanywhere, route53-recovery-readiness, rtbfabric, mgn, signer).
3. Each call returns HTTP 200 with an empty (or absent) Quotas array; compare it against the recorded response for the matching fixture service-quotas-catalog-list-aws-default-service-quotas-<code>, step task#1. Diff the JSON body, not the status.
