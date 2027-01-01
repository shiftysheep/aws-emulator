Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-catalog-list-available-metered-products
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-catalog-list-available-metered-products deadline-license-endpoint-lifecycle
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListAvailableMeteredProducts|2xx->2xx|$.meteredProducts[*]
Issue-Key: deadline|GetLicenseEndpoint|2xx->2xx|$.dnsName
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 8cc0625f5c17b83eddbc3d5a2e511f1a3c6ff779

# deadline license-plane reads diverge: metered-product catalog tail and license-endpoint dnsName

> _Note: this issue was identified against the code base at commit `8cc0625f5c17b83eddbc3d5a2e511f1a3c6ff779`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableMeteredProducts,GetLicenseEndpoint

## Description
Two distinct causes, both in how the deadline emulator reports LICENCE-PLANE facts (what can be metered, and where a licence client dials). Both answer HTTP 200 with a body whose payload diverges from the recording. A fixer must close BOTH before submitting.

=== Cause 1 of 2: ListAvailableMeteredProducts publishes the wrong tail of the metered-product catalog (fixture deadline-catalog-list-available-metered-products, step task#1) ===

AWS: Smithy: ListAvailableMeteredProducts -> GET /2023-10-12/metered-products, output member meteredProducts (required, MeteredProductSummaryList); MeteredProductSummary members productId (required, pattern ^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$), family (required, BoundedString len 1..64), vendor (required, len 1..64), port (required, PortNumber range 1024..65535). WHICH rows the published catalog contains is not in the model — recorded behavior only. The recording shows the catalog published as one contiguous run per application family, each row reporting that family's vendor and that family's single licence-server port. Its first 29 rows (families nuke, maya, arnold, houdini, karma, mantra) are served correctly; from index 29 on, the published families, their release sets and their ports all diverge. The recording publishes, among others: an autodesk 3dsmax family on port 2704 carrying releases 2025 and 2026; a maxon redshift family on port 7054 carrying releases 2025, 2026 and 2027; a maxon cinema4d family on port 7057 carrying releases 2025, 2026 and 2027; and a maxon redgiant family on port 7055 (release 2025 at index 37) which the emulator does not publish at all.

Emulator: the listing's tail is built from a different, smaller and mis-ported table. Replay reports, index by index: $.meteredProducts[29] expected {productId 3dsmax-2025, family product-3dsmax, vendor autodesk, port 2704} but got {3dsmax-2024, product-3dsmax, autodesk, port 2702}; [30] expected 3dsmax-2026 (port 2704), got 3dsmax-2025 (port 2702); [31] expected redshift-2025 (product-redshift, maxon, port 7054), got cinema4d-2024 (product-cinema4d, maxon, port 5057); [32] expected redshift-2026 (port 7054), got cinema4d-2025 (port 5057); [33] expected redshift-2027 (port 7054), got katana-7 (product-katana, foundry, port 6101); [34] expected cinema4d-2025 (port 7057), got redshift-3.5 (product-redshift, maxon, port 5054); [35] expected cinema4d-2026 (port 7057), got vray-6 (product-vray, chaos, port 30304); [36] expected cinema4d-2027 (port 7057), got vray-7; [37] expected redgiant-2025 (product-redgiant, maxon, port 7055), got None — the emulator's list has already run out. So three independent errors compound: a wrong licence port per affected family (3dsmax announced on 2702, which is maya's port, instead of 2704; redshift on 5054 instead of 7054; cinema4d on 5057 instead of 7057), a wrong release set per affected family (3dsmax/cinema4d publish an older pair ending at 2025 instead of the recorded 2025..2026 / 2025..2027; redshift publishes only 3.5 instead of the 2025..2027 line), and at least one whole family (redgiant) missing, which also shortens the page and shifts every later index.

Why: a client reads two things off a catalog row — the family it groups and filters by, and the port it configures its renderer's licence client with. A renderer configured from this listing dials the wrong licence-server port for 3dsmax, redshift and cinema4d and never reaches the licence plane. A release the listing omits is a release a client cannot discover and therefore cannot ask a license endpoint to meter, so AddMeteredProduct for redgiant-2025, redshift-2026 or cinema4d-2027 is unreachable through the documented discovery path. Because a missing family also shortens the page, every index past it shifts and a client that pages or indexes the catalog reads a different product than AWS returns at the same position.

Fix: the published catalog table behind the operation's handler — the family rows (application, vendor, port, releases) that ListAvailableMeteredProducts pages and that available_metered_product answers single-id lookups from. Correct each affected family's licence port, extend each one's release list to the releases the recording publishes, and add the missing family so the run ordering and page length match. The handler's paging itself is fine: rows 0..28 replay clean.

Traces: deadline-catalog-list-available-metered-products#task#1 (ListAvailableMeteredProducts, 200 vs 200, nine diverging keys $.meteredProducts[29]..[37]). Catalog source: services/service-com-amazonaws-deadline-deadline/src/state/metered_products.rs, AVAILABLE_METERED_PRODUCT_FAMILIES (lines 162-229); paged by services/service-com-amazonaws-deadline-deadline/src/ops/list_available_metered_products.rs lines 164-182.

=== Cause 2 of 2: GetLicenseEndpoint announces a dnsName at a host the emulator is not reached on (fixture deadline-license-endpoint-lifecycle, step task#8) ===

AWS: Smithy: GetLicenseEndpoint -> GET /2023-10-12/license-endpoints/{licenseEndpointId}, output member dnsName -> DnsName (plain string, no length or pattern constraint); AWS reports there the host a licence client resolves and then DIALS to reach that endpoint's licence plane. The generated host name itself is environment-specific and is NOT a requirement — the fixture asserts it as <shaped-not-asserted>. What IS required is that the announced host be one the serving endpoint actually answers for: on AWS the name resolves to the interface VPC endpoint that serves the licence plane, so a client that resolves and dials it reaches the licence plane.

Emulator: it announces a name in a zone it does not answer for. Replay verdict for $.dnsName is host_not_own: the emulator, reached on its data listener (port 44291 in this run), returned a name of the form vpce-<17 hex>-<8 hex>.vpce-svc-<17 hex>.<region>.vpce.localhost — i.e. a multi-label subdomain of the RFC 6761 loopback zone, with no port. The shape of the name is right; the authority is not. Resolvers do not generally answer arbitrary names BELOW `localhost`, and even where one does, a client dialling the returned name reaches the default HTTP(S) port rather than the port the emulator's listener is bound to. The name is derived from the served base's authority, so whenever the emulator is served at an address literal, a wildcard address, a bracketed IPv6 literal, or on no port at all, the zone collapses to the loopback zone and the announced name stops naming the host the client actually reached the emulator on.

Why: dnsName is the one field in the response a licence client is supposed to act on. A client that resolves and dials it gets NXDOMAIN or a connection to the wrong port, so the licence plane of a license endpoint is unreachable through the documented path even though CreateLicenseEndpoint/GetLicenseEndpoint report the endpoint READY. The failure surfaces inside the client's licence stack as a resolution or connect error rather than as an AWS error, so it is not diagnosable from the API responses.

Fix: the license-endpoint dnsName composition in the service's state — the zone half of the announced name. It must announce the authority the emulator is actually reached on (the served host AND, where the client must dial it, the served port), not a synthetic multi-label name under the loopback zone; the VPC-endpoint-shaped labels derived from the endpoint id and the signing Region can stay. The module's own unit tests only assert the name's SHAPE and that it ends in `.vpce.<zone>`, which is why this passes in-crate while diverging on the wire.

Traces: deadline-license-endpoint-lifecycle#task#8 (GetLicenseEndpoint, 200 vs 200, key $.dnsName, verdict host_not_own). Source: services/service-com-amazonaws-deadline-deadline/src/state/license_endpoint_dns.rs, license_endpoint_dns_name (lines 71-84) and announced_zone (lines 117-121), which defers to service_common::data_plane_addressing::announced_zone_of_authority.

Neither cause is covered by an already-open issue. The only open deadline wire issue, 20261218T051530Z-deadline-getsessionaction-serializes-date-time-timestamps-without-the.md, owns the GetSessionAction timestamp-fraction divergence from the same replay and is unrelated to both causes here; the two open cloudformation__deadline issues concern unregistered AWS::Deadline::* resource types, not these response payloads.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200, data listener :44291; 721 steps, 679 passed, score 94.2%). Three divergence clusters, one of which is already owned by an open issue; the two below are net-new.

Cause 1 — fixture deadline-catalog-list-available-metered-products, step task#1, service deadline, operation ListAvailableMeteredProducts, verdict mismatch, expected_status 200, actual_status 200, affected_count 1:
  $.meteredProducts[29]: missing (expected {'productId': '3dsmax-2025', 'family': 'product-3dsmax', 'vendor': 'autodesk', 'port': 2704}, got {'productId': '3dsmax-2024', 'family': 'product-3dsmax', 'vendor': 'autodesk', 'port': 2702})
  $.meteredProducts[30]: missing (expected {'productId': '3dsmax-2026', ... 'port': 2704}, got {'productId': '3dsmax-2025', ... 'port': 2702})
  $.meteredProducts[31]: missing (expected {'productId': 'redshift-2025', 'family': 'product-redshift', 'vendor': 'maxon', 'port': 7054}, got {'productId': 'cinema4d-2024', 'family': 'product-cinema4d', 'vendor': 'maxon', 'port': 5057})
  $.meteredProducts[32]: missing (expected {'productId': 'redshift-2026', ... 'port': 7054}, got {'productId': 'cinema4d-2025', ... 'port': 5057})
  $.meteredProducts[33]: missing (expected {'productId': 'redshift-2027', ... 'port': 7054}, got {'productId': 'katana-7', 'family': 'product-katana', 'vendor': 'foundry', 'port': 6101})
  $.meteredProducts[34]: missing (expected {'productId': 'cinema4d-2025', ... 'port': 7057}, got {'productId': 'redshift-3.5', 'family': 'product-redshift', 'vendor': 'maxon', 'port': 5054})
  $.meteredProducts[35]: missing (expected {'productId': 'cinema4d-2026', ... 'port': 7057}, got {'productId': 'vray-6', 'family': 'product-vray', 'vendor': 'chaos', 'port': 30304})
  $.meteredProducts[36]: missing (expected {'productId': 'cinema4d-2027', ... 'port': 7057}, got {'productId': 'vray-7', ... 'port': 30304})
  $.meteredProducts[37]: missing (expected {'productId': 'redgiant-2025', 'family': 'product-redgiant', 'vendor': 'maxon', 'port': 7055}, got None)
Indices 0..28 (families nuke, maya, arnold, houdini, karma, mantra) matched, so the defect is confined to the catalog's tail.
Emulator-side source of the served rows: AVAILABLE_METERED_PRODUCT_FAMILIES publishes 3dsmax/autodesk/port 2702/releases [2024, 2025], cinema4d/maxon/port 5057/releases [2024, 2025], katana/foundry/6101/[7], redshift/maxon/5054/[3.5], vray/chaos/30304/[6, 7], and no redgiant family at all.

Cause 2 — fixture deadline-license-endpoint-lifecycle, step task#8, service deadline, operation GetLicenseEndpoint, verdict mismatch, expected_status 200, actual_status 200, affected_count 1:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'vpce-2ae716b3930160fbf-d92c60a7.vpce-svc-b3f714ffa5b82f2e5.us-west-2.vpce.localhost')
Expected: a dnsName whose host is one the emulator answers for and a client can resolve and dial (the literal labels are not asserted). Actual: a multi-label name under the RFC 6761 loopback zone, carrying no port, which is not the authority the emulator was reached on.

## Steps to Reproduce
Boot the emulator from this checkout and replay the deadline fixtures of trace set simparity-wire-aws-v1.

Cause 1 — fixture deadline-catalog-list-available-metered-products, step task#1:
  1. GET /2023-10-12/metered-products on the deadline management endpoint with no nextToken and the default maxResults (100), signed for us-west-2.
  2. Read $.meteredProducts. Rows 0..28 match the recording. From row 29 on they diverge: compare each row's productId, family, vendor and port against the recording.
  3. Observe that the autodesk 3dsmax family is served on port 2702 instead of 2704 and stops at release 2025 instead of 2026; the maxon redshift family is served on port 5054 with only release 3.5 instead of port 7054 with releases 2025..2027; the maxon cinema4d family is served on port 5057 with releases 2024..2025 instead of port 7057 with releases 2025..2027; and the maxon redgiant family (port 7055, release 2025 at index 37) is absent, so the page is short and every index past the first divergence is shifted.

Cause 2 — fixture deadline-license-endpoint-lifecycle, step task#8:
  1. CreateLicenseEndpoint and let it reach READY.
  2. GET /2023-10-12/license-endpoints/{licenseEndpointId} (GetLicenseEndpoint), signed for us-west-2.
  3. Read $.dnsName. It comes back as vpce-<hex>-<hex>.vpce-svc-<hex>.us-west-2.vpce.localhost — a name under the loopback zone rather than the authority the emulator is reached on, and with no port.
  4. Try to resolve and dial that name as a licence client would: it does not resolve (or, where a resolver answers names below `localhost`, it connects to the default HTTP(S) port rather than the emulator's data listener), so the licence plane of a READY endpoint is unreachable.
  5. The same divergence appears for any served base that is an address literal, a wildcard address, a bracketed IPv6 literal, or a base with no port, because the announced zone collapses to the loopback zone in all of those cases.
