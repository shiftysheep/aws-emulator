// SPDX-License-Identifier: CC0-1.0

//! The tenant database records `CreateTenantDatabase`, `DescribeTenantDatabases`,
//! `ModifyTenantDatabase` and `DeleteTenantDatabase` share.
//!
//! A tenant database is a pluggable database INSIDE a DB instance running one of the
//! Oracle container database (CDB) engines, so every record here names the DB instance it
//! lives in and is reached only through a DB instance this service already holds.

use std::time::Instant;

use super::{
    ComAmazonawsRdsAmazonrdsv19State, DbInstanceRecord, ManagedMasterSecret, PendingChange,
    PendingStatus, RegionalKey, ARN_NAMESPACE, MASKED_PENDING_MASTER_USER_PASSWORD,
};
use crate::ops::types::{Tag, TenantDatabase, TenantDatabasePendingModifiedValues};

/// How many tenant databases one DB instance holds. Amazon RDS publishes a per-instance
/// limit for the Oracle multi-tenant configuration; the cap here is this emulator's, and
/// it bounds the store the same way the per-region quotas in `src/state.rs` do.
pub const TENANT_DATABASE_QUOTA_PER_INSTANCE: usize = 10;

/// The status a just-created tenant database reports while this service brings it up.
pub const TENANT_DATABASE_STATUS_CREATING: &str = "creating";

/// The status a tenant database reports once it is usable.
pub const TENANT_DATABASE_STATUS_AVAILABLE: &str = "available";

/// The status a tenant database reports once a delete has been accepted for it.
pub const TENANT_DATABASE_STATUS_DELETING: &str = "deleting";

/// The ARN resource type of a tenant database.
const ARN_RESOURCE_TYPE: &str = "tenant-database";

/// The character set a tenant database runs when the request that created it named none.
///
/// `CreateTenantDatabase$CharacterSetName` publishes it: "The character set for your tenant
/// database. If you don't specify a value, the character set name defaults to AL32UTF8."
/// Applied when the tenant database is CREATED, so the value a later read reports is the one
/// the database really runs rather than a member nothing set.
pub const DEFAULT_TENANT_CHARACTER_SET: &str = "AL32UTF8";

/// The `NCHAR` character set a tenant database runs when the request named none.
///
/// `CreateTenantDatabase$NcharCharacterSetName` ("The NCHAR value for the tenant database")
/// publishes no default of its own, so the one the ENGINE publishes stands: the national
/// character set of an Oracle database whose own character set is a Unicode one
/// ([`DEFAULT_TENANT_CHARACTER_SET`]) is `AL16UTF16`, the default Oracle gives every database
/// created without an explicit `NATIONAL CHARACTER SET`. Every instance that holds tenant
/// databases runs one of that engine's container-database releases
/// ([`is_multi_tenant_engine`]), so that default is the one every tenant database here takes.
pub const DEFAULT_TENANT_NCHAR_CHARACTER_SET: &str = "AL16UTF16";

/// The character sets a tenant database is CREATED with: the ones the request named, each
/// defaulted to what its member — or the engine behind it — publishes
/// ([`DEFAULT_TENANT_CHARACTER_SET`], [`DEFAULT_TENANT_NCHAR_CHARACTER_SET`]).
///
/// One reading for every path that creates a tenant database, so the tenant database a
/// `CreateTenantDatabase` makes and the initial one a DB instance is provisioned with cannot
/// resolve the same defaults differently.
pub fn tenant_character_sets(
    character_set_name: Option<&str>,
    nchar_character_set_name: Option<&str>,
) -> (String, String) {
    (
        character_set_name
            .unwrap_or(DEFAULT_TENANT_CHARACTER_SET)
            .to_string(),
        nchar_character_set_name
            .unwrap_or(DEFAULT_TENANT_NCHAR_CHARACTER_SET)
            .to_string(),
    )
}

/// What a request to delete the ONE tenant database a DB instance still holds is refused
/// with.
///
/// A DB instance in the multi-tenant configuration holds its databases IN its tenant
/// databases, so it keeps at least one of them: the delete of the last one is a request the
/// service cannot serve for that instance, which is `InvalidParameterCombination` rather than
/// anything missing. Recorded behavior: the sentence is fixed — it names neither the tenant
/// database the request asked for nor the DB instance it lives in — so it has no variable
/// part at all.
pub const LAST_TENANT_DATABASE_MESSAGE: &str =
    "The last tenant database on a DB instance can't be deleted.";

/// Whether a DB instance running `engine` uses the MULTI-TENANT configuration, which is
/// what decides whether it can hold tenant databases at all.
///
/// `CreateDBInstance$MultiTenant`: "Specifies whether to use the multi-tenant
/// configuration or the single-tenant configuration (default). This parameter only applies
/// to RDS for Oracle container database (CDB) engines." The CDB engines are the ones whose
/// `Engine` value ends in `-cdb` (`oracle-ee-cdb`, `oracle-se2-cdb` and their `custom-`
/// forms), so the architecture follows from the engine.
pub fn is_multi_tenant_engine(engine: &str) -> bool {
    engine.to_ascii_lowercase().ends_with("-cdb")
}

/// The engine family every DB instance that holds tenant databases runs
/// ([`is_multi_tenant_engine`]): the Oracle CDB engines.
///
/// Named so that a rule published PER ENGINE — the `MasterUsername` bound
/// ([`super::master_username_len`]), for one — can be read for a tenant database's own master
/// user before the DB instance holding it is resolved, which is the order an input constraint
/// is checked in.
pub const MULTI_TENANT_ENGINE: &str = "oracle";

/// What a request addressed at a TENANT DATABASE of a DB instance that does not use the
/// multi-tenant configuration is refused with: the OPERATION is not supported for that DB
/// instance at all.
///
/// Tenant databases "only appl[y] to RDS for Oracle container database (CDB) engines"
/// ([`is_multi_tenant_engine`]), so an instance outside that family holds none and can hold
/// none — the request is not a tenant database that could not be found in it, which is a
/// statement about one name inside an instance that does hold tenant databases. The sentence
/// is the one this front door answers an operation addressed at an instance whose
/// configuration has no place for it with: the fixed text, with the DB instance the request
/// named as its only variable part, in the folded spelling the member resolves in
/// (`DBInstanceIdentifier` "isn't case-sensitive" and is "stored as a lowercase string").
///
/// `operation` is the operation the request addressed, as the model names it, so one rule
/// words the refusal for every operation of this front door.
pub fn tenant_operation_unsupported_message(
    operation: &str,
    db_instance_identifier: &str,
) -> String {
    format!("The {operation} operation isn't supported for DB instance {db_instance_identifier}.")
}

/// The second half of a tenant database's store key: the DB instance it lives in and its
/// own name, so one region's tenant databases are ordered by instance and then by name and
/// a scan of one instance's tenants is an ordered range.
pub fn tenant_database_key(db_instance_identifier: &str, tenant_db_name: &str) -> String {
    format!("{db_instance_identifier}/{tenant_db_name}")
}

/// The immutable resource id reported as `TenantDatabaseResourceId`, of the same minted
/// width and alphabet as the other server-assigned resource ids this service hands out
/// ([`super::minted_resource_id_token`]).
pub fn mint_tenant_database_resource_id(mint: u64) -> String {
    format!(
        "tdb-{}",
        super::minted_resource_id_token(
            "tenant-database",
            mint,
            super::RESOURCE_ID_TOKEN_LEN,
        )
    )
}

/// The name of the secret RDS manages for a TENANT DATABASE's master user password: the
/// tenant database is addressed by its DB instance and its own name, so the secret of one
/// is named for that pair — under the same reserved prefix and in the same form every
/// secret RDS manages takes, a UUID derived from the resource whose credential it holds;
/// see [`super::cluster_master_user_secret_name`] for the form these names share.
pub fn tenant_database_master_user_secret_name(
    dbi_resource_id: &str,
    tenant_db_name: &str,
) -> String {
    format!(
        "{}tenantdb-{}",
        super::MANAGED_SECRET_NAME_PREFIX,
        super::managed_secret_uuid(&format!("{dbi_resource_id}/{tenant_db_name}"))
    )
}

/// A persisted tenant database.
#[derive(Debug, Clone)]
pub struct TenantDatabaseRecord {
    /// The region whose credential scope the create was signed with.
    pub region: String,
    /// The `DBInstanceIdentifier` of the instance this tenant database lives in.
    pub db_instance_identifier: String,
    /// `TenantDBName`.
    pub tenant_db_name: String,
    /// The minted `TenantDatabaseResourceId`.
    pub resource_id: String,
    /// The `DbiResourceId` of the instance this tenant database lives in, which is what
    /// `TenantDatabase$DbiResourceId` reports.
    pub dbi_resource_id: String,
    /// `MasterUsername`.
    pub master_username: String,
    /// `MasterUserSecret`: the secret RDS manages for this tenant database's master user
    /// password, for one created with `ManageMasterUserPassword` turned on; `None` for one
    /// whose password the caller supplied, which has no managed secret to report.
    pub master_user_secret: Option<ManagedMasterSecret>,
    /// `CharacterSetName`, resolved when the tenant database was created
    /// ([`tenant_character_sets`]): every tenant database runs a character set, so this is
    /// the one it runs and never a member nothing set.
    pub character_set_name: Option<String>,
    /// `NcharCharacterSetName`, resolved the same way.
    pub nchar_character_set_name: Option<String>,
    /// Whether the request that CREATED this tenant database supplied its master credential:
    /// the password `MasterUserPassword` carried, or the one RDS generated for the secret
    /// `ManageMasterUserPassword` asked it to manage.
    ///
    /// It is the change the create is still applying while the tenant database comes up,
    /// which is what `TenantDatabasePendingModifiedValues$MasterUserPassword` ("the master
    /// password for the tenant database") reports for it ([`Self::to_wire`]) — the same
    /// reading a DB instance's own pending credential is reported under
    /// ([`DbInstanceRecord::master_credential_supplied`]).
    pub master_credential_supplied: bool,
    /// `Status`.
    pub status: String,
    /// The status change the clock owes this record, if any.
    pub pending_status: Option<PendingStatus>,
    /// `TenantDatabaseCreateTime`.
    pub create_time: ::aws_smithy_types::DateTime,
    /// `TagList`.
    pub tags: Vec<Tag>,
}

impl TenantDatabaseRecord {
    /// Apply a change whose due instant has passed. Returns whether the record is now
    /// gone, so the caller drops it from the store.
    pub(super) fn settle(&mut self, now: Instant) -> bool {
        if self.pending_status.as_ref().is_some_and(|p| now >= p.due_at) {
            let pending = self.pending_status.take().expect("checked just above");
            match pending.change {
                PendingChange::Status(status) => self.status = status,
                PendingChange::Removal => return true,
            }
        }
        false
    }

    /// `TenantDatabaseARN`, from the stored region and the minted resource id — the id
    /// rather than the name, because the name can be changed and the ARN cannot.
    ///
    /// The resource-id segment is that id written in LOWER CASE, which is the spelling Amazon
    /// RDS gives this ARN: the id itself is minted in the upper-case alphabet every regional
    /// resource id of this service is written in
    /// ([`mint_tenant_database_resource_id`]) and `TenantDatabaseResourceId` reports it as
    /// minted, while the ARN built over it carries the case-folded spelling — the recorded
    /// form of each member. Case-folding changes no identifier: the segment still names the
    /// id the envelope reports beside it, so a client that reads an id out of the ARN recovers
    /// that member, and the ARN this service hands out is the ARN it resolves a tag request by
    /// ([`super::tags`], which matches a `ResourceName` against this very value).
    pub fn arn(&self) -> String {
        emulator_server::emulator_arn(
            ARN_NAMESPACE,
            &self.region,
            &format!(
                "{ARN_RESOURCE_TYPE}:{}",
                self.resource_id.to_ascii_lowercase()
            ),
        )
    }

    /// `PendingModifiedValues`: what this service has accepted for the tenant database and
    /// not finished applying, which is the master credential its create supplied while it is
    /// still coming up, and nothing at all once it is up — see [`Self::to_wire`] for why the
    /// element is reported either way.
    pub fn pending_modified_values(&self) -> TenantDatabasePendingModifiedValues {
        let password_pending =
            self.status == TENANT_DATABASE_STATUS_CREATING && self.master_credential_supplied;
        TenantDatabasePendingModifiedValues {
            tenant_db_name: None,
            master_user_password: password_pending
                .then(|| MASKED_PENDING_MASTER_USER_PASSWORD.to_string()),
        }
    }

    /// Whether a delete has already been accepted for this tenant database.
    pub fn is_deleting(&self) -> bool {
        self.status == TENANT_DATABASE_STATUS_DELETING
    }

    /// Accept a delete: the tenant database reports `deleting` from now on and the clock
    /// owes its removal from the store. Nothing sleeps — the due instant is stored.
    pub fn begin_deletion(&mut self) {
        self.status = TENANT_DATABASE_STATUS_DELETING.to_string();
        self.pending_status = Some(PendingStatus::removal_in_a_moment());
    }

    /// Project the stored record onto the modelled `TenantDatabase` shape.
    ///
    /// `DeletionProtection` is "whether deletion protection is enabled for the DB
    /// INSTANCE" — a property of the instance this tenant database lives in, so it is
    /// passed in from that record rather than stored a second time here.
    ///
    /// `PendingModifiedValues` is reported on EVERY tenant database envelope, as the recorded
    /// service reports it — "specific changes are identified by subelements", so an element
    /// with no subelement identifies no change and is the form a tenant database with nothing
    /// pending carries, rather than the element being left out. Two things are pending. The
    /// change a `ModifyTenantDatabase` made, which that CALL names in the answer it gives
    /// ([`TenantDatabaseModification`]) and no later report repeats, because the modification
    /// is applied as part of that call. And the master credential the create SUPPLIED
    /// ([`Self::master_credential_supplied`]), which is still being applied while the tenant
    /// database is coming up — masked, because the member is `@sensitive`.
    ///
    /// `MasterUserSecret` is reported for a tenant database
    /// whose master user password RDS manages, and only for one — one whose password the
    /// caller supplied has no secret of RDS's own.
    pub fn to_wire(&self, deletion_protection: bool) -> TenantDatabase {
        TenantDatabase {
            tenant_database_create_time: Some(self.create_time),
            db_instance_identifier: Some(self.db_instance_identifier.clone()),
            tenant_db_name: Some(self.tenant_db_name.clone()),
            status: Some(self.status.clone()),
            master_username: Some(self.master_username.clone()),
            dbi_resource_id: Some(self.dbi_resource_id.clone()),
            tenant_database_resource_id: Some(self.resource_id.clone()),
            tenant_database_arn: Some(self.arn()),
            character_set_name: self.character_set_name.clone(),
            nchar_character_set_name: self.nchar_character_set_name.clone(),
            deletion_protection: Some(deletion_protection),
            pending_modified_values: Some(self.pending_modified_values()),
            master_user_secret: self
                .master_user_secret
                .as_ref()
                .map(ManagedMasterSecret::to_wire),
            tag_list: Some(self.tags.clone()),
        }
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// Seed the INITIAL tenant database of a DB instance that is being created in the
    /// multi-tenant configuration ([`is_multi_tenant_engine`]).
    ///
    /// A DB instance in that configuration keeps its databases IN tenant databases, and the
    /// database the create asked for — `DBName`, which on the engines that hold tenant
    /// databases is "the Oracle System ID (SID) of the created DB instance" — is therefore
    /// created as a tenant database of it. A create that named no `DBName` still creates
    /// one, under the System ID that engine's own line publishes as its default
    /// ([`super::default_db_name`]): the instance is created with that database either way.
    /// So every instance in the multi-tenant configuration HOLDS a tenant database from the
    /// moment it exists, which is what a client enumerating its tenants finds, and what the
    /// delete of the LAST tenant database is refused on
    /// ([`LAST_TENANT_DATABASE_MESSAGE`]).
    ///
    /// Its master user is the INSTANCE's — the create names one master user, and it is the
    /// master user of the database it creates — so an instance created without one seeds no
    /// tenant database either. It manages no secret of its own: the secret RDS manages for
    /// that master user's password belongs to the DB instance
    /// ([`DbInstanceRecord::master_user_secret`]), and a tenant database reports a secret
    /// only where one was minted FOR IT.
    ///
    /// `character_set_name` and `nchar_character_set_name` are the create's own, which are
    /// the character sets of the database it creates; each is defaulted the one way every
    /// tenant database's are ([`tenant_character_sets`]).
    ///
    /// The tenant database is provisioned WITH the instance rather than after it, so it
    /// reaches `available` at the instant the instance does
    /// ([`DbInstanceRecord::ready_at`]) — one span for the pair, and a caller that reads it
    /// before then finds it `creating`, as it finds the instance. Nothing sleeps: the due
    /// instant is stored on the record.
    pub(crate) fn seed_initial_tenant_database(
        &mut self,
        instance: &DbInstanceRecord,
        character_set_name: Option<&str>,
        nchar_character_set_name: Option<&str>,
    ) {
        if !is_multi_tenant_engine(&instance.engine) {
            return;
        }
        let (Some(tenant_db_name), Some(master_username)) = (
            instance
                .db_name
                .as_deref()
                .or_else(|| super::default_db_name(&instance.engine)),
            instance.master_username.as_deref(),
        ) else {
            return;
        };
        let key = (
            instance.region.clone(),
            tenant_database_key(&instance.identifier, tenant_db_name),
        );
        if self.tenant_databases.contains_key(&key) {
            return;
        }
        let mint = self.next_mint();
        let (character_set_name, nchar_character_set_name) =
            tenant_character_sets(character_set_name, nchar_character_set_name);
        let record = TenantDatabaseRecord {
            region: instance.region.clone(),
            db_instance_identifier: instance.identifier.clone(),
            tenant_db_name: tenant_db_name.to_string(),
            resource_id: mint_tenant_database_resource_id(mint),
            dbi_resource_id: instance.dbi_resource_id.clone(),
            master_username: master_username.to_string(),
            master_user_secret: None,
            master_credential_supplied: instance.master_credential_supplied,
            character_set_name: Some(character_set_name),
            nchar_character_set_name: Some(nchar_character_set_name),
            status: TENANT_DATABASE_STATUS_CREATING.to_string(),
            pending_status: Some(PendingStatus {
                change: PendingChange::Status(TENANT_DATABASE_STATUS_AVAILABLE.to_string()),
                due_at: instance.ready_at,
            }),
            // Created WITH the instance, so it was created when the instance was.
            create_time: instance.instance_create_time,
            // `CreateDBInstance$Tags` tags the DB INSTANCE; nothing tags the tenant database
            // it is provisioned with, so it carries none until a request puts one on it.
            tags: Vec::new(),
        };
        self.tenant_databases.insert(key, record);
    }

    /// Materialise what the clock owes one region's TENANT DATABASES: the status transitions
    /// and the removals every record of this service settles
    /// ([`TenantDatabaseRecord::settle`]).
    ///
    /// Called from [`Self::settle_due_transitions`], and only from there, so a tenant
    /// database settles exactly where every other record family does; it is written here
    /// beside the record it walks.
    pub(super) fn settle_tenant_databases(&mut self, now: std::time::Instant, region: &str) {
        // A record whose pending change is its REMOVAL leaves the store below: the keys are
        // collected first because the range borrows the map mutably.
        let mut gone: Vec<RegionalKey> = Vec::new();
        for (key, tenant) in self
            .tenant_databases
            .range_mut((region.to_string(), String::new())..)
        {
            if key.0 != region {
                break;
            }
            if tenant.settle(now) {
                gone.push(key.clone());
            }
        }
        for key in gone {
            self.tenant_databases.remove(&key);
        }
    }

    /// The store key of every tenant database of the DB instance `key` names: a tenant
    /// database is keyed by its instance and then its own name ([`tenant_database_key`]), so
    /// one instance's tenants are an ordered range.
    fn tenant_databases_range(&self, key: &RegionalKey) -> Vec<RegionalKey> {
        let prefix = tenant_database_key(&key.1, "");
        self.tenant_databases
            .range((key.0.clone(), prefix.clone())..)
            .take_while(|((region, stored), _)| *region == key.0 && stored.starts_with(&prefix))
            .map(|(stored_key, _)| stored_key.clone())
            .collect()
    }

    /// Drop every tenant database of the DB instance `key` names.
    ///
    /// A tenant database is a pluggable database INSIDE a DB instance, reached only through
    /// that instance, so none of them outlives the instance that held it: the moment the
    /// instance leaves the store, so do its tenant databases, and no report answers with one
    /// whose DB instance nothing can resolve.
    pub(crate) fn drop_tenant_databases_of(&mut self, key: &RegionalKey) {
        for stored_key in self.tenant_databases_range(key) {
            self.tenant_databases.remove(&stored_key);
        }
    }

    /// Move every tenant database of the DB instance renamed from `from` to `to`.
    ///
    /// Each of them is ADDRESSED by the instance that holds it — the identifier is half its
    /// store key and the `DBInstanceIdentifier` it reports — so a renamed instance carries
    /// its tenant databases over to the identifier it is now called by.
    pub(crate) fn move_tenant_databases_of(&mut self, from: &RegionalKey, to: &RegionalKey) {
        for stored_key in self.tenant_databases_range(from) {
            let Some(mut record) = self.tenant_databases.remove(&stored_key) else {
                continue;
            };
            record.db_instance_identifier = to.1.clone();
            record.region = to.0.clone();
            let moved_key = (
                to.0.clone(),
                tenant_database_key(&to.1, &record.tenant_db_name),
            );
            self.tenant_databases.insert(moved_key, record);
        }
    }
}
