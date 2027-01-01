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
//!
//! The members the SERVICE fills in for a definition that left them out are materialised at the
//! write, not at the read: a function whose definition declared no type is of
//! [`DEFAULT_FUNCTION_TYPE`], one whose definition declared no governance mode is governed by
//! [`DEFAULT_GOVERNANCE_MODE`], and one carrying no resource URI carries the empty list of them.
//! Every read of a function therefore reports all three, and a listing filtered by function type
//! judges each stored function by the same type a read of it reports.

use std::collections::HashMap;
use std::time::SystemTime;

use super::{to_date_time, DatabaseEntry, UserDefinedFunction, UserDefinedFunctionInput};

/// Ceiling on the user-defined functions one database may hold, for the same reason as
/// [`super::MAX_TABLES_PER_DATABASE`]: the store is resident memory and a create is reachable
/// by any caller, so the number of records one process will hold is bounded here. A create past
/// the ceiling is refused with the operation's modelled `ResourceNumberLimitExceededException`
/// rather than inserted.
pub const MAX_FUNCTIONS_PER_DATABASE: usize = 1_000;

/// The `FunctionType` a function whose definition declared none is of: the plain function kind,
/// the regular-function value of the modelled `FunctionType` enum
/// (`crate::ops::types::FUNCTION_TYPE_VALUES`), which is what a Hive-era `FunctionInput` — one carrying
/// just a class and its resource URIs — describes. A definition that declares a type keeps it;
/// this is only what an omitted one means.
pub const DEFAULT_FUNCTION_TYPE: &str = "REGULAR_FUNCTION";

/// The `GovernanceMode` a function whose definition declared none is governed by, which
/// `UserDefinedFunctionInput.GovernanceMode` states outright: if no value is specified the
/// default is IAM-only governance, i.e. access controlled by IAM permissions alone
/// (`crate::ops::types::GOVERNANCE_MODE_VALUES`).
pub const DEFAULT_GOVERNANCE_MODE: &str = "IAM_ONLY";

/// The other modelled `GovernanceMode`: the function's access is governed by Lake Formation
/// permissions as well as IAM, which is the mode whose functions have an `ArtifactLocation` and
/// the only mode a read reports that location for.
pub const LAKE_FORMATION_GOVERNANCE_MODE: &str = "LAKE_FORMATION";

/// One stored user-defined function: the whole of `UserDefinedFunctionInput`, plus the instant
/// the create stored it at.
///
/// The members the service itself fills in when the definition left them out — the function's
/// TYPE, its GOVERNANCE MODE and its RESOURCE URIS — are materialised here at the write rather
/// than left absent, so every later read reports the value this function actually has and a
/// listing filtered by function type sees the same type a read does.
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
    /// `FunctionType`, the kind of function the input declared, or
    /// [`DEFAULT_FUNCTION_TYPE`] for one that declared none: every stored function is of some
    /// type.
    pub function_type: String,
    /// `ResourceUris`, "the resource URIs for the function" — EMPTY for a function that carries
    /// none, which is what "no resource URIs" is, a list of length zero being inside the
    /// member's modelled 0..1000 length.
    pub resource_uris: Vec<super::ResourceUri>,
    /// `ArtifactLocation`, the Amazon S3 location holding the function's artifacts, which only a
    /// Lake Formation-governed function has.
    pub artifact_location: Option<String>,
    /// `GovernanceMode`, how access to this function is governed —
    /// [`DEFAULT_GOVERNANCE_MODE`] for a definition that declared none, and fixed at the create:
    /// the mode cannot be changed after the function exists.
    pub governance_mode: String,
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
            function_type: declared_function_type(input),
            resource_uris: input.resource_uris.clone().unwrap_or_default(),
            artifact_location: input.artifact_location.clone(),
            governance_mode: declared_governance_mode(input),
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
    ///
    /// The GOVERNANCE MODE is the one exception, and is left exactly as the create set it:
    /// `UserDefinedFunctionInput.GovernanceMode` states that the governance mode cannot be
    /// changed after the function is created, so neither a definition naming another mode nor
    /// one omitting the member moves a function out of the mode it was created under.
    pub fn apply_input(&mut self, input: &UserDefinedFunctionInput) {
        if let Some(name) = input.function_name.as_ref() {
            self.name = name.clone();
        }
        self.class_name = input.class_name.clone();
        self.owner_name = input.owner_name.clone();
        self.owner_type = input.owner_type.clone();
        self.function_type = declared_function_type(input);
        self.resource_uris = input.resource_uris.clone().unwrap_or_default();
        self.artifact_location = input.artifact_location.clone();
    }

    /// Rebuild the modelled `UserDefinedFunction` output shape from what is stored, attributed
    /// to the database and the catalog that hold it — both reported DEFINITELY, because a client
    /// building an ARN or correlating the function across services has nothing else to key on,
    /// and both come from where the record is held, so repeated reads agree.
    ///
    /// The function's TYPE, its GOVERNANCE MODE and its RESOURCE URIS are reported DEFINITELY
    /// too: every stored function has a type and a governance mode, and the functions holding no
    /// resource URI hold the empty list of them, so a client switching on the type or checking
    /// the governance before applying grants never reads a null where the model declares an
    /// enum.
    ///
    /// `ArtifactLocation` is the one member a read reports CONDITIONALLY, as its own
    /// documentation states: Glue returns it only for a function governed by Lake Formation,
    /// the governance mode whose artifacts that location holds.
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
            function_type: Some(self.function_type.clone()),
            create_time: Some(to_date_time(self.create_time)),
            resource_uris: Some(self.resource_uris.clone()),
            artifact_location: self
                .artifact_location
                .clone()
                .filter(|_| self.governance_mode == LAKE_FORMATION_GOVERNANCE_MODE),
            governance_mode: Some(self.governance_mode.clone()),
            catalog_id: Some(catalog_id.to_string()),
        }
    }

    /// The same projection as [`Self::to_user_defined_function`], as the MULTI-function listing
    /// reports it: identical member for member except the function's TYPE, which the listing
    /// names in the Data Catalog's own camel-case spelling of the value
    /// ([`listed_function_type`]) rather than in the modelled enum's spelling. Both name the same
    /// type; which spelling a response carries is the surface's, so the listing has its own
    /// projection instead of each of its entries being fixed up by the handler.
    pub fn to_listed_user_defined_function(
        &self,
        catalog_id: &str,
        database_name: &str,
    ) -> UserDefinedFunction {
        UserDefinedFunction {
            function_type: Some(listed_function_type(&self.function_type)),
            ..self.to_user_defined_function(catalog_id, database_name)
        }
    }
}

/// A function type as the multi-function listing spells it: the modelled value's words in
/// camel case, so the regular-function type is reported there as `RegularFunction`. The whole
/// value is transformed, so every type — and anything else a stored function's type could be —
/// is spelled the one way rather than one value being special-cased.
fn listed_function_type(function_type: &str) -> String {
    function_type
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &letters.as_str().to_lowercase()
                }
                None => String::new(),
            }
        })
        .collect()
}

/// The `FunctionType` a submitted definition declares, or [`DEFAULT_FUNCTION_TYPE`] for one that
/// declares none — the same reading for a create and for an update, since both submit the WHOLE
/// definition.
fn declared_function_type(input: &UserDefinedFunctionInput) -> String {
    input
        .function_type
        .clone()
        .filter(|function_type| !function_type.is_empty())
        .unwrap_or_else(|| DEFAULT_FUNCTION_TYPE.to_string())
}

/// Whether a submitted definition declares an `OwnerType` that is no member of the enum that
/// member targets — "the owner type" of the function, a `PrincipalType`
/// (`crate::ops::types::PRINCIPAL_TYPE_VALUES`, which is generated from the model, so a value
/// the model adds reaches this check with the model).
///
/// It is judged HERE rather than at the request boundary because this surface answers such a
/// value in its own modelled `InvalidInputException`
/// ([`super::messages::OWNER_TYPE_NOT_VALID`]) rather than in the cross-service constraint
/// envelope, and both writes that take this definition — the create and the update — ask the
/// same question of it.
pub fn owner_type_outside_set(input: &UserDefinedFunctionInput) -> bool {
    input.owner_type.as_deref().is_some_and(|owner_type| {
        !crate::ops::types::PRINCIPAL_TYPE_VALUES.contains(&owner_type)
    })
}

/// Whether a function governed by `governance_mode` is missing the artifact location that
/// governance requires of it.
///
/// `UserDefinedFunctionInput.ArtifactLocation` states the requirement outright: the Amazon S3
/// location that contains the function's artifacts is "Required when `GovernanceMode` is
/// `LAKE_FORMATION`", because that is the location Lake Formation registers and grants data
/// access on — so a Lake Formation-governed definition carrying none describes a function whose
/// artifacts are nowhere, and no write may leave one stored in that state.
///
/// It takes the governance mode SEPARATELY from the definition because the mode is fixed at the
/// create and cannot be changed afterwards: a create judges the definition's own declared mode,
/// while a later write of the same definition is judged against the mode the function already
/// has.
pub fn artifact_location_missing(
    governance_mode: &str,
    input: &UserDefinedFunctionInput,
) -> bool {
    governance_mode == LAKE_FORMATION_GOVERNANCE_MODE
        && input
            .artifact_location
            .as_deref()
            .is_none_or(str::is_empty)
}

/// The matcher a listing of functions selects names with, or the statement the compile made
/// about a value that is no regular expression at all.
///
/// `GetUserDefinedFunctionsRequest$Pattern` is "a function-name pattern string that filters the
/// function definitions returned", and this surface reads such a value as a REGULAR EXPRESSION
/// exactly as written — no wildcard of its own, so a value that is no expression is no filter
/// and is refused with the statement the compile made about it
/// ([`super::messages::invalid_function_name_pattern`]) rather than silently selecting nothing or
/// everything. That makes this surface's pattern language its own, and deliberately not the
/// catalog table listings' ([`super::compile_name_pattern`], where a `*` stands for any run of
/// characters): the two surfaces are recorded relaying the diagnostics of two different
/// compilers, so a value one takes is not a value the other takes.
///
/// A name is selected when the expression matches ANY part of it, which is what the compiled
/// matcher answers unanchored — the filter is a search over each name rather than a template the
/// whole name has to fill.
///
/// The program the matcher is compiled to is bounded by [`super::MAX_PATTERN_PROGRAM_BYTES`], as
/// every caller-written pattern this service compiles is; an expression past it is an expression
/// this listing builds no matcher for, which the compile states about it.
pub fn compile_function_name_pattern(pattern: &str) -> Result<::regex::Regex, String> {
    if let Some(statement) = ::service_common::pattern_syntax_fault::quoted_pattern_fault(pattern) {
        return Err(statement);
    }
    ::regex::RegexBuilder::new(pattern)
        .size_limit(super::MAX_PATTERN_PROGRAM_BYTES)
        .build()
        .map_err(|_| ::service_common::pattern_syntax_fault::quoted_pattern_too_large(pattern))
}

/// The `GovernanceMode` a submitted definition declares, or [`DEFAULT_GOVERNANCE_MODE`] for one
/// that declares none. Read only at the CREATE: the mode is fixed from then on.
pub fn declared_governance_mode(input: &UserDefinedFunctionInput) -> String {
    input
        .governance_mode
        .clone()
        .filter(|mode| !mode.is_empty())
        .unwrap_or_else(|| DEFAULT_GOVERNANCE_MODE.to_string())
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
