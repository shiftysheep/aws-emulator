Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-codecatalyst
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-codecatalyst service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-079FC7E0"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-09B749AD"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-237CFF3D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2BA57A8A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-7053BE85"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-8EB7960E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9961D71E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9D7AE86C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A8722A7A"]
Issue-Related: 20261217T091354Z-service-quotas-listawsdefaultservicequotas-binds-a-quota-row-s-name-value.md
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: b2e921ef585750ee20688020291fa2a754f33801

# service-quotas default-quota catalog for codecatalyst and dataexchange omits published rows and drops a row Description

> _Note: this issue was identified against the code base at commit `b2e921ef585750ee20688020291fa2a754f33801`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ListAWSDefaultServiceQuotas is the published, account-independent default-quota catalog: for a given ServiceCode it must return one ServiceQuota row per quota AWS publishes for that service, each row fully populated. The emulator's seeded catalog is incomplete for two more service codes, so the paged result is a strict subset of what AWS publishes, and one row that IS served is served without its Description. Both causes are the same defect in the same place (the seeded default-quota catalog backing this operation) but for two different ServiceCode inputs, and each must be closed separately.

This is the same family as the already-open service-quotas catalog issues (20261217T091354Z-service-quotas-default-quota-catalog-drops-published-quota-rows-for.md, 20261223T065503Z-service-quotas-default-quota-catalog-serves-an-empty-quotas-list.md, 20261225T053337Z-service-quotas-default-quota-catalog-omits-every-published-row-for.md, 20261225T121612Z-service-quotas-default-quota-catalog-for-kendra-lex-license-manager.md). None of those covers ServiceCode 'codecatalyst' or 'dataexchange' — the replay reports both clusters as unowned — so they are filed here and must be closed on their own.

Cause 1 of 2: ServiceCode 'codecatalyst' — 38 published quota rows are absent and one served row has no Description.
  AWS: Smithy: ListAWSDefaultServiceQuotas (input ServiceCode @required, @length 1..63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$; output Quotas: ServiceQuotaListDefinition; @paginated inputToken=NextToken/outputToken=NextToken/items=Quotas/pageSize=MaxResults). The model does not enumerate catalog content, so the published row set is recorded behavior only: the recording for ServiceCode 'codecatalyst' returns a Quotas list that includes, among others, QuotaCode L-8DC0AB7E ('Workflows output variables size', Adjustable false, Unit 'Kilobits'), L-ED5AD0F3 ('Spaces per user', Adjustable true, Unit 'None'), L-2C23F8E7 ('Git blob size', Adjustable false, Unit 'Gigabits') and L-F1F2445C ('Workflows output artifacts per action', Adjustable false, Unit 'None'), and returns QuotaCode L-079FC7E0 WITH a Description ('The maximum number of references per push, including create, delete, and update.'). Every row carries ServiceCode/ServiceName, QuotaCode/QuotaName, QuotaArn of the form arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>, Adjustable, GlobalQuota, Unit and Value — the region and account segment are environment-dependent and are not themselves the requirement; the row's presence and its non-generated members are.
  Emulator: HTTP 200 with a Quotas list that is missing 38 of the recorded rows entirely (the replay reports each as `$.Quotas[QuotaCode="L-..."]: missing (expected {...}, got None)` for L-00323126, L-06773CC7, L-0F96E861, L-1964BB1A, L-28BEA8AE, L-2B1585B9, L-2C23F8E7, L-2F636CA3, L-404F8380, L-42024A83, L-4B8F3B5A, L-50650A24, L-5E730E2F, L-78EDDBFF, L-8177EC67, L-825141EA, L-83827088, L-892ED829, L-8DC0AB7E, L-95D173D3, L-9C8DC0AC, L-A53531FB, L-A5E929A0, L-AEA4AEDB, L-BEEE9217, L-C026D5A5, L-C2FE829E, L-CD08C7EB, L-DED22179, L-E32C40D7, L-E446046E, L-E44B2A17, L-ECD3D7C5, L-ED5AD0F3, L-F1F2445C, L-F6E274FB, L-FA908705, L-FBC5DFC5), and serving L-079FC7E0 with no Description member at all (`$.Quotas[QuotaCode="L-079FC7E0"].Description: missing`).
  Why: a client that enumerates default quotas for CodeCatalyst to size its own limits, to pre-populate a quota-increase workflow, or to assert a specific QuotaCode exists before calling GetAWSDefaultServiceQuota/RequestServiceQuotaIncrease sees the quota as nonexistent and either skips the limit silently or fails its lookup, even though the status is a successful 200. A client that renders the catalog shows a nameless/undescribed row for L-079FC7E0.
  Fix: the ListAWSDefaultServiceQuotas handler's backing default-quota catalog data for ServiceCode 'codecatalyst' — seed the full published row set and populate Description on every row rather than leaving it unset.
  Traces: service-quotas-catalog-list-aws-default-service-quotas-codecatalyst#task#1 (expected 200, actual 200, verdict mismatch).

Cause 2 of 2: ServiceCode 'dataexchange' — 8 published quota rows are absent.
  AWS: Smithy: same operation/shape as above; catalog content is recorded behavior only. The recording for ServiceCode 'dataexchange' returns rows including L-237CFF3D ('Revisions per Amazon API Gateway API data set', Adjustable true), L-09B749AD ('Concurrent in progress jobs to export revisions to Amazon S3', Adjustable false), L-9D7AE86C ('Concurrent in progress jobs to import assets from Amazon Redshift datashares', Adjustable false) and L-A8722A7A ('Revisions per Amazon Redshift datashare data set', Adjustable true), each with ServiceName 'AWS Data Exchange', Unit 'None', GlobalQuota false and a QuotaArn of the arn:aws:servicequotas:<region>::dataexchange/<quotaCode> form.
  Emulator: HTTP 200 with a Quotas list in which all eight recorded rows are absent — `$.Quotas[QuotaCode="L-..."]: missing (expected {...}, got None)` for L-09B749AD, L-237CFF3D, L-2BA57A8A, L-7053BE85, L-8EB7960E, L-9961D71E, L-9D7AE86C and L-A8722A7A.
  Why: identical client impact — the Data Exchange job-concurrency and revisions-per-data-set defaults are invisible, so a client that reads the catalog to decide how many concurrent import/export jobs it may queue gets no limit at all and over-schedules, and a quota-increase flow keyed on these QuotaCodes cannot resolve them.
  Fix: the same ListAWSDefaultServiceQuotas default-quota catalog data, for ServiceCode 'dataexchange'.
  Traces: service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1 (expected 200, actual 200, verdict mismatch).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 277 steps, 130 passed, 147 mismatched).

Cause 1 — fixture service-quotas-catalog-list-aws-default-service-quotas-codecatalyst, step task#1, ListAWSDefaultServiceQuotas(ServiceCode='codecatalyst'): expected_status 200, actual_status 200, verdict mismatch.
  Expected (recorded): Quotas contains L-8DC0AB7E {'QuotaName': 'Workflows output variables size', 'Description': "The maximum total size (in KiB) of a single action's output variables.", 'Adjustable': False, 'GlobalQuota': False, 'Unit': 'Kilobits', 'Value': 120.0, 'ServiceCode': 'codecatalyst', 'ServiceName': 'Amazon CodeCatalyst', 'QuotaArn': 'arn:aws:servicequotas:us-west-2::codecatalyst/L-8DC0AB7E'}; L-ED5AD0F3 {'QuotaName': 'Spaces per user', 'Description': 'The maximum number of spaces a user can create in a calendar month.', 'Adjustable': True, 'Unit': 'None', 'Value': 5.0}; L-2C23F8E7 {'QuotaName': 'Git blob size', 'Description': 'The maximum size (in GiB) of a single git blob per commit.', 'Adjustable': False, 'Unit': 'Gigabits', 'Value': 2.0}; L-F1F2445C {'QuotaName': 'Workflows output artifacts per action', 'Adjustable': False, 'Unit': 'None', 'Value': 10.0}; and L-079FC7E0.Description = 'The maximum number of references per push, including create, delete, and update.'
  Actual: each of those rows resolves to None ($.Quotas[QuotaCode="L-8DC0AB7E"]: missing ... got None), 38 rows missing in total, and $.Quotas[QuotaCode="L-079FC7E0"].Description: missing (expected the sentence above, got None).

Cause 2 — fixture service-quotas-catalog-list-aws-default-service-quotas-dataexchange, step task#1, ListAWSDefaultServiceQuotas(ServiceCode='dataexchange'): expected_status 200, actual_status 200, verdict mismatch.
  Expected (recorded): Quotas contains L-237CFF3D {'QuotaName': 'Revisions per Amazon API Gateway API data set', 'Description': 'The maximum number of revisions that a single Amazon API Gateway API data set can contain.', 'Adjustable': True, 'Unit': 'None', 'Value': 20.0, 'ServiceName': 'AWS Data Exchange'}; L-09B749AD {'QuotaName': 'Concurrent in progress jobs to export revisions to Amazon S3', 'Adjustable': False, 'Value': 5.0}; L-9D7AE86C {'QuotaName': 'Concurrent in progress jobs to import assets from Amazon Redshift datashares', 'Adjustable': False, 'Value': 10.0}; L-A8722A7A {'QuotaName': 'Revisions per Amazon Redshift datashare data set', 'Adjustable': True, 'Value': 20.0}; plus L-2BA57A8A, L-7053BE85, L-8EB7960E, L-9961D71E.
  Actual: all eight are reported `missing (expected {...}, got None)`.

Model evidence: Smithy ListAWSDefaultServiceQuotas — input {ServiceCode @required @length 1..63 @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$, NextToken, MaxResults @range 1..100}, output {Quotas: ServiceQuotaListDefinition, NextToken}, @paginated items=Quotas; errors AccessDeniedException/403, IllegalArgumentException/400, InvalidPaginationTokenException/400, NoSuchResourceException/404, ServiceException/500, TooManyRequestsException/429. The catalog's row content is not modelled, so the row set is taken from the recorded responses.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a Service Quotas client at it.
2. Cause 1: call ListAWSDefaultServiceQuotas with ServiceCode='codecatalyst', following NextToken to collect every page (MaxResults<=100). Index the returned Quotas by QuotaCode. Observe HTTP 200 but no entry for L-8DC0AB7E, L-ED5AD0F3, L-2C23F8E7, L-F1F2445C, L-83827088 (38 QuotaCodes in all), and observe that the entry for L-079FC7E0 has no Description member. AWS returns all of those rows, each with a Description.
   Replay equivalent: fixture service-quotas-catalog-list-aws-default-service-quotas-codecatalyst, step task#1.
3. Cause 2: call ListAWSDefaultServiceQuotas with ServiceCode='dataexchange' and page through the result. Observe HTTP 200 with no entry for L-09B749AD, L-237CFF3D, L-2BA57A8A, L-7053BE85, L-8EB7960E, L-9961D71E, L-9D7AE86C or L-A8722A7A.
   Replay equivalent: fixture service-quotas-catalog-list-aws-default-service-quotas-dataexchange, step task#1.
4. Re-replay both fixtures above to confirm a fix; both must pass before this issue is closed.
