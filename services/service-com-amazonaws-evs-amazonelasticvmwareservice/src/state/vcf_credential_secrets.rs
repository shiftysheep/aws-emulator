// SPDX-License-Identifier: CC0-1.0

//! The Amazon EVS MANAGED VCF credential secrets of an environment, in the account's own
//! Amazon Web Services Secrets Manager store.
//!
//! "During environment creation, the Amazon EVS control plane uses Amazon Web Services
//! Secrets Manager to create, encrypt, validate, and store secrets. If you choose to delete
//! your environment, Amazon EVS also deletes the secrets that are associated with your
//! environment." (`Secret` doc.) So these secrets are resources Amazon EVS CREATES in the
//! caller's account while it builds an environment — "The VCF credentials that are stored as
//! Amazon EVS managed secrets in Amazon Web Services Secrets Manager. Amazon EVS stores
//! credentials that are needed to install vCenter Server, NSX, and SDDC Manager."
//! (`Environment$credentials` doc) — and they go away with the environment: "Environment
//! deletion also deletes the associated Amazon EVS VLAN subnets and Amazon Web Services
//! Secrets Manager secrets that Amazon EVS created." (`DeleteEnvironment` doc.)
//!
//! They are therefore written the way [`super::ec2_resources`] writes the VLAN subnets of
//! the SAME sentence: through the owning service's OWN state API in the shared engine
//! ([`create_environment_secrets`], [`release_environment_secrets`]), so each one is a real
//! secret of the emulated Secrets Manager — `DescribeSecret`, `ListSecrets` and
//! `GetSecretValue` answer for the ARN an environment reports, and nothing of it exists only
//! inside this service's records. The environment stores the ARNs Secrets Manager allocated
//! and reports them as `Environment$credentials`
//! ([`super::StoredEnvironment::credential_secret_arns`]).
//!
//! WHICH secrets. One per VCF management appliance whose installation credentials the
//! member names — vCenter Server, NSX and SDDC Manager ([`VCF_CREDENTIAL_APPLIANCES`]) — and
//! only where Amazon EVS INSTALLS VCF ([`super::installs_vcf`]): "When you specify
//! SELF_DEPLOYED for vcfVersion, Amazon EVS provisions only the VLAN subnets; no hosts are
//! added and no VCF installation is performed" (`CreateEnvironment` doc), so that mode
//! installs no appliance and Amazon EVS creates no credentials for installing one. It is the
//! same mode gate every other fact this service derives from an installation is asked behind.
//!
//! WHAT each secret holds. The fields a connector of that appliance's type has to find in
//! its credential secret — "SDDC_MANAGER requires an apiKey field; OPERATIONS_MANAGER and
//! VCENTER require username and password fields"
//! (`CreateEnvironmentConnectorRequest$secretIdentifier` doc), read from the one place this
//! crate states that requirement ([`super::secret_resources::required_credential_fields`]) —
//! with the secret material MINTED by the one component of this emulator that generates
//! secrets, the credential store ([`super::mint_opaque_secret`]), exactly as an
//! environment's depot token is. Nothing in this module constructs a credential of its own.
//!
//! Each secret is created under the KMS key the environment holds: "The Amazon Web Services
//! KMS key ID that Amazon Web Services Secrets Manager uses to encrypt secrets that are
//! associated with the environment" (`Environment$kmsKeyId`) — so the key the environment
//! reports is the key the stored secrets name, and a caller reading either learns one fact.
//!
//! Each is a secret Amazon EVS OWNS rather than one the account created: it reports this
//! service as its `OwningService` ("The ID of the service that created this secret") and is
//! named under the prefix AWS reserves for such a secret, `<service>!…`, a form no caller's
//! own `CreateSecret` can mint
//! ([`secrets::service_owned`]). That is also what bounds the deletion: only a secret
//! Secrets Manager reports as this service's is removed with the environment, exactly as
//! only a subnet EC2 reports as an Amazon EVS subnet is released with it.
//!
//! LOCKING. The Secrets Manager store's lock is taken for the shortest span that performs
//! the write, nothing is awaited under it, and the caller holds this service's own guard
//! across the call, so the order is always EVS-then-Secrets Manager, the order
//! [`super::ec2_resources`] takes this service's and EC2's locks in; Secrets Manager never
//! reaches this service, so no cycle exists. A store this emulator cannot read or write at
//! all — an engine that is not the in-memory one — leaves the environment with no credential
//! secret, the reading [`super::ec2_resources`] makes of the same case.

use std::time::SystemTime;

use ::service_com_amazonaws_secretsmanager_secretsmanager::state as secrets;

/// The service id the secrets this service creates report as their `OwningService`, and the
/// prefix their names are reserved under: this service's own `arnNamespace`, the id every
/// ARN of it carries ([`super::authorization::ACTION_PREFIX`]).
const OWNING_SERVICE_ID: &str = super::authorization::ACTION_PREFIX;

/// How many characters of minted material one stored credential field carries.
///
/// The emulator's own bound, not a published one: the value is a credential Amazon EVS
/// generates, so what matters is that it is drawn from the credential store and is long
/// enough that two environments never share one.
const CREDENTIAL_MATERIAL_LENGTH: usize = 32;

/// One VCF management appliance Amazon EVS creates a managed credential secret for.
#[derive(Debug, Clone, Copy)]
pub struct VcfApplianceCredential {
    /// The appliance, as the secret's name names it. The names are of the appliances
    /// `Environment$credentials` lists — "credentials that are needed to install vCenter
    /// Server, NSX, and SDDC Manager".
    pub appliance: &'static str,
    /// The `ConnectorType` of the connector that connects to this appliance, which is what
    /// says which fields its credential secret states
    /// ([`super::secret_resources::required_credential_fields`]); `None` for an appliance
    /// the model declares no connector type for, whose credentials are the username and
    /// password pair an appliance login is made of.
    pub connector_type: Option<&'static str>,
    /// The administrative account the credentials are for, where the fields carry a
    /// username: the appliance's own administrator, which is who an installation
    /// authenticates as.
    pub administrator: Option<&'static str>,
}

/// The `username` field a stored credential document states (the field name the connector
/// requirement names).
const FIELD_USERNAME: &str = "username";

/// The `password` field it states beside it.
const FIELD_PASSWORD: &str = "password";

/// The appliances of one environment, in the order `Environment$credentials` reports their
/// secrets.
///
/// The three the member names, and no more: a secret is created for each appliance Amazon
/// EVS installs credentials for, so the list is the one the documentation states rather than
/// one per hostname `VcfHostnames` carries (several of those hostnames name machines of ONE
/// appliance — three NSX Manager VMs and two NSX Edge nodes).
pub const VCF_CREDENTIAL_APPLIANCES: &[VcfApplianceCredential] = &[
    VcfApplianceCredential {
        appliance: "vcenter",
        connector_type: Some(super::CONNECTOR_TYPE_VCENTER),
        // vCenter Server authenticates its installation as the vSphere SSO administrator.
        administrator: Some("administrator@vsphere.local"),
    },
    VcfApplianceCredential {
        appliance: "nsx",
        // `ConnectorType` declares no NSX connector (`smithy_query(query="shape",
        // shape="ConnectorType")`), so the appliance's credentials are the login pair.
        connector_type: None,
        administrator: Some("admin"),
    },
    VcfApplianceCredential {
        appliance: "sddc-manager",
        connector_type: Some(super::CONNECTOR_TYPE_SDDC_MANAGER),
        // SDDC Manager's credential is an API key, so there is no account to name.
        administrator: None,
    },
];

impl VcfApplianceCredential {
    /// The fields this appliance's credential secret states.
    ///
    /// The requirement is the SECRET's and is stated once in this crate, for the connector
    /// type that reads it; an appliance the model declares no connector type for stores the
    /// username and password an appliance login is made of.
    #[must_use]
    pub fn fields(&self) -> &'static [&'static str] {
        match self.connector_type {
            Some(connector_type) => super::secret_resources::required_credential_fields(
                connector_type,
            ),
            None => &[FIELD_USERNAME, FIELD_PASSWORD],
        }
    }

    /// The document this appliance's secret stores: one entry per field it states, with the
    /// administrator's name for the username and freshly minted material for everything
    /// else.
    ///
    /// `None` when the credential store minted no material, which leaves the caller with no
    /// secret to create rather than with a credential this module made up.
    fn document(&self, credentials: &::emulator_server::CredentialStore) -> Option<String> {
        let mut document = ::serde_json::Map::new();
        for field in self.fields() {
            let value = if *field == FIELD_USERNAME {
                self.administrator.unwrap_or_default().to_string()
            } else {
                super::mint_opaque_secret(credentials, CREDENTIAL_MATERIAL_LENGTH)?
            };
            document.insert((*field).to_string(), ::serde_json::Value::String(value));
        }
        Some(::serde_json::Value::Object(document).to_string())
    }
}

/// The name of the secret holding one appliance's credentials for one environment.
///
/// Under the prefix AWS reserves for a secret an Amazon Web Services service creates and
/// manages, `<service>!…` — a form no caller's `CreateSecret` can mint
/// ([`secrets::service_owned::SERVICE_OWNED_NAME_MARK`]) — then the environment the secret
/// belongs to and the appliance whose credentials it holds, so one account's secrets name
/// which environment and which appliance each is for and two environments never contend for
/// one name.
#[must_use]
pub fn credential_secret_name(environment_id: &str, appliance: &str) -> String {
    format!(
        "{OWNING_SERVICE_ID}{mark}{environment_id}/{appliance}",
        mark = secrets::service_owned::SERVICE_OWNED_NAME_MARK
    )
}

/// What one environment's credential secrets are created for: the environment they belong
/// to, the Region it lives in and the KMS key it holds.
#[derive(Debug, Clone, Copy)]
pub struct EnvironmentSecrets<'a> {
    /// The Region the environment was created in, which is the Region its secrets are held
    /// in: a secret is identified within one Region.
    pub region: &'a str,
    /// The `environmentId` the secrets belong to.
    pub environment_id: &'a str,
    /// The key "Amazon Web Services Secrets Manager uses to encrypt secrets that are
    /// associated with the environment" (`Environment$kmsKeyId`), as the environment holds
    /// it ([`super::secret_resources::resolved_kms_key_id`]).
    pub kms_key_id: &'a str,
}

/// Create the VCF credential secrets of one environment in the account's own Amazon Web
/// Services Secrets Manager store, and report the ARN Secrets Manager allocated for each.
///
/// One secret per appliance of [`VCF_CREDENTIAL_APPLIANCES`], in that order, each holding
/// the credential document that appliance's connector requires
/// ([`VcfApplianceCredential::document`]) as its `AWSCURRENT` version — so `GetSecretValue`
/// on a reported ARN answers with the credentials, and `DescribeSecret` reports this service
/// as the secret's `OwningService` and names the environment's KMS key.
///
/// An empty answer means no secret was created at all: a Secrets Manager store this emulator
/// cannot reach, or a credential store that minted no material. The environment is still
/// created — reporting a secret nothing holds would name a resource no read resolves — and
/// its `credentials` member is then absent, exactly as a VLAN reports no Availability Zone
/// when no EC2 store provisioned its subnet.
pub fn create_environment_secrets<Eng: Send + Sync + 'static>(
    engine: &Eng,
    credentials: &::emulator_server::CredentialStore,
    created_for: &EnvironmentSecrets<'_>,
) -> Vec<String> {
    let Some(state) = secrets_state(engine) else {
        return Vec::new();
    };
    let now = SystemTime::now();
    // Built before the store's guard is taken, because allocating a secret's ARN is itself
    // a read of that store ([`secrets::authorization::created_secret_arn`]).
    let mut created: Vec<secrets::Secret> = Vec::with_capacity(VCF_CREDENTIAL_APPLIANCES.len());
    for appliance in VCF_CREDENTIAL_APPLIANCES {
        let name = credential_secret_name(created_for.environment_id, appliance.appliance);
        let Some(document) = appliance.document(credentials) else {
            return Vec::new();
        };
        // The ARN is Secrets Manager's to allocate, from its own allocator: the name plus
        // the hyphen and six random characters that service appends when it creates a
        // secret, which is the ARN form every other caller of it reports.
        let arn = secrets::authorization::created_secret_arn(
            engine,
            created_for.region,
            &name,
            now,
        );
        let mut secret = secrets::Secret::new(
            name,
            arn,
            created_for.region.to_string(),
            now,
        );
        secret.kms_key_id = Some(created_for.kms_key_id.to_string());
        // "The ID of the service that created this secret", which is what tells a credential
        // an Amazon Web Services service manages from one a caller created — reported as the
        // member and as the tag Secrets Manager itself applies for it.
        secret.owning_service = Some(OWNING_SERVICE_ID.to_string());
        secret.set_tags(vec![secrets::service_owned::owning_service_tag(
            OWNING_SERVICE_ID,
        )]);
        if let Some(value) =
            secrets::envelope::SecretValue::from_request(Some(&document), None)
        {
            secret.put_version(
                secrets::SecretVersion {
                    version_id: secrets::new_version_id(),
                    value: secrets::envelope::StoredValue::as_sent(&value),
                    version_stages: vec![secrets::STAGE_CURRENT.to_string()],
                    created_date: now,
                    // Never retrieved yet: `LastAccessedDate` "is omitted if the secret has
                    // never been retrieved".
                    last_accessed_date: None,
                    kms_key_id: secret.kms_key_id.clone(),
                },
                now,
            );
        }
        created.push(secret);
    }
    let arns: Vec<String> = created.iter().map(|secret| secret.arn.clone()).collect();
    let mut store = state.lock();
    for secret in created {
        store.insert(secret);
    }
    arns
}

/// Remove the credential secrets `secret_arns` names from the account's own Amazon Web
/// Services Secrets Manager store, and report how many were removed.
///
/// "Environment deletion also deletes the associated Amazon EVS VLAN subnets and Amazon Web
/// Services Secrets Manager secrets that Amazon EVS created" (`DeleteEnvironment` doc): the
/// secrets this service created go away with the environment, so the account is not left
/// holding the installation credentials of an environment that no longer exists. They are
/// deleted outright rather than left in a recovery window, the reading
/// [`super::ec2_resources::release_vlan_subnets`] gives the other half of that sentence: the
/// secret is this service's own, so no caller could restore it, and the environment whose
/// credentials it holds is gone.
///
/// Only a secret Secrets Manager reports as THIS service's ([`OWNING_SERVICE_ID`]) is
/// removed, so an ARN that has come to name some other secret of the account cannot delete
/// it.
pub fn release_environment_secrets<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    secret_arns: &[String],
) -> usize {
    let Some(state) = secrets_state(engine) else {
        return 0;
    };
    let mut store = state.lock();
    let mut removed = 0;
    for secret_arn in secret_arns {
        let Some(key) = store.resolve(region, secret_arn) else {
            continue;
        };
        let is_ours = store
            .secrets
            .get(&key)
            .and_then(|secret| secret.owning_service.as_deref())
            == Some(OWNING_SERVICE_ID);
        if is_ours && store.remove(&key).is_some() {
            removed += 1;
        }
    }
    removed
}

/// The account's Secrets Manager store in the shared engine, through that service's own
/// accessor — the one this crate already reads a connector's credential secret from
/// ([`super::secret_resources`]).
fn secrets_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<secrets::ComAmazonawsSecretsmanagerSecretsmanagerState>> {
    secrets::service_state(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every appliance states the fields the connector that reads its secret requires, and
    /// the document it stores states exactly those fields: the rows are the whole catalog,
    /// which differ along the connector type and whether the credential carries a username.
    #[test]
    fn each_appliance_states_the_fields_its_connector_requires() {
        for appliance in VCF_CREDENTIAL_APPLIANCES {
            let case = appliance.appliance;
            let fields = appliance.fields();
            assert!(
                !fields.is_empty(),
                "case {case:?}: an appliance's credential states at least one field"
            );
            if let Some(connector_type) = appliance.connector_type {
                let required =
                    super::super::secret_resources::required_credential_fields(connector_type);
                assert_eq!(
                    fields, required,
                    "case {case:?}: expected the fields {connector_type} requires \
                     ({required:?}), got {fields:?}"
                );
            }
            // A username field names the appliance's administrator, and only such a field
            // does: a credential with no account to name states none.
            assert_eq!(
                fields.contains(&FIELD_USERNAME),
                appliance.administrator.is_some(),
                "case {case:?}: a username field and an administrator go together, got \
                 {fields:?} and {:?}",
                appliance.administrator
            );
        }
    }

    /// Every appliance's secret is named under the prefix AWS reserves for a secret this
    /// service owns, carries the environment and the appliance, and is a name Secrets
    /// Manager itself accepts for this owner.
    #[test]
    fn a_credential_secret_is_named_under_this_service_s_reserved_prefix() {
        let owner = secrets::service_owned::OwningService {
            service_id: OWNING_SERVICE_ID.to_string(),
        };
        for environment_id in ["env-abcde12345", "env-0000000000", "env-ZZZZZZZZZZ"] {
            for appliance in VCF_CREDENTIAL_APPLIANCES {
                let case = format!("{environment_id} {}", appliance.appliance);
                let name = credential_secret_name(environment_id, appliance.appliance);
                assert_eq!(
                    secrets::service_owned::claimed_owner(&name),
                    Some(OWNING_SERVICE_ID),
                    "case {case:?}: expected the name to claim {OWNING_SERVICE_ID:?}, got \
                     {name:?}"
                );
                assert!(
                    owner.may_name(&name),
                    "case {case:?}: {name:?} must be a name this owner may create"
                );
                assert!(
                    name.contains(environment_id) && name.ends_with(appliance.appliance),
                    "case {case:?}: expected the name to carry the environment and the \
                     appliance, got {name:?}"
                );
            }
        }
    }
}
