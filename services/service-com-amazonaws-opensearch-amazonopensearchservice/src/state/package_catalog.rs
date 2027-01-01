// SPDX-License-Identifier: CC0-1.0

//! The plugin packages the SERVICE publishes, which every account sees beside the
//! packages it created itself.
//!
//! `DescribePackages` "describes all packages available to Amazon OpenSearch Service"
//! — not "the packages this account created" — so the packages the service publishes
//! are part of the set every package READ answers from: a client discovers an
//! installable plugin by listing it here, reads its versions with
//! `GetPackageVersionHistory`, and then associates one with a domain.
//!
//! WHICH plugins that is: the ones the service VENDS for a client to install — the
//! separately licensed third-party plugins it manages on their vendor's behalf, whose
//! `PackageOwner` is that vendor and whose `AvailablePackageConfiguration` states the
//! licence the plugin cannot run without. A plugin the ENGINE ships is already on every
//! domain the service runs, so it is nothing a client can associate and the catalog
//! publishes no package of one: what the catalog offers is the software a domain does
//! not already have.
//!
//! A ZIP plugin package carries ONE plugin built against ONE engine release, so the
//! catalog publishes a package per (plugin, release) pair: one row per plugin, holding
//! one [`PublishedBuild`] per release the service publishes that plugin for
//! ([`PublishedPackage::releases`]). A build STATES the `PackageID` the catalog
//! addresses it by ([`published_package_id`]) and each numbered version of its content
//! ([`PublishedBuild::versions`]), rather than either being computed from what the
//! package is: both are catalog data a client reads the same in every account and
//! Region — the id it stores to pin a domain to a managed plugin, and the instants it
//! sorts and renders a catalogue of software by — so the
//! catalog publishes exactly the builds it states that data for, and a release a row
//! states no build for is published no package of that plugin at all. The catalog
//! publishes a plugin's packages NEWEST RELEASE FIRST, so the newest build of a plugin
//! leads the listing a client reads a page of ([`published_catalog`]).
//!
//! A published package is the SERVICE's resource, not the account's, so the rows below
//! are read-only reference data held as a table rather than inserted into the store:
//! every answer about one is [`PublishedPackage::record`] of the same row, which is
//! what makes two reads of a published package agree and makes the catalog identical
//! in every Region and on every call. Nothing here is written, so no read of it can
//! write.
//!
//! What a ROW declares — the vendor that publishes the plugin, the licence file it needs,
//! whether it takes configuration of its own, the builds the service publishes of it with
//! each one's id and each content version's publication instant, plugin version, unpacked
//! size and release note, its published description and its entry-point
//! class — is the VENDOR's published content as this emulator states it: AWS publishes
//! no machine-readable record of its managed package catalog, and the Smithy model
//! constrains only the shape of these answers. What the operations guarantee is the shape
//! and the resolution rules above, so a row may be added or a published value corrected
//! without changing any of them.
//!
//! The 2015-01-01 surface of this service
//! (`service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015`) publishes
//! the SAME catalog: a package is one resource of the service published through two API
//! versions, so that surface reads the rows below rather than stating a catalog of its own
//! (that crate's `state::published_package_catalog`), and reports each row through its own
//! narrower `PackageDetails`, which has no member for an engine version, a plugin's
//! properties or a package configuration. A plugin named below is named here alone.

use super::*;

/// `PackageDetails$PackageOwner` for the separately licensed third-party analyzer the
/// catalog vends: "the owner of the package" is the VENDOR that publishes the plugin,
/// named as the vendor publishes itself — a company, not this account, not a slug and
/// not the engine distribution.
pub const PACKAGE_PUBLISHER_BABEL_STREET: &str = "Babel Street Rosette Ltd";

/// `PackageDetails$PackageOwner` for the separately licensed encryption-in-use plugin
/// the catalog vends, named as that vendor publishes ITSELF rather than after the
/// plugin's brand: the company that vends the Lockbox plugin publishes under this name,
/// which is the name the catalog carries as the package's owner even though the plugin
/// it vends keeps the brand it was first shipped under.
pub const PACKAGE_PUBLISHER_PORTAL26: &str = "Portal26";

/// `RequirementLevel`'s `NONE`: the package needs nothing of this kind.
pub const REQUIREMENT_LEVEL_NONE: &str = "NONE";

/// `RequirementLevel`'s `OPTIONAL`: the package accepts one but runs without it.
pub const REQUIREMENT_LEVEL_OPTIONAL: &str = "OPTIONAL";

/// `RequirementLevel`'s `REQUIRED`: the package cannot be used without one.
pub const REQUIREMENT_LEVEL_REQUIRED: &str = "REQUIRED";

/// How many milliseconds one second holds, the scale [`PublishedVersion::published_at`]
/// states a publication instant on.
const MILLIS_PER_SECOND: u64 = 1_000;

/// Installing or removing a plugin replaces the nodes of the domain it runs on, so a
/// configuration update a plugin package is a prerequisite for needs a blue/green
/// deployment (`PackageConfiguration$RequiresRestartForConfigurationUpdate`).
const PLUGIN_REQUIRES_RESTART: bool = true;

/// One numbered VERSION of a published build's content: when the vendor published that
/// revision, which build of the plugin it carries, how large that build is unpacked and
/// the note the vendor published it with.
///
/// A revision of a package's content is a NEW ARCHIVE, so what is inside it is the
/// revision's own: `PluginProperties` is reported per version
/// (`PackageVersionHistory$PluginProperties`), its `UncompressedSizeInBytes` is "the
/// uncompressed size of the plugin" in THAT archive and its `Version` is "the version of
/// the plugin" in it — so two revisions of one build may carry different sizes, and a
/// revision that re-packages the same plugin build carries the same `Version` as the one
/// before it. None of that is a function of the package, the plugin or the release, so
/// each revision states its own.
#[derive(Debug, Clone, Copy)]
pub struct PublishedVersion {
    /// When the vendor published this revision of the build's content, in MILLISECONDS
    /// since the epoch, the precision this API reports an instant at.
    ///
    /// It is `PackageVersionHistory$CreatedAt` of this entry; the first revision's is
    /// the package's `CreatedAt` and the last one's its `LastUpdatedAt`.
    pub published_at: u64,
    /// `PluginProperties$Version` — "the version of the plugin" this revision carries,
    /// as its VENDOR versions it: the vendor's own version line, which for a plugin
    /// published per engine release states that release and the vendor's build of it and
    /// for one versioned on its own line states that line.
    pub plugin_version: &'static str,
    /// `PluginProperties$UncompressedSizeInBytes` — "the uncompressed size of the
    /// plugin" in THIS revision's archive.
    pub uncompressed_size_in_bytes: i64,
    /// `PackageVersionHistory$CommitMessage` — "a message associated with the package
    /// version", the release note the vendor published this revision with, and `None`
    /// for a revision the catalog publishes no note for.
    pub commit_message: Option<&'static str>,
}

/// One BUILD of a published plugin: the engine release it is built for, the id the
/// catalog addresses that build by, and the numbered versions of its content.
///
/// A ZIP plugin package carries one plugin built against one engine release, so a build
/// is one package of the catalog: it is what a `PackageID` names, what a version history
/// is read of, and what an association puts on a domain.
#[derive(Debug, Clone, Copy)]
pub struct PublishedBuild {
    /// `PackageDetails$EngineVersion` — the engine release the vendor built this
    /// package of the plugin for. It is a release [`SUPPORTED_ENGINE_VERSIONS`]
    /// publishes, which [`catalog_publishes_published_releases`] holds, since a
    /// package built against a release nothing runs could be associated with no
    /// domain.
    pub engine_version: &'static str,
    /// `PackageDetails$PackageDescription` — the description the catalog publishes
    /// WITH THIS PACKAGE, carried verbatim.
    ///
    /// Stated per BUILD rather than per plugin, because a description is "a
    /// user-specified description of the package" and a build IS one package: the
    /// catalog publishes one description per package, which for one plugin is a short
    /// line naming the plugin version the package carries and the engine release it
    /// targets and for another is the vendor's whole published text, so two packages of
    /// one plugin carry whatever the catalog states for each. The PLUGIN's own
    /// description is a different member ([`PublishedPackage::description`], reported as
    /// `PluginProperties$Description`), so neither is re-used for the other.
    pub description: &'static str,
    /// `PackageDetails$PackageID` — the id the catalog publishes this build under.
    ///
    /// STATED rather than computed: an id a client reads here is the one it stores or
    /// writes into an infrastructure template to pin a domain to this plugin, and the
    /// same build is addressable by the same id in every account and Region, so the id
    /// is catalog data this row publishes and not a function of the row's other
    /// members. It satisfies `PackageID`'s own `^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$`, in
    /// the `pkg-` form over [`PACKAGE_ID_DIGEST_DIGITS`] lowercase hexadecimal digits
    /// that every published id of this API carries; a package the ACCOUNT creates
    /// belongs to the other population and is minted ([`account_package_id`]).
    pub package_id: &'static str,
    /// The numbered versions of this build's content — version
    /// [`FIRST_PACKAGE_VERSION`] first and each later one after it.
    ///
    /// How many entries it holds is how many revisions of its content the catalog
    /// offers for this build, so the version history is that many entries long and the
    /// newest of them is the version an association would put on a domain. They are
    /// published data too, so they are stated here rather than derived from the build,
    /// and two builds of one plugin carry whatever revisions the catalog publishes for
    /// each.
    pub versions: &'static [PublishedVersion],
}

impl PublishedBuild {
    /// How many numbered versions of this build's content the catalog publishes.
    pub fn revisions(&self) -> u32 {
        u32::try_from(self.versions.len()).unwrap_or(u32::MAX)
    }
}

impl PublishedVersion {
    /// When this revision was published, as the instant every read reports it at.
    fn published_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH
            + Duration::new(
                self.published_at / MILLIS_PER_SECOND,
                u32::try_from((self.published_at % MILLIS_PER_SECOND) * 1_000_000)
                    .unwrap_or_default(),
            )
    }
}

/// One plugin of the published catalog: what it is, which builds of it the service
/// publishes, and the numbered versions of each build's content.
#[derive(Debug, Clone, Copy)]
pub struct PublishedPackage {
    /// `PackageDetails$PackageName` — the plugin's name in the vendor's distribution,
    /// which is what a ZIP plugin package installs. It satisfies that member's own
    /// constraints (`@length(3, 256)`, `@pattern("^[a-z][a-z0-9\\-]+$")`).
    pub name: &'static str,
    /// `PluginProperties$Description` — the PLUGIN's own published description, carried
    /// VERBATIM as its vendor publishes it rather than summarised or re-worded here.
    ///
    /// It describes the software, so it is the plugin's and is reported for every
    /// revision of every build of it; what a PACKAGE is described by is the description
    /// the catalog publishes with that package ([`PublishedBuild::description`]), which
    /// is a different member of a different shape and is not derived from this one.
    pub description: &'static str,
    /// `PluginProperties$ClassName` — "the name of the class to load", the plugin's
    /// entry point in the engine.
    pub class_name: &'static str,
    /// `PackageDetails$PackageOwner` — the vendor that publishes the plugin.
    pub publisher: &'static str,
    /// `PackageConfiguration$LicenseFilepath` — the relative path of the license a
    /// separately licensed plugin needs, and `None` for one that needs no license of
    /// its own. Whether a license is REQUIRED is read off this, so the two cannot
    /// disagree.
    pub license_filepath: Option<&'static str>,
    /// `PackageConfiguration$ConfigurationRequirement` — whether the plugin needs
    /// configuration of its own, as a `RequirementLevel`.
    pub configuration_requirement: &'static str,
    /// The packages the service publishes OF this plugin: one per engine release its
    /// vendor has shipped a build for, each stating its own id and its own content
    /// revisions.
    ///
    /// A ZIP plugin is built against ONE engine release, so a package of it exists only
    /// for a release its vendor has shipped a build for, which is why the span a plugin
    /// is published across is the vendor's and not the service's: a release the catalog
    /// states no build for is published no package of this plugin at all, and the newest
    /// `EngineVersion` the catalog reports for it is the plugin's OWN latest build
    /// rather than the service's latest release. Stated rather than spread over a span,
    /// because each build publishes an id and revisions of its own that nothing about the
    /// plugin or the release implies.
    pub builds: &'static [PublishedBuild],
}

/// `PackageDetails$PackageDescription` and `PluginProperties$Description` for the name
/// screening analyzer: this vendor publishes the one text for its plugin and for every
/// package of it, so the row below and each of its builds state it once rather than two
/// copies of one paragraph.
const BABEL_STREET_MATCH_DESCRIPTION: &str =
    "Babel Street Match Plugin for OpenSearch is an AI-powered solution for high-stakes name \
     screening that accurately matches names, organizations, addresses, and dates in over 24 \
     languages, enhancing security operations and regulatory compliance while reducing false \
     positives and increasing operational efficiency.";

/// `PluginProperties$UncompressedSizeInBytes` for each BUILD of the encryption-in-use
/// plugin the catalog vends, stated once per plugin build rather than once per revision
/// that carries it.
///
/// What a revision unpacks to is a property of the archive it holds, so two revisions
/// that re-package one plugin build publish the size that build unpacks to and a
/// revision that carries a newer build publishes its own. Naming them here is what keeps
/// the rows below from restating one figure several times and disagreeing about it;
/// where the catalog publishes a build for more than one engine release, the figure is
/// the same for each, because it is the same archive.
const LOCKBOX_1_4_4_BYTES: i64 = 9_612_488;

/// [`LOCKBOX_1_4_4_BYTES`]'s successor build.
const LOCKBOX_1_4_5_BYTES: i64 = 9_655_301;

/// The build the 2.17 line's first published revision carries.
const LOCKBOX_1_5_4_BYTES: i64 = 9_741_260;

/// The build published for both the 2.15 and the 2.17 line.
const LOCKBOX_1_5_7_BYTES: i64 = 9_793_794;

/// The build the 1.5 line ends on, published for both of those releases.
const LOCKBOX_1_5_8_BYTES: i64 = 9_797_125;

/// The first build of the 1.7 line.
const LOCKBOX_1_7_2_BYTES: i64 = 9_912_470;

/// The 1.7 line's current build, published for every release the vendor ships it for.
const LOCKBOX_1_7_3_BYTES: i64 = 9_938_215;

/// The plugins this service vends, in name order.
///
/// Each row is a plugin a client cannot get any other way: licensed third-party
/// software the service publishes as a package so a domain can take it. The members
/// every row projects are `PackageDetails`'s and `PluginProperties`'s own:
///
/// ```text
/// smithy_query(query="shape",shape="PackageDetails,PluginProperties",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
/// ```
pub const PUBLISHED_PACKAGES: &[PublishedPackage] = &[
    PublishedPackage {
        name: "babel-street-match",
        description: BABEL_STREET_MATCH_DESCRIPTION,
        class_name: "com.basistech.rni.os.plugin.RNIPlugin",
        publisher: PACKAGE_PUBLISHER_BABEL_STREET,
        license_filepath: Some("bt_root/rlp/rlp/licenses/rlp-license.xml"),
        configuration_requirement: REQUIREMENT_LEVEL_OPTIONAL,
        builds: &[
            PublishedBuild {
                engine_version: "OpenSearch_2.15",
                description: BABEL_STREET_MATCH_DESCRIPTION,
                package_id: "pkg-acbe998852af2a5ae67eb9af88299f69d9222282",
                versions: &[
                    PublishedVersion {
                        published_at: 1_731_525_265_891,
                        plugin_version: "2.15.0.1",
                        uncompressed_size_in_bytes: 7_961_402_118,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_739_981_499_476,
                        plugin_version: "2.15.0.2",
                        uncompressed_size_in_bytes: 7_998_155_304,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_786_025_759_502,
                        plugin_version: "2.15.0.3",
                        uncompressed_size_in_bytes: 8_041_662_930,
                        commit_message: None,
                    },
                ],
            },
            PublishedBuild {
                engine_version: "OpenSearch_2.17",
                description: BABEL_STREET_MATCH_DESCRIPTION,
                package_id: "pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673",
                versions: &[
                    PublishedVersion {
                        published_at: 1_745_506_273_179,
                        plugin_version: "2.17.0.1",
                        uncompressed_size_in_bytes: 8_099_290_254,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_753_272_650_518,
                        plugin_version: "2.17.0.1",
                        uncompressed_size_in_bytes: 8_099_290_254,
                        commit_message: None,
                    },
                ],
            },
            PublishedBuild {
                engine_version: "OpenSearch_2.19",
                description: BABEL_STREET_MATCH_DESCRIPTION,
                package_id: "pkg-5b5c525545bcdf69b2f42299a6734c6bb940801f",
                versions: &[PublishedVersion {
                    published_at: 1_784_891_705_548,
                    plugin_version: "2.19.0.5",
                    uncompressed_size_in_bytes: 8_204_697_802,
                    commit_message: None,
                }],
            },
        ],
    },
    PublishedPackage {
        name: "titaniam-lockbox",
        // The one line this vendor publishes as its plugin's description, carried as it
        // publishes it: a vendor states its own text, so what the catalog serves for
        // `PluginProperties$Description` is that line and not a longer account of the
        // software written here.
        description: "Use Encrypted FS provided by titaniam",
        class_name: "com.titaniamlabs.os.LockboxPlugin",
        publisher: PACKAGE_PUBLISHER_PORTAL26,
        // The licence this plugin reads, at the relative path the vendor publishes it
        // at — inside the plugin's own configuration directory, which is where a
        // configuration file a plugin reads is placed.
        license_filepath: Some("config/license.json"),
        configuration_requirement: REQUIREMENT_LEVEL_REQUIRED,
        // This vendor describes each PACKAGE by the plugin version it carries and the
        // engine release it targets, so each build below publishes its own description
        // and no two of them share one.
        builds: &[
            PublishedBuild {
                // The release this package is built for is the one its published
                // description names, so the two cannot disagree about which engine a
                // client would install it on.
                engine_version: "OpenSearch_2.15",
                description: "Updated version 1.5.8 of Opensearch 2.15 plugin",
                package_id: "pkg-68d12e77b00ef8112efef0da958e9ae1893578b8",
                versions: &[
                    PublishedVersion {
                        published_at: 1_730_976_856_148,
                        plugin_version: "1.4.4_6",
                        uncompressed_size_in_bytes: LOCKBOX_1_4_4_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_733_926_466_924,
                        plugin_version: "1.4.5_7",
                        uncompressed_size_in_bytes: LOCKBOX_1_4_5_BYTES,
                        commit_message: Some(
                            "Version 1.4.5 of the plugin deprecates the index.codec setting",
                        ),
                    },
                    PublishedVersion {
                        published_at: 1_744_287_437_187,
                        plugin_version: "1.5.7_26",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_7_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_746_783_209_179,
                        plugin_version: "1.5.8_28",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_8_BYTES,
                        commit_message: None,
                    },
                ],
            },
            PublishedBuild {
                engine_version: "OpenSearch_2.17",
                description: "Updated version 1.5.8 of Opensearch 2.17 plugin",
                package_id: "pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1",
                versions: &[
                    PublishedVersion {
                        published_at: 1_738_753_322_693,
                        plugin_version: "1.5.4_17",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_4_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_744_292_369_130,
                        plugin_version: "1.5.7_26",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_7_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_746_689_964_889,
                        plugin_version: "1.5.8_28",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_8_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_746_770_652_489,
                        plugin_version: "1.5.8_28",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_8_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_746_770_953_205,
                        plugin_version: "1.5.8_28",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_8_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_746_784_732_147,
                        plugin_version: "1.5.8_28",
                        uncompressed_size_in_bytes: LOCKBOX_1_5_8_BYTES,
                        commit_message: None,
                    },
                ],
            },
            PublishedBuild {
                engine_version: "OpenSearch_3.1",
                description: "Lockbox plugin for OpenSearch 3.1 - version 1.7.3",
                package_id: "pkg-a01c882a3242235db350b07818ec320274ddfbc3",
                versions: &[
                    PublishedVersion {
                        published_at: 1_778_821_798_562,
                        plugin_version: "1.7.2_31",
                        uncompressed_size_in_bytes: LOCKBOX_1_7_2_BYTES,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_783_419_918_484,
                        plugin_version: "1.7.3_33",
                        uncompressed_size_in_bytes: LOCKBOX_1_7_3_BYTES,
                        commit_message: None,
                    },
                ],
            },
            PublishedBuild {
                engine_version: "OpenSearch_3.5",
                description: "Lockbox plugin for OpenSearch 3.5 - version 1.7.3",
                package_id: "pkg-c398fefbe2018664c001542a144313034e080414",
                versions: &[PublishedVersion {
                    published_at: 1_786_205_142_307,
                    plugin_version: "1.7.3_33",
                    uncompressed_size_in_bytes: LOCKBOX_1_7_3_BYTES,
                    commit_message: None,
                }],
            },
        ],
    },
];

/// The id the catalog publishes the package of one plugin and one engine release under,
/// and `None` for a pair the catalog publishes no package of.
///
/// Read off the build's own [`PublishedBuild::package_id`] rather than computed, so one
/// id resolves one build wherever it is read: `PackageID` is "the unique identifier of
/// the package", and for a package the SERVICE publishes that identity is published
/// with the build, the same in every account and Region, which is what lets a client
/// hold the id of a managed plugin and resolve it later. A package the ACCOUNT creates
/// belongs to the other population and is minted when the create writes its record
/// ([`account_package_id`]).
pub fn published_package_id(name: &str, engine_version: &str) -> Option<&'static str> {
    PUBLISHED_PACKAGES
        .iter()
        .find(|published| published.name == name)?
        .build_for(engine_version)
        .map(|build| build.package_id)
}

impl PublishedPackage {
    /// The build of this plugin the catalog publishes for `engine_version`, and `None`
    /// for a release it publishes no build of it for.
    ///
    /// Resolved by the release the build STATES rather than by a span, so a release is
    /// published a package of this plugin exactly when the catalog states a build of it.
    pub fn build_for(&self, engine_version: &str) -> Option<&'static PublishedBuild> {
        self.builds
            .iter()
            .find(|build| build.engine_version == engine_version)
    }

    /// The engine releases the service publishes this plugin for, OLDEST FIRST.
    ///
    /// A ZIP plugin is built against ONE release, so one plugin is as many packages as
    /// there are builds of it the catalog states ([`Self::builds`]), ordered by
    /// [`upgrade_rank`] rather than by how the rows were written, so the order is a
    /// property of the releases themselves.
    pub fn releases(&self) -> Vec<&'static str> {
        let mut releases: Vec<&'static str> = self
            .builds
            .iter()
            .map(|build| build.engine_version)
            .collect();
        releases.sort_by_key(|release| upgrade_rank(release));
        releases
    }

    /// The configuration this plugin's packages are published with.
    ///
    /// A plugin that carries a license file of its own cannot be used without it, so
    /// the license is `REQUIRED` exactly where there is a license path to report; one
    /// without needs none.
    fn configuration(&self) -> PackageConfiguration {
        PackageConfiguration {
            license_requirement: match self.license_filepath {
                Some(_) => REQUIREMENT_LEVEL_REQUIRED.to_string(),
                None => REQUIREMENT_LEVEL_NONE.to_string(),
            },
            license_filepath: self.license_filepath.map(str::to_string),
            configuration_requirement: self.configuration_requirement.to_string(),
            requires_restart_for_configuration_update: Some(PLUGIN_REQUIRES_RESTART),
        }
    }

    /// `Version` is the PLUGIN's version and `UncompressedSizeInBytes` the size of the
    /// archive it came in, so both are read off the REVISION rather than off the plugin:
    /// a build's later revision carries whatever the vendor published it with.
    fn plugin_properties(&self, version: &PublishedVersion) -> PluginProperties {
        PluginProperties {
            name: Some(self.name.to_string()),
            description: Some(self.description.to_string()),
            version: Some(version.plugin_version.to_string()),
            class_name: Some(self.class_name.to_string()),
            uncompressed_size_in_bytes: Some(version.uncompressed_size_in_bytes),
        }
    }

    /// This plugin's package for `engine_version` as the [`Package`] every package
    /// operation answers from, or `None` for a release the catalog does not publish it
    /// for.
    ///
    /// Every value a read of one reports comes from the build the catalog states for
    /// that release — its id and each of its content versions — so two reads of one
    /// published package agree and a read of it writes nothing.
    ///
    /// Each version carries the plugin the REVISION holds rather than one set of
    /// properties shared by the whole build, so a client sizing an archive or pinning a
    /// plugin version off the history reads that revision's own; the properties the
    /// package itself reports (`AvailablePluginProperties`) are the AVAILABLE version's,
    /// which is the newest revision \u2014 the one an association would put on a domain.
    ///
    /// The content of a published package is held by the service, not in a caller's
    /// bucket, so it names no Amazon S3 source and carries no imported content; it is
    /// published already in place, so no status move is owed it and the status every
    /// read reports is [`PACKAGE_STATUS_AVAILABLE`].
    pub fn record(&self, engine_version: &str) -> Option<Package> {
        let build = self.build_for(engine_version)?;
        let configuration = self.configuration();
        let versions: Vec<PackageVersionRecord> = build
            .versions
            .iter()
            .enumerate()
            .map(|(index, version)| PackageVersionRecord {
                version: FIRST_PACKAGE_VERSION
                    .saturating_add(u32::try_from(index).unwrap_or(u32::MAX)),
                // "A message associated with the package version": the note the vendor
                // published this revision with, and none where it published none.
                commit_message: version.commit_message.map(str::to_string),
                created_at: version.published_at(),
                configuration: Some(configuration.clone()),
                plugin_properties: Some(self.plugin_properties(version)),
                // A ZIP plugin package carries a plugin archive, not the dictionary
                // text an index's analysis chain reads, so there is no content to
                // mount for one.
                content: None,
            })
            .collect();
        let created_at = versions.first()?.created_at;
        let updated_at = versions
            .last()
            .map_or(created_at, |latest| latest.created_at);
        let plugin_properties = versions
            .last()
            .and_then(|latest| latest.plugin_properties.clone());
        Some(Package {
            package_id: build.package_id.to_string(),
            package_name: self.name.to_string(),
            package_type: PACKAGE_TYPE_ZIP_PLUGIN.to_string(),
            // The description the catalog publishes with THIS package, not the
            // plugin's own text: the two are different members of different shapes
            // ([`PublishedBuild::description`]).
            description: Some(build.description.to_string()),
            source: PackageSource::default(),
            status: PACKAGE_STATUS_AVAILABLE.to_string(),
            owed: None,
            available_version: versions.last().map(|latest| latest.version),
            versions,
            engine_version: Some(engine_version.to_string()),
            configuration: Some(configuration),
            plugin_properties,
            // "Package Vending Options" and "Encryption options for a package" are a
            // package OWNER's settings, which the service publishes none of for its
            // own packages.
            vending_options: None,
            encryption_options: None,
            // "A list of users who are allowed to view and associate the package. This
            // field is only visible to the owner of a package": the account owns no
            // published package, so there is no scope of one to report.
            allow_listed_users: Vec::new(),
            owner: self.publisher.to_string(),
            created_at,
            updated_at,
        })
    }
}

/// The published catalog as package records, derived ONCE and held for the life of the
/// process.
///
/// The rows are immutable reference data, so the records they project are the same on
/// every call: deriving them once is what keeps a package read — which resolves an id
/// against the whole catalog — from re-projecting every row per request, exactly
/// as the published instance-type order is derived once for the offering catalog.
///
/// In the order the CATALOG publishes its packages: the plugins by name, and each
/// plugin's packages NEWEST RELEASE FIRST. A client reads a catalog of software from the
/// top for the build to install, so the newest build of a plugin leads its packages and
/// is what a first page — or a `MaxResults` smaller than the catalog — reports; that is
/// also the package whose `EngineVersion` is the plugin's own latest release. The order
/// is a property of what the rows ARE rather than of how they were written, so it is
/// stable across reads and across processes, which is what lets a pagination token name
/// a place in it.
fn published_catalog() -> &'static [Package] {
    static CATALOG: ::std::sync::OnceLock<Vec<Package>> = ::std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut plugins: Vec<&PublishedPackage> = PUBLISHED_PACKAGES.iter().collect();
        plugins.sort_by_key(|plugin| plugin.name);
        plugins
            .into_iter()
            .flat_map(|published| {
                published
                    .releases()
                    .into_iter()
                    .rev()
                    .filter_map(|engine_version| published.record(engine_version))
                    .collect::<Vec<Package>>()
            })
            .collect()
    })
}

/// The whole published catalog as package records, in the order the catalog publishes
/// them.
pub fn published_packages() -> Vec<Package> {
    published_catalog().to_vec()
}

/// The published package carrying `package_id`, if the catalog publishes one.
pub fn published_package(package_id: &str) -> Option<Package> {
    published_catalog()
        .iter()
        .find(|published| published.package_id == package_id)
        .cloned()
}

/// Whether the catalog publishes a well-formed set of builds: every build names a
/// release the service offers at all ([`offers_engine_version`]) — a package built
/// against a release nothing runs could be associated with no domain — and publishes a
/// description of its own; no plugin states
/// two builds for one release, each build publishes at least its first content version,
/// every version it publishes states a plugin version and a positive unpacked size —
/// which is what every read of that version reports — and its instants increase with
/// the version, so a history read newest first is read newest first by instant too;
/// every stated `PackageID` has the form a published id carries
/// ([`published_id_is_well_formed`]), and no two builds of the catalog share one, since
/// an id is what a read resolves ONE package by. Held by this service's package-catalog
/// suite.
pub fn catalog_publishes_published_releases() -> bool {
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    PUBLISHED_PACKAGES.iter().all(|published| {
        let releases = published.releases();
        !releases.is_empty()
            && releases.len() == published.builds.len()
            && releases
                .windows(2)
                .all(|pair| upgrade_rank(pair[0]) < upgrade_rank(pair[1]))
            && published.builds.iter().all(|build| {
                offers_engine_version(build.engine_version)
                    && !build.description.is_empty()
                    && !build.versions.is_empty()
                    && build.versions.iter().all(|version| {
                        !version.plugin_version.is_empty()
                            && version.uncompressed_size_in_bytes > 0
                    })
                    && build
                        .versions
                        .windows(2)
                        .all(|pair| pair[0].published_at < pair[1].published_at)
                    && published_id_is_well_formed(build.package_id)
                    && ids.insert(build.package_id)
            })
    })
}

/// Whether `package_id` has the form a published package's id carries: the `pkg-`
/// prefix `PackageID`'s own pattern admits over [`PACKAGE_ID_DIGEST_DIGITS`] lowercase
/// hexadecimal digits, the width every `pkg-` id this API answers with carries. A
/// stated id is data rather than a value this code builds, so the table cannot publish
/// one a client would read as malformed.
fn published_id_is_well_formed(package_id: &str) -> bool {
    package_id
        .strip_prefix("pkg-")
        .is_some_and(|digits| {
            digits.len() == PACKAGE_ID_DIGEST_DIGITS
                && digits
                    .chars()
                    .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugin whose builds are written HERE rather than read off the published
    /// table, so the rule is exercised on rows the catalog does not publish: three
    /// releases, version counts of one, two and three, publication instants that
    /// do NOT increase with the release — which the catalog's data is free to do,
    /// since when a vendor shipped a build is the vendor's business — a revision that
    /// re-packages the plugin version before it, and sizes that both grow and shrink
    /// from one revision to the next.
    const ROWS: PublishedPackage = PublishedPackage {
        name: "test-only-plugin",
        description: "A plugin this test states, to drive the rule on builds the catalog \
                      does not publish.",
        class_name: "com.example.TestPlugin",
        publisher: "Example Vendor Ltd",
        license_filepath: Some("licenses/example.xml"),
        configuration_requirement: REQUIREMENT_LEVEL_OPTIONAL,
        builds: &[
            PublishedBuild {
                engine_version: "OpenSearch_2.17",
                description: "the description this build is published with",
                package_id: "pkg-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                versions: &[PublishedVersion {
                    published_at: 1_600_000_000_001,
                    plugin_version: "2.17.0.7",
                    uncompressed_size_in_bytes: 1_024,
                    commit_message: None,
                }],
            },
            PublishedBuild {
                engine_version: "Elasticsearch_7.10",
                description: "a second build's own description, which is not the first's",
                package_id: "pkg-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                versions: &[
                    PublishedVersion {
                        published_at: 1_700_000_000_002,
                        plugin_version: "7.10.0.7",
                        uncompressed_size_in_bytes: 4_096,
                        commit_message: Some("the note the vendor published this one with"),
                    },
                    PublishedVersion {
                        published_at: 1_700_000_000_500,
                        plugin_version: "7.10.0.7",
                        uncompressed_size_in_bytes: 2_048,
                        commit_message: None,
                    },
                ],
            },
            PublishedBuild {
                engine_version: "OpenSearch_2.11",
                description: "a third build's own description",
                package_id: "pkg-cccccccccccccccccccccccccccccccccccccccc",
                versions: &[
                    PublishedVersion {
                        published_at: 1_500_000_000_999,
                        plugin_version: "1.0.3_4",
                        uncompressed_size_in_bytes: 512,
                        commit_message: None,
                    },
                    PublishedVersion {
                        published_at: 1_550_000_000_000,
                        plugin_version: "1.1.0_9",
                        uncompressed_size_in_bytes: 8_192,
                        commit_message: Some("the second revision's own note"),
                    },
                    PublishedVersion {
                        published_at: 1_560_000_000_250,
                        plugin_version: "1.1.1_11",
                        uncompressed_size_in_bytes: 6_144,
                        commit_message: None,
                    },
                ],
            },
        ],
    };

    /// RULE: a build's record carries the id and the publication instants the row
    /// STATES for it, whatever the plugin, the release or the number of versions, and
    /// a release the row states no build for is published no package at all.
    #[test]
    fn a_published_record_reports_the_id_and_instants_its_build_states() {
        for build in ROWS.builds {
            let case = build.engine_version;
            let record = ROWS
                .record(build.engine_version)
                .unwrap_or_else(|| panic!("case {case}: the row states a build for that release"));

            assert_eq!(
                record.package_id, build.package_id,
                "case {case}: expected the id the build states, got {}",
                record.package_id
            );
            assert_eq!(
                record.versions.len(),
                build.versions.len(),
                "case {case}: expected one version per published revision, got {:?}",
                record.versions
            );
            for (position, (version, published)) in record
                .versions
                .iter()
                .zip(build.versions.iter())
                .enumerate()
            {
                let expected =
                    SystemTime::UNIX_EPOCH + Duration::from_millis(published.published_at);
                assert_eq!(
                    version.created_at, expected,
                    "case {case}: version {position} must carry the instant the row states"
                );
                assert_eq!(
                    version.version,
                    FIRST_PACKAGE_VERSION + u32::try_from(position).unwrap_or_default(),
                    "case {case}: the versions are numbered from the first one"
                );
            }
            assert_eq!(
                record.created_at,
                SystemTime::UNIX_EPOCH + Duration::from_millis(build.versions[0].published_at),
                "case {case}: the package was created when its first version was published"
            );
            let newest = build.versions[build.versions.len() - 1].published_at;
            assert_eq!(
                record.updated_at,
                SystemTime::UNIX_EPOCH + Duration::from_millis(newest),
                "case {case}: the package last changed when its newest version was published"
            );
            assert_eq!(
                record.available_version,
                Some(build.revisions()),
                "case {case}: the newest published version is the available one"
            );
        }

        // A release the row states no build for: the service offers it, the plugin's
        // own span covers it, and the catalog still publishes no package of it.
        for release in ["OpenSearch_2.13", "OpenSearch_3.7", "Elasticsearch_6.8"] {
            assert!(
                ROWS.record(release).is_none(),
                "case {release}: a release the row states no build for publishes no package"
            );
            assert!(
                !ROWS.releases().contains(&release),
                "case {release}: it is no release the plugin is published for either"
            );
        }
    }

    /// RULE: the plugin a read reports for one version of a package is THAT version's —
    /// its own `Version`, its own `UncompressedSizeInBytes` and its own release note —
    /// and the properties the package itself reports as available are the newest
    /// version's, because that is the version an association would put on a domain.
    ///
    /// Driven over every build of [`ROWS`] (revision counts of one, two and three, a
    /// revision that repeats the plugin version before it, and sizes that both grow and
    /// shrink) and over every build the catalog really publishes, so the rule is held on
    /// rows this test states and on the published ones alike.
    #[test]
    fn every_version_reports_the_plugin_that_revision_carries() {
        let rows = ::std::iter::once(&ROWS).chain(PUBLISHED_PACKAGES.iter());
        for row in rows {
            for build in row.builds {
                let case = format!("{} for {}", row.name, build.engine_version);
                let record = row
                    .record(build.engine_version)
                    .unwrap_or_else(|| panic!("case {case}: the row states a build here"));

                for (position, (version, published)) in record
                    .versions
                    .iter()
                    .zip(build.versions.iter())
                    .enumerate()
                {
                    let properties = version
                        .plugin_properties
                        .as_ref()
                        .unwrap_or_else(|| panic!("case {case}: version {position} has a plugin"));
                    assert_eq!(
                        properties.version.as_deref(),
                        Some(published.plugin_version),
                        "case {case}: version {position} expected the plugin version the \
                         revision states, got {:?}",
                        properties.version
                    );
                    assert_eq!(
                        properties.uncompressed_size_in_bytes,
                        Some(published.uncompressed_size_in_bytes),
                        "case {case}: version {position} expected the unpacked size the \
                         revision states, got {:?}",
                        properties.uncompressed_size_in_bytes
                    );
                    assert_eq!(
                        version.commit_message.as_deref(),
                        published.commit_message,
                        "case {case}: version {position} expected the note the revision was \
                         published with, got {:?}",
                        version.commit_message
                    );
                }

                let newest = build.versions[build.versions.len() - 1];
                assert_eq!(
                    record
                        .plugin_properties
                        .as_ref()
                        .and_then(|properties| properties.version.clone())
                        .as_deref(),
                    Some(newest.plugin_version),
                    "case {case}: expected the available plugin to be the newest revision's, \
                     got {:?}",
                    record.plugin_properties
                );
                assert_eq!(
                    record
                        .plugin_properties
                        .as_ref()
                        .and_then(|properties| properties.uncompressed_size_in_bytes),
                    Some(newest.uncompressed_size_in_bytes),
                    "case {case}: expected the available size to be the newest revision's, got \
                     {:?}",
                    record.plugin_properties
                );
            }
        }
    }

    /// RULE: the description a package record reports is the one ITS BUILD publishes,
    /// never the plugin's own text, and two packages of one plugin carry the
    /// description each of them states.
    ///
    /// Driven over every build of [`ROWS`] (three builds, each with a description of its
    /// own, none of them the plugin's) and over every build the catalog really
    /// publishes, so the rule holds on rows this test states and on the published ones
    /// alike.
    #[test]
    fn a_package_is_described_by_the_description_its_build_publishes() {
        let rows = ::std::iter::once(&ROWS).chain(PUBLISHED_PACKAGES.iter());
        for row in rows {
            for build in row.builds {
                let case = format!("{} for {}", row.name, build.engine_version);
                let record = row
                    .record(build.engine_version)
                    .unwrap_or_else(|| panic!("case {case}: the row states a build here"));

                assert_eq!(
                    record.description.as_deref(),
                    Some(build.description),
                    "case {case}: expected the description the build publishes, got {:?}",
                    record.description
                );
                // The plugin's own text is reported for the plugin, which is a
                // different member: a build that publishes another description must
                // not have it served as the package's.
                for version in &record.versions {
                    assert_eq!(
                        version
                            .plugin_properties
                            .as_ref()
                            .and_then(|properties| properties.description.clone())
                            .as_deref(),
                        Some(row.description),
                        "case {case}: expected the plugin's own description on every version"
                    );
                }
            }
        }

        // The rows the test states describe each package differently, so the equality
        // above is not two copies of one text agreeing with itself.
        let descriptions: BTreeSet<&str> =
            ROWS.builds.iter().map(|build| build.description).collect();
        assert_eq!(
            descriptions.len(),
            ROWS.builds.len(),
            "the stated rows must describe each of their packages differently, got \
             {descriptions:?}"
        );
        assert!(
            !descriptions.contains(ROWS.description),
            "no stated build may publish the plugin's own description, got {descriptions:?}"
        );
    }

    /// RULE: a plugin's releases are reported oldest first by upgrade rank, whatever
    /// order its builds were written in.
    #[test]
    fn the_releases_of_a_plugin_are_ordered_by_upgrade_rank() {
        assert_eq!(
            ROWS.releases(),
            vec!["Elasticsearch_7.10", "OpenSearch_2.11", "OpenSearch_2.17"],
            "expected the stated releases in upgrade order, got {:?}",
            ROWS.releases()
        );
    }

    /// RULE: an id the catalog states has the published form — the rows the table
    /// publishes are checked by [`catalog_publishes_published_releases`], and the
    /// check itself refuses every other shape.
    #[test]
    fn only_a_published_id_shape_is_well_formed() {
        // (case, the value, whether the published form admits it)
        let rows: [(&str, &str, bool); 6] = [
            (
                "the published form",
                "pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673",
                true,
            ),
            ("a digit short", "pkg-10b3c5c4ab016794431c100a4963d8d1e07e367", false),
            (
                "a digit too many",
                "pkg-10b3c5c4ab016794431c100a4963d8d1e07e36733",
                false,
            ),
            (
                "upper-case digits",
                "pkg-10B3C5C4AB016794431C100A4963D8D1E07E3673",
                false,
            ),
            (
                "a digit outside hexadecimal",
                "pkg-10b3c5c4ab016794431c100a4963d8d1e07e367z",
                false,
            ),
            ("the form an account's own package carries", "F123456789", false),
        ];

        for (case, value, admitted) in rows {
            assert_eq!(
                published_id_is_well_formed(value),
                admitted,
                "case {case}: unexpected verdict for {value}"
            );
        }
    }
}
