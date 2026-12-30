Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__network-firewall.update-rule-group-unknown-customer-key-rejected
Issue-Key: kms__network-firewall.update-rule-group-unknown-customer-key-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# kms__network-firewall: UpdateRuleGroup accepts an EncryptionConfiguration whose CUSTOMER_KMS KeyId names no KMS key, re-encrypting the rule group instead of refusing with InvalidRequestException

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRuleGroup

## Description
Cause 1 of 1: the customer-managed key named in EncryptionConfiguration is never resolved against KMS.

AWS: UpdateRuleGroup takes `EncryptionConfiguration` (Smithy: EncryptionConfiguration.Type required, enum EncryptionType; EncryptionConfiguration.KeyId @length 1..2048 @pattern \S — "The ID of the Amazon Web Services Key Management Service (KMS) customer managed key"), and models `InvalidRequestException` (client, HTTP 400) among its errors. Per the recorded behavior and the service's encryption-at-rest contract (https://docs.aws.amazon.com/network-firewall/latest/developerguide/kms-encryption-at-rest.html), a `{"Type": "CUSTOMER_KMS", "KeyId": <a well-formed key ARN of this account and Region that names no key>}` is refused with HTTP 400, error code `InvalidRequestException` and the fixed message `Given KMS key is misconfigured.` — the whole message is fixed text, with no part taken from the request. The refusal is total: the rule group keeps `EncryptionConfiguration == {"KeyId": "AWS_OWNED_KMS_KEY", "Type": "AWS_OWNED_KMS_KEY"}`, keeps its body, and keeps its UpdateToken (a refused update does not consume the token). The same update naming a key that DOES exist is accepted, re-encrypts the group, and leaves a KMS grant on that key constrained by EncryptionContextSubset `aws:network-firewall:resource-id` = the rule group id.

Emulator: the update is ACCEPTED with HTTP 200. The reply carries a new UpdateToken and a RuleGroupResponse whose `EncryptionConfiguration` is `{"KeyId": "<the key ARN that names no key>", "Type": "CUSTOMER_KMS"}` — the emulator stores the dangling key id as the group's encryption key and consumes the update token. No KMS lookup happens at all.

Why: a caller that mistypes or pastes a stale key ARN is told the rule group is now encrypted under a customer key that does not exist. Against AWS the call fails fast and the resource is untouched; against the emulator the resource is mutated, its update token is burned, and the error-handling branch of the caller (which expects InvalidRequestException "Given KMS key is misconfigured.") is never exercised — so a key-rotation or re-encryption workflow that validates its inputs by trying the call reads success for a configuration AWS rejects.

Fix: UpdateRuleGroup's validation in the operation's handler (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/update_rule_group.rs) must resolve a CUSTOMER_KMS EncryptionConfiguration.KeyId against the KMS service before any state change, and raise the modelled InvalidRequestException with the fixed sentence when it names no usable key — leaving the stored encryption configuration, rule group body and UpdateToken unchanged. The same resolution belongs on the other EncryptionConfiguration-bearing writers of this crate.

Traces: kms__network-firewall.update-rule-group-unknown-customer-key-rejected.

## Evidence
Expected: UpdateRuleGroup with EncryptionConfiguration={'Type': 'CUSTOMER_KMS', 'KeyId': '<arn:aws:kms:<region>:<account>:key/<uuid of no key>>'} is refused with HTTP 400, code 'InvalidRequestException', message 'Given KMS key is misconfigured.' (fixed text, no request-derived part); the rule group still reads EncryptionConfiguration {'KeyId': 'AWS_OWNED_KMS_KEY', 'Type': 'AWS_OWNED_KMS_KEY'} and the same UpdateToken.
Actual: HTTP 200. AssertionError: expected the call to be refused, but it succeeded: {'UpdateToken': '<new token>', 'RuleGroupResponse': {..., 'RuleGroupStatus': 'ACTIVE', 'EncryptionConfiguration': {'KeyId': 'arn:aws:kms:<region>:<account>:key/<nonexistent uuid>', 'Type': 'CUSTOMER_KMS'}, ...}} — the dangling key id is stored and the update token is replaced.

## Steps to Reproduce
1. nfw.create_rule_group(RuleGroupName=<name>, Type='STATEFUL', Capacity=10, RuleGroup={'RulesSource': {'RulesString': 'alert icmp 10.50.0.0/16 any -> 192.0.2.0/24 any (msg:"ping out"; sid:7301; rev:1;)'}}) and note the ARN.
2. nfw.describe_rule_group(RuleGroupArn=<arn>) — EncryptionConfiguration reads AWS_OWNED_KMS_KEY; keep its UpdateToken.
3. Build a key ARN in this account and Region whose uuid names no key: arn:aws:kms:<region>:<account>:key/<random uuid>.
4. nfw.update_rule_group(RuleGroupArn=<arn>, UpdateToken=<token>, RuleGroup=<same body>, EncryptionConfiguration={'Type': 'CUSTOMER_KMS', 'KeyId': <that ARN>}).
5. Observe a 200 with the dangling KeyId echoed, instead of 400 InvalidRequestException 'Given KMS key is misconfigured.'; re-describe and observe the encryption configuration and update token changed.
