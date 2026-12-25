Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-send-bulk-email-all-entries-refused-answers-ahead-of-request-lookups
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-send-bulk-email-all-entries-refused-answers-ahead-of-request-lookups
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|SendBulkEmail|4xx->4xx|$.message
Issue-Key: sesv2|SendBulkEmail|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: f3e2f0540df10683604f224077fa9e3aedaced9e

# sesv2: SendBulkEmail ignores FromEmailAddressIdentityArn alignment and refuses with an unverified-identity MessageRejected instead

> _Note: this issue was identified against the code base at commit `f3e2f0540df10683604f224077fa9e3aedaced9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendBulkEmail

## Description
Cause 1 of 1: SendBulkEmail does not perform the sending-authorization alignment check between FromEmailAddress and FromEmailAddressIdentityArn. When a request supplies both, the emulator never compares them; it instead treats the ARN itself as the sender identity and runs it through the ordinary "is this address verified" check, so the caller gets the wrong error class and a message that names an ARN where AWS names the misaligned pair.

AWS: Smithy model services/service-com-amazonaws-sesv2-simpleemailservice-v2 — SendBulkEmail (POST /v2/email/outbound-bulk-emails, success code 200) models the errors AccountSuspendedException, BadRequestException, LimitExceededException, MailFromDomainNotVerifiedException, MessageRejected, NotFoundException (404), SendingPausedException and TooManyRequestsException (429). SendBulkEmailRequest.FromEmailAddressIdentityArn is documented as "used only for sending authorization... the ARN of the identity that is associated with the sending authorization policy that permits you to use the email address specified in the FromEmailAddress parameter", i.e. the ARN authorises the FromEmailAddress and the two must designate the same identity. Where the sending address does not fall under the identity named by the ARN, the recorded response is HTTP 400 whose message reads: The address '<FromEmailAddress>' does not align with the given ARN '<FromEmailAddressIdentityArn>'. Fixed text of that message: "The address '", "' does not align with the given ARN '", "'." — the two quoted variable parts are taken straight from the request: the first is the request's FromEmailAddress, the second its FromEmailAddressIdentityArn. The recorded x-amzn-errortype was not asserted by the fixture, so the error code this class carries is not pinned by the recording; the status (400) and the message are.

Emulator: replay of the step returns HTTP 400 — the status matches — but with x-amzn-errortype: MessageRejected and the message "Email address is not verified. The following identities failed the check in region US-WEST-2: <the FromEmailAddressIdentityArn value>". That is the emulator's generic unverified-sender message, and the identity it lists is the ARN from FromEmailAddressIdentityArn rather than any email address, which shows the ARN is being fed into the verification lookup instead of being compared against FromEmailAddress. No alignment comparison happens at all: a request whose address and ARN DO align but whose address is unverified, and one whose address and ARN do not align, are collapsed into the same refusal.

Why: a client exercising cross-account sending authorization cannot tell the two failures apart. On AWS, "does not align with the given ARN" tells the caller to fix the ARN/address pairing in its own request, while MessageRejected/"Email address is not verified" tells it to go verify an identity — opposite remediations. Code that branches on the error type or greps the message takes the wrong branch, and retry logic that treats MessageRejected as a terminal verification problem will abandon a request that is in fact only misconfigured. Worse, the message leaks an ARN into a field that AWS populates with email identities, so a client parsing the failed-identities list gets a value of the wrong shape.

Fix: the SendBulkEmail handler's request validation, in the sesv2 service crate — the sending-authorization leg that resolves FromEmailAddress together with FromEmailAddressIdentityArn. The alignment comparison must run BEFORE the sender-verification lookup, and when it fails it must emit the 400 "The address '...' does not align with the given ARN '...'" refusal built from the request's own FromEmailAddress and FromEmailAddressIdentityArn, not the verification error. The verification lookup must also be keyed on the email address, never on the ARN string. Note that two open sesv2 issues touch neighbouring SendBulkEmail ground — 20261217T091532Z-sesv2-sendemail-sendbulkemail-refuse-modelled-request-features-with.md (501 on ConfigurationOverrides/template attachments) and 20261217T070027Z-cloudwatch-sesv2-the-account-wide-aws-ses-send.md — but neither covers the FromEmailAddressIdentityArn alignment check, so this is net-new.

Traces: sesv2-send-bulk-email-all-entries-refused-answers-ahead-of-request-lookups#task#5 (the only member of this cluster).

## Evidence
Fixture sesv2-send-bulk-email-all-entries-refused-answers-ahead-of-request-lookups, step task#5, operation SendBulkEmail (service sesv2), verdict mismatch, cluster size 1.

Status: expected 400, got 400 (agrees).

$.message — value_mismatch:
  expected: "The address '<FromEmailAddress>' does not align with the given ARN '<FromEmailAddressIdentityArn>'."
            (recorded instance: "The address 'sim2real-probe-sesv2-allref-d52d3c97@example.com' does not align with the given ARN 'arn:aws:ses:us-west-2:000000000000:identity/sim2real-probe-sesv2-noid-0f754c00.example.com'.")
  actual:   "Email address is not verified. The following identities failed the check in region US-WEST-2: <FromEmailAddressIdentityArn>"
            (recorded instance lists arn:aws:ses:us-west-2:000000000000:identity/sim2real-probe-sesv2-noid-0f754c00.example.com)

$headers.x-amzn-errortype — shape_mismatch: expected <shaped-not-asserted>, got 'MessageRejected'.

The addresses, ARNs and the probe suffixes above are this recording's values filling the message template; the requirement is the fixed text plus the request's own FromEmailAddress and FromEmailAddressIdentityArn. Model citation: SendBulkEmail errors include BadRequestException and MessageRejected (both httpError 400); SendBulkEmailRequest.FromEmailAddressIdentityArn documented as the sending-authorization ARN that must authorise FromEmailAddress.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture sesv2-send-bulk-email-all-entries-refused-answers-ahead-of-request-lookups and stop at step task#5.
3. That step calls SendBulkEmail (POST /v2/email/outbound-bulk-emails) with a FromEmailAddress and a FromEmailAddressIdentityArn that name different identities (the ARN's identity does not authorise the address), plus BulkEmailEntries whose entries are all destined to be refused.
4. Observe the response: HTTP 400 with x-amzn-errortype: MessageRejected and body message "Email address is not verified. The following identities failed the check in region US-WEST-2: <the ARN>".
5. Expected: HTTP 400 whose message is "The address '<FromEmailAddress>' does not align with the given ARN '<FromEmailAddressIdentityArn>'.", with the two values taken from the request — the alignment check running before, and instead of, the sender-verification lookup.
6. Re-replay that same fixture/step to confirm a fix.
