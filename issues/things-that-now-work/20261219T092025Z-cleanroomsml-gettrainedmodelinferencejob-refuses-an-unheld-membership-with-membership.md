Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.cancel-inference-job-unknown-arn-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.cancel-inference-job-unknown-arn-rejected|run#22|AssertionError|assert got == no_membership, f"reading a job under a membership never joined returned {got!r}"
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: 87ab17be47fe6ed23a58abdbb731c1e56cf5f554

# cleanroomsml GetTrainedModelInferenceJob refuses an unheld membership with "Membership <id> does not exist." instead of AWS's "Membership: <id> not found."

> _Note: this issue was identified against the code base at commit `87ab17be47fe6ed23a58abdbb731c1e56cf5f554`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrainedModelInferenceJob

## Description
Cause 1 of 1: the membership-scope not-found message of GetTrainedModelInferenceJob is emulator-authored. When the request's membershipIdentifier path label is a well-formed UUID naming a membership the caller does not hold (so the lookup must stop at the membership, before any job lookup), the emulator refuses with the right status and error code but with its own wording: it omits the colon after the resource kind and ends in " does not exist." where AWS ends in " not found.". Failing check: cleanroomsml.cancel-inference-job-unknown-arn-rejected.

AWS: GetTrainedModelInferenceJob is GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}; both labels are required @httpLabel (membershipIdentifier -> UUID, length 36/36, pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) and the operation models ResourceNotFoundException with httpError 404 alongside AccessDeniedException(403), ThrottlingException(429), ValidationException(400) — Smithy: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model/com-amazonaws-cleanroomsml-awsstarkcontrolservice.json, GetTrainedModelInferenceJob errors + http binding. The model does not state message text, so the wording is recorded behavior only: the recording shows 404 / ResourceNotFoundException with message "Membership: <membershipIdentifier> not found." FIXED text of that template: the resource-kind prefix "Membership: " (kind, colon, single space), the clause " not found" and the terminating ".". VARIABLE part: the membership identifier, echoed verbatim from the request's membershipIdentifier path label (a per-run uuid — never a literal to reproduce). This refusal is scope-first: it names the membership and not the job ARN, which is how a caller tells "you do not hold this membership" from the job-level refusals of the same operation.

Emulator: the same GET answers 404 with code ResourceNotFoundException (status and code are correct and not at issue) and message "Membership <membershipIdentifier> does not exist." — no colon after "Membership", and " not found." replaced by " does not exist.". Replay detail: AssertionError: reading a job under a membership never joined returned ('ResourceNotFoundException', 'Membership 84e077c4-2958-4355-bb2d-f4f80eedebfe does not exist.'), expected ('ResourceNotFoundException', 'Membership: <that uuid> not found.'). The emulator appears to route the unknown-membership case through the generic "<kind> <id> does not exist." builder used for job-level Cancel refusals instead of the membership-scope " not found." builder.

Why: the error message is part of the contract a client sees. A caller that matches, logs or surfaces AWS's text — in particular one that keys on the "<kind>: " prefix to extract the resource kind and identifier out of a refusal, or distinguishes the scope-level " not found." refusal from the job-level " does not exist." / " not found in collaboration <id>." refusals of the same operation — parses nothing and cannot classify the failure. Message assertions in client suites then fail for reasons unrelated to the behavior under test.

Fix: the GetTrainedModelInferenceJob handler's membership-resolution path in the cleanroomsml crate, and the shared resource-not-found message builder it calls for a membership that is absent from emulator state: it must emit "Membership: <membershipIdentifier> not found." with the identifier taken from the request path label, rather than the generic "<kind> <id> does not exist." form. ListTrainedModelInferenceJobs performs the same membership resolution one line later in the check and was never reached, so it is likely to share the builder — verify it emits the same message. Related open issue, same operation but a DIFFERENT cause (the job-level refusal under a membership the caller DOES hold, " does not exist." vs " not found in collaboration <id>."): 20261208T223452Z-cleanroomsml-gettrainedmodelinferencejob-answers-a-membership-scoped-unknown-job.md — that issue does not cover this membership-scope message, and the check now progresses past its assertion to fail here.

Traces: cleanroomsml.cancel-inference-job-unknown-arn-rejected (the check creates a collaboration and membership, confirms the membership lists no inference jobs, cancels and then reads an unknown job ARN under that held membership, and finally reads a job under a fresh uuid membership the caller never joined — that last read is where the message diverges).

## Evidence
Failing check: cleanroomsml.cancel-inference-job-unknown-arn-rejected (verdict: mismatch), at check_cleanroomsml_cancel_inference_job_unknown_arn_rejected.py line 112.

Request: GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn} where membershipIdentifier is a freshly generated uuid naming no membership of the caller, and the ARN is arn:aws:cleanrooms-ml:<region>:<account>:membership/<that uuid>/trained-model-inference-job/<random uuid>.

Expected (AWS, recorded): HTTP 404, code ResourceNotFoundException, message "Membership: <the requested membershipIdentifier> not found."
Actual (emulator): HTTP 404, code ResourceNotFoundException, message "Membership <the requested membershipIdentifier> does not exist."

Verbatim replay line: AssertionError: reading a job under a membership never joined returned ('ResourceNotFoundException', 'Membership 84e077c4-2958-4355-bb2d-f4f80eedebfe does not exist.')

Fixed vs variable: fixed — "Membership: " (with the colon and one space), " not found", trailing "."; variable — the membership identifier, echoed from the request's membershipIdentifier path label. The uuid 84e077c4-2958-4355-bb2d-f4f80eedebfe in the quoted string is a per-run value, not a literal to reproduce. Status (404) and error code (ResourceNotFoundException) already match and are not part of the divergence.

Smithy citation: GetTrainedModelInferenceJob http = GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}, both labels required; errors = AccessDeniedException(403), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400). ResourceNotFoundException's message text is not modeled (recorded behavior only). Note ListTrainedModelInferenceJobs models only AccessDeniedException/ThrottlingException/ValidationException yet the recording refuses an unheld membership there with ResourceNotFoundException too; the check did not reach that call, so it is not asserted here.

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite (simparity-behavioral-aws-v1).
2. Replay check cleanroomsml.cancel-inference-job-unknown-arn-rejected, or reproduce by hand:
   a. cleanrooms CreateCollaboration (members=[], creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS], creatorDisplayName=owner, queryLogStatus=DISABLED), then CreateMembership on it.
   b. Generate a fresh uuid U that names no membership of the caller.
   c. cleanroomsml GetTrainedModelInferenceJob(membershipIdentifier=U, trainedModelInferenceJobArn=arn:aws:cleanrooms-ml:<region>:<account>:membership/U/trained-model-inference-job/<fresh uuid>).
3. Observe the 404 body message: "Membership <U> does not exist."
4. Expected: message = "Membership: <U> not found."
5. Also check cleanroomsml ListTrainedModelInferenceJobs(membershipIdentifier=U): it must be refused with the same ResourceNotFoundException message "Membership: <U> not found." (the check asserts this immediately after step 3 and never reached it).
