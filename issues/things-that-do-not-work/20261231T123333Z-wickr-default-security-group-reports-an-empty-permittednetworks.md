Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-delete-bot-unknown-and-created-ids
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-delete-bot-unknown-and-created-ids
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|ListSecurityGroups|2xx->2xx|$.securityGroups[*].securityGroupSettings.permittedNetworks[*]
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 19a884d483211adbd66e2e661a920a8a2e40b75d

# wickr default security group reports an empty permittedNetworks allow-list from ListSecurityGroups

> _Note: this issue was identified against the code base at commit `19a884d483211adbd66e2e661a920a8a2e40b75d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSecurityGroups

## Description
One net-new root cause in the Wickr Admin API emulator's security-group projection, from this wire corpus replay. The cluster carries neither stub_path nor owned_by.

Cause 1 of 1: the default security group a network comes into being with is reported with an EMPTY securityGroupSettings.permittedNetworks list, where the service reports that group's local-federation allow-list already populated.

AWS: Smithy (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json) binds ListSecurityGroups to GET /networks/{networkId}/security-groups with output securityGroups of SecurityGroupList; SecurityGroup$securityGroupSettings is @required and documented as "the comprehensive configuration settings that define capabilities and restrictions for members of this security group"; SecurityGroupSettings$permittedNetworks is "a list of network IDs that are permitted for local federation when federation mode is set to restricted" and targets PermittedNetworksList of NetworkId (@length 8..8, @pattern ^[0-9]{8}$). The model documents NO default for it, so the default-policy content is RECORDED BEHAVIOR ONLY: the recorded listing of a freshly created network's single default group carries a permittedNetworks list of TWO entries — the recording's entries are the literal strings '0' and '1' at positions 0 and 1 — i.e. the service's default group is created with a non-empty local-federation allow-list rather than with none. Note that those recorded entries do not satisfy the model's own 8-digit NetworkId pattern, so the wire record, not the pattern, is what the projection must reproduce; the number of entries and their values are the recorded default policy, not per-run values (they are not ids this run minted — this run's network id is an 8-digit value and no request in the fixture named a permitted network). Hypothesis: the two entries are the service's own seeded federation scopes for a new network; nothing in the model states what they denote.

Emulator: the same step answers HTTP 200 with the group present and every other settings member matching, but securityGroupSettings.permittedNetworks is the EMPTY list, so the replay reports $.securityGroups[0].securityGroupSettings.permittedNetworks[0] and [1] as missing (expected '0' and '1', got None). The emptiness is seeded at the source: crate::state::default_security_group_settings sets permitted_networks: Some(Vec::new()) ("a group permits no named network until an administrator names one"), and crate::ops::create_network stores the network's default group with exactly those settings, which crate::state::Store::security_group_view then projects unchanged into every listing and read of that group.

Why: a client that reads a network's default group to learn its effective local-federation scope — to display it, to diff it against a desired policy, or to append a network to the allow-list with a read-modify-write — sees an allow-list of length 0 where AWS reports two entries. The read-modify-write therefore WRITES AWAY the entries the service seeded, and drift detection reports the default group as permitting nothing when AWS says it permits two networks. Any assertion on the length or contents of permittedNetworks on a default group fails against the emulator while passing against AWS.

Fix: the default security-group policy in this service's state — crate::state::default_security_group_settings in services/service-com-amazonaws-wickr-wickradminapi/src/state.rs must seed permittedNetworks with the service's recorded default allow-list (the two entries the recording carries) instead of an empty Vec, so the group the network-creation path stores (src/ops/create_network.rs) carries it and the shared projection (Store::security_group_view) reports it on every listing and read. No change is needed in src/ops/list_security_groups.rs: it answers from the stored record through that shared view. Any named constant for the default allow-list belongs beside the other DEFAULT_* policy constants in src/state.rs. Related but NOT covering this: the open issue 20261230T132212Z-wickr-security-group-responses-carry-a-partial-settings.md covered the create/update/read projection of ~57 OTHER settings members (its default-policy work has landed, which is why this member is now reported alone and with no owner); this cluster is on ListSecurityGroups with its own key set and is unowned in the replay.

Traces: wickr-delete-bot-unknown-and-created-ids#setup#2.

## Evidence
All evidence is from the simparity-wire-aws-v1 replay of this checkout (125 steps, 92 passed, 33 mismatched, 0 errored, 0 blocked, 5 divergence clusters, score 73.6%, emulator_up true, bootstrap_signal false). Four of the five clusters carry owned_by and are skipped; this is the only unowned, unblocked one.

Cause 1 — fixture wickr-delete-bot-unknown-and-created-ids, step setup#2, operation ListSecurityGroups, verdict mismatch, divergence_key service=wickr|ListSecurityGroups|status=200->200|keys=$.securityGroups[0].securityGroupSettings.permittedNetworks[0],$.securityGroups[0].securityGroupSettings.permittedNetworks[1], affected_count 1, stub_path empty, owned_by empty:
  Expected: HTTP 200 with $.securityGroups[0].securityGroupSettings.permittedNetworks == ['0', '1'] (a two-entry local-federation allow-list on the network's default group).
  Actual:   HTTP 200 with that list EMPTY — replay detail: "$.securityGroups[0].securityGroupSettings.permittedNetworks[0]: missing (expected '0', got None)" and "$.securityGroups[0].securityGroupSettings.permittedNetworks[1]: missing (expected '1', got None)". Every other member of the group's securityGroupSettings matched, so the defect is confined to this one member.
  Source: services/service-com-amazonaws-wickr-wickradminapi/src/state.rs:793-839 default_security_group_settings (permitted_networks: Some(Vec::new()) at :835, with the comment "a group permits no named network until an administrator names one"); src/ops/create_network.rs:245-263 (the network's default group is stored with default_security_group_settings()); src/state.rs:1346-1367 Store::security_group_view (security_group_settings: record.settings.clone()); src/ops/list_security_groups.rs:242-249 (the listing maps each record through that view).

Smithy: ListSecurityGroups GET /networks/{networkId}/security-groups, output securityGroups: SecurityGroupList, nextToken; SecurityGroup$securityGroupSettings @required; SecurityGroupSettings$permittedNetworks -> PermittedNetworksList of NetworkId (@length 8..8, @pattern ^[0-9]{8}$), documented "A list of network IDs that are permitted for local federation when federation mode is set to restricted"; no default is modeled, so the default policy is recorded behavior only.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus). Against the Wickr Admin API endpoint in us-east-1, fixture wickr-delete-bot-unknown-and-created-ids:

1. POST /networks (CreateNetwork) with a valid networkName -> HTTP 201 and a networkId. Nothing in this step names any security-group setting.
2. GET /networks/{networkId}/security-groups (ListSecurityGroups) -> HTTP 200 carrying the single default group (isDefault true). (step setup#2.)
   Emulator: securityGroups[0].securityGroupSettings.permittedNetworks == [].
   AWS: securityGroups[0].securityGroupSettings.permittedNetworks carries the service's seeded two-entry allow-list ('0', '1' in the recording).

The same stored record is what GET /networks/{networkId}/security-groups/{groupId} on the default group reports, so confirm the fix on both the listing and the single read.
