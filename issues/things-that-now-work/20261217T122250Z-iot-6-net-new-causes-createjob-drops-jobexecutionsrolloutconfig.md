Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.create-job-configuration-reads-back-through-describe-job iot.get-ota-update-returns-each-member-create-set iot.audit-suppression-list-item-agrees-with-describe iot.audit-suppression-repeated-client-token iot.list-certificates-item-agrees-with-describe-certificate iot.list-provisioning-template-versions-max-results-one-and-unissued-token-read-whole-list iot.thing-registration-task-counts-and-reports-an-invalid-line-beside-a-valid-one
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot.create-job-configuration-reads-back-through-describe-job|run#23|AssertionError|assert job["jobExecutionsRolloutConfig"] == rollout, (
Issue-Key: iot.get-ota-update-returns-each-member-create-set|run#32|AssertionError|assert job.get("jobExecutionsRolloutConfig", {}).get("maximumPerMinute") == 7, (
Issue-Key: iot.audit-suppression-list-item-agrees-with-describe|run#32|AssertionError|assert second[expiring]["suppressIndefinitely"] is False, f"suppressIndefinitely after the update: {second[expiring]!r}"
Issue-Key: iot|CreateAuditSuppression|ResourceAlreadyExistsException
Issue-Key: iot.list-certificates-item-agrees-with-describe-certificate|_assert_agree#15|AssertionError|assert sorted(item) == sorted(_FIELDS), f"{label}: the ListCertificates item carried {sorted(item)!r}"
Issue-Key: iot.list-provisioning-template-versions-max-results-one-and-unissued-token-read-whole-list|run#19|AssertionError|assert len(limited) == len(full), (
Issue-Key: iot.thing-registration-task-counts-and-reports-an-invalid-line-beside-a-valid-one|run#31|KeyError|got = [(r["lineNumber"], r["offset"], (r["response"] or {}).get("ResourceArns")) for r in results]
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# iot: 6 net-new causes — CreateJob drops jobExecutionsRolloutConfig, audit suppression loses suppressIndefinitely=false and is not idempotent, ListCertificates leaks certificateMode, ListProvisioningTemplateVersions paginates, registration-task reports omit offset

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Six independent representation/state root causes in the iot service: members that are sent but not stored, a false that reads back as absent, an idempotency token that is ignored, a summary that carries a member AWS leaves out, a listing that pages where AWS does not, and report rows missing a member. Each must be closed separately.

=== Cause 1 of 6: jobExecutionsRolloutConfig is accepted and then dropped ===
AWS: CreateJob stores jobExecutionsRolloutConfig and DescribeJob returns it unchanged — Smithy: JobExecutionsRolloutConfig has maximumPerMinute (MaxJobExecutionsPerMin, @range min 1) and exponentialRate. The same holds for the job CreateOTAUpdate creates: awsJobExecutionsRolloutConfig reaches the backing AWS IoT job, so DescribeJob on GetOTAUpdate's awsIotJobId reports the same maximumPerMinute (and awsJobPresignedUrlConfig.expiresInSec).
Emulator: DescribeJob returns jobExecutionsRolloutConfig as the empty structure {} for a job created with {'maximumPerMinute': 7}; the OTA-created job likewise reports {}. Every other CreateJob member in the same request (abortConfig, timeoutConfig, jobExecutionsRetryConfig, targets, targetSelection, description) reads back correctly, so this is specific to the rollout config.
Why: a caller reading its own job back cannot confirm the staged rollout it configured, and an OTA update's rollout throttle silently does not exist.
Fix: CreateJob's handler/state (and the CreateOTAUpdate path that builds the backing job) must persist jobExecutionsRolloutConfig, and DescribeJob must serialize it.
Traces: iot.create-job-configuration-reads-back-through-describe-job, iot.get-ota-update-returns-each-member-create-set.

=== Cause 2 of 6: UpdateAuditSuppression loses suppressIndefinitely=false ===
AWS: AuditSuppression.suppressIndefinitely is a boolean (Smithy: AuditSuppression.suppressIndefinitely -> SuppressIndefinitely, boolean). A timed suppression (one carrying an expirationDate) reads back with suppressIndefinitely = false from both DescribeAuditSuppression and ListAuditSuppressions, before and after an UpdateAuditSuppression that moves its expirationDate.
Emulator: after UpdateAuditSuppression the listed/described item carries suppressIndefinitely = null (the member is absent from the response) while checkName, resourceIdentifier, description and the new expirationDate are all correct. The same suppression read back before the update is correct, so the update path is where the false is lost.
Why: a client cannot distinguish "not indefinite" from "unknown"; code that treats absent as indefinite will believe a timed suppression never expires.
Fix: UpdateAuditSuppression's handler/state and the DescribeAuditSuppression/ListAuditSuppressions serializers — an explicit false must round-trip as false, not be elided.
Traces: iot.audit-suppression-list-item-agrees-with-describe.

=== Cause 3 of 6: CreateAuditSuppression is not idempotent on a repeated clientRequestToken ===
AWS: CreateAuditSuppression.clientRequestToken is @idempotencyToken and required (Smithy: ClientRequestToken, @length 1..64, pattern ^[a-zA-Z0-9-_]+$). Replaying the identical request with the same token answers HTTP 200 and leaves exactly one suppression for that check/resource, with the description and suppressIndefinitely of the request.
Emulator: the second, identical call is refused with ResourceAlreadyExistsException (@httpError 409) and the message "Audit Suppression with checkName=<checkName> and ResourceIdentifier=<json> already exists".
Why: any client that retries on a timeout — the exact case the idempotency token exists for — gets a hard 409 instead of the original 200, and must special-case the emulator to tell a retry from a genuine conflict.
Fix: CreateAuditSuppression's handler — key the create on clientRequestToken and return the stored result for a replayed token.
Traces: iot.audit-suppression-repeated-client-token.

=== Cause 4 of 6: the ListCertificates summary carries certificateMode, which AWS leaves out ===
AWS: recorded behavior only — the Certificate shape declares certificateMode (Smithy: Certificate members certificateArn, certificateId, status, certificateMode, creationDate), but AWS's ListCertificates items are served with only certificateArn, certificateId, status and creationDate populated; certificateMode is returned by DescribeCertificate (certificateDescription.certificateMode) and not by the listing. The recording shows the listing item and DescribeCertificate agreeing on all four shared members, with the mode only on the describe.
Emulator: every ListCertificates item additionally carries certificateMode, so the item holds five members.
Why: a client that enumerates the members of a list item (or that treats presence of certificateMode as proof it called DescribeCertificate) sees a shape AWS does not serve, and a conformance test of list-vs-describe membership fails.
Fix: the ListCertificates serializer — do not populate certificateMode on the summary.
Traces: iot.list-certificates-item-agrees-with-describe-certificate.

=== Cause 5 of 6: ListProvisioningTemplateVersions paginates, where AWS serves the whole list ===
AWS: recorded behavior only — although ListProvisioningTemplateVersions declares maxResults (@range 1..250), nextToken and the @paginated trait, AWS serves every version of the template on one page and issues no nextToken, regardless of maxResults; a nextToken that was never issued is likewise ignored and the whole list comes back with no further token. The recording shows a template with four versions returning all four (versionId 1..4, isDefaultVersion true only on 3) for maxResults=1 and for a forged nextToken, with no nextToken in either response.
Emulator: honours maxResults, returning a page of 1 version out of the 4 that the unpaged call returns.
Why: a client that reads the versions of a template with any maxResults set silently sees a truncated version list and may conclude a version does not exist.
Fix: ListProvisioningTemplateVersions' handler — return the full version list and no nextToken, ignoring maxResults and nextToken.
Traces: iot.list-provisioning-template-versions-max-results-one-and-unissued-token-read-whole-list.

=== Cause 6 of 6: thing-registration-task RESULTS and ERRORS report rows omit `offset` ===
AWS: recorded behavior only — the per-line rows written to the RESULTS and ERRORS reports of a StartThingRegistrationTask (fetched through GetRegistrationCode/ListThingRegistrationTaskReports' presigned links) carry lineNumber, offset (the byte offset of that line in the source file), and either response (with ResourceArns, e.g. {"device": <thingArn>}) for a successful line or errorMessage for a failed one.
Emulator: the report rows carry no `offset` member at all — reading it raises KeyError: 'offset' — so a consumer cannot map a row back to its position in the input file.
Why: the report's whole purpose is to attribute an outcome to a specific line of the uploaded file; without offset a caller cannot locate the offending record in a large bulk-provisioning input.
Fix: the StartThingRegistrationTask report writer — emit `offset` on every RESULTS and ERRORS row.
Traces: iot.thing-registration-task-counts-and-reports-an-invalid-line-beside-a-valid-one.

## Evidence
Cause 1 — DescribeJob: expected jobExecutionsRolloutConfig {'maximumPerMinute': 7} (as sent to CreateJob); actual {}. GetOTAUpdate's backing job: expected jobExecutionsRolloutConfig.maximumPerMinute == 7 from awsJobExecutionsRolloutConfig; actual rollout config {}.

Cause 2 — after UpdateAuditSuppression: expected suppressIndefinitely False; actual the item reads {'checkName': 'DEVICE_CERTIFICATE_EXPIRING_CHECK', 'description': 'expiry warnings muted a little longer', 'expirationDate': <updated date>, 'resourceIdentifier': {'deviceCertificateId': <id>}, 'suppressIndefinitely': None}.

Cause 3 — second identical CreateAuditSuppression with the same clientRequestToken: expected HTTP 200; actual ResourceAlreadyExistsException 'Audit Suppression with checkName=CONFLICTING_CLIENT_IDS_CHECK and ResourceIdentifier={"clientId":"<id>"} already exists'.

Cause 4 — expected ListCertificates item members ['certificateArn','certificateId','creationDate','status']; actual ['certificateArn','certificateId','certificateMode','creationDate','status'].

Cause 5 — expected ListProvisioningTemplateVersions(maxResults=1) to return all 4 versions and no nextToken; actual 'maxResults=1 returned a page of 1 versions; the unpaged list holds 4'.

Cause 6 — reading a RESULTS row's 'offset' raises KeyError: 'offset'; expected rows (lineNumber, offset, response.ResourceArns) = [(1, <byte offset of line 1>, {'device': <thingArn>})] and ERRORS rows (lineNumber, offset, response, errorMessage) = [(2, <byte offset of line 2>, None, '...Cannot resolve reference value: {Ref=SerialId}...')].

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: CreateJob(jobId, targets=[thingArn], targetSelection='SNAPSHOT', jobExecutionsRolloutConfig={'maximumPerMinute': 7}, abortConfig=..., timeoutConfig=..., jobExecutionsRetryConfig=...), then DescribeJob(jobId). Also CreateOTAUpdate(awsJobExecutionsRolloutConfig={'maximumPerMinute':7}, awsJobPresignedUrlConfig={'expiresInSec':900}) and DescribeJob(GetOTAUpdate(...)['awsIotJobId']).
3. Cause 2: CreateAuditSuppression(checkName='DEVICE_CERTIFICATE_EXPIRING_CHECK', resourceIdentifier=..., expirationDate=<t>, description=...); UpdateAuditSuppression with a later expirationDate and a new description; then DescribeAuditSuppression and ListAuditSuppressions.
4. Cause 3: CreateAuditSuppression(..., clientRequestToken=<token>, suppressIndefinitely=True) twice with the identical request.
5. Cause 4: register a certificate and call ListCertificates; enumerate the members of each item.
6. Cause 5: create a provisioning template and three more versions (4 total); call ListProvisioningTemplateVersions with no maxResults, then with maxResults=1, then with maxResults=1 and a forged nextToken.
7. Cause 6: StartThingRegistrationTask over an S3 file with one valid and one invalid line; fetch the RESULTS and ERRORS reports and read each row's 'offset'.
