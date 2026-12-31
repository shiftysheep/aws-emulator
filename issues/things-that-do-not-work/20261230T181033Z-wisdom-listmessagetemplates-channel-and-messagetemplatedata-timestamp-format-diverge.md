Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-template-default-account-number-length
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-template-default-account-number-length qconnect-push-template-empty-image-icon-url
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|CreateMessageTemplate|2xx->2xx|$.messageTemplate.createdTime
Issue-Key: wisdom|CreateMessageTemplate|2xx->2xx|$.messageTemplate.lastModifiedTime
Issue-Key: wisdom|ListMessageTemplates|2xx->2xx|$.messageTemplateSummaries[*].channel
Issue-Related: 20261229T145751Z-wisdom-message-template-projections-report-a-wrong-content.md
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: da54ef8e685549e4bcf8ae1fa63bd540fccc99a3

# wisdom: ListMessageTemplates channel and MessageTemplateData timestamp format diverge in message-template responses

> _Note: this issue was identified against the code base at commit `da54ef8e685549e4bcf8ae1fa63bd540fccc99a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMessageTemplate

## Description
Two causes in the message-template response projection that the already-open projection issue does NOT cover. Both are HTTP 200 responses whose body diverges: one serializes the two @required timestamp members in the wrong JSON type, the other mis-derives the channel on the LIST projection. Severity HIGH is taken from Cause 1 (a wrong wire type for a modeled date-time member, which a strict Smithy deserializer rejects outright); Cause 2 on its own would be MEDIUM.

Cause 1 of 2: CreateMessageTemplate serializes createdTime and lastModifiedTime as a JSON number instead of a date-time string (fixture qconnect-template-default-account-number-length, step task#3).
  AWS: Smithy model (services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json) MessageTemplateData.createdTime and MessageTemplateData.lastModifiedTime are both @required, target Timestamp and carry @timestampFormat("date-time"). On this restJson1 service that member is therefore serialized as an RFC 3339 / ISO-8601 STRING (e.g. "2026-12-29T14:57:51.000Z"), not as an epoch number — the recording asserts the member's shape and the recorded response carries the string form. The instant itself is a clock value and is NOT the requirement here; the JSON type is.
  Emulator: HTTP 200 whose body carries createdTime and lastModifiedTime as bare JSON numbers (epoch seconds with a fractional part), so the response fails the shape assertion on both members.
  Why: a client deserializing MessageTemplateData against the model expects a date-time string for these @required members. A generated SDK with a strict date-time parser raises a deserialization error and the whole CreateMessageTemplate call fails even though the service returned 200; a lenient client silently parses the number in a different unit. Either way the created template's timestamps are unusable, and every caller of the create path is affected, not just this fixture.
  Fix: the message-template response serializer — emit Timestamp members bound with @timestampFormat("date-time") in RFC 3339 string form rather than falling back to the protocol's numeric epoch default. It belongs in the shared MessageTemplateData/ExtendedMessageTemplateData serializer, not in the CreateMessageTemplate handler, since every projection of the shape has the same two members.
  Traces: qconnect-template-default-account-number-length#task#3 (representative; the same response additionally diverges on $.messageTemplate.attributeTypes[0] and $.messageTemplate.messageTemplateContentSha256 — those two field-level root causes are the ones already filed as 20261229T145751Z-wisdom-message-template-projections-report-a-wrong-content.md Causes 1 and 5, and fixing them does not fix the timestamp type).

Cause 2 of 2: ListMessageTemplates reports channel 'CHAT' for a PUSH template where AWS reports 'NOTIFICATION' (fixture qconnect-push-template-empty-image-icon-url, step task#5).
  AWS: Smithy model MessageTemplateSummary.channel targets Channel (@sensitive string, @length 1..10) and is documented "The channel this message template applies to"; it is service-derived and distinct from the @required channelSubtype (ChannelSubtype: EMAIL|SMS|WHATSAPP|PUSH). Recorded behavior only for the mapping itself: for a template created with channelSubtype PUSH, AWS's list projection reports channel 'NOTIFICATION' — the same derived value its create and get projections report for that subtype.
  Emulator: HTTP 200 with $.messageTemplateSummaries[0].channel = 'CHAT' — the list projection hands back the chat channel for a PUSH-subtype template.
  Why: clients route and filter templates by channel (a notification template is not usable on a chat contact). ListMessageTemplates is the enumeration path a console or batch job uses, so a PUSH template labelled CHAT is mis-bucketed wholesale, and because the status is 200 the mislabelling is silent.
  Fix: the message-template channel-derivation component shared by the projections — map channelSubtype to the derived channel (PUSH -> NOTIFICATION) instead of defaulting to CHAT, and have the ListMessageTemplates summary projection read that same derivation.
  Traces: qconnect-push-template-empty-image-icon-url#task#5.

Related but NOT covering: open issue 20261229T145751Z-wisdom-message-template-projections-report-a-wrong-content.md carries the channel root cause for CreateMessageTemplate and GetMessageTemplate only (its replay key lists wisdom|CreateMessageTemplate|2xx->2xx|$.messageTemplate.channel and wisdom|GetMessageTemplate|2xx->2xx|$.messageTemplate.channel); the ListMessageTemplates summary projection in Cause 2 is not in that key, and nothing in it addresses the timestamp wire type in Cause 1. Both causes here are net-new and must be closed separately.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200, data listener accepts). 302 steps, 249 passed, 47 mismatched; two net-new mismatch clusters, both service 'wisdom', both expected_status 200 / actual_status 200, neither carrying a stub_path and neither owned by an open issue (owned_by empty).

Cause 1 — qconnect-template-default-account-number-length#task#3, CreateMessageTemplate:
  $.messageTemplate.createdTime: value_mismatch — expected '<shaped-not-asserted>' (a date-time string, per @timestampFormat("date-time")), got 1798654100.345 (JSON number)
  $.messageTemplate.lastModifiedTime: value_mismatch — expected '<shaped-not-asserted>', got 1798654100.345 (JSON number)
  (same response also: $.messageTemplate.attributeTypes[0] extra — expected None, got 'CUSTOMER_PROFILE'; $.messageTemplate.messageTemplateContentSha256 value_mismatch — expected '0adf66bdde4eaa22e7343191ffc7e0b0d95f546d847ae8952667b4a367cec064', got '4738d281056038ad468aab07e7d594c8190ab2c87611848410e0369fc95b147a'. Those two are the already-filed projection causes; the digest hex is this corpus's value and illustrates them, it is not the requirement.)
  The number 1798654100.345 is this run's clock and is NOT the finding — the finding is that a member modeled as a date-time string is emitted as a number at all.

Cause 2 — qconnect-push-template-empty-image-icon-url#task#5, ListMessageTemplates:
  $.messageTemplateSummaries[0].channel: value_mismatch — expected 'NOTIFICATION', got 'CHAT'
  Every other member of the summary matched, and the preceding create/get steps of the same fixture show the identical CHAT-for-PUSH derivation, so the list projection shares the defective derivation rather than disagreeing with the store.

Model evidence (smithy_query, model_path services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json): MessageTemplateData.createdTime / .lastModifiedTime — @required, target Timestamp, timestampFormat 'date-time'; MessageTemplateSummary.channel — target Channel (@sensitive, @length 1..10), doc "The channel this message template applies to"; MessageTemplateSummary.channelSubtype — @required ChannelSubtype (EMAIL|SMS|WHATSAPP|PUSH).

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the emulator built from that checkout.
2. Cause 1: fixture qconnect-template-default-account-number-length, step task#3 — POST .../knowledgeBases/{knowledgeBaseId}/messageTemplates creating a template whose defaultAttributes carries a customerProfileAttributes entry. Inspect the 200 body's $.messageTemplate.createdTime and $.messageTemplate.lastModifiedTime: the emulator emits JSON numbers, the recording an RFC 3339 date-time string. Repeat with any CreateMessageTemplate request — the type is wrong for every one, independent of the values.
3. Cause 2: fixture qconnect-push-template-empty-image-icon-url, steps task#3 (create a channelSubtype PUSH template) then task#5 (GET .../knowledgeBases/{knowledgeBaseId}/messageTemplates). Compare $.messageTemplateSummaries[0].channel: the recording reports 'NOTIFICATION', the emulator 'CHAT'.
4. Confirm a fix by re-replaying both fixtures: the two clusters above must clear while the remaining message-template clusters stay attributed to the already-open projection issue.
