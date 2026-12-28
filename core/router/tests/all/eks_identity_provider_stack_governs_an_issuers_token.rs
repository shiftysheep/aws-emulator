// SPDX-License-Identifier: CC0-1.0

//! An `AWS::EKS::IdentityProviderConfig` stack makes the cluster TRUST the OpenID Connect
//! provider it declares, and the cluster's own RBAC decides what that provider's ID tokens
//! may do.
//!
//! The rule under test: **an identity provider configuration is in force from the moment the
//! control plane reports it `ACTIVE`, however it was created — directly or by a
//! CloudFormation stack that declares it — so an ID token the declared issuer really signed
//! authenticates at the cluster's published Kubernetes API as the identity the configuration's
//! claims name, what it may then do is decided by the cluster's RBAC objects over exactly
//! those names, a deployment that changes only the declaration's tags leaves the
//! configuration (and the ARN Amazon EKS minted for it) in place, and removing the
//! declaration disassociates the provider, after which the configuration is gone from the
//! control plane and its tokens authenticate nobody.**
//!
//! Four crates have to agree for that to hold — CloudFormation makes the association call,
//! Amazon EKS serves it and the cluster's API server, Amazon Cognito mints the ID token and
//! publishes the key set it is verified against, and Amazon EC2 owns the subnets the cluster
//! is placed in — so the suite lives here rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: which claim the declaration takes
//! the username from (so whether the username carries the issuer's own prefix or none), and
//! whether the groups the RBAC decision is taken over carry a prefix the declaration states.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_cluster_api_admits_an_associated_identity_providers_id_token::{
    dial, signed_in_provider, Provider,
};
use crate::eks_pod_identity_credentials_are_scoped_to_the_role::{
    kubernetes_client, provisioned_kubeconfig, served_origin, Kubeconfig,
};
use crate::eks_wire::{account_kubernetes_bearer_token, ec2, eks, role_arn, send, Answer, REGION};
use crate::query_wire::{element, form_encode, opt_element};

/// The stack the runtime's worker threads are given: the published cluster's own listener is
/// driven on it, as the sibling EKS suites of this target give it.
const STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a polled condition is given before a case fails, and how often it is looked at
/// again. Generous: the spans these cases wait out are the services' own, and what is
/// asserted is the state a call REACHES rather than how fast the host gets there.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The CloudFormation API version a client sends in an awsQuery body.
const CLOUDFORMATION_API_VERSION: &str = "2010-05-15";

/// The logical id every row declares its configuration under.
const LOGICAL_ID: &str = "Trust";

/// The namespace the RBAC decisions below are taken in, and the collection they are taken on:
/// the core group's ConfigMaps, which the published `view` ClusterRole may read and may not
/// write.
const NAMESPACE: &str = "default";

/// The claim an Amazon Cognito user pool carries its groups in, which is what a declaration
/// names as its `GroupsClaim` for a pool-backed provider.
const GROUPS_CLAIM: &str = "cognito:groups";

/// The four services the rule spans, over ONE engine, mounted as `core/router/src/lib.rs`
/// mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These rows exercise handler behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::
            EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A runtime carrying the IO driver the cluster's own listener is opened on.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(STACK_SIZE)
        .enable_all()
        .build()
        .expect("a runtime with the IO driver")
}

/// Call one CloudFormation action over its awsQuery wire.
fn cloudformation(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let mut body = format!("Action={action}&Version={CLOUDFORMATION_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    send(
        router,
        runtime,
        "cloudformation",
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        body,
    )
}

/// The VPC and the two subnets the cluster is placed in, created through Amazon EC2 itself:
/// Amazon EKS resolves every subnet a cluster names against that service, so they have to
/// exist before any cluster can be created, and a control plane is placed across two zones.
fn given_subnets(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> Vec<String> {
    let created = ec2(router, runtime, "CreateVpc", &[("CidrBlock", "10.11.0.0/16")]);
    assert_eq!(
        created.status, 200,
        "setup: CreateVpc must be served, got {created:?}"
    );
    let vpc = element(&created.text, "vpcId");
    let zones = [format!("{REGION}a"), format!("{REGION}b")];
    let mut subnets = Vec::new();
    for (cidr, zone) in ["10.11.1.0/24", "10.11.2.0/24"].into_iter().zip(&zones) {
        let answer = ec2(
            router,
            runtime,
            "CreateSubnet",
            &[
                ("VpcId", &vpc),
                ("CidrBlock", cidr),
                ("AvailabilityZone", zone),
            ],
        );
        assert_eq!(
            answer.status, 200,
            "setup: CreateSubnet {cidr} must be served, got {answer:?}"
        );
        subnets.push(element(&answer.text, "subnetId"));
    }
    subnets
}

/// The cluster every row is deployed against: created with the authentication mode and the
/// bootstrapped administrator a client federating an external provider uses, then waited on
/// until Amazon EKS publishes the address and the authority a kubeconfig is built from.
fn given_active_cluster(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    name: &str,
    subnets: &[String],
) -> Kubeconfig {
    let created = eks(
        router,
        runtime,
        "POST",
        "/clusters",
        Some(json!({
            "name": name,
            "roleArn": role_arn("eksClusterRole"),
            "resourcesVpcConfig": { "subnetIds": subnets },
            "accessConfig": {
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": true,
            },
        })),
    );
    assert_eq!(
        created.status, 200,
        "setup: the cluster {name:?} must be created, got {created:?}"
    );
    provisioned_kubeconfig(router, runtime, name)
}

/// The template a row deploys: one `AWS::EKS::IdentityProviderConfig` whose properties the
/// row declares, with the configuration's ARN as the stack's one output.
fn template(properties: Value) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": "AWS::EKS::IdentityProviderConfig",
                "Properties": properties,
            }
        },
        "Outputs": {
            "ConfigArn": {
                "Value": { "Fn::GetAtt": [LOGICAL_ID, "IdentityProviderConfigArn"] }
            }
        }
    })
    .to_string()
}

/// Whether a stack status is one a deployment has finished in — completed or rolled back —
/// which is what every wait here looks for rather than waiting a span out.
fn settled(status: &str) -> bool {
    status.ends_with("_COMPLETE") || status.ends_with("_FAILED")
}

/// The `DescribeStacks` body for `stack`, once its status is settled.
fn settled_stack(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    stack: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = cloudformation(router, runtime, "DescribeStacks", &[("StackName", stack)]);
        let status = opt_element(&answer.text, "StackStatus").unwrap_or_default();
        if answer.status == 200 && settled(&status) {
            return answer.text;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never settled, last status {status:?} in {}",
            answer.text
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// `DescribeIdentityProviderConfig` for one `{oidc, name}` pair on one cluster.
fn described_config(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    cluster: &str,
    name: &str,
) -> Answer {
    eks(
        router,
        runtime,
        "POST",
        &format!("/clusters/{cluster}/identity-provider-configs/describe"),
        Some(json!({ "identityProviderConfig": { "type": "oidc", "name": name } })),
    )
}

/// One row: which claim the declaration takes the username from, and the groups prefix it
/// states, if any.
///
/// Source for both members: `OidcIdentityProviderConfigRequest`'s own
/// (`smithy_query(query="shape",shape="OidcIdentityProviderConfigRequest")`) — `usernameClaim`
/// "the default is `sub`", whose username carries the `issuerurl#` prefix unless the claim is
/// `email`, and `groupsPrefix`, "for example, the value `oidc:` will create group names like
/// `oidc:engineering`".
struct Row {
    case: &'static str,
    username_claim: &'static str,
    groups_prefix: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the subject claim, whose username carries the issuer's own prefix",
            username_claim: "sub",
            groups_prefix: None,
        },
        Row {
            case: "the email claim, which carries no prefix, with prefixed groups",
            username_claim: "email",
            groups_prefix: Some("oidc:"),
        },
    ]
}

impl Row {
    /// The `Oidc` the row's template declares for `provider`.
    fn declared(&self, provider: &Provider) -> Value {
        let mut oidc = json!({
            "ClientId": provider.client_id,
            "IssuerUrl": provider.issuer,
            "UsernameClaim": self.username_claim,
            "GroupsClaim": GROUPS_CLAIM,
        });
        if let (Some(members), Some(prefix)) = (oidc.as_object_mut(), self.groups_prefix) {
            members.insert("GroupsPrefix".to_string(), json!(prefix));
        }
        oidc
    }

    /// The username the cluster must serve `provider`'s ID token as under this row: the claim
    /// the declaration names, prefixed as the configuration states.
    fn username(&self, provider: &Provider) -> String {
        match self.username_claim {
            "email" => provider.email.clone(),
            _ => format!("{}#{}", provider.issuer, provider.subject),
        }
    }

    /// The group name an RBAC object of the cluster names that identity by.
    fn group(&self, provider: &Provider) -> String {
        format!("{}{}", self.groups_prefix.unwrap_or_default(), provider.group)
    }
}

/// Bind `group` to the published `view` ClusterRole, as the administrator the cluster
/// bootstrapped for its creator — which is what an operator does once a provider is
/// associated.
fn bind_to_the_view_role(
    client: &reqwest::blocking::Client,
    origin: &str,
    case: &str,
    binding: &str,
    group: &str,
) {
    let (status, body) = dial(
        client,
        origin,
        case,
        "POST",
        "/apis/rbac.authorization.k8s.io/v1/clusterrolebindings",
        &account_kubernetes_bearer_token(),
        Some(&json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "ClusterRoleBinding",
            "metadata": { "name": binding },
            "roleRef": {
                "apiGroup": "rbac.authorization.k8s.io",
                "kind": "ClusterRole",
                "name": "view",
            },
            "subjects": [{
                "apiGroup": "rbac.authorization.k8s.io",
                "kind": "Group",
                "name": group,
            }],
        })),
    );
    assert_eq!(
        status, 201,
        "case {case:?}: the administrator must be able to bind {group:?}, got {status} with {body}"
    );
}

#[test]
fn a_stack_declared_identity_provider_is_trusted_and_governed_by_the_clusters_rbac() {
    let runtime = runtime();
    let router = emulator();
    let subnets = given_subnets(&router, &runtime);
    let cluster = "federated-host";
    let config = given_active_cluster(&router, &runtime, cluster, &subnets);
    let origin = served_origin(&config);
    let client = kubernetes_client(&config);

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let provider = signed_in_provider(&router, &runtime, &format!("federated-{index}"));
        let stack = format!("federated-trust-{index}");
        let config_name = format!("federated-provider-{index}");
        let declared = json!({
            "ClusterName": cluster,
            "Type": "oidc",
            "IdentityProviderConfigName": config_name,
            "Oidc": row.declared(&provider),
            "Tags": [{ "Key": "team", "Value": "platform" }],
        });
        let created = cloudformation(
            &router,
            &runtime,
            "CreateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &template(declared.clone())),
            ],
        );
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateStack must be served, got {created:?}"
        );
        let deployed = settled_stack(&router, &runtime, case, &stack);
        assert_eq!(
            opt_element(&deployed, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the declared provider to be associated, got {deployed}"
        );

        // The association is readable through the Amazon EKS API itself, with the declaration
        // read back member for member.
        let read = described_config(&router, &runtime, cluster, &config_name);
        assert_eq!(
            read.status, 200,
            "case {case:?}: the declared configuration must be readable, got {read:?}"
        );
        let reported = read.body["identityProviderConfig"]["oidc"].clone();
        for (member, expected) in [
            ("identityProviderConfigName", json!(config_name)),
            ("clusterName", json!(cluster)),
            ("issuerUrl", json!(provider.issuer)),
            ("clientId", json!(provider.client_id)),
            ("usernameClaim", json!(row.username_claim)),
            ("groupsClaim", json!(GROUPS_CLAIM)),
            ("status", json!("ACTIVE")),
        ] {
            assert_eq!(
                reported[member], expected,
                "case {case:?}: expected {member} to be {expected}, got {reported}"
            );
        }
        let minted_arn = reported["identityProviderConfigArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            minted_arn.starts_with("arn:"),
            "case {case:?}: expected the configuration to carry the ARN Amazon EKS minted, got \
             {reported}"
        );

        // The cluster now TRUSTS the declared issuer: a token it signed authenticates as the
        // identity the declaration's claims name ...
        let group = row.group(&provider);
        bind_to_the_view_role(
            &client,
            &origin,
            case,
            &format!("federated-viewers-{index}"),
            &group,
        );
        let collection = format!("/api/v1/namespaces/{NAMESPACE}/configmaps");
        let (listed, body) = dial(
            &client,
            &origin,
            case,
            "GET",
            &collection,
            &provider.id_token,
            None,
        );
        assert_eq!(
            listed, 200,
            "case {case:?}: the bound identity must be able to list the collection, got {listed} \
             with {body}"
        );
        // ... and what it may do is the cluster's RBAC decision, so the write the `view` role
        // does not admit is refused, naming the user, the verb and the resource.
        let (refused, refusal) = dial(
            &client,
            &origin,
            case,
            "POST",
            &collection,
            &provider.id_token,
            Some(&json!({
                "apiVersion": "v1",
                "kind": "ConfigMap",
                "metadata": { "name": format!("written-by-{index}") },
                "data": { "key": "value" },
            })),
        );
        assert_eq!(
            refused, 403,
            "case {case:?}: the bound identity must not be able to write, got {refused} with \
             {refusal}"
        );
        assert_eq!(
            refusal["message"].as_str().unwrap_or_default(),
            format!(
                "configmaps is forbidden: User \"{}\" cannot create resource \"configmaps\" in \
                 API group \"\" in the namespace \"{NAMESPACE}\"",
                row.username(&provider)
            ),
            "case {case:?}: the refusal names the user, the verb and the resource, got {refusal}"
        );

        // A deployment that changes only the declaration's tags is applied to the
        // configuration that exists: the ARN Amazon EKS minted is unchanged and the new tag
        // reads back on it.
        let retagged = json!({
            "ClusterName": cluster,
            "Type": "oidc",
            "IdentityProviderConfigName": config_name,
            "Oidc": row.declared(&provider),
            "Tags": [
                { "Key": "team", "Value": "platform" },
                { "Key": "stage", "Value": "production" },
            ],
        });
        let updated = cloudformation(
            &router,
            &runtime,
            "UpdateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &template(retagged)),
            ],
        );
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateStack must be served, got {updated:?}"
        );
        let applied = settled_stack(&router, &runtime, case, &stack);
        assert_eq!(
            opt_element(&applied, "StackStatus").as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: expected the tag change to be applied in place, got {applied}"
        );
        let after = described_config(&router, &runtime, cluster, &config_name);
        let reread = after.body["identityProviderConfig"]["oidc"].clone();
        assert_eq!(
            reread["identityProviderConfigArn"],
            json!(minted_arn),
            "case {case:?}: expected the in-place update to keep the minted ARN, got {reread}"
        );
        assert_eq!(
            reread["tags"]["stage"],
            json!("production"),
            "case {case:?}: expected the newly declared tag on the configuration, got {reread}"
        );

        // Removing the declaration DISASSOCIATES the provider: the configuration leaves the
        // control plane, and its tokens then authenticate nobody at the cluster.
        let deleted = cloudformation(&router, &runtime, "DeleteStack", &[("StackName", &stack)]);
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteStack must be served, got {deleted:?}"
        );
        let deadline = Instant::now() + DEADLINE;
        let gone = loop {
            let answer = described_config(&router, &runtime, cluster, &config_name);
            if answer.status == 404 {
                break answer;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the deletion never disassociated the provider, last read \
                 {answer:?}"
            );
            std::thread::sleep(POLL_INTERVAL);
        };
        assert_eq!(
            gone.error_type.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: a read of a configuration the cluster no longer holds is the \
             modelled not-found, got {gone:?}"
        );
        let (presented, body) = dial(
            &client,
            &origin,
            case,
            "GET",
            &collection,
            &provider.id_token,
            None,
        );
        assert_eq!(
            presented, 401,
            "case {case:?}: a disassociated provider's token must authenticate nobody, got \
             {presented} with {body}"
        );
    }
}
