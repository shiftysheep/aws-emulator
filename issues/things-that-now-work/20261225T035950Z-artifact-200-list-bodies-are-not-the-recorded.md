Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-compliance-inquiry-basic-workflow
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-compliance-inquiry-basic-workflow artifact-catalog-list-reports
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListComplianceInquiryQueries|2xx->2xx|$.queries[*]
Issue-Related: 20261223T144233Z-artifact-listreports-serves-a-partial-catalog-whose-present.md
Issue-Related: 20261224T172303Z-artifact-listreports-answers-with-a-truncated-report-catalog.md
Issue-Related: 20261225T002412Z-artifact-listreports-the-report-catalog-it-serves-is.md
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 0f2cd397f530138402af43e441f8c824666ce8c5

# artifact 200 list bodies are not the recorded resource state: inquiry queries and the report catalog (2 causes)

## Resolution

Cause 1's reported symptom — "the served `queries` array is empty" — does NOT hold on this
checkout. `ListComplianceInquiryQueries` serves one `QuerySummary` per unit of work the
submitted content carried, each with `queryIdentifier`, the submitted query text, the modelled
terminal status/statusMessage pair, a rendered `createdAt` and the `response` with the
`citations` it is made of, all read off the stored query. That is pinned end to end over HTTP,
across a table of submission forms and page sizes, by
`services/service-com-amazonaws-artifact-artifact/tests/all/inquiry_query_history_source_handles.rs`.

What WAS wrong inside that record is what the answer was quoted from, and it is fixed: the
corpus row for the one published source this emulator holds verbatim carried a passage that
restates the compliance-validation statement of that service's own user guide — a document the
corpus holds under its own row — so an answer quoted that restatement under an article that
does not publish it (`src/state/compliance_sources.rs`). The rule behind it — no two published
documents carry one statement, because a citation names the document its passage was read out
of — is asserted over every pair of corpus rows in
`tests/all/compliance_citation_locators.rs`, which fails with that passage present (it reports
42 words shared with the row that publishes the statement).

Cause 1 is therefore DECLINED in one part only: the replay's remaining element-level key
`$.queries[0]` carries no member key beside it, and the member that still differs is
`response` — the prose AWS's own generative model produced for one recorded run. No rule of
the service, of the request or of stored state yields it, so it is not reproduced; what this
emulator reports instead is quoted from the published material, inside the member's modelled
`@length(1,2048)` / `^[^<>]*$` bounds, and stable across reads. The issue's further claim that
an unknown `complianceInquiryId` must be refused `ResourceNotFoundException` 404 is
contradicted by this API's recorded behaviour (a well-formed id naming no resource the account
holds is refused 401 `UnauthorizedException` ahead of the state lookup), which the service
already implements.

Cause 2 (ListReports) is DECLINED here and is not this issue's replay key: the replay reports
its keys as other causes, owned by the open issues
`20261225T143416Z-artifact-listreports-omits-most-published-reports-and-misassigns.md` and
`20261226T153703Z-artifact-get-v1-report-list-answers-200-with.md`. Satisfying it means
serving several hundred particular report ids together with each document's published name,
description and period boundaries — values no AWS rule produces, reachable only by
transcribing one recording. Nothing in this change touches the report catalog.

> _Note: this issue was identified against the code base at commit `0f2cd397f530138402af43e441f8c824666ce8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComplianceInquiryQueries, ListReports

## Description
Both of this run's divergences are in the AWS Artifact service and share one fault: a modelled read operation answers the modelled 200 with a collection body that is not the service's resource state — the array it serves is missing the elements the resources imply, and the elements it does serve carry re-authored member values. No HTTP status or error code diverges; the whole divergence is the body of a 200.

This bundle carries 2 causes.

NOTE on existing issues: four open issues name artifact ListReports (20261223T015847Z-artifact-the-getreport-documentpresignedurl..., 20261223T144233Z-artifact-listreports-serves-a-partial-catalog-whose-present.md, 20261224T172303Z-artifact-listreports-answers-with-a-truncated-report-catalog.md, 20261225T002412Z-artifact-listreports-the-report-catalog-it-serves-is.md). Cause 2 below is still reported by the replay as a live divergence on this checkout, so it is carried here and those issues should be cross-closed with it. No open issue names ListComplianceInquiryQueries or the compliance-inquiry surface at all, so Cause 1 is wholly net-new.

Cause 1 of 2: ListComplianceInquiryQueries answers 200 with a queries array that holds no query for an inquiry that was just created, so the inquiry's query, its answer and its citations are unreachable. Fixture `artifact-compliance-inquiry-basic-workflow`, step `task#3`.
  AWS: Smithy (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): ListComplianceInquiryQueries is GET /v1/compliance-inquiry/listQueries -> 200 ListComplianceInquiryQueriesResponse{queries: QueriesList, nextToken: NextTokenAttribute @length(1,2048)}, @readonly, @paginated(inputToken=nextToken, outputToken=nextToken, pageSize=maxResults, items=queries); input complianceInquiryId is @required httpQuery with @pattern "^compliance-inquiry-[a-zA-Z0-9]{16}$", maxResults @range(1,300). QueriesList members are com.amazonaws.artifact#QuerySummary{queryIdentifier: Integer @required; query: LongStringAttribute @required @length(1,2048) @pattern "^[^<>]*$"; response: LongStringAttribute; reviewType: ReviewType enum (HUMAN|AI); citations: CitationList of Citation{sourceLabel: ShortStringAttribute @length(1,256) @pattern "^[a-zA-Z0-9_\\-\\s]*$", sourceContent: LongStringAttribute, sourceLink: LongStringAttribute}; status: QueryStatus enum (PROCESSING|COMPLETED|FAILED) @required; statusMessage: QueryStatusMessage @required, an enum of fixed sentences ("Query processing is complete.", "Query processing is in-progress.", "An internal error occurred while processing the query. Try again at a later time.", "Query is pending human review.", "Query contains restricted or unsupported content."); createdAt: TimestampAttribute @timestampFormat("date-time") @required; updatedResponseVersions: ResponseVersionList}. Errors: AccessDeniedException 403, InternalServerException 500 (retryable), ResourceNotFoundException 404, ThrottlingException 429 (throttling), ValidationException 400. CreateComplianceInquiry is POST /v1/compliance-inquiry/create -> 202 with @required name and @required inquiryContent. Behaviour (recorded behaviour, consistent with the model): an inquiry created from inquiryContent yields at least one query resource bound to that complianceInquiryId, and ListComplianceInquiryQueries for that id returns one QuerySummary per query — carrying queryIdentifier, the query text, the grounded `response`, its `citations`, and status/statusMessage from the enums above. A list page is empty only when the inquiry genuinely has no query; an inquiryId that names nothing is refused ResourceNotFoundException 404 (members message/resourceId/resourceType, all @required), never answered as an empty 200.
  Emulator: the earlier steps of the fixture succeed (the inquiry is created and its metadata reads back), then step `task#3` answers 200 with no element at index 0 of `queries` — the replay reports `$.queries[0]: missing (expected {...}, got None)` and the cluster's whole key set is the single key `$.queries[0]`, i.e. the served array is empty rather than merely different. The expected element is a full QuerySummary whose `citations` carry sourceContent/sourceLabel/sourceLink triples grounding the answer (the recorded example cites AWS compliance-program text for Amazon S3); the emulator serves none of it. The requirement is general — every query created under an inquiry must appear as a QuerySummary under that inquiry's id, with queryIdentifier, query, response, citations, status, statusMessage and createdAt populated from the stored query; the particular inquiry id, wording and citation URLs in the recording are values filling that template, not the requirement.
  Why: ListComplianceInquiryQueries is the only way a client reads the answer to a compliance inquiry it submitted. Because the emulator returns 200 with an empty array instead of either the query or a 404, a client cannot distinguish "no such inquiry" from "created but not yet answered" from "answered": a poll loop on status/statusMessage never terminates, the answer text and its citations are never retrieved, and PutComplianceInquiryFeedback can never be called because the queryIdentifier it needs never exists.
  Fix: the artifact service's compliance-inquiry state and the CreateComplianceInquiry handler that must materialise query records keyed by complianceInquiryId, plus the ListComplianceInquiryQueries handler/serializer that must page over those records (items=queries, nextToken) instead of serving an empty list.
  Traces: artifact-compliance-inquiry-basic-workflow#task#3.

Cause 2 of 2: ListReports answers 200 with a report catalog that is neither complete nor bound to the recorded report resources — most published reports have no entry at all, and several entries that are present carry another document's member values. Fixture `artifact-catalog-list-reports`, step `task#1`.
  AWS: Smithy: ListReports is GET /v1/report/list -> 200 ListReportsResponse{reports: ReportsList, nextToken: NextTokenAttribute @length(1,2048)}, @readonly, @paginated(items=reports, inputToken/outputToken=nextToken, pageSize=maxResults), maxResults @range(1,300); errors AccessDeniedException 403, InternalServerException 500 (retryable), ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429 (throttling), ValidationException 400. com.amazonaws.artifact#ReportSummary carries id (ReportId @pattern "^report-[a-zA-Z0-9]{16}$"), arn/description (LongStringAttribute @length(1,2048) @pattern "^[^<>]*$"), name/series/category/companyName/productName (ShortStringAttribute @length(1,256)), periodStart/periodEnd (TimestampAttribute @timestampFormat("date-time")), version (@range min 1), state (PublishedState: PUBLISHED|UNPUBLISHED) and acceptanceType (PASSTHROUGH|EXPLICIT). A caller paging to exhaustion observes one ReportSummary per published report resource, each carrying that report's published values unchanged; those values are properties of the published document, not of the request or the run. The catalog's particular contents are recorded behaviour only.
  Emulator: the served `reports` array omits roughly 250 recorded report ARNs entirely — the replay reports each as `missing (expected {...}, got None)` and keys them as bare `$.reports[arn="arn:aws:artifact:<region>::report/report-<id>:<version>"]` with no member suffix — and for entries that ARE present it keys per-member divergences `.name`, `.description`, `.series`, `.periodStart`, `.periodEnd` and `.acceptanceType`, i.e. the summary under a given `arn` carries values belonging to a different report. The answer is a well-formed short 200, so nothing signals the omission and nextToken does not lead to the absent entries.
  Why: ListReports is the discovery step of AWS Artifact. A client enumerating or filtering the catalog to locate a compliance document finds no entry for a report that exists on AWS and never issues the follow-up GetReportMetadata/GetReport; for the entries it does find it selects the wrong document, computes the wrong validity window from periodStart/periodEnd, or skips click-through acceptance because acceptanceType reads PASSTHROUGH where AWS publishes EXPLICIT. A tool that snapshot-diffs the catalog reports a spurious change on every poll.
  Fix: the artifact service's report-catalog state (records keyed by arn/id/version holding each report's published values, including the exact Unicode text of name/description and the exact date-time rendering of periodStart/periodEnd) and the ListReports handler/ReportSummary serializer, which must page over the whole catalog rather than a subset.
  Traces: artifact-catalog-list-reports#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :37119 data listener accepts"), steps_total 31, steps_passed 29, steps_mismatched 2, steps_errored 0, steps_blocked 0, not_implemented 0, score_pct 93.5, divergence_count 2, bootstrap_signal false. Both divergences belong to service `artifact`, which get_bootstrap_status reports as bootstrapped (pending is empty).

Cause 1 — divergence cluster: service `artifact`, operation `ListComplianceInquiryQueries`, fixture `artifact-compliance-inquiry-basic-workflow`, step `task#3`, index 2, verdict `mismatch`, expected_status 200, actual_status 200, affected_count 1 (affected: artifact-compliance-inquiry-basic-workflow#task#3), stub_path empty, owned_by EMPTY.
  divergence_key: `service=artifact|ListComplianceInquiryQueries|status=200->200|keys=$.queries[0]`.
  Expected vs actual: `$.queries[0]: missing (expected {'citations': [{'sourceContent': 'Amazon S3 is an AWS managed service, and third-party auditors regularly assess the security and compliance of it as part of multiple AWS compliance programs.', 'sourceLabel': '<source url>', 'sourceLink': '<source url>'}, {'sourceContent': 'Amazon S3 is in the scope of the following compliance programs. SOC 1,2,3; PCI; ISO/IEC 27001:2013 ...', ...}, ...], ...}, got None)`. The single key `$.queries[0]` with no member suffix means the whole first element is absent: the emulator serves an empty `queries` array, not a differently-populated one. The quoted citation text and URLs are the recording's example values; the requirement is that the inquiry's query appear at all, with its queryIdentifier, query, response, citations, status, statusMessage (one of the modelled fixed sentences) and createdAt taken from the stored query.
  Preceding steps of the same fixture (the CreateComplianceInquiry 202 and the metadata read) PASSED, so the inquiry exists on the emulator and only its query records are missing.

Cause 2 — divergence cluster: service `artifact`, operation `ListReports`, fixture `artifact-catalog-list-reports`, step `task#1`, verdict `mismatch`, expected_status 200, actual_status 200, affected_count 1 (affected: artifact-catalog-list-reports#task#1), stub_path empty.
  divergence_key: `service=artifact|ListReports|status=200->200|keys=$.reports[arn="...report/report-073F0fUCdVVNKJrF:3"].periodEnd,$.reports[arn="...report/report-073F0fUCdVVNKJrF:3"].periodStart,$.reports[arn="...report/report-0QjvdIs6Bsw4uPxb:2"].name,...` — roughly 290 body keys, no status divergence.
  Absent entries (reported as `missing (expected {...}, got None)`, keyed with no member suffix), examples: report-DqUA3nN9SgiaZDRm:1 (expected the 'Accessibility Conformance Report (VPAT) - AWS Launch Wizard' summary, series ACR, version 1, state PUBLISHED, visibility PUBLIC, acceptanceType PASSTHROUGH), report-CBwlYI1PGW4jKnah:2 ('ISO/IEC 20000-1:2018 Certificate letter with Scope', series ISO, version 2), report-AgbrChD2I7XfDGTs:7, and roughly 250 further ARNs including report-0nXRsThNM4eHtuyn:4, report-1KaYpOBS1YqdkgLq:2, report-2qxiJVQcB8Y6i4h4:13, report-6kppaB7Xqr53biLL:16, report-9RNhIQWolrSBhJxz:23, report-HDnyY89Xu5CWmbG1:19, report-LIE0oFai46aosWjf:61, report-dnvDmaVUXFt5N4ZJ:20, report-fKrDN0SZZokcr6rx:32, report-n0igy4PijhPKnsIF:22, report-pMuIoxgVQUTXLcGa:31.
  Re-authored members of present entries (per-member keys in the same cluster): report-073F0fUCdVVNKJrF:3 (.periodStart, .periodEnd), report-0QjvdIs6Bsw4uPxb:2 (.name, .periodStart), report-6V7DLoWXc5DU5VeM:2 (.description, .name, .series, .periodStart), report-6tWXUYrEgWzLlxAR:10 (.periodStart), report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2 and report-Ci1od57vfDdFobb2:1 (.description, .name, .series, .periodStart). These ARNs are recorded examples; no ReportSummary member is a per-run value.

Model references used (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): ListComplianceInquiryQueries GET /v1/compliance-inquiry/listQueries (200, @readonly, @paginated items=queries), QuerySummary / Citation / QueryStatus / QueryStatusMessage / ResponseVersion as quoted in Cause 1; CreateComplianceInquiry POST /v1/compliance-inquiry/create (202); ListReports GET /v1/report/list (200, @readonly, @paginated items=reports) and ReportSummary as quoted in Cause 2.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it (/__admin/health answers 200 and the data listener accepts).
2. Cause 1 — replay wire fixture `artifact-compliance-inquiry-basic-workflow` in order. Steps 1-2 (CreateComplianceInquiry POST /v1/compliance-inquiry/create, then the compliance-inquiry metadata read) pass and yield a complianceInquiryId matching ^compliance-inquiry-[a-zA-Z0-9]{16}$. Step `task#3` issues GET /v1/compliance-inquiry/listQueries?complianceInquiryId=<that id>. It answers 200 with a `queries` array that has no element at index 0; the replay reports `$.queries[0]: missing (expected {...}, got None)` with the single divergence key `$.queries[0]`. Follow `nextToken` to exhaustion to confirm no QuerySummary is reachable on any page, and note that a bogus complianceInquiryId is likewise not refused with ResourceNotFoundException 404.
3. Cause 2 — replay wire fixture `artifact-catalog-list-reports`, step `task#1`, a single GET /v1/report/list. It answers 200. Index the recorded and the served `reports` arrays by `arn` and compare:
   a. roughly 250 recorded ARNs have no entry at all (e.g. report-DqUA3nN9SgiaZDRm:1, report-CBwlYI1PGW4jKnah:2, report-AgbrChD2I7XfDGTs:7, report-LIE0oFai46aosWjf:61, report-pMuIoxgVQUTXLcGa:31); follow `nextToken` to exhaustion to confirm they are absent from the whole catalog and not merely off the first page;
   b. for ARNs that ARE present (report-073F0fUCdVVNKJrF:3, report-0QjvdIs6Bsw4uPxb:2, report-6V7DLoWXc5DU5VeM:2, report-6tWXUYrEgWzLlxAR:10, report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2, report-Ci1od57vfDdFobb2:1) compare every member against the recording byte-for-byte — name, description, series, periodStart, periodEnd and acceptanceType belong to a different document.
4. Both steps are reported verdict `mismatch` with expected_status 200 and actual_status 200, stub_path empty; re-replay both fixtures after the fix (artifact-compliance-inquiry-basic-workflow#task#3 and artifact-catalog-list-reports#task#1) to confirm both causes are closed.
