// SPDX-License-Identifier: CC0-1.0

//! The cluster parameter catalog and parameter rules of the one AWS `rds` front door.
//!
//! Amazon RDS, Amazon DocumentDB and Amazon Neptune are three Smithy models of ONE AWS
//! front door (`AmazonRDSv19`, API version 2014-10-31, `awsQuery`,
//! `endpointPrefix`/`sigv4Name` `rds` on all three), so the cluster-parameter-group control
//! plane they expose is one control plane: the same `ParameterName`/`ParameterValue`
//! vocabulary, the same `ApplyMethod` enum, the same `Source` filter and the same engine
//! parameter catalog per family. Each of those crates keeps its own generated shapes and
//! its own state; what they share — the catalog, the value rule over it, and the rules the
//! model's documentation states for a parameter group's name, family and apply method —
//! lives here once, so two services cannot disagree about them.
//!
//! Nothing here names a modelled shape: it is pure data plus the rules over it, and each
//! service projects it onto its own `Parameter` / `DBClusterParameterGroup` shapes.

/// `Parameter$Source` as a response REPORTS it for a parameter whose value the caller set.
///
/// The request side and the response side use different names for the same three sources:
/// `DescribeDBClusterParametersMessage$Source` documents the filter vocabulary ("parameter
/// sources can be `engine`, `service`, or `customer`"), while a reported `Parameter$Source`
/// names the caller `user`, the engine's published default `engine-default` and the
/// service's own `system`. [`parameter_source_filter`] is the one place that mapping lives,
/// and both names of a source select it.
pub const PARAMETER_SOURCE_USER: &str = "user";
/// The reported `Parameter$Source` of a parameter carrying the engine's published default;
/// see [`PARAMETER_SOURCE_USER`].
pub const PARAMETER_SOURCE_ENGINE_DEFAULT: &str = "engine-default";
/// The reported `Parameter$Source` of a parameter the service itself sets; see
/// [`PARAMETER_SOURCE_USER`]. This emulator sets none, so nothing is reported under it.
pub const PARAMETER_SOURCE_SYSTEM: &str = "system";

/// `ApplyMethod`: the model's enum is `immediate | pending-reboot`
/// (`smithy_query(query="shape", shape="ApplyMethod")`).
pub const APPLY_METHOD_IMMEDIATE: &str = "immediate";
/// See [`APPLY_METHOD_IMMEDIATE`]. This is the method a change gets when the caller names
/// none: a parameter whose change has not been applied is the group's pending state, and
/// `Parameter$ApplyMethod` ("indicates when to apply parameter updates") carries it back.
pub const APPLY_METHOD_PENDING_REBOOT: &str = "pending-reboot";

/// `Parameter$DataType` ("the valid data type for the parameter") of a parameter that is a
/// SWITCH: the engines publish its two values as that parameter's `AllowedValues`, and a
/// value outside them failed the data type rather than an enumeration, so it is refused as
/// such ([`invalid_boolean_value_message`]).
pub const DATA_TYPE_BOOLEAN: &str = "boolean";

/// `Parameter$DataType` of a parameter whose value is a SELECTION of the words its
/// `AllowedValues` publishes rather than one of them: the value is the chosen words,
/// comma-separated, so each of them is held to the published set on its own
/// ([`ClusterParameterSpec::unadmitted_part`]) and a refusal names the word that fell outside
/// it rather than the whole list ([`validate_known_setting`]).
pub const DATA_TYPE_LIST: &str = "list";

/// `Parameter$ApplyType` for a parameter that takes effect only after the instances in the
/// cluster are rebooted.
pub const APPLY_TYPE_STATIC: &str = "static";
/// `Parameter$ApplyType` for a parameter that can take effect without a reboot.
pub const APPLY_TYPE_DYNAMIC: &str = "dynamic";

/// `ModifyDBClusterParameterGroup`'s own documentation: "A maximum of 20 parameters can be
/// modified in a single request." An over-bound request is refused, not truncated.
pub const MAX_PARAMETERS_PER_MODIFY: usize = 20;

/// The longest `DBClusterParameterGroupName` a service stores; see
/// [`validate_parameter_group_name`] for the model documentation that states it.
pub const MAX_PARAMETER_GROUP_NAME_LEN: usize = 255;

/// Which parameters a describe's `Source` asks for.
///
/// A `Source` is a FILTER, not a constraint: the member is documented as selecting
/// parameters "for a specific source", so a value that names no source this service knows
/// selects nothing rather than being refused — the same answer the real service gives, and
/// the reason a `Source` can never turn a missing group's 404 into a 400.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterSourceFilter {
    /// The group's own parameters: the ones a caller set.
    Customer,
    /// The parameters the engine family publishes, with their default values.
    Engine,
    /// The parameters the managed service itself supplies the value of, rather than the
    /// engine's own build: the ones a report carries under [`PARAMETER_SOURCE_SYSTEM`].
    Service,
    /// A value naming no source this service knows: it selects nothing.
    Unknown,
}

/// The source a describe's `Source` names, by either of that source's two names, defaulting
/// to the group's own parameters when the caller names none; see [`PARAMETER_SOURCE_USER`]
/// for where the two vocabularies come from.
///
/// The value is read WITHOUT case, the way every other published name these front doors
/// resolve is: AWS publishes each source lowercase, so a differently-cased value still names
/// the one source it can only have meant.
pub fn parameter_source_filter(source: Option<&str>) -> ParameterSourceFilter {
    match source {
        None => ParameterSourceFilter::Customer,
        Some(value)
            if value.eq_ignore_ascii_case("customer")
                || value.eq_ignore_ascii_case(PARAMETER_SOURCE_USER) =>
        {
            ParameterSourceFilter::Customer
        }
        Some(value)
            if value.eq_ignore_ascii_case("engine")
                || value.eq_ignore_ascii_case(PARAMETER_SOURCE_ENGINE_DEFAULT) =>
        {
            ParameterSourceFilter::Engine
        }
        Some(value)
            if value.eq_ignore_ascii_case("service")
                || value.eq_ignore_ascii_case(PARAMETER_SOURCE_SYSTEM) =>
        {
            ParameterSourceFilter::Service
        }
        Some(_) => ParameterSourceFilter::Unknown,
    }
}

/// One parameter an engine family publishes: what `DescribeDBClusterParameters` reports
/// about it and what `ModifyDBClusterParameterGroup` admits as its value.
#[derive(Debug, Clone, Copy)]
pub struct ClusterParameterSpec {
    /// `Parameter$ParameterName`.
    pub name: &'static str,
    /// `Parameter$ApplyType`; see [`APPLY_TYPE_STATIC`].
    pub apply_type: &'static str,
    /// `Parameter$DataType`: `string`, `integer`, `float` or [`DATA_TYPE_BOOLEAN`], which is
    /// also how [`Self::admits`] reads [`Self::allowed_values`] and which of the refusal
    /// wordings a value outside them carries ([`validate_known_setting`]).
    pub data_type: &'static str,
    /// `Parameter$AllowedValues`: either a comma-separated enumeration of the admitted
    /// values, or a `<low>-<high>` range for a numeric parameter.
    pub allowed_values: &'static str,
    /// The value the engine runs with until a caller sets one.
    pub default_value: &'static str,
    /// Whether the published list PINS [`Self::default_value`] for this parameter at all; see
    /// [`Self::published_default`].
    pub publishes_default: bool,
    /// `Parameter$IsModifiable`.
    pub is_modifiable: bool,
    /// `Parameter$MinimumEngineVersion`.
    pub minimum_engine_version: &'static str,
    /// `Parameter$Description`.
    pub description: &'static str,
}

impl ClusterParameterSpec {
    /// `Parameter$ParameterValue` for this entry — "the value of the parameter" — as a report of
    /// the engine's own defaults carries it: the value the published list pins, and `None` where
    /// it pins none.
    ///
    /// The two are different facts a list writes with the same empty column, which is why the
    /// entry states which of them it means ([`Self::publishes_default`]). A parameter the engine
    /// AUTOSIZES at startup, or whose value one of its releases settles per connection, has no
    /// value pinned for it and the member is left out, since an empty value would say the engine
    /// runs the setting at the empty value. A parameter whose pinned value IS the empty one — a
    /// configuration document, an endpoint, a role, a feature selection that the engine runs
    /// without until a caller writes one — reports that empty value, because a caller reading the
    /// member to learn the default must not have to tell an absent member from an empty default.
    pub fn published_default(&self) -> Option<&'static str> {
        self.publishes_default.then_some(self.default_value)
    }

    /// The `<low>-<high>` halves of a range [`Self::allowed_values`], or `None` when the
    /// entry is not a range at all (a single admitted value).
    ///
    /// A low bound may itself be NEGATIVE — PostgreSQL publishes `-1-2147483647` for a
    /// parameter whose `-1` disables it — so the separator is the first `-` AFTER the first
    /// character; splitting at the first `-` anywhere would read that low bound as empty and
    /// refuse the published value.
    pub fn range(&self) -> Option<(&'static str, &'static str)> {
        let values = self.allowed_values;
        let offset = values.get(1..)?.find('-')? + 1;
        Some((&values[..offset], &values[offset + 1..]))
    }

    /// Whether [`Self::allowed_values`] publishes a numeric RANGE (`<low>-<high>`) rather
    /// than an enumeration of admitted values.
    ///
    /// The two forms are refused in different words ([`validate_known_setting`]), and the
    /// test is the one [`Self::admits`] already makes: a comma makes the entry an
    /// enumeration, and otherwise it is a range only when it parses as one for this
    /// parameter's numeric [`Self::data_type`]. Anything else is a single admitted value,
    /// which is an enumeration of one.
    pub fn publishes_a_range(&self) -> bool {
        !self.allowed_values.contains(',')
            && self.range().is_some()
            && matches!(self.data_type, "integer" | "float")
    }

    /// Whether this parameter admits `value`: whether no part of it falls outside the
    /// published domain ([`Self::unadmitted_part`]).
    pub fn admits(&self, value: &str) -> bool {
        self.unadmitted_part(value).is_none()
    }

    /// The part of `value` this parameter does NOT admit, or `None` when the whole of it is
    /// admitted.
    ///
    /// For a parameter whose value is ONE value of the published domain that part is the
    /// value itself. For a parameter published as a [`DATA_TYPE_LIST`] the value is a
    /// comma-separated SELECTION of the published words, so each word is held to the domain on
    /// its own and the part at fault is the first word outside it — which is what a refusal
    /// names ([`validate_known_setting`]), since the request's other words are legal. A
    /// selection of no words at all is the empty value, admitted for an entry whose published
    /// value IS that empty selection and refused for one the published list carries a value
    /// for.
    pub fn unadmitted_part<'a>(&self, value: &'a str) -> Option<&'a str> {
        if self.data_type == DATA_TYPE_LIST {
            if value.is_empty() {
                // The empty value selects no word at all. It is admitted where the published
                // list states it as the parameter's OWN value — the engine runs that setting
                // at the empty selection, which is how a catalog writes "none of them" for a
                // parameter publishing no word for it — and is otherwise a value outside the
                // published domain, refused like any other word the domain does not carry.
                return (!self.default_value.is_empty()).then_some(value);
            }
            return value
                .split(',')
                .map(str::trim)
                .find(|word| !self.admits_one(word));
        }
        (!self.admits_one(value)).then_some(value)
    }

    /// Whether this parameter admits `value` as ONE value of its published domain, reading
    /// [`Self::allowed_values`] the way [`Self::data_type`] says: a comma-separated
    /// enumeration is matched WITHOUT REGARD TO CASE ([`value_matches_published`]), and a
    /// `<low>-<high>` range ([`Self::range`]) is parsed as the numeric type and bounds-checked
    /// inclusively.
    ///
    /// An integer bound is read as a WIDE integer, because an engine's published domain can
    /// reach past the largest signed 64-bit value: a cache size in bytes on a 64-bit build is
    /// bounded by the unsigned 64-bit range, and reading such a bound as a narrower integer
    /// would fail to parse and refuse every value the engine admits.
    ///
    /// A parameter the engine publishes NO allowed values for admits every value: the empty
    /// column is how a catalog writes "the engine publishes none" — a parameter whose value is
    /// a free-form string, an ARN among them, is bounded by nothing the API publishes — and
    /// the member is reported as absent rather than empty for the same reason.
    fn admits_one(&self, value: &str) -> bool {
        if self.allowed_values.is_empty() {
            return true;
        }
        if self.allowed_values.contains(',') {
            return self
                .allowed_values
                .split(',')
                .map(str::trim)
                .any(|allowed| value_matches_published(allowed, value));
        }
        match self.range() {
            Some((low, high)) if self.data_type == "integer" => {
                match (
                    value.parse::<i128>(),
                    low.trim().parse::<i128>(),
                    high.trim().parse::<i128>(),
                ) {
                    (Ok(value), Ok(low), Ok(high)) => (low..=high).contains(&value),
                    _ => false,
                }
            }
            Some((low, high)) if self.data_type == "float" => {
                match (
                    value.parse::<f64>(),
                    low.trim().parse::<f64>(),
                    high.trim().parse::<f64>(),
                ) {
                    (Ok(value), Ok(low), Ok(high)) => value >= low && value <= high,
                    _ => false,
                }
            }
            _ => value_matches_published(self.allowed_values, value),
        }
    }
}

/// Whether the value a request carries IS the published value `allowed`: the two spellings
/// compared without regard to CASE.
///
/// A published `AllowedValues` entry names one of an engine setting's words, and an engine
/// setting's word is case-insensitive — the words of one engine's settings are published in
/// lower case and those of another's in upper case, for the same concept and even for two
/// settings of one family — so what a request spells differently in case names the same
/// published value rather than a value outside the domain. Nothing in the model says
/// otherwise: `Parameter$ParameterValue` carries no case constraint, and neither does the
/// `Parameters` member of either modify.
///
/// Only the COMPARISON folds case. What a group stores is the spelling the request carried,
/// verbatim, which is what a report of the parameter then carries back — this answers whether
/// a value is admitted and never what is kept.
///
/// Recorded behaviour: a parameter group of a family whose published domain for a setting is
/// in lower case takes that setting in upper case and reports it back as submitted (in the
/// behavioral corpus `simparity-behavioral-aws-v1`, checks
/// `rds.modify-db-parameter-group-binlog-row-image-casing-preserved` and
/// `cloudformation__rds.deploy-cfn-rds-db-parameter-group-binlog-row-image-casing-preserved`).
fn value_matches_published(allowed: &str, value: &str) -> bool {
    allowed.eq_ignore_ascii_case(value)
}

/// The prefix of every Amazon DocumentDB cluster parameter group family (`docdb3.6`,
/// `docdb4.0`, `docdb5.0`), which is how [`published_parameters`] decides whether this
/// catalog covers the family a group was created with.
pub const DOCDB_PARAMETER_GROUP_FAMILY_PREFIX: &str = "docdb";

/// The cluster parameter group families Amazon DocumentDB publishes, one per engine major
/// version, as the engine catalog of the one `rds` front door publishes those versions
/// ([`crate::docdb_engine_catalog::parameter_group_families`], which the test below holds
/// this list to): a family exists exactly for a major line that door serves. A
/// `docdb`-prefixed family outside this set names no DocumentDB engine version.
pub const DOCDB_PARAMETER_GROUP_FAMILIES: [&str; 4] =
    ["docdb3.6", "docdb4.0", "docdb5.0", "docdb8.0"];

/// The `Parameter$Source` a report carries for a cluster parameter of
/// [`DOCDB_CLUSTER_PARAMETERS`] whose value no caller has set.
///
/// `Parameter$Source` is "the source of the parameter value"
/// (`smithy_query(query="doc", shape="Parameter", member="Source")`), and the three sources it
/// names are the caller ([`PARAMETER_SOURCE_USER`]), the engine's own build
/// ([`PARAMETER_SOURCE_ENGINE_DEFAULT`]) and the managed service around that engine
/// ([`PARAMETER_SOURCE_SYSTEM`]). Nearly every parameter this catalog publishes bounds a
/// facility the managed SERVICE runs around the document engine — the audit log, the
/// change-stream log and how long it is kept, the compression new collections are created
/// with, the profiler and the operations it records, the TLS termination of a connection, and
/// the monitor that expires documents — rather than a setting the engine's own build settles,
/// so the value published for each of them comes from the service and a report of one carries
/// that source until a caller sets it.
///
/// Recorded behaviour: the cluster-level engine-default report of a `docdb` family carries
/// `system` on the entries of this catalog that bound such a facility, where the relational
/// engines' cluster catalogs carry it on the entries bounding a service facility alone. The
/// entries this engine's own build settles are the exception this catalog names
/// ([`DOCDB_ENGINE_SETTLED_PARAMETERS`]).
pub const DOCDB_PUBLISHED_PARAMETER_SOURCE: &str = PARAMETER_SOURCE_SYSTEM;

/// The document engine's cluster parameters whose reported value the ENGINE's own build
/// settles rather than the managed service around it, and which a report therefore carries
/// under [`PARAMETER_SOURCE_ENGINE_DEFAULT`] instead of [`DOCDB_PUBLISHED_PARAMETER_SOURCE`].
///
/// The recovery point objective of a global database is the one such entry this catalog
/// publishes: it is the lag threshold the engine itself blocks a user commit at, a decision
/// the server makes as it commits rather than a bound on a facility the managed service runs
/// beside the engine, and the published record of it carries no value at all — the engine runs
/// with no threshold until a caller sets one.
///
/// Recorded behaviour: the cluster-level engine-default report of a `docdb` family carries
/// `engine-default` on this entry and `system` on every other.
pub const DOCDB_ENGINE_SETTLED_PARAMETERS: [&str; 1] = [DOCDB_GLOBAL_DATABASE_RPO];

/// The document engine's cluster parameter that bounds the recovery point objective of a
/// GLOBAL database the clusters of this engine are members of; see
/// [`DOCDB_ENGINE_SETTLED_PARAMETERS`].
pub const DOCDB_GLOBAL_DATABASE_RPO: &str = "global_db_rpo";

/// `Parameter$Source` — "the source of the parameter value" — a report of the document
/// engine's cluster parameter `name` carries while no caller has set it.
///
/// It is a fact about the PARAMETER rather than about the call that reports it, so every view
/// of the one front door this engine is served by answers it from here and the views cannot
/// report one parameter under two sources: the managed service for an entry bounding a
/// facility it runs around the engine ([`DOCDB_PUBLISHED_PARAMETER_SOURCE`]) and the engine's
/// own build for an entry that build settles ([`DOCDB_ENGINE_SETTLED_PARAMETERS`]).
#[must_use]
pub fn docdb_published_parameter_source(name: &str) -> &'static str {
    if DOCDB_ENGINE_SETTLED_PARAMETERS.contains(&name) {
        return PARAMETER_SOURCE_ENGINE_DEFAULT;
    }
    DOCDB_PUBLISHED_PARAMETER_SOURCE
}

/// The cluster parameters the Amazon DocumentDB families publish, in `ParameterName` ORDER,
/// which is the order every report over them publishes them in.
///
/// Source: the Amazon DocumentDB Developer Guide's "Amazon DocumentDB cluster parameters"
/// page, which lists each parameter with its allowed values, default, data type, apply type
/// and the engine version it appeared in, together with the RECORDED cluster-level
/// engine-default report of a `docdb` family, which is what the API itself publishes for them:
/// the recorded report is what settles which entries the list carries at all — the entries the
/// 8.0 line added (the collection compression a new collection is created with and the
/// recovery point objective of a global database) are published because that report carries
/// them, each with the columns it reports. `tls`'s allowed values are also in the model's own
/// documentation — `smithy_query(query="doc", shape="Parameter", member="ParameterValue")`
/// reads "Valid values are: enabled, disabled, fips-140-3, tls1.2+, tls1.3+".
///
/// `allowed_values` is written the way the API reports it: a comma-separated enumeration
/// with no spaces, or a `<low>-<high>` range for a numeric parameter.
///
/// `description` is the text the API itself reports for the parameter, as the guide's
/// `describe-db-cluster-parameters` / `describe-engine-default-cluster-parameters` output
/// prints it ("Enables auditing on cluster.", "TLS Settings", …) — a
/// paraphrase would report a `Parameter$Description` the service never reports.
///
/// The catalog is not narrowed per family or Region: the model documents the value set
/// without that distinction, so a value it lists is admitted for every `docdb` family
/// rather than refused on a guess about which engine version carries it.
pub const DOCDB_CLUSTER_PARAMETERS: &[ClusterParameterSpec] = &[
    ClusterParameterSpec {
        name: "audit_logs",
        apply_type: APPLY_TYPE_DYNAMIC,
        // The setting names WHICH operations are audited rather than one word of a domain:
        // a value is a comma-separated selection of the event classes below, which is what
        // the published `DataType` says it is ([`DATA_TYPE_LIST`]) and how each word of a
        // submitted value is held to the domain on its own.
        data_type: DATA_TYPE_LIST,
        // The published domain, in the order the published record carries it: the two
        // switches, the three event classes, and the two words that select all of them and
        // none of them.
        allowed_values: "enabled,disabled,ddl,dml_read,dml_write,all,none",
        default_value: "disabled",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "4.0.0",
        description: "Enables auditing on cluster.",
    },
    ClusterParameterSpec {
        name: "change_stream_log_retention_duration",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
        // One hour to SEVEN DAYS, in seconds: the published range of how long the change
        // stream log is kept.
        allowed_values: "3600-604800",
        default_value: "10800",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "4.0.0",
        description: "Duration of time in seconds that the change stream log is retained and \
                      can be consumed.",
    },
    ClusterParameterSpec {
        // The compression the engine applies to the documents of a collection created without
        // one, published with the two codecs it compresses with beside the word that turns
        // compression off. It arrived with the 8.0 line, so the earlier families publish no
        // such entry.
        name: "default_collection_compression",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "string",
        allowed_values: "disabled,lz4,zstd",
        default_value: "zstd",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "8.0.0",
        description: "Default document compression setting for new collections in cluster",
    },
    ClusterParameterSpec {
        // The recovery point objective of a GLOBAL database, in seconds: the lag at which the
        // engine stops accepting a user commit on the primary cluster. The engine runs with no
        // threshold until a caller sets one, so the published record pins no value
        // ([`ClusterParameterSpec::published_default`]).
        name: DOCDB_GLOBAL_DATABASE_RPO,
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
        // Twenty seconds up, the published floor under which a threshold would block commits
        // faster than the replication it measures can clear them.
        allowed_values: "20-2147483647",
        default_value: "",
        publishes_default: false,
        is_modifiable: true,
        minimum_engine_version: "8.0.1",
        description: "(s) Recovery point objective threshold, in seconds, that blocks user \
                      commits when it is violated.",
    },
    ClusterParameterSpec {
        // Which generation of the engine's query planner a cluster runs. The published domain
        // is the three generations it ships, written as the release numbers the planner itself
        // carries, which is why the published data type is `float` and not an enumeration of
        // words.
        name: "planner_version",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "float",
        allowed_values: "1.0,2.0,3.0",
        default_value: "3.0",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "8.0.0",
        description: "Planner version to execute the query",
    },
    ClusterParameterSpec {
        name: "profiler",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "string",
        allowed_values: "enabled,disabled",
        default_value: "disabled",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "4.0.0",
        description: "Enables profiling for slow operations",
    },
    ClusterParameterSpec {
        name: "profiler_sampling_rate",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "float",
        allowed_values: "0.0-1.0",
        default_value: "1.0",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "4.0.0",
        description: "Sampling rate for logged operations",
    },
    ClusterParameterSpec {
        name: "profiler_threshold_ms",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
        allowed_values: "50-2147483646",
        default_value: "100",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "4.0.0",
        description: "Operations taking longer than profiler_threshold_ms are logged or \
                      profiled.",
    },
    ClusterParameterSpec {
        name: "tls",
        apply_type: APPLY_TYPE_STATIC,
        data_type: "string",
        // The enumeration as the API REPORTS it, which is the order the guide's
        // `describe-db-cluster-parameters` output prints for this parameter — `disabled`
        // before `enabled` — and not the order the model's prose happens to introduce the
        // values in. The reported string is also the one a refusal of a value outside it
        // quotes ([`validate_known_setting`]), so the report and the refusal cannot
        // disagree about either the set or its order.
        allowed_values: "disabled,enabled,fips-140-3,tls1.2+,tls1.3+",
        default_value: "enabled",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "3.6.0",
        description: "TLS Settings",
    },
    ClusterParameterSpec {
        name: "ttl_monitor",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "string",
        allowed_values: "enabled,disabled",
        default_value: "enabled",
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "3.6.0",
        description: "Enables TTL Monitoring",
    },
];

/// `Parameter$DataType` of a setting whose value is text the engine reads as a whole: a
/// configuration document, an endpoint, a role ARN, or one of the words the entry's own
/// `allowed_values` publishes.
const DATA_TYPE_STRING: &str = "string";

/// `Parameter$DataType` of a setting whose value is a whole number.
const DATA_TYPE_INTEGER: &str = "integer";

/// The two values the graph engine publishes for a SWITCH, as its `AllowedValues` column: off
/// and on, in that order.
const SWITCH_VALUES: &str = "0,1";

/// The value a switch the engine ships turned OFF publishes as its default.
const SWITCH_OFF: &str = "0";

/// The description the graph engine publishes for its query timeout, the one text its control
/// plane reports for that parameter at either level a group carries it — a DB parameter
/// group's and a DB cluster parameter group's — so it lives in one place.
///
/// A catalog description is FIXED text belonging to the parameter in that engine's catalog,
/// reported byte for byte, including the terminating period the graph engine writes.
pub const NEPTUNE_QUERY_TIMEOUT_DESCRIPTION: &str = "Graph query timeout (ms).";

/// The CLUSTER parameters the graph engine publishes — what a DB CLUSTER parameter group of
/// one of its families carries — in `ParameterName` order, which is the order its reports
/// publish them in.
///
/// Amazon RDS and Amazon Neptune are two views of ONE front door (see this module's header),
/// so this is the one catalog both of them answer a cluster-level engine-default report and a
/// cluster parameter group's own listing from.
///
/// Source: the "DB cluster parameter group parameters" section of the Amazon Neptune User
/// Guide, which lists each parameter with its data type, allowed values, default and apply
/// type, together with the RECORDED cluster-level engine-default report of a family, which is
/// what the API itself publishes for them — the recorded report is what settles a column the
/// two disagree about (`neptune_autoscaling_config` is reported `static`) and which LEVEL
/// publishes a parameter (its `neptune_dfe_query_engine` and `neptune_result_cache` are
/// reported by the DB-parameter report, [`NEPTUNE_DB_PARAMETERS`], and not here).
///
/// Unlike the relational engines' catalogs this is the WHOLE published list rather than a
/// sample of it: the graph engine's settings are the ones its managed service defines and the
/// guide publishes all of them in one table, which is what lets a name outside this list be
/// refused as no cluster parameter of the family. An entry missing from it would refuse a
/// parameter a caller really has.
///
/// A setting the engine bounds by no published domain — a configuration document, an endpoint,
/// a role ARN, a feature list, a cache whose default is per DB instance class — publishes an
/// empty `allowed_values` column and reports that member as absent, the same reading the
/// relational catalogs' role-ARN entries get.
///
/// Its VALUE is a different matter: this list pins one for every entry it carries
/// ([`ClusterParameterSpec::published_default`]), and the value it pins for such a setting is
/// the EMPTY one — the engine runs with no document, no endpoint, no role and no feature
/// selected until a caller writes one — so the report carries an empty `ParameterValue` rather
/// than leaving the member out. The `description` of each entry is the engine's own published
/// text for that parameter, reported byte for byte.
pub const NEPTUNE_CLUSTER_PARAMETERS: &[ClusterParameterSpec] = &[
    neptune_parameter(
        // The read replicas a cluster scales out to are configured by a configuration
        // DOCUMENT (their capacity range and schedule), which no published domain bounds and
        // which the engine runs without until a caller sets one. The configuration is read as
        // the instances start, so a change takes a reboot, which is the apply type the
        // recorded report carries for it.
        "neptune_autoscaling_config",
        APPLY_TYPE_STATIC,
        DATA_TYPE_STRING,
        "",
        "",
        "Reader Configs for Autoscaled Readers",
    ),
    neptune_parameter(
        "neptune_enable_audit_log",
        APPLY_TYPE_STATIC,
        DATA_TYPE_BOOLEAN,
        SWITCH_VALUES,
        SWITCH_OFF,
        "Toggle audit logging for Neptune",
    ),
    neptune_parameter(
        // Whether the engine accepts an edge id the SERVER generates inline for an edge a
        // request writes without one. It is settled as the engine starts, so the switch takes
        // a reboot, and the engine ships it turned off.
        "neptune_enable_inline_server_generated_edge_id",
        APPLY_TYPE_STATIC,
        DATA_TYPE_BOOLEAN,
        SWITCH_VALUES,
        SWITCH_OFF,
        "Toggle inline server generated edge id",
    ),
    neptune_parameter(
        // The engine starts writing the slow-query log as soon as the parameter changes, so
        // the change needs no reboot; the guide publishes the three levels below, with logging
        // off by default.
        "neptune_enable_slow_query_log",
        APPLY_TYPE_DYNAMIC,
        DATA_TYPE_STRING,
        "disabled,info,debug",
        "disabled",
        "Enable Slow query logs for Neptune",
    ),
    neptune_parameter(
        // The lab-mode features are chosen as the instances start, so a change takes a reboot.
        // The value is the `<feature>=enabled` list the guide describes, whose entries are the
        // experimental features of the release the family runs: no closed domain is published
        // for it, and the engine runs with no feature turned on until a caller names one.
        "neptune_lab_mode",
        APPLY_TYPE_STATIC,
        DATA_TYPE_STRING,
        "",
        "",
        "Enables Neptune engine experimental features",
    ),
    neptune_parameter(
        // The cache is built as an instance starts, so turning it on or off takes a reboot.
        // The guide publishes its default per DB instance class rather than as one value for
        // the engine — the cache is on where the class has the storage for it — so this entry
        // publishes no engine default.
        "neptune_lookup_cache",
        APPLY_TYPE_STATIC,
        DATA_TYPE_STRING,
        "",
        "",
        "Enable or disable the Neptune lookup cache",
    ),
    neptune_parameter(
        // The endpoint a model is served from is reached per inference request, so a change to
        // it needs no reboot; an endpoint name is bounded by no published domain and the engine
        // has no default one.
        "neptune_ml_endpoint",
        APPLY_TYPE_DYNAMIC,
        DATA_TYPE_STRING,
        "",
        "",
        "Neptune ML inference endpoint",
    ),
    neptune_parameter(
        // The role the cluster assumes for a machine-learning call is read per call, so a
        // change to it needs no reboot. A role ARN is bounded by no published domain and has no
        // engine default.
        "neptune_ml_iam_role",
        APPLY_TYPE_DYNAMIC,
        DATA_TYPE_STRING,
        "",
        "",
        "IAM role ARN used for integration with Neptune ML",
    ),
    neptune_parameter(
        // The threshold is read as each query finishes, so a change to it takes effect without
        // a reboot; the guide publishes the engine's own threshold as 5000 ms and bounds the
        // setting by no published range.
        "neptune_slow_query_log_threshold",
        APPLY_TYPE_DYNAMIC,
        DATA_TYPE_INTEGER,
        "",
        "5000",
        "Slow query log threshold in milliseconds",
    ),
    neptune_parameter(
        "neptune_streams",
        APPLY_TYPE_STATIC,
        DATA_TYPE_BOOLEAN,
        SWITCH_VALUES,
        SWITCH_OFF,
        "Enable or disable Neptune Streams feature",
    ),
    neptune_parameter(
        // The retention of a stream record is a property of the stream the engine is already
        // serving, so a change to it needs no reboot; the guide publishes its valid range as 1
        // to 90 days, with 7 the engine's own default.
        "neptune_streams_expiry_days",
        APPLY_TYPE_DYNAMIC,
        DATA_TYPE_INTEGER,
        "1-90",
        "7",
        "The number of days the cluster keeps the change-log records of its graph.",
    ),
];

/// The DB (instance) parameters the graph engine publishes — what a DB PARAMETER GROUP of one
/// of its families carries — in `ParameterName` order; see [`NEPTUNE_CLUSTER_PARAMETERS`] for
/// the source of the columns and for what the catalog does and does not claim.
///
/// These are the settings that configure ONE DB instance of a cluster rather than the cluster
/// as a whole: which engine runs a query, how long a query may take, and whether query results
/// are cached on the instance. The two levels publish DISJOINT parameters — a setting belongs
/// to the level whose group carries it — so neither table reports the other's.
///
/// Source: the "Neptune DB parameters" section of the Amazon Neptune User Guide together with
/// the RECORDED DB-parameter engine-default report of a family, which publishes these three
/// rows: the query engine (`enabled,viaQueryHint`, run only where a query asks for it by
/// default), the query timeout, and the result cache (a switch the engine ships off).
pub const NEPTUNE_DB_PARAMETERS: &[ClusterParameterSpec] = &[
    neptune_parameter(
        // Which engine runs a query is settled when the instance starts, so the switch takes a
        // reboot.
        "neptune_dfe_query_engine",
        APPLY_TYPE_STATIC,
        DATA_TYPE_STRING,
        "enabled,viaQueryHint",
        "viaQueryHint",
        "DFE engine settings",
    ),
    neptune_parameter(
        // A change to it takes effect only once the DB instance is rebooted, which is what
        // `static` tells a caller: the engine's parameter reference lists the parameter as one
        // whose change requires a reboot. The bounds are the smallest timeout the engine
        // accepts and the largest whole number it reads, and it runs at two minutes until a
        // caller sets one.
        "neptune_query_timeout",
        APPLY_TYPE_STATIC,
        DATA_TYPE_INTEGER,
        "10-2147483647",
        "120000",
        NEPTUNE_QUERY_TIMEOUT_DESCRIPTION,
    ),
    neptune_parameter(
        // The result cache is allocated as the instance starts, so the switch takes a reboot,
        // and the engine ships it turned off.
        "neptune_result_cache",
        APPLY_TYPE_STATIC,
        DATA_TYPE_BOOLEAN,
        SWITCH_VALUES,
        SWITCH_OFF,
        "Enable or disable Result Cache feature",
    ),
];

/// One entry of the graph engine's catalogs, so the two tables above read as tables. Columns,
/// in order: the parameter name, when a change to it takes effect, its data type, the domain
/// the engine publishes for it, the value the engine runs it at, and the engine's own catalog
/// text for it.
///
/// Every parameter those tables carry is modifiable, and the engine publishes no
/// `MinimumEngineVersion` for one — its parameter table states a setting's own introduction
/// nowhere — so the member is reported as absent rather than guessed at. Each table PINS a
/// value for every entry it carries, the empty one included
/// ([`ClusterParameterSpec::published_default`]).
const fn neptune_parameter(
    name: &'static str,
    apply_type: &'static str,
    data_type: &'static str,
    allowed_values: &'static str,
    default_value: &'static str,
    description: &'static str,
) -> ClusterParameterSpec {
    ClusterParameterSpec {
        name,
        apply_type,
        data_type,
        allowed_values,
        default_value,
        publishes_default: true,
        is_modifiable: true,
        minimum_engine_version: "",
        description,
    }
}

/// The earliest engine version `family` publishes, or `None` for a family this catalog
/// does not cover.
///
/// A DocumentDB cluster parameter group family is named after the engine's MAJOR version
/// (`docdb5.0` for the 5.0 engine), so the earliest engine version in it is that major
/// line's first release — `<major>.0` — which is also the version
/// [`DOCDB_PARAMETER_GROUP_FAMILIES`] is derived from.
pub fn family_earliest_engine_version(family: &str) -> Option<String> {
    let lowered = family.to_ascii_lowercase();
    if !DOCDB_PARAMETER_GROUP_FAMILIES.contains(&lowered.as_str()) {
        return None;
    }
    lowered
        .strip_prefix(DOCDB_PARAMETER_GROUP_FAMILY_PREFIX)
        .map(|major_line| format!("{major_line}.0"))
}

/// `Parameter$MinimumEngineVersion` — "the earliest engine version to which the parameter
/// can apply" — for `spec` as a group of `family` reports it.
///
/// The member is answered about the GROUP's family, not about the engine as a whole: a
/// group is scoped to one family ([`family_earliest_engine_version`]), so the earliest
/// version the parameter can apply at inside that group is the later of the version the
/// parameter first appeared in and the family's own first release. A family this catalog
/// does not cover has no first release to compare against, so the parameter's own version
/// is reported unchanged.
pub fn minimum_engine_version_in_family(family: &str, spec: &ClusterParameterSpec) -> String {
    let introduced = spec.minimum_engine_version;
    match family_earliest_engine_version(family) {
        Some(earliest) if engine_version_precedes(introduced, &earliest) => earliest,
        _ => introduced.to_string(),
    }
}

/// Whether engine version `left` is EARLIER than `right`, comparing the dot-separated
/// components numerically (so `4.0.0` precedes `5.0.0`, and `10.0.0` does not precede
/// `9.0.0` the way a string comparison would). A component that is not a number compares
/// as `0`, which is the only reading that keeps the order total.
///
/// `pub` because a version-scoped capability is the same comparison wherever it is
/// answered: a service reporting which log types an engine version can export asks whether
/// that version predates the one the feature arrived in.
pub fn engine_version_precedes(left: &str, right: &str) -> bool {
    let components = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or_default())
            .collect()
    };
    components(left) < components(right)
}

/// The parameters this emulator publishes for `family`, or `None` when it publishes none.
///
/// A group can be created with any family string the create admits — the one `rds` front
/// door serves the DocumentDB, Amazon RDS and Neptune engine families — and this catalog
/// covers the DocumentDB families ([`DOCDB_PARAMETER_GROUP_FAMILIES`]) only, so it answers
/// for exactly the families [`validate_parameter_group_family`] recognises as DocumentDB's.
/// A family it publishes nothing for gets no value validation and no reported parameter
/// metadata: refusing a value, or reporting an allowed-value set, for a family whose
/// parameters are not published here would invent a constraint.
pub fn published_parameters(family: &str) -> Option<&'static [ClusterParameterSpec]> {
    let family = family.to_ascii_lowercase();
    DOCDB_PARAMETER_GROUP_FAMILIES
        .contains(&family.as_str())
        .then_some(DOCDB_CLUSTER_PARAMETERS)
}

/// The parameters the document engine's family `family` publishes: the entries of
/// [`published_parameters`] that family's own RELEASE LINE carries, in the catalog's own
/// `ParameterName` order.
///
/// One catalog serves every family of this engine, and a parameter exists in the engine from
/// the release that introduced it — the fact each entry's `minimum_engine_version` states,
/// "the earliest engine version to which the parameter can apply". So a family whose line
/// predates that release carries no such parameter, and a report of it would publish a
/// parameter a caller cannot set on a group of that family. The comparison is over the
/// components the FAMILY's line carries, because a family names a release LINE rather than one
/// release ([`minimum_engine_version_in_family`] reads the same two numbers the other way
/// round): the `docdb8.0` family is every 8.0.x release, so an entry introduced at `8.0.1` is
/// one of its parameters and none of an earlier line's.
pub fn docdb_family_parameters(family: &str) -> Vec<&'static ClusterParameterSpec> {
    let Some(published) = published_parameters(family) else {
        return Vec::new();
    };
    let lowered = family.to_ascii_lowercase();
    let Some(line) = lowered.strip_prefix(DOCDB_PARAMETER_GROUP_FAMILY_PREFIX) else {
        return published.iter().collect();
    };
    published
        .iter()
        .filter(|spec| family_line_carries(line, spec.minimum_engine_version))
        .collect()
}

/// Whether the release LINE `line` (`8.0`) carries a parameter the engine introduced at
/// `introduced` (`8.0.1`): [`family_line_precedes_release`] the other way round. An entry that
/// names no introducing release is carried, since nothing is withheld on a guess.
fn family_line_carries(line: &str, introduced: &str) -> bool {
    introduced.is_empty() || !family_line_precedes_release(line, introduced)
}

/// Whether the release LINE `line` names comes BEFORE the engine release `release`.
///
/// A family names a release LINE rather than one release (the `mysql8.0` family is every 8.0.x
/// release, the `docdb8.0` family every 8.0.x one), so a release of the engine is compared
/// against it on the components the LINE itself carries and no more: a parameter introduced at
/// `8.0.2` is one the `8.0` line carries, and one introduced at `8.4` is not.
///
/// `pub` because every published column that names a RELEASE is read against a family the same
/// way, in both views of the one front door these catalogs serve: an introduction, a removal,
/// the line a published list starts at, and the release a parameter's published record moved
/// at. The comparison therefore lives here once rather than once per view — the Amazon RDS
/// view's own per-family resolutions read it through
/// `crate::ops::describe_engine_default_parameters::family_line_precedes_release`.
#[must_use]
pub fn family_line_precedes_release(line: &str, release: &str) -> bool {
    let narrowed: Vec<&str> = release.split('.').take(line.split('.').count()).collect();
    engine_version_precedes(line, &narrowed.join("."))
}

/// The spec `family` publishes for the parameter named `name`, if any. Parameter names are
/// matched exactly: `Filter$Name`'s "filter names are case sensitive" is the API's habit
/// throughout, and the engine's parameter names are lowercase.
pub fn published_parameter(family: &str, name: &str) -> Option<&'static ClusterParameterSpec> {
    spec_in_catalog(published_parameters(family), name)
}

/// The spec `catalog` publishes for the parameter named `name`, if any; see
/// [`published_parameter`] for how a name is matched.
///
/// The catalog is taken as an argument rather than looked up from a family, because a
/// parameter group is scoped to a family AND to a level: the cluster-level parameters of a
/// family are one published catalog ([`published_parameters`]) and its instance-level ones
/// are another, which the service that publishes them passes in here. The rules over a
/// catalog — what it admits, which apply method a change gets, whether that change is
/// pending — are the same rules at either level, so they live once and read the catalog they
/// are given.
pub fn spec_in_catalog(
    catalog: Option<&'static [ClusterParameterSpec]>,
    name: &str,
) -> Option<&'static ClusterParameterSpec> {
    catalog?.iter().find(|spec| spec.name == name)
}

/// Whether a change to `name` with apply method `apply_method` is still waiting on a reboot
/// of the cluster's instances.
///
/// `ModifyDBClusterParameterGroup`'s documentation is the rule: "Changes to dynamic
/// parameters are applied immediately. Changes to static parameters require a reboot or
/// maintenance window before the change can take effect." So a change the caller asked to
/// apply [`APPLY_METHOD_PENDING_REBOOT`], and any change to a parameter whose published
/// apply type is [`APPLY_TYPE_STATIC`], is pending.
pub fn change_is_pending(family: &str, name: &str, apply_method: &str) -> bool {
    change_is_pending_for(published_parameter(family, name), apply_method)
}

/// [`change_is_pending`] for a parameter whose published spec the caller already has (or
/// `None` where its catalog publishes none); see [`spec_in_catalog`] for why the spec rather
/// than the family is the argument.
pub fn change_is_pending_for(spec: Option<&ClusterParameterSpec>, apply_method: &str) -> bool {
    apply_method == APPLY_METHOD_PENDING_REBOOT
        || spec.is_some_and(|spec| spec.apply_type == APPLY_TYPE_STATIC)
}

/// The method a change gets when the caller asks for none: the one the parameter's own apply
/// type implies.
///
/// Same documented rule as [`change_is_pending`] — "Changes to dynamic parameters are applied
/// immediately. Changes to static parameters require a reboot or maintenance window before the
/// change can take effect." So a change to a parameter whose published apply type is
/// [`APPLY_TYPE_DYNAMIC`] is [`APPLY_METHOD_IMMEDIATE`], and one to a static parameter — or to
/// a parameter whose family publishes no apply type, where assuming the change needs no reboot
/// would be a guess — waits for the reboot.
pub fn default_apply_method(family: &str, name: &str) -> &'static str {
    default_apply_method_for(published_parameter(family, name))
}

/// [`default_apply_method`] for a parameter whose published spec the caller already has (or
/// `None` where its catalog publishes none); see [`spec_in_catalog`] for why the spec rather
/// than the family is the argument.
pub fn default_apply_method_for(spec: Option<&ClusterParameterSpec>) -> &'static str {
    match spec {
        Some(spec) if spec.apply_type == APPLY_TYPE_DYNAMIC => APPLY_METHOD_IMMEDIATE,
        _ => APPLY_METHOD_PENDING_REBOOT,
    }
}

/// Refuse a parameter a group cannot carry: one its family does not publish, one the engine
/// does not let a caller modify, or a value outside the ones the parameter admits.
///
/// `Err` carries the message to answer with, built from the request — the parameter the
/// caller named and the values that parameter admits — so the caller can fix the request
/// from the text alone. A family this emulator publishes no catalog for admits any
/// parameter and any value; see [`published_parameters`].
pub fn validate_parameter_setting(family: &str, name: &str, value: &str) -> Result<(), String> {
    validate_setting_in_catalog(published_parameters(family), name, value)
}

/// [`validate_parameter_setting`] against an explicit catalog that is the family's WHOLE
/// published list, so a name it does not publish is a parameter that does not exist; see
/// [`spec_in_catalog`] for why the catalog rather than the family is the argument, and
/// [`validate_known_setting`] for the rule where a catalog is only a sample of the list.
pub fn validate_setting_in_catalog(
    catalog: Option<&'static [ClusterParameterSpec]>,
    name: &str,
    value: &str,
) -> Result<(), String> {
    if catalog.is_none() {
        return Ok(());
    }
    if spec_in_catalog(catalog, name).is_none() {
        return Err(parameter_not_found_message(name));
    }
    validate_known_setting(catalog, name, value)
}

/// Refuse a setting of a parameter `catalog` DOES publish: one the engine does not let a
/// caller modify, or a value outside the ones that parameter admits.
///
/// A name the catalog does not publish is admitted, which is the rule wherever a catalog is
/// a SAMPLE of what the family publishes rather than the whole of it — an engine publishes
/// hundreds of parameters per family and that list moves with every engine release, so
/// refusing a name this emulator does not carry would invent a constraint and reject a
/// parameter the engine has. Where the catalog IS the whole list, the name itself is
/// checked too: that is [`validate_setting_in_catalog`].
///
/// `Err` carries the message to answer with, built from the request — the submitted value,
/// the values that parameter publishes and the parameter the caller named, in the wording
/// Amazon RDS answers a value outside a parameter's published domain with — so the caller
/// can fix the request from the text alone. A parameter the engine PROTECTS is refused
/// before its value is looked at, because no value of it can be set:
/// [`parameter_cannot_be_modified_message`] is that refusal, and it names the parameter
/// alone.
///
/// Which WORDING a refusal carries is decided by what the value fell outside of. A
/// parameter whose published `DataType` is [`DATA_TYPE_BOOLEAN`] is bounded by that type —
/// its domain is the two values a switch has — so the refusal is about the TYPE and names
/// nothing else: [`invalid_boolean_value_message`]. For every other data type the FORM of
/// the published domain decides ([`ClusterParameterSpec::publishes_a_range`]): a value
/// outside a numeric range is "outside of range", while a value that is not one of an
/// enumerated set is an invalid parameter value for which the admitted values are listed.
/// Those two name the same three things — the rejected value, the parameter and its
/// published `AllowedValues` — and all three wordings come from the request and from that
/// parameter's own catalog entry.
///
/// What is REJECTED is the part of the value that fell outside the domain
/// ([`ClusterParameterSpec::unadmitted_part`]), which for a parameter published as a
/// [`DATA_TYPE_LIST`] is the one word of the submitted selection the domain does not carry:
/// the rest of the selection is legal, so naming the whole list would misreport which word
/// the caller has to fix.
pub fn validate_known_setting(
    catalog: Option<&'static [ClusterParameterSpec]>,
    name: &str,
    value: &str,
) -> Result<(), String> {
    validate_setting_against(spec_in_catalog(catalog, name), name, value)
}

/// [`validate_known_setting`] against the published record itself rather than the catalog it
/// is an entry of, for a caller that has already resolved which record applies: one catalog
/// serves every family of an engine, and a record the engine REDEFINED at a release is the one
/// the family's own release carries, so the record a describe reports for a parameter is the
/// record a value of it is held to. `None` is a parameter the family publishes no record for,
/// which bounds nothing.
pub fn validate_setting_against(
    spec: Option<&ClusterParameterSpec>,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let Some(spec) = spec else {
        return Ok(());
    };
    if !spec.is_modifiable {
        return Err(parameter_cannot_be_modified_message(name));
    }
    if let Some(outside) = spec.unadmitted_part(value) {
        return Err(if spec.data_type == DATA_TYPE_BOOLEAN {
            invalid_boolean_value_message(outside)
        } else if spec.publishes_a_range() {
            format!(
                "Value: {outside} is outside of range: {} for parameter: {name}",
                spec.allowed_values
            )
        } else {
            invalid_parameter_value_message(outside, name, spec.allowed_values)
        });
    }
    Ok(())
}

/// How Amazon RDS refuses a value that is not one of the values a parameter publishes: it
/// states the rejected value, the parameter the request named and the parameter's published
/// `AllowedValues`, in that order, so the caller can fix the request from the text alone.
///
/// Everything but those three is fixed text, and all three come from the request and from that
/// parameter's own catalog entry. The caller answers it with the Query API's
/// `InvalidParameterValue`.
///
/// `value` is what fell outside the published set, which for a parameter whose value is a LIST
/// of published values is the ELEMENT that is not one of them rather than the whole list: it is
/// that element the caller has to change, and the sentence is the same either way.
pub fn invalid_parameter_value_message(value: &str, name: &str, allowed: &str) -> String {
    format!("Invalid parameter value: {value} for: {name} allowed values are: {allowed}")
}

/// How this front door refuses a value a parameter whose published `DataType` is
/// [`DATA_TYPE_BOOLEAN`] cannot carry: it states that the value is not a boolean one and
/// echoes the value the request carried, and says nothing about the parameter, its group or
/// the two values it admits — a boolean parameter's domain IS its data type, so what the
/// caller got wrong is the type.
///
/// Everything but the value is fixed text, and the value is the one the request carried,
/// verbatim. The caller answers it with the Query API's `InvalidParameterValue`.
pub fn invalid_boolean_value_message(value: &str) -> String {
    format!("Invalid boolean value: {value}")
}

/// How this front door refuses a request that would SET a parameter the engine does not let
/// a caller modify: it states that the parameter cannot be modified and names it, and says
/// nothing about the value the request carried or about the group it addressed.
///
/// Everything but the name is fixed text, and the name is the one the request carried,
/// verbatim. The caller answers it with the Query API's `InvalidParameterValue`.
pub fn parameter_cannot_be_modified_message(name: &str) -> String {
    format!("The parameter {name} cannot be modified.")
}

/// Refuse an apply method a parameter cannot take: [`APPLY_METHOD_IMMEDIATE`] for a parameter
/// whose published apply type is [`APPLY_TYPE_STATIC`].
///
/// "Changes to static parameters require a reboot or maintenance window before the change can
/// take effect" (`ModifyDBClusterParameterGroup`'s own documentation), so there is no way to
/// apply such a change immediately: the Amazon RDS User Guide states the same rule from the
/// method's side — the `immediate` apply method can be used with dynamic parameters only — and
/// a request that asks for it anyway is refused rather than stored under a method the engine
/// could not honour.
///
/// A parameter whose apply type this emulator publishes nothing for cannot be held to the
/// rule: nothing is known about whether applying it needs a reboot, so the method the caller
/// asked for stands.
///
/// `Err` carries the message to answer with, which the caller answers with the Query API's
/// `InvalidParameterCombination`: the method and the parameter's apply type are two request
/// values that cannot hold together.
pub fn validate_apply_method(
    spec: Option<&ClusterParameterSpec>,
    apply_method: Option<&str>,
) -> Result<(), String> {
    let immediate = apply_method == Some(APPLY_METHOD_IMMEDIATE);
    if immediate && spec.is_some_and(|spec| spec.apply_type == APPLY_TYPE_STATIC) {
        return Err(IMMEDIATE_APPLY_METHOD_FOR_A_STATIC_PARAMETER_MESSAGE.to_string());
    }
    Ok(())
}

/// How this front door refuses a change that asks for a static parameter to be applied
/// immediately ([`validate_apply_method`]): ONE fixed sentence, which is why it is a constant
/// — it names neither the parameter nor the group, so the same text answers every such
/// request.
pub const IMMEDIATE_APPLY_METHOD_FOR_A_STATIC_PARAMETER_MESSAGE: &str =
    "cannot use immediate apply method for static parameter";

/// How this front door refuses an apply method that is NEITHER of the two methods a change may
/// ask for: it states the two and then the value the request carried.
///
/// Everything but that value is fixed text, and the two methods are the modelled ones
/// ([`APPLY_METHOD_IMMEDIATE`] and [`APPLY_METHOD_PENDING_REBOOT`]) rather than a list written
/// out here, so the sentence cannot name a method the model does not declare. The value
/// follows the colon with no space before it, and the sentence carries no terminating period.
///
/// The caller answers it with the Query API's `InvalidParameterValue`: the method is one
/// member's own value, outside the domain that member accepts, rather than a combination of
/// members that cannot hold together ([`IMMEDIATE_APPLY_METHOD_FOR_A_STATIC_PARAMETER_MESSAGE`]
/// is that other class).
pub fn apply_method_outside_the_set_message(value: &str) -> String {
    format!(
        "ApplyMethod can be either {APPLY_METHOD_IMMEDIATE} or \
         {APPLY_METHOD_PENDING_REBOOT} but not:{value}"
    )
}

/// Refuse the name of a parameter a reset names that its family does not publish; see
/// [`validate_parameter_setting`], whose value half does not apply to a reset.
pub fn validate_parameter_name(family: &str, name: &str) -> Result<(), String> {
    if published_parameters(family).is_none() || published_parameter(family, name).is_some() {
        return Ok(());
    }
    Err(parameter_not_found_message(name))
}

/// How this front door refuses a request that names a parameter the family publishes none
/// of: it reports that the parameter could not be FOUND and names it, and says nothing
/// about the family or about the parameters that family does publish.
///
/// Everything but the name is fixed text, and the name is the one the request carried,
/// verbatim. The caller answers it with the Query API's `InvalidParameterValue`.
pub fn parameter_not_found_message(name: &str) -> String {
    format!("Could not find parameter with name: {name}")
}

/// The message a reset refused because a parameter of the group still carries a change that
/// has not been applied carries.
///
/// This front door names ONE parameter, single-quoted, and says only that it has pending
/// changes: it names neither the group the request addressed nor what has to happen before
/// the reset is accepted. The parameter's name, from the group's own state, is the only
/// variable part.
pub fn parameter_has_pending_changes_message(parameter_name: &str) -> String {
    format!(
        "Cannot reset the parameter group because the parameter '{parameter_name}' has \
         pending changes."
    )
}

/// Refuse a `DBClusterParameterGroupName` outside the rule the model states for it.
///
/// `DBClusterParameterGroupNameMessage$DBClusterParameterGroupName` — the name a modify or
/// reset answers with, i.e. the name of a cluster parameter group — states the rule:
/// "Constraints: Must be from 1 to 255 letters or numbers. The first character must be a
/// letter. Cannot end with a hyphen or contain two consecutive hyphens." So a name carrying
/// a character outside that set (a `.`, which is what a `default.<family>` group's name
/// carries), one that does not start with a letter, or one past the bound is refused
/// instead of stored.
///
/// The refusal is [`not_a_valid_identifier_message`]: the one sentence pair this service
/// family words EVERY identifier refusal with, naming the member at fault.
pub fn validate_parameter_group_name(member: &str, value: &str) -> Result<(), String> {
    let well_formed = !value.is_empty()
        && value.chars().count() <= MAX_PARAMETER_GROUP_NAME_LEN
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && value.starts_with(|c: char| c.is_ascii_alphabetic())
        && !value.ends_with('-')
        && !value.contains("--");
    if well_formed {
        return Ok(());
    }
    Err(not_a_valid_identifier_message(member))
}

/// How Amazon RDS refuses a member whose value is not a valid identifier: it names the
/// request MEMBER at fault and then states the rule, in that one sentence pair.
///
/// Everything but the member name is fixed text, and the rejected value is NOT echoed —
/// which is why this takes the member and nothing else. The caller answers it with the
/// Query API's `InvalidParameterValue`.
pub fn not_a_valid_identifier_message(member: &str) -> String {
    format!(
        "The parameter {member} is not a valid identifier. Identifiers must begin with a \
         letter; must contain only ASCII letters, digits, and hyphens; and must not end with \
         a hyphen or contain two consecutive hyphens."
    )
}

/// Refuse a `DBParameterGroupFamily` that names a DocumentDB engine family that does not
/// exist.
///
/// The families Amazon DocumentDB publishes are [`DOCDB_PARAMETER_GROUP_FAMILIES`]. A family
/// that does not name the DocumentDB engine at all belongs to one of the other engines the
/// shared `rds` front door serves, and is accepted: this catalog publishes nothing for it
/// (see [`published_parameters`]) and refusing it would invent a constraint.
///
/// The refusal is [`parameter_group_family_not_valid_message`].
pub fn validate_parameter_group_family(value: &str) -> Result<(), String> {
    let lowered = value.to_ascii_lowercase();
    if !lowered.starts_with(DOCDB_PARAMETER_GROUP_FAMILY_PREFIX)
        || DOCDB_PARAMETER_GROUP_FAMILIES.contains(&lowered.as_str())
    {
        return Ok(());
    }
    Err(parameter_group_family_not_valid_message(value))
}

/// How this front door refuses a `DBParameterGroupFamily` that names no family at all.
///
/// The sentence names the PARAMETER (`ParameterGroupFamily`), then the value the request
/// carried, then states that it is not a valid parameter group family; it enumerates no
/// families and carries no terminal period. The requested family, verbatim, is the only
/// variable part — so the refusal cannot become a second, drifting source of truth for
/// which families the engine publishes.
pub fn parameter_group_family_not_valid_message(family: &str) -> String {
    format!("ParameterGroupFamily {family} is not a valid parameter group family")
}

#[cfg(test)]
mod tests {
    //! The rules over the catalog, asserted over the catalog ITSELF rather than over one
    //! parameter: every entry, each enumerated value, each published range bound and one
    //! step past each bound.

    use super::*;

    /// A published `AllowedValues` splits into the halves of the range it names, at the
    /// first `-` AFTER the first character — so a negative low bound is read as a bound and
    /// not as an empty one — and an entry naming no range splits into none.
    ///
    /// The table is over LITERAL `AllowedValues` strings, the forms the catalogs publish:
    /// an enumeration, a positive range, a range whose low bound is negative, one whose both
    /// bounds are, and a single admitted value.
    #[test]
    fn an_allowed_values_range_splits_at_its_own_separator() {
        // (case, AllowedValues, the halves, a value inside, a value outside)
        type Row = (
            &'static str,
            &'static str,
            Option<(&'static str, &'static str)>,
            &'static str,
            &'static str,
        );
        let rows: [Row; 7] = [
            ("a positive range", "1-100", Some(("1", "100")), "100", "101"),
            (
                "a negative low bound",
                "-1-2147483647",
                Some(("-1", "2147483647")),
                "-1",
                "-2",
            ),
            ("two negative bounds", "-15--2", Some(("-15", "-2")), "-15", "-16"),
            ("a single admitted value", "8192", None, "8192", "8193"),
            ("an enumeration", "0,1", None, "1", "2"),
            // A bound past the largest signed 64-bit value: the unsigned 64-bit maximum a
            // cache size in bytes is published up to, at the bound and one step past it.
            (
                "an unsigned 64-bit upper bound",
                "4096-18446744073709547520",
                Some(("4096", "18446744073709547520")),
                "18446744073709547520",
                "18446744073709547521",
            ),
            (
                "an unsigned 64-bit upper bound, at its low end",
                "4096-18446744073709547520",
                Some(("4096", "18446744073709547520")),
                "4096",
                "4095",
            ),
        ];

        for (case, allowed_values, halves, inside, outside) in rows {
            let spec = ClusterParameterSpec {
                name: "a_parameter_under_test",
                apply_type: APPLY_TYPE_DYNAMIC,
                data_type: "integer",
                allowed_values,
                default_value: inside,
                publishes_default: true,
                is_modifiable: true,
                minimum_engine_version: "",
                description: "a parameter under test",
            };
            // An enumeration names no range, and `admits` reads it before the split.
            let expected = halves.filter(|_| !allowed_values.contains(','));
            assert_eq!(
                spec.range(),
                expected,
                "case {case:?}: expected the halves {expected:?} of {allowed_values:?}"
            );
            assert!(
                spec.admits(inside),
                "case {case:?}: {inside:?} is published for it, so it must be admitted"
            );
            assert!(
                !spec.admits(outside),
                "case {case:?}: {outside:?} is not published for it, so it must be refused"
            );
        }
    }

    /// Every published parameter admits exactly what its own `AllowedValues` names, in any
    /// case ([`value_matches_published`]).
    #[test]
    fn a_parameter_admits_exactly_its_published_values() {
        for spec in DOCDB_CLUSTER_PARAMETERS {
            if spec.allowed_values.contains(',') {
                for value in spec.allowed_values.split(',') {
                    for spelling in [
                        value.trim().to_string(),
                        value.trim().to_ascii_uppercase(),
                        value.trim().to_ascii_lowercase(),
                    ] {
                        assert!(
                            spec.admits(&spelling),
                            "case {}: {spelling:?} names the published value {value:?}, so it \
                             must be admitted",
                            spec.name
                        );
                    }
                }
                for value in ["not-a-published-value", "enabledd"] {
                    assert!(
                        !spec.admits(value),
                        "case {}: {value:?} is not published for it, so it must be refused",
                        spec.name
                    );
                }
                if spec.data_type == DATA_TYPE_LIST {
                    // A list-valued entry takes a SELECTION of the published words, so a
                    // comma-separated value of them is admitted and a selection carrying one
                    // word outside the domain is not. The empty selection is admitted only
                    // where the published list states it as the entry's own value
                    // ([`ClusterParameterSpec::unadmitted_part`]).
                    let published: Vec<&str> = spec.allowed_values.split(',').collect();
                    let selection = published.join(",");
                    assert!(
                        spec.admits(&selection),
                        "case {}: {selection:?} selects published words alone, so it must be \
                         admitted",
                        spec.name
                    );
                    let with_an_unpublished_word = format!("{},not-a-published-value", published[0]);
                    assert!(
                        !spec.admits(&with_an_unpublished_word),
                        "case {}: {with_an_unpublished_word:?} selects a word outside the \
                         published domain, so it must be refused",
                        spec.name
                    );
                    // Every list-valued entry of THIS catalog publishes a word for selecting
                    // nothing (`none`) and a value of its own, so the empty selection names no
                    // published value and is refused. The entry whose published value IS the
                    // empty selection belongs to another engine's catalog, which resolves it
                    // per release
                    // (`service-com-amazonaws-rds-amazonrdsv19`'s `postgres_log_connections_record`).
                    assert!(
                        !spec.admits(""),
                        "case {}: this entry publishes the value {:?}, so the empty selection \
                         names no published value and must be refused",
                        spec.name,
                        spec.default_value
                    );
                } else {
                    assert!(
                        !spec.admits(""),
                        "case {}: the empty value is not published for it, so it must be \
                         refused",
                        spec.name
                    );
                }
                continue;
            }
            let (low, high) = spec
                .allowed_values
                .split_once('-')
                .expect("a non-enumerated AllowedValues is a <low>-<high> range");
            // Each published bound is admitted and one step past each is refused, read as
            // the parameter's own data type.
            match spec.data_type {
                "integer" => {
                    let low: i64 = low.parse().expect("an integer bound");
                    let high: i64 = high.parse().expect("an integer bound");
                    for value in [low, high] {
                        assert!(
                            spec.admits(&value.to_string()),
                            "case {}: the published bound {value} must be admitted",
                            spec.name
                        );
                    }
                    for value in [low - 1, high + 1] {
                        assert!(
                            !spec.admits(&value.to_string()),
                            "case {}: {value} is outside the published range, so it must be \
                             refused",
                            spec.name
                        );
                    }
                }
                "float" => {
                    let low: f64 = low.parse().expect("a float bound");
                    let high: f64 = high.parse().expect("a float bound");
                    for value in [low, high] {
                        assert!(
                            spec.admits(&value.to_string()),
                            "case {}: the published bound {value} must be admitted",
                            spec.name
                        );
                    }
                    for value in [low - 1.0, high + 1.0] {
                        assert!(
                            !spec.admits(&value.to_string()),
                            "case {}: {value} is outside the published range, so it must be \
                             refused",
                            spec.name
                        );
                    }
                }
                other => panic!("unhandled DataType {other:?} on {}", spec.name),
            }
            assert!(
                !spec.admits("not-a-number"),
                "case {}: a numeric parameter must refuse a value that is not a number",
                spec.name
            );
        }
    }

    /// One parameter of the table below: `parameter` builds a spec of the given data type
    /// and domain, so one catalog carries a parameter per data type under test.
    const fn probe(
        name: &'static str,
        data_type: &'static str,
        allowed_values: &'static str,
    ) -> ClusterParameterSpec {
        ClusterParameterSpec {
            name,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type,
            allowed_values,
            default_value: "",
            publishes_default: false,
            is_modifiable: true,
            minimum_engine_version: "",
            description: "a parameter under test",
        }
    }

    /// A catalog carrying one parameter per data type a published entry can have, which the
    /// wording table below reads.
    const WORDING_CATALOG: &[ClusterParameterSpec] = &[
        probe("a_boolean_parameter", DATA_TYPE_BOOLEAN, "0,1"),
        probe("a_string_parameter", "string", "none,ddl,mod,all"),
        probe("an_integer_parameter", "integer", "1-100"),
        probe("a_float_parameter", "float", "0.0-1.0"),
    ];

    /// A refused value is worded by what it fell outside of: a boolean parameter's own data
    /// type, a numeric range, or an enumeration of admitted values.
    ///
    /// The table spans the data types a published parameter carries, each with a value its
    /// domain does not admit, and asserts both the wording — as the LITERAL sentence, so a
    /// wrong text cannot assert itself — and that every value the domain DOES publish is
    /// taken.
    #[test]
    fn a_refused_value_is_worded_by_the_domain_it_fell_outside() {
        // (case, parameter, a refused value, the expected refusal)
        let rows: [(&str, &str, &str, &str); 6] = [
            (
                "a boolean parameter, a value of no type",
                "a_boolean_parameter",
                "not-a-valid-value",
                "Invalid boolean value: not-a-valid-value",
            ),
            (
                "a boolean parameter, a value past the switch",
                "a_boolean_parameter",
                "2",
                "Invalid boolean value: 2",
            ),
            (
                "a boolean parameter, another engine's spelling of it",
                "a_boolean_parameter",
                "on",
                "Invalid boolean value: on",
            ),
            (
                "a string enumeration",
                "a_string_parameter",
                "some",
                "Invalid parameter value: some for: a_string_parameter allowed values are: \
                 none,ddl,mod,all",
            ),
            (
                "an integer range",
                "an_integer_parameter",
                "101",
                "Value: 101 is outside of range: 1-100 for parameter: an_integer_parameter",
            ),
            (
                "a float range",
                "a_float_parameter",
                "1.5",
                "Value: 1.5 is outside of range: 0.0-1.0 for parameter: a_float_parameter",
            ),
        ];

        for (case, name, refused, expected) in rows {
            let answered = validate_known_setting(Some(WORDING_CATALOG), name, refused);
            assert_eq!(
                answered,
                Err(expected.to_string()),
                "case {case:?}: expected the refusal {expected:?}, got {answered:?}"
            );
            // Every value the published domain names is still taken.
            let spec = spec_in_catalog(Some(WORDING_CATALOG), name)
                .unwrap_or_else(|| panic!("case {case:?}: {name} must be in the catalog"));
            if spec.allowed_values.contains(',') {
                for admitted in spec.allowed_values.split(',') {
                    let answered = validate_known_setting(Some(WORDING_CATALOG), name, admitted);
                    assert_eq!(
                        answered,
                        Ok(()),
                        "case {case:?}: {admitted:?} is published for it, so it must be \
                         admitted, got {answered:?}"
                    );
                }
            }
        }

        // The helper the handlers word that refusal with carries exactly that sentence.
        assert_eq!(
            invalid_boolean_value_message("not-a-valid-value"),
            "Invalid boolean value: not-a-valid-value",
            "the boolean refusal's fixed text is \"Invalid boolean value: \" and the value"
        );
    }

    /// The families this catalog publishes are the ones the shared engine catalog's major
    /// lines name: a family of a line that door does not serve would publish parameters for
    /// an engine version nothing can run, and a line with no family would refuse the default
    /// group of a version the door does serve.
    #[test]
    fn the_published_families_are_the_engine_catalogs_major_lines() {
        let from_engine_catalog = crate::docdb_engine_catalog::parameter_group_families();
        assert_eq!(
            DOCDB_PARAMETER_GROUP_FAMILIES.to_vec(),
            from_engine_catalog,
            "the published families must be the engine catalog's own, got {:?} against {:?}",
            DOCDB_PARAMETER_GROUP_FAMILIES,
            from_engine_catalog
        );
        for family in DOCDB_PARAMETER_GROUP_FAMILIES {
            let earliest = family_earliest_engine_version(family);
            assert!(
                earliest.is_some_and(|version| crate::docdb_engine_catalog::engine_version(
                    &version
                )
                .is_some()),
                "case {family}: its earliest engine version must be one the engine catalog \
                 publishes"
            );
        }
    }

    /// A family the catalog covers validates values; one it does not covers nothing, so it
    /// admits any parameter and any value. The two predicates agree about which families
    /// exist: a `docdb` family the engine does not have is refused at create time AND
    /// publishes no catalog.
    #[test]
    fn only_a_published_family_validates_a_value() {
        // (case, family, publishes a catalog)
        let rows: [(&str, &str, bool); 7] = [
            ("the 3.6 family", "docdb3.6", true),
            ("the 4.0 family", "docdb4.0", true),
            ("the 5.0 family", "docdb5.0", true),
            ("the 8.0 family", "docdb8.0", true),
            ("a family the engine does not have", "docdb9.9", false),
            ("another engine's family", "aurora-mysql8.0", false),
            ("a neptune family", "neptune1.3", false),
        ];

        for (case, family, publishes) in rows {
            assert_eq!(
                published_parameters(family).is_some(),
                publishes,
                "case {case:?}: expected published_parameters({family:?}).is_some() == {publishes}"
            );
            let unknown = validate_parameter_setting(family, "no_such_parameter", "1");
            assert_eq!(
                unknown.is_err(),
                publishes,
                "case {case:?}: a parameter outside a published catalog must be refused, and a \
                 family with no catalog must take it, got {unknown:?}"
            );
            let refused_value = validate_parameter_setting(family, "tls", "not-a-tls-value");
            assert_eq!(
                refused_value.is_err(),
                publishes,
                "case {case:?}: a value outside the published set must be refused only where the \
                 family is published, got {refused_value:?}"
            );
        }

        // Only a `docdb`-prefixed family that names no DocumentDB engine version is refused
        // at create time; another engine's family is served by the same front door.
        for (case, family, admitted) in [
            ("a published family", "docdb5.0", true),
            ("a docdb family that does not exist", "docdb9.9", false),
            ("another engine's family", "aurora-postgresql15", true),
        ] {
            assert_eq!(
                validate_parameter_group_family(family).is_ok(),
                admitted,
                "case {case:?}: expected validate_parameter_group_family({family:?}).is_ok() == \
                 {admitted}"
            );
        }
    }

    /// A change is pending when the caller asked for the reboot, or when the parameter can
    /// only take effect on one.
    #[test]
    fn a_static_or_deferred_change_is_pending() {
        // (case, parameter, apply method, pending)
        let rows: [(&str, &str, &str, bool); 5] = [
            ("a static parameter, immediate", "tls", APPLY_METHOD_IMMEDIATE, true),
            (
                "a static parameter, pending-reboot",
                "tls",
                APPLY_METHOD_PENDING_REBOOT,
                true,
            ),
            ("a dynamic parameter, immediate", "profiler", APPLY_METHOD_IMMEDIATE, false),
            (
                "a dynamic parameter, pending-reboot",
                "profiler",
                APPLY_METHOD_PENDING_REBOOT,
                true,
            ),
            (
                // A family with no catalog publishes no apply type, so only the method the
                // caller asked for decides.
                "an unpublished family, immediate",
                "max_connections",
                APPLY_METHOD_IMMEDIATE,
                false,
            ),
        ];

        for (case, name, apply_method, pending) in rows {
            let family = if name == "max_connections" {
                "aurora-mysql8.0"
            } else {
                "docdb5.0"
            };
            assert_eq!(
                change_is_pending(family, name, apply_method),
                pending,
                "case {case:?}: expected change_is_pending({family:?}, {name:?}, \
                 {apply_method:?}) == {pending}"
            );
        }
    }

    /// Both names of each source select it; a value naming none selects nothing; an absent
    /// one is the group's own parameters.
    #[test]
    fn both_names_of_a_source_select_it() {
        // (case, Source, selected)
        let rows: [(&str, Option<&str>, ParameterSourceFilter); 8] = [
            ("absent", None, ParameterSourceFilter::Customer),
            ("the request vocabulary", Some("customer"), ParameterSourceFilter::Customer),
            (
                "the reported vocabulary",
                Some(PARAMETER_SOURCE_USER),
                ParameterSourceFilter::Customer,
            ),
            ("the engine", Some("engine"), ParameterSourceFilter::Engine),
            (
                "the engine, as reported",
                Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
                ParameterSourceFilter::Engine,
            ),
            ("the service", Some("service"), ParameterSourceFilter::Service),
            (
                "the service, as reported",
                Some(PARAMETER_SOURCE_SYSTEM),
                ParameterSourceFilter::Service,
            ),
            ("no source this API knows", Some("not-a-source"), ParameterSourceFilter::Unknown),
        ];

        for (case, source, expected) in rows {
            let selected = parameter_source_filter(source);
            assert_eq!(
                selected, expected,
                "case {case:?} ({source:?}): expected {expected:?}, got {selected:?}"
            );
        }
    }

    /// The name rule, over every clause the model states and both sides of its bound.
    #[test]
    fn a_group_name_follows_the_documented_rule() {
        let longest = format!("a{}", "b".repeat(MAX_PARAMETER_GROUP_NAME_LEN - 1));
        let too_long = format!("a{}", "b".repeat(MAX_PARAMETER_GROUP_NAME_LEN));
        // (case, name, admitted)
        let rows: [(&str, &str, bool); 9] = [
            ("letters, digits and hyphens", "probe-cpg-1", true),
            ("the longest admitted name", &longest, true),
            ("one character past the bound", &too_long, false),
            ("an empty name", "", false),
            ("starting with a digit", "1-probe", false),
            ("starting with a hyphen", "-probe", false),
            ("ending with a hyphen", "probe-", false),
            ("two consecutive hyphens", "pro--be", false),
            ("a default group's name, which carries a dot", "default.docdb5.0", false),
        ];

        for (case, name, admitted) in rows {
            let checked = validate_parameter_group_name("DBClusterParameterGroupName", name);
            assert_eq!(
                checked.is_ok(),
                admitted,
                "case {case:?}: expected admitted == {admitted}, got {checked:?}"
            );
        }
    }
}
