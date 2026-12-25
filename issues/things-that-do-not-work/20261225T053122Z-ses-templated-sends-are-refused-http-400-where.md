Issue-Source: trace-sweep-divergence
Issue-Trace: ses-send-templated-email-template-data-over-limit-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ses-send-templated-email-template-data-over-limit-rejected ses-send-bulk-templated-email-replacement-data-over-limit-rejected
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses|SendTemplatedEmail|2xx->4xx|$.SendTemplatedEmailResponse
Issue-Key: ses|SendTemplatedEmail|2xx->4xx|status
Issue-Key: ses|SendBulkTemplatedEmail|2xx->4xx|$.SendBulkTemplatedEmailResponse
Issue-Key: ses|SendBulkTemplatedEmail|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: e2a94c5b042b6dfddf3b18a8159883cc1c5a9a45

# ses: templated sends are refused HTTP 400 where AWS accepts them and returns a MessageId (2 causes)

> _Note: this issue was identified against the code base at commit `e2a94c5b042b6dfddf3b18a8159883cc1c5a9a45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendTemplatedEmail

## Description
Two causes, both in this service's templated-send path: a send whose template replacement data is WITHIN the modeled bound is refused with HTTP 400 instead of being accepted. Both fixtures first exercise the over-limit refusal (which the emulator gets right — those steps pass) and then the accepted send that follows it; it is only the accepted send that diverges, so the gate on the replacement-data member is refusing at or below the inclusive maximum rather than above it.

Cause 1 of 2 — SendTemplatedEmail (fixture ses-send-templated-email-template-data-over-limit-rejected, step task#3).
AWS: Smithy: SendTemplatedEmail.TemplateData targets com.amazonaws.ses#TemplateData with @length {min: 0, max: 262144}; the operation's only modeled refusals (AccountSendingPausedException, ConfigurationSetDoesNotExistException, ConfigurationSetSendingPausedException, MailFromDomainNotVerifiedException, MessageRejected, TemplateDoesNotExistException) all describe ACCOUNT state, not the size of the replacement data. A send whose TemplateData length is inside 0..=262144, from a verified identity naming an existing template, is ACCEPTED: HTTP 200 with SendTemplatedEmailResponse/SendTemplatedEmailResult/MessageId and ResponseMetadata/RequestId. Only data past the maximum is refused.
Emulator: answers HTTP 400 and no SendTemplatedEmailResponse body at all ($.SendTemplatedEmailResponse missing) for the send the recording shows AWS accepting with 200.
Why: a client that stays inside the published 262144-byte TemplateData limit — in particular one that sizes its personalisation payload exactly to that limit after having a larger one rejected — gets a hard 400 for a request AWS accepts, so it can never send and has no MessageId to correlate a Rendering Failure notification with. The boundary value is precisely what a client probes after the over-limit rejection it already handled.
Hypothesis: the length gate on TemplateData treats the modeled maximum as exclusive (rejects len == 262144, i.e. `>=` where AWS uses `>`), or measures the value in a unit other than the bytes the constraint counts; the replay detail carries only the status, not the refusal's error code, so the exact predicate is not visible from the wire.
Fix: the request-validation stage for SendTemplatedEmail (the centralized deserialize -> validate walk that enforces the TemplateData @length constraint for services/service-com-amazonaws-ses-simpleemailservice/src/ops/send_templated_email.rs), not the handler body — the handler itself performs no size check and must stay on the accepting path for an in-bound payload.
Traces: ses-send-templated-email-template-data-over-limit-rejected#task#3.

Cause 2 of 2 — SendBulkTemplatedEmail (fixture ses-send-bulk-templated-email-replacement-data-over-limit-rejected, step task#3).
AWS: Smithy: SendBulkTemplatedEmail.DefaultTemplateData @length {min: 0, max: 262144} and BulkEmailDestination.ReplacementTemplateData (target TemplateData) @length {min: 0, max: 262144}. A bulk call whose replacement data is inside that bound is ACCEPTED: HTTP 200 with SendBulkTemplatedEmailResponse/SendBulkTemplatedEmailResult/Status, one BulkEmailDestinationStatus member per destination carrying Status 'Success' and that destination's MessageId, plus ResponseMetadata/RequestId. A per-destination defect is reported INSIDE a 200 as that destination's status, never as a 400 for the whole call.
Emulator: answers HTTP 400 with no SendBulkTemplatedEmailResponse body ($.SendBulkTemplatedEmailResponse missing) for the bulk call the recording shows AWS accepting with 200 and Status/member/Status 'Success'.
Why: the whole bulk call fails for every destination, including ones whose replacement data AWS accepts, so a client loses the per-destination Status/MessageId reporting the operation exists to give and cannot tell which recipients were accepted.
Fix: the request-validation stage for SendBulkTemplatedEmail (the TemplateData @length enforcement in front of services/service-com-amazonaws-ses-simpleemailservice/src/ops/send_bulk_templated_email.rs); where the data is a per-destination fault it belongs in that destination's status entry, which the handler already models (BulkEmailStatus InvalidParameterValue, 'The template data is invalid'), not in a call-wide 400.
Traces: ses-send-bulk-templated-email-replacement-data-over-limit-rejected#task#3.

No open issue covers either cause; the open SES/SESv2 templated-email issues (20261026T094653Z-ses-a-cloudformation-stack-declaring-aws-ses-template.md, 20261027T161051Z-sesv2-sns-sqs-sesv2-sendemail-with-content-template-is-refused-501.md) are about AWS::SES::Template stack creation and a SESv2 501, not about an in-bound replacement-data payload being refused.

## Evidence
Replay of trace set simparity-wire-aws-v1 (42 fixtures, 339 steps):

Cause 1 — fixture ses-send-templated-email-template-data-over-limit-rejected, step task#3, operation SendTemplatedEmail, verdict mismatch:
  status: expected 200, got 400
  $.SendTemplatedEmailResponse: missing (expected {'SendTemplatedEmailResult': {'MessageId': '<shaped-not-asserted>'}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None)
  divergence_key: service=ses|SendTemplatedEmail|status=200->400|keys=$.SendTemplatedEmailResponse,status

Cause 2 — fixture ses-send-bulk-templated-email-replacement-data-over-limit-rejected, step task#3, operation SendBulkTemplatedEmail, verdict mismatch:
  status: expected 200, got 400
  $.SendBulkTemplatedEmailResponse: missing (expected {'SendBulkTemplatedEmailResult': {'Status': {'member': {'MessageId': '<shaped-not-asserted>', 'Status': 'Success'}}}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None)
  divergence_key: service=ses|SendBulkTemplatedEmail|status=200->400|keys=$.SendBulkTemplatedEmailResponse,status

Model evidence (services/service-com-amazonaws-ses-simpleemailservice/smithy-model/com-amazonaws-ses-simpleemailservice.json): TemplateData is a string with @length {min:0,max:262144}; SendTemplatedEmail.TemplateData, SendBulkTemplatedEmail.DefaultTemplateData and BulkEmailDestination.ReplacementTemplateData all target it. Neither operation models any error for an over-long payload, and both model a required success output (MessageId / Status).

The over-limit steps of both fixtures PASS, so the refusal itself is implemented; only the accepted send that follows diverges.

## Steps to Reproduce
1. Replay fixture ses-send-templated-email-template-data-over-limit-rejected against the emulator and stop at step task#3: after the over-limit TemplateData send is refused, the fixture issues a SendTemplatedEmail whose TemplateData is inside the modeled 0..=262144 bound, from the verified identity and the template the earlier steps created. Expected HTTP 200 with SendTemplatedEmailResponse/SendTemplatedEmailResult/MessageId; the emulator answers HTTP 400 with no SendTemplatedEmailResponse.
2. Replay fixture ses-send-bulk-templated-email-replacement-data-over-limit-rejected and stop at step task#3: the bulk call whose DefaultTemplateData/ReplacementTemplateData are inside the same bound. Expected HTTP 200 with a Status list whose member carries Status 'Success' and a MessageId; the emulator answers HTTP 400 with no SendBulkTemplatedEmailResponse.
3. Both are reproduced by sending a templated email whose replacement data sits exactly at the 262144-byte maximum.
