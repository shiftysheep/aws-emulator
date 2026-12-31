Issue-Source: trace-sweep-divergence
Issue-Trace: grafana-workspace-endpoint-is-a-bare-host
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: grafana-workspace-endpoint-is-a-bare-host grafana-create-workspace-kms-key-id-pattern-rejected grafana-create-workspace-organization-role-name-length-rejected grafana-create-workspace-tag-key-length-rejected grafana-create-workspace-tag-value-length-rejected
Issue-Shape-Id: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Key: grafana|DescribeWorkspace|2xx->2xx|$.workspace.endpoint
Issue-Key: grafana|CreateWorkspace|4xx->2xx|$.workspace.endpoint
Issue-Related: 20261230T095437Z-grafana-createworkspace-and-disassociatelicense-accept-or-misword-refusals.md
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 9b33fe85146bd3bbe46eba4fc9a11b4454790ee6

# grafana publishes workspace.endpoint at a host the emulator is not reached on

> _Note: this issue was identified against the code base at commit `9b33fe85146bd3bbe46eba4fc9a11b4454790ee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeWorkspace

## Description
Two causes found by replaying the wire fixture corpus (simparity-wire-aws-v1) against the grafana emulator. They share one fault: every workspace projection the control plane serves announces `workspace.endpoint` as a host this emulator does not answer on, so the value the member exists to carry — an address a client dials — leads nowhere. The two causes are the two operations that publish the member and each has its own publication path, so close both before submitting.

--- Cause 1 of 2: DescribeWorkspace publishes workspace.endpoint on a host the emulator is not reached on. Fixture grafana-workspace-endpoint-is-a-bare-host, step task#3.
AWS: Smithy — DescribeWorkspace (GET /workspaces/{workspaceId}, http code 200) returns the @required member `workspace` of WorkspaceDescription; WorkspaceDescription$endpoint targets Endpoint (string, @length 1..2048) and is documented "The URL that users can use to access the Grafana console in the workspace". The model states nothing further, so the rest is recorded behavior only: the value is a BARE HOST (no scheme, no path) whose label structure is `<workspaceId>.<workspace-endpoint-label>.<region>.<dns-suffix>`, that name resolves, and the workspace's native Grafana HTTP API answers requests addressed to it. The requirement has two halves — the label structure the member carries AND the fact that a client of the serving endpoint can reach it. On the real service both hold at once because the published name is a name the service itself answers.
Emulator: the emulator serves HTTP 200 with the correct label structure but publishes the REAL SERVICE's DNS name verbatim, which is not one of the hosts this emulator is reached on and for which it registers no per-resource listener. Replay verdict on this step is `$.workspace.endpoint: host_not_own` — the status and every other asserted member match; the only divergence is that the announced host is not the emulator's own. The module `src/state/announced_endpoint.rs` documents the opposite ("this emulator answers that name"), so the composition is right and the registration of that host as one the emulator is reached on is what is missing.
Why: `endpoint` is the one value a client follows. A client that reads it and dials it — a resolver, an SNI/Host header, a link, or `GET <endpoint>/api/org` with a workspace API key or service-account bearer token — leaves this emulator entirely: resolution lands outside the process (or at the real AWS zone), so the Grafana HTTP API this emulator does implement (`crate::service::workspace_api`) is unreachable through the address its own control plane handed out, and workspace API keys and service-account tokens can be minted but never used. On a real account the identical client code reaches the workspace.
Fix: the announced-endpoint composition and its publication for this service — `src/state/announced_endpoint.rs` (`workspace_endpoint`, which composes the AWS name, alongside `announced_authority`/`workspace_endpoint_path`, which compose the reachable one), with `src/state/published_names.rs` and the mount in `src/service.rs`. Either bind/declare the announced workspace host as a per-resource listener host of this emulator so the published name IS one of its own hosts while keeping the `<workspaceId>.<label>.<region>.<suffix>` structure clients parse, or publish this emulator's own reached authority plus the workspace endpoint path it already serves. Whichever is chosen, the single value `endpoint` carries must be both correctly shaped and dialable by a customer of the emulator.
Traces: grafana-workspace-endpoint-is-a-bare-host#task#3.
Related open issue, which does NOT cover this: 20261231T010206Z-grafana-workspace-endpoint-is-announced-at-a-host-the.md describes the same root cause from the BEHAVIORAL corpus (Issue-Corpus: simparity-behavioral-aws-v1) and carries only behavioral check ids — it holds no wire fixture/step replay key, which is why this wire divergence is reported as unowned and is filed here with the binding a fixer needs to confirm the fix on the wire corpus.

--- Cause 2 of 2: the CreateWorkspace 202 response publishes the same unreachable host in workspace.endpoint. Fixture grafana-create-workspace-kms-key-id-pattern-rejected, step task#1.
AWS: Smithy — CreateWorkspace (POST /workspaces, http code 202) returns the @required member `workspace` of WorkspaceDescription, i.e. the SAME Endpoint member, with the same documented meaning. Recorded behavior only for the reachability half, exactly as in cause 1: whatever host the create response announces is a host the service answers on.
Emulator: the create-path projection publishes `<workspaceId>.<label>.<region>.<suffix>` on the real-service zone, and replay reports `$.workspace.endpoint: host_not_own` on the create response as well (expected: no endpoint at all on this step, since AWS refuses this request before creating anything — see the note below). So the defect is not confined to the read path: it is present in every projection of a workspace, and fixing only DescribeWorkspace would leave a client that uses the create response's endpoint — the normal flow — still dialing a host the emulator does not answer on.
Why: a caller that creates a workspace and immediately uses the returned endpoint (rather than re-reading it with DescribeWorkspace) never reaches the workspace's Grafana API, for the same reason as cause 1. The create path is the first and most common place the value is read.
Fix: the same component as cause 1 — whatever makes the published host one the emulator is reached on must be applied to the WorkspaceDescription projection used by the CreateWorkspace handler, not only to DescribeWorkspace's.
Traces: grafana-create-workspace-kms-key-id-pattern-rejected#task#1 (cluster representative; the cluster's other members are grafana-create-workspace-organization-role-name-length-rejected#task#1, grafana-create-workspace-tag-key-length-rejected#task#1 and grafana-create-workspace-tag-value-length-rejected#task#1).
Not filed here, already owned: this same step ALSO diverges on status/message/errortype — AWS refuses these four CreateWorkspace requests with HTTP 400 and a ValidationException-class body while the emulator answers 202 and creates the workspace. That half is cause 1 of the open issue 20261230T095437Z-grafana-createworkspace-and-disassociatelicense-accept-or-misword-refusals.md, which carries exactly this fixture and step as its Issue-Trace/Issue-Step. Do not re-file it; this issue is about the endpoint host only. (The endpoint divergence is nevertheless real and independent: once the 400 is restored on these four fixtures no endpoint is published at all on this step, but every accepted CreateWorkspace still publishes the unreachable host.)

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator: 13 fixtures replayed, 37 steps, 30 passed, 7 mismatched, score 81.1%, bootstrap_signal false. All 7 mismatched steps are grafana and cluster into 4 divergences; 2 of them are owned by an open issue, and the 2 below are net-new.

Cause 1 — grafana-workspace-endpoint-is-a-bare-host#task#3 (DescribeWorkspace), divergence_key service=grafana|DescribeWorkspace|status=200->200|keys=$.workspace.endpoint:
  status matches (200 both sides) and the endpoint's LABEL STRUCTURE matches; the verdict is `$.workspace.endpoint: host_not_own` — the announced host is not one the emulator is reached on and no per-resource listener is registered for it.
  recorded/announced value in this run: 'g-0000000001.grafana-workspace.us-west-2.amazonaws.com' (the workspace id, region and DNS suffix are this run's values and are not themselves the requirement; the requirement is the `<workspaceId>.<workspace-endpoint-label>.<region>.<suffix>` structure AND that the host be one the emulator answers on).

Cause 2 — grafana-create-workspace-kms-key-id-pattern-rejected#task#1 (CreateWorkspace), divergence_key service=grafana|CreateWorkspace|status=400->202|keys=$.message,$.workspace.endpoint,$headers.x-amzn-errortype,status, affected_count 4:
  `$.workspace.endpoint: host_not_own (expected None, got 'g-0000000001.grafana-workspace.us-west-2.amazonaws.com')` — the create response announces the same host the emulator is not reached on.
  the rest of this cluster's detail (`status: expected 400, got 202`, `$.message: missing (expected 'KMS key <kmsKeyId> not found')`, `$headers.x-amzn-errortype: missing`) is already carried by open issue 20261230T095437Z-grafana-createworkspace-and-disassociatelicense-accept-or-misword-refusals.md, which names this exact fixture and step; only the endpoint key is net-new.
  other cluster members: grafana-create-workspace-organization-role-name-length-rejected#task#1, grafana-create-workspace-tag-key-length-rejected#task#1, grafana-create-workspace-tag-value-length-rejected#task#1.

## Steps to Reproduce
Boot the emulator with grafana registered and replay the wire corpus (replay_wire_corpus), or by hand:

Cause 1: POST /workspaces (CreateWorkspace) with accountAccessType=CURRENT_ACCOUNT, permissionType=CUSTOMER_MANAGED, authenticationProviders=[SAML] and a workspaceRoleArn; then GET /workspaces/{workspaceId} (DescribeWorkspace) with the returned id. Read $.workspace.endpoint and dial it (for example `GET https://<endpoint>/api/org` with a workspace API key or service-account token as `Authorization: Bearer <key>`), as a customer of the emulator's serving endpoint would. Expected: the host is one the emulator answers on, so the request reaches the workspace's Grafana HTTP API. Observed: the published host is the real-service DNS name, which this emulator is not reached on and registers no listener for — replay rejects it as host_not_own and no request can be addressed to the workspace.

Cause 2: read $.workspace.endpoint from the CreateWorkspace 202 response itself (do not re-read with DescribeWorkspace) and dial it the same way. Observed: the same non-own host. On fixture grafana-create-workspace-kms-key-id-pattern-rejected#task#1 the emulator reaches this 202 only because it also fails to refuse the request with HTTP 400 (already filed separately); the endpoint defect reproduces on any CreateWorkspace the emulator accepts.
