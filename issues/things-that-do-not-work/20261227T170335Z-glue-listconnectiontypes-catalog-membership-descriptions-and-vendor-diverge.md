Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-list-connection-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-list-connection-types glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|ListConnectionTypes|2xx->2xx|$.ConnectionTypes[*]
Issue-Key: glue|ListConnectionTypes|2xx->2xx|$.ConnectionTypes[*].LogoUrl
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# Glue ListConnectionTypes catalog membership, descriptions and Vendor diverge from AWS

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectionTypes

## Description
ListConnectionTypes answers 200 but publishes a different connection-type registry from the one Glue serves: a different membership and ordering, per-entry Descriptions written by the emulator, and no Vendor.

Cause 1 of 2: the full catalog read diverges at nearly every index (fixture glue-catalog-list-connection-types, step task#1).
AWS: Smithy: ListConnectionTypes -> ListConnectionTypesResponse.ConnectionTypes (list of ConnectionTypeBrief {ConnectionType, DisplayName, Vendor, Description, Categories, Capabilities, LogoUrl, ConnectionTypeVariants}), paginated with MaxResults 1-100. Recorded behavior shows a catalog of 203+ briefs ordered by ConnectionType, each carrying the connector vendor's own Description (for example the Amplitude brief describes the events, user/event properties and saved audience segments the connector brings into Glue).
Emulator: the replayed page diverges on indices 3 through 202 - the registry is a different set, and each brief it does serve carries a templated Description ('Connection Type for AMPLITUDE') in place of the connector's own.
Why: a client that enumerates supported connection types to decide what it may create, or that renders the connector picker from this list, sees connectors AWS does not offer and misses connectors it does, and never sees the real descriptions.
Fix: the connection-type registry the ListConnectionTypes handler reads (the same table DescribeConnectionType drills into), not the serializer.
Traces: glue-catalog-list-connection-types#task#1.

Cause 2 of 2: the first page is misordered and omits Vendor (fixture glue-connection-type-catalog, step task#1).
AWS: recorded behavior shows ConnectionTypes[1] = the ASANA brief, carrying Vendor 'ASANA', Categories ['SAAS'] and the vendor Description 'Asana is a work management platform used by individuals and teams to track tasks and deliverables in one place.'
Emulator: ConnectionTypes[1] is the ADYEN brief with Categories ['REST'], Description 'Connects to the Adyen payment platform.' and no Vendor member at all; every following index is shifted by the same membership difference.
Why: Vendor is how a client groups or filters connectors by provider; a brief without it, at an index that does not match, breaks both index-based and vendor-based consumption.
Fix: same registry - populate Vendor and the published ordering.
Traces: glue-connection-type-catalog#task#1.

Not filed as a cause: the per-brief LogoUrl also differs (AWS serves the logo from its logo CDN, the emulator serves 'https://<emulator-host>:<port>/connection-types/<TYPE>.svg'). The host and port there are environment-specific and are not a requirement, so that difference alone is not treated as a defect here; it is mentioned only because it appears in the same clusters.

## Evidence
Replay: both clusters are service=glue|ListConnectionTypes|status=200->200, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty.

glue-catalog-list-connection-types#task#1, divergence_key keys span $.ConnectionTypes[3] .. $.ConnectionTypes[202]:
  $.ConnectionTypes[3]: missing - expected the AMPLITUDE brief with Description "Bring your Amplitude product-analytics definitions into AWS Glue: the events you track and how they're categorized, the user and event properties you collect, and your saved audience segments (behavioral cohorts)...", got a brief whose Description is 'Connection Type for Amplitude'
  $.ConnectionTypes[4]: missing - expected the AMPLITUDE-EXPERIMENT brief

glue-connection-type-catalog#task#1, divergence_key keys = $.ConnectionTypes[1], $.ConnectionTypes[1].LogoUrl, $.ConnectionTypes[2].LogoUrl .. $.ConnectionTypes[9].LogoUrl:
  $.ConnectionTypes[1]: value_mismatch - expected {'ConnectionType': 'ASANA', 'DisplayName': 'Asana', 'Vendor': 'ASANA', 'Categories': ['SAAS'], 'Description': 'Asana is a work management platform used by individuals and teams to track tasks and deliverables in one place.', ...}, got {'ConnectionType': 'ADYEN', 'DisplayName': 'Adyen', 'Description': 'Connects to the Adyen payment platform.', 'Categories': ['REST'], ...} with no Vendor member

Smithy: ConnectionTypeBrief declares Vendor (length 1-128); the emulator's briefs omit it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture glue-catalog-list-connection-types step task#1 (full catalog read) and fixture glue-connection-type-catalog step task#1 (first page).
3. Each step calls Glue ListConnectionTypes and compares ConnectionTypes against the recording.
4. Observe the membership/order difference starting at index 1, the templated per-entry Description, and the missing Vendor member.
