Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put|run#6|KeyError|fresh = sesv2.get_configuration_set(ConfigurationSetName=cset)["DeliveryOptions"]
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 26712482771fc14718b7ddf4224d5a61e7e09ccb

# GetConfigurationSet omits the DeliveryOptions member for a configuration set that has no delivery options configured

> _Note: this issue was identified against the code base at commit `26712482771fc14718b7ddf4224d5a61e7e09ccb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
Cause 1 of 1: GetConfigurationSet never reports a `DeliveryOptions` structure for a configuration set whose delivery options have not been written, so a client that reads `response["DeliveryOptions"]` on a freshly created set gets a missing key instead of the structure. Failing check: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put.

AWS: Smithy (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json) declares GetConfigurationSet -> GetConfigurationSetResponse with member `DeliveryOptions` targeting the `DeliveryOptions` structure (members TlsPolicy: enum TlsPolicy [REQUIRE|OPTIONAL], SendingPoolName, MaxDeliverySeconds @range 300-50400, SharedPoolDeliveryMode); HTTP GET /v2/email/configuration-sets/{ConfigurationSetName}, success 200. The model marks no member required and states no default, so the model alone does not settle presence. Recorded behavior: the recording this check was taken from reads back a configuration set created WITHOUT any delivery options and finds the `DeliveryOptions` structure PRESENT in the 200 body, with no `TlsPolicy` member inside it (the check's first assertion is `"TlsPolicy" not in fresh` — it indexes the member and then asserts the policy is absent from it, i.e. the structure exists and is empty of the policy). The emulator's own state module records the same split: the doc comment on `ConfigurationSetRecord::reported_delivery_options` notes that one recorded read of such a set carries the structure (with SharedPoolDeliveryMode defaulted to ACCOUNT), and that the projection deliberately serves the other reading. The behavioral check is grounded in the read that carries the structure, so the present-but-policy-free structure is the requirement for this operation.

Emulator: the 200 body for a set created by CreateConfigurationSet with no delivery-options write carries NO `DeliveryOptions` key at all. The replay fails at the first read, before anything about TlsPolicy is exercised: `File "check_sesv2_require_tls_policy_set_by_put_carries_a_send_and_resets_on_a_later_put.py", line 71, in run / fresh = sesv2.get_configuration_set(ConfigurationSetName=cset)["DeliveryOptions"] / KeyError: 'DeliveryOptions'`. No HTTP status or error code diverges — the call returns 200; only the body's member set does.

Why: a client that reads a set's delivery configuration (to learn its TLS policy, its sending pool or its delivery window) must special-case a missing member against AWS, where the structure is always present on this read. Every SDK surfaces this as a hard failure rather than an empty/defaulted structure — a KeyError in botocore, a missing-field dereference elsewhere — so code that round-trips a set's delivery options (read, modify, PutConfigurationSetDeliveryOptions) breaks on any set that has not had delivery options written yet, which is every set at creation time. It also hides the whole TlsPolicy lifecycle this check covers: whether a put of TlsPolicy=REQUIRE is stored, survives a send through the set, and is dropped back to unset by a later put naming only MaxDeliverySeconds, is never reached.

Fix: the GetConfigurationSet handler's output projection — specifically the shared state projection it reports the member through, `ConfigurationSetRecord::reported_delivery_options`, which currently returns `None` whenever the record holds no stored delivery options. It should report the structure for every existing configuration set, with only the members a write actually configured stated inside it (TlsPolicy absent while no write set one), so a read of a set with no delivery configuration yields an existing-but-policy-free structure rather than no member. Because the projection is shared by every operation that reports a set's delivery options, the same change must keep the write/read pair in agreement: a put that states only MaxDeliverySeconds must leave TlsPolicy absent from the reported structure rather than retaining an earlier REQUIRE.

Traces: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put. Relevant files: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/get_configuration_set.rs line 205 (`delivery_options: record.reported_delivery_options()`) and services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/configuration_sets.rs lines 523-545 (the projection and the note recording the two conflicting readings).

## Evidence
Expected (AWS / the recording this check replays): GET /v2/email/configuration-sets/<name> on a configuration set created with no delivery options returns 200 with a `DeliveryOptions` structure present in the body and no `TlsPolicy` member inside it; the subsequent PutConfigurationSetDeliveryOptions(TlsPolicy=REQUIRE) is then read back as DeliveryOptions.TlsPolicy == "REQUIRE", survives a SendEmail through the set, and a later PutConfigurationSetDeliveryOptions(MaxDeliverySeconds=900) leaves (TlsPolicy, MaxDeliverySeconds) == (absent, 900).

Actual (emulator): the same GET returns 200 with no `DeliveryOptions` member at all. Replay output:
  File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_sesv2_require_tls_policy_set_by_put_carries_a_send_and_resets_on_a_later_put.py", line 71, in run
    fresh = sesv2.get_configuration_set(ConfigurationSetName=cset)["DeliveryOptions"]
  KeyError: 'DeliveryOptions'

No error code or HTTP status is involved — the divergence is purely the absence of a modeled output member on a successful read. The configuration-set name in the trace is a per-run generated value (sim2real-tlsreq-<suffix>) and is not part of the requirement; the requirement is that ANY existing configuration set reports the structure.

## Steps to Reproduce
1. CreateConfigurationSet(ConfigurationSetName=<any fresh name>) — do not write delivery options.
2. GetConfigurationSet(ConfigurationSetName=<that name>).
3. Observe the 200 body: the emulator omits `DeliveryOptions` entirely; AWS returns the structure with no `TlsPolicy` inside it. In botocore this raises KeyError: 'DeliveryOptions' on response["DeliveryOptions"].
4. (Blocked follow-on, same check) PutConfigurationSetDeliveryOptions(ConfigurationSetName=<name>, TlsPolicy="REQUIRE"); GetConfigurationSet must read DeliveryOptions.TlsPolicy == "REQUIRE"; SendEmail through the set must still mint a MessageId and leave TlsPolicy == "REQUIRE"; then PutConfigurationSetDeliveryOptions(ConfigurationSetName=<name>, MaxDeliverySeconds=900) must leave TlsPolicy absent and MaxDeliverySeconds 900.
