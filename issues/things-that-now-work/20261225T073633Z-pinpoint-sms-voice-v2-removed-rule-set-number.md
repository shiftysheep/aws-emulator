Issue-Source: trace-sweep-divergence
Issue-Trace: pinpoint-sms-voice-v2-protect-configuration-number-override-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pinpoint-sms-voice-v2-protect-configuration-number-override-lifecycle pinpoint-sms-voice-v2-protect-configuration-rule-set-override-lifecycle
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2|ListProtectConfigurationRuleSetNumberOverrides|2xx->2xx|$.RuleSetNumberOverrides[*]
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: ef06cf5080cb2ea8cf3424851cdb776cfdf3563d

# pinpoint-sms-voice-v2: removed rule set number override still listed by ListProtectConfigurationRuleSetNumberOverrides

> _Note: this issue was identified against the code base at commit `ef06cf5080cb2ea8cf3424851cdb776cfdf3563d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProtectConfigurationRuleSetNumberOverrides

## Description
Cause 1 of 1: a protect-configuration rule set number override that the recorded lifecycle has already removed is still reported by the configuration's override listing, so the listing never reaches the empty state the lifecycle ends in.

AWS: a rule set number override is a per-configuration record keyed by destination phone number. DeleteProtectConfigurationRuleSetNumberOverride (Smithy: input ProtectConfigurationId ProtectConfigurationIdOrArn @required, DestinationPhoneNumber PhoneNumber @required; output echoes the removed override's DestinationPhoneNumber/CreatedTimestamp/Action/IsoCountryCode/ExpirationTimestamp) removes that record from the configuration. After the removal, ListProtectConfigurationRuleSetNumberOverrides (Smithy: output RuleSetNumberOverrides targets ProtectConfigurationRuleSetNumberOverrideList @length min 1 max 100, so an empty result set is reported as an ABSENT member, not an empty list) reports the configuration with no RuleSetNumberOverrides member at all. Both recordings end their lifecycle exactly that way: status 200, ProtectConfigurationArn/ProtectConfigurationId present, RuleSetNumberOverrides absent.

Emulator: the list answers 200 but still carries the removed override as RuleSetNumberOverrides[0] — replay reports `$.RuleSetNumberOverrides[0]: extra (expected None, got {'DestinationPhoneNumber': <the number the lifecycle put and then deleted>, 'CreatedTimestamp': <the instant of the put>, 'Action': <the action the put named>, 'IsoCountryCode': <the number's E.164 country>})`. The cause is upstream of the read: DeleteProtectConfigurationRuleSetNumberOverride is still a scaffold stub that answers 501 and writes nothing, so the override is never taken out of the configuration's `rule_set_number_overrides` map. The list handler itself walks that map faithfully and already models the absent-vs-empty rule correctly, so it has nothing to remove and keeps serving a record AWS no longer holds. The 501 from the delete call is a separate, already-filed stub finding; this issue is the state divergence it leaves behind on the READ, which no open issue covers (the only pinpoint-sms-voice-v2 issues open concern CloudFormation SMSVOICE resources and voice-event log streams, and no open issue mentions protect configurations at all).

Why: a client that removes a number's override and then re-reads the configuration to confirm the removal is told the override is still in force. For a BLOCK override that means the client believes destinations it has just un-blocked are still blocked (and for an ALLOW override, the reverse), and a client that loops until the listing is empty never terminates. Because the stale record is also counted against the per-configuration override limit, a client that deletes to make room is then refused with ServiceQuotaExceededException for capacity AWS would have freed.

Fix: the operation's handler plus the backing state — services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/delete_protect_configuration_rule_set_number_override.rs must resolve the configuration by id-or-arn, key the destination number through the service's shared number key, remove that entry from the configuration's rule_set_number_overrides map (ResourceNotFoundException when the configuration or the number's override is not held) and echo the removed record; the state module already exposes the override lookup (`rule_set_number_override_at`, referenced from the put handler) for it to use. No change is needed in the list handler or its serializer.

Traces: pinpoint-sms-voice-v2-protect-configuration-number-override-lifecycle#task#8 and pinpoint-sms-voice-v2-protect-configuration-rule-set-override-lifecycle#task#7 (one divergence cluster, 2 affected steps).

## Evidence
Replay cluster service=pinpoint-sms-voice-v2|ListProtectConfigurationRuleSetNumberOverrides|status=200->200|keys=$.RuleSetNumberOverrides[0], verdict=mismatch, affected_count=2, stub_path empty, owned_by empty.

Expected (recorded AWS response, status 200): ProtectConfigurationArn and ProtectConfigurationId present; RuleSetNumberOverrides ABSENT (the modelled list has @length min 1, so no result set is serialized as no member).

Actual (emulator, status 200): RuleSetNumberOverrides present with one element — replay detail `$.RuleSetNumberOverrides[0]: extra (expected None, got {'DestinationPhoneNumber': '+15555550100', 'CreatedTimestamp': 1798184035, 'Action': 'BLOCK', 'IsoCountryCode': 'US'})`. The number, timestamp, action and country are this run's values, filled in from the request and the emulator clock; the requirement is that no element be present at all after the override is deleted.

Supporting source: services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/delete_protect_configuration_rule_set_number_override.rs lines 3-6 still carry the `SCAFFOLDED, NOT IMPLEMENTED` marker and line 177 returns `Err(crate::scaffolded::Scaffolded::not_implemented("DeleteProtectConfigurationRuleSetNumberOverride"))`, so the handler writes nothing. The put handler (put_protect_configuration_rule_set_number_override.rs lines 313-335) inserts into `record.rule_set_number_overrides`, and the list handler (list_protect_configuration_rule_set_number_overrides.rs lines 305 and 369-377) returns every entry of that map, reporting the list as absent only when the page is empty.

## Steps to Reproduce
1. Replay fixture pinpoint-sms-voice-v2-protect-configuration-number-override-lifecycle against the emulator (representative step task#8); the same fault reproduces in pinpoint-sms-voice-v2-protect-configuration-rule-set-override-lifecycle at task#7.
2. The lifecycle creates a protect configuration, puts a rule set number override on a destination number, lists the overrides (passes), then deletes that override.
3. Call ListProtectConfigurationRuleSetNumberOverrides for the same ProtectConfigurationId after the delete.
4. Expected: 200 with no RuleSetNumberOverrides member. Observed: 200 with RuleSetNumberOverrides[0] still carrying the deleted override (DestinationPhoneNumber/CreatedTimestamp/Action/IsoCountryCode of the put), because the delete answered 501 and removed nothing from state.
