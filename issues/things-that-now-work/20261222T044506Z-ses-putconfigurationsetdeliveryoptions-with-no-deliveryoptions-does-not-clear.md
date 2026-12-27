Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses.delivery-options-tls-policy-pinned-across-apis
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses.delivery-options-tls-policy-pinned-across-apis|run#16|AssertionError|assert "DeliveryOptions" not in after_empty_v2, (
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: f76ea67f2569e81e790976b061462b2c2b4c6299

# ses: PutConfigurationSetDeliveryOptions with no DeliveryOptions does not clear the block — the set still reads back with an empty DeliveryOptions

> _Note: this issue was identified against the code base at commit `f76ea67f2569e81e790976b061462b2c2b4c6299`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigurationSetDeliveryOptions

## Description
This issue carries 1 root cause; it must be closed before submitting.

Cause 1 of 1: a PutConfigurationSetDeliveryOptions call that omits the optional DeliveryOptions member does not clear a previously set delivery-options block, and the configuration set continues to report a DeliveryOptions structure (serialized empty) on read-back.

AWS: Smithy (services/service-com-amazonaws-ses-simpleemailservice/smithy-model/com-amazonaws-ses-simpleemailservice.json) PutConfigurationSetDeliveryOptions input = {ConfigurationSetName (required), DeliveryOptions (OPTIONAL) -> com.amazonaws.ses#DeliveryOptions {TlsPolicy -> enum TlsPolicy values [Require, Optional]}}; output is empty; modeled errors ConfigurationSetDoesNotExist (400) and InvalidDeliveryOptions (400). DeliveryOptions is not required, so a put that omits it is the documented way to remove the configuration set's delivery options: the stored block is deleted. Afterwards the set has NO delivery options at all, and both read paths therefore omit the member entirely — SESv1 DescribeConfigurationSet(ConfigurationSetAttributeNames=["deliveryOptions"]) returns no DeliveryOptions member, and SESv2 GetConfigurationSet returns no DeliveryOptions member. Status 200 on both the put and the reads. (The valued paths of this behavior are correct in the emulator today: Require/Optional put through SESv1 reads back as REQUIRE/OPTIONAL via SESv2 GetConfigurationSet and as Require/Optional via SESv1 DescribeConfigurationSet.)

Emulator: after PutConfigurationSetDeliveryOptions(ConfigurationSetName=<name>, DeliveryOptions={TlsPolicy: 'Require'}) followed by PutConfigurationSetDeliveryOptions(ConfigurationSetName=<name>) with no DeliveryOptions, SESv2 GetConfigurationSet still answers 200 with a DeliveryOptions member present, serialized as an empty object {} (no TlsPolicy, no other member). The check fails at that first read-back assertion, so the SESv1 DescribeConfigurationSet leg of the same clear is not observed in this run and may diverge the same way; the requirement for both is the same — the member is absent once the block is cleared.

Why: a client uses the presence of DeliveryOptions to decide whether a configuration set pins a TLS policy at all. With a present-but-empty block the client reads the set as 'delivery options configured' and then finds no TlsPolicy, so code that does `cfg['DeliveryOptions']['TlsPolicy']` after a successful clear raises a KeyError instead of taking the 'no delivery options' branch; configuration-drift and infrastructure-as-code reconcilers see a managed attribute they cannot remove, because the clearing put reports success (200) while the read still shows the attribute set. The emulator makes the documented removal path unobservable.

Fix: the PutConfigurationSetDeliveryOptions handler and the configuration-set state it writes — an absent DeliveryOptions in the request must delete the stored block rather than leave the previous one in place or replace it with an empty structure; and the SESv2 GetConfigurationSet / SESv1 DescribeConfigurationSet serializers must omit the DeliveryOptions member when no block is stored instead of emitting an empty object.

Related: open issue 20261221T191438Z-sesv2-getconfigurationset-returns-an-empty-deliveryoptions-and-an.md reports GetConfigurationSet emitting an empty DeliveryOptions for a set CREATED without delivery options; its replay key is a sesv2 wire step and does not cover the SESv1 clearing put exercised here, so this behavioral check replays unowned and is filed separately.

Traces: ses.delivery-options-tls-policy-pinned-across-apis.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 194/221 checks passed; this check is the only failure not already owned by an open issue.

[mismatch] ses.delivery-options-tls-policy-pinned-across-apis
  File "check_ses_delivery_options_tls_policy_pinned_across_apis.py", line 77, in run
    assert "DeliveryOptions" not in after_empty_v2, (
  AssertionError: a put with no DeliveryOptions after Require must clear the block, v2 still has {}

Expected (AWS): after PutConfigurationSetDeliveryOptions with no DeliveryOptions, sesv2.GetConfigurationSet(ConfigurationSetName=<name>) has no 'DeliveryOptions' key, and ses.DescribeConfigurationSet(ConfigurationSetName=<name>, ConfigurationSetAttributeNames=['deliveryOptions']) has no 'DeliveryOptions' key.
Actual (emulator): GetConfigurationSet returns 200 with DeliveryOptions = {} (member present, empty structure).

The preceding assertions in the same check passed, so the divergence is confined to the clearing path, not to the Require/Optional round-trip.

Smithy reference: ses#PutConfigurationSetDeliveryOptions input DeliveryOptions is optional (not @required); ses#DeliveryOptions has the single member TlsPolicy (enum [Require, Optional]); ses#DescribeConfigurationSet output declares DeliveryOptions as an optional member.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay behavioral check ses.delivery-options-tls-policy-pinned-across-apis.
2. ses.create_configuration_set(ConfigurationSet={'Name': <name>}).
3. ses.put_configuration_set_delivery_options(ConfigurationSetName=<name>, DeliveryOptions={'TlsPolicy': 'Require'}) and confirm sesv2.get_configuration_set(ConfigurationSetName=<name>)['DeliveryOptions']['TlsPolicy'] == 'REQUIRE' (this part already passes).
4. ses.put_configuration_set_delivery_options(ConfigurationSetName=<name>) — no DeliveryOptions member at all. It answers 200.
5. sesv2.get_configuration_set(ConfigurationSetName=<name>): expect NO 'DeliveryOptions' key in the response; observe 'DeliveryOptions': {}.
6. ses.describe_configuration_set(ConfigurationSetName=<name>, ConfigurationSetAttributeNames=['deliveryOptions']): expect NO 'DeliveryOptions' key in the response (same requirement; not reached in this run because step 5 fails first).
