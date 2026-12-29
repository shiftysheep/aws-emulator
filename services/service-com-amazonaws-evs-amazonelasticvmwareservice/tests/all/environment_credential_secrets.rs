// SPDX-License-Identifier: CC0-1.0

//! The Amazon EVS MANAGED VCF credential secrets of an environment, end to end over
//! awsJson1_0 and in the account's own Amazon Web Services Secrets Manager store.
//!
//! The rule under test: where the model says a service CREATES managed Secrets Manager
//! secrets for a resource while it creates that resource, the create really creates them in
//! Secrets Manager — "During environment creation, the Amazon EVS control plane uses Amazon
//! Web Services Secrets Manager to create, encrypt, validate, and store secrets. If you
//! choose to delete your environment, Amazon EVS also deletes the secrets that are
//! associated with your environment." (`Secret` doc) — the resource reports the ARNs that
//! service allocated for them ("The VCF credentials that are stored as Amazon EVS managed
//! secrets in Amazon Web Services Secrets Manager", `Environment$credentials`), each secret
//! is one this service OWNS and is encrypted under the key the resource names ("The Amazon
//! Web Services KMS key ID that Amazon Web Services Secrets Manager uses to encrypt secrets
//! that are associated with the environment", `Environment$kmsKeyId`), and the resource's
//! deletion deletes them: "Environment deletion also deletes the associated Amazon EVS VLAN
//! subnets and Amazon Web Services Secrets Manager secrets that Amazon EVS created."
//! (`DeleteEnvironment` doc.)
//!
//! The rows differ along what the rule generalises over: the `vcfVersion` the environment is
//! created with — every version the service's own catalogue provides, the `SELF_DEPLOYED`
//! mode that performs no VCF installation among them — the KMS key the request names (none,
//! a customer managed key by id, by ARN, by alias, and the managed key named on purpose),
//! and whether the environment carries a name. The appliances and the field each secret
//! states are read from the catalogue the crate derives from the documentation rather than
//! written out here.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice::state as evs;
use service_com_amazonaws_secretsmanager_secretsmanager::state as secrets;

use crate::environment_lifecycle::{
    call, emulator, error_type, settle, vlans_with_prefix, Emulator, ACCOUNT, REGION,
};

/// The prefix length the VLAN blocks of these requests carry: the published minimum, so the
/// ten of them fit in the VPC with room to spare.
const VLAN_PREFIX_LEN: u8 = 28;

/// The ARN prefix every secret of this account in this Region carries.
fn secret_arn_prefix() -> String {
    format!("arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:")
}

/// Create an environment with `vcf_version` and the `kmsKeyId` member `kms_key_id` names,
/// and report the `Environment` the create answered with.
async fn create_environment(
    router: &Emulator,
    case: &str,
    vcf_version: &str,
    kms_key_id: Option<&str>,
    name: Option<&str>,
) -> Value {
    let (vpc_id, service_access_subnet_id) = router.fresh_network();
    let mut request = json!({
        "vpcId": vpc_id,
        "serviceAccessSubnetId": service_access_subnet_id,
        "vcfVersion": vcf_version,
        "termsAccepted": true,
        "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
    });
    if let Some(kms_key_id) = kms_key_id {
        request["kmsKeyId"] = json!(kms_key_id);
    }
    if let Some(name) = name {
        request["environmentName"] = json!(name);
    }
    let (status, body) = call(router, "CreateEnvironment", &request).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: CreateEnvironment expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environment"].clone()
}

/// The `secretArn`s an `Environment` reports as its `credentials`, in the order it reports
/// them; an empty list for one reporting the member absent.
fn reported_secret_arns(case: &str, environment: &Value) -> Vec<String> {
    let Some(credentials) = environment["credentials"].as_array() else {
        return Vec::new();
    };
    credentials
        .iter()
        .map(|secret| {
            secret["secretArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a credential states a secretArn, got {secret}")
                })
                .to_string()
        })
        .collect()
}

/// The secret `secret_arn` names in the account's own Secrets Manager store, as that store
/// holds it — the one authority on whether Amazon EVS really created it.
fn stored_secret(engine: &engine::InMemoryEngine, secret_arn: &str) -> Option<secrets::Secret> {
    let state = secrets::service_state(engine)
        .expect("the in-memory engine carries the account's Secrets Manager store");
    let store = state.lock();
    store.get(REGION, secret_arn).cloned()
}

/// Assert that every appliance of the catalogue has a secret in Secrets Manager, reported in
/// catalogue order, owned by this service, encrypted under `kms_key_id`, named for the
/// environment and the appliance, and storing the fields that appliance's credentials are
/// made of.
fn assert_credential_secrets(
    router: &Emulator,
    case: &str,
    environment_id: &str,
    kms_key_id: &str,
    reported: &[String],
) {
    let appliances = evs::vcf_credential_secrets::VCF_CREDENTIAL_APPLIANCES;
    assert_eq!(
        reported.len(),
        appliances.len(),
        "case {case:?}: expected one credential secret per VCF appliance ({}), got {reported:?}",
        appliances.len()
    );
    let distinct: std::collections::BTreeSet<&String> = reported.iter().collect();
    assert_eq!(
        distinct.len(),
        reported.len(),
        "case {case:?}: each appliance has a secret of its own, got {reported:?}"
    );
    for (appliance, secret_arn) in appliances.iter().zip(reported) {
        let case = format!("{case} / {}", appliance.appliance);
        assert!(
            secret_arn.starts_with(&secret_arn_prefix()),
            "case {case:?}: expected an ARN of a secret of this account in {REGION}, got \
             {secret_arn:?}"
        );
        let stored = stored_secret(&router.engine, secret_arn).unwrap_or_else(|| {
            panic!(
                "case {case:?}: Secrets Manager holds no secret for the reported \
                 {secret_arn:?}"
            )
        });
        let expected_name = evs::vcf_credential_secrets::credential_secret_name(
            environment_id,
            appliance.appliance,
        );
        assert_eq!(
            stored.name, expected_name,
            "case {case:?}: expected the secret to be named {expected_name:?}, got {:?}",
            stored.name
        );
        assert_eq!(
            stored.owning_service.as_deref(),
            Some("evs"),
            "case {case:?}: expected a secret this service owns, got {:?}",
            stored.owning_service
        );
        assert_eq!(
            stored.kms_key_id.as_deref(),
            Some(kms_key_id),
            "case {case:?}: expected the secret to name the environment's key \
             {kms_key_id:?}, got {:?}",
            stored.kms_key_id
        );
        // The credentials themselves: every field the appliance's credential is made of is
        // stated, and the minted ones hold material rather than nothing.
        let stated = stored
            .stated_field_names()
            .unwrap_or_else(|| panic!("case {case:?}: the stored secret states its fields"));
        for field in appliance.fields() {
            assert!(
                stated.iter().any(|name| name == field),
                "case {case:?}: expected the secret to state {field:?}, got {stated:?}"
            );
            let states_nothing = stored.states_field_value(field, "");
            assert_eq!(
                states_nothing,
                Some(false),
                "case {case:?}: expected {field:?} to hold material, got {states_nothing:?}"
            );
        }
        // And the username field names the appliance's administrator, where the credential
        // has an account to name.
        if let Some(administrator) = appliance.administrator {
            let names_administrator = stored.states_field_value("username", administrator);
            assert_eq!(
                names_administrator,
                Some(true),
                "case {case:?}: expected the username {administrator:?}, got \
                 {names_administrator:?}"
            );
        }
    }
}

/// Every `VcfVersion` the service's own catalogue provides, so the rows span the whole
/// catalogue rather than one version — `SELF_DEPLOYED`, the mode that performs no VCF
/// installation, among them.
fn provided_vcf_versions() -> Vec<&'static str> {
    evs::PROVIDED_VCF_VERSIONS
        .iter()
        .map(|version| version.vcf_version)
        .collect()
}

#[tokio::test]
async fn environment_creation_creates_the_vcf_credential_secrets_it_reports() {
    // Each row: the case, and the `kmsKeyId` member the request carries — the key the
    // secrets are encrypted under, in each form a request can name it.
    let keys: &[(&str, Option<&str>)] = &[
        ("no kmsKeyId member at all", None),
        (
            "a customer managed key id",
            Some("8f4c2b1e-5a3d-4f6b-9c7e-0a1b2c3d4e5f"),
        ),
        (
            "a customer managed key ARN",
            Some("arn:aws:kms:us-west-2:123456789012:key/8f4c2b1e-5a3d-4f6b-9c7e-0a1b2c3d4e5f"),
        ),
        (
            "a customer managed key alias",
            Some("alias/evs-vcf-credentials"),
        ),
        (
            "the managed key named on purpose",
            Some("alias/aws/secretsmanager"),
        ),
    ];

    let versions = provided_vcf_versions();
    for (index, (key_case, kms_key_id)) in keys.iter().enumerate() {
        // The version is cycled over the whole catalogue, so the rule is not tested on one
        // VCF version only; `SELF_DEPLOYED` has a case of its own below.
        let installing: Vec<&str> = versions
            .iter()
            .copied()
            .filter(|version| evs::installs_vcf(version))
            .collect();
        let vcf_version = installing[index % installing.len()];
        let name = format!("creds-{index}");
        let case = format!("{key_case} with {vcf_version}");
        let case = case.as_str();
        let router = emulator();

        let created =
            create_environment(&router, case, vcf_version, *kms_key_id, Some(&name)).await;
        let environment_id = created["environmentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {created}"))
            .to_string();
        let reported_key = created["kmsKeyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no kmsKeyId in {created}"))
            .to_string();
        let reported = reported_secret_arns(case, &created);
        assert_credential_secrets(&router, case, &environment_id, &reported_key, &reported);

        // The round trip: the ARNs the create reported are the ARNs it STORED, so the read
        // through `GetEnvironment` reports the same list.
        let (status, got) = call(
            &router,
            "GetEnvironment",
            &json!({ "environmentId": environment_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetEnvironment expected 200, got {status} {got}"
        );
        assert_eq!(
            got["environment"]["credentials"], created["credentials"],
            "case {case:?}: the read-back environment must report the stored credentials, \
             got {}",
            got["environment"]["credentials"]
        );

        // And the deletion deletes them: once the environment is deployed and deleted, the
        // account holds none of those secrets any more.
        settle(&router);
        let (status, deleted) = call(
            &router,
            "DeleteEnvironment",
            &json!({ "environmentId": environment_id }),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: DeleteEnvironment expected 200, got {status} ({}) {deleted}",
            error_type(&deleted)
        );
        for secret_arn in &reported {
            let still_held = stored_secret(&router.engine, secret_arn);
            assert!(
                still_held.is_none(),
                "case {case:?}: environment deletion must delete {secret_arn:?}, which \
                 Secrets Manager still holds as {still_held:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_self_deployed_mode_creates_no_credential_secret() {
    // The mode that performs no VCF installation installs no appliance, so there are no
    // installation credentials to create — and the account holds no secret for it.
    let router = emulator();
    let case = "SELF_DEPLOYED";
    let created = create_environment(
        &router,
        case,
        evs::VCF_VERSION_SELF_DEPLOYED,
        None,
        Some("self-deployed-creds"),
    )
    .await;
    let environment_id = created["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {created}"))
        .to_string();
    assert_eq!(
        created["credentials"],
        Value::Null,
        "case {case:?}: expected no credentials member, got {}",
        created["credentials"]
    );
    for appliance in evs::vcf_credential_secrets::VCF_CREDENTIAL_APPLIANCES {
        let name = evs::vcf_credential_secrets::credential_secret_name(
            &environment_id,
            appliance.appliance,
        );
        let state = secrets::service_state(&*router.engine)
            .expect("the in-memory engine carries the account's Secrets Manager store");
        let held = state.lock().named(REGION, &name).is_some();
        assert!(
            !held,
            "case {case:?}: expected no secret named {name:?} for an environment whose \
             mode installs no VCF"
        );
    }
}

/// The secrets Amazon EVS created are real credentials of the account: a connector pointed
/// at one of them is SERVED, which is the precondition "a connector establishes a connection
/// to the given appliance type using the credentials stored in Amazon Web Services Secrets
/// Manager" (`Connector` doc) asks of the secret an identifier names — the account holds it
/// and it stores the fields that connector type requires.
#[tokio::test]
async fn a_connector_connects_with_the_credentials_the_environment_created() {
    let router = emulator();
    let case = "the environment's own credential secrets";
    let created = create_environment(&router, case, "VCF-5.2.1", None, Some("creds-connector")).await;
    let environment_id = created["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {created}"))
        .to_string();
    let reported = reported_secret_arns(case, &created);
    settle(&router);

    // Each row: the connector type, and the appliance whose secret the request names — the
    // two appliances the model declares a connector type for.
    for (connector_type, appliance) in [("VCENTER", "vcenter"), ("SDDC_MANAGER", "sddc-manager")] {
        let case = format!("{case} / {connector_type}");
        let case = case.as_str();
        let index = evs::vcf_credential_secrets::VCF_CREDENTIAL_APPLIANCES
            .iter()
            .position(|candidate| candidate.appliance == appliance)
            .unwrap_or_else(|| panic!("case {case:?}: the catalogue names {appliance:?}"));
        let secret_arn = reported
            .get(index)
            .unwrap_or_else(|| panic!("case {case:?}: no credential secret at {index}"));
        let (status, body) = call(
            &router,
            "CreateEnvironmentConnector",
            &json!({
                "environmentId": environment_id,
                "type": connector_type,
                "applianceFqdn": "appliance.evs.example.com",
                "secretIdentifier": secret_arn,
            }),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: a connector named the environment's own secret {secret_arn:?} \
             and expected 200, got {status} ({}) {body}",
            error_type(&body)
        );
        assert_eq!(
            body["connector"]["secretArn"],
            json!(secret_arn),
            "case {case:?}: expected the connector to report {secret_arn:?}, got {}",
            body["connector"]["secretArn"]
        );
    }
}
