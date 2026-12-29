// SPDX-License-Identifier: CC0-1.0

//! The stored USER-DEFINED FUNCTIONS of the Data Catalog: the Hive-compatible functions a
//! database holds, which `CreateUserDefinedFunction` creates, `UpdateUserDefinedFunction`
//! overwrites, `GetUserDefinedFunction` and `GetUserDefinedFunctions` read and
//! `DeleteUserDefinedFunction` removes.
//!
//! A function is a resource OF a database — every call about one takes the catalog, the
//! database and the function's own name — so the records live on [`DatabaseEntry`] beside the
//! tables, and a database that goes away takes its functions with it, exactly as
//! `DeleteDatabase` documents ("Deletes a specified database from a Data Catalog … all the
//! tables … and user-defined functions … are deleted").
//!
//! The function's NAME is stored exactly as the create supplied it: `UserDefinedFunctionInput`
//! declares no folding of it, and the name is what every later call addresses the function by,
//! so a read reports the name the create asked for.

use std::collections::HashMap;
use std::time::SystemTime;

use super::{to_date_time, DatabaseEntry, UserDefinedFunction, UserDefinedFunctionInput};

/// Ceiling on the user-defined functions one database may hold, for the same reason as
/// [`super::MAX_TABLES_PER_DATABASE`]: the store is resident memory and a create is reachable
/// by any caller, so the number of records one process will hold is bounded here. A create past
/// the ceiling is refused with the operation's modelled `ResourceNumberLimitExceededException`
/// rather than inserted.
pub const MAX_FUNCTIONS_PER_DATABASE: usize = 1_000;

/// One stored user-defined function: the whole of `UserDefinedFunctionInput`, plus the instant
/// the create stored it at.
#[derive(Debug, Clone)]
pub struct UserDefinedFunctionEntry {
    /// `FunctionName`, which is also this entry's key in [`DatabaseEntry::functions`].
    pub name: String,
    /// `ClassName`, "the Java class that contains the function code".
    pub class_name: Option<String>,
    /// `OwnerName` and `OwnerType`, "the owner of the function" and what kind of principal that
    /// owner is.
    pub owner_name: Option<String>,
    pub owner_type: Option<String>,
    /// `FunctionType`, the kind of function the input declared.
    pub function_type: Option<String>,
    /// `ResourceUris`, "the resource URIs for the function".
    pub resource_uris: Option<Vec<super::ResourceUri>>,
    /// `ArtifactLocation` and `GovernanceMode`, the two further members the input carries.
    pub artifact_location: Option<String>,
    pub governance_mode: Option<String>,
    /// Server-set, written once at create so every later read reports the same instant, which
    /// is what `CreateTime` reports.
    pub create_time: SystemTime,
}

impl UserDefinedFunctionEntry {
    /// Build a stored function from the client's `FunctionInput`, under `name` — the
    /// `FunctionName` that input states, which the caller has already read off it.
    pub fn from_input(name: &str, input: &UserDefinedFunctionInput, now: SystemTime) -> Self {
        Self {
            name: name.to_string(),
            class_name: input.class_name.clone(),
            owner_name: input.owner_name.clone(),
            owner_type: input.owner_type.clone(),
            function_type: input.function_type.clone(),
            resource_uris: input.resource_uris.clone(),
            artifact_location: input.artifact_location.clone(),
            governance_mode: input.governance_mode.clone(),
            create_time: now,
        }
    }

    /// Overwrite this function's definition with the one the client submitted.
    ///
    /// `UserDefinedFunctionInput` is the WHOLE client-settable definition of a function — the
    /// same shape a create submits — so an update writes every member it carries and clears the
    /// ones it omits; what the client sent is exactly what the next read reports. The members no
    /// input carries are left alone, because the client cannot set them: `CreateTime` belongs to
    /// the server, and the database and catalog the function lives in are where the record is
    /// held rather than anything the input states.
    ///
    /// The submitted `FunctionName` is written like any other member, so a request that submits
    /// a different one has RENAMED the function; relocating the entry under its new key is the
    /// caller's job, since the key lives in [`DatabaseEntry::functions`].
    pub fn apply_input(&mut self, input: &UserDefinedFunctionInput) {
        if let Some(name) = input.function_name.as_ref() {
            self.name = name.clone();
        }
        self.class_name = input.class_name.clone();
        self.owner_name = input.owner_name.clone();
        self.owner_type = input.owner_type.clone();
        self.function_type = input.function_type.clone();
        self.resource_uris = input.resource_uris.clone();
        self.artifact_location = input.artifact_location.clone();
        self.governance_mode = input.governance_mode.clone();
    }

    /// Rebuild the modelled `UserDefinedFunction` output shape from what is stored, attributed
    /// to the database and the catalog that hold it — both reported DEFINITELY, because a client
    /// building an ARN or correlating the function across services has nothing else to key on,
    /// and both come from where the record is held, so repeated reads agree.
    pub fn to_user_defined_function(
        &self,
        catalog_id: &str,
        database_name: &str,
    ) -> UserDefinedFunction {
        UserDefinedFunction {
            function_name: Some(self.name.clone()),
            database_name: Some(database_name.to_string()),
            class_name: self.class_name.clone(),
            owner_name: self.owner_name.clone(),
            owner_type: self.owner_type.clone(),
            function_type: self.function_type.clone(),
            create_time: Some(to_date_time(self.create_time)),
            resource_uris: self.resource_uris.clone(),
            artifact_location: self.artifact_location.clone(),
            governance_mode: self.governance_mode.clone(),
            catalog_id: Some(catalog_id.to_string()),
        }
    }
}

impl DatabaseEntry {
    /// Whether this database can hold another user-defined function, i.e. is below
    /// [`MAX_FUNCTIONS_PER_DATABASE`].
    pub fn can_store_function(&self) -> bool {
        self.functions.len() < MAX_FUNCTIONS_PER_DATABASE
    }

    /// The functions this database holds, in name order — the order a listing reports them in,
    /// so two reads of one database agree about where a page ends.
    pub fn functions_ordered(&self) -> Vec<&UserDefinedFunctionEntry> {
        let mut ordered: Vec<&UserDefinedFunctionEntry> = self.functions.values().collect();
        ordered.sort_by(|left, right| left.name.cmp(&right.name));
        ordered
    }
}

/// An empty set of stored functions, as a freshly created database holds.
pub(super) fn no_functions() -> HashMap<String, UserDefinedFunctionEntry> {
    HashMap::new()
}
