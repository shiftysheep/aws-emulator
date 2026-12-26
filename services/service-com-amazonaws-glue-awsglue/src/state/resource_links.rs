// SPDX-License-Identifier: CC0-1.0

//! RESOURCE LINKS: the Data Catalog objects that are a POINTER to another database or table,
//! and how a call addressed to one reaches what it points at.
//!
//! # The rule
//!
//! A database created with a `TargetDatabase`, and a table created with a `TargetTable`, hold
//! no contents of their own: each is a Data Catalog object that is a LINK to another object. A
//! call addressed to a link therefore acts ON THE TARGET — the tables of a database link are
//! the target database's, and the partitions, the partition keys and the storage of a table
//! link are the target table's — with three properties this module is the one statement of:
//!
//! * ONE HOP. A link whose target is itself a link is followed exactly once: the call lands on
//!   the second link's own record and is not chased further, so a chain of links can never
//!   make one call walk an unbounded number of records.
//! * A DANGLING link resolves to NOTHING. A link whose target the catalog does not hold names
//!   no object, so a call through it is refused with the catalog's own miss — the target is
//!   what is missing, so the miss names the target — and the SAME call succeeds once the
//!   target is created, without the link being touched.
//! * The link itself is still a record. The operations that address the LINK rather than its
//!   contents — the reads, updates and deletes of the database or table object itself — act on
//!   the link, which is why resolution is asked for here by the operations that address
//!   CONTENTS and not by every operation that resolves a name.
//!
//! # What is not here
//!
//! Whether a link may be CREATED at all: a resource link carries no definition of its own, so
//! a `TableInput` that states both a `TargetTable` and a `StorageDescriptor` describes two
//! things at once and is refused by the create ([`resource_link_with_a_storage_descriptor`]).

use super::{fold_name, ComAmazonawsGlueAwsglueState, DatabaseEntry, TableEntry, TableInput};

/// Why a call addressed to a catalog object reached no object at all.
///
/// Each variant carries the NAME the miss is about, which is the name the refusal states: the
/// name the request addressed where that name resolves to nothing, and the TARGET's name where
/// a LINK is what the request addressed — the link exists, and what is missing is the object it
/// points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogLinkFault {
    /// This catalog holds no database of the addressed name in this Region.
    DatabaseNotFound(String),
    /// The addressed database is a resource link whose target this catalog does not hold.
    DatabaseLinkDangling(String),
    /// The addressed database holds no table of that name.
    TableNotFound(String),
    /// The addressed table is a resource link whose target this catalog does not hold.
    TableLinkDangling(String),
}

impl CatalogLinkFault {
    /// This miss as the Data Catalog states it: the database miss and the table miss this
    /// service already words ([`super::messages::database_not_found`],
    /// [`super::messages::table_not_found`]), over the name the miss is about — so a call
    /// through a link that resolves to nothing reads exactly like a call naming an object the
    /// catalog does not hold, which is what it is.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::DatabaseNotFound(name) | Self::DatabaseLinkDangling(name) => {
                super::messages::database_not_found(name)
            }
            Self::TableNotFound(name) | Self::TableLinkDangling(name) => {
                super::messages::table_not_found(name)
            }
        }
    }
}

/// Where in the Data Catalog one database lives: the address a call that addresses its CONTENTS
/// resolves to before it touches the record.
///
/// Held as owned names rather than as a borrow, so a WRITE can resolve the address under a read
/// of the store and then take the store mutably at that address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseAddress {
    /// The Data Catalog holding the database.
    pub catalog_id: String,
    /// The Region that catalog is served in.
    pub region: String,
    /// The database, folded the way the catalog keys its databases.
    pub database_name: String,
}

/// Where in the Data Catalog one table lives: [`DatabaseAddress`] plus the table inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableAddress {
    /// The Data Catalog holding the database.
    pub catalog_id: String,
    /// The Region that catalog is served in.
    pub region: String,
    /// The database, folded the way the catalog keys its databases.
    pub database_name: String,
    /// The table, folded the way the catalog keys its tables.
    pub table_name: String,
}

/// Whether a stored table is a RESOURCE LINK, i.e. points at another table.
#[must_use]
pub fn is_table_resource_link(table: &TableEntry) -> bool {
    table.target_table.is_some()
}

/// The refusal a `TableInput` that is a resource link AND carries a definition of its own
/// earns, or `None` for an input that is one or the other.
///
/// A resource link holds no data: it is a link TO another table, so the storage of the rows is
/// the target's. An input stating both a `TargetTable` and a `StorageDescriptor` therefore
/// describes two different objects, and the create is refused rather than storing a link whose
/// own storage nothing reads.
#[must_use]
pub fn resource_link_with_a_storage_descriptor(input: &TableInput) -> Option<String> {
    (input.target_table.is_some() && input.storage_descriptor.is_some())
        .then(|| super::messages::RESOURCE_LINK_TAKES_NO_STORAGE_DESCRIPTOR.to_string())
}

/// What a READ of a table answers when the addressed table is a resource LINK: the TARGET's
/// definition, under the link's own identity.
///
/// A link holds no definition of its own, so the storage, the partition keys and the parameters
/// a read answers are the TARGET's: that is what makes a link usable as if it were the table it
/// leads to. What stays the LINK's is its identity — the name it was addressed by and the
/// database and catalog it lives in — so a client still reads back the object it asked for.
///
/// WHERE THE DATA IS is answered from the record the read LANDED on: the target's own
/// `TargetTable` where it has one, which is what makes a chain of links report, after one hop,
/// where the record it landed on points, and the LINK's own where the target states none, so a
/// read of a link to a plain table still says what that link points at.
#[must_use]
pub fn table_answered_through_link(
    link: &TableEntry,
    target: &TableEntry,
    database_id: &str,
) -> super::Table {
    let mut answered = target.to_table(database_id);
    answered.name = link.name.clone();
    answered.database_name = Some(link.database_name.clone());
    answered.catalog_id = Some(link.catalog_id.clone());
    if answered.target_table.is_none() {
        answered.target_table = link.target_table.clone();
    }
    answered
}

impl ComAmazonawsGlueAwsglueState {
    /// The ADDRESS the database a call addressed to `name` acts on lives at: that database, or
    /// — where it is a resource link — the database it points at, followed exactly ONE hop.
    ///
    /// The target's address defaults to the LINK's own catalog and Region where the identifier
    /// states neither (`DatabaseIdentifier$CatalogId`, `$Region`), because that is where a link
    /// created with a bare `DatabaseName` points. A target in another account's catalog or
    /// another Region names an object this endpoint does not serve, so it resolves to nothing
    /// here exactly as a target this catalog never held does.
    pub fn database_address_through_link(
        &self,
        region: &str,
        catalog_id: &str,
        name: &str,
    ) -> Result<DatabaseAddress, CatalogLinkFault> {
        let Some(database) = self.database(region, catalog_id, name) else {
            return Err(CatalogLinkFault::DatabaseNotFound(name.to_string()));
        };
        let Some(target) = database.target_database.as_ref() else {
            return Ok(DatabaseAddress {
                catalog_id: catalog_id.to_string(),
                region: region.to_string(),
                database_name: fold_name(name),
            });
        };
        let target_name = target.database_name.clone().unwrap_or_default();
        let address = DatabaseAddress {
            catalog_id: target
                .catalog_id
                .clone()
                .unwrap_or_else(|| catalog_id.to_string()),
            region: target.region.clone().unwrap_or_else(|| region.to_string()),
            database_name: fold_name(&target_name),
        };
        // ONE hop: what the target names is answered as the record it is, link or not, so a
        // link naming another link is followed once and no further.
        match self.database(&address.region, &address.catalog_id, &address.database_name) {
            Some(_) => Ok(address),
            None => Err(CatalogLinkFault::DatabaseLinkDangling(target_name)),
        }
    }

    /// The database a call addressed to `name` ACTS ON, resolved through its link
    /// ([`Self::database_address_through_link`]).
    pub fn database_through_link(
        &self,
        region: &str,
        catalog_id: &str,
        name: &str,
    ) -> Result<&DatabaseEntry, CatalogLinkFault> {
        let address = self.database_address_through_link(region, catalog_id, name)?;
        self.database(&address.region, &address.catalog_id, &address.database_name)
            .ok_or(CatalogLinkFault::DatabaseNotFound(address.database_name))
    }

    /// The ADDRESS the table a call addressed to `database_name`/`table_name` acts on lives at:
    /// the database resolved through its link, then the table inside it resolved through its
    /// own, each exactly ONE hop.
    ///
    /// A table link's target address defaults to the catalog and Region the LINK itself lives
    /// in, for the reason the database link's does, and names the target's database and table
    /// themselves. The database the target names is read as the record it is, so a target table
    /// inside a database that is itself a link is not chased further either: the hop a table
    /// link spends is its own.
    pub fn table_address_through_links(
        &self,
        region: &str,
        catalog_id: &str,
        database_name: &str,
        table_name: &str,
    ) -> Result<TableAddress, CatalogLinkFault> {
        let landed = self.database_address_through_link(region, catalog_id, database_name)?;
        let address = TableAddress {
            catalog_id: landed.catalog_id,
            region: landed.region,
            database_name: landed.database_name,
            table_name: fold_name(table_name),
        };
        let Some(table) = self.table(
            &address.region,
            &address.catalog_id,
            &address.database_name,
            &address.table_name,
        ) else {
            return Err(CatalogLinkFault::TableNotFound(table_name.to_string()));
        };
        let Some(target) = table.target_table.as_ref() else {
            return Ok(address);
        };
        let target_name = target.name.clone().unwrap_or_default();
        let target_address = TableAddress {
            catalog_id: target
                .catalog_id
                .clone()
                .unwrap_or_else(|| address.catalog_id.clone()),
            region: target.region.clone().unwrap_or(address.region),
            database_name: fold_name(target.database_name.as_deref().unwrap_or_default()),
            table_name: fold_name(&target_name),
        };
        match self.table(
            &target_address.region,
            &target_address.catalog_id,
            &target_address.database_name,
            &target_address.table_name,
        ) {
            Some(_) => Ok(target_address),
            None => Err(CatalogLinkFault::TableLinkDangling(target_name)),
        }
    }

    /// The table a call addressed to `database_name`/`table_name` ACTS ON, resolved through
    /// both links ([`Self::table_address_through_links`]).
    pub fn table_through_links(
        &self,
        region: &str,
        catalog_id: &str,
        database_name: &str,
        table_name: &str,
    ) -> Result<&TableEntry, CatalogLinkFault> {
        let address =
            self.table_address_through_links(region, catalog_id, database_name, table_name)?;
        self.table(
            &address.region,
            &address.catalog_id,
            &address.database_name,
            &address.table_name,
        )
        .ok_or(CatalogLinkFault::TableNotFound(address.table_name))
    }

    /// The same table, mutably: what a WRITE through a link reaches once the address is
    /// resolved.
    pub fn table_at_mut(&mut self, address: &TableAddress) -> Option<&mut TableEntry> {
        self.table_mut(
            &address.region,
            &address.catalog_id,
            &address.database_name,
            &address.table_name,
        )
    }

    /// The stored table at one address, read the way every other reader of the catalog tree
    /// reads one: `None` when the catalog, the database or the table is absent there.
    pub fn table(
        &self,
        region: &str,
        catalog_id: &str,
        database_name: &str,
        table_name: &str,
    ) -> Option<&TableEntry> {
        self.database(region, catalog_id, database_name)
            .and_then(|database| database.tables.get(&fold_name(table_name)))
    }
}
