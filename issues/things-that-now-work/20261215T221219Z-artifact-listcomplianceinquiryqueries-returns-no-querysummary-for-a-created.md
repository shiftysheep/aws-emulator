Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-compliance-inquiry-basic-workflow
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-compliance-inquiry-basic-workflow
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListComplianceInquiryQueries|2xx->2xx|$.queries[*]
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 28ff50a9c146220f0345235cb49204f74f1cfd18

# artifact ListComplianceInquiryQueries returns no QuerySummary for a created compliance inquiry

> _Note: this issue was identified against the code base at commit `28ff50a9c146220f0345235cb49204f74f1cfd18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComplianceInquiryQueries

## Description
AWS Artifact's compliance-inquiry workflow is: CreateComplianceInquiry (POST /v1/compliance-inquiry/create, 202) registers an inquiry whose `inquiryContent` carries the question(s), and ListComplianceInquiryQueries (GET /v1/compliance-inquiry/listQueries?complianceInquiryId=...) then enumerates one QuerySummary per query of that inquiry, carrying the generated answer and its citations. The emulator accepts the inquiry and answers ListComplianceInquiryQueries 200, but the `queries` list it serves does not contain the inquiry's query at all, so the whole read path returns an empty/short catalog of queries.

This bundle carries 1 cause.

Cause 1 of 1: ListComplianceInquiryQueries omits the inquiry's QuerySummary entry entirely (element $.queries[0] is absent from the 200 response).
  AWS: Smithy: ListComplianceInquiryQueries input complianceInquiryId: InquiryId @required @httpQuery, @pattern "^compliance-inquiry-[a-zA-Z0-9]{16}$"; output ListComplianceInquiryQueriesResponse{queries: QueriesList of QuerySummary, nextToken}, @paginated(items: "queries", inputToken/outputToken: nextToken, pageSize: maxResults), http GET /v1/compliance-inquiry/listQueries, code 200; errors AccessDeniedException 403, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400, InternalServerException 500. QuerySummary requires queryIdentifier (Integer, sequential identifier of the query within the inquiry), query (LongStringAttribute @length(1,2048) @pattern "^[^<>]*$", the query text), status (QueryStatus enum PROCESSING|COMPLETED|FAILED), statusMessage and createdAt (TimestampAttribute @timestampFormat date-time), and optionally response, reviewType, citations (CitationList of Citation{sourceLabel, sourceContent, sourceLink}) and updatedResponseVersions. A query the caller submitted with the inquiry therefore has exactly one QuerySummary in this list for the lifetime of the inquiry; an existing inquiry with no entry at all is only correct if the inquiry carried no query. Recorded behavior confirms: for the same inquiry the recording returns a QuerySummary at $.queries[0] whose `citations` carry the supporting sources for the answer (sourceLabel/sourceLink pointing at the AWS source page and sourceContent quoting it, e.g. the Amazon S3 compliance-program text). The recorded id values, URLs, timestamps and answer text fill the template; the requirement is that one QuerySummary per submitted query is listed, with its queryIdentifier, query text, status/statusMessage, createdAt, response and citations populated for that query.
  Emulator: the step replays 200 with expected_status 200, but the replay reports `$.queries[0]: missing` — the first (and only) recorded QuerySummary has no counterpart in the emulator's response, i.e. the emulator serves a `queries` list that is empty or shorter than the recorded one. No error is raised and no nextToken defers the entry; the list is simply short, so a client sees an inquiry that has no queries.
  Why: a client that creates a compliance inquiry and then polls ListComplianceInquiryQueries to read the generated answer and its citations never observes the query, so it cannot read `status`/`statusMessage` to learn whether the answer is PROCESSING/COMPLETED/FAILED, cannot read `response` or `citations` to show the sourced answer, and cannot call PutComplianceInquiryFeedback or ExportComplianceInquiry against a queryIdentifier it never learned. A polling loop waiting for COMPLETED never terminates, and tooling concludes the inquiry it just created is empty rather than failing loudly.
  Fix: the artifact service's ListComplianceInquiryQueries handler and the compliance-inquiry state CreateComplianceInquiry writes — creating an inquiry must materialize a QuerySummary per query parsed from `inquiryContent`, keyed by the inquiry id and numbered by queryIdentifier, and the list handler must page over that set (populating query/status/statusMessage/createdAt and the response/citations once answered) instead of returning a list that omits it.
  Traces: artifact-compliance-inquiry-basic-workflow#task#3.

No open issue covers this cluster: the replay returns it with an EMPTY `owned_by` and an empty `stub_path`. The two open artifact issues (20261212T034118Z-artifact-listreports-serves-a-truncated-report-catalog-with.md and 20261214T164524Z-artifact-listreports-report-catalog-diverges-ascii-folded-typographic.md) are about ListReports' report catalog and do not cover ListComplianceInquiryQueries; the ListReports cluster of this run is reported as owned by one of them and is therefore not re-filed here.

## Evidence
Fixture artifact-compliance-inquiry-basic-workflow, step task#3, service artifact, operation ListComplianceInquiryQueries, verdict mismatch, expected_status 200, actual_status 200 (the divergence is entirely in the response body).

Replay divergence_key: service=artifact|ListComplianceInquiryQueries|status=200->200|keys=$.queries[0]

Replay detail: `$.queries[0]: missing (expected {'citations': [{'sourceContent': 'Amazon S3 is an AWS managed service, and third-party auditors regularly assess the security and compliance of it as part of multiple AWS compliance programs.', 'sourceLabel': 'https://aws.amazon.com/blogs/industries/fsi-services-spotlight-featuring-amazon-simple-storage-service-amazon-s3/', 'sourceLink': 'https://aws.amazon.com/blogs/industries/fsi-services-spotlight-featuring-amazon-simple-storage-service-amazon-s3/'}, {'sourceContent': 'Amazon S3 is in the scope of the following compliance programs. SOC 1,2,3; PCI; ISO/IEC 27001:2013 ... IAR (United Arab Emirates Information Assurance Regulation)', ...}, {'sourceContent': 'You can obtain corresponding compliance reports under an AWS non-disclosure agreement (NDA) through AWS Artifact.', ...}, {'sourceContent': 'The security and compliance of Amazon S3 is assessed by third-party auditors as part of multiple AWS compliance programs, including the following: System and Organization Controls (SOC); Payment Card Industry Data Security Standard (PCI DSS); Federal Risk and Au...` — expected: one QuerySummary object at index 0 of `queries`; actual: no such element in the emulator's 200 response.

The quoted citation texts, links and the answer body are the recording's values for that one inquiry and are NOT the requirement; the requirement is the presence of a QuerySummary for every query of the inquiry with its modelled members populated.

Model references used (Smithy com.amazonaws.artifact#Artifact):
- ListComplianceInquiryQueries: GET /v1/compliance-inquiry/listQueries, 200; input complianceInquiryId @required @httpQuery @pattern "^compliance-inquiry-[a-zA-Z0-9]{16}$", maxResults @range(1,300), nextToken @length(1,2048); output {queries: QueriesList, nextToken}; @paginated items="queries"; @readonly.
- QueriesList -> QuerySummary{queryIdentifier: Integer @required; query: LongStringAttribute @required @length(1,2048) @pattern "^[^<>]*$"; response: LongStringAttribute; reviewType: ReviewType; citations: CitationList; status: QueryStatus @required (PROCESSING|COMPLETED|FAILED); statusMessage: QueryStatusMessage @required; createdAt: TimestampAttribute @required @timestampFormat("date-time"); updatedResponseVersions: ResponseVersionList}.
- Citation{sourceLabel: ShortStringAttribute @length(1,256) @pattern "^[a-zA-Z0-9_\\-\\s]*$"; sourceContent / sourceLink: LongStringAttribute @length(1,2048) @pattern "^[^<>]*$"}.
- CreateComplianceInquiry: POST /v1/compliance-inquiry/create, 202; input name @required @sensitive, inquiryContent @required @sensitive, clientToken @idempotencyToken, supportMode, tags.

Replay summary for this run: trace_set simparity-wire-aws-v1, emulator_up true, steps_total 31, steps_passed 29, steps_mismatched 2, steps_errored 0, steps_blocked 0, score 93.5%.

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200 and the data listener accepts).
2. Replay wire fixture `artifact-compliance-inquiry-basic-workflow` against the emulator's artifact endpoint. The earlier steps of the fixture (the CreateComplianceInquiry call that registers the inquiry and its `inquiryContent`, and the metadata read) pass.
3. At step `task#3` the fixture issues ListComplianceInquiryQueries with the `complianceInquiryId` returned by the create call (GET /v1/compliance-inquiry/listQueries?complianceInquiryId=compliance-inquiry-<16 alnum>).
4. Compare the 200 body with the recording: the recorded response carries a QuerySummary at `$.queries[0]` (with queryIdentifier, query, status/statusMessage, createdAt, response and a `citations` list of Citation{sourceLabel, sourceContent, sourceLink}); the emulator's `queries` list has no element at index 0 — the replay reports `$.queries[0]: missing`.
5. Follow `nextToken` to exhaustion to confirm the entry is not merely on a later page: no QuerySummary for the inquiry appears at all. The step reports verdict `mismatch` with expected_status 200 and actual_status 200.
