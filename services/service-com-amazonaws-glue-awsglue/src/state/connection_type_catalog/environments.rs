// SPDX-License-Identifier: CC0-1.0

//! What ONE CONNECTOR publishes about ONE of the COMPUTE ENVIRONMENTS it supports.
//!
//! A connector is reached from a compute environment through the driver that environment
//! loads for it, and a driver names its own settings: the options it takes, the keys it
//! addresses the connection's create properties by, the properties it takes under keys of its
//! OWN, and the create properties it takes under no key at all. None of that follows from the
//! way the source is reached — two engines reached over JDBC are queried through different
//! drivers in the same environment — so it is published PER CONNECTOR AND PER ENVIRONMENT,
//! which is what a row here records.
//!
//! A connector the catalog records no row for in some environment is configured there with
//! what its family publishes alone ([`ConnectionFamily::connection_options`] and
//! [`ConnectionFamily::property_name_overrides`]), exactly as a connector with no profile at
//! all is.

use super::*;

/// Everything ONE connector publishes about ONE compute environment it supports, over what
/// its family publishes for that environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvironmentProfile {
    /// The compute environment this row is the connector's own configuration of, a value of
    /// the modelled `ComputeEnvironment` enum.
    pub environment: &'static str,
    /// The connection's properties as THIS environment addresses them: the keys its own
    /// driver takes them under, which is what the environment's own property map reports
    /// (`DescribeConnectionTypeResponse$AthenaConnectionProperties` and its two siblings).
    pub connection_properties: &'static [PropertySpec],
    /// The options this environment's driver takes, over the ones the type publishes for
    /// every environment.
    pub connection_options: &'static [PropertySpec],
    /// The keys this environment addresses the CREATE's properties by, where they are not the
    /// keys the create states them under.
    pub property_name_overrides: &'static [(&'static str, &'static str)],
    /// The create properties this environment does not take at all, because its own driver
    /// addresses them under no key of its own.
    pub property_exclusions: &'static [&'static str],
}

/// A row recording nothing yet about `environment`, which every row below states its own data
/// over.
const fn environment(environment: &'static str) -> EnvironmentProfile {
    EnvironmentProfile {
        environment,
        connection_properties: &[],
        connection_options: &[],
        property_name_overrides: &[],
        property_exclusions: &[],
    }
}

impl EnvironmentProfile {
    /// The same row, whose environment takes the connection's properties under these keys.
    const fn properties(mut self, properties: &'static [PropertySpec]) -> Self {
        self.connection_properties = properties;
        self
    }

    /// The same row, whose environment's driver takes these options.
    const fn options(mut self, options: &'static [PropertySpec]) -> Self {
        self.connection_options = options;
        self
    }

    /// The same row, whose environment addresses the create's properties by these keys.
    const fn addressing(mut self, renamed: &'static [(&'static str, &'static str)]) -> Self {
        self.property_name_overrides = renamed;
        self
    }

    /// The same row, whose environment takes none of these create properties.
    const fn excluding(mut self, excluded: &'static [&'static str]) -> Self {
        self.property_exclusions = excluded;
        self
    }

    /// The options this environment's driver takes, over the ones the type publishes for every
    /// environment and in the order the catalog lists them — the same rule a connector's own
    /// options follow over its family's ([`ConnectorProfile::listed_connection_options`]).
    /// `documentation_url` is where the catalog documents the connection type these options
    /// belong to.
    #[must_use]
    pub fn listed_connection_options(
        &self,
        shared_options: Vec<Property>,
        documentation_url: &str,
    ) -> Vec<Property> {
        published_over(shared_options, self.connection_options, documentation_url)
    }

    /// The connection's properties as this environment addresses them, or `None` where the
    /// catalog records none for it: the properties "specific to" that environment, reported
    /// under the keys the environment's own driver takes them under.
    #[must_use]
    pub fn published_connection_properties(
        &self,
        documentation_url: &str,
    ) -> Option<HashMap<String, Property>> {
        (!self.connection_properties.is_empty()).then(|| {
            self.connection_properties
                .iter()
                .map(|spec| {
                    (
                        spec.name.to_string(),
                        created_with(spec.property(documentation_url)),
                    )
                })
                .collect()
        })
    }

    /// The keys this environment addresses the create's properties by, keyed by the CREATE's
    /// own key as the catalog records the pair — the orientation a REPORTED configuration
    /// carries is the other way round, which `reported_name_overrides` is what turns it into.
    #[must_use]
    pub fn name_overrides(&self) -> HashMap<String, String> {
        self.property_name_overrides
            .iter()
            .map(|(property, key)| ((*property).to_string(), (*key).to_string()))
            .collect()
    }

    /// The create properties this environment does not take, as the configuration reports
    /// them, or `None` where it takes every one of them — an environment the catalog records
    /// no exclusion for states none rather than an empty list.
    #[must_use]
    pub fn exclusions(&self) -> Option<Vec<String>> {
        (!self.property_exclusions.is_empty()).then(|| {
            self.property_exclusions
                .iter()
                .map(|property| (*property).to_string())
                .collect()
        })
    }
}

/// The compute environments of the analytics engine reached over JDBC whose Spark connector
/// addresses the engine by the DRIVER's own address keys and stages its bulk transfers
/// through a file system, and whose federated catalog reads it by exporting to a bucket.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const EXPORTING_WAREHOUSE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK)
        .options(&[
            PropertySpec::new("db", "The database a job reads or writes."),
            PropertySpec::new("dbSchema", "The schema of the database a job reads or writes."),
            PropertySpec::new("table", "The table a job reads or writes."),
            PropertySpec::new("query", "The query whose result set is read.")
                .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "staging_fs_url",
                "The file system location a transfer between the engine and the job is staged \
                 through.",
            ),
        ])
        // The engine's own driver is handed the server, the port and the database under the
        // keys it names for them, and takes no encryption switch of the create's: it carries
        // its own.
        .addressing(&[("HOST", "host"), ("PORT", "port"), ("DATABASE", "db")])
        .excluding(VENDOR_DRIVER_EXCLUSIONS),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(&[
        PropertySpec::new(
            "export_bucket",
            "The Amazon S3 bucket the engine exports a queried result set to.",
        )
        .required()
        .matching(S3_BUCKET_NAME_PATTERN, S3_BUCKET_NAME_VALIDATION),
        PropertySpec::new(
            "spill_prefix",
            "The prefix within that bucket a query's spilled rows are written under.",
        ),
        PropertySpec::new(
            "spill_kms_key_id",
            "The KMS key the spilled rows are encrypted with.",
        ),
        PropertySpec::new(
            "disable_spill_encryption",
            "Whether the spilled rows are written unencrypted.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("false"),
    ]),
];

/// The compute environments of the analytics engine whose Spark connector WRITES through a
/// staged bulk load: the script states what the load runs before and after it, whether the
/// target is emptied first, where the load is staged and how the staged data is split.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const STAGED_LOAD_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_SPARK).options(&[
        PropertySpec::new(
            "create_table_script",
            "The statement the target table is created by, where the load creates it.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "pre_actions",
            "The statements run against the engine before the load.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "post_actions",
            "The statements run against the engine after the load.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "truncate",
            "Whether the target table is emptied before the load rather than appended to.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("false")
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "staging_fs_url",
            "The file system location the load is staged through.",
        ),
        PropertySpec::new(
            "clean_staging_s3_dir",
            "Whether the staged data is deleted once the transfer has finished.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("true"),
        PropertySpec::new(
            "partition_size_in_mb",
            "The size in megabytes the staged data is split into.",
        ),
    ])];

/// The compute environments of a source a FEDERATED CATALOG queries through a connector of
/// this service's own: the engine running the federated query hands the connector a bucket to
/// spill the rows a query cannot hold in memory to, so what that environment is configured
/// with is where the spill is written and how it is encrypted.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_QUERY_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_ATHENA).properties(FEDERATED_QUERY_SPILL_PROPERTIES)];

/// What the engine running a FEDERATED QUERY hands the connector it queries a source through:
/// the bucket the rows a query cannot hold in memory are spilled to, where within it they are
/// written, and how they are encrypted. One set for every source queried that way, because
/// what is configured there is the federated engine's own spill and not the source's.
const FEDERATED_QUERY_SPILL_PROPERTIES: &[PropertySpec] = &[
    SPILL_BUCKET,
    SPILL_PREFIX,
    PropertySpec::new(
        "spill_kms_key_id",
        "The KMS key the spilled rows are encrypted with.",
    ),
    SPILL_ENCRYPTION_SWITCH,
];

/// The bucket a federated query spills to; see [`FEDERATED_QUERY_SPILL_PROPERTIES`].
const SPILL_BUCKET: PropertySpec = PropertySpec::new(
    "spill_bucket",
    "The Amazon S3 bucket a federated query's spilled rows are written to.",
)
.required()
.matching(S3_BUCKET_NAME_PATTERN, S3_BUCKET_NAME_VALIDATION);

/// Where within it they are written; see [`FEDERATED_QUERY_SPILL_PROPERTIES`].
const SPILL_PREFIX: PropertySpec = PropertySpec::new(
    "spill_prefix",
    "The prefix within that bucket the spilled rows are written under.",
);

/// Whether they are written unencrypted; see [`FEDERATED_QUERY_SPILL_PROPERTIES`].
const SPILL_ENCRYPTION_SWITCH: PropertySpec = PropertySpec::new(
    "disable_spill_encryption",
    "Whether the spilled rows are written unencrypted.",
)
.admitting(BOOLEAN_CHOICES)
.defaulting_to("false");

/// The compute environments of the WIDE-COLUMN STORE a federated query reaches through a
/// connector of this service's own: the connector is handed the bucket a query spills through,
/// as every source queried that way is ([`FEDERATED_QUERY_SPILL_PROPERTIES`]), and beside it
/// the Kerberos configuration the cluster authenticates its callers with — whether the cluster
/// requires Kerberos at all, the principal a call is made as, the configuration files the
/// client reads it from, and the protection the cluster's own RPCs are made under. The same
/// connector is what the Python shell runtime loads, so it is configured there with the same
/// keys: they are the CONNECTOR's own parameters and not one engine's.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const HBASE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(HBASE_CONNECTOR_PROPERTIES),
    environment(COMPUTE_ENVIRONMENT_PYTHON).properties(HBASE_CONNECTOR_PROPERTIES),
];

/// What the connector reaching a wide-column store is configured with; see
/// [`HBASE_ENVIRONMENTS`].
const HBASE_CONNECTOR_PROPERTIES: &[PropertySpec] = &[
    SPILL_BUCKET,
    SPILL_PREFIX,
    PropertySpec::new(
        "spill_kms_key_id",
        "The KMS key the spilled rows are encrypted with.",
    ),
    SPILL_ENCRYPTION_SWITCH,
    PropertySpec::new(
        "kerberos_auth_enabled",
        "Whether the cluster authenticates the connector's calls with Kerberos.",
    )
    .admitting(BOOLEAN_CHOICES)
    .defaulting_to("false"),
    PropertySpec::new(
        "principal_name",
        "The Kerberos principal the connector's calls to the cluster are made as.",
    ),
    PropertySpec::new(
        "kerberos_config_files_s3_reference",
        "The Amazon S3 location the connector reads the cluster's Kerberos configuration files \
         from.",
    ),
    PropertySpec::new(
        "hbase_rpc_protection",
        "The protection the connector's own calls to the cluster are made under.",
    ),
];

/// The keys the Glue runtimes address a FEDERATED JDBC engine's create properties by. Both
/// runtimes reach such an engine through a JDBC driver of this service's own, which is handed
/// the address it connects to and the encryption of that connection under the keys the legacy
/// JDBC connection states them under (`ConnectionPropertyKey$JDBC_CONNECTION_URL` and
/// `ConnectionPropertyKey$JDBC_ENFORCE_SSL`) — so what the connection's own properties are
/// CALLED in those runtimes is those keys, whichever runtimes a job may use the connection
/// from.
const JDBC_DRIVER_KEYS: &[(&str, &str)] = &[
    (HOST_PROPERTY, "JDBC_CONNECTION_URL"),
    (ENGINE_ENCRYPTION_PROPERTY, ENFORCE_SSL_PROPERTY),
];

/// The compute environments of a relational engine this service ships both a runtime driver
/// and a FEDERATED-CATALOG connector for: the Spark and Python runtimes reach it through that
/// driver, under the keys the driver names ([`JDBC_DRIVER_KEYS`]), and the engine running a
/// federated query hands the connector a bucket to spill through
/// ([`FEDERATED_QUERY_SPILL_PROPERTIES`]).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const FEDERATED_JDBC_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK).addressing(JDBC_DRIVER_KEYS),
    environment(COMPUTE_ENVIRONMENT_PYTHON).addressing(JDBC_DRIVER_KEYS),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(FEDERATED_QUERY_SPILL_PROPERTIES),
];

/// The compute environments of a DOCUMENT STORE: the Python shell runtime reaches it through
/// the same driver the Spark runtime does ([`DOCUMENT_STORE_DRIVER_KEYS`], which is what that
/// family publishes for the Spark runtime), so the store's address is called the same thing in
/// both.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const DOCUMENT_STORE_ENVIRONMENTS: &[EnvironmentProfile] =
    &[environment(COMPUTE_ENVIRONMENT_PYTHON).addressing(DOCUMENT_STORE_DRIVER_KEYS)];

/// The key the driver of a document store is handed the store's address under: the one
/// connection string it connects with, which is what both runtimes that load it call the
/// connection's address.
pub const DOCUMENT_STORE_DRIVER_KEYS: &[(&str, &str)] = &[("CONNECTION_URL", "connection.uri")];

/// The compute environments of a SEARCH ENGINE reached over its own HTTP API: the Spark
/// runtime reads and writes an index through the engine's own connector, which names the index
/// it works on, the query it reads by and whether a read's filters are evaluated by the engine
/// rather than by the job; the federated catalog queries that same engine through a connector
/// whose waits on the cluster and on a search are bounded, and which spills through a bucket.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
pub const SEARCH_ENGINE_ENVIRONMENTS: &[EnvironmentProfile] = &[
    environment(COMPUTE_ENVIRONMENT_SPARK).options(&[
        PropertySpec::new(
            "opensearch.resource",
            "The index of the engine a job reads or writes.",
        )
        .required(),
        PropertySpec::new(
            "opensearch.query",
            "The query whose matching documents are read.",
        )
        .scoped_to(&[DATA_OPERATION_READ]),
        PropertySpec::new(
            "pushdown",
            "Whether the filters of a read are evaluated by the engine rather than by the job.",
        )
        .admitting(BOOLEAN_CHOICES)
        .defaulting_to("true")
        .scoped_to(&[DATA_OPERATION_READ]),
    ]),
    environment(COMPUTE_ENVIRONMENT_ATHENA).properties(&[
        PropertySpec::new(
            "query_timeout_cluster",
            "The seconds a call to the cluster's own API waits before it is given up on.",
        )
        .required()
        .matching(WHOLE_SECONDS_PATTERN, WHOLE_SECONDS_VALIDATION),
        PropertySpec::new(
            "query_timeout_search",
            "The seconds a search of an index waits before it is given up on.",
        )
        .required()
        .matching(WHOLE_SECONDS_PATTERN, WHOLE_SECONDS_VALIDATION),
        SPILL_BUCKET,
        SPILL_PREFIX,
        SPILL_ENCRYPTION_SWITCH,
    ]),
];

/// The form a wait published in whole seconds is written in: a count of seconds, which is a
/// whole number of at least one.
const WHOLE_SECONDS_PATTERN: &str = r"^[1-9]\d*$";

/// What that form requires of the value.
const WHOLE_SECONDS_VALIDATION: &str = "Entry must be a whole number of seconds";

/// The create property both JDBC-reached families publish for the encryption of the
/// connection ([`ENFORCE_SSL_PROPERTY`]), which a vendor's own driver addresses under no key
/// of its own.
const VENDOR_DRIVER_EXCLUSIONS: &[&str] = &[ENFORCE_SSL_PROPERTY];

/// The form the catalog publishes for a bucket name: the labels an Amazon S3 bucket name is
/// written as, between three and sixty-three characters long. The published form is the
/// character set and the length alone, so a name S3 itself refuses for a reason beyond those
/// (consecutive periods, an address-shaped label) still matches it.
const S3_BUCKET_NAME_PATTERN: &str = r"^[a-z0-9][a-z0-9.\-]{1,61}[a-z0-9]$";

/// What that form requires of the value.
const S3_BUCKET_NAME_VALIDATION: &str = "Entry must be in S3 bucket name format";
