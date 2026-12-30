Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-panorama
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-panorama service-quotas-catalog-list-aws-default-service-quotas-payment-cryptography service-quotas-catalog-list-aws-default-service-quotas-qbusiness service-quotas-catalog-list-aws-default-service-quotas-route53-recovery-control-config service-quotas-catalog-list-aws-default-service-quotas-schemas service-quotas-catalog-list-aws-default-service-quotas-ssm-guiconnect service-quotas-catalog-list-aws-default-service-quotas-pca-connector-ad service-quotas-catalog-list-aws-default-service-quotas-pca-connector-scep service-quotas-catalog-list-aws-default-service-quotas-pcs service-quotas-catalog-list-aws-default-service-quotas-private-networks service-quotas-catalog-list-aws-default-service-quotas-resource-groups service-quotas-catalog-list-aws-default-service-quotas-thinclient service-quotas-catalog-list-aws-default-service-quotas-timestream-influxdb service-quotas-catalog-list-aws-default-service-quotas-personalize service-quotas-catalog-list-aws-default-service-quotas-polly service-quotas-catalog-list-aws-default-service-quotas-profile service-quotas-catalog-list-aws-default-service-quotas-sdb service-quotas-catalog-list-aws-default-service-quotas-proton service-quotas-catalog-list-aws-default-service-quotas-securityhub service-quotas-catalog-list-aws-default-service-quotas-rbin service-quotas-catalog-list-aws-default-service-quotas-resource-explorer-2 service-quotas-catalog-list-aws-default-service-quotas-rum service-quotas-catalog-list-aws-default-service-quotas-s3-outposts service-quotas-catalog-list-aws-default-service-quotas-s3files service-quotas-catalog-list-aws-default-service-quotas-shield service-quotas-catalog-list-aws-default-service-quotas-sms service-quotas-catalog-list-aws-default-service-quotas-snowball service-quotas-catalog-list-aws-default-service-quotas-vmimportexport service-quotas-catalog-list-aws-default-service-quotas-workspaces-instances service-quotas-catalog-list-aws-default-service-quotas-repostspace service-quotas-catalog-list-aws-default-service-quotas-security-ir
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-02C701B0"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-02C701B0"].Value
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-060C17BA"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-0E299C70"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-188FB0B7"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-1FCF3682"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-20DD5D48"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-27A58606"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2D9523BB"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-59074834"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-601BD122"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-90577688"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-987FBA2E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A49093B4"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A5D7C2E3"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A6DEC7EB"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BB504503"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BFD4B771"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-C0E8D1C2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-C4C3E18C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-E2DECF7B"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F66DA511"].Description
Issue-Related: 20261229T182150Z-service-quotas-default-quota-catalog-diverges-for-acm.md
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: a3b0d7804c9527a4667f5822b238baf7e4a59c9b

# service-quotas default-quota catalog diverges for panorama, payment-cryptography, pca-connector-ad, pca-connector-scep, pcs, personalize, polly, proton, rbin and repostspace

> _Note: this issue was identified against the code base at commit `a3b0d7804c9527a4667f5822b238baf7e4a59c9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ListAWSDefaultServiceQuotas answers 200 for each of these ServiceCodes while the seeded default-quota catalog it reads holds no rows (or only partial rows) for them. Ten independent causes, one per ServiceCode, bundled because they share one root cause - the default-quota catalog seed - and one service token.

Smithy (applies to every cause): ListAWSDefaultServiceQuotas(ServiceCode required) -> Quotas: list<ServiceQuota>; ServiceQuota = {ServiceCode, ServiceName, QuotaArn, QuotaCode, QuotaName, Value (double 0..1e10), Unit, Adjustable, GlobalQuota, UsageMetric, Period, Description @length 0..350}. The model fixes the row shape only; which rows exist and what they say is reference data, so each cause below is recorded behavior only - the recorded 200 response for that ServiceCode is the catalog AWS serves. QuotaArn always has the form arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>.

Cause 1 of 10 - panorama. AWS: recorded behavior only. Descriptions are published for L-060C17BA (node packages per account), L-90577688 (application instances per device), L-BB504503 (node package artifact size), L-F66DA511 (deployments per day per device) and L-02C701B0 ("The maximum number of DescribePackage API requests per second ...", Value 1), and rows L-2D9523BB ("Assets per package", 50), L-BFD4B771 (ProvisionDevice rate, 1), L-601BD122 and ~14 more exist. Emulator: those Descriptions are null, L-02C701B0.Value is 200 instead of 1, and the other rows are absent from $.Quotas. Why: a client planning around the DescribePackage rate reads 200 rps where AWS publishes 1, and sees a catalog with most rows missing. Fix: the panorama rows, their Description and Value fields in the servicequotas default-quota catalog seed. Traces: service-quotas-catalog-list-aws-default-service-quotas-panorama#task#1.

Cause 2 of 10 - payment-cryptography. AWS: recorded behavior only. The catalog includes L-B90266F0 "Combined rate of data plane requests (symmetric)" 500 with Period {SECOND,1} and UsageMetric{AWS/Usage, CallCount, Service "AWS Payment Cryptography", Resource "CryptographicOperationsSymmetric", Type "API"}, L-23280857 "Keys" 2000, L-10DEBB19 "Aliases" 2000, and the asymmetric data-plane rate row. Emulator: $.Quotas is empty (Quotas[0..4] missing). The same cluster covers the identically empty catalogs for qbusiness, route53-recovery-control-config, schemas and ssm-guiconnect. Why: an empty Quotas list for a registered ServiceCode reads as "this service publishes no quotas". Fix: no rows are bound to these ServiceCodes in the default-quota catalog seed. Traces: service-quotas-catalog-list-aws-default-service-quotas-payment-cryptography#task#1.

Cause 3 of 10 - pca-connector-ad. AWS: recorded behavior only. The catalog has 30 rows, e.g. L-EE597D84 "Rate of ListTagsForResource requests" 50, L-64E52FB9 "Rate of UntagResource requests" 50, L-046630BB "Rate of GetTemplate requests" 50, L-F6A7C5A2 "Rate of GetConnector requests" 50, all Adjustable true, Unit "None", ServiceName "Private CA Connector for Active Directory". Emulator: $.Quotas is empty (Quotas[0..29] missing). Why: as cause 2. Fix: the default-quota catalog seed has no pca-connector-ad rows. Traces: service-quotas-catalog-list-aws-default-service-quotas-pca-connector-ad#task#1.

Cause 4 of 10 - pca-connector-scep. AWS: recorded behavior only. 17 rows, e.g. L-5967BA28 "Rate of GetCACert requests" 20, L-F76F0010 "Rate of CreateChallenge requests" 5, L-F4B10249 "Rate of TagResource requests" 50, L-A0B79F1B "Rate of PKCSReq requests" 20, ServiceName "Private CA Connector for Simple Certificate Enrollment Protocol". Emulator: $.Quotas is empty (Quotas[0..16] missing). Why: as cause 2. Fix: the default-quota catalog seed has no pca-connector-scep rows. Traces: service-quotas-catalog-list-aws-default-service-quotas-pca-connector-scep#task#1.

Cause 5 of 10 - pcs. AWS: recorded behavior only. The catalog includes L-0ADE95E3 "Clusters" 5, Adjustable true, Period {MINUTE,5}, UsageMetric{AWS/Usage, ResourceCount, Service "PCS", Resource "Cluster", Type "Resource", MetricStatisticRecommendation Maximum}, ServiceName "AWS Parallel Computing Service". Emulator: $.Quotas[0] is missing - the list is empty. The same cluster covers the identically empty catalogs for private-networks, resource-groups, thinclient and timestream-influxdb. Why: as cause 2. Fix: the default-quota catalog seed has no rows for these ServiceCodes. Traces: service-quotas-catalog-list-aws-default-service-quotas-pcs#task#1.

Cause 6 of 10 - personalize. AWS: recorded behavior only. 74 rows, e.g. L-D551DB19 "Rate of DescribeAlgorithm requests" 1, L-D1699476 "Rate of CreateEventTracker requests" 1, L-AE7FD4E5 "Rate of ListCampaigns requests" 1, L-3A79BA38 "Rate of ListRecipes requests" 1, L-1B982452 "Rate of CreateSolutionVersion requests", Adjustable false, ServiceName "Amazon Personalize". Emulator: $.Quotas is empty (Quotas[0..73] missing). Why: as cause 2. Fix: the default-quota catalog seed has no personalize rows. Traces: service-quotas-catalog-list-aws-default-service-quotas-personalize#task#1.

Cause 7 of 10 - polly. AWS: recorded behavior only. 18 rows, e.g. L-E5FC9343 "SynthesizeSpeech billed character count" 3000, L-4F5CB3F8 "StartSpeechSynthesisTask billed characters count" 100000, L-BE18DBC0 "Rate of StartSpeechSynthesisTask (standard) requests" 10 with UsageMetric dimensions {Service "Polly", Resource "StartSpeechSynthesisTaskStandard", Type "API"}, L-5C825113 (GetSpeechSynthesisTask/ListSpeechSynthesisTasks rate). Emulator: $.Quotas is empty (Quotas[0..17] missing). The same cluster covers the identically empty catalogs for profile and sdb. Why: as cause 2. Fix: the default-quota catalog seed has no rows for these ServiceCodes. Traces: service-quotas-catalog-list-aws-default-service-quotas-polly#task#1.

Cause 8 of 10 - proton. AWS: recorded behavior only. 7 rows: L-E8182F7E "Service instances per service" 20, L-8FBB60E3 "Components per account" 1000, L-405DC02B "Templates per account" 1000, L-A1B6A95A "Template versions per template" 1000, L-1C8983C3 "Services per account" 1000 and the environment rows, all Adjustable true. Emulator: $.Quotas is empty (Quotas[0..6] missing). The same cluster covers the identically empty securityhub catalog. Why: as cause 2. Fix: the default-quota catalog seed has no rows for these ServiceCodes. Traces: service-quotas-catalog-list-aws-default-service-quotas-proton#task#1.

Cause 9 of 10 - rbin. AWS: recorded behavior only. 2 rows: L-BCC6359E "Tags per rule" 50 and L-629917A2 "Rules per Region" 250, Adjustable false, ServiceName "Amazon Recycle Bin". Emulator: $.Quotas is empty (Quotas[0..1] missing). The same cluster covers the identically empty catalogs for resource-explorer-2, rum, s3-outposts, s3files, shield, sms, snowball, vmimportexport and workspaces-instances. Why: as cause 2. Fix: the default-quota catalog seed has no rows for these ServiceCodes. Traces: service-quotas-catalog-list-aws-default-service-quotas-rbin#task#1.

Cause 10 of 10 - repostspace. AWS: recorded behavior only. 25 rows, e.g. L-69C945E4 "Token refill rate for TagResource API requests" 10, L-A3894671 "Rate of SendInvites API requests" 1, L-E68D3B02 "Token refill rate for CreateSpace API requests" 1, L-48DDB811 "Token refill rate for ListSpaces API requests" 10, L-6E628E2D "Rate of TagResource API requests", ServiceName "AWS re:Post Private". Emulator: $.Quotas is empty (Quotas[0..24] missing). The same cluster covers the identically empty security-ir catalog. Why: as cause 2. Fix: the default-quota catalog seed has no rows for these ServiceCodes. Traces: service-quotas-catalog-list-aws-default-service-quotas-repostspace#task#1.

Related open issues that do NOT cover these causes (the replay reports no owner for these steps): 20261226T181041Z-service-quotas-default-quota-catalog-serves-no-rows-at-all.md, 20261225T053337Z-service-quotas-default-quota-catalog-omits-every-published-row-for.md.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict mismatch, expected_status 200 -> actual_status 200 (body diverges).
- panorama: $.Quotas[QuotaCode="L-02C701B0"].Value: value_mismatch (expected 1.0, got 200.0); .Description missing for L-060C17BA, L-90577688, L-BB504503, L-F66DA511, L-02C701B0; rows L-2D9523BB, L-BFD4B771, L-601BD122 and 13 more missing.
- payment-cryptography: $.Quotas[0]: missing (expected {'QuotaCode': 'L-B90266F0', 'QuotaName': 'Combined rate of data plane requests (symmetric)', 'Value': 500.0, ...}, got None); Quotas[1..4] likewise.
- pca-connector-ad: $.Quotas[0..29] all missing (expected the 30 recorded rows, got None).
- pca-connector-scep: $.Quotas[0..16] all missing.
- pcs: $.Quotas[0]: missing (expected {'QuotaCode': 'L-0ADE95E3', 'QuotaName': 'Clusters', 'Value': 5.0, 'Period': {'PeriodUnit': 'MINUTE', 'PeriodValue': 5}, ...}, got None).
- personalize: $.Quotas[0..73] all missing.
- polly: $.Quotas[0..17] all missing (expected L-E5FC9343 3000, L-4F5CB3F8 100000, ...).
- proton: $.Quotas[0..6] all missing.
- rbin: $.Quotas[0..1] missing (expected L-BCC6359E 'Tags per rule' 50 and L-629917A2 'Rules per Region' 250).
- repostspace: $.Quotas[0..24] all missing.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST / with X-Amz-Target: ServiceQuotasV20190624.ListAWSDefaultServiceQuotas and body {"ServiceCode":"<code>"} for panorama, payment-cryptography, pca-connector-ad, pca-connector-scep, pcs, personalize, polly, proton, rbin, repostspace.
3. Observe 200 with an empty $.Quotas (or, for panorama, rows with null Description and Value 200 for L-02C701B0) where the recording returns the published rows.
4. Equivalently, replay fixtures service-quotas-catalog-list-aws-default-service-quotas-<code> step task#1 for those ten codes.
