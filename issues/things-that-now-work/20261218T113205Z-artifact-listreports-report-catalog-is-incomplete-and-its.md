Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-catalog-list-reports
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-catalog-list-reports
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].series
Issue-Related: 20261212T034118Z-artifact-listreports-serves-a-truncated-report-catalog-with.md
Issue-Related: 20261216T200920Z-artifact-listreports-catalog-diverges-absent-report-entries-and.md
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 017473eae56b1c3592013d7a65f83ae0d0580ba1

# artifact ListReports report catalog is incomplete and its present ReportSummary members are re-authored

> _Note: this issue was identified against the code base at commit `017473eae56b1c3592013d7a65f83ae0d0580ba1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReports

## Description
AWS Artifact's ListReports serves the service's published report catalog, one ReportSummary per published report resource. The emulator answers 200 with a `reports` array, but that array is not the catalog AWS serves: most recorded report resources have no entry at all, and several of the summaries that ARE present carry member values that belong to a different document. The whole divergence is in the response body (expected_status 200, actual_status 200) on fixture `artifact-catalog-list-reports`, step `task#1`, verdict `mismatch`.

NOTE on existing issues: three open issues name this same operation — 20261212T034118Z-artifact-listreports-serves-a-truncated-report-catalog-with.md, 20261214T164524Z-artifact-listreports-report-catalog-diverges-ascii-folded-typographic.md and 20261216T200920Z-artifact-listreports-catalog-diverges-absent-report-entries-and.md. None of them covers this failure: this replay returns the cluster with an EMPTY `owned_by`, i.e. no open issue carries this cluster's current replay key, so it is filed net-new and those issues should be cross-closed with it.

This bundle carries 2 causes.

Cause 1 of 2: the report catalog is truncated — most recorded report resources are absent from the `reports` array entirely.
  AWS: Smithy (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): ListReports is GET /v1/report/list -> 200 ListReportsResponse{reports: ReportsList, nextToken: NextTokenAttribute @length(1,2048)}, @paginated(inputToken=nextToken, outputToken=nextToken, pageSize=maxResults, items=reports), maxResults @range(1,300); errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400. A page carries one ReportSummary per report resource in the catalog, and a caller following nextToken to exhaustion observes every published report; a report whose state is PUBLISHED and visibility PUBLIC is omitted only if it does not exist. The specific catalog contents are recorded behavior only.
  Emulator: for roughly 250 recorded report ARNs the entire ReportSummary object is absent — the divergence detail reports them as `missing (expected {...}, got None)` and the cluster's key set carries bare `$.reports[arn="arn:aws:artifact:us-east-1::report/report-<id>:<version>"]` entries with no member suffix. The answer is a well-formed 200 with a short array, so nothing signals the omission and nextToken does not lead to the missing entries.
  Why: ListReports is the discovery step of AWS Artifact. A client enumerating the catalog, or filtering it by series/category to locate a compliance document, finds no entry for a report that exists on AWS, never issues the follow-up GetReportMetadata/GetReport for that ARN, and concludes the document is unavailable instead of failing loudly.
  Fix: the artifact service's ListReports handler and the report-catalog state it reads — the seeded catalog must hold every published report resource and the handler must page over the whole set rather than a subset.
  Traces: artifact-catalog-list-reports#task#1.

Cause 2 of 2: for the summaries that ARE present, ReportSummary members are re-authored — name, description, series, periodStart, periodEnd and acceptanceType do not agree with the report the `arn` names.
  AWS: Smithy: com.amazonaws.artifact#ReportSummary — id: ReportId @pattern "^report-[a-zA-Z0-9]{16}$"; arn/description: LongStringAttribute @length(1,2048) @pattern "^[^<>]*$"; name/series/category/companyName/productName: ShortStringAttribute @length(1,256) @pattern "^[a-zA-Z0-9_\\-\\s]*$"; periodStart/periodEnd: TimestampAttribute @timestampFormat("date-time"); version: VersionAttribute @range(min 1); acceptanceType: AcceptanceType enum (PASSTHROUGH = do not require explicit click-through acceptance of the Term | EXPLICIT = require explicit click-through acceptance); state: PublishedState enum. Each report resource identified by arn/id/version has exactly one published set of these values and ListReports returns that set unchanged — the name, description, series, validity period and acceptance type are properties of the published artifact, not of the request or of the run. The pattern on description excludes only `<` and `>`, so the published Unicode text (U+2019, U+201C/U+201D, U+00A0, U+00AE all appear in the recorded catalog) is served byte-for-byte.
  Emulator: the member values of present summaries disagree with the values recorded for the same ARN — the cluster keys per-member divergences such as `.periodStart`/`.periodEnd`, `.name`, `.series`, `.description` and `.acceptanceType` on report entries that do exist in the served array. The requirement is general: every member of a ReportSummary must agree with the report its `arn` identifies, for every entry in the catalog; the particular ARNs and values in the recording are examples, not the requirement.
  Why: a client selects a report by series/name and validity window and then calls GetReportMetadata/GetReport with that ARN. With re-authored members it picks the wrong document, computes the wrong compliance window from periodStart/periodEnd, or skips the click-through acceptance step entirely because acceptanceType reads PASSTHROUGH where AWS publishes EXPLICIT; a tool that hashes or snapshot-diffs the catalog reports a spurious change on every poll.
  Fix: the artifact service's ListReports handler, its ReportSummary serializer and the report-catalog state — per-report records must be keyed by arn/id/version and populated with that report's published values (including the exact Unicode text of name and description) rather than independently composed text, dates and enum values.
  Traces: artifact-catalog-list-reports#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the data listener accepts), steps_total 31, steps_passed 29, steps_mismatched 2, steps_errored 0, steps_blocked 0, score 93.5%, divergence_count 2.

Divergence cluster: service `artifact`, operation `ListReports`, fixture `artifact-catalog-list-reports`, step `task#1`, verdict `mismatch`, expected_status 200, actual_status 200, affected_count 1 (affected: artifact-catalog-list-reports#task#1), stub_path empty, owned_by EMPTY.
divergence_key: `service=artifact|ListReports|status=200->200|keys=$.reports[arn="...report/report-073F0fUCdVVNKJrF:3"].periodEnd,$.reports[arn="...report/report-073F0fUCdVVNKJrF:3"].periodStart,$.reports[arn="...report/report-0QjvdIs6Bsw4uPxb:2"].name,... ` (~290 body keys, no status divergence).

Expected vs actual, as reported by the replay:

1) Absent entries (Cause 1) — reported as `missing (expected {...}, got None)`, and as bare `$.reports[arn=...]` keys with no member suffix:
   - $.reports[arn="arn:aws:artifact:us-east-1::report/report-7e9Lry5mRqaZefUf:1"]: expected {'acceptanceType': 'PASSTHROUGH', 'arn': 'arn:aws:artifact:us-east-1::report/report-7e9Lry5mRqaZefUf:1', 'category': 'Certifications and Attestations', 'companyName': 'AWS', 'description': 'This document is an Accessibility Conformance Report (ACR) based on the ITI VPAT\u00ae ...', 'id': 'report-7e9Lry5mRqaZefUf', 'name': 'Accessibility Conformance Report (VPAT) - AWS Resource Explorer', 'periodStart': '2024-11-01T00:00:00.000Z', 'productName': 'AWS', 'series': 'ACR', 'state': 'PUBLISHED', 'version': 1, 'visibility': 'PUBLIC'} — got None.
   - $.reports[arn="arn:aws:artifact:us-east-1::report/report-G1t3WuRDBH148xiD:1"]: expected the ACR summary named 'Accessibility Conformance Report (VPAT) -\u00a0AWS Console Mobile Application (ACMA) for Android', periodStart '2025-07-01T00:00:00Z', state PUBLISHED, visibility PUBLIC — got None.
   - $.reports[arn="arn:aws:artifact:us-east-1::report/report-AHwka8cgwSd8kbj5:2"] — got None.
   - The same divergence shape for ~250 further ARNs in the cluster key set, e.g. report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2, report-2qxiJVQcB8Y6i4h4:13, report-6kppaB7Xqr53biLL:16, report-6tWXUYrEgWzLlxAR:9, report-6tWXUYrEgWzLlxAR:10, report-9RNhIQWolrSBhJxz:23, report-HDnyY89Xu5CWmbG1:19, report-LIE0oFai46aosWjf:61, report-dnvDmaVUXFt5N4ZJ:20, report-fKrDN0SZZokcr6rx:32, report-n0igy4PijhPKnsIF:22, report-pMuIoxgVQUTXLcGa:31.

2) Re-authored members of present summaries (Cause 2) — per-member keys in the same cluster:
   - $.reports[arn="...report/report-073F0fUCdVVNKJrF:3"].periodEnd, .periodStart
   - $.reports[arn="...report/report-0QjvdIs6Bsw4uPxb:2"].name, .periodStart
   - $.reports[arn="...report/report-6V7DLoWXc5DU5VeM:2"].description, .name, .periodStart, .series
   - $.reports[arn="...report/report-ACMviMe3x6fbaA9b:3"].acceptanceType, .description, .name, .periodStart, .series
   - $.reports[arn="...report/report-Cd8YrsCXl2dESBcz:2"].acceptanceType, .description, .name, .periodStart, .series
   - $.reports[arn="...report/report-Ci1od57vfDdFobb2:1"].acceptanceType, .description, .name, .periodStart, .series
   These ARNs are the recorded examples; no part of a ReportSummary's name, description, series, period or acceptanceType is a per-run value, so each must equal the published value for the report its arn identifies.

Model references used (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): ListReports GET /v1/report/list, http code 200, readonly, @paginated(items=reports, inputToken/outputToken=nextToken, pageSize=maxResults), maxResults @range(1,300), nextToken @length(1,2048); errors AccessDeniedException 403 / InternalServerException 500 (retryable) / ResourceNotFoundException 404 / ServiceQuotaExceededException 402 / ThrottlingException 429 (throttling) / ValidationException 400. com.amazonaws.artifact#ReportSummary members id/name/state/arn/version/uploadState/description/periodStart/periodEnd/series/category/companyName/productName/statusMessage/acceptanceType with the constraints quoted in Cause 2; com.amazonaws.artifact#AcceptanceType values PASSTHROUGH | EXPLICIT.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it (/__admin/health answers 200 and the data listener accepts).
2. Replay wire fixture `artifact-catalog-list-reports`, step `task#1` — a single `GET /v1/report/list` (artifact ListReports) against the emulator's artifact endpoint.
3. The call answers 200. Index both the recorded and the served `reports` arrays by `arn` and compare:
   a. Cause 1 — roughly 250 recorded ARNs have no entry at all in the served array (e.g. report-7e9Lry5mRqaZefUf:1, report-G1t3WuRDBH148xiD:1, report-AHwka8cgwSd8kbj5:2, report-LIE0oFai46aosWjf:61, report-pMuIoxgVQUTXLcGa:31). Follow `nextToken` to exhaustion to confirm they are absent from the whole catalog and not merely off the first page.
   b. Cause 2 — for the ARNs that ARE present, compare every member against the recording: report-073F0fUCdVVNKJrF:3 (periodStart/periodEnd), report-0QjvdIs6Bsw4uPxb:2 (name/periodStart), report-6V7DLoWXc5DU5VeM:2 (description/name/series/periodStart) and report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2, report-Ci1od57vfDdFobb2:1 (acceptanceType/description/name/series/periodStart) each carry values belonging to a different document; compare description strings byte-for-byte so punctuation re-encoding is visible.
4. The step is reported as verdict `mismatch`, expected_status 200, actual_status 200, with ~290 body keys in its divergence key set, stub_path empty and `owned_by` EMPTY.
