Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: grafana.empty-network-allow-lists-refuse-workspace-http-api grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected
Issue-Shape-Id: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Key: grafana.empty-network-allow-lists-refuse-workspace-http-api|run#9|AssertionError|assert host.split(".")[:3] == [workspace_id, "grafana-workspace", ctx.region], (
Issue-Key: grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected|run#14|AssertionError|assert re.fullmatch(under, host), (
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# Workspace endpoint is published as the emulator's own host:port instead of the workspace's <workspaceId>.grafana-workspace.<region> DNS name

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeWorkspace

## Description
Cause 1 of 1: every workspace projection publishes this emulator's own reached authority as `endpoint`, so the value carries none of the structure AWS's workspace endpoint has and a client cannot read the workspace, the service label or the Region out of it. Failing checks: grafana.empty-network-allow-lists-refuse-workspace-http-api, grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected.

NOTE — this is adjacent to, but not the same defect as, the open issue 20261231T010206Z-grafana-workspace-endpoint-is-announced-at-a-host-the.md ("Workspace endpoint is announced at a host the emulator is not reached on"). That issue's complaint was that the published value was not dialable; its replay keys recorded aborts in the harness's published-URL gate (`PublishedUrlRejected`). The published value is now dialable and those keys no longer match — replay gets past the gate and fails one assertion later, on the SHAPE of the value. That open issue itself names both halves of the requirement ("the published name IS one of its own hosts while keeping the `<workspaceId>.grafana-workspace.<region>.<suffix>` label structure clients parse"); only the dialability half was taken, and the label structure was dropped. File/close this one against the structure half.

AWS: Smithy: `WorkspaceDescription$endpoint` (target `Endpoint`, required, @length min 1 max 2048) is documented "The URL that users can use to access the Grafana console in the workspace"; `WorkspaceSummary$endpoint` carries the same value, and `WorkspaceDescription$id` is @pattern `^g-[0-9a-f]{10}$`. The model states no further constraint on the member's text, so its composition is recorded behavior only: Amazon Managed Grafana publishes the workspace's own DNS name, whose first three labels are the workspace id, the fixed label `grafana-workspace` and the Region the workspace lives in, beneath the provider's DNS suffix — `<workspaceId>.grafana-workspace.<region>.<suffix>` — with no scheme, no port and no path. The workspace id, Region and suffix are values taken from the request and the record; the `grafana-workspace` label and the label ORDER are the fixed part. The value a client dials for the native Grafana HTTP API (`GET <endpoint>/api/org` with `Authorization: Bearer <key>`) and the value it hands to anything that takes a host and nothing else (a resolver, SNI, a `Host` header, a network allow list) are this one string.

Emulator: `endpoint` is the emulator's own reached authority — a bare `host:port` such as `127.0.0.1:44849`. It has no `grafana-workspace` label, no Region label, and does not name the workspace at all; it is 15 characters of loopback address and port. `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/announced_endpoint.rs` makes this explicit: `announced_authority(ctx)` is what every projection publishes, while `workspace_endpoint(workspace_id, region)` — which composes exactly the AWS name and is unit-tested to compose it — is documented as "NOT what the control plane announces". Replay sees `AssertionError: workspace endpoint '127.0.0.1:44849'` (the host's first three labels are not `[workspaceId, "grafana-workspace", region]`) and `AssertionError: DescribeWorkspace endpoint has 15 characters, not a host under grafana-workspace`. The concrete host and port are per-run values and are not themselves the finding; the finding is that the published string is an authority of the emulator rather than a workspace DNS name of the documented shape.

Why: a client that does what the member is for gets the workspace's identity wrong in every place the endpoint is used as data rather than as a socket. It cannot derive which workspace an endpoint belongs to (the first label), cannot tell two workspaces apart — every workspace in the account publishes the SAME string, so an endpoint is no longer a per-workspace value at all — cannot place the workspace in a Region from its endpoint, and cannot use the endpoint in anything that keys on a hostname: SNI, a `Host`-based route, a TLS certificate check, a DNS allow list, or the network-access allow-list semantics these two checks exercise. Config and IaC that template `<workspaceId>.grafana-workspace.<region>` break, and a port in the value makes it unusable wherever a bare host is required. The emulator already answers the correct name: `workspace_id_at_endpoint_host` reads a workspace back out of that host and `register_published_names` resolves it to the address the Grafana HTTP API is served at — so announcing it costs no reachability.

Fix: the announced-endpoint composition and the projections that read it — `src/state/announced_endpoint.rs` (`announced_authority` vs. the already-correct `workspace_endpoint`), its callers in `crate::state::Workspace::to_description` / `to_summary`, and the name registration in `src/state/published_names.rs` with its mount in `src/service.rs`. Publish a bare host of the form `<workspaceId>.grafana-workspace.<region>.<suffix>` — the value `workspace_endpoint` already builds and this emulator already answers and resolves — keeping it dialable by a client of the emulator, instead of the process's `host:port`. The path addressing (`/_aws/grafana/<workspaceId>`) can remain as an additional route; it is not what the member carries.

Traces: grafana.empty-network-allow-lists-refuse-workspace-http-api (asserts `host.split(".")[:3] == [workspace_id, "grafana-workspace", ctx.region]` on the endpoint from DescribeWorkspace) and grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected (asserts the endpoint fullmatches a host under `grafana-workspace`). Both abort on the endpoint value before reaching the network-access gating they exist to test, so the empty-allow-list 403 and the prefix-list gating remain unverified.

## Evidence
Expected (AWS): `workspace.endpoint` from CreateWorkspace/DescribeWorkspace/ListWorkspaces is a bare host whose first three labels are the workspace's id, the fixed label `grafana-workspace`, and the Region — `<workspaceId>.grafana-workspace.<region>.<suffix>` — with no scheme, no port and no path, and which the Grafana HTTP API answers on (`GET <endpoint>/api/org` with a workspace API key or service-account token as `Authorization: Bearer <key>`).

Actual: `endpoint` is the emulator's own reached authority, a bare `host:port` carrying no workspace id, no `grafana-workspace` label and no Region. Replay:
  - grafana.empty-network-allow-lists-refuse-workspace-http-api — `AssertionError: workspace endpoint '127.0.0.1:44849'`, raised by `assert host.split(".")[:3] == [workspace_id, "grafana-workspace", ctx.region]`.
  - grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected — `AssertionError: DescribeWorkspace endpoint has 15 characters, not a host under grafana-workspace`, raised by `assert re.fullmatch(under, host)`.
The value `127.0.0.1:44849` and its length 15 are this run's host and port; the requirement is the label composition, not those values. Every workspace in the account receives the same string, so the value is not per-workspace.

Source corroboration: `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/announced_endpoint.rs` lines 84-89 publish `announced_authority(ctx)`, while lines 91-109 build the correct `<workspaceId>.grafana-workspace.<region>.amazonaws.com` in `workspace_endpoint` and document it as "NOT what the control plane announces"; lines 170-209 unit-test that composition, and `workspace_id_at_endpoint_host` / `register_published_names` already read it back and resolve it.

## Steps to Reproduce
1. CreateWorkspace with an authenticationProviders value and an IAM role the Grafana service may assume; poll DescribeWorkspace until status is ACTIVE.
2. Read `workspace.endpoint` from the DescribeWorkspace response.
   Observed: the emulator's own authority, e.g. `127.0.0.1:<port>` — no workspace id label, no `grafana-workspace` label, no Region label, and a port in a member that carries a bare host.
   Expected: `<workspaceId>.grafana-workspace.<region>.<suffix>`, i.e. `endpoint.split(".")[:3] == [workspace.id, "grafana-workspace", <region>]`.
3. Create a second workspace and compare the two `endpoint` values.
   Observed: identical strings — the endpoint does not distinguish the workspaces.
   Expected: each endpoint's first label is its own workspace id.
4. Cross-check ListWorkspaces: `workspaceSummary.endpoint` must carry the same per-workspace DNS name as DescribeWorkspace.
5. CreateWorkspaceServiceAccount + CreateWorkspaceServiceAccountToken, then `GET https://<endpoint>/api/org` with `Authorization: Bearer <token>`: the published name must still be dialable against the emulator (200 with a Grafana org payload), and must return 403 while the workspace's networkAccessControl prefixListIds and vpceIds are both empty.
