Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver
Issue-Key: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver|run#33|AssertionError|assert refused == ("LimitExceededException", _OVER), f"a third topic on one chat gave {refused!r}"
Issue-Finder-Service: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: ac620ca9e3cd0994dce4c2df9898107d85231d05

# StartContactStreaming: third streaming endpoint on a chat is refused with the wrong LimitExceededException message

> _Note: this issue was identified against the code base at commit `ac620ca9e3cd0994dce4c2df9898107d85231d05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartContactStreaming

## Description
One root cause.

Cause 1 of 1: the per-contact streaming-endpoint limit refusal carries the wrong error message text.

AWS: a chat contact may stream to at most two SNS endpoints — one established by StartChatContact's ChatStreamingConfiguration and one by StartContactStreaming. A further StartContactStreaming on the same ContactId while two streams are live is refused. Smithy (com-amazonaws-connect-amazonconnectservice): StartContactStreaming errors include LimitExceededException, errorKind client, httpError 429; its shape documentation is the generic "The allowed limit for the resource has been exceeded." The runtime message AWS actually returns for this limit class is NOT that shape doc — recorded behavior shows Error.Code "LimitExceededException" with Error.Message exactly "The API has throttled due to throttling limit exceeded". That message is wholly fixed text: it has no variable parts taken from the request or from state (no instance id, contact id, endpoint ARN or numeric limit is interpolated).

Emulator: the emulator refuses the third StartContactStreaming with the correct code LimitExceededException, but serves Error.Message "The allowed limit for the resource has been exceeded." — the Smithy shape's documentation string, used verbatim as the runtime message. The replay records the refusal as ('LimitExceededException', 'The allowed limit for the resource has been exceeded.') where AWS records ('LimitExceededException', 'The API has throttled due to throttling limit exceeded'). The limit itself is enforced correctly (two streams deliver, the third is refused, and after StopContactStreaming a new StartContactStreaming succeeds), so only the message text diverges.

Why: a client that distinguishes a genuine per-contact streaming-endpoint limit from other LimitExceededException conditions by inspecting Error.Message — the usual way to tell them apart, since Connect reuses one error shape across many quota and throttling classes — sees text that never occurs on real AWS. Message-matching retry/branch logic, log-based alerting and assertions on the refusal reason all take the wrong branch or fail outright, even though the status and code are right. Because the emulator emits the shape's documentation rather than a runtime message, the same wrong text will appear for every LimitExceededException the service raises, so the divergence is not confined to this one operation.

Fix: the error construction for LimitExceededException in the connect service crate — the StartContactStreaming handler's per-contact streaming-endpoint limit check and, more generally, whatever builds the LimitExceededException payload must supply AWS's runtime message text instead of defaulting to the Smithy shape documentation. The code (LimitExceededException) and HTTP status (429) are already correct and must stay as they are.

Traces: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver.

## Evidence
Check: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver

Assertion that failed (line 247 of the check):
  assert refused == ("LimitExceededException", _OVER), f"a third topic on one chat gave {refused!r}"
where _OVER = "The API has throttled due to throttling limit exceeded"

AssertionError: a third topic on one chat gave ('LimitExceededException', 'The allowed limit for the resource has been exceeded.')

Expected (real AWS):
  HTTP 429
  Error.Code    = "LimitExceededException"
  Error.Message = "The API has throttled due to throttling limit exceeded"   (entirely fixed text)

Actual (emulator):
  Error.Code    = "LimitExceededException"            <- correct
  Error.Message = "The allowed limit for the resource has been exceeded."   <- wrong; this is the Smithy LimitExceededException shape documentation, not a runtime message

Model reference: smithy_query operation=StartContactStreaming on services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json -> errors include {"shape": "LimitExceededException", "errorKind": "client", "httpError": 429}; smithy_query doc shape=LimitExceededException -> "<p>The allowed limit for the resource has been exceeded.</p>" (shape documentation only, not the wire message AWS returns for this condition).

Everything else in the check up to this point passed: StartChatContact with ChatStreamingConfiguration returned a StreamingId and omitted ConnectionCredentials/Websocket, the participant token was correctly refused by SendMessage with AccessDeniedException, and the second StartContactStreaming returned a distinct StreamingId.

## Steps to Reproduce
1. Create an ACTIVE Connect instance (CONNECT_MANAGED) and a contact flow that parks the chat in the instance's BasicQueue so the contact stays open.
2. Create three SNS topics and allow connect.amazonaws.com to Publish to each.
3. StartChatContact with ChatStreamingConfiguration.StreamingEndpointArn = topic[0]; capture ContactId. This establishes streaming endpoint #1 and returns a StreamingId.
4. StartContactStreaming(InstanceId, ContactId, ChatStreamingConfiguration.StreamingEndpointArn = topic[1], ClientToken=<unique>). This succeeds and establishes endpoint #2.
5. StartContactStreaming(InstanceId, ContactId, ChatStreamingConfiguration.StreamingEndpointArn = topic[2], ClientToken=<unique>) while both streams are live.
6. Inspect the raised ClientError: Error.Code is "LimitExceededException" (correct) but Error.Message is "The allowed limit for the resource has been exceeded." instead of AWS's "The API has throttled due to throttling limit exceeded".

Replay the check directly with:
  connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver
