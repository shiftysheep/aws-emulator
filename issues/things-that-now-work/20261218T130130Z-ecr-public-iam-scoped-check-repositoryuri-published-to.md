Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action
Issue-Key: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action|run#30|AssertionError|assert _public_ecr_host(host) and path.count("/") >= 1, (
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# ECR Public (IAM-scoped check): repositoryUri published to a scoped principal is a bare host:port, not public.ecr.<domain>/<alias>/<name>

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
The one check under the `ecr-public__iam` heading fails, and it fails on the published repository URI rather than on anything about IAM. It is reported separately from the ecr-public bundle because the suite lists it under its own service heading. Both services it exercises are stood up (get_bootstrap_status: service-com-amazonaws-ecrpublic-spencerfrontendservice and service-com-amazonaws-iam-awsidentitymanagementv20100508 in the bootstrapped set, pending EMPTY), so this is a fidelity defect.

Cause count: 1.

=== Cause 1 of 1: the repositoryUri handed to the scoped principal has no ECR Public authority shape ===
AWS: Smithy com.amazonaws.ecrpublic#Repository$repositoryUri (target Url) — "The URI for the repository. You can use this URI for container image push and pull operations". The authority is the ECR Public gallery prefix: leading labels `public` then `ecr` over a non-empty domain, with no account id, no `dkr` label, no Region label and no port, followed by `/<registry alias>/<repositoryName>`. The value does not depend on which identity read it: a principal granted ecr-public:DescribeRepositories and ecr-public:CreateRepository sees the same URI the unrestricted caller does.
Emulator: the repository created and read back through the scoped client carries repositoryUri `127.0.0.1:36333/n7v9k4n5/sim2real-behav-ecrpub-iamrepo-…` — the serving socket as the authority. The alias and name path segments are right; only the authority is wrong. (The loopback address, port, alias and generated name are this run's values; the requirement is the shape of the authority plus its reachability from a client.) The IAM half of the check never gets evaluated, so whether the CreateRepository denial is scoped correctly is still unverified.
Why: a client reads this URI and uses it verbatim as an image reference or login target. A bare host:port carries no registry identity, so anything that parses an ECR Public reference — alias extraction, gallery lookup, `public.ecr.*` allow-lists in admission controllers and credential helpers — mis-parses or rejects it.
Fix: the same single helper the ecr-public issue filed alongside this one names — the published gallery authority composed in this service's state (`published_gallery_authority` / the gallery-authority-served-at pair feeding `state::registry_uri()` and `StoredRepository::as_repository()` in services/service-com-amazonaws-ecrpublic-spencerfrontendservice). Fixing it there fixes this check; this issue exists so the ecr-public__iam check is re-replayed and the IAM assertions beyond it are actually reached.
Related: the ecr-public bundle filed in this same sweep (title beginning "ECR Public: published registry authority has no public.ecr.<domain> shape…", Cause 1) and the open wire-corpus issue 20261215T061659Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable.md. Neither carries this check id.
Traces: ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action.

## Evidence
Suite report (simparity-behavioral-aws-v1): ecr-public__iam 0/1 (0%) 1 failed.

#### [mismatch] ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action
  File "check_ecr_public__iam_iam_policy_without_create_repository_blocks_only_that_action.py", line 258, in run
    assert _public_ecr_host(host) and path.count("/") >= 1
  AssertionError: the repository's URI is '127.0.0.1:36333/n7v9k4n5/sim2real-behav-ecrpub-iamrepo-465c7f3a63bf'; an ECR Public repository is public.ecr.<domain>/<alias>/<name>

The harness's shape test: labels[:2] == ["public","ecr"] and len(labels) > 2 and all(labels[2:]), then at least one "/" in the path (alias + name).
Expected: repositoryUri == "<public.ecr.<domain>>/<registry alias>/<repositoryName>", identical to what an unrestricted caller is served. Actual: the authority is the emulator's serving host:port. The host, port, alias and generated repository name above are per-run values and are not part of the requirement.

## Steps to Reproduce
0. Clone this checkout, build and boot the emulator, then replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite). The single ecr-public__iam check fails.
1. Run ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action. It creates an IAM identity whose inline policy grants ecr-public:DescribeRepositories, ecr-public:GetAuthorizationToken and sts:GetServiceBearerToken (one arm additionally granting ecr-public:CreateRepository), then creates/reads a repository through that scoped ecr-public client in us-east-1.
2. Assert the repository's repositoryUri authority has leading labels public.ecr. over a non-empty domain (no account id, no dkr label, no Region label), that its path is "<registry alias>/<repositoryName>", and that it equals DescribeRegistries' registryUri + "/" + repositoryName. Today it is the emulator's bare host:port.
3. With that fixed, let the check continue past line 258 so the IAM assertions it exists for are actually exercised: the arm without ecr-public:CreateRepository must be refused on CreateRepository alone while DescribeRepositories and GetAuthorizationToken still succeed for the same principal.
