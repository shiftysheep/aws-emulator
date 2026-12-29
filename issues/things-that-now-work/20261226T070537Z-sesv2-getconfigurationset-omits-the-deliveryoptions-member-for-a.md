Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put|run#6|KeyError|fresh = sesv2.get_configuration_set(ConfigurationSetName=cset)["DeliveryOptions"]
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d

# sesv2 GetConfigurationSet omits the DeliveryOptions member for a configuration set with no delivery options written (still open after 20261223T200559Z was marked fixed)

> _Note: this issue was identified against the code base at commit `1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
This issue carries 1 root cause; it must be closed before submitting.

Cause 1 of 1: GetConfigurationSet reports NO `DeliveryOptions` member at all for a configuration set whose delivery options have never been written, so a client reading `response["DeliveryOptions"]` on a freshly created set gets a missing key instead of the structure. Failing check: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put.

Note on prior filings: the fixed issue 20261223T200559Z-sesv2-getconfigurationset-omits-the-deliveryoptions-member-for-a-configuration.md describes exactly this cause and carries exactly this check's replay key, but the check still fails identically against this checkout — the projection it named is unchanged (`self.delivery_options.clone()?` still short-circuits to `None`), so the fix did not land. This is not a refusal (the call answers 200), so it is re-filed as the same still-open defect rather than reported as a new one. Two earlier fixed issues pushed the member in the OPPOSITE direction — 20261221T191438Z-sesv2-getconfigurationset-returns-an-empty-deliveryoptions-and-an.md and 20261223T115242Z-sesv2-getconfigurationset-synthesizes-a-deliveryoptions-block-for-a.md — and the open issue 20261222T044506Z-ses-putconfigurationsetdeliveryoptions-with-no-deliveryoptions-does-not-clear.md asks for the member to be ABSENT after an explicit SESv1 clearing put. Those are the clearing path (a put that deletes a stored block) and are not this read; whichever reconciliation is chosen, the behavioral check replayed here requires the structure present on a set that was never given delivery options, and it is the recorded evidence for this operation.

AWS: Smithy (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json) declares GetConfigurationSet -> GetConfigurationSetResponse with the member `DeliveryOptions` targeting the `DeliveryOptions` structure (TlsPolicy: enum TlsPolicy [REQUIRE|OPTIONAL], SendingPoolName, MaxDeliverySeconds @range 300-50400, SharedPoolDeliveryMode); HTTP GET /v2/email/configuration-sets/{ConfigurationSetName}, success 200; modeled errors BadRequestException (400), NotFoundException (404), TooManyRequestsException (429). No member is @required and the model states no default, so the model alone does not settle presence — recorded behavior only: the recording this check replays reads back a configuration set created WITHOUT any delivery-options write and finds the `DeliveryOptions` structure PRESENT in the 200 body with no `TlsPolicy` inside it (the check indexes the member and only then asserts `"TlsPolicy" not in fresh`, i.e. the structure exists and simply carries no policy). PutConfigurationSetDeliveryOptions (PUT /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options, empty output, same three modeled errors) then writes TlsPolicy=REQUIRE, which must read back as REQUIRE, survive a SendEmail through the set, and be dropped back to absent by a later put that names only MaxDeliverySeconds.

Emulator: GET /v2/email/configuration-sets/<name> on a set created by CreateConfigurationSet with no delivery-options write answers 200 with the `DeliveryOptions` key entirely absent from the body. No HTTP status, error code or error message diverges — the divergence is purely the member set of a successful response. The replay dies at the very first read with `KeyError: 'DeliveryOptions'`, so none of the TlsPolicy lifecycle behind it (store REQUIRE, survive a send, reset on a partial put) is exercised at all.

Why: against AWS a client can always dereference a set's delivery configuration to learn its TLS policy, dedicated sending pool or delivery window; against the emulator every SDK turns the absent member into a hard failure (botocore KeyError, a missing-field dereference elsewhere) for EVERY set that has not yet had delivery options written — which is every set at creation time. Read-modify-write reconcilers (read the set, change TlsPolicy, PutConfigurationSetDeliveryOptions) therefore break on a brand-new configuration set, and code branching on whether a set pins TLS cannot distinguish "no policy" from "no such field".

Fix: the GetConfigurationSet handler's output projection for this member — the shared state projection `ConfigurationSetRecord::reported_delivery_options`, which returns `None` whenever the record holds no stored delivery options. It must report the structure for every existing configuration set, stating inside it only the members a write actually configured (TlsPolicy absent while no write set one). Because the projection is shared by every operation that reports a set's delivery options, the change must keep write and read in agreement: a put naming only MaxDeliverySeconds must leave TlsPolicy absent from the reported structure rather than retaining an earlier REQUIRE.

Traces: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put. Relevant files: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/get_configuration_set.rs line 207 (`delivery_options: record.reported_delivery_options()`) and services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/configuration_sets.rs lines 518-556 (the projection and the doc comment that deliberately chooses the absent reading).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 311/340 checks passed (91.5%). This is the only failing check not already marked ALREADY FILED or OWNED by an open issue.

[error] sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put
  File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_sesv2_require_tls_policy_set_by_put_carries_a_send_and_resets_on_a_later_put.py", line 71, in run
    fresh = sesv2.get_configuration_set(ConfigurationSetName=cset)["DeliveryOptions"]
  KeyError: 'DeliveryOptions'

Expected (AWS / the recording this check replays): GET /v2/email/configuration-sets/<name> on a configuration set created with no delivery options returns 200 with a `DeliveryOptions` structure present in the body and no `TlsPolicy` member inside it. The follow-on requirements, blocked by this one: PutConfigurationSetDeliveryOptions(TlsPolicy="REQUIRE") reads back as DeliveryOptions.TlsPolicy == "REQUIRE"; a SendEmail through the set mints a MessageId and leaves TlsPolicy == "REQUIRE"; a later PutConfigurationSetDeliveryOptions(MaxDeliverySeconds=900) leaves (TlsPolicy, MaxDeliverySeconds) == (absent, 900).

Actual (emulator): the same GET returns 200 with no `DeliveryOptions` member at all.

Source of the behavior in this checkout: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/configuration_sets.rs:549 — `let mut reported = self.delivery_options.clone()?;` returns None for a record with no stored block, and get_configuration_set.rs:207 passes that straight into the response.

The configuration-set name in the trace (sim2real-tlsreq-<suffix>) is a per-run generated value and is not part of the requirement; the requirement is that ANY existing configuration set reports the structure on this read.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay behavioral check sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put.
2. sesv2.create_configuration_set(ConfigurationSetName=<any fresh name>) — do not write delivery options.
3. sesv2.get_configuration_set(ConfigurationSetName=<that name>). Expect a 200 body containing a `DeliveryOptions` structure with no `TlsPolicy` inside it; observe a 200 body with no `DeliveryOptions` key, which botocore surfaces as KeyError: 'DeliveryOptions'.
4. (Blocked follow-on, same check) sesv2.put_configuration_set_delivery_options(ConfigurationSetName=<name>, TlsPolicy="REQUIRE"); get_configuration_set must read DeliveryOptions.TlsPolicy == "REQUIRE".
5. sesv2.send_email through that ConfigurationSetName must mint a MessageId and leave TlsPolicy == "REQUIRE".
6. sesv2.put_configuration_set_delivery_options(ConfigurationSetName=<name>, MaxDeliverySeconds=900) must leave TlsPolicy absent and MaxDeliverySeconds 900 on the next read.
