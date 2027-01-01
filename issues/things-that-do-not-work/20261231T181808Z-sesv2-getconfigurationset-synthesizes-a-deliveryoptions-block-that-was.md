Issue-Source: trace-sweep-divergence
Issue-Trace: email-configuration-set-full-lifecycle-with-event-destinations
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: email-configuration-set-full-lifecycle-with-event-destinations sesv2-configuration-set-security-options-lifecycle
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|GetConfigurationSet|2xx->2xx|$.DeliveryOptions
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: f81b2ce27480afa584cb4016227de5694a921ff8

# sesv2 GetConfigurationSet synthesizes a DeliveryOptions block that was never configured

> _Note: this issue was identified against the code base at commit `f81b2ce27480afa584cb4016227de5694a921ff8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
Cause 1 of 1: GetConfigurationSet returns a DeliveryOptions structure for a configuration set whose delivery options were never set.

AWS: GetConfigurationSet (GET /v2/email/configuration-sets/{ConfigurationSetName}, 200) has an output shape GetConfigurationSetResponse whose DeliveryOptions member is OPTIONAL and is not boxed/defaulted (Smithy: GetConfigurationSet output member DeliveryOptions -> com.amazonaws.sesv2#DeliveryOptions, members TlsPolicy, SendingPoolName, MaxDeliverySeconds, SharedPoolDeliveryMode; SharedPoolDeliveryMode enum values GLOBAL|REGIONAL|ACCOUNT). The model explicitly documents that an unset shared pool delivery mode is NOT materialized on the configuration set: "If you don't specify a value, the configuration set uses the shared pool delivery mode of your account." Accordingly, when a configuration set is created without delivery options and PutConfigurationSetDeliveryOptions is never called for it, the recorded AWS responses omit the DeliveryOptions key from the GetConfigurationSet body entirely. Recorded behavior confirms this on three steps across two fixtures (status 200, no DeliveryOptions member).

Emulator: the emulator answers 200 but adds a DeliveryOptions object to the body, populated with a synthesized SharedPoolDeliveryMode of ACCOUNT, for configuration sets that have no delivery options configured. Replay detail: "$.DeliveryOptions: type_mismatch (expected None, got {'SharedPoolDeliveryMode': 'ACCOUNT'})" at email-configuration-set-full-lifecycle-with-event-destinations#task#3, and identically at sesv2-configuration-set-security-options-lifecycle#task#2 and #4. Note the shape is also partially filled: TlsPolicy, which a real configuration set does carry once delivery options exist, is absent, so the emitted block is not even a complete DeliveryOptions.

Why: a client cannot distinguish "this configuration set has delivery options" from "it does not". Tooling that round-trips a configuration set (read it, then re-apply) will call PutConfigurationSetDeliveryOptions with an explicitly pinned SharedPoolDeliveryMode=ACCOUNT, converting an inherited account-level setting into an override pinned on the configuration set. Drift detectors and infrastructure-as-code diff engines report a permanent spurious change, because the field comes back set on every read of a resource that was created without it. Presence tests (`if config_set.delivery_options:`) that are false against AWS are true against the emulator.

Fix: the GetConfigurationSet handler / response serializer for sesv2 configuration sets, and the configuration-set state record it reads. DeliveryOptions must be stored as absent until PutConfigurationSetDeliveryOptions (or a CreateConfigurationSet that carries DeliveryOptions) sets it, and the serializer must omit the member when it is absent rather than emitting a default-constructed structure. SharedPoolDeliveryMode must never be defaulted to ACCOUNT on read; an unset mode means the account setting applies and is represented by the member's absence.

Traces: email-configuration-set-full-lifecycle-with-event-destinations#task#3 (representative), sesv2-configuration-set-security-options-lifecycle#task#2, sesv2-configuration-set-security-options-lifecycle#task#4 — all the same cluster (divergence_key service=sesv2|GetConfigurationSet|status=200->200|keys=$.DeliveryOptions). Unrelated to the open sesv2 configuration-set issues 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md and 20261228T043522Z-sesv2-getconfigurationseteventdestinations-states-an-empty-eventdestinations-array-where.md, which concern SendEmail through a configuration set and the EventDestinations member of GetConfigurationSetEventDestinations respectively; neither covers the DeliveryOptions member of GetConfigurationSet.

## Evidence
Fixture email-configuration-set-full-lifecycle-with-event-destinations, step task#3, GetConfigurationSet on a configuration set created without delivery options.

Expected (recorded AWS): HTTP 200, body with no DeliveryOptions member at all ($.DeliveryOptions absent).
Actual (emulator): HTTP 200, body containing $.DeliveryOptions = {"SharedPoolDeliveryMode": "ACCOUNT"}.

Replay verdict: mismatch; detail "$.DeliveryOptions: type_mismatch (expected None, got {'SharedPoolDeliveryMode': 'ACCOUNT'})". Status matches (200 -> 200); the divergence is purely the extra, synthesized member. The same detail reproduces at sesv2-configuration-set-security-options-lifecycle#task#2 and sesv2-configuration-set-security-options-lifecycle#task#4 (affected_count 3). The configuration-set name in each fixture is a per-run generated value and is not part of the requirement; the requirement is that DeliveryOptions is absent for any configuration set that has no delivery options configured.

## Steps to Reproduce
1. CreateConfigurationSet with a configuration set name and no DeliveryOptions member (as fixture email-configuration-set-full-lifecycle-with-event-destinations does in its setup).
2. Do not call PutConfigurationSetDeliveryOptions for that configuration set.
3. GET /v2/email/configuration-sets/{ConfigurationSetName} (GetConfigurationSet).
4. Inspect the 200 response body: AWS returns no DeliveryOptions key; the emulator returns "DeliveryOptions": {"SharedPoolDeliveryMode": "ACCOUNT"}.
5. Equivalently, replay fixture email-configuration-set-full-lifecycle-with-event-destinations step task#3, or sesv2-configuration-set-security-options-lifecycle steps task#2 / task#4.
