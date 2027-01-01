Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-lookoutvision
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-lookoutvision service-quotas-catalog-list-aws-default-service-quotas-medialive service-quotas-catalog-list-aws-default-service-quotas-medical-imaging service-quotas-catalog-list-aws-default-service-quotas-payment-cryptography
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-1DCAE97B"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-5863F741"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-65CC6428"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-84E8C9F8"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DAB2DC95"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-EF7B9086"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DDE858F0"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-0D1B2633"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-164416ED"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-1D182717"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-23763099"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-8588E9BF"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-8829B870"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A880A4C2"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BBE04029"].Description
Issue-Related: 20261231T120000Z-service-quotas-amplifygen3-through-wisdom-codes-whose-quota-no-source-names.md
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37

# ListAWSDefaultServiceQuotas omits published default rows for lookoutvision, medialive, medical-imaging and payment-cryptography

> _Note: this issue was identified against the code base at commit `ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
This bundle carries 4 causes. All four are the same emulator defect on four further ServiceCode values: the seeded default-quota catalog behind ListAWSDefaultServiceQuotas does not contain every default quota AWS publishes for the requested service, so whole QuotaCode rows are absent from $.Quotas, and several rows that are present omit the Description member or carry abbreviated wording instead of the published text. Every step answered HTTP 200 on both sides, so the divergence is entirely in the response body.

AWS (shared by all four causes): Smithy ListAWSDefaultServiceQuotas takes a required ServiceCode (@length 1-63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$) and returns Quotas, a list of ServiceQuota. Smithy: ServiceQuota members are ServiceCode, ServiceName, QuotaArn, QuotaCode (@length 1-128, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,128}$), QuotaName, Value (QuotaValue double, @range 0-10000000000), Unit, Adjustable (boolean, @default false), GlobalQuota (boolean, @default false), UsageMetric (MetricInfo), Period (QuotaPeriod) and Description (@length 0-350). For a ServiceCode that exists, AWS returns one complete row per published default quota, each with QuotaArn of the form arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>, and with Description populated for every published quota. The model does not enumerate the catalog contents, so the per-ServiceCode row sets below are recorded behavior only, read off the recorded 200 bodies.

Emulator (shared, from the replay output): the catalog seed is a partial copy. For each of these ServiceCodes it serves a shorter $.Quotas list in which specific QuotaCode rows are entirely absent (compared as missing), and some of the rows it does serve have no Description at all or a shortened paraphrase of it.

Why (shared): clients use ListAWSDefaultServiceQuotas to discover which quotas exist for a service and what their shipped defaults are. A row the emulator omits is indistinguishable from a quota AWS does not publish, so code that looks a QuotaCode up to render it, to seed a quota-increase request, or to compute headroom against the default either throws a not-found or silently skips the quota. A row served with no Description renders as blank UI text where AWS always has text.

Fix (shared): the service-quotas default-quota catalog seed data that backs ListAWSDefaultServiceQuotas (and, through it, GetAWSDefaultServiceQuota and ListServiceQuotas) must carry every published QuotaCode for these ServiceCodes, and the handler that projects a seed row onto the ServiceQuota shape must emit Description whenever the published default has one.

Cause 1 of 4: ServiceCode 'lookoutvision'. Fixture service-quotas-catalog-list-aws-default-service-quotas-lookoutvision, step task#1. Four rows are absent entirely (L-84E8C9F8 'Maximum number of inference units per started model', L-1DCAE97B 'Maximum number of images in a training dataset', L-5863F741 'Maximum number of concurrent trial detection tasks', L-EF7B9086 maximum training/test image file size in MB), and two present rows omit Description (L-65CC6428, L-DAB2DC95). 6 keys diverge.

Cause 2 of 4: ServiceCode 'medialive'. Fixture service-quotas-catalog-list-aws-default-service-quotas-medialive, step task#1. Fifteen rows are absent entirely (L-05A796F2, L-1F6E2FAF, L-22ED1BEF 'Nodes per Cluster', L-3C46E17E, L-3FDA265B 'CDI Channels', L-63879FB4 'MediaLive DescribeThumbnails TPS', L-68E02936, L-6A0116BB, L-759E3395, L-8B49C5C1, L-9E233AF7, L-A4814CCC, L-AAFBD428, L-B0CA93DC, L-FF7E5CAC), and present row L-DDE858F0 carries an abbreviated Description. 16 keys diverge. The open issue 20261231T120000Z-service-quotas-amplifygen3-through-wisdom-codes-whose-quota-no-source-names.md mentions medialive, but the replay reports this cluster as unowned by it, so it is filed here.

Cause 3 of 4: ServiceCode 'medical-imaging'. Fixture service-quotas-catalog-list-aws-default-service-quotas-medical-imaging, step task#1. Six rows are absent entirely (L-0D1B2633 'Maximum concurrent CopyImageSet requests per data store', L-164416ED 'Maximum number of ImageFrames allowed to be copied per CopyImageSet request', L-1D182717 'Maximum size (in GB) of each DICOM P10 file in a DICOM import job', L-23763099, L-8588E9BF, L-8829B870), and present row L-A880A4C2 carries a truncated Description that drops the sentence stating the limit applies separately to updatableAttributes and removableAttributes. 7 keys diverge.

Cause 4 of 4: ServiceCode 'payment-cryptography'. Fixture service-quotas-catalog-list-aws-default-service-quotas-payment-cryptography, step task#1. Row L-946BFBA8 ('Combined rate of control plane requests') is absent entirely, and present rows L-B90266F0 and L-BBE04029 carry abbreviated Descriptions that drop the 'that you can make in this account in the current Region. This quota applies to all data plane operations combined.' clause. 3 keys diverge.

None of these four ServiceCode values is covered by an issue that carries this replay key: the replay report lists every one of these clusters with an empty owned_by. The open service-quotas catalog issues on file name other ServiceCodes (apigateway/athena/codecatalyst, application-signals/chime/monitoring/quicksight, assurance/cloudwatchprofiles/end-user-messaging/macie2, elasticmapreduce-kendra, kms-network-security-manager, panorama-repostspace, ssm-quicksetup/textract/verifiedpermissions), so these causes are net-new.

## Evidence
All four steps: expected HTTP 200, got HTTP 200. The divergence is in $.Quotas.

lookoutvision (task#1): $.Quotas[QuotaCode="L-84E8C9F8"] expected present ({'Adjustable': True, 'Description': 'The maximum number of inference units per started model.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:<region>::lookoutvision/L-84E8C9F8', 'QuotaCode': 'L-84E8C9F8', 'QuotaName': 'Maximum number of inference units per started model', 'ServiceCode': 'lookoutvision', 'ServiceName': 'Amazon Lookout for Vision', 'Unit': 'None', 'Value': 5.0}), got None. Likewise L-1DCAE97B (QuotaName 'Maximum number of images in a training dataset', Value 16000.0), L-5863F741 (QuotaName 'Maximum number of concurrent trial detection tasks', Value 2.0) and L-EF7B9086. $.Quotas[QuotaCode="L-65CC6428"].Description expected 'Maximum image dimension (in pixels) for a training or test image in an Amazon S3 bucket.', got None. $.Quotas[QuotaCode="L-DAB2DC95"].Description expected 'The minimum image dimension (in pixels) for a training or test image in an Amazon S3 bucket.', got None.

medialive (task#1): $.Quotas[QuotaCode="L-22ED1BEF"] expected present (QuotaName 'Nodes per Cluster', Value 100.0, Description 'The maximum number of AWS MediaLive Anywhere nodes that you can create in each cluster in the current region.'), got None; $.Quotas[QuotaCode="L-3FDA265B"] expected present (QuotaName 'CDI Channels', Value 2.0), got None; $.Quotas[QuotaCode="L-63879FB4"] expected present (QuotaName 'MediaLive DescribeThumbnails TPS', Value 40.0), got None; $.Quotas[QuotaCode="L-05A796F2"] expected present (HEVC channels), got None; plus L-1F6E2FAF, L-3C46E17E, L-68E02936, L-6A0116BB, L-759E3395, L-8B49C5C1, L-9E233AF7, L-A4814CCC, L-AAFBD428, L-B0CA93DC, L-FF7E5CAC all expected present, got None. $.Quotas[QuotaCode="L-DDE858F0"].Description expected 'The maximum number of UHD channels (channels that include one or more UHD outputs) that you can create in the current region.', got 'The maximum number of UHD channels that you can create in the current region.' 16 keys diverge.

medical-imaging (task#1): $.Quotas[QuotaCode="L-164416ED"] expected present (QuotaName 'Maximum number of ImageFrames allowed to be copied per CopyImageSet request', Value 1000.0), got None; $.Quotas[QuotaCode="L-1D182717"] expected present (QuotaName 'Maximum size (in GB) of each DICOM P10 file in a DICOM import job', Unit 'Gigabytes', Value 10.0), got None; $.Quotas[QuotaCode="L-0D1B2633"] expected present (QuotaName 'Maximum concurrent CopyImageSet requests per data store', Value 100.0), got None; plus L-23763099, L-8588E9BF, L-8829B870 expected present, got None. $.Quotas[QuotaCode="L-A880A4C2"].Description expected 'The maximum payload size limit (in KB) accepted by UpdateImageSetMetadata in the current AWS Region. The limit applies separately to each of updatableAttributes and removableAttributes.', got 'The maximum payload size limit (in KB) accepted by UpdateImageSetMetadata in the current AWS Region'. 7 keys diverge.

payment-cryptography (task#1): $.Quotas[QuotaCode="L-946BFBA8"] expected present ({'Adjustable': True, 'Description': 'The maximum number of control plane requests per second that you can make in this account in the current Region. This quota applies to all control plane operations combined.', 'Period': {'PeriodUnit': 'SECOND', 'PeriodValue': 1}, 'QuotaName': 'Combined rate of control plane requests', 'UsageMetric': {'MetricDimensions': {'Class': 'None', 'Resource': 'ControlPlaneOperations', 'Service': 'AWS Payment Cryptography', 'Type': 'API'}, 'MetricName': 'CallCount', 'MetricNamespace': 'AWS/Usage', 'MetricStatisticRecommendation': 'Sum'}, 'Value': 5.0}), got None. $.Quotas[QuotaCode="L-B90266F0"].Description expected 'The maximum number of requests per second for data plane operations with a symmetric key that you can make in this account in the current Region. This quota applies to all data plane operations combined.', got 'The maximum number of requests per second for data plane operations with a symmetric key.'; $.Quotas[QuotaCode="L-BBE04029"].Description expected 'The maximum number of requests per second for data plane operations with an asymmetric key that you can make in this account in the current Region. This quota applies to all data plane operations combined.', got 'The maximum number of requests per second for data plane operations with a asymmetric key.'

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture service-quotas-catalog-list-aws-default-service-quotas-lookoutvision, step task#1 (ServiceQuotasV20190624.ListAWSDefaultServiceQuotas with ServiceCode 'lookoutvision'). The call returns HTTP 200; compare $.Quotas against the recorded 200 body. Four QuotaCode rows (L-84E8C9F8, L-1DCAE97B, L-5863F741, L-EF7B9086) are absent and two rows (L-65CC6428, L-DAB2DC95) have no Description.
3. Repeat with ServiceCode 'medialive' (fixture service-quotas-catalog-list-aws-default-service-quotas-medialive, step task#1) for cause 2: fifteen rows absent, L-DDE858F0 Description abbreviated.
4. Repeat with ServiceCode 'medical-imaging' (fixture service-quotas-catalog-list-aws-default-service-quotas-medical-imaging, step task#1) for cause 3: six rows absent, L-A880A4C2 Description truncated.
5. Repeat with ServiceCode 'payment-cryptography' (fixture service-quotas-catalog-list-aws-default-service-quotas-payment-cryptography, step task#1) for cause 4: L-946BFBA8 absent, L-B90266F0 and L-BBE04029 Descriptions abbreviated.
6. All four steps must be re-replayed after a fix; each must return the complete published row set with every Description populated exactly as recorded.
