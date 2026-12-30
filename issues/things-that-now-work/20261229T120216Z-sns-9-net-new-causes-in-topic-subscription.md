Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.archive-policy-with-a-key-beside-message-retention-period-rejected sns.create-topic-with-a-delivery-policy-over-3600-seconds-of-retries-rejected-and-creates-nothing sns.topic-delivery-policy-retry-time-over-3600-seconds-rejected-while-3600-is-stored sns.topic-delivery-policy-header-content-type-outside-the-topic-level-pair-rejected sns.topic-delivery-policy-min-delay-above-max-delay-rejected sns.topic-delivery-policy-phase-retries-beyond-num-retries-rejected sns.email-subscription-with-raw-message-delivery-rejected sns.subscribe-email-with-a-malformed-address-rejected-and-creates-nothing sns.subscribe-sms-to-a-number-outside-e164-rejected-and-creates-nothing sns.filter-policy-one-byte-over-256-kib-rejected-and-the-stored-policy-kept sns.subscribe-with-a-filter-policy-over-256-kib-rejected-and-creates-no-subscription sns.endpoint-custom-user-data-over-the-size-limit-rejected sns.delete-endpoint-malformed-arn-rejected
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.archive-policy-with-a-key-beside-message-retention-period-rejected|_refusal#10|AssertionError|raise AssertionError(f"the request was expected to be refused, yet it returned {out!r}")
Issue-Key: sns.create-topic-with-a-delivery-policy-over-3600-seconds-of-retries-rejected-and-creates-nothing|_refusal#7|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: sns.topic-delivery-policy-retry-time-over-3600-seconds-rejected-while-3600-is-stored|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: sns.topic-delivery-policy-header-content-type-outside-the-topic-level-pair-rejected|_rejection#6|AssertionError|raise AssertionError(f"the topic accepted a request policy it must refuse: {result!r}")
Issue-Key: sns.topic-delivery-policy-min-delay-above-max-delay-rejected|run#9|AssertionError|assert (code, message) == (
Issue-Key: sns.topic-delivery-policy-phase-retries-beyond-num-retries-rejected|run#9|AssertionError|assert got == ("InvalidParameter",
Issue-Key: sns.email-subscription-with-raw-message-delivery-rejected|_refusal#4|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: sns.subscribe-email-with-a-malformed-address-rejected-and-creates-nothing|run#6|AssertionError|assert got == expected, f"Subscribe email {_MALFORMED!r} answered {got!r}, expected {expected!r}"
Issue-Key: sns.subscribe-sms-to-a-number-outside-e164-rejected-and-creates-nothing|run#6|AssertionError|assert got == expected, f"Subscribe sms {_NOT_E164!r} answered {got!r}, expected {expected!r}"
Issue-Key: sns|SetSubscriptionAttributes|InvalidParameter
Issue-Key: sns.subscribe-with-a-filter-policy-over-256-kib-rejected-and-creates-no-subscription|run#11|AssertionError|assert got == want, f"a {_MAX_BYTES + 1}-byte FilterPolicy: expected {want!r}, got {got!r}"
Issue-Key: sns|SetEndpointAttributes|InvalidParameter
Issue-Key: sns.delete-endpoint-malformed-arn-rejected|_error#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# sns: 9 net-new causes in topic/subscription/endpoint attribute validation — accepted invalid policies, wrong limits and emulator-authored refusal messages

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetTopicAttributes

## Description
Nine net-new causes. Smithy (com.amazonaws.sns) models InvalidParameterException with awsQueryError code `InvalidParameter` and HTTP 400 on CreateTopic, SetTopicAttributes, Subscribe, SetSubscriptionAttributes, SetEndpointAttributes and DeleteEndpoint; the divergences below are the message text or the missing refusal, not the code.

Cause 1 of 9: an ArchivePolicy holding a key beside MessageRetentionPeriod is accepted.
AWS: MessageRetentionPeriod is the ArchivePolicy's only member; SetTopicAttributes refuses a policy carrying a second key with InvalidParameter and the message `Invalid parameter: ArchivePolicy: JSON contains invalid field` (all fixed text), leaving the stored policy unchanged.
Emulator: HTTP 200, the write is accepted.
Why: an unknown archive field is silently honoured, so a caller believes a retention/replay setting took effect that AWS would have rejected.
Fix: the ArchivePolicy validator in SetTopicAttributes.
Traces: sns.archive-policy-with-a-key-beside-message-retention-period-rejected.

Cause 2 of 9: a DeliveryPolicy whose retries total more than 3600 seconds is accepted, at CreateTopic and at SetTopicAttributes.
AWS: an http.defaultHealthyRetryPolicy whose phases multiply out past one hour (e.g. 31 retries of 120 s, or 37 of 100 s) is refused InvalidParameter. From CreateTopic the message is `Invalid parameter: Attributes Reason: DeliveryPolicy: http.defaultHealthyRetryPolicy: Total policy retry time cannot be greater than 3600 seconds` and NO topic is created (GetTopicAttributes then answers NotFound/'Topic does not exist'); from SetTopicAttributes it is `Invalid parameter: DeliveryPolicy: http.defaultHealthyRetryPolicy: Total policy retry time cannot be greater than 3600 seconds` and the stored policy is kept. The fixed text is the whole sentence including the 3600-second limit; only the attribute framing differs between the two entry points.
Emulator: both calls answer 200 — CreateTopic mints the topic and SetTopicAttributes stores the policy.
Why: a retry policy AWS refuses is stored and reported back, so a caller's delivery configuration diverges from anything AWS would run.
Fix: the DeliveryPolicy retry-budget validation shared by the CreateTopic attribute path and SetTopicAttributes.
Traces: sns.create-topic-with-a-delivery-policy-over-3600-seconds-of-retries-rejected-and-creates-nothing, sns.topic-delivery-policy-retry-time-over-3600-seconds-rejected-while-3600-is-stored.

Cause 3 of 9: a topic-level defaultRequestPolicy.headerContentType outside {application/json, text/plain} is accepted.
AWS: SetTopicAttributes refuses `text/html` with InvalidParameter and the message `Invalid parameter: DeliveryPolicy: http.defaultRequestPolicy: Content-Type set at the Topic DeliveryPolicy level can only be application/json or text/plain.` (all fixed text), keeping the stored value.
Emulator: HTTP 200, the value is stored.
Why: HTTP/S deliveries would be sent with a content type AWS never allows at topic level, and the caller is told the setting took.
Fix: the defaultRequestPolicy validation in the topic DeliveryPolicy validator.
Traces: sns.topic-delivery-policy-header-content-type-outside-the-topic-level-pair-rejected.

Cause 4 of 9: two DeliveryPolicy refusal messages are re-worded.
AWS: minDelayTarget above maxDelayTarget is refused with `Invalid parameter: DeliveryPolicy: http.defaultHealthyRetryPolicy.maxDelayTarget must be greater than or equal to minDelayTarget`; phase retries adding up past numRetries are refused with `Invalid parameter: DeliveryPolicy: http.defaultHealthyRetryPolicy.numRetries must be greater than or equal to total of numMinDelayRetries, numNoDelayRetries and numMaxDelayRetries`. Both sentences are entirely fixed text — AWS states the constraint from the side of the member that must be the larger one.
Emulator: the correct code and refusal, but the emulator's own phrasing: `...minDelayTarget must be less than or equal to http.defaultHealthyRetryPolicy.maxDelayTarget` and `...numNoDelayRetries, numMinDelayRetries and numMaxDelayRetries together must be less than or equal to http.defaultHealthyRetryPolicy.numRetries`.
Why: the message is a requirement; a client matching SNS's text (or showing it to a user) sees a sentence AWS never emits.
Fix: the message strings in the DeliveryPolicy retry-policy validator.
Traces: sns.topic-delivery-policy-min-delay-above-max-delay-rejected, sns.topic-delivery-policy-phase-retries-beyond-num-retries-rejected.

Cause 5 of 9: Subscribe accepts RawMessageDelivery on the email-family protocols.
AWS: Subscribe with Protocol 'email' or 'email-json' and Attributes {'RawMessageDelivery': 'true'|'false'} is refused InvalidParameter with `Invalid parameter: Attributes Reason: Delivery protocol [<protocol>] does not support raw message delivery.` — fixed text apart from the protocol name taken from the request — and no subscription is created.
Emulator: the subscribe succeeds and returns a SubscriptionArn.
Why: a subscription AWS refuses exists in the emulator, with an attribute the protocol cannot honour; a template or script validated here fails in AWS.
Fix: the protocol/attribute compatibility check in the Subscribe handler.
Traces: sns.email-subscription-with-raw-message-delivery-rejected.

Cause 6 of 9: Subscribe's endpoint-format refusals name the generic Endpoint parameter instead of AWS's per-protocol message.
AWS: a malformed email address is refused `Invalid parameter: Email address`; an SMS endpoint outside E.164 is refused `Invalid SMS endpoint: <endpoint>` (the endpoint value comes from the request, the rest is fixed). Both under code InvalidParameter, and neither creates a subscription.
Emulator: both answer `Invalid parameter: Endpoint`.
Why: the message is a requirement and it is also the only thing that tells a caller WHICH endpoint rule it broke; a generic parameter name misattributes the fault.
Fix: the per-protocol endpoint validation in the Subscribe handler — emit the protocol's own message.
Traces: sns.subscribe-email-with-a-malformed-address-rejected-and-creates-nothing, sns.subscribe-sms-to-a-number-outside-e164-rejected-and-creates-nothing.

Cause 7 of 9: the FilterPolicy size limit is enforced as a 65536-byte cap on the whole Attributes map instead of 262144 bytes on the policy.
AWS: a FilterPolicy one byte over 256 KiB is refused InvalidParameter with `Invalid parameter: Attributes Reason: FilterPolicy: must be at most 262144 bytes long in UTF-8 encoding` — fixed text, with 262144 the modeled limit — on Subscribe and on SetSubscriptionAttributes, and the stored policy is kept.
Emulator: `Invalid parameter: Attributes - a subscription holds at most 65536 bytes of Attributes: <size>` — a different limit (65536), a different subject (the Attributes map rather than the FilterPolicy member) and emulator-authored wording. Policies between 64 KiB and 256 KiB that AWS accepts are therefore refused outright.
Why: legitimate large filter policies cannot be set at all, and the refusal a client does get names a limit AWS does not have.
Fix: the subscription-attribute size validation — cap FilterPolicy at 262144 bytes with AWS's message, and drop the 65536-byte whole-map cap.
Traces: sns.filter-policy-one-byte-over-256-kib-rejected-and-the-stored-policy-kept, sns.subscribe-with-a-filter-policy-over-256-kib-rejected-and-creates-no-subscription.

Cause 8 of 9: SetEndpointAttributes' CustomUserData limit is off by one and its message is re-worded.
AWS: CustomUserData may be up to 2048 bytes in UTF-8 (so 1024 'é' characters are accepted and read back); 2049 bytes is refused InvalidParameter with `Invalid parameter: Attributes Reason: Invalid value for attribute: CustomUserData: must be at most 2048 bytes long in UTF-8 encoding` (fixed text; the limit is the documented 2048), leaving the prior value in place.
Emulator: the legal 2048-byte value is itself refused, with `Invalid parameter: CustomUserData - at most 2047 bytes: 2048`.
Why: a value AWS stores is rejected, so an endpoint cannot carry the user data a client is entitled to; the message also names a limit (2047) that does not exist.
Fix: the CustomUserData length check in SetEndpointAttributes — compare UTF-8 bytes against 2048 inclusive and emit AWS's message.
Traces: sns.endpoint-custom-user-data-over-the-size-limit-rejected.

Cause 9 of 9: DeleteEndpoint accepts a platform-application ARN as an endpoint ARN.
AWS: DeleteEndpoint is refused InvalidParameter when EndpointArn is not an endpoint ARN; for a platform APPLICATION ARN (`app/<platform>/<name>`, one relative-portion segment short of an endpoint's `endpoint/<platform>/<name>/<id>`) the message is `Invalid parameter: EndpointArn Reason: Wrong number of slashes in relative portion of the ARN.` (all fixed text). The application and the endpoint both survive.
Emulator: HTTP 200 — the call is accepted. (The sibling case, a string that is not an ARN at all, is refused correctly.)
Why: a delete addressed at the wrong resource reports success; a client cannot tell that nothing was deleted, and an ARN-shape bug in its code goes unreported.
Fix: the EndpointArn shape validation in the DeleteEndpoint handler — check the relative-portion segment count, not just that the string is an ARN.
Traces: sns.delete-endpoint-malformed-arn-rejected.

## Evidence
Cause 1: SetTopicAttributes(ArchivePolicy={"MessageRetentionPeriod":"3","ReplayLimit":"1"}) returned HTTPStatusCode 200; expected ('InvalidParameter', 'Invalid parameter: ArchivePolicy: JSON contains invalid field').
Cause 2: CreateTopic with 31 retries of 120 s returned a TopicArn (200); SetTopicAttributes with 37 retries of 100 s returned 200. Both expected InvalidParameter with the 'Total policy retry time cannot be greater than 3600 seconds' sentence.
Cause 3: SetTopicAttributes with headerContentType 'text/html' returned 200.
Cause 4: got 'Invalid parameter: DeliveryPolicy: http.defaultHealthyRetryPolicy.minDelayTarget must be less than or equal to http.defaultHealthyRetryPolicy.maxDelayTarget' and 'Invalid parameter: DeliveryPolicy: http.defaultHealthyRetryPolicy.numNoDelayRetries, http.defaultHealthyRetryPolicy.numMinDelayRetries and http.defaultHealthyRetryPolicy.numMaxDelayRetries together must be less than or equal to http.defaultHealthyRetryPolicy.numRetries'.
Cause 5: Subscribe(Protocol='email', Attributes={'RawMessageDelivery':'true'}) returned SubscriptionArn 'arn:aws:sns:<region>:<account>:<topic>:<uuid>'.
Cause 6: got ('InvalidParameter', 'Invalid parameter: Endpoint') for both the malformed email and the non-E.164 SMS endpoint; expected 'Invalid parameter: Email address' and 'Invalid SMS endpoint: <endpoint>'.
Cause 7: got ('InvalidParameter', 'Invalid parameter: Attributes - a subscription holds at most 65536 bytes of Attributes: 262157'); expected ('InvalidParameter', 'Invalid parameter: Attributes Reason: FilterPolicy: must be at most 262144 bytes long in UTF-8 encoding').
Cause 8: SetEndpointAttributes with a 2048-byte CustomUserData raised InvalidParameter 'Invalid parameter: CustomUserData - at most 2047 bytes: 2048'; AWS accepts it and refuses only at 2049 bytes with 'Invalid parameter: Attributes Reason: Invalid value for attribute: CustomUserData: must be at most 2048 bytes long in UTF-8 encoding'.
Cause 9: DeleteEndpoint(EndpointArn=<platform application ARN>) returned 200; expected ('InvalidParameter', 'Invalid parameter: EndpointArn Reason: Wrong number of slashes in relative portion of the ARN.').

## Steps to Reproduce
Cause 1: on a FIFO topic, SetTopicAttributes ArchivePolicy='{"MessageRetentionPeriod":"3","ReplayLimit":"1"}'.
Cause 2: CreateTopic with DeliveryPolicy http.defaultHealthyRetryPolicy {minDelayTarget:120, maxDelayTarget:120, numRetries:31, numMinDelayRetries:31}; and SetTopicAttributes DeliveryPolicy with {100,100,37,37}.
Cause 3: SetTopicAttributes DeliveryPolicy with http.defaultRequestPolicy.headerContentType='text/html'.
Cause 4: SetTopicAttributes DeliveryPolicy with minDelayTarget 16 / maxDelayTarget 15; and with numRetries 6 but numNoDelay+numMinDelay+numMaxDelay = 7.
Cause 5: Subscribe(Protocol in ('email','email-json'), Endpoint=<mailbox>, Attributes={'RawMessageDelivery': 'true'|'false'}).
Cause 6: Subscribe(Protocol='email', Endpoint='not-a-mailbox') and Subscribe(Protocol='sms', Endpoint='not-a-number').
Cause 7: Subscribe with a 262145-byte FilterPolicy; SetSubscriptionAttributes with the same.
Cause 8: SetEndpointAttributes(CustomUserData = 1024 'é' characters = 2048 bytes) must be accepted; 683 '€' characters = 2049 bytes must be refused.
Cause 9: create a platform application and an endpoint, then DeleteEndpoint(EndpointArn=<the application's ARN>).
