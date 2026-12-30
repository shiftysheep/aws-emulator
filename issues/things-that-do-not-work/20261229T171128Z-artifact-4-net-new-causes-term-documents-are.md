Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: artifact.explicit-report-terms-are-served-apart-from-the-report artifact.report-downloads-carry-distinct-watermarks artifact.get-term-for-report-version-above-latest-rejected artifact.get-report-term-token-of-same-term-sibling-rejected
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact.explicit-report-terms-are-served-apart-from-the-report|run#8|AssertionError|assert t_body.startswith(b"%PDF-"), f"the term document is not a PDF: {t_body[:12]!r}"
Issue-Key: artifact.report-downloads-carry-distinct-watermarks|run#11|AssertionError|assert digest_a != digest_b, (
Issue-Key: artifact.get-term-for-report-version-above-latest-rejected|run#11|AssertionError|assert (code, message) == ("UnauthorizedException", "Unauthorized"), (
Issue-Key: artifact.get-report-term-token-of-same-term-sibling-rejected|run#7|AssertionError|assert pair is not None, (
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 2d1bc5d3261afba34c74853db7f69bff2aa08daf

# artifact: 4 net-new causes — term documents are served as plain text, every GetReport download is byte-identical, a version above latest is refused 404 instead of 401, and a term grant is not scoped to the report its token was issued for

> _Note: this issue was identified against the code base at commit `2d1bc5d3261afba34c74853db7f69bff2aa08daf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTermForReport

## Description
Four distinct net-new causes in the AWS Artifact report download path (GetTermForReport, GetReport and the document data plane behind the URLs they announce). All four are in the `artifact` service; none of them is covered by the open artifact issues 20261223T015847Z-artifact-the-getreport-documentpresignedurl-is-signed-under-an.md (credential scope of the presigned URL — the check that carries it is skipped here as OWNED), 20261229T115839Z-artifact-getreport-request-validation-diverges-from-aws-in-message.md (GetReport *input* validation order/message), 20261227T160413Z-artifact-list-operations-serve-synthesized-bodies-instead-of.md or 20261228T202342Z-artifact-listreports-catalog-fields-diverge-from-the-published.md (list-body projection).

Cause 1 of 4: the term document GetTermForReport points at is not a PDF.
  AWS: Smithy: GetTermForReport returns `documentPresignedUrl` — "Presigned S3 url to access the term content" — alongside the `termToken`. AWS Artifact publishes the term/agreement content as a PDF document (https://docs.aws.amazon.com/artifact/latest/ug/downloading-documents.html: the terms are accepted and downloaded as a document in their own right, served as `application/pdf` with a `%PDF-` header, separately from the report the acceptance unlocks). Recorded behavior: a GET of the issued term URL answers 200 with a PDF body.
  Emulator: the GET answers 200 but the body begins `b'AWS Artifact'` — a plain-text blurb (`.txt`, `Content-Type: text/plain`) generated beside the report record, not a PDF. The report document for the same report IS a PDF, so only the term side diverges.
  Why: a client that opens, renders, archives or digitally checks the accepted terms (every Artifact console/SDK download flow does) gets a text blob a PDF reader refuses; an auditor collecting the accepted terms as evidence stores something that is not the document AWS serves.
  Fix: the term-document generation in the artifact service state (the seeded `term` Document must be rendered as a one-page PDF through the same PDF writer the report document already uses, and be published under a `.pdf` object so the data plane answers `application/pdf`).
  Traces: artifact.explicit-report-terms-are-served-apart-from-the-report.

Cause 2 of 4: two GetReport calls for one report hand out the same bytes — no per-download watermark.
  AWS: recorded behavior only (documented at https://docs.aws.amazon.com/artifact/latest/ug/downloading-documents.html): AWS Artifact watermarks each generated download with the requesting identity, so each GetReport generates its own copy of the document. Two GetReport calls for the same report and version therefore yield two documents that differ in bytes, while one issued URL fetched twice serves the same fixed body.
  Emulator: GetReport returns a URL onto a document PERSISTED once per report version, so two GetReport calls on one report version served byte-identical bodies (identical SHA-256, identical length). Fetching one URL twice is correct; generating a second download is not.
  Why: a client cannot tell two downloads apart, and nothing identifies who downloaded a copy — exactly the property Artifact's watermark exists for. Any consumer that de-duplicates by digest collapses distinct downloads into one, and a leaked copy is untraceable.
  Fix: the GetReport handler / document issuance in the artifact service state — generate (and store, keyed by the issued download receipt) a fresh watermarked copy per GetReport call instead of pointing every call at the one stored per-version Document, keeping one issued URL's body stable for the life of that URL.
  Traces: artifact.report-downloads-carry-distinct-watermarks.

Cause 3 of 4: GetTermForReport for a reportVersion one past the report's latest is refused 404 ResourceNotFoundException instead of the front door's 401.
  AWS: recorded behavior only. For GetTermForReport naming an existing report but a `reportVersion` the report never published, AWS answers HTTP 401 with error code `UnauthorizedException` and message `Unauthorized` — fixed text "Unauthorized", no variable part. AWS Artifact authorizes the report RESOURCE (report id + version) at its gateway before the service resolves it, so an unpublished version is refused by the front door and never reaches the modeled 404. This is the same precedence already recorded for GetReport in open issue 20261229T115839Z-artifact-getreport-request-validation-diverges-from-aws-in-message.md (cause 3 there: AWS answers 401 'Unauthorized' where the emulator answers a modeled 4xx) — that issue covers GetReport's request-validation path only and names no GetTermForReport behavior, so this handler's version-resolution refusal is filed here.
  Emulator: HTTP 404 with code `ResourceNotFoundException` and message `Report report-<id> has no version <n>` (recorded example: `Report report-073F0fUCdVVNKJrF has no version 4`; the id and version are values from the request, the sentence template is the emulator's own and AWS emits no such text). `crate::ops::get_term_for_report` deliberately lifts `state::ReportRefusal::VersionNotFound` into `ResourceNotFoundException` while routing only an unknown report id to the front-door 401.
  Why: the status class is wrong (404 vs 401) and the error code is wrong. A client that re-authenticates, refreshes credentials or surfaces an entitlement problem on 401 instead reports a permanently missing resource; error-shape mapping yields a modeled exception AWS does not send for this case.
  Fix: the version-resolution refusal in the artifact state's `report_version` and its lift in the GetTermForReport handler — a report version the catalog never published must be answered by the front-door refusal (401 `UnauthorizedException`, message `Unauthorized`), as an unknown report id already is, and must mint no term grant.
  Traces: artifact.get-term-for-report-version-above-latest-rejected.

Cause 4 of 4: the term document is synthesized per report, and the download grant is scoped to the term document rather than to the report the token was issued for.
  AWS: recorded behavior only (https://docs.aws.amazon.com/artifact/latest/APIReference/API_GetReport.html). In AWS Artifact a term/agreement document is one published object that governs every report under it, so two different reports can (and in the published catalog do) point `documentPresignedUrl` at the SAME term object. The `termToken` is nevertheless scoped to the acceptance for ONE report: presenting a report's own token downloads it, while presenting a token issued for a DIFFERENT report — even a sibling governed by the identical term document — is refused with `ValidationException` and the fixed message `The provided token is invalid.` (no variable part), and that refusal does not invalidate the sibling's own token.
  Emulator: (a) every seeded report gets its own term document whose bytes interpolate that report's own name and series, and the announced term URL path embeds the reportId, so no two of the 8 PUBLISHED EXPLICIT reports in the catalog share a term document at all — the shared-term case is unreachable; (b) where it would be reached, the rule is the opposite of AWS's: `grant_covers` admits a token whenever `grant.term_digest == report.term.digest`, explicitly ignoring which report the acceptance was requested through, so a token issued for one report would unlock every report under the same term instead of being refused.
  Why: the acceptance receipt is not bound to what it was issued for. A caller who accepted the terms of one report can download other reports with that receipt (over-permissive authorization of the download path), and a client exercising AWS's documented refusal gets a 200 with a document URL instead of 400 `ValidationException` / `The provided token is invalid.`. The per-report term document also means callers cannot see that two reports are governed by one agreement.
  Fix: the term/grant model in the artifact service state — give a term document one identity shared by every report it governs (identical bytes and one object path, independent of the report it is reached through), and scope a `TermGrant` to the report (and version) its acceptance named, refusing a token presented for any other report with `ValidationException` `The provided token is invalid.` while leaving the sibling's own grant intact.
  Traces: artifact.get-report-term-token-of-same-term-sibling-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator from this checkout: 25/30 passed, 5 mismatched, all under service `artifact`. One of the five (artifact.report-document-url-expiry-is-signed) is OWNED by 20261223T015847Z-artifact-the-getreport-documentpresignedurl-is-signed-under-an.md and is not re-filed. The remaining four:

Cause 1 — check artifact.explicit-report-terms-are-served-apart-from-the-report:
  AssertionError: the term document is not a PDF: b'AWS Artifact'
  (GET of GetTermForReport's documentPresignedUrl answered 200, body head is text, expected a `%PDF-` body served as application/pdf.)

Cause 2 — check artifact.report-downloads-carry-distinct-watermarks:
  AssertionError: two GetReport calls served byte-identical documents (1490 and 1490 bytes); each download must carry its own watermark
  (Both GetReport calls used the same report, version and termToken; the same URL fetched twice correctly matched, so only cross-call distinctness diverges.)

Cause 3 — check artifact.get-term-for-report-version-above-latest-rejected:
  expected ('UnauthorizedException', 'Unauthorized') at HTTP 401
  got      ('ResourceNotFoundException', 'Report report-073F0fUCdVVNKJrF has no version 4') at HTTP 404
  (Control in the same check passes: GetTermForReport at the latest version issues a token GetReport accepts. The report id and the version in the emulator's message are request values; the sentence itself is text AWS does not emit.)

Cause 4 — check artifact.get-report-term-token-of-same-term-sibling-rejected:
  AssertionError: none of 8 EXPLICIT reports shares a term document with another
  (The check read GetTermForReport for up to 12 PUBLISHED EXPLICIT reports and found 8, every one with a distinct term-document path, so AWS's documented refusal of a sibling's token — ValidationException / 'The provided token is invalid.' — could not be exercised. Source confirms both halves: services/service-com-amazonaws-artifact-artifact/src/state.rs:3628-3644 renders the term text per report from that report's own name/series, :2456-2464 builds the term URL path from report.id, and :1919-1922 `grant_covers` matches only on term_digest, never on the report the grant was minted for.)

Model reference (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): GetTermForReport GET /v1/report/getTermForReport, output documentPresignedUrl + termToken, errors include ValidationException (400) and ResourceNotFoundException (404) but no UnauthorizedException — the 401 is the front door's, as the already-recorded GetReport behavior shows. GetReport GET /v1/report/get, required termToken (length 1..256).

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the behavioral suite simparity-behavioral-aws-v1 (service artifact).
2. Cause 1: call ListReports and pick a PUBLISHED report with acceptanceType EXPLICIT; call GetTermForReport(reportId=<id>) and GET the returned documentPresignedUrl. Observe the body starts 'AWS Artifact ...' as text/plain instead of a %PDF- body served as application/pdf. (Check: artifact.explicit-report-terms-are-served-apart-from-the-report.)
3. Cause 2: pick a PUBLISHED PASSTHROUGH report, take a termToken from GetTermForReport, then call GetReport twice with that token; GET both returned URLs and compare SHA-256. Observe the two bodies are identical; fetch one URL twice and observe (correctly) identical bytes. (Check: artifact.report-downloads-carry-distinct-watermarks.)
4. Cause 3: for a PUBLISHED PASSTHROUGH report read its latest version with GetReportMetadata, then call GetTermForReport(reportId=<id>, reportVersion=<latest+1>). Observe HTTP 404 ResourceNotFoundException 'Report <id> has no version <n>' instead of HTTP 401 UnauthorizedException 'Unauthorized'. (Check: artifact.get-term-for-report-version-above-latest-rejected.)
5. Cause 4: call GetTermForReport for every PUBLISHED EXPLICIT report and compare the path of each documentPresignedUrl; observe no two reports share a term-document path. Then, for any two reports, call GetReport(reportId=<B>, termToken=<token issued for A under the same term>) and observe it is not refused with ValidationException 'The provided token is invalid.' — the grant check compares only the term digest. (Check: artifact.get-report-term-token-of-same-term-sibling-rejected.)
