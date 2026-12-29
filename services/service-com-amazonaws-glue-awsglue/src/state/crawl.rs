// SPDX-License-Identifier: CC0-1.0

//! What a CRAWL is: the plan a crawler's definition states, what a walk of its data stores
//! discovered, and how that discovery is written into the Data Catalog.
//!
//! A crawl "populates the Glue Data Catalog with tables": it reads the data stores a
//! crawler's `Targets` name and, for each dataset it finds, writes one table whose columns
//! are the ones the data carries and whose partition keys are the folder levels below the
//! dataset's root, plus one partition per distinct value of those levels. WHERE the data is
//! read from and HOW a dataset's schema is inferred live beside this — the objects under an
//! Amazon S3 prefix in [`super::crawl_source`], the items of an Amazon DynamoDB table in
//! [`super::dynamodb_crawl_source`]; this module holds the records, the catalog write and the
//! lifecycle.
//!
//! The walk is performed where the crawl is STARTED, with no store guard held, and what it
//! discovered is written to the catalog when the crawl comes to REST — so a crawl writes
//! exactly the tables its own reading produced, and a crawl that was stopped before it came to
//! rest writes none of them. The crawler's run state is what the CLOCK owes: it leaves
//! [`CRAWLER_STATE_READY`] when the crawl starts and is owed its way back
//! [`CRAWL_SETTLES_AFTER`] later, which is when the crawl's output, its `LastCrawl` and its
//! table counts become readable.

use super::*;

/// How long a crawler stays in [`CRAWLER_STATE_RUNNING`] before the clock owes it its way
/// back to [`CRAWLER_STATE_READY`].
///
/// CHOSEN, not an AWS duration: a real crawl takes as long as the data takes to walk, and
/// Glue publishes no figure for it. Deliberately not zero, so a caller that reads the
/// crawler straight after starting it still observes the crawl in flight and the refusals
/// that go with one. The due instant is stored on the crawler and materialised by whichever
/// later call reads it; nothing sleeps.
pub const CRAWL_SETTLES_AFTER: Duration = Duration::from_secs(3);

/// `LastCrawlInfo$Status` of a crawl that read its targets and wrote what it found: of the
/// modelled `LastCrawlStatus` (`SUCCEEDED | CANCELLED | FAILED`), the one that names a
/// finished crawl.
pub const LAST_CRAWL_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// `LastCrawlInfo$Status` of a crawl that could not be carried out, carrying the reason in
/// `LastCrawlInfo$ErrorMessage`. See [`LAST_CRAWL_STATUS_SUCCEEDED`].
pub const LAST_CRAWL_STATUS_FAILED: &str = "FAILED";

/// The third modelled `LastCrawlStatus` (`SUCCEEDED | CANCELLED | FAILED`): the status of a
/// crawl that was cut short rather than finishing or failing. Named here so the vocabulary a
/// crawl's status is published in ([`crawl_event_state`]) is the modelled one in full.
pub const LAST_CRAWL_STATUS_CANCELLED: &str = "CANCELLED";

/// `SchemaChangePolicy$UpdateBehavior` a crawl follows when the crawler states none: of the
/// modelled `UpdateBehavior` (`LOG | UPDATE_IN_DATABASE`), the one that writes the changed
/// schema into the catalog, which is the behaviour Glue applies to a crawler that states no
/// policy.
pub const UPDATE_BEHAVIOR_UPDATE_IN_DATABASE: &str = "UPDATE_IN_DATABASE";

/// See [`UPDATE_BEHAVIOR_UPDATE_IN_DATABASE`]: the behaviour that leaves the stored table
/// alone and only records that the schema changed.
pub const UPDATE_BEHAVIOR_LOG: &str = "LOG";

/// `SchemaChangePolicy$DeleteBehavior` a crawl follows when the crawler states none: of the
/// modelled `DeleteBehavior` (`LOG | DELETE_FROM_DATABASE | DEPRECATE_IN_DATABASE`), the one
/// that marks a table whose data is gone as deprecated and keeps it, which is the behaviour
/// Glue applies to a crawler that states no policy.
pub const DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE: &str = "DEPRECATE_IN_DATABASE";

/// See [`DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE`]: the behaviour that removes the table whose
/// data the crawl no longer found.
pub const DELETE_BEHAVIOR_DELETE_FROM_DATABASE: &str = "DELETE_FROM_DATABASE";

/// See [`DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE`]: the behaviour that leaves the stored table
/// exactly as it is and only RECORDS that the data behind it is gone, the delete counterpart of
/// [`UPDATE_BEHAVIOR_LOG`].
pub const DELETE_BEHAVIOR_LOG: &str = "LOG";

/// The table parameter a crawl stamps every table it wrote with, holding the name of the
/// crawler that wrote it. It is how a later crawl of the same crawler tells the tables it
/// owns from the ones a client or another crawler created, which is what the delete
/// behaviour is applied to.
pub const UPDATED_BY_CRAWLER_PARAMETER: &str = "UPDATED_BY_CRAWLER";

/// The table parameter a crawl stamps a table it no longer found with, under
/// [`DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE`]: it holds the crawler's name, so a reader can
/// tell which crawler deprecated the table.
pub const DEPRECATED_BY_CRAWLER_PARAMETER: &str = "DEPRECATED_BY_CRAWLER";

/// The table parameter a crawl stamps every table it wrote with, holding the id of the CRAWL
/// that wrote it ([`CrawlRecord::crawl_id`]) — the run whose log a reader follows to see what
/// that write was ([`CRAWL_LOG_GROUP`]). A later crawl of the same crawler rewrites it, so the
/// property names the crawl the stored definition came from.
pub const CRAWL_RUN_ID_PARAMETER: &str = "CRAWL_RUN_ID";

/// The table parameter saying whether the columns of a DELIMITED dataset are in one order
/// across its objects, which is what lets a reader read them positionally.
///
/// One schema is inferred for the whole dataset and every object of it is read with that one
/// schema ([`super::crawl_source`]), so the columns of a dataset this crawl wrote a table for
/// are ordered.
pub const COLUMNS_ORDERED_PARAMETER: &str = "columnsOrdered";

/// The table parameter saying whether the cells of a delimited dataset are QUOTED, which a
/// reader needs in order to read a quoted cell as one field: what the classification found in
/// the data it read ([`DatasetStorage::TextObjects`]).
pub const COLUMNS_QUOTED_PARAMETER: &str = "areColumnsQuoted";

/// The value a boolean table parameter carries when it holds, and the one it carries when it
/// does not: a table property is text, so a boolean property is the word.
pub const PARAMETER_TRUE: &str = "true";
/// See [`PARAMETER_TRUE`].
pub const PARAMETER_FALSE: &str = "false";

/// `Table$Owner` of a table a crawl wrote: a crawl is carried out by the service on the
/// crawler's behalf, so no principal of the caller's owns the table it wrote, and the owner
/// Glue records for it is this one fixed name rather than a user of the account.
pub const CRAWLED_TABLE_OWNER: &str = "owner";

/// `StorageDescriptor$NumberOfBuckets` of a table a crawl wrote: a crawled dataset is not
/// bucketed — no column groups its rows into buckets ([`CRAWLED_TABLE_BUCKET_COLUMNS`]) — and
/// the figure a descriptor that declares no bucketing carries is this one, which is not the
/// member's own `@default` of 0 (0 would say the data is bucketed into no bucket at all).
pub const CRAWLED_TABLE_BUCKET_COUNT: i32 = -1;

/// `StorageDescriptor$BucketColumns` of a table a crawl wrote: "a list of reducer grouping
/// columns, clustering columns, and bucketing columns in the table" — a crawled dataset has
/// none, which is the EMPTY list and not an absent member.
pub const CRAWLED_TABLE_BUCKET_COLUMNS: [&str; 0] = [];

/// The CloudWatch Logs group a crawl's log goes to: `LastCrawlInfo$LogGroup` and
/// `CrawlerHistory$LogGroup`, "the log group for the last crawl".
///
/// ONE group for the whole crawler surface of an account, the way the job surface publishes
/// one group per job command ([`super::jobs::SPARK_JOB_LOG_GROUP`]): a crawl's own place
/// inside it is its stream, which is the crawler's name, and the messages of one crawl are
/// told apart by the prefix its `MessagePrefix` states — the crawl's own id.
pub const CRAWL_LOG_GROUP: &str = "/aws-glue/crawlers";

/// The table parameter holding the format a crawl classified the dataset's data as — `csv`
/// or `json` for the objects under an Amazon S3 prefix ([`super::crawl_source`]), and the
/// store itself for data that sits in another store's table
/// ([`super::dynamodb_crawl_source`]). Every engine that reads a crawled table keys its
/// reader off this property.
pub const CLASSIFICATION_PARAMETER: &str = "classification";

/// The value [`CLASSIFICATION_PARAMETER`] carries for a dataset of delimited text.
pub const CLASSIFICATION_CSV: &str = "csv";

/// The value [`CLASSIFICATION_PARAMETER`] carries for a dataset whose rows are one JSON
/// document each.
pub const CLASSIFICATION_JSON: &str = "json";

/// The table parameter holding how many objects the crawl counted behind the table.
pub const OBJECT_COUNT_PARAMETER: &str = "objectCount";

/// The table parameter holding how many bytes those objects hold together.
pub const SIZE_KEY_PARAMETER: &str = "sizeKey";

/// The table parameter holding the compression of the dataset's objects.
pub const COMPRESSION_TYPE_PARAMETER: &str = "compressionType";

/// The value [`COMPRESSION_TYPE_PARAMETER`] carries for a dataset of plain objects: this
/// crawl classifies no compressed object, so the objects it wrote a table for are
/// uncompressed.
pub const UNCOMPRESSED: &str = "none";

/// The table parameter saying what kind of store the data sits in.
pub const TYPE_OF_DATA_PARAMETER: &str = "typeOfData";

/// The value [`TYPE_OF_DATA_PARAMETER`] carries for data that sits in objects of an object
/// store, which is what an Amazon S3 target holds.
pub const TYPE_OF_DATA_FILE: &str = "file";

/// The value [`TYPE_OF_DATA_PARAMETER`] carries for data that sits in the items of another
/// store's table, which is what an Amazon DynamoDB target holds. See [`TYPE_OF_DATA_FILE`].
pub const TYPE_OF_DATA_TABLE: &str = "table";

/// The table parameter holding how many RECORDS the crawl counted behind a table-shaped
/// dataset, which is the item-side counterpart of [`OBJECT_COUNT_PARAMETER`].
pub const RECORD_COUNT_PARAMETER: &str = "recordCount";

/// The table parameter holding how many bytes one of those records holds on average: the
/// dataset's size divided by the records the crawl counted.
pub const AVERAGE_RECORD_SIZE_PARAMETER: &str = "averageRecordSize";

/// The table parameter holding the field delimiter of a delimited-text dataset.
pub const DELIMITER_PARAMETER: &str = "delimiter";

/// The table parameter holding how many leading lines of each object are a header rather
/// than data — the same property a reader of the table consults
/// ([`super::column_statistics_source`] reads it to skip them).
pub const SKIP_HEADER_LINE_COUNT_PARAMETER: &str = "skip.header.line.count";

/// The two table parameters recording the version of the schema representation a crawl
/// wrote, which every Glue crawler stamps on the tables it writes.
pub const SCHEMA_DESERIALIZER_VERSION_PARAMETER: &str = "CrawlerSchemaDeserializerVersion";
/// See [`SCHEMA_DESERIALIZER_VERSION_PARAMETER`].
pub const SCHEMA_SERIALIZER_VERSION_PARAMETER: &str = "CrawlerSchemaSerializerVersion";
/// The value both schema-version parameters carry.
pub const CRAWLER_SCHEMA_VERSION: &str = "1.0";

/// `Table$TableType` of a table a crawl wrote: the data stays in the store the crawler read
/// it from and the catalog holds only its metadata, which is what an external table is.
pub const CRAWLED_TABLE_TYPE: &str = "EXTERNAL_TABLE";

/// `StorageDescriptor$InputFormat` of a dataset whose objects are LINES OF TEXT, which is
/// the only layout this crawl classifies — the Hadoop text input format, the one every
/// Hive-style delimited or JSON-per-line table is stored under.
pub const TEXT_INPUT_FORMAT: &str = "org.apache.hadoop.mapred.TextInputFormat";

/// `StorageDescriptor$OutputFormat` that goes with [`TEXT_INPUT_FORMAT`].
pub const TEXT_OUTPUT_FORMAT: &str = "org.apache.hadoop.hive.ql.io.HiveIgnoreKeyTextOutputFormat";

/// `SerDeInfo$SerializationLibrary` of a delimited-text dataset.
pub const LAZY_SIMPLE_SERDE: &str = "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe";

/// `SerDeInfo$SerializationLibrary` of a dataset whose rows are one JSON document each.
pub const JSON_SERDE: &str = "org.openx.data.jsonserde.JsonSerDe";

/// The serde parameter carrying the field delimiter of a delimited-text dataset, the name
/// the Hive serde itself reads it under.
pub const FIELD_DELIMITER_SERDE_PARAMETER: &str = "field.delim";

/// `Column$Type` of a partition key a crawl writes: a partition value is a path segment, so
/// it is text.
pub const PARTITION_KEY_TYPE: &str = "string";

/// How a partition key is named when the folder level it stands for is not a Hive-style
/// `key=value` segment: `partition_0`, `partition_1`, … by the level's depth, which is how
/// Glue names a partition key it cannot read a name off the path for.
pub const UNNAMED_PARTITION_KEY_PREFIX: &str = "partition_";

/// `LastCrawlInfo$ErrorMessage` of a crawl of a crawler that names no target database.
///
/// A crawl WRITES the tables it discovers into a database, so a crawler with no
/// `DatabaseName` and no database on its targets has nowhere to put them: the crawl is
/// carried out and fails. Whole fixed text: it names no value of the crawler, because the
/// crawler it is about is the one the caller started.
pub const CRAWL_WITHOUT_TARGET_DATABASE: &str =
    "The crawler specifies no target database, so no table could be created for the data it \
     crawled.";

/// `LastCrawlInfo$ErrorMessage` of a crawl whose output the Data Catalog could not take: a
/// table or a partition the crawl FOUND is past one of the store's ceilings.
///
/// A crawl that could not write what it found is a crawl that failed, not one whose success
/// reports a catalog missing part of the data — the records it did write stay, the way a real
/// crawl's do.
pub const CRAWL_PAST_A_STORE_CEILING: &str =
    "The Data Catalog could not take every table and partition the crawl found, so the crawl \
     did not finish writing its output.";

/// What a crawl's walk of the crawler's data stores produced.
///
/// Recorded by the start, which performs the walk, and consumed by the catalog write: the
/// status a crawl reaches is decided by what the walk answered and not by the operation that
/// asked for it.
#[derive(Debug, Clone)]
pub enum CrawlOutcome {
    /// The targets were walked and these are the datasets found behind them, in the order
    /// the targets name them. An EMPTY list is a crawl of targets that hold no dataset,
    /// which succeeded and wrote nothing.
    Discovered(Vec<DiscoveredTable>),
    /// The targets could not be walked, for the reason the crawl reports in
    /// `LastCrawlInfo$ErrorMessage`.
    Failed(String),
}

/// What a crawl plans to do, read off the stored crawler under the store's guard so the walk
/// itself runs with no guard held.
#[derive(Debug, Clone)]
pub struct CrawlPlan {
    /// The crawler being crawled, which is what every table it writes is stamped
    /// [`UPDATED_BY_CRAWLER_PARAMETER`] with.
    pub crawler_name: String,
    /// "The IAM role or Amazon Resource Name (ARN) of an IAM role used by the new crawler to
    /// access customer resources" (`CreateCrawler$Role`): the crawl is performed BY Glue
    /// acting as that role, so it is the principal every object-store call the crawl makes is
    /// decided for ([`super::CrawlReadAuthorization`]).
    pub role: String,
    /// The catalog the crawler writes its output to (`Crawler$CatalogId`).
    pub catalog_id: String,
    /// The REGION the crawl was started in, which is the Region of the catalog it writes
    /// into ([`Catalog::databases_in`]): a crawler's `CatalogId` says WHOSE catalog takes
    /// its output, and the endpoint the crawl was started through says which Region's.
    pub region: String,
    /// "The name of the database in which the crawler's output is stored"
    /// (`Crawler$DatabaseName`), or `None` when the crawler names none.
    pub database_name: Option<String>,
    /// "The prefix added to the names of tables that are created" (`Crawler$TablePrefix`).
    pub table_prefix: Option<String>,
    /// The Amazon S3 targets to walk: "specifies Amazon Simple Storage Service (Amazon S3)
    /// targets" (`CrawlerTargets$S3Targets`).
    pub s3_targets: Vec<S3Target>,
    /// The Amazon DynamoDB targets to walk: "specifies Amazon DynamoDB targets"
    /// (`CrawlerTargets$DynamoDBTargets`), each naming a table whose items are read through
    /// that service's own data plane ([`super::dynamodb_crawl_source`]).
    pub dynamo_db_targets: Vec<DynamoDBTarget>,
    /// The update behaviour in force, resolved from the crawler's `SchemaChangePolicy`, else
    /// [`UPDATE_BEHAVIOR_UPDATE_IN_DATABASE`].
    pub update_behavior: String,
    /// The delete behaviour in force, resolved the same way, else
    /// [`DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE`].
    pub delete_behavior: String,
    /// How the candidate tables behind one Amazon S3 include path are grouped into tables,
    /// read off the crawler's `Configuration` ([`TableGrouping::of_configuration`]).
    pub table_grouping: TableGrouping,
    /// Whether this crawl reads its data with the credentials LAKE FORMATION vends for the
    /// registered location rather than with the crawler's own role credentials: the crawler's
    /// `LakeFormationConfiguration$UseLakeFormationCredentials` is in force
    /// ([`super::crawl_uses_lake_formation_credentials`]). What it decides is WHICH records
    /// authorize the reads the walk makes ([`super::CrawlReadAuthorization`]).
    pub uses_lake_formation_credentials: bool,
    /// Whether this crawl is crawled FROM its targets' event queues: the crawler's
    /// `RecrawlPolicy$RecrawlBehavior` in force is [`RECRAWL_BEHAVIOR_CRAWL_EVENT_MODE`], so
    /// the notifications waiting on each `EventQueueArn` it names are consumed
    /// ([`super::crawl_event_source`]).
    pub consumes_event_queues: bool,
    /// Whether this crawl reports on ONLY the folders its consumed notifications named — an
    /// INCREMENTAL crawl, which is every event-mode crawl after the first of its crawler.
    ///
    /// The first crawl of such a crawler is a full listing of its targets (there is no
    /// previous crawl for a change to be incremental to), so it is false there; it is also
    /// false for a crawler whose targets name no event queue, which has nothing to be driven
    /// by. What it decides beside the walk is the reach of the DELETE behaviour: a crawl that
    /// looked only at what changed found nothing gone ([`Self::reports_on_every_dataset`]).
    pub incremental: bool,
}

impl CrawlPlan {
    /// The plan the stored `crawler`'s definition states, for a crawl started in `region`.
    pub fn of(crawler: &CrawlerEntry, region: &str) -> Self {
        // The policy IN FORCE on the crawler, which is the one a read of it reports: the
        // behaviours its write stated, each one it did not at the service's own default.
        let policy = stated_schema_change_policy(crawler.schema_change_policy.as_ref());
        // Whether the crawl is driven by the notifications of its data's changes, and whether
        // THIS crawl is the incremental one: the crawler's recrawl behaviour decides the
        // first, and its own past the second — the crawl after one that finished is the one
        // there is a change to report since.
        let consumes_event_queues = crawler.crawls_from_events();
        let crawled_before = crawler.last_crawl().is_some();
        let s3_targets: Vec<S3Target> = crawler.targets.s3_targets.clone().unwrap_or_default();
        let names_event_queue = s3_targets.iter().any(|target| {
            target
                .event_queue_arn
                .as_deref()
                .is_some_and(|queue| !queue.trim().is_empty())
        });
        Self {
            crawler_name: crawler.name.clone(),
            role: crawler.role.clone(),
            catalog_id: crawler.catalog_id.clone(),
            region: region.to_string(),
            database_name: crawler
                .database_name
                .clone()
                .filter(|database| !database.trim().is_empty()),
            table_prefix: crawler
                .table_prefix
                .clone()
                .filter(|prefix| !prefix.is_empty()),
            s3_targets,
            dynamo_db_targets: crawler
                .targets
                .dynamo_db_targets
                .clone()
                .unwrap_or_default(),
            update_behavior: policy
                .update_behavior
                .unwrap_or_else(|| UPDATE_BEHAVIOR_UPDATE_IN_DATABASE.to_string()),
            delete_behavior: policy
                .delete_behavior
                .unwrap_or_else(|| DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE.to_string()),
            table_grouping: TableGrouping::of_configuration(crawler.configuration.as_deref()),
            uses_lake_formation_credentials: super::crawl_uses_lake_formation_credentials(
                crawler.lake_formation_configuration.as_ref(),
            ),
            consumes_event_queues,
            incremental: consumes_event_queues && names_event_queue && crawled_before,
        }
    }

    /// Whether this crawl reports on every dataset behind its targets, which is what the
    /// DELETE behaviour is applied against: a table or a partition the crawl did not find is
    /// data that is gone only if the crawl looked for all of it.
    ///
    /// An INCREMENTAL crawl looked at the folders its notifications named and at nothing else,
    /// so what it did not find it also did not look for: its output is added to the catalog
    /// and nothing of the catalog is deprecated or removed by it.
    #[must_use]
    pub fn reports_on_every_dataset(&self) -> bool {
        !self.incremental
    }

    /// Whether this crawler names a data store this crawl reads: at least one Amazon S3
    /// target carrying a path, or at least one Amazon DynamoDB target naming a table.
    pub fn has_readable_target(&self) -> bool {
        let named = |path: Option<&str>| path.is_some_and(|path| !path.trim().is_empty());
        self.s3_targets
            .iter()
            .any(|target| named(target.path.as_deref()))
            || self
                .dynamo_db_targets
                .iter()
                .any(|target| named(target.path.as_deref()))
    }

    /// The table name a dataset discovered under `root_name` is written under: the
    /// crawler's `TablePrefix` followed by the dataset's own name.
    pub fn table_name(&self, root_name: &str) -> String {
        match self.table_prefix.as_deref() {
            Some(prefix) => format!("{prefix}{root_name}"),
            None => root_name.to_string(),
        }
    }
}

/// One PARTITION a crawl found behind a dataset: a folder path below the dataset's root, and
/// the values the partition keys take there.
#[derive(Debug, Clone)]
pub struct DiscoveredPartition {
    /// One value per partition key, in the order the keys are declared — the address of the
    /// partition ("ordered in the same order as the partition keys", `PartitionInput$Values`).
    pub values: Vec<String>,
    /// Where that slice of the data sits: the dataset's root followed by the folder path,
    /// which is the partition's own `StorageDescriptor$Location`.
    pub location: String,
}

/// WHERE a discovered dataset's data sits, which is what decides how the table the crawl
/// writes describes it to a reader.
#[derive(Debug, Clone)]
pub enum DatasetStorage {
    /// Objects holding LINES OF TEXT under an Amazon S3 prefix: the layout a reader needs —
    /// where the data is, the serde that reads it, the field delimiter and how many leading
    /// lines are a header — is what the crawl classified ([`super::crawl_source`]).
    TextObjects {
        /// The dataset's root: the location of the table.
        location: String,
        /// The serialization library the classified layout is read with.
        serialization_library: String,
        /// The field delimiter of a delimited-text dataset, as the text it is written as, or
        /// `None` for a layout that has none.
        delimiter: Option<String>,
        /// How many leading lines of each object are a header rather than data.
        header_lines: usize,
        /// Whether the cells of a delimited layout are QUOTED, which is what the table's
        /// [`COLUMNS_QUOTED_PARAMETER`] reports to a reader of it.
        columns_quoted: bool,
    },
    /// The ITEMS of another store's table, read through that store's own data plane
    /// ([`super::dynamodb_crawl_source`]). The data stays in that table, which is no file
    /// layout — so the table the crawl writes names no input format and no serde, WHICH
    /// store holds it is what the dataset's classification says, and WHERE it sits is the
    /// resource that addresses the table itself.
    StoreItems {
        /// The table the items sit in, as the store that owns it addresses that table: its
        /// Amazon Resource Name, which is the dataset's `StorageDescriptor$Location`.
        location: String,
        /// The attribute that addresses an item in that table — its PARTITION key, as the
        /// table's own key schema declares it — which the crawled table records under
        /// [`HASH_KEY_PARAMETER`]. `None` when the store reported no such key.
        hash_key: Option<String>,
    },
}

impl DatasetStorage {
    /// The `StorageDescriptor$Location` of the dataset's own root: the prefix the objects sit
    /// under, or the resource that addresses the table the items sit in.
    pub fn location(&self) -> Option<String> {
        match self {
            Self::TextObjects { location, .. } | Self::StoreItems { location, .. } => {
                Some(location.clone())
            }
        }
    }
}

/// One DATASET a crawl found behind a target: the table it is written as.
#[derive(Debug, Clone)]
pub struct DiscoveredTable {
    /// The dataset's own name — the last folder level of an Amazon S3 target's path, or the
    /// table an Amazon DynamoDB target names. The crawler's `TablePrefix` is applied where
    /// the table is written ([`CrawlPlan::table_name`]), so one name is stored in one place.
    pub name: String,
    /// What the data was classified as ([`CLASSIFICATION_PARAMETER`]).
    pub classification: String,
    /// The columns the data carries, in the order the dataset's own store carries them.
    pub columns: Vec<Column>,
    /// The partition keys: one per folder level below the dataset's root, and none at all for
    /// a dataset that is not held in folders.
    pub partition_keys: Vec<Column>,
    /// Every distinct folder path at that depth.
    pub partitions: Vec<DiscoveredPartition>,
    /// How many RECORDS the crawl counted behind this dataset: the objects of an Amazon S3
    /// prefix, or the items of a table.
    pub record_count: u64,
    /// How many RECORDS the dataset holds, which is what the table's
    /// [`RECORD_COUNT_PARAMETER`] reports.
    ///
    /// For a dataset of objects this is estimated from the lines of the sample the crawl
    /// classified, carried over the whole dataset ([`super::crawl_source`]), the way a crawler
    /// estimates the records behind a prefix it did not read in full; for data that sits in
    /// another store's
    /// table it is the items the crawl read, which are the records themselves.
    pub rows: u64,
    /// How many bytes those records hold together.
    pub size_bytes: u64,
    /// Where the data sits, which is how the table describes it.
    pub storage: DatasetStorage,
}

impl DiscoveredTable {
    /// This dataset as the table definition the catalog stores, under the `name` the plan
    /// resolved, stamped as written by `crawler` in the crawl `crawl_id`, at the instant the
    /// crawl wrote it.
    ///
    /// `Owner` is the one Glue records for a table no principal of the caller's created
    /// ([`CRAWLED_TABLE_OWNER`]), and `LastAccessTime` is `now`: the crawl READ the data this
    /// table describes, so the last access the catalog knows of is the crawl's own.
    pub fn to_table_input(
        &self,
        name: String,
        crawler: &str,
        crawl_id: &str,
        now: SystemTime,
    ) -> TableInput {
        let parameters = self.table_parameters(crawler, crawl_id);
        TableInput {
            name,
            owner: Some(CRAWLED_TABLE_OWNER.to_string()),
            table_type: Some(CRAWLED_TABLE_TYPE.to_string()),
            last_access_time: Some(to_date_time(now)),
            storage_descriptor: Some(
                self.storage_descriptor(self.storage.location(), &parameters),
            ),
            parameters: Some(parameters),
            partition_keys: Some(self.partition_keys.clone()),
            ..TableInput::default()
        }
    }

    /// One partition of this dataset as the input the catalog stores: the same layout as the
    /// table's, at the partition's own location.
    pub fn to_partition_input(
        &self,
        partition: &DiscoveredPartition,
        crawler: &str,
        crawl_id: &str,
    ) -> PartitionInput {
        PartitionInput {
            values: Some(partition.values.clone()),
            storage_descriptor: Some(self.storage_descriptor(
                Some(partition.location.clone()),
                &self.table_parameters(crawler, crawl_id),
            )),
            ..PartitionInput::default()
        }
    }

    /// The storage of this dataset at `location`: the layout its classification states, which
    /// a table and each of its partitions describe the same way — only the location differs.
    ///
    /// Data that sits in another store's TABLE is described by its columns and the resource
    /// that addresses that table: there is no file format to read it with and no serde to
    /// read it through, so neither is reported for it.
    ///
    /// `parameters` are the properties the crawl recorded for the dataset
    /// ([`Self::table_parameters`]): a crawl describes the storage of what it found with the
    /// same properties it records on the record above it, so a reader that reads the layout off
    /// the descriptor reads the same classification, delimiter and counts as one that reads it
    /// off the table. The descriptor also states the BUCKETING of a crawled dataset, which is
    /// none ([`CRAWLED_TABLE_BUCKET_COUNT`], [`CRAWLED_TABLE_BUCKET_COLUMNS`]).
    fn storage_descriptor(
        &self,
        location: Option<String>,
        parameters: &HashMap<String, String>,
    ) -> StorageDescriptor {
        let bucketing = StorageDescriptor {
            number_of_buckets: CRAWLED_TABLE_BUCKET_COUNT,
            bucket_columns: Some(
                CRAWLED_TABLE_BUCKET_COLUMNS
                    .iter()
                    .map(|column| (*column).to_string())
                    .collect(),
            ),
            parameters: Some(parameters.clone()),
            ..StorageDescriptor::default()
        };
        match &self.storage {
            DatasetStorage::TextObjects {
                serialization_library,
                delimiter,
                ..
            } => {
                let mut serde_parameters: HashMap<String, String> = HashMap::new();
                if let Some(delimiter) = delimiter.as_ref() {
                    serde_parameters.insert(
                        FIELD_DELIMITER_SERDE_PARAMETER.to_string(),
                        delimiter.clone(),
                    );
                }
                StorageDescriptor {
                    columns: Some(self.columns.clone()),
                    location,
                    input_format: Some(TEXT_INPUT_FORMAT.to_string()),
                    output_format: Some(TEXT_OUTPUT_FORMAT.to_string()),
                    serde_info: Some(SerDeInfo {
                        serialization_library: Some(serialization_library.clone()),
                        parameters: Some(serde_parameters),
                        ..SerDeInfo::default()
                    }),
                    ..bucketing
                }
            }
            DatasetStorage::StoreItems { .. } => StorageDescriptor {
                columns: Some(self.columns.clone()),
                location,
                ..bucketing
            },
        }
    }

    /// The table properties a crawl records: what it classified the data as, how much of it
    /// there is, how a reader has to read it, and which crawler wrote the table in which
    /// crawl.
    ///
    /// Every value is computed from THIS crawl's own reading, so a property is there only
    /// when the crawl produced it: a dataset with no field delimiter and no header line
    /// records neither, and one whose data sits in another store's table records how many
    /// OBJECTS hold it only where there are objects to count.
    fn table_parameters(&self, crawler: &str, crawl_id: &str) -> HashMap<String, String> {
        let mut parameters: HashMap<String, String> = HashMap::new();
        parameters.insert(
            CLASSIFICATION_PARAMETER.to_string(),
            self.classification.clone(),
        );
        parameters.insert(
            UPDATED_BY_CRAWLER_PARAMETER.to_string(),
            crawler.to_string(),
        );
        parameters.insert(CRAWL_RUN_ID_PARAMETER.to_string(), crawl_id.to_string());
        parameters.insert(
            COMPRESSION_TYPE_PARAMETER.to_string(),
            UNCOMPRESSED.to_string(),
        );
        parameters.insert(SIZE_KEY_PARAMETER.to_string(), self.size_bytes.to_string());
        parameters.insert(
            SCHEMA_DESERIALIZER_VERSION_PARAMETER.to_string(),
            CRAWLER_SCHEMA_VERSION.to_string(),
        );
        parameters.insert(
            SCHEMA_SERIALIZER_VERSION_PARAMETER.to_string(),
            CRAWLER_SCHEMA_VERSION.to_string(),
        );
        // The records a reader of the table reads, and how many bytes one of them holds on
        // average: the average is of the records the crawl counted, so a dataset of none
        // records no average rather than a division by nothing.
        parameters.insert(RECORD_COUNT_PARAMETER.to_string(), self.rows.to_string());
        if let Some(average) = self.size_bytes.checked_div(self.rows) {
            parameters.insert(
                AVERAGE_RECORD_SIZE_PARAMETER.to_string(),
                average.to_string(),
            );
        }
        match &self.storage {
            DatasetStorage::TextObjects {
                delimiter,
                header_lines,
                columns_quoted,
                ..
            } => {
                parameters.insert(
                    TYPE_OF_DATA_PARAMETER.to_string(),
                    TYPE_OF_DATA_FILE.to_string(),
                );
                parameters.insert(
                    OBJECT_COUNT_PARAMETER.to_string(),
                    self.record_count.to_string(),
                );
                if let Some(delimiter) = delimiter.as_ref() {
                    parameters.insert(DELIMITER_PARAMETER.to_string(), delimiter.clone());
                    // The two properties the DELIMITED classification produces beside the
                    // delimiter itself: a dataset whose rows are one JSON document each names
                    // its own members, so neither is read off it.
                    parameters.insert(
                        COLUMNS_ORDERED_PARAMETER.to_string(),
                        PARAMETER_TRUE.to_string(),
                    );
                    parameters.insert(
                        COLUMNS_QUOTED_PARAMETER.to_string(),
                        if *columns_quoted {
                            PARAMETER_TRUE.to_string()
                        } else {
                            PARAMETER_FALSE.to_string()
                        },
                    );
                }
                if *header_lines > 0 {
                    parameters.insert(
                        SKIP_HEADER_LINE_COUNT_PARAMETER.to_string(),
                        header_lines.to_string(),
                    );
                }
            }
            DatasetStorage::StoreItems { hash_key, .. } => {
                parameters.insert(
                    TYPE_OF_DATA_PARAMETER.to_string(),
                    TYPE_OF_DATA_TABLE.to_string(),
                );
                // The data stays in that table, so a reader of this definition has to go back
                // to it: WHICH attribute addresses an item there is read off the table's own
                // key schema, and recorded only where the store declared one.
                if let Some(hash_key) = hash_key {
                    parameters.insert(HASH_KEY_PARAMETER.to_string(), hash_key.clone());
                }
            }
        }
        parameters
    }
}

/// What ONE crawl did, recorded on the crawler: the status it reached, the reason it failed
/// if it did, and the tables it wrote.
///
/// Opened by the start, which carried the WALK out, and COMPLETED when the clock settles the
/// crawler ([`ComAmazonawsGlueAwsglueState::settle_due_crawls`]), which is where what the walk
/// found is written into the catalog — so the `LastCrawl` and the table counts a read reports
/// are those of the crawl that has finished, and a crawl still in flight leaves the previous
/// crawl's report in place.
#[derive(Debug, Clone)]
pub struct CrawlRecord {
    /// "A UUID identifier for each crawl" (`CrawlerHistory$CrawlId`), minted when the crawl
    /// is recorded ([`new_crawl_id`]) and never again, so every later read of this crawl —
    /// and every page of the crawler's history — addresses it by the same id.
    pub crawl_id: String,
    /// One of the modelled `LastCrawlStatus` values.
    pub status: String,
    /// Whether this crawl was asked to STOP before it came to rest ([`CrawlerEntry::stop_crawl`]).
    ///
    /// What it decides is the state the crawl is reported in as a RUN — the modelled
    /// `CrawlerHistoryState` of a run cut short ([`CRAWLER_HISTORY_STATE_STOPPED`]) — and that
    /// the discovery the walk produced is never written: a crawl writes its output at its end,
    /// so one that was stopped before it got there leaves the catalog as it found it. The
    /// crawl's own `Status` is untouched by it: the run ended at the caller's asking and not at
    /// an error, which is the status a crawl that ends without one carries.
    pub stopped: bool,
    /// Why the crawl failed, absent for one that did not.
    pub error_message: Option<String>,
    /// "The time at which the crawl started" (`LastCrawlInfo$StartTime`).
    pub started_at: SystemTime,
    /// When the crawl finished: the DUE instant the clock settled it at, so two reads of one
    /// finished crawl report the same duration. `None` while it is still in flight.
    pub finished_at: Option<SystemTime>,
    /// How many tables this crawl created in the catalog.
    pub tables_created: i32,
    /// How many it updated.
    pub tables_updated: i32,
    /// How many it deleted.
    pub tables_deleted: i32,
    /// How many PARTITIONS of those tables it created: the other half of what a crawl's run
    /// summary reports ([`CrawlRecord::to_crawler_history`]).
    pub partitions_created: i32,
    /// How many partitions it removed. See [`Self::partitions_created`].
    pub partitions_deleted: i32,
    /// The names of the catalog tables this crawl created, updated and removed, in the order
    /// it wrote them: what its run summary REPORTS as the change it made
    /// ([`CrawlRecord::to_crawler_history`]), beside the counts above.
    pub tables_added: Vec<String>,
    /// See [`Self::tables_added`].
    pub tables_changed: Vec<String>,
    /// See [`Self::tables_added`].
    pub tables_removed: Vec<String>,
}

impl CrawlRecord {
    /// A crawl that started at `started_at` and has not come to rest: the status a crawl that
    /// runs to its end reaches, with nothing written yet.
    ///
    /// A crawl in flight publishes no status of its own — a listing reports it as the run that
    /// is RUNNING ([`CrawlRecord::history_state`]) and `LastCrawl` reports the crawl BEFORE it
    /// — so what this record holds becomes observable only once the clock completes it
    /// ([`Self::wrote`], [`Self::could_not_write`]).
    pub fn in_flight(started_at: SystemTime) -> Self {
        Self {
            crawl_id: new_crawl_id(),
            status: LAST_CRAWL_STATUS_SUCCEEDED.to_string(),
            stopped: false,
            // A crawl that ends without an error carries no error message at all.
            error_message: None,
            started_at,
            finished_at: None,
            tables_created: 0,
            tables_updated: 0,
            tables_deleted: 0,
            partitions_created: 0,
            partitions_deleted: 0,
            tables_added: Vec::new(),
            tables_changed: Vec::new(),
            tables_removed: Vec::new(),
        }
    }

    /// A crawl that started at `started_at` and failed for `reason`, having written nothing.
    pub fn failed(started_at: SystemTime, reason: String) -> Self {
        let mut record = Self::in_flight(started_at);
        record.status = LAST_CRAWL_STATUS_FAILED.to_string();
        record.error_message = Some(reason);
        record
    }

    /// A crawl that started at `started_at` and wrote `counts` into the catalog.
    pub fn succeeded(started_at: SystemTime, counts: CrawlCounts) -> Self {
        let mut record = Self::in_flight(started_at);
        record.wrote(counts);
        record
    }

    /// Record on this crawl what writing its discovery into the catalog produced: the crawl
    /// read its targets and wrote what it found, which is the status of a crawl that ran to
    /// its end.
    pub fn wrote(&mut self, counts: CrawlCounts) {
        self.status = LAST_CRAWL_STATUS_SUCCEEDED.to_string();
        self.error_message = None;
        self.tables_created = counts.created;
        self.tables_updated = counts.updated;
        self.tables_deleted = counts.deleted;
        self.partitions_created = counts.partitions_created;
        self.partitions_deleted = counts.partitions_deleted;
        self.tables_added = counts.added.clone();
        self.tables_changed = counts.changed.clone();
        self.tables_removed = counts.removed;
    }

    /// Record that this crawl's discovery could not be written into the catalog, for `reason`:
    /// a crawl whose output has nowhere to go FAILED, and reports why.
    pub fn could_not_write(&mut self, reason: String) {
        self.status = LAST_CRAWL_STATUS_FAILED.to_string();
        self.error_message = Some(reason);
    }

    /// How long this crawl took, or `None` while it has not finished.
    pub fn duration(&self) -> Option<Duration> {
        self.finished_at?
            .duration_since(self.started_at)
            .ok()
    }

    /// This crawl as the modelled `LastCrawlInfo`: "status and error information about the
    /// most recent crawl", for the crawler named `crawler`.
    ///
    /// Every crawl is bound to the CloudWatch Logs stream its log is written to, which is what
    /// `LogGroup`, `LogStream` and `MessagePrefix` address: the crawler surface's one group
    /// ([`CRAWL_LOG_GROUP`]), the crawler's own stream inside it, and this crawl's id as the
    /// prefix its messages carry — so a client that follows a crawl into the logs is told
    /// where, exactly as a job run reports the group its own log goes to
    /// ([`super::jobs::job_run_log_group`]).
    pub fn to_last_crawl_info(&self, crawler: &str) -> LastCrawlInfo {
        LastCrawlInfo {
            status: Some(self.status.clone()),
            error_message: self.error_message.clone(),
            log_group: Some(CRAWL_LOG_GROUP.to_string()),
            log_stream: Some(crawler.to_string()),
            message_prefix: Some(self.crawl_id.clone()),
            start_time: Some(to_date_time(self.started_at)),
        }
    }
}

/// How many tables one crawl created, updated and deleted in the catalog, and which: the
/// figures a metrics read reports for the crawl that finished, and the names its run summary
/// states.
#[derive(Debug, Clone, Default)]
pub struct CrawlCounts {
    /// Tables the crawl wrote that the database did not hold.
    pub created: i32,
    /// Tables the crawl rewrote because the database already held them.
    pub updated: i32,
    /// Tables the crawl removed because their data was gone and the delete behaviour in
    /// force removes them.
    pub deleted: i32,
    /// Partitions of those tables the crawl wrote that the table did not hold.
    pub partitions_created: i32,
    /// Partitions the crawl removed because it no longer found that slice of the data and the
    /// delete behaviour in force removes it.
    ///
    /// There is no count of partitions UPDATED beside these two: a partition the crawl found
    /// again is addressed by the same value list and left exactly as it was
    /// ([`write_partitions`]), so a crawl updates none.
    pub partitions_deleted: i32,
    /// The NAMES of the tables counted in [`Self::created`], as the catalog stores them.
    pub added: Vec<String>,
    /// The names of the tables counted in [`Self::updated`]. See [`Self::added`].
    pub changed: Vec<String>,
    /// The names of the tables counted in [`Self::deleted`]. See [`Self::added`].
    pub removed: Vec<String>,
}

/// What a crawl's WALK produced, held on the crawler until the clock brings the crawl to rest
/// and the discovery is written into the Data Catalog ([`CrawlerEntry::pending_output`]).
///
/// A crawl writes its output at its END: the walk is performed where the crawl is STARTED,
/// with no store guard held, and what it found waits here until the crawl comes to rest — so a
/// crawl that is stopped before it gets there leaves the catalog as it found it, and a reader
/// sees the crawl's tables exactly when it sees the crawl's `LastCrawl`.
#[derive(Debug, Clone)]
pub struct CrawlOutput {
    /// What the crawl set out to do, read off the crawler when the crawl started.
    pub plan: CrawlPlan,
    /// The datasets the walk found behind the plan's targets.
    pub discovered: Vec<DiscoveredTable>,
    /// The key material the catalog write is to be encrypted under, produced where the crawl
    /// was started — "the specified encryption is applied to every catalog write thereafter"
    /// (`PutDataCatalogEncryptionSettings`) — because KMS is reached from a request's own
    /// context and not from the clock.
    pub encryption: Option<ObjectEncryption>,
}

impl ComAmazonawsGlueAwsglueState {
    /// Give every crawler the run state the CLOCK already owed it at `now`.
    ///
    /// The one write a reporting operation performs on a crawler, exactly as
    /// [`Self::settle_due_column_statistics_task_runs`] is for a column statistics task run:
    /// a crawl was due to finish at [`CrawlerEntry::crawl_settles_at`] whether or not anybody
    /// called, so materialising it on read reports the state the clock had already reached —
    /// the crawler back in [`CRAWLER_STATE_READY`], carrying the finished crawl's
    /// `LastCrawl` and its table counts.
    ///
    /// A crawl comes to rest by WRITING what its walk found into the Data Catalog
    /// ([`Self::apply_crawl`]), which is what makes the tables a crawl wrote and the report of
    /// that crawl readable at the same instant. A crawl that was asked to stop writes nothing:
    /// its output is dropped where it was held, because a crawl cut short before its catalog
    /// write never reaches one.
    ///
    /// A crawl that comes to rest here is also the EVENT this service publishes for it
    /// ([`crawler_events`]): the settle is the one place a crawl's record moves from in-flight
    /// to finished, so queueing the change here is what makes it published exactly once —
    /// whichever door materialised the finish, the clock pump or a reader.
    pub fn settle_due_crawls(&mut self, now: SystemTime) {
        // The crawlers the clock owes a finish, taken first so the catalog write below is made
        // against the whole store rather than against one borrowed crawler.
        let due: Vec<(String, SystemTime)> = self
            .crawlers
            .iter()
            .filter_map(|(name, crawler)| crawler.crawl_due_at(now).map(|at| (name.clone(), at)))
            .collect();
        let mut changes: Vec<CrawlerStateChange> = Vec::new();
        for (name, at) in due {
            // What the crawl is to write, taken off the crawler with the id of the crawl that
            // found it: a stopped crawl hands over nothing, which is what leaves the catalog as
            // that crawl found it.
            let output = self
                .crawlers
                .get_mut(&name)
                .and_then(CrawlerEntry::take_crawl_output);
            let written = output.map(|(crawl_id, output)| {
                self.apply_crawl(
                    &output.plan,
                    &output.discovered,
                    &crawl_id,
                    at,
                    output.encryption,
                )
            });
            if let Some(crawler) = self.crawlers.get_mut(&name) {
                changes.extend(crawler.settle_crawl(at, written));
            }
        }
        for change in changes {
            self.queue_crawler_state_change(change);
        }
    }

    /// Write what a crawl DISCOVERED into the Data Catalog, answering how many tables it
    /// created, updated and deleted — or why the discovery could not be written at all.
    ///
    /// The crawl's output goes into the one database the crawler names, so a crawler that
    /// names none, or names one the catalog does not hold, has nowhere to write its tables
    /// and the crawl FAILED with that reason. Every other outcome is a crawl that succeeded:
    /// a target holding no dataset writes no table, which is not a failure.
    ///
    /// What happens to a table the database ALREADY holds is the crawler's
    /// `SchemaChangePolicy$UpdateBehavior`: the default
    /// ([`UPDATE_BEHAVIOR_UPDATE_IN_DATABASE`]) writes the schema the crawl inferred over it,
    /// and [`UPDATE_BEHAVIOR_LOG`] leaves the stored table exactly as it was. What happens to
    /// a table THIS crawler wrote whose data the crawl no longer found is its
    /// `DeleteBehavior`: the default ([`DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE`]) marks it
    /// [`DEPRECATED_BY_CRAWLER_PARAMETER`] and keeps it,
    /// [`DELETE_BEHAVIOR_DELETE_FROM_DATABASE`] removes it, and the logging behaviour leaves
    /// it alone. A table no crawl of this crawler wrote is never touched by either: it is not
    /// this crawler's.
    ///
    /// `crawl_id` is the id of the crawl whose discovery this is, which every table it writes
    /// is stamped [`CRAWL_RUN_ID_PARAMETER`] with.
    ///
    /// `encryption` is the key material this write is encrypted under, resolved from the
    /// catalog's own settings where the crawl was started, exactly as a `CreateTable` resolves
    /// it (see [`catalog_encryption`]).
    pub fn apply_crawl(
        &mut self,
        plan: &CrawlPlan,
        discovered: &[DiscoveredTable],
        crawl_id: &str,
        now: SystemTime,
        encryption: Option<ObjectEncryption>,
    ) -> Result<CrawlCounts, String> {
        let Some(database_name) = plan.database_name.as_deref() else {
            return Err(CRAWL_WITHOUT_TARGET_DATABASE.to_string());
        };
        let Some(database) = self.database(&plan.region, &plan.catalog_id, database_name) else {
            return Err(messages::database_not_found(database_name));
        };
        let stored_database_name = database.name.clone();

        let mut counts = CrawlCounts::default();
        // The folded names of the tables this crawl found, which is what the delete
        // behaviour below compares the stored tables against.
        let mut written: HashSet<String> = HashSet::new();
        // Whether a record the crawl found could not be stored because a ceiling was
        // reached. The crawl says so rather than reporting a success whose catalog is
        // missing what the walk found.
        let mut past_a_ceiling = false;
        for dataset in discovered {
            let definition = dataset.to_table_input(
                plan.table_name(&dataset.name),
                &plan.crawler_name,
                crawl_id,
                now,
            );
            let folded = fold_name(&definition.name);
            written.insert(folded.clone());
            // The store-wide ceilings are read BEFORE the database is borrowed, and a crawl
            // that would pass one writes no further record rather than growing the store
            // past it.
            let store_has_table_room = self.can_store_table();
            let store_has_partition_room = self.can_store_partition();
            let Some(database) = self.database_mut(&plan.region, &plan.catalog_id, database_name)
            else {
                // The database was dropped while the data was being walked: there is
                // nothing to write the discovery into.
                return Err(messages::database_not_found(database_name));
            };
            match database.tables.get_mut(&folded) {
                None => {
                    if !store_has_table_room || !database.can_store_table() {
                        past_a_ceiling = true;
                        continue;
                    }
                    let mut entry = TableEntry::from_input(
                        &definition,
                        &stored_database_name,
                        &plan.catalog_id,
                        // `CreatedBy` is "the person or entity who created the table": a
                        // crawl is carried out by the service on the crawler's behalf, and
                        // no principal of the caller's created this table.
                        None,
                        now,
                    );
                    entry.encryption = encryption.clone();
                    database.tables.insert(folded.clone(), entry);
                    counts.created = counts.created.saturating_add(1);
                    counts.added.push(folded.clone());
                }
                Some(existing) => {
                    if plan.update_behavior == UPDATE_BEHAVIOR_LOG {
                        // The schema change is recorded and the stored table left alone,
                        // which is what the logging behaviour asks for — so this table is
                        // neither created nor updated.
                        ::tracing::info!(
                            crawler = %plan.crawler_name,
                            table = %folded,
                            "a Glue crawl found a changed schema and left the stored table \
                             alone, as its SchemaChangePolicy asks"
                        );
                        continue;
                    }
                    // The definition the crawl replaced is kept as the version it was
                    // current under, the way every other write to a table keeps it.
                    let archive = existing.can_archive_version();
                    existing.apply_input(&definition, now, archive);
                    existing.encryption = encryption.clone();
                    counts.updated = counts.updated.saturating_add(1);
                    counts.changed.push(folded.clone());
                }
            }
            if let Some(entry) = database.tables.get_mut(&folded) {
                past_a_ceiling |= !write_partitions(
                    entry,
                    dataset,
                    &CrawlWrite {
                        plan,
                        crawl_id,
                        now,
                        store_has_room: store_has_partition_room,
                        encryption: encryption.clone(),
                    },
                    &mut counts,
                );
            }
        }
        if past_a_ceiling {
            return Err(CRAWL_PAST_A_STORE_CEILING.to_string());
        }

        // What happens to the tables THIS crawler wrote whose data the crawl no longer
        // found, which is the one decision the delete behaviour makes. An INCREMENTAL crawl
        // makes none of it: it described the folders its notifications named and looked at no
        // other dataset, so a table it did not write is not a table whose data is gone
        // ([`CrawlPlan::reports_on_every_dataset`]).
        if !plan.reports_on_every_dataset() {
            return Ok(counts);
        }
        let Some(database) = self.database_mut(&plan.region, &plan.catalog_id, database_name)
        else {
            return Err(messages::database_not_found(database_name));
        };
        let abandoned: Vec<String> = database
            .tables
            .iter()
            .filter(|(folded, table)| {
                !written.contains(*folded) && written_by_crawler(table, &plan.crawler_name)
            })
            .map(|(folded, _)| folded.clone())
            .collect();
        for folded in abandoned {
            match plan.delete_behavior.as_str() {
                DELETE_BEHAVIOR_DELETE_FROM_DATABASE => {
                    database.tables.remove(&folded);
                    counts.deleted = counts.deleted.saturating_add(1);
                    counts.removed.push(folded.clone());
                }
                DELETE_BEHAVIOR_DEPRECATE_IN_DATABASE => {
                    if let Some(table) = database.tables.get_mut(&folded) {
                        table
                            .parameters
                            .get_or_insert_with(HashMap::new)
                            .insert(
                                DEPRECATED_BY_CRAWLER_PARAMETER.to_string(),
                                plan.crawler_name.clone(),
                            );
                        table.update_time = now;
                    }
                }
                _ => ::tracing::info!(
                    crawler = %plan.crawler_name,
                    table = %folded,
                    "a Glue crawl found the data of a stored table gone and left the table \
                     alone, as its SchemaChangePolicy asks"
                ),
            }
        }

        Ok(counts)
    }
}

/// Whether `table` was written by the crawl of `crawler`, i.e. carries that crawler's name
/// in [`UPDATED_BY_CRAWLER_PARAMETER`].
fn written_by_crawler(table: &TableEntry, crawler: &str) -> bool {
    table.parameters.as_ref().is_some_and(|parameters| {
        parameters
            .get(UPDATED_BY_CRAWLER_PARAMETER)
            .is_some_and(|written_by| written_by == crawler)
    })
}

/// What ONE catalog write of a crawl is made under: the plan the crawl follows, the id of the
/// crawl making it, the instant it is written at, whether the store can take another partition
/// and the key material the write is encrypted under.
///
/// Held together rather than passed apart because every one of them is the same for every
/// record one crawl writes: the write of a dataset's partitions ([`write_partitions`]) needs
/// them all and decides none of them.
struct CrawlWrite<'plan> {
    /// What the crawl set out to do, which decides what happens to a record it did not find.
    plan: &'plan CrawlPlan,
    /// The crawl making the write, which every record it writes is stamped with
    /// ([`CRAWL_RUN_ID_PARAMETER`]).
    crawl_id: &'plan str,
    /// The instant the write is made at: the DUE instant the crawl came to rest at.
    now: SystemTime,
    /// Whether the store is below its own ceiling on the partitions it holds.
    store_has_room: bool,
    /// The key material the write is encrypted under, or `None` for a catalog whose settings
    /// name no key.
    encryption: Option<ObjectEncryption>,
}

/// Write the partitions one dataset was found with onto the stored `table`, answering whether
/// every one of them could be stored.
///
/// A partition the table already holds is left where it is: its address is the value list,
/// and a crawl that found the same slice again found no new partition. A partition the crawl
/// did NOT find is the delete behaviour's decision, the same one it makes about a table whose
/// data is gone — [`DELETE_BEHAVIOR_DELETE_FROM_DATABASE`] removes it, and the other two keep
/// it (a partition carries no table property to deprecate it with). An INCREMENTAL crawl makes
/// that decision about nothing, for the reason [`CrawlPlan::reports_on_every_dataset`] gives:
/// a slice it was not told about is one it did not look for.
///
/// `false` says a partition the crawl FOUND could not be stored because a ceiling was
/// reached, which is what makes the crawl report that it could not write its output
/// ([`CRAWL_PAST_A_STORE_CEILING`]). Every other refusal is a partition that is not this
/// table's to hold: a value list that does not line up with the stored table's partition keys
/// addresses no slice of it, which is what a crawl under [`UPDATE_BEHAVIOR_LOG`] finds when
/// the stored schema it left alone is partitioned differently.
///
/// `counts` is the crawl's own tally, which the partitions written and removed here are added
/// to: the figures a crawl's run summary reports are the ones its writes produced.
fn write_partitions(
    table: &mut TableEntry,
    dataset: &DiscoveredTable,
    write: &CrawlWrite<'_>,
    counts: &mut CrawlCounts,
) -> bool {
    let plan = write.plan;
    let found: HashSet<Vec<String>> = dataset
        .partitions
        .iter()
        .map(|partition| partition.values.clone())
        .collect();
    if plan.delete_behavior == DELETE_BEHAVIOR_DELETE_FROM_DATABASE
        && plan.reports_on_every_dataset()
    {
        let gone: Vec<Vec<String>> = table
            .partitions
            .keys()
            .filter(|values| !found.contains(*values))
            .cloned()
            .collect();
        for values in gone {
            if table.partitions.remove(&values).is_some() {
                counts.partitions_deleted = counts.partitions_deleted.saturating_add(1);
            }
        }
    }
    let mut stored_every_one = true;
    for partition in &dataset.partitions {
        if table.partitions.contains_key(&partition.values) {
            continue;
        }
        match table.create_partition(
            &dataset.to_partition_input(partition, &plan.crawler_name, write.crawl_id),
            write.now,
            write.store_has_room,
            write.encryption.clone(),
        ) {
            Ok(_) => counts.partitions_created = counts.partitions_created.saturating_add(1),
            Err(PartitionCreateRefusal::LimitExceeded { .. }) => stored_every_one = false,
            Err(_) => {}
        }
    }
    stored_every_one
}
