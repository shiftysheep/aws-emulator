Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-list-connection-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-list-connection-types glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|ListConnectionTypes|2xx->2xx|$.ConnectionTypes[*]
Issue-Key: glue|ListConnectionTypes|2xx->2xx|$.ConnectionTypes[*].DocumentationUrl
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue ListConnectionTypes catalog omits entries and announces foreign documentation hosts

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectionTypes

## Description
2 causes in the ListConnectionTypes catalogue.

Cause 1 of 2: the catalogue's membership and per-entry capabilities are wrong.
AWS (recorded behavior only): ListConnectionTypes returns the connector brief for every supported type, in the service's order, each carrying `Capabilities` including `SupportsResourceRetrieval`, plus `Categories`, `ConnectionType`, `Description`, `DisplayName`, `Vendor` and `LogoUrl`.
Emulator: the list diverges from index 0 onward - the recorded second entry (ADYEN) is absent and the emulator's second entry is the recorded third (ASANA), and the divergence runs the whole length of the list (entries 0 through 190 are all reported). Every entry also omits `Capabilities.SupportsResourceRetrieval`, and `DocumentationUrl` is absent on the entries that carry one in the recording.
Why: a client enumerating supported connection types gets a list that neither matches AWS's membership nor states whether a type supports resource retrieval, so a type that exists cannot be found and a capability check reads false by omission.
Fix: the connection-type catalogue data behind the ListConnectionTypes handler (membership, order and per-entry Capabilities).
Traces: glue-catalog-list-connection-types#task#1.

Cause 2 of 2: the catalogue announces a documentation host that is not the emulator's own.
AWS: each entry's `DocumentationUrl` is served as recorded for that connector.
Emulator: `DocumentationUrl` is emitted as an absolute `https://docs.aws.amazon.com/glue/latest/dg/...` URL where the recording carries the path alone, on at least entries 2, 3, 4, 7, 8 and 9 - the replay flags these as host_not_own, i.e. the emulator hands clients an address other than the one it is reached on.
Why: a client that follows or rewrites `DocumentationUrl` is pointed off the emulator at a host that does not exist in a sealed environment.
Fix: the same catalogue data / the serializer that renders DocumentationUrl.
Traces: glue-connection-type-catalog#task#1.

## Evidence
Cause 1 - Expected `ConnectionTypes[0]` to carry `Capabilities.SupportsResourceRetrieval` and `ConnectionTypes[1]` to be ADYEN; actual `ConnectionTypes[1]` is ASANA, `SupportsResourceRetrieval` absent on every entry, `DocumentationUrl` absent on entries that carry one. Status 200 on both sides.
Cause 2 - Expected `ConnectionTypes[2].DocumentationUrl` = `/glue/latest/dg/connection-properties.html#connection-properties-azurecosmos` (and likewise for entries 3, 4, 7, 8, 9); actual `https://docs.aws.amazon.com/glue/latest/dg/connection-properties.html#connection-properties-azurecosmos`, flagged host_not_own.

## Steps to Reproduce
Replay glue-catalog-list-connection-types step task#1 and glue-connection-type-catalog step task#1: call ListConnectionTypes and diff the returned entries, their Capabilities and their DocumentationUrl against the recording.
