Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wickr.consent-popup-close-label-over-twenty-characters-rejected wickr.read-receipt-status-is-stored-as-its-mode-number wickr.read-receipt-status-outside-its-modes-rejected wickr.network-tags-merge-overwrite-and-untag wickr.delete-bot-non-numeric-bot-id-rejected wickr.security-group-federation-mode-outside-values-rejected wickr.security-group-lockout-threshold-at-or-below-device-threshold-rejected wickr.security-group-lockout-update-keeps-other-settings
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr.consent-popup-close-label-over-twenty-characters-rejected|run#11|AssertionError|raise AssertionError(f"the 20-character label never read back; stored popup {stored!r}")
Issue-Key: wickr.read-receipt-status-is-stored-as-its-mode-number|run#7|AssertionError|assert initial.get("readReceiptConfig.status") == ("0", "int"), (
Issue-Key: wickr.read-receipt-status-outside-its-modes-rejected|run#9|AssertionError|raise AssertionError(f"ENABLED never read back as mode 1; last read {stored!r}")
Issue-Key: wickr.network-tags-merge-overwrite-and-untag|run#10|AssertionError|assert start == {"sim2real": CHECK, "tier": "initial"}, f"create-time tags read back {start!r}"
Issue-Key: wickr.delete-bot-non-numeric-bot-id-rejected|run#16|AssertionError|assert (code, status) == ("BadRequestError", 400), (
Issue-Key: wickr.security-group-federation-mode-outside-values-rejected|run#9|AssertionError|assert stored in (0, 1, 2), f"a new group reads federationMode {stored!r}, expected one of 0, 1, 2"
Issue-Key: wickr.security-group-lockout-threshold-at-or-below-device-threshold-rejected|_thresholds#8|KeyError|return settings["lockoutThreshold"], settings["forceDeviceLockout"]
Issue-Key: wickr.security-group-lockout-update-keeps-other-settings|run#14|KeyError|old_threshold = before["securityGroupSettings"]["lockoutThreshold"]
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# wickr: network-settings and security-group projections diverge — consentPopup flattened, readReceipt mode as a name, a service-set resourceArn tag, DeleteBot refusal class, and no security-group setting defaults

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkSettings, GetSecurityGroup, ListTagsForResource, DeleteBot

## Description
Five net-new root causes in the Wickr Admin API emulator, all grounded in failing behavioral checks of this suite. They are independent and each must be closed on its own. (The sixth failure in this suite, wickr.update-security-group-renames-and-sets-lockout-threshold, is the UNIMPLEMENTED UpdateSecurityGroup stub and is ALREADY FILED — not part of this issue.)

Cause 1 of 5: GetNetworkSettings reports the consent popup as four dot-path leaves instead of one `consentPopup` setting (checks: wickr.consent-popup-close-label-over-twenty-characters-rejected).
AWS: Smithy models NetworkSettings$consentPopup as a ConsentPopupConfig structure (members enabled @required, header @length max 100, content @length max 5000, closeButtonLabel @length max 20, documented default "Acknowledge"), and GetNetworkSettings answers a SettingsList of Setting{optionName,value,type} where "the current value of the setting as a string". Recorded behavior: the popup a network has configured is reported as ONE entry whose optionName is the member name `consentPopup` and whose value is the popup document serialized as JSON (so a client parses value and reads enabled/header/content/closeButtonLabel out of it).
Emulator: src/state.rs flattens the record into four separate options — `consentPopup.enabled`, `consentPopup.header`, `consentPopup.content`, `consentPopup.closeButtonLabel` (NetworkSettingsRecord::settings_view, state.rs around the OPTION_CONSENT_POPUP_* constants). No setting named `consentPopup` is ever emitted, so a client looking for that option finds nothing: the check read the popup back as None after an UpdateNetworkSettings that set a 20-character closeButtonLabel.
Why: a client that configures a consent popup cannot read its own configuration back — the option name it wrote under (`consentPopup`) is absent from the settings list, so round-tripping, drift detection and "is the popup enabled" checks all see an unconfigured network.
Not reached by the check because it stopped on the read-back above, so filed as part of this cause rather than separately: the same check then requires a closeButtonLabel of 21 characters to be refused 400 with error code `BadRequestException` and message `Invalid request body` (both entirely fixed text — nothing of the request appears in it), with the stored 20-character label left in place. Hypothesis: a 21-character label is currently refused by the modeled @length(max:20) boundary check as a ValidationError rather than as that 400 BadRequestException.
Fix: the GetNetworkSettings/UpdateNetworkSettings settings projection — NetworkSettingsRecord::settings_view and the consentPopup leaves it writes — plus the UpdateNetworkSettings body validation for the over-length label.
Traces: wickr.consent-popup-close-label-over-twenty-characters-rejected.

Cause 2 of 5: readReceiptConfig.status is absent by default and reported as the enum NAME instead of its integer mode (checks: wickr.read-receipt-status-is-stored-as-its-mode-number, wickr.read-receipt-status-outside-its-modes-rejected).
AWS: Smithy models ReadReceiptConfig$status as the enum Status with values DISABLED, ENABLED, FORCE_ENABLED, and Setting carries {optionName, value (a string), type ("the data type of the setting value, e.g. 'boolean','string','number'")}. Recorded behavior: every network — including one nobody has configured — reports `readReceiptConfig.status`, and it reports it as the MODE NUMBER of the named status with type `int`: DISABLED→"0", ENABLED→"1", FORCE_ENABLED→"2", a brand-new network defaulting to "0"/int.
Emulator: NetworkSettingsRecord::default() leaves read_receipt_status None, so a new network reports no readReceiptConfig.status at all (the check read None where "0"/int is required); and NetworkSettingsRecord::merge stores the enum name verbatim while settings_view emits it with string_setting, so after setting ENABLED the option reads back value 'ENABLED' (observed) rather than "1" with type int.
Why: a client reading the network's read-receipt mode gets nothing for an unconfigured network and an un-parseable value for a configured one; any client that compares the stored mode numerically, or that round-trips settings it read back, breaks.
Also part of this cause and not reached by the second check (it stopped on the representation above): a status outside DISABLED/ENABLED/FORCE_ENABLED (e.g. ALWAYS) is refused 400 with error code `BadRequestException` and message `Invalid request body` — fixed text carrying no part of the request — leaving the previously stored mode untouched.
Fix: the network-settings state and its projection (NetworkSettingsRecord::default, ::merge and ::settings_view in services/service-com-amazonaws-wickr-wickradminapi/src/state.rs), plus UpdateNetworkSettings body validation of the status value.
Traces: wickr.read-receipt-status-is-stored-as-its-mode-number, wickr.read-receipt-status-outside-its-modes-rejected.

Cause 3 of 5: every network carries a service-invented `resourceArn` tag that AWS does not set (checks: wickr.network-tags-merge-overwrite-and-untag).
AWS: Smithy models NetworkTags as a map @length(max:50) of the tags the caller puts on a network, and ListTagsForResource/GetNetwork report that map. Recorded behavior: a network created with tags {sim2real: <value>, tier: initial} reads back EXACTLY those two keys — the service adds no key of its own, and the network's ARN is reported in GetNetwork$networkArn, not inside the tag set.
Emulator: state.rs seeds every network with service_set_network_tags(), inserting the fixed key `resourceArn` whose value is the network's own ARN (NETWORK_TAG_RESOURCE_ARN), and network_tags_view reports it, so ListTagsForResource answered {'tier':'initial','resourceArn':'arn:aws:wickr:<region>:<account>:network/<networkId>','sim2real':...} where only the two requested keys belong.
Why: a client that compares the tag set it wrote with the set it reads back always sees one extra key; tag-count budgets, "replace all tags" reconciliation loops, and policy checks keyed on the exact tag map all misfire, and the extra key is writable/removable so it also fabricates drift.
Fix: the network tag state — drop the service-set entry from NetworkRecord creation and from the tags projection (services/service-com-amazonaws-wickr-wickradminapi/src/state.rs service_set_network_tags / NETWORK_TAG_RESOURCE_ARN and src/state/network_tags.rs).
Traces: wickr.network-tags-merge-overwrite-and-untag.

Cause 4 of 5: DeleteBot refuses a non-numeric botId in the wrong error class and with the wrong message (checks: wickr.delete-bot-non-numeric-bot-id-rejected).
AWS: Smithy binds DeleteBot$botId as an @httpLabel BotId with @length(1,10) and pattern ^[0-9]+$, and the operation models BadRequestError (HTTP 400) for a request whose "parameters do not meet the API requirements, such as invalid field values". Recorded behavior: DELETE /networks/{networkId}/bots/{botId} with a botId holding a letter is refused 400, error code `BadRequestError`, message `Invalid botId` — fixed text naming the member only, never the submitted id — and the bot is left in place.
Emulator: the same call answered error code `ValidationError` with HTTP 400 (the boundary constraint check for the path label), which is neither the recorded code nor even the model's status for ValidationError (httpError 422), so the response is self-inconsistent as well as wrong.
Why: a client branching on the error code (retry/repair on BadRequestError vs surface-as-field-errors on ValidationError) takes the wrong branch, and the ValidationError body carries a reasons list where callers expect the single `Invalid botId` message.
Fix: DeleteBot's botId validation and refusal — services/service-com-amazonaws-wickr-wickradminapi/src/ops/delete_bot.rs (the handler must own the botId character-class refusal and answer BadRequestError 400 'Invalid botId' instead of letting the generic label-constraint path answer).
Traces: wickr.delete-bot-non-numeric-bot-id-rejected.

Cause 5 of 5: a newly created security group carries NO default securityGroupSettings, so federationMode, lockoutThreshold and forceDeviceLockout are absent (checks: wickr.security-group-federation-mode-outside-values-rejected, wickr.security-group-lockout-threshold-at-or-below-device-threshold-rejected, wickr.security-group-lockout-update-keeps-other-settings).
AWS: Smithy models SecurityGroupSettings$federationMode as an Integer whose documented values are 0 (none), 1 (federated), 2 (restricted); $lockoutThreshold as "the number of failed password attempts before a user account is locked out"; $forceDeviceLockout as "the number of failed login attempts before data stored on the device is reset. Should be less than lockoutThreshold". Recorded behavior: CreateSecurityGroup with securityGroupSettings {} yields a group whose GetSecurityGroup projection already carries the service's defaults — federationMode one of 0/1/2, forceDeviceLockout greater than 1, and lockoutThreshold strictly greater than forceDeviceLockout — i.e. a group is created fully configured, not empty.
Emulator: crate::state::requested_security_group_settings copies only the members the request named and fills the rest from Default (all None), so GetSecurityGroup on a group created with {} reports securityGroupSettings with federationMode absent (observed: None, where one of 0/1/2 is required) and no lockoutThreshold or forceDeviceLockout key at all (observed: KeyError 'lockoutThreshold' in two checks).
Why: a client cannot read a new group's effective policy, cannot compute a legal next value for lockoutThreshold (it has no device threshold to stay above), and every "read-modify-write a single setting" flow fails on a missing key rather than updating one field.
Also part of this cause and not reached, because all three checks stop on the missing defaults above: once the defaults exist, an update naming federationMode 3 or -1 must be refused with error code `BadRequestError` and message `invalid value for federationMode` (fixed text, naming the member only) — the emulator's security_group_settings_problem currently raises ValidationError with a reasons detail reading 'federationMode must be one of 0, 1, 2, got <mode>' — and a lockoutThreshold at or below forceDeviceLockout must be refused with code `ValidationError` and the fixed message `New account suspension threshold must be greater than the current device suspension threshold.`, leaving the stored thresholds unchanged.
Fix: the security-group state and its creation path — crate::state::requested_security_group_settings and SecurityGroupRecord seeding in services/service-com-amazonaws-wickr-wickradminapi/src/state.rs (used by src/ops/create_security_group.rs), plus the refusal wording in security_group_settings_problem.
Traces: wickr.security-group-federation-mode-outside-values-rejected, wickr.security-group-lockout-threshold-at-or-below-device-threshold-rejected, wickr.security-group-lockout-update-keeps-other-settings.

## Evidence
All evidence is from this suite's replay (wickr 8/17 passed, 9 failed; one of the 9 is the ALREADY FILED UpdateSecurityGroup stub).

Cause 1 — wickr.consent-popup-close-label-over-twenty-characters-rejected:
  Expected: after UpdateNetworkSettings{consentPopup:{enabled:true, header, content, closeButtonLabel:"Close this notice ok" (20 chars)}}, GetNetworkSettings carries a Setting with optionName "consentPopup" whose value parses as the popup document with closeButtonLabel == the 20-character label and enabled == true.
  Actual: AssertionError: the 20-character label never read back; stored popup None — no "consentPopup" option is emitted; the emulator emits consentPopup.enabled / .header / .content / .closeButtonLabel instead.
  Expected next (not reached): 21-character label -> (400, "BadRequestException", "Invalid request body").

Cause 2 — wickr.read-receipt-status-is-stored-as-its-mode-number:
  Expected: a brand-new network's settings contain readReceiptConfig.status == ("0", "int").
  Actual: AssertionError: expected a new network's read receipt mode to default to 0, got None.
  wickr.read-receipt-status-outside-its-modes-rejected:
  Expected: after UpdateNetworkSettings{readReceiptConfig:{status:"ENABLED"}}, readReceiptConfig.status reads "1".
  Actual: AssertionError: ENABLED never read back as mode 1; last read 'ENABLED'.
  Expected next (not reached): status "ALWAYS" -> (400, "BadRequestException", "Invalid request body") with the stored mode still "1".

Cause 3 — wickr.network-tags-merge-overwrite-and-untag:
  Expected: ListTagsForResource(arn) == {"sim2real": <check name>, "tier": "initial"} for a network created with exactly those two tags.
  Actual: AssertionError: create-time tags read back {'tier': 'initial', 'resourceArn': 'arn:aws:wickr:us-east-1:000000000000:network/10000000', 'sim2real': 'network-tags-merge-overwrite-and-untag'} — one extra service-set key. (The ARN and ids shown are this run's values; the defect is the fixed extra key `resourceArn`.)

Cause 4 — wickr.delete-bot-non-numeric-bot-id-rejected:
  Expected: DeleteBot with a botId of the same length as the real id but ending in a letter -> error code "BadRequestError", HTTP 400, message "Invalid botId"; the bot still readable by GetBot.
  Actual: AssertionError: DeleteBot with botId 'a' answered 'ValidationError'/400, expected BadRequestError/400.

Cause 5 — wickr.security-group-federation-mode-outside-values-rejected:
  Expected: GetSecurityGroup on a group created with securityGroupSettings {} reports federationMode in (0, 1, 2).
  Actual: AssertionError: a new group reads federationMode None, expected one of 0, 1, 2.
  wickr.security-group-lockout-threshold-at-or-below-device-threshold-rejected:
  Expected: securityGroupSettings carries lockoutThreshold and forceDeviceLockout, with forceDeviceLockout > 1 and lockoutThreshold > forceDeviceLockout.
  Actual: KeyError: 'lockoutThreshold' reading group["securityGroupSettings"]["lockoutThreshold"].
  wickr.security-group-lockout-update-keeps-other-settings:
  Expected: before["securityGroupSettings"]["lockoutThreshold"] exists so it can be raised by one.
  Actual: KeyError: 'lockoutThreshold'.
  Expected next (not reached): federationMode 3 / -1 -> BadRequestError "invalid value for federationMode"; lockoutThreshold == forceDeviceLockout or 1 -> ValidationError "New account suspension threshold must be greater than the current device suspension threshold."

## Steps to Reproduce
All against the emulator's Wickr Admin API endpoint in us-east-1 (the only Region this API is served from).

Cause 1:
 1. CreateNetwork(networkName=<1-20 chars>, accessLevel=STANDARD) -> networkId.
 2. UpdateNetworkSettings(networkId, settings={consentPopup:{enabled:true, header:"Retention notice", content:"...", closeButtonLabel:"Close this notice ok"}}).
 3. GetNetworkSettings(networkId) and look for a setting with optionName "consentPopup". None is present (only consentPopup.* dot-paths).
 4. Repeat step 2 with a 21-character label and observe the refusal's status/code/message.

Cause 2:
 1. CreateNetwork(...) -> networkId.
 2. GetNetworkSettings(networkId): no readReceiptConfig.status entry (AWS: value "0", type "int").
 3. UpdateNetworkSettings(networkId, settings={readReceiptConfig:{status:"ENABLED"}}); GetNetworkSettings again: value is 'ENABLED', AWS reports "1" with type "int" (FORCE_ENABLED -> "2", DISABLED -> "0").
 4. UpdateNetworkSettings with status "ALWAYS" and observe the refusal.

Cause 3:
 1. CreateNetwork(networkName=..., accessLevel=STANDARD, tags={"sim2real":"x","tier":"initial"}) -> networkId.
 2. GetNetwork(networkId) -> networkArn.
 3. ListTagsForResource(arn=networkArn): the map carries an extra "resourceArn" key equal to networkArn. GetNetwork(networkId).tags shows the same extra key.

Cause 4:
 1. CreateNetwork(...) -> networkId; ListSecurityGroups(networkId) -> default group id.
 2. CreateBot(networkId, username=<handle>, displayName=..., groupId=<default>, challenge=<policy-compliant>) -> botId (digits).
 3. DeleteBot(networkId, botId=botId[:-1] + "a") -> emulator answers ValidationError/400; AWS answers BadRequestError/400 "Invalid botId" and leaves the bot readable by GetBot.

Cause 5:
 1. CreateNetwork(...) -> networkId.
 2. CreateSecurityGroup(networkId, name=<name>, securityGroupSettings={}) -> groupId.
 3. GetSecurityGroup(networkId, groupId): securityGroupSettings has no federationMode, no lockoutThreshold and no forceDeviceLockout.
 4. (After defaults exist) UpdateSecurityGroup with federationMode 3 or -1, and with lockoutThreshold equal to forceDeviceLockout or 1, and observe the refusal code/message and that the stored values do not move.
