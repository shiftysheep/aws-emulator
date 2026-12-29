Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-catalog-list-reports
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-catalog-list-reports
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].series
Issue-Related: 20261227T160413Z-artifact-list-operations-serve-synthesized-bodies-instead-of.md
Issue-Related: 20261228T012753Z-artifact-listreports-report-metadata-is-synthesized-per-report.md
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 081806ea4e30aeb0dcffe91b4940d928c18f4223

# artifact ListReports catalog fields diverge from the published record for every report entry

> _Note: this issue was identified against the code base at commit `081806ea4e30aeb0dcffe91b4940d928c18f4223`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReports

## Description
Cause 1 of 1: ListReports returns 200 with the right report ids, arns and versions, but every ReportSummary's descriptive metadata is generated from the report id instead of being read from the stored catalog record, so name, description, series, category, acceptanceType, periodStart and periodEnd are all wrong for every entry in the page.

AWS: Smithy: ListReports (GET /v1/report/list, http code 200, paginated inputToken=nextToken / outputToken=nextToken / pageSize=maxResults / items=reports) returns ListReportsResponse.reports : ReportsList of ReportSummary. ReportSummary models id (@pattern ^report-[a-zA-Z0-9]{16}$), name (ShortStringAttribute, @length 1..256), description (LongStringAttribute, @length 1..2048), series, category, companyName, productName (ShortStringAttribute), periodStart / periodEnd (TimestampAttribute, @timestampFormat date-time), version (long, @range min 1), state (PublishedState enum), uploadState (UploadState enum) and acceptanceType (AcceptanceType enum). The model documents these as properties OF the report resource ('Name for the report resource', 'Description for the report resource', 'Series for the report resource', 'Category for the report resource', 'Timestamp indicating the report resource effective start/end', 'Acceptance type for report'), i.e. values AWS stores per published report and echoes verbatim; they are not derived from the id. Recorded behavior confirms it: for each report arn the recording carries the document's own published title, its published abstract, its series code, its catalogue category, its real reporting period and its real acceptance type — e.g. the entry at arn .../report-<id>:<version> carries the published document name ('Accessibility Conformance Report (VPAT) - AWS Batch'), the published abstract of that document, series 'ACR', and a periodStart that is the start of the report's actual coverage period; another entry carries category 'Alignment Documents' and acceptanceType 'EXPLICIT'. Those specific strings are the values of ONE recording's catalog; the requirement is that each field is the stored catalog value for that report id and version, whatever it is.

Emulator: for every report in the page the emulator synthesizes the fields from the id and from the current clock rather than serving stored state. name becomes the fixed template 'AWS Artifact report <reportId>' (observed 'AWS Artifact report report-8edLvaBFbvnQCR1L'); description becomes one constant placeholder paragraph for every report ('This report is published in the AWS Artifact catalog under the report id this entry names, at the versions the catalog holds for it. The title and the description AWS publishes for the document itself are not reproduced here: ...'); series becomes the constant 'AWS Artifact' instead of the report's series code; category is defaulted to 'Certifications and Attestations' regardless of the report's real category (recorded 'Alignment Documents'); acceptanceType is defaulted to 'PASSTHROUGH' where the record says 'EXPLICIT'; periodStart and periodEnd are not the report's coverage window but a clock-relative month boundary (recorded periodStart '2025-07-01T00:00:00Z', served '2025-11-01T00:00:00Z'). The cluster lists these mismatches on well over a hundred distinct report arns in a single 200 page, i.e. every entry it returns, not a subset.

Why: a client relying on AWS's behavior cannot use ListReports for anything the API exists for. Compliance tooling selects reports by series and category (ACR vs SOC vs ISO), decides whether a download needs a term acceptance from acceptanceType (EXPLICIT means the caller must accept terms before GetReport; PASSTHROUGH means it need not), and picks the right audit window from periodStart/periodEnd. Against the emulator every report looks like the same generically named, generically described, PASSTHROUGH 'Certifications and Attestations' document whose period is the current month, so filtering by series or category matches nothing or everything, term-acceptance flows are silently skipped, period-based selection picks the wrong document, and any UI shows the placeholder sentence instead of the report's title. Because the ids, arns and versions are correct, the failure is invisible to a caller that only checks the response parsed.

Fix: the ListReports handler's response assembly in the artifact service crate - the per-report projection that builds each ReportSummary must read name, description, series, category, acceptanceType, periodStart and periodEnd out of the stored catalog record keyed by (report id, version) in the service's report state, instead of formatting them from the report id and the wall clock. The catalog seed/state needs to carry those per-report values so the projection has something to read; the serializer itself is fine (shape and timestamp format are correct, the values are not).

Traces: fixture artifact-catalog-list-reports step task#1 (ListReports, expected 200 / actual 200, value_mismatch on $.reports[arn=...].name, .description, .series, .category, .acceptanceType, .periodStart and .periodEnd across every report arn in the page).

Related open issues (neither owns this replay key per the replay report, whose owned_by for this cluster is empty): 20261228T012753Z-artifact-listreports-report-metadata-is-synthesized-per-report.md describes synthesized ListReports metadata, and 20261227T160413Z-artifact-list-operations-serve-synthesized-bodies-instead-of.md covers artifact list operations serving synthesized bodies (it owns the ListComplianceInquiryQueries cluster of this same run). This entry is filed because the replay marked the ListReports cluster unowned; if a fixer closes it together with those, it must re-replay artifact-catalog-list-reports#task#1 to confirm.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the built emulator (emulator_up=true, 31 steps, 29 passed, 2 mismatched).

Cluster: service=artifact | ListReports | status 200 -> 200 | verdict=mismatch | fixture artifact-catalog-list-reports step task#1 | owned_by=[] | stub_path="" | affected=[artifact-catalog-list-reports#task#1].

Representative field mismatches from the divergence detail:
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-8edLvaBFbvnQCR1L:1"].name: expected 'Accessibility Conformance Report (VPAT) -\xa0AWS Batch', got 'AWS Artifact report report-8edLvaBFbvnQCR1L'
- ...same entry .description: expected the published ACR/VPAT abstract ('This document is an Accessibility Conformance Report (ACR) based on the ITI VPAT(R) ... Section 508 (U.S.), EN 301 549 (EU), and W3C/WAI WCAG.'), got the constant placeholder 'This report is published in the AWS Artifact catalog under the report id this entry names, at the versions the catalog holds for it. ...'
- ...same entry .series: expected 'ACR', got 'AWS Artifact'
- ...same entry .periodStart: expected '2025-07-01T00:00:00Z', got '2025-11-01T00:00:00Z'
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-2qxiJVQcB8Y6i4h4:13"].acceptanceType: expected 'EXPLICIT', got 'PASSTHROUGH'
- ...same entry .category: expected 'Alignment Documents', got 'Certifications and Attestations'
- ...same entry .description: expected the published Landing Zone Accelerator Compliance Workbook abstract, got the same constant placeholder

The cluster's divergence_key enumerates the same name/description/series/periodStart (and, where applicable, category/periodEnd/acceptanceType) mismatches for every report arn returned in the page, so the defect is systematic rather than per-report.

Model evidence: smithy_query(operation=ListReports) on services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json -> GET /v1/report/list, 200, items=reports; smithy_query(shape=ReportSummary) -> members id/name/state/arn/version/uploadState/description/periodStart/periodEnd/series/category/companyName/productName/statusMessage/acceptanceType, documented as attributes of the report resource.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from that checkout (the finder's replay does this automatically).
2. Replay the wire corpus simparity-wire-aws-v1, or just its fixture artifact-catalog-list-reports.
3. Watch step task#1: a signed GET to the artifact endpoint at /v1/report/list (ListReports, no filters).
4. The response is 200 and reports[] carries the expected ids, arns and versions.
5. Compare any entry's name, description, series, category, acceptanceType, periodStart and periodEnd against the recorded response for the same arn: name is the template 'AWS Artifact report <reportId>', description is one constant placeholder paragraph shared by every entry, series is the constant 'AWS Artifact', category is defaulted to 'Certifications and Attestations', acceptanceType is defaulted to 'PASSTHROUGH', and periodStart/periodEnd are a clock-relative month boundary rather than the report's coverage window.
6. The same substitution is observable on every report arn in the page, which is what the replay reports as a single ListReports mismatch cluster.
