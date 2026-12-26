Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.send-bulk-email-blocked-attachment-name-rejected-in-every-entry-result sesv2.send-bulk-email-stored-template-attachment-restricted-extension-rejected sesv2.send-bulk-email-template-attachment-extension-match-ignores-case-rejected sesv2.send-bulk-email-template-attachment-malformed-content-type-rejected sesv2.send-bulk-email-template-attachment-restricted-extension-rejected sesv2.send-email-blocked-attachment-name-rejected-ahead-of-a-missing-template sesv2.templated-send-with-attachments-rejected-while-its-template-is-deleted sesv2.send-bulk-email-click-tracking-enable-override-denied-by-condition-key sesv2.send-bulk-email-tracking-override-leaves-configuration-set-engagement-setting
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|SendBulkEmail|NotImplemented
Issue-Key: sesv2|SendEmail|NotImplemented
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2: SendEmail/SendBulkEmail refuse modelled request features with 501 NotImplemented — template attachments and ConfigurationOverrides (2 causes)

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendBulkEmail

## Description
This issue bundles 2 net-new causes; both must be closed before submitting. Both are partial-feature stubs inside operations that otherwise answer, so neither is covered by a whole-operation scaffold issue.

Cause 1 of 2: a send whose template content carries Attachments is refused 501 NotImplemented.
AWS: Smithy SendEmail / SendBulkEmail model attachments as part of the message content (Attachment structure: RawContent blob @required, FileName @required @length(0,255), ContentType @length(1,78), ContentDisposition/ContentTransferEncoding enums, ContentDescription, ContentId). The modelled errors are AccountSuspendedException(400), BadRequestException(400), LimitExceededException(400), MailFromDomainNotVerifiedException(400), MessageRejected(400), NotFoundException(404), SendingPausedException(400), TooManyRequestsException(429) - there is no NotImplemented error and no 501 in the service's error set. Recorded behavior: a send carrying a legal attachment is accepted (200, MessageId minted); a send carrying an attachment whose FileName has a blocked/restricted extension (extension matching is case-insensitive) or a malformed ContentType is refused with a 400 BadRequestException naming the offending attachment - and for SendBulkEmail that refusal appears in the per-entry slot, not as a top-level fault. AWS also evaluates the attachment check ahead of template resolution, so a blocked attachment name is refused even when the named template does not exist.
Emulator: every such request is refused HTTP 501 with code NotImplemented and the message 'operation SendBulkEmail with template attachments is scaffolded but not implemented in this emulator' (and the SendEmail twin 'operation SendEmail with template attachments is scaffolded but not implemented in this emulator'). No attachment-bearing send can succeed or be correctly refused.
Why: a client that attaches a file gets a status (501) and an error code (NotImplemented) that are not in SES's contract at all - no retry classifier, error handler or SDK error shape matches it - and the attachment validation rules (restricted extension, case-insensitive match, malformed content type, ordering ahead of template lookup) can never be exercised.
Fix: the SendEmail and SendBulkEmail handlers' content path - implement attachment handling and its validation instead of the scaffold short-circuit.
Traces: sesv2.send-bulk-email-blocked-attachment-name-rejected-in-every-entry-result, sesv2.send-bulk-email-stored-template-attachment-restricted-extension-rejected, sesv2.send-bulk-email-template-attachment-extension-match-ignores-case-rejected, sesv2.send-bulk-email-template-attachment-malformed-content-type-rejected, sesv2.send-bulk-email-template-attachment-restricted-extension-rejected, sesv2.send-email-blocked-attachment-name-rejected-ahead-of-a-missing-template, sesv2.templated-send-with-attachments-rejected-while-its-template-is-deleted.

Cause 2 of 2: SendBulkEmail with ConfigurationOverrides is refused 501 NotImplemented.
AWS: Smithy SendBulkEmail input member ConfigurationOverrides -> ConfigurationOverrides {Tracking -> TrackingConfigurationOverrides}, documented as overriding the open/click tracking settings for the messages in that request only, leaving the configuration set's own engagement setting unchanged. Recorded behavior: the request is accepted (200 with per-entry results) when the caller is authorized, is refused with the service's own authorization error when a condition key denies the override, and the configuration set's engagement/tracking setting is unchanged afterwards. Again, 501/NotImplemented is not in SendBulkEmail's modelled error set.
Emulator: any SendBulkEmail carrying ConfigurationOverrides is refused HTTP 501, code NotImplemented, message 'operation SendBulkEmail with ConfigurationOverrides is scaffolded but not implemented in this emulator'.
Why: per-request tracking overrides are unusable, and the authorization behavior around them (condition-key denial) cannot be observed; clients see an off-contract status/code.
Fix: the SendBulkEmail handler - honour ConfigurationOverrides.Tracking for the request scope (and apply the authorization check to it) instead of refusing the member.
Traces: sesv2.send-bulk-email-click-tracking-enable-override-denied-by-condition-key, sesv2.send-bulk-email-tracking-override-leaves-configuration-set-engagement-setting.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 - five SendBulkEmail checks and two SendEmail checks all error with:
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SendBulkEmail operation: operation SendBulkEmail with template attachments is scaffolded but not implemented in this emulator
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SendEmail operation: operation SendEmail with template attachments is scaffolded but not implemented in this emulator
Expected per the recordings: HTTP 200 for a legal attachment, HTTP 400 BadRequestException (or a per-entry INVALID_PARAMETER slot for SendBulkEmail) naming the offending attachment for a restricted extension / malformed content type. Status 501 and code 'NotImplemented' are not in the operation's modelled error set.

Cause 2 - two SendBulkEmail checks error with:
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SendBulkEmail operation: operation SendBulkEmail with ConfigurationOverrides is scaffolded but not implemented in this emulator
Expected: 200 with BulkEmailEntryResults (or the service's authorization refusal when a condition key denies the override), and the configuration set's engagement setting unchanged afterwards.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the check ids in trace_ids.
2. Cause 1: from a verified sender, call SendEmail (and SendBulkEmail) with template content carrying an Attachment {FileName: 'notes.txt', ContentType: 'text/plain', RawContent: <bytes>}; expect 200 with a MessageId. Then repeat with FileName using a restricted extension (and the same extension in upper case) and with a malformed ContentType; expect HTTP 400 BadRequestException naming the attachment - for SendBulkEmail in the entry's own result slot. None of these may answer 501/NotImplemented.
3. Cause 2: call SendBulkEmail with ConfigurationOverrides={'Tracking': {...}}; expect 200 with per-entry results and the configuration set's tracking/engagement setting unchanged on GetConfigurationSet - not 501 NotImplemented.
