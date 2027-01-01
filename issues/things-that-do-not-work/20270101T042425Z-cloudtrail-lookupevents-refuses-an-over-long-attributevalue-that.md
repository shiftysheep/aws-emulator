Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-lookup-events-attribute-value-length-not-enforced
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-lookup-events-attribute-value-length-not-enforced
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|LookupEvents|2xx->4xx|$.Events
Issue-Key: cloudtrail|LookupEvents|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: b44c53de6ead32460e663b72ffbbb927dc5a23ed

# cloudtrail LookupEvents refuses an over-long AttributeValue that AWS serves as an empty page

> _Note: this issue was identified against the code base at commit `b44c53de6ead32460e663b72ffbbb927dc5a23ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
One net-new root cause in the CloudTrail emulator, grounded in the wire fixture cloudtrail-lookup-events-attribute-value-length-not-enforced (3 replayed steps, task#2 / task#3 / task#4, all clustered under the same cause).

Cause 1 of 1: LookupEvents refuses a LookupAttributes[].AttributeValue that measures past the member's published maximum, where the recorded service accepts the lookup and serves an empty page.

AWS: recorded behavior. The Smithy model constrains LookupAttribute.AttributeValue with @length min 1, max 2000 and its member doc repeats the rule ("The maximum length for the AttributeValue is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards the 2000 character limit."), and LookupEvents models InvalidLookupAttributesException (errorKind client, httpError 400, awsQueryError code InvalidLookupAttributes) for "a lookup attribute ... that is not valid". What the recorded wire traffic shows, however, is that this ceiling is NOT a ceiling the lookup path enforces: a LookupEvents call whose single attribute carries a value past the published maximum — both a value past it in plain characters and a value only past it once '_', ' ', ',' and '\n' are weighed twice — is answered HTTP 200 with a LookupEventsResponse whose Events member is present and EMPTY (`{"Events": []}`), i.e. the filter simply selects no recorded event. No error shape, no error code and no error message are recorded for this input class at all; only the FLOOR (a value of no characters) is refused. Three separate recorded steps of the same fixture agree on that answer.

Emulator: every one of those three steps is refused HTTP 400 instead of served, and the response carries no Events member at all (the replay reports `$.Events: missing (expected [], got None)`). The refusal comes from services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs: fn readable_attribute compares weighed_length(&attribute.attribute_value) against ATTRIBUTE_VALUE_MAXIMUM (2000) and returns invalid_lookup_attributes(attribute_value_too_long_message(..)), i.e. InvalidLookupAttributesException whose message is the fixed sentence "The maximum attribute value length is 2000 characters." for a value past the maximum in plain characters, and that sentence followed by the fixed clause " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit." for a value only the weighing puts past it. In both sentences the only variable part is the published maximum (2000); the rest is fixed text the emulator chose. The choice is deliberate and documented in the doc comment above readable_attribute (lines ~650-659), which names the disagreement between the behavioural recording and this wire recording and keeps the refusal; the member carries skip_validation in crate::ops::types::lookup_events_types so the framework walk does not read the bound either.

This is the mirror image of the open behavioural issue 20261230T033749Z-cloudtrail-2-causes-lookupevents-ignores-the-attributevalue-2000.md (Cause 1), which asked for exactly this refusal on the strength of a behavioural check; that issue does not carry this fixture's replay key and does not cover this divergence, and the wire corpus is now the recording that contradicts it. Whichever way the conflict is resolved, it must be resolved for the whole class — the wire corpus records the SERVED path for a plain over-long value and for a separator-weighted one alike, so enforcing one bound and not the other matches neither recording.

Why: a client that builds a lookup filter out of untrusted or machine-generated text (a resource name, a user name, a serialized id) gets HTTP 400 InvalidLookupAttributesException from the emulator where the recorded service answers 200 with zero events. A caller that treats a lookup as a read and has no handler for InvalidLookupAttributesException fails outright, a paginating caller aborts its scan mid-way, and a caller that does catch the error branches into an "invalid filter" path the real service never sends it to. The missing Events member also breaks callers that read response["Events"] unconditionally.

Fix: the LookupEvents handler's attribute validation — fn readable_attribute in services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs. The ceiling branch (and with it attribute_value_too_long_message / weighed_length, if nothing else reads them) must stop refusing the call, so that an attribute whose value measures past the published maximum is filtered on like any other and answered HTTP 200 with an Events list — empty when nothing matches. The FLOOR (empty value) and the key/domain refusals stay as they are, and the member's skip_validation must stay so the framework does not turn the same bound into a ValidationException instead.

Traces: cloudtrail-lookup-events-attribute-value-length-not-enforced#task#2 (representative), plus task#3 and task#4 of the same fixture in the same cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 (102 fixtures, 678 steps, 673 passed).

Cause 1 — cloudtrail-lookup-events-attribute-value-length-not-enforced#task#2 [mismatch], affecting task#2, task#3 and task#4 of that fixture:
  divergence_key: service=cloudtrail|LookupEvents|status=200->400|keys=$.Events,status
  detail: "status: expected 200, got 400" and "$.Events: missing (expected [], got None)"
  Expected (recorded): HTTP 200, body {"Events": []} — the over-measuring attribute value is accepted and filters nothing.
  Actual (emulator): HTTP 400, InvalidLookupAttributesException, message "The maximum attribute value length is 2000 characters." (with the trailing fixed clause " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit." for a value only the weighing puts past the maximum); no Events member in the body.
  Smithy: LookupAttribute.AttributeValue @required, @length 1..2000, member doc states the two-character weighting; LookupEvents error InvalidLookupAttributesException errorKind client, httpError 400, awsQueryError code InvalidLookupAttributes.
  Emulator source: src/ops/lookup_events.rs — const ATTRIBUTE_VALUE_MAXIMUM (line 590), fn weighed_length (line 600), fn attribute_value_too_long_message (line 620) and the ceiling branch of fn readable_attribute (lines 671-675); the doc comment at lines 650-659 records the deliberate choice to refuse despite "an older wire recording of the same member answers a served, empty page for one".

## Steps to Reproduce
1. Boot the emulator and call cloudtrail LookupEvents with LookupAttributes=[{AttributeKey: 'EventName', AttributeValue: 'q' * 2001}].
   Emulator: HTTP 400 InvalidLookupAttributesException 'The maximum attribute value length is 2000 characters.'
   Recorded AWS: HTTP 200, {"Events": []}.
2. Call it again with an attribute value that is inside 2000 plain characters but past it once '_', ' ', ',' or '\n' are weighed twice (e.g. '_' * 1001, or 'q'*1999 + ',').
   Emulator: HTTP 400 InvalidLookupAttributesException with the same sentence plus " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit."
   Recorded AWS: HTTP 200, {"Events": []}.
3. Confirm the floor still refuses: AttributeValue = '' must still be answered InvalidLookupAttributesException, and a key outside LookupAttributeKey must still be refused.
4. Re-replay fixture cloudtrail-lookup-events-attribute-value-length-not-enforced, steps task#2, task#3 and task#4, and confirm all three are served HTTP 200 with an Events list.
