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
Issue-Commit: d49d387bda4b98efc2ae93ffc77d72fbc60a142c

# SESv2 GetConfigurationSet synthesizes a DeliveryOptions block for a set that has none

> _Note: this issue was identified against the code base at commit `d49d387bda4b98efc2ae93ffc77d72fbc60a142c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
Reading back a configuration set that was created without delivery options diverges in one response member: the emulator invents a DeliveryOptions structure carrying a defaulted SharedPoolDeliveryMode, where AWS omits the member entirely. This issue carries 1 cause; it must be closed before submitting.

Cause 1 of 1: GetConfigurationSet emits DeliveryOptions = {SharedPoolDeliveryMode: 'ACCOUNT'} for a configuration set created with no DeliveryOptions.
AWS: Smithy GetConfigurationSet (GET /v2/email/configuration-sets/{ConfigurationSetName}, success 200) output member DeliveryOptions -> com.amazonaws.sesv2#DeliveryOptions {TlsPolicy -> enum TlsPolicy [REQUIRE, OPTIONAL], SendingPoolName -> PoolName, MaxDeliverySeconds -> long @range 300..50400, SharedPoolDeliveryMode -> enum SharedPoolDeliveryMode [GLOBAL, REGIONAL, ACCOUNT]}. DeliveryOptions is an OPTIONAL output member and SharedPoolDeliveryMode carries no @default in the model; its documentation states only that "If you don't specify a value, the configuration set uses the shared pool delivery mode of your account" - i.e. the account setting applies, not that the member is materialized on read. The recording confirms this: for a configuration set created by CreateConfigurationSet with no DeliveryOptions in the request, AWS answers 200 and the response carries NO DeliveryOptions member at all (recorded behavior; the model states the member's optionality and the account-default rule, nothing more).
Emulator: GetConfigurationSet answers 200 but the body carries DeliveryOptions = {"SharedPoolDeliveryMode": "ACCOUNT"} - a structure the request never configured, with an enum value the service never stored. Replay reports `$.DeliveryOptions: type_mismatch (expected None, got {'SharedPoolDeliveryMode': 'ACCOUNT'})`. Hypothesis: the configuration-set read path unconditionally materializes the account-level shared-pool delivery mode into a DeliveryOptions block instead of returning the member only when delivery options were actually set on the configuration set (via CreateConfigurationSet.DeliveryOptions or PutConfigurationSetDeliveryOptions).
Why: a client uses the presence of DeliveryOptions to tell "this configuration set overrides delivery behavior" from "this configuration set inherits account behavior". Round-tripping a read into an update (read the set, mutate one field, call PutConfigurationSetDeliveryOptions / CreateConfigurationSet with the result) now writes an explicit per-set SharedPoolDeliveryMode where none existed, silently pinning the set to a mode instead of leaving it tracking the account; configuration-drift and infrastructure-as-code diff tooling likewise reports a spurious change on every unmodified set.
Fix: the GetConfigurationSet serializer and the configuration-set state it reads - emit the DeliveryOptions member only when the set actually has delivery options stored, rather than synthesizing one from the account-level default.
Traces: email-configuration-set-full-lifecycle-with-event-destinations#task#3; sesv2-configuration-set-security-options-lifecycle#task#2; sesv2-configuration-set-security-options-lifecycle#task#4.

Related: open issue 20261221T191438Z-sesv2-getconfigurationset-returns-an-empty-deliveryoptions-and-an.md covers the same GetConfigurationSet surface, but its replay key is sesv2-configuration-set-name-length-limit#task#4 and it asks for the OPPOSITE shape on that fixture (DeliveryOptions present and carrying SharedPoolDeliveryMode 'ACCOUNT' instead of an empty object). It does not own the steps below, which replay as unowned divergences, and a fix must satisfy both recordings: materialize the member where the recording shows it and omit it where the recording shows no member.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 448/495 steps passed, 16 divergence clusters; this cluster (divergence_key `service=sesv2|GetConfigurationSet|status=200->200|keys=$.DeliveryOptions`) carries no owning issue and no stub.

Fixture email-configuration-set-full-lifecycle-with-event-destinations, step task#3, operation GetConfigurationSet, status 200 expected and 200 actual:
  - $.DeliveryOptions: type_mismatch (expected None, got {'SharedPoolDeliveryMode': 'ACCOUNT'})

Same cluster, 3 affected steps in 2 fixtures:
  - email-configuration-set-full-lifecycle-with-event-destinations#task#3
  - sesv2-configuration-set-security-options-lifecycle#task#2
  - sesv2-configuration-set-security-options-lifecycle#task#4

Expected (AWS, recorded): HTTP 200, body with ConfigurationSetName and the options blocks that were actually configured, and NO DeliveryOptions member.
Actual (emulator): HTTP 200, body additionally carrying DeliveryOptions = {"SharedPoolDeliveryMode": "ACCOUNT"}.

Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json): GetConfigurationSet output {ConfigurationSetName, TrackingOptions, DeliveryOptions, ReputationOptions, SendingOptions, Tags, SuppressionOptions, VdmOptions, ArchivingOptions, MessageSecurityOptions, ContactListOptions} - DeliveryOptions is not required; DeliveryOptions.SharedPoolDeliveryMode -> enum SharedPoolDeliveryMode [GLOBAL, REGIONAL, ACCOUNT] with no @default trait and the doc note "If you don't specify a value, the configuration set uses the shared pool delivery mode of your account"; PutConfigurationSetDeliveryOptions (PUT /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options) is the operation that sets them.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus; re-replay fixture email-configuration-set-full-lifecycle-with-event-destinations step task#3 and fixture sesv2-configuration-set-security-options-lifecycle steps task#2 and task#4.
2. CreateConfigurationSet with a legal ConfigurationSetName and NO DeliveryOptions member in the request body (and never call PutConfigurationSetDeliveryOptions for it).
3. Call GetConfigurationSet for that name.
4. Expect 200 with no DeliveryOptions member in the response body; observe 200 with DeliveryOptions = {"SharedPoolDeliveryMode": "ACCOUNT"}.
