// SPDX-License-Identifier: CC0-1.0

//! The published blueprint catalog: the operating systems and applications an
//! instance can be created from, and the rules a request's blueprint is resolved
//! against.

use super::*;

/// The default user name for connecting to an instance of each blueprint family,
/// from the Lightsail user guide's "Connecting to your instance" tables: the
/// operating-system blueprints connect as `ec2-user` except Debian (`admin`) and
/// Ubuntu (`ubuntu`), Windows connects as `Administrator`, and every
/// Bitnami-packaged application blueprint connects as `bitnami`.
///
/// Matching is by longest id prefix. A blueprint family that is not listed
/// reports NO `username`: the member is optional, and guessing one would be worse
/// than saying nothing.
pub(super) const BLUEPRINT_USERNAMES: &[(&str, &str)] = &[
    ("almalinux", "ec2-user"),
    ("amazon_linux", "ec2-user"),
    ("centos", "ec2-user"),
    ("debian", "admin"),
    ("freebsd", "ec2-user"),
    ("ubuntu", "ubuntu"),
    ("windows", "Administrator"),
    ("django", "bitnami"),
    ("drupal", "bitnami"),
    ("ghost", "bitnami"),
    ("gitlab", "bitnami"),
    ("joomla", "bitnami"),
    ("lamp", "bitnami"),
    ("magento", "bitnami"),
    ("mean", "bitnami"),
    ("nginx", "bitnami"),
    ("nodejs", "bitnami"),
    ("prestashop", "bitnami"),
    ("redmine", "bitnami"),
    ("wordpress", "bitnami"),
];

/// The user name an instance of `blueprint_id` connects as, or `None` when the
/// blueprint is not one of the families in [`BLUEPRINT_USERNAMES`].
pub fn blueprint_username(blueprint_id: &str) -> Option<&'static str> {
    BLUEPRINT_USERNAMES
        .iter()
        .filter(|(prefix, _)| blueprint_id.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(_, username)| *username)
}

/// The friendly name of the blueprint `blueprint_id`, as `Instance$blueprintName`
/// reports it for an instance created from it: the name the catalog publishes for
/// the image ([`BlueprintSpec::name`]) when this service publishes it, and the
/// id's words title-cased ([`blueprint_name`]) for a blueprint the catalog does
/// not hold — one name per blueprint, wherever it is reported.
pub fn blueprint_display_name(blueprint_id: &str) -> String {
    blueprint_spec(blueprint_id)
        .map(|spec| spec.name())
        .unwrap_or_else(|| blueprint_name(blueprint_id))
}

/// Whether `blueprint_id` is a Windows blueprint. Every Lightsail Windows
/// blueprint id begins `windows_` (`windows_server_2022`); every other blueprint
/// is a Linux/Unix one.
pub fn blueprint_is_windows(blueprint_id: &str) -> bool {
    blueprint_id.starts_with("windows")
}

/// The friendly blueprint name, rendered from the blueprint id by title-casing
/// its underscore-separated words.
///
/// That is the derivation the modelled `Instance$blueprintName` documentation
/// shows: blueprint id `amazon_linux_2023` is reported as `Amazon Linux 2023`.
pub fn blueprint_name(blueprint_id: &str) -> String {
    blueprint_id
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One entry of the instance blueprint catalog: a virtual private server image
/// an instance can be created from.
///
/// This is a PUBLISHED catalog, not per-account state — every account sees the
/// same entries — which is why it is a `const` table rather than a field on the
/// store, exactly like the bundle and Region catalogs above.
#[derive(Debug, Clone, Copy)]
pub struct BlueprintSpec {
    /// `Blueprint$blueprintId`: the id a `CreateInstances` request names
    /// (`amazon_linux_2023`, `wordpress`).
    pub blueprint_id: &'static str,
    /// `Blueprint$name` where the catalog's own name for the image is the name of
    /// the PRODUCT it installs rather than the words of its id (`SQL Server 2022
    /// Express` for `windows_server_2022_sql_2022_express`), and `None` where the
    /// catalog's name is the id's words title-cased — the derivation
    /// `Instance$blueprintName` reports ([`blueprint_name`]).
    pub published_name: Option<&'static str>,
    /// `Blueprint$minPower` where the catalog publishes a floor of this image's
    /// own — larger OR smaller than the floor of its platform and kind — and
    /// `None` where that class floor is the image's own
    /// ([`BlueprintSpec::min_power`]).
    ///
    /// The minimum is the image's own requirement, which is why the catalog
    /// publishes it per entry: an application image that installs a database
    /// engine beside the operating system does not run on the plans the bare
    /// operating system runs on.
    pub published_min_power: Option<i32>,
    /// `Blueprint$group` — "The group name of the blueprint (`amazon-linux`)".
    ///
    /// The group is PUBLISHED per entry rather than derived from the id: the
    /// catalog groups an image family under the name the service gives that
    /// family, which is not always the id's own words — the recorded
    /// `windows_server_2025` entry is grouped `windows_2025`, where its family
    /// carries the release and drops the `server` word.
    pub group: &'static str,
    /// `Blueprint$type`, one of the modelled `BlueprintType` enum's two values
    /// (`smithy_query(query="shape",shape="BlueprintType")`): `os` for an
    /// operating-system image, `app` for an application stack.
    pub blueprint_type: &'static str,
    /// `Blueprint$isActive`. From that member's own documentation: "Inactive
    /// blueprints are listed to support customers with existing instances but
    /// are not necessarily available for launch of new instances" — and
    /// `CreateInstances$blueprintId` says "Use active blueprints when creating
    /// new instances", so only an active entry can be created from.
    ///
    /// A RELEASE PAST ITS UPSTREAM MAINTENANCE is published inactive: it is not
    /// available for the launch of a new instance, which is what the member
    /// states, and `GetBlueprints$includeInactive` — "whether to include
    /// inactive (unavailable) blueprints in the response" — is then what it
    /// takes to see it, so a retired release occupies no position in the answer
    /// a request that does not ask for the inactive entries gets.
    ///
    /// The MILESTONE is the end of the period the release's vendor maintains it
    /// with security updates for all users, its long-term support period
    /// included and a paid extended-support subscription excluded: that is when
    /// the image stops being one a new instance should be launched from, while
    /// an instance already running it still resolves its entry. Where a
    /// recorded answer reports a row's `isActive`, that answer is what the row
    /// carries.
    pub is_active: bool,
    /// `Blueprint$description` — "The description of the blueprint": the catalog
    /// text this service publishes for the image, carried PER ENTRY.
    ///
    /// It is the image's own catalog prose — what the image is and what it is
    /// for — not a sentence derived from the entry's id, name or `type`: those
    /// say nothing a caller could not already read off the other members, while
    /// a client that renders this text to a user is showing it in place of the
    /// catalog's.
    ///
    /// The column carries AWS's OWN catalog copy for the image wherever this
    /// catalog knows it — the Amazon Linux images' paragraphs, and the Windows
    /// releases' — and carries it WHOLE: AWS's paragraph with a clause of it
    /// dropped is no longer the catalog's text, so a recorded paragraph is
    /// reproduced sentence for sentence. The copy is the ENTRY's, never a
    /// neighbour's with the release word swapped: two releases of one family are
    /// described by whatever each one's own listing publishes, which a recorded
    /// answer reports as the same paragraph for some of them and as that
    /// listing's own copy for others. Where AWS's copy is not known this
    /// catalog's own prose about that image stands, since AWS publishes no
    /// machine-readable index of these paragraphs. What the column owes is the
    /// published prose about THAT image, which is what is asserted of it.
    pub description: &'static str,
    /// `Blueprint$version` — "The version number of the operating system,
    /// application, or stack (`2016.03.0`)" — of THIS image.
    ///
    /// Carried PER ENTRY, because that is what the member names: the release of
    /// the software the image installs. It is not one figure shared by the
    /// listing — two entries of one listing differ wherever the software they
    /// install does, which is why an image of an operating-system release reports
    /// that release while an image rebuilt on a schedule reports its build.
    ///
    /// Which string an entry carries is what the catalog publishes for it: an
    /// operating system whose release the catalog names carries that release
    /// (`24.04`, `12`), an Amazon Linux image carries the release string Amazon
    /// Linux publishes for it (`2023.<minor>.<build>.<revision>`), an
    /// application stack carries the release of the APPLICATION it installs
    /// wherever the catalog publishes that release — a recorded answer reports
    /// the WordPress image at the WordPress release and the agent image at the
    /// agent's — and an image the catalog publishes by BUILD DATE carries that
    /// date ([`WINDOWS_IMAGE_BUILD_VERSION`]), which a recorded answer reports
    /// for the Windows family.
    ///
    /// A row whose own published release is named by no recording this crate can
    /// read carries the build its image set is published at
    /// ([`APPLICATION_STACK_IMAGE_BUILD_VERSION`]) rather than a release written
    /// from guesswork: a made-up release is as much the
    /// emulator's own content as a made-up paragraph, so it waits for a
    /// recording that reports it (see [`BLUEPRINTS`]).
    pub version: &'static str,
    /// The page AWS publishes about this image, as a PATH under
    /// [`AWS_PRODUCT_PAGE_URL_PREFIX`] — what [`BlueprintSpec::product_url`]
    /// builds `Blueprint$productUrl` from — or empty where the catalog publishes
    /// no page for the entry and the member is reported absent.
    ///
    /// `Blueprint$productUrl` is "The product URL to learn more about the image
    /// or blueprint", and the page is one AWS serves rather than the page the
    /// image's upstream vendor keeps: what the link has to describe is the image
    /// as it is offered HERE, including the terms the next member names. Which
    /// AWS page that is depends on the image: one offered through an AWS
    /// Marketplace listing links that listing ([`MARKETPLACE_PRODUCT_VIEW_PATH`],
    /// at the `prodview-<id>` product view or the `<product-code>` a recorded
    /// answer reports for an older listing), while an image AWS publishes a
    /// product page of its own for — its own operating systems — links that page.
    ///
    /// The HOST and the path are the published ones, and the path is the ENTRY's
    /// own: the page a recorded answer reports for that image, whichever form it
    /// takes — a `prodview-<id>` product view, the `<product-code>` an older
    /// listing is published under, or a page of the AWS product site. It is never
    /// another PRODUCT's listing and never one shaped like a listing id to fill the
    /// column: a well-formed link to another product's listing sends a caller to
    /// the wrong product and the wrong agreement, which an absent optional member
    /// does not. Two entries carry one path only where the catalog publishes one
    /// page for both — a recorded answer reports the images this service publishes
    /// itself under the same page of the AWS product site — since the page is
    /// published for the image set a row belongs to.
    ///
    /// A row whose published page this catalog does not hold carries NO path
    /// ([`BLUEPRINT_PAGE_NOT_PUBLISHED`]), and the optional member is reported
    /// absent: every path in this column is a published one.
    pub product_page: &'static str,
    /// Where AWS publishes the end-user licence agreement for this image, which
    /// [`BlueprintSpec::license_url`] builds `Blueprint$licenseUrl` from.
    ///
    /// `Blueprint$licenseUrl` is "The end-user license agreement URL for the
    /// image or blueprint". The agreement is the one accepted by launching the
    /// image HERE, so the link leads to AWS's own copy of it — and it is
    /// published for every image the catalog offers, an openly licensed
    /// operating system included: a recorded answer carries one on an Amazon
    /// Linux entry, whose software is offered under its own open terms. That is
    /// why every entry of [`BLUEPRINTS`] publishes one.
    ///
    /// WHICH form the link takes is published PER IMAGE, and every form a
    /// recorded answer reports is [`BlueprintLicense`]'s: an agreement document
    /// on AWS's licence host, or the image's own Marketplace listing — its usage
    /// section, or the listing page itself. A recorded answer reports the document
    /// form for the Windows Server releases, for one of the two SQL Server
    /// editions published on them and for the current Amazon Linux release, and a
    /// listing form for every other image it serves — the Marketplace-listed
    /// operating systems and the application stacks — so neither `type`, nor
    /// `platform`, nor the family decides it.
    ///
    /// Every agreement path this catalog names is therefore a recorded one; an
    /// image whose terms AWS publishes on its listing names no path at all, since
    /// the link is built from that image's own
    /// [`BlueprintSpec::product_page`]. An image a recorded answer reports the
    /// document form for without naming the document carries
    /// [`BlueprintLicense::NotPublished`] until a recording names it.
    pub license: BlueprintLicense,
}

/// Where AWS publishes the end-user licence agreement of one catalog entry.
///
/// A recorded `GetBlueprints` answer reports three forms, and which one an entry
/// carries is what AWS publishes for that image: an image whose agreement AWS
/// serves as a document of its own links that document on the licence host
/// ([`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`]), while an image offered through a
/// Marketplace listing that carries its terms links THAT listing — its usage
/// section ([`MARKETPLACE_USAGE_TERMS_FRAGMENT`]) or the listing page itself.
///
/// Either way the link is the ENTRY's own: it leads to the agreement accepted by
/// launching this image, never to another image's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlueprintLicense {
    /// The agreement this catalog can name for the image is none: either AWS
    /// publishes none, or the form it publishes is a document whose path this
    /// catalog does not hold. Either way the optional member is reported ABSENT,
    /// which is the only honest answer — a link built from another form, or from
    /// a page that is not a listing, would name terms that are not this image's.
    NotPublished,
    /// The `<product>/<agreement>.txt` document AWS serves under
    /// [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`], named by the path it is served
    /// at.
    Agreement(&'static str),
    /// The `<product>/<agreement>.txt` document AWS serves under
    /// [`SERVICE_LICENSE_AGREEMENT_URL_PREFIX`], the host its own agreement for an
    /// image this service publishes itself is served at, named by the path it is
    /// served at.
    ///
    /// The same document form as [`BlueprintLicense::Agreement`] on the other
    /// licence host: which host serves an image's agreement is published with the
    /// agreement, so the entry carries it rather than one host standing for the
    /// whole catalog.
    ServiceAgreement(&'static str),
    /// The usage terms published on the image's own Marketplace listing: the
    /// entry's [`BlueprintSpec::product_page`] with
    /// [`MARKETPLACE_USAGE_TERMS_FRAGMENT`].
    ListingUsageTerms,
    /// The image's own Marketplace listing itself, where AWS publishes the terms
    /// as that page rather than as a section of it: the entry's
    /// [`BlueprintSpec::product_page`], unchanged.
    ///
    /// SOURCE: a recorded `GetBlueprints` answer reports a Marketplace-listed
    /// operating system whose licence link is its listing page, where it reports
    /// the usage section of the listing for the releases published before it —
    /// the link is the image's own down to which part of the listing carries its
    /// terms, which is why it cannot be derived from the row.
    Listing,
}

/// One value of the modelled `BlueprintType` enum: an operating-system image.
pub const BLUEPRINT_TYPE_OS: &str = "os";

/// One value of the modelled `BlueprintType` enum: an application stack.
pub const BLUEPRINT_TYPE_APP: &str = "app";

/// Where this service publishes what a blueprint's `productUrl` leads to: the
/// AWS site, which `Blueprint$productUrl` is the entry's page path
/// ([`BlueprintSpec::product_page`]) appended to.
///
/// Every entry's product link is under this one host: the catalog points a caller
/// at the page AWS serves about the image, not at the page the image's upstream
/// vendor keeps about the software.
pub const AWS_PRODUCT_PAGE_URL_PREFIX: &str = "https://aws.amazon.com/";

/// The path an image offered through an AWS Marketplace listing is published at,
/// which its [`BlueprintSpec::product_page`] opens with: the listing's
/// `prodview-<id>` product view under this path of the AWS site.
///
/// An image AWS publishes a product page of its own for carries that page's path
/// instead, which is why the Marketplace path is a prefix of SOME entries rather
/// than of the whole column.
pub const MARKETPLACE_PRODUCT_VIEW_PATH: &str = "marketplace/pp/";

/// What [`BlueprintSpec::product_page`] carries where this catalog does not hold
/// the page AWS publishes for the image: no path at all, so
/// [`BlueprintSpec::product_url`] reports the optional member ABSENT and
/// [`BlueprintSpec::license_url`] has no listing of this image's to read terms
/// off.
///
/// SOURCE: a recorded `GetBlueprints` answer reports the application-stack images
/// on Marketplace listings published at a product CODE (`marketplace/pp/B…`),
/// whose codes are named nowhere this crate can read. A path shaped like a listing
/// id and written here to fill the column would send a caller to ANOTHER
/// product's listing and another product's agreement, which an absent optional
/// member does not — so the column stays empty on those rows until a recording
/// names the listing.
pub const BLUEPRINT_PAGE_NOT_PUBLISHED: &str = "";

/// Where this service publishes a blueprint's end-user licence agreement as a
/// document of its own: the AWS licence host the agreement path of
/// [`BlueprintLicense::Agreement`] is appended to.
///
/// The agreement a caller accepts by launching an image here is the one AWS
/// serves for it, which is why an agreement document is served from this host
/// rather than from the upstream vendor's licensing pages.
pub const BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX: &str =
    "https://d7umqicpi7263.cloudfront.net/eula/product/";

/// The section of an AWS Marketplace listing that carries the image's usage
/// terms, which `Blueprint$licenseUrl` names where AWS publishes those terms on
/// the listing itself rather than as an agreement document of its own.
///
/// SOURCE: the recorded `GetBlueprints` answer, which reports this fragment on
/// the listing of every image it offers through a Marketplace listing that
/// carries the terms: the Marketplace-listed operating systems — the Linux/Unix
/// releases and the previous Amazon Linux one — the application stacks, and the
/// SQL Server 2022 Express image.
pub const MARKETPLACE_USAGE_TERMS_FRAGMENT: &str = "#pdp-usage";

/// The end-user licence agreement AWS publishes for a Windows Server
/// operating-system image whose own agreement document this catalog does not
/// hold, as the `<product>/<agreement>.txt` path it is served at under
/// [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`].
///
/// SOURCE: the recorded `GetBlueprints` answer, which reports this document on
/// more than one Windows Server entry. The agreement is published PER IMAGE,
/// though — the recorded answer names a document of its own for the 2019 release
/// ([`WINDOWS_SERVER_2019_LICENSE_AGREEMENT`]) and for the 2016 one
/// ([`WINDOWS_SERVER_2016_LICENSE_AGREEMENT`]) — so a release whose own document a
/// recording names carries that one and the releases it names none for carry
/// this.
pub const WINDOWS_SERVER_LICENSE_AGREEMENT: &str =
    "b0e459f5-2c38-4939-ad2a-d9784ecab690/0e7c7387-f24a-45b5-9206-e5ab5ff5fd9c.txt";

/// The end-user licence agreement AWS publishes for the Windows Server 2016
/// operating-system image, as the `<product>/<agreement>.txt` path it is served
/// at under [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`].
///
/// SOURCE: a recorded `GetBlueprints` answer, which names THIS document for that
/// release where it names [`WINDOWS_SERVER_LICENSE_AGREEMENT`] for the releases
/// it reports no document of their own for — the same per-image rule the 2019
/// release's document records: the agreement a caller accepts by launching an
/// image is published for the image, so a release does not link a neighbour's
/// document.
pub const WINDOWS_SERVER_2016_LICENSE_AGREEMENT: &str =
    "13c2dbc9-57fc-4958-922e-a1ba7e223b0d/fdfd055c-b2ff-4c64-a699-504da826ccd4.txt";

/// The end-user licence agreement AWS publishes for the Windows Server 2019
/// operating-system image, as the `<product>/<agreement>.txt` path it is served
/// at under [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`].
///
/// SOURCE: the recorded `GetBlueprints` answer, which reports THIS document for
/// that release where it reports [`WINDOWS_SERVER_LICENSE_AGREEMENT`] for the
/// Windows Server rows it names no document of its own for: the agreement a
/// caller accepts by launching an image is published for the image, so a release
/// does not link a neighbour's document.
pub const WINDOWS_SERVER_2019_LICENSE_AGREEMENT: &str =
    "ef297a90-3ad0-4674-83b4-7f0ec07c39bb/8dcaef51-8e20-41b3-a622-57864d247f86.txt";

/// The end-user licence agreement AWS publishes for the SQL Server 2019 Express
/// application image, as the `<product>/<agreement>.txt` path it is served at
/// under [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`].
///
/// SOURCE: the recorded `GetBlueprints` answer, which reports this image's
/// licence as an agreement document of its own where it reports the other SQL
/// Server edition on the same operating system with the terms on that image's
/// listing: the FORM is published per image, so two editions of one product do
/// not share it.
pub const WINDOWS_SQL_2019_EXPRESS_LICENSE_AGREEMENT: &str =
    "5c071384-f68c-4519-9040-342072d7e3de/1402cd01-4590-4cf4-bd59-092f727456ca.txt";

/// The OTHER licence host AWS serves agreement documents from: the one its own
/// agreement for an image it publishes itself is served at, which
/// [`BlueprintLicense::ServiceAgreement`] appends an agreement path to.
///
/// SOURCE: the `licenseUrl` a recorded `GetBlueprints` answer reports for the
/// application image this service publishes under a page of its own. The host is
/// part of the published link, so an image whose agreement AWS serves here is
/// reported here rather than under [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`],
/// which is the host the images offered through a vendor's product licence carry:
/// which host serves a document is published with the document, and the path under
/// both is the same `/eula/product/<product>/<agreement>.txt`.
pub const SERVICE_LICENSE_AGREEMENT_URL_PREFIX: &str =
    "https://d25b4yjpexuuj4.cloudfront.net/eula/product/";

/// The end-user licence agreement AWS publishes for an image offered under this
/// service's own terms, as the `<product>/<agreement>.txt` path it is served at
/// under [`SERVICE_LICENSE_AGREEMENT_URL_PREFIX`]: the service's own agreement
/// document, published for the service rather than for one vendor's product.
///
/// SOURCE: the `licenseUrl` a recorded `GetBlueprints` answer reports for the
/// application image published under a page of the AWS product site — the
/// agreement a caller accepts by launching an image this service offers itself.
pub const SERVICE_LICENSE_AGREEMENT: &str = "lightsail/lightsail-eula.txt";

/// `Blueprint$versionCode` — "The version code" — of every entry of
/// [`BLUEPRINTS`]: Lightsail's own revision counter for the image it publishes
/// at that version, which starts at the first revision and is the value the
/// recorded entries carry.
pub const BLUEPRINT_VERSION_CODE: &str = "1";

/// `Blueprint$version` of an image of the WINDOWS family, which this catalog
/// publishes by BUILD DATE rather than by the release of the software it
/// installs: the date that build was published, in the `YYYY.MM.DD` form the
/// member's own example (`2016.03.0`) shows.
///
/// The Windows family is rebuilt as a set and published by that build's date,
/// which is why a recorded answer reports one and the same version on a Windows
/// Server operating-system image and on a Windows SQL Server application image.
/// An operating system whose own release the catalog names carries that release
/// instead — a recorded Amazon Linux entry carries the Amazon Linux release
/// string — so this is the version of SOME entries, never of the whole listing
/// (see [`BlueprintSpec::version`]).
///
/// SOURCE: the version the LATEST recorded answer reports for the newest Windows
/// Server image, which is the build the family is published at. The family is
/// rebuilt on its own schedule, so this date is read off the most recent
/// recording of a Windows row rather than held at the one an older recording
/// reported, and it is the WINDOWS family's build alone — the preinstalled
/// application stacks are rebuilt on a schedule of their own
/// ([`APPLICATION_STACK_IMAGE_BUILD_VERSION`]). An image whose own software
/// release the catalog publishes carries that release and NOT a build date,
/// which is what an application stack's entry does wherever its release is
/// published ([`BlueprintSpec::version`]).
pub const WINDOWS_IMAGE_BUILD_VERSION: &str = "2026.12.10";

/// `Blueprint$version` of a preinstalled APPLICATION STACK whose own application
/// release this catalog does not publish: the date that image set's build was
/// published, in the same `YYYY.MM.DD` form.
///
/// SOURCE: the version recorded answers report for the application rows they
/// serve beside this build. It is a SEPARATE figure from the Windows family's
/// ([`WINDOWS_IMAGE_BUILD_VERSION`]) because the two sets are rebuilt on
/// different schedules, which is what a recording reporting one build on a
/// Windows row and another on an application row states.
///
/// A stack whose own application release the catalog publishes carries that
/// release instead — the WordPress image carries the WordPress release — so this
/// date stands only for the rows no recording this crate can read names a release
/// for, rather than a release written from guesswork (see
/// [`BlueprintSpec::version`]).
pub const APPLICATION_STACK_IMAGE_BUILD_VERSION: &str = "2026.09.17";

/// `Blueprint$minPower` of an application image that installs the Windows SQL
/// Server database engine beside the operating system: it needs the 4 GB plan,
/// so its floor is that plan's [`BundleSpec::power`].
pub const WINDOWS_SQL_BLUEPRINT_MIN_POWER: i32 = 2_000;

/// `Blueprint$minPower` of a Windows image — "The minimum bundle power required
/// to run this blueprint".
///
/// A Windows image does not run on the smallest instance plan, so its floor is
/// the next plan's power: the `micro` plan's [`BundleSpec::power`], which is the
/// value the recorded Windows entries report. A Linux/Unix image this catalog
/// publishes runs on every plan, which `0` states — "`0` indicates that the
/// blueprint runs on all instance sizes".
pub const WINDOWS_BLUEPRINT_MIN_POWER: i32 = 500;

/// `Blueprint$minPower` of an image that runs on every plan this service
/// publishes. See [`WINDOWS_BLUEPRINT_MIN_POWER`].
pub const BLUEPRINT_MIN_POWER_ANY_SIZE: i32 = 0;

/// `Blueprint$minPower` of an application-stack image published on the
/// Linux/Unix platform: the plan floor a preinstalled application stack carries.
///
/// An image that installs an application, its runtime, a web server and a
/// database beside the operating system does not run on the plans the bare
/// operating system runs on, which is why the catalog publishes a floor for an
/// `app` entry where it publishes `0` for an `os` one — "The minimum bundle
/// power required to run this blueprint. `0` indicates that the blueprint runs
/// on all instance sizes", the member's own documentation.
///
/// SOURCE: a recorded `GetBlueprints` answer reports an application-stack entry
/// with this floor, which is the `small` plan's [`BundleSpec::power`] — the 2 GB
/// plan, the smallest plan such a stack is offered on. An application image that
/// states a floor of its own publishes that figure instead, which is how a stack
/// a recording names another plan for carries it: through its
/// [`BlueprintSpec::published_min_power`], never by moving this class floor for
/// every stack. Both directions are recorded — the Windows SQL Server images
/// state a LARGER plan ([`WINDOWS_SQL_BLUEPRINT_MIN_POWER`]) and the WordPress
/// image states `0`, running on every plan — so the floor is a fact published
/// per image, and this figure is only what a stack the catalog publishes no
/// floor of its own for carries.
pub const APPLICATION_STACK_BLUEPRINT_MIN_POWER: i32 = 1_000;

/// The catalog copy AWS publishes on the Marketplace listing of a Windows Server
/// release it serves that copy for, as a template naming the `$release` the image
/// installs.
///
/// SOURCE: a recorded `GetBlueprints` answer, which reports this copy — all three
/// sentences of it — for the release whose own listing carries it, rather than
/// the family paragraph ([`windows_family_copy`]) it reports for the other
/// releases: the copy opens on what Windows Server is an environment for, states
/// what the blueprint lets a caller run on AWS, and closes by naming THAT release
/// on the Marketplace.
///
/// It is ONE template because it is one published copy: a release that carries it
/// carries it WHOLE with its own release named in it — the same way the releases
/// AWS publishes the family paragraph for share that paragraph — so no row is a
/// neighbour's text re-written here.
macro_rules! windows_listing_copy {
    ($release:literal) => {
        concat!(
            "Windows Server is an environment for deploying applications using the Microsoft Web \
             Platform. This blueprint allows you to run compatible solutions that are based on \
             Windows on Amazon Web Services (AWS), providing high-performance, reliable, and \
             cost-effective cloud computing. Learn more about Windows Server ",
            $release,
            " on the AWS Marketplace."
        )
    };
}

/// The catalog copy AWS publishes for the Windows Server releases it serves the
/// Lightsail family paragraph for, as a template naming the `$release` the image
/// installs.
///
/// SOURCE: a recorded `GetBlueprints` answer, which reports this paragraph — what
/// Lightsail does for Microsoft applications on that release, what it runs them
/// in, and the use cases it is for — on the releases AWS publishes the family
/// copy for, each naming its own release in the first sentence. A release whose
/// own listing copy AWS serves instead carries [`windows_listing_copy`].
macro_rules! windows_family_copy {
    ($release:literal) => {
        concat!(
            "Amazon Lightsail helps you build, deploy, scale, and manage Microsoft applications \
             quickly, easily, and cost effectively with Windows Server ",
            $release,
            ". For business IT applications, Lightsail runs Windows-based solutions in a secure, \
             easily managed, and performant cloud environment. Common Windows use cases include \
             Enterprise Windows-based application hosting, website and web-service hosting, data \
             processing, distributed testing, ASP.NET application hosting, and running any other \
             application requiring Windows software."
        )
    };
}

/// The catalog copy AWS publishes for an image that preinstalls an edition of the
/// SQL Server database engine on a Windows Server image, as a template naming the
/// `$listing` that image is published under on the Marketplace.
///
/// SOURCE: a recorded `GetBlueprints` answer, which reports this copy for the SQL
/// Server image: what the image is and who maintains it, what the blueprint lets a
/// caller run without installing the engine, what running the engine here is worth,
/// the AWS software and drivers the image ships with, and the listing the image is
/// offered under. The copy opens on the SQL Server image as a class, naming neither
/// the edition nor the release, which is why the sentences it is written from are
/// the tier's and the image is named only where the copy names the listing — its
/// closing sentence, which every recorded copy of a Marketplace-listed image ends
/// on ([`windows_listing_copy`]).
///
/// The copy is published as BLOCKS joined without a separating space — a recorded
/// answer reports `drivers.Learn more about` run together at the junction of the
/// drivers block and the closing sentence — so the template joins them exactly as
/// the catalog serves them rather than tidying the paragraph: the member carries
/// the published text, byte for byte.
macro_rules! windows_sql_server_copy {
    ($listing:literal) => {
        concat!(
            "The SQL Server image is a supported and maintained Windows image provided by Amazon \
             Web Services (AWS) for use on Amazon Lightsail. With this blueprint you can run the \
             instance as a database server without needing to install SQL Server software. SQL \
             Server on AWS has lower TCO, higher performance, and the broadest and deepest \
             capabilities.This blueprint comes with following software and drivers including AWS \
             Systems Manager, AWS CloudFormation, AWS Tools for Windows PowerShell, Network \
             drivers, and Storage drivers.Learn more about ",
            $listing,
            " on the AWS Marketplace."
        )
    };
}

/// The instance blueprints this service publishes — the catalog `GetBlueprints`
/// reports and `CreateInstances` resolves `blueprintId` against.
///
/// SOURCE: the blueprint ids Lightsail's instance-image list publishes (the
/// Lightsail console's "Select a blueprint" catalog, which `GetBlueprints`
/// answers from): the operating-system families `windows_server`,
/// `amazon_linux`, `ubuntu`, `debian`, `almalinux`, `centos_stream` and
/// `freebsd`, each at the releases Lightsail offers, the Windows SQL Server
/// application images, plus the Bitnami-packaged and hosting-panel application
/// stacks. An image this service does not publish is NOT a row here: the catalog
/// is the set AWS offers, so an id it does not offer is absent rather than
/// listed, and `CreateInstances` refuses it as it does any unknown image.
///
/// A row the catalog has WITHDRAWN from launch stays in it carrying
/// `is_active: false` ([`BlueprintSpec::is_active`]) — "Inactive blueprints are
/// listed to support customers with existing instances but are not necessarily
/// available for launch of new instances" — so an instance already running the
/// image still resolves it while a new one cannot be launched from it, and the
/// row is reported only to a request that asks for the inactive entries. Which
/// rows those are is a published fact about the catalog, read off the positions a
/// recorded answer reports: the retired releases occupy no position in the answer
/// a request that does not ask for them gets.
///
/// Each entry carries its OWN catalog text, version and links: the description
/// AWS publishes for the image — the paragraph in full, since an abridged one is
/// no longer the catalog's text — the release of the software it installs, the
/// path of the AWS page the image is described at and the agreement AWS publishes
/// for it (see [`BlueprintSpec::description`], [`BlueprintSpec::version`],
/// [`BlueprintSpec::product_page`] and [`BlueprintSpec::license`], and
/// [`AWS_PRODUCT_PAGE_URL_PREFIX`] / [`BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX`]
/// for the URL forms). Where a recorded answer quotes a row's paragraph, version,
/// page path or agreement, that row carries the recorded value; the other rows'
/// catalog text is this catalog's own prose about that image, and a row whose
/// published page a recorded answer has not named carries NO page and no
/// agreement read off one ([`BLUEPRINT_PAGE_NOT_PUBLISHED`]), as each of those
/// members records.
///
/// The ORDER is the catalog's published one, which `GetBlueprints` walks: the
/// Windows images first — the operating-system releases newest first, then the
/// application images that preinstall a SQL Server edition on one — then the
/// Linux/Unix operating systems, newest release first within each family, and
/// last the application stacks. That is the order the recorded answer reports,
/// whose first two entries are `windows_server_2025` and `windows_server_2022`,
/// whose Windows SQL entries precede every Linux/Unix one, whose Linux/Unix block
/// runs Amazon Linux, Ubuntu, Debian, AlmaLinux, FreeBSD, CentOS, and whose first
/// application stack follows `centos_stream_9` — the last operating system of the
/// published order.
///
/// The ROW SET is the rows a recorded answer names. The application block opens
/// with the image offered under a page of the AWS product site rather than
/// through a Marketplace listing of its own (`openclaw_ls_1_0`), which a recorded
/// answer reports at the first position after the last operating system, so the
/// Marketplace-listed stacks follow it at the positions that answer reports them
/// at. The images this service publishes ITSELF are rows of the same block —
/// their ids name the product, this service and the generation
/// (`<product>_ls_<major>_<minor>`), and they carry a page of the AWS product site
/// and this service's own agreement document rather than a vendor's listing — and a
/// recorded answer reports such a row after the packaged image of the same product,
/// which is the position each occupies here. The further rows a recorded answer
/// serves after the last stack here are named nowhere this crate can read — their
/// ids, names, catalog text, versions, groups, links and plan floors included;
/// writing them from guesswork would publish images `CreateInstances` has no
/// business creating an instance from, so they wait for a recording that reports
/// their contents.
pub const BLUEPRINTS: &[BlueprintSpec] = &[
    // Windows Server operating systems, newest release first.
    BlueprintSpec {
        blueprint_id: "windows_server_2025",
        published_name: None,
        published_min_power: None,
        group: "windows_2025",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        // A recorded answer reports this release with the family paragraph.
        description: windows_family_copy!("2025"),
        version: WINDOWS_IMAGE_BUILD_VERSION,
        product_page: "marketplace/pp/prodview-g76csvka4r3by",
        license: BlueprintLicense::Agreement(WINDOWS_SERVER_LICENSE_AGREEMENT),
    },
    BlueprintSpec {
        blueprint_id: "windows_server_2022",
        published_name: None,
        published_min_power: None,
        group: "windows_2022",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        // A recorded answer reports this release with the copy of its OWN
        // listing rather than the paragraph published for the newest release.
        description: windows_listing_copy!("2022"),
        version: WINDOWS_IMAGE_BUILD_VERSION,
        // The recorded answer reports this release's listing and the agreement
        // document it names for the Windows Server rows it names no document of
        // their own for.
        product_page: "marketplace/pp/prodview-dq4sxno5vuy7m",
        license: BlueprintLicense::Agreement(WINDOWS_SERVER_LICENSE_AGREEMENT),
    },
    BlueprintSpec {
        blueprint_id: "windows_server_2019",
        published_name: None,
        published_min_power: None,
        group: "windows_2019",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        // A recorded answer reports this release with the family paragraph,
        // naming the release it installs — not the copy of its own listing the
        // 2022 release carries: the copy is published per image.
        description: windows_family_copy!("2019"),
        version: WINDOWS_IMAGE_BUILD_VERSION,
        // A listing AWS publishes at its Marketplace PRODUCT CODE rather than a
        // `prodview-` product view: the page path is the listing's own, so the
        // column carries whichever form AWS serves for the image.
        product_page: "marketplace/pp/B07QZ4XZ8F",
        // A recorded answer names this release's OWN agreement document, which it
        // does not share with the releases around it.
        license: BlueprintLicense::Agreement(WINDOWS_SERVER_2019_LICENSE_AGREEMENT),
    },
    BlueprintSpec {
        blueprint_id: "windows_server_2016",
        published_name: None,
        published_min_power: None,
        group: "windows_2016",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: windows_family_copy!("2016"),
        version: WINDOWS_IMAGE_BUILD_VERSION,
        product_page: "marketplace/pp/B01M7SJEU7",
        // A recorded answer names this release's OWN agreement document, as it
        // does for the 2019 one: the document is published per image, so this row
        // does not link the one the releases above it share.
        license: BlueprintLicense::Agreement(WINDOWS_SERVER_2016_LICENSE_AGREEMENT),
    },
    // The Windows SQL Server application images: an edition of the database
    // engine preinstalled on a Windows Server image, which the catalog publishes
    // after the bare Windows images and before the first Linux/Unix one.
    BlueprintSpec {
        blueprint_id: "windows_server_2022_sql_2022_express",
        published_name: Some("SQL Server 2022 Express"),
        published_min_power: Some(WINDOWS_SQL_BLUEPRINT_MIN_POWER),
        group: "windows_2022_sql_exp_2022",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        // The listing this image is offered under, as the recorded copy's closing
        // sentence names it: the Windows release and the SQL Server release it
        // preinstalls, in the listing's own short form.
        description: windows_sql_server_copy!("Windows 2022 w/ SQL 2022"),
        version: WINDOWS_IMAGE_BUILD_VERSION,
        product_page: "marketplace/pp/prodview-c2jz4lr4h2yc6",
        // AWS publishes this image's terms on the listing itself, so the licence
        // link is that listing's usage section.
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "windows_server_2022_sql_2019_express",
        published_name: Some("SQL Server 2019 Express"),
        published_min_power: Some(WINDOWS_SQL_BLUEPRINT_MIN_POWER),
        group: "windows_2022_sql_exp_2019",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: windows_sql_server_copy!("Windows 2022 w/ SQL 2019"),
        version: WINDOWS_IMAGE_BUILD_VERSION,
        product_page: "marketplace/pp/prodview-xbikutlmywslu",
        // AWS publishes this edition's agreement as a document of its own, where
        // the other edition on the same operating system carries its terms on its
        // listing: a recorded answer reports both forms inside one product tier.
        license: BlueprintLicense::Agreement(WINDOWS_SQL_2019_EXPRESS_LICENSE_AGREEMENT),
    },
    // Linux/Unix operating systems.
    BlueprintSpec {
        blueprint_id: "amazon_linux_2023",
        published_name: None,
        published_min_power: None,
        group: "amazon_linux_2023",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "Amazon Linux 2023 is a modern, general purpose Linux-based OS that comes \
                      with 5 years of long term support. It is optimized for AWS and designed \
                      to provide a secure, stable and high-performance execution environment to \
                      develop and run your cloud applications.",
        version: "2023.12.20260930.0",
        product_page: "linux/amazon-linux-2023",
        license: BlueprintLicense::Agreement("f37c8255-1ff9-48bd-b5da-b5046f4fee68/\
                                              17864b80-f5b6-4f0a-aa26-7346ef135ebc.txt"),
    },
    BlueprintSpec {
        blueprint_id: "amazon_linux_2",
        published_name: None,
        published_min_power: None,
        group: "amazon_linux_2",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "Amazon Linux 2 is the previous generation Amazon Linux operating system \
                      that provides high performance, stability and security for your cloud \
                      workloads. With Amazon Linux 2, you get an application environment with \
                      long term support and the AWS CLI, cloud-init and the AWS SDKs \
                      preinstalled.",
        version: "2.0.20260930.0",
        // A recorded answer reports this release offered through a Marketplace
        // listing of its own — not under the product page AWS keeps for the
        // current Amazon Linux release — and its terms published ON that listing
        // rather than as an agreement document, so both links are the listing's.
        product_page: "marketplace/pp/prodview-s4zvkzmlirbga",
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "ubuntu_24_04",
        published_name: None,
        published_min_power: None,
        group: "ubuntu_24_04",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "Ubuntu Server 24.04 LTS from Canonical, a long-term support release \
                      maintained with security updates for five years. Its large package \
                      archive and current language runtimes make it a general-purpose base for \
                      web applications, APIs and development environments on a Lightsail \
                      instance.",
        version: "24.04",
        // A recorded answer reports this release's own listing, and its terms on
        // that listing rather than as an agreement document — which is the form
        // it reports for every Marketplace-listed Linux/Unix release and
        // application stack this catalog offers.
        product_page: "marketplace/pp/prodview-f2if34z3a4e3i",
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "ubuntu_22_04",
        published_name: None,
        published_min_power: None,
        group: "ubuntu_22_04",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "Ubuntu Server 22.04 LTS from Canonical, a long-term support release \
                      maintained with security updates for five years. Choose it where an \
                      application is already qualified against the 22.04 package set and its \
                      language runtimes.",
        version: "22.04",
        // A recorded answer reports this release's own listing, and its terms as
        // that listing PAGE rather than as the usage section the releases around
        // it carry: which part of a listing carries an image's terms is published
        // per image.
        product_page: "marketplace/pp/prodview-goqtn6wuqa2sc",
        license: BlueprintLicense::Listing,
    },
    BlueprintSpec {
        blueprint_id: "ubuntu_20_04",
        published_name: None,
        published_min_power: None,
        group: "ubuntu_20_04",
        blueprint_type: BLUEPRINT_TYPE_OS,
        // Still offered for launch: a recorded answer reports this release at the
        // position the published order gives it, between `ubuntu_22_04` and
        // `debian_12`, in the answer a request that asks for no inactive entries
        // gets. What withdraws a row from that answer is the catalog no longer
        // offering the image, which is a published fact about the row, not a date
        // on the distribution's own maintenance calendar.
        is_active: true,
        description: "Ubuntu Server 20.04 LTS from Canonical, a long-term support release \
                      maintained with security updates. Choose it where an application is \
                      already qualified against the 20.04 package set and its language \
                      runtimes.",
        version: "20.04",
        product_page: "marketplace/pp/prodview-g5rooj5oqzrw4",
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "ubuntu_18_04",
        published_name: None,
        published_min_power: None,
        group: "ubuntu_18_04",
        blueprint_type: BLUEPRINT_TYPE_OS,
        // Ubuntu 18.04 LTS is past its upstream maintenance for all users.
        is_active: false,
        description: "Ubuntu Server 18.04 LTS from Canonical. The release is past the end of \
                      its standard support period and is listed so an instance already running \
                      it still resolves its image; choose a current long-term support release \
                      for a new instance.",
        version: "18.04",
        product_page: "marketplace/pp/prodview-bq6zktmwx3vd8",
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "debian_12",
        published_name: None,
        published_min_power: None,
        group: "debian_12",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "Debian 12 is the stable release of the Debian GNU/Linux distribution, \
                      maintained by the Debian project with security updates. Its conservative \
                      package set and small default install make it a predictable base for \
                      servers and self-managed application stacks.",
        version: "12",
        // A recorded answer reports this release's own listing as the licence
        // link, where it reports the usage SECTION of the listing for the
        // releases above: which part of a listing carries an image's terms is
        // published per image.
        product_page: "marketplace/pp/prodview-kweb77e4ra73a",
        license: BlueprintLicense::Listing,
    },
    BlueprintSpec {
        blueprint_id: "debian_11",
        published_name: None,
        published_min_power: None,
        group: "debian_11",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "Debian 11 is carried as the previous Debian stable release, for \
                      applications pinned to its package set and library versions, and is \
                      maintained with long-term security updates by the Debian project.",
        version: "11",
        // A recorded answer reports this release's own listing, with its terms on
        // that listing's usage section.
        product_page: "marketplace/pp/prodview-sxzreyutwngxy",
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "debian_10",
        published_name: None,
        published_min_power: None,
        group: "debian_10",
        blueprint_type: BLUEPRINT_TYPE_OS,
        // Debian 10 is past its upstream end of life.
        is_active: false,
        description: "Debian 10 has reached the end of its life upstream and is listed so an \
                      instance already running it still resolves its image; choose a current \
                      Debian stable release for a new instance.",
        version: "10",
        product_page: "marketplace/pp/prodview-7bkzqvm4twxd9",
        license: BlueprintLicense::ListingUsageTerms,
    },
    BlueprintSpec {
        blueprint_id: "almalinux_9",
        published_name: None,
        published_min_power: None,
        group: "almalinux_9",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "AlmaLinux OS 9 is a community-owned, production-grade Linux \
                      distribution that is binary compatible with Red Hat Enterprise Linux 9. \
                      It is a drop-in base for RPM-based enterprise workloads, with security \
                      and maintenance updates from the AlmaLinux OS Foundation.",
        version: "9",
        // A recorded answer reports this image on a listing AWS publishes at its
        // Marketplace PRODUCT CODE rather than at a `prodview-` product view, and
        // its terms as that listing page itself.
        product_page: "marketplace/pp/B01N4R3GJI",
        license: BlueprintLicense::Listing,
    },
    BlueprintSpec {
        blueprint_id: "freebsd_14",
        published_name: None,
        published_min_power: None,
        group: "freebsd_14",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "FreeBSD 14 is an advanced open-source operating system from the FreeBSD \
                      Project, with the ZFS file system, jails and the pkg package collection. \
                      Choose it for network services and storage workloads that rely on the \
                      FreeBSD stack.",
        version: "14",
        // The listing a recorded answer reports at this position of the published
        // order.
        product_page: "marketplace/pp/prodview-ykmb6re2rcouy",
        license: BlueprintLicense::ListingUsageTerms,
    },
    // The LAST operating system of the published order: a recorded answer reports
    // this image at the position the first application stack follows, so no
    // operating-system row is published after it.
    BlueprintSpec {
        blueprint_id: "centos_stream_9",
        // The catalog names this image after the distribution itself rather than
        // after its id's words (which would render `Centos Stream 9`), the name a
        // recorded answer reports for it.
        published_name: Some("CentOS"),
        published_min_power: None,
        group: "centos_stream_9",
        blueprint_type: BLUEPRINT_TYPE_OS,
        is_active: true,
        description: "CentOS Stream 9 is the continuously delivered distribution that tracks \
                      just ahead of Red Hat Enterprise Linux 9, for developers who build and \
                      test RPM-based software against the next minor release.",
        // The build of the image the catalog publishes, which a recorded answer
        // reports for this row: the distribution's short name and the build's
        // date rather than the bare release number.
        version: "CS9-20230110",
        // The listing a recorded answer reports at this position of the published
        // order.
        product_page: "marketplace/pp/prodview-k66o7o642dfve",
        license: BlueprintLicense::ListingUsageTerms,
    },
    // The application image the published order opens its application block with:
    // an image offered under a page of the AWS product site rather than through a
    // Marketplace listing of its own, which a recorded answer reports at the first
    // position after the last operating system — ahead of the Marketplace-listed
    // stacks below.
    BlueprintSpec {
        blueprint_id: "openclaw_ls_1_0",
        // The id names the product, this service and the generation it is
        // published at (`<product>_ls_<major>_<minor>`), so its words are a
        // catalog token rather than a name to show a user ([`blueprint_name`]
        // would render it `Openclaw Ls 1 0`): the published name is the product's
        // own, down to how the product spells it — a recorded answer reports the
        // inner capital this product's name carries, which the id's words cannot
        // produce.
        published_name: Some("OpenClaw"),
        // No floor of its own above its class's: a recorded answer reports this
        // row with the application-stack floor
        // ([`APPLICATION_STACK_BLUEPRINT_MIN_POWER`]).
        published_min_power: None,
        group: "openclaw_ls",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        // The copy a recorded answer reports for this image: what the application
        // is, how it runs and what it integrates with.
        description: "OpenClaw is an open-source autonomous AI agent (formerly Clawdbot/Moltbot). \
                      It runs continuously in the background on your own server, connecting to \
                      messaging platforms like Slack, Telegram, WhatsApp, and Discord as its \
                      primary interface. OpenClaw features proactive task execution, \
                      multi-channel integration, and the ability to run code, manage files, and \
                      browse the web.",
        // The release of the application this image installs, which a recorded
        // answer reports for this row: the published release, not the generation
        // its id is written at. A stack whose own release no recording names
        // carries its image set's build date
        // ([`APPLICATION_STACK_IMAGE_BUILD_VERSION`]) instead.
        version: "2026.9.6",
        // The page a recorded answer reports for this row: the AWS product site's
        // Lightsail page, not a Marketplace listing — which is why the row's
        // licence cannot be read off a listing.
        product_page: "lightsail/features/#topic-0",
        // A recorded answer reports this image's agreement in the DOCUMENT form,
        // served on the licence host this service's own agreement is published at:
        // the image is offered under the service's terms rather than a vendor's,
        // so the document is the service's own.
        license: BlueprintLicense::ServiceAgreement(SERVICE_LICENSE_AGREEMENT),
    },
    // Application stacks. A recorded answer reports every one of these images on
    // a Marketplace listing published at a product CODE, which this catalog does
    // not hold, so each carries no page and no agreement read off one
    // ([`BLUEPRINT_PAGE_NOT_PUBLISHED`]).
    BlueprintSpec {
        blueprint_id: "wordpress",
        // The catalog names this image after the PRODUCT it installs, down to how
        // the product spells itself — the inner capital the id's words cannot
        // produce ([`blueprint_name`] renders `Wordpress`), which a recorded
        // answer reports for this row.
        published_name: Some("WordPress"),
        // A recorded answer reports this row running on every instance plan, which
        // is what its floor of `0` states: the stack's own requirement, published
        // per image rather than read off the application class
        // ([`APPLICATION_STACK_BLUEPRINT_MIN_POWER`]).
        published_min_power: Some(BLUEPRINT_MIN_POWER_ANY_SIZE),
        group: "wordpress",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        // The copy published for this image: who packaged it and who stands
        // behind the application, what the application is for, and how it is
        // customised. Its OPENING SENTENCE is the sentence a recorded answer
        // reports for this row, verbatim; the sentences after it are the copy the
        // Marketplace listing the row links publishes for the product, which is
        // the published prose this crate can read for it.
        description: "Bitnami, the leaders in application packaging, and Automattic, the \
                      experts behind WordPress, have teamed up to offer this official \
                      WordPress image. WordPress is one of the world's most popular web \
                      publishing platforms for building blogs and websites. It can be \
                      customized via a wide selection of themes, extensions and plug-ins.",
        // The release of the APPLICATION this image installs, which a recorded
        // answer reports for this row — not the date the image set was built
        // ([`APPLICATION_STACK_IMAGE_BUILD_VERSION`]), which the member carries
        // only for a stack whose own release no recording names.
        version: "6.9.4",
        // The Marketplace listing a recorded answer reports for this row,
        // published at the listing's PRODUCT CODE rather than at a `prodview-`
        // product view, with its terms on that listing's usage section.
        product_page: "marketplace/pp/B00NN8Y43U",
        license: BlueprintLicense::ListingUsageTerms,
    },
    // The first-party image of the same product: an image this service publishes
    // and maintains ITSELF rather than offering a vendor's packaging of, which its
    // id, group and links say — the product, this service and the generation it is
    // published at (`<product>_ls_<major>_<minor>`), grouped `<product>_ls`, under
    // a page of the AWS product site and this service's own agreement document,
    // exactly as the image that opens this block carries them. A recorded answer
    // reports it at the position after the packaged image of the product.
    BlueprintSpec {
        blueprint_id: "wordpress_ls_1_0",
        // The product's own name, down to the inner capital the id's words cannot
        // produce ([`blueprint_name`] renders `Wordpress Ls 1 0`), which a recorded
        // answer reports for this row.
        published_name: Some("WordPress"),
        // A recorded answer reports this image running on every instance plan,
        // which is what a floor of `0` states — the image's own requirement,
        // published per entry rather than read off the application class
        // ([`APPLICATION_STACK_BLUEPRINT_MIN_POWER`]).
        published_min_power: Some(BLUEPRINT_MIN_POWER_ANY_SIZE),
        group: "wordpress_ls",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        // The OPENING SENTENCE is the sentence a recorded answer reports for this
        // row — what the image installs and what it is. The report quotes it as far
        // as "…phpMyAdmin, and WordPress" and elides the rest, so the clause that
        // closes it here is CHOSEN and KNOWN-UNVERIFIED, and no FURTHER sentence is
        // added: prose this catalog invented would read as published copy, so the
        // row carries this one sentence until a recording reports the paragraph,
        // which then lands as a straight correction.
        description: "The WordPress blueprint provides a complete production environment with \
                      PHP, MariaDB, phpMyAdmin, and WordPress preinstalled and configured to \
                      serve as soon as the instance starts.",
        // The release of the APPLICATION this image installs, which a recorded
        // answer reports for this row — not the date an image set was built
        // ([`APPLICATION_STACK_IMAGE_BUILD_VERSION`]).
        version: "7.1",
        // The page a recorded answer reports for this row: the AWS product site's
        // page for this service, the same page it reports for the other image this
        // service publishes itself — a page is published per IMAGE SET, and the
        // first-party images are offered under one.
        product_page: "lightsail/features/#topic-0",
        // A recorded answer reports this image's agreement in the DOCUMENT form,
        // served on the licence host this service's own agreement is published at:
        // the image is offered under the service's terms rather than a vendor's.
        license: BlueprintLicense::ServiceAgreement(SERVICE_LICENSE_AGREEMENT),
    },
    BlueprintSpec {
        blueprint_id: "wordpress_multisite",
        published_name: None,
        published_min_power: None,
        group: "wordpress-multisite",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "WordPress Multisite packaged by Bitnami runs a network of WordPress \
                      sites from one installation, with a single dashboard for themes, plugins \
                      and users. The image installs WordPress with the multisite network \
                      enabled on Apache, PHP and MySQL.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "lamp_8_bitnami",
        published_name: None,
        published_min_power: None,
        group: "lamp-bitnami",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "LAMP packaged by Bitnami is a PHP 8 development and hosting stack: \
                      Apache, MySQL and PHP with the extensions, Composer and command-line \
                      tools a PHP application expects, ready to take your own code.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "nodejs",
        published_name: None,
        published_min_power: None,
        group: "nodejs",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Node.js packaged by Bitnami is a production-ready Node.js runtime with \
                      npm, Apache as a reverse proxy and MongoDB, so a JavaScript application \
                      can be deployed to a Lightsail instance without assembling the stack \
                      first.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "joomla",
        published_name: None,
        published_min_power: None,
        group: "joomla",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Joomla! packaged by Bitnami is an open-source content management system \
                      for building web sites and online applications, preinstalled on Apache, \
                      PHP and MySQL and configured to serve as soon as the instance starts.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "drupal",
        published_name: None,
        published_min_power: None,
        group: "drupal",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Drupal packaged by Bitnami is an open-source content management \
                      platform for content-rich sites, with a module ecosystem for structured \
                      content and multilingual publishing, preinstalled on Apache, PHP and \
                      MySQL.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "magento",
        published_name: None,
        published_min_power: None,
        group: "magento",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Magento packaged by Bitnami is an open-source e-commerce platform for \
                      catalogues, carts and checkout, preinstalled with Apache, PHP, MySQL and \
                      Elasticsearch and configured for the catalogue indexing a store needs.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "mean",
        published_name: None,
        published_min_power: None,
        group: "mean",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "MEAN packaged by Bitnami is a full-stack JavaScript development \
                      environment — MongoDB, Express, Angular and Node.js — with the build \
                      tooling to develop and run a single-page application on one instance.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "ghost_bitnami",
        published_name: None,
        published_min_power: None,
        group: "ghost-bitnami",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Ghost packaged by Bitnami is a modern publishing platform for \
                      professional blogs and newsletters, preinstalled with Node.js, MySQL and \
                      Apache and configured for the Ghost admin client.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "redmine",
        published_name: None,
        published_min_power: None,
        group: "redmine",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Redmine packaged by Bitnami is an open-source project management and \
                      issue-tracking application with wikis, time tracking and repository \
                      integration, preinstalled with Ruby, Apache and MySQL.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "nginx",
        published_name: None,
        published_min_power: None,
        group: "nginx",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "NGINX Open Source packaged by Bitnami is a high-performance web server, \
                      reverse proxy and load balancer, preinstalled with PHP-FPM and the \
                      configuration layout to serve a static site or front your own \
                      application.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "django",
        published_name: None,
        published_min_power: None,
        group: "django",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Django packaged by Bitnami is a Python web development stack with \
                      Django, the Apache web server and the PostgreSQL and MySQL clients, so a \
                      Django project can be deployed to a Lightsail instance without building \
                      the environment by hand.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "gitlab",
        published_name: None,
        published_min_power: None,
        group: "gitlab",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "GitLab CE packaged by Bitnami is a self-hosted Git repository manager \
                      with code review, issue tracking and continuous integration, \
                      preinstalled with its PostgreSQL database, Redis and web server.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "prestashop",
        published_name: None,
        published_min_power: None,
        group: "prestashop",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "PrestaShop packaged by Bitnami is an open-source e-commerce platform \
                      for building an online store, preinstalled on Apache, PHP and MySQL with \
                      the store's back office ready to use.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "cpanel_whm_almalinux",
        published_name: None,
        published_min_power: None,
        group: "cpanel-whm-almalinux",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "cPanel & WHM for AlmaLinux is a web hosting control panel for \
                      provisioning and managing hosting accounts, domains, mail and databases \
                      from a browser. The image installs cPanel & WHM on AlmaLinux; a cPanel \
                      licence is required once the trial period ends.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
    BlueprintSpec {
        blueprint_id: "plesk_ubuntu_18_0_35",
        published_name: None,
        published_min_power: None,
        group: "plesk-ubuntu",
        blueprint_type: BLUEPRINT_TYPE_APP,
        is_active: true,
        description: "Plesk Hosting Stack on Ubuntu is a web hosting control panel for \
                      running and securing sites, domains, mail and databases, with the \
                      WordPress Toolkit and Let's Encrypt integration. The image installs the \
                      Plesk hosting stack on Ubuntu; a Plesk licence is required once the \
                      trial period ends.",
        version: APPLICATION_STACK_IMAGE_BUILD_VERSION,
        product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
        license: BlueprintLicense::NotPublished,
    },
];

/// The blueprint `blueprint_id` names, in EITHER published catalog — active or
/// not, since an instance already running a retired image still has to resolve it
/// — or `None` when this service publishes no such blueprint.
///
/// Both catalogs, because this is what resolves an id to the image it names
/// wherever one is reported or created from: a Lightsail for Research virtual
/// computer is created from a row of [`LFR_BLUEPRINTS`], and an id is published in
/// one catalog only ([`blueprint_catalog`]), so searching both cannot report the
/// wrong image.
pub fn blueprint_spec(blueprint_id: &str) -> Option<BlueprintSpec> {
    BLUEPRINTS
        .iter()
        .chain(LFR_BLUEPRINTS)
        .find(|spec| spec.blueprint_id == blueprint_id)
        .copied()
}

/// Whether a new instance can be created from `blueprint_id`: the catalog holds
/// it AND the entry is still active.
pub fn blueprint_is_creatable(blueprint_id: &str) -> bool {
    blueprint_spec(blueprint_id).is_some_and(|spec| spec.is_active)
}

/// One value of the modelled `InstancePlatform` enum
/// (`smithy_query(query="shape",shape="InstancePlatform")`): a Linux/Unix image.
pub const PLATFORM_LINUX_UNIX: &str = "LINUX_UNIX";

/// The other value of the modelled `InstancePlatform` enum: a Windows
/// Server-based image.
pub const PLATFORM_WINDOWS: &str = "WINDOWS";

/// The Lightsail for Research virtual-computer blueprints this service publishes.
///
/// A SEPARATE catalog from [`BLUEPRINTS`]: `GetBlueprints$appCategory` is
/// documented as "Returns a list of blueprints that are specific to Lightsail for
/// Research. You must use this parameter to view Lightsail for Research
/// blueprints", so the two catalogs are disjoint and the request's category is
/// what selects between them (see [`blueprint_catalog`]).
///
/// A row here is an image a Research virtual computer can be created from, and
/// the category it carries is what makes the GUI (Amazon DCV) session operations
/// apply to such a computer ([`blueprint_app_category`],
/// [`StoredInstance::is_lightsail_for_research`]) — so the catalog publishes the
/// image a recorded answer names AND resolves it for `CreateInstances`, rather
/// than listing one the create cannot use.
///
/// The ROW SET is the row a recorded answer names: the Ubuntu research desktop
/// `lfr_ubuntu_1_0`, an `os` image that is active. The further Research images AWS
/// offers are named nowhere this crate can read — their ids, catalog text,
/// versions, groups and plan floors included — so they wait for a recording that
/// reports their contents, exactly as the unrecorded rows of [`BLUEPRINTS`] do.
pub const LFR_BLUEPRINTS: &[BlueprintSpec] = &[BlueprintSpec {
    blueprint_id: "lfr_ubuntu_1_0",
    // The id's words are the catalog token, the image and its generation rather
    // than a name to show a user ([`blueprint_name`] would render it `Lfr Ubuntu
    // 1 0`), so this entry publishes its own name.
    published_name: Some("Ubuntu"),
    // Every Research plan is larger than the smallest instance plan, so the image
    // states no floor of its own beyond its platform's.
    published_min_power: None,
    group: "lfr_ubuntu",
    blueprint_type: BLUEPRINT_TYPE_OS,
    is_active: true,
    description: "Ubuntu for Lightsail for Research, a virtual computer image with a graphical \
                  desktop reached through an Amazon DCV session in the browser. It is the base \
                  research image: the operating system and that desktop, with no analysis \
                  application preinstalled.",
    version: "22.04",
    // The Research catalog publishes no Marketplace listing or product page for
    // this image that this crate can name, and no agreement document of its own,
    // so both optional links are reported ABSENT rather than pointing at a page
    // that is not this image's.
    product_page: BLUEPRINT_PAGE_NOT_PUBLISHED,
    license: BlueprintLicense::NotPublished,
}];

/// The modelled `AppCategory` enum's one value
/// (`crate::ops::types::APP_CATEGORY_VALUES`): the Lightsail for Research
/// category, which `GetBlueprints` and `GetBundles` select their Research
/// catalogs with and which a Research virtual computer's own record carries.
pub const APP_CATEGORY_LFR: &str = "LfR";

/// The app category of the blueprint `blueprint_id` is published under:
/// [`APP_CATEGORY_LFR`] for a Lightsail for Research virtual-computer blueprint
/// ([`LFR_BLUEPRINTS`]), and `None` for an instance blueprint, which carries no
/// category ("This parameter only applies to Lightsail for Research resources",
/// the modelled `Blueprint$appCategory`).
///
/// This is what a create stamps on the instance it stores
/// ([`StoredInstance::app_category`]), so an instance's category is the category
/// of the catalog it was created out of and nothing a request can assert.
pub fn blueprint_app_category(blueprint_id: &str) -> Option<&'static str> {
    LFR_BLUEPRINTS
        .iter()
        .any(|spec| spec.blueprint_id == blueprint_id)
        .then_some(APP_CATEGORY_LFR)
}

/// How many blueprints one `GetBlueprints` page carries.
///
/// CHOSEN: Lightsail publishes no page size for this operation, only that the
/// response carries a `nextPageToken` when more blueprints remain. It is above the
/// published catalog's size, so the whole catalog is answered in one page — as AWS
/// answers it — and the paging walk still holds for a catalog that outgrows it.
pub const BLUEPRINT_PAGE_SIZE: usize = 50;

impl BlueprintSpec {
    /// `Blueprint$name` — "The friendly name of the blueprint": the name the
    /// catalog publishes for the image ([`Self::published_name`]), which for an
    /// image the catalog names after its id's own words is those words
    /// title-cased ([`blueprint_name`]) — the derivation
    /// `Instance$blueprintName` reports, so the catalog's name for a blueprint is
    /// the name an instance created from it carries.
    pub fn name(&self) -> String {
        match self.published_name {
            Some(name) => name.to_string(),
            None => blueprint_name(self.blueprint_id),
        }
    }

    /// `Blueprint$platform` — "The operating system platform (either
    /// Linux/Unix-based or Windows Server-based) of the blueprint", one of the
    /// modelled `InstancePlatform` enum's two values. Windows is the platform of
    /// exactly the Windows blueprints ([`blueprint_is_windows`]), the same
    /// classification that decides which management port a new instance opens.
    pub fn platform(&self) -> &'static str {
        if blueprint_is_windows(self.blueprint_id) {
            PLATFORM_WINDOWS
        } else {
            PLATFORM_LINUX_UNIX
        }
    }

    /// `Blueprint$description` — "The description of the blueprint": the catalog
    /// text this service publishes for the image ([`Self::description`]), the
    /// entry's own and never derived from its id, name or `type`.
    pub fn description(&self) -> String {
        self.description.to_string()
    }

    /// `Blueprint$productUrl` — "The product URL to learn more about the image
    /// or blueprint": the page AWS publishes about this image
    /// ([`AWS_PRODUCT_PAGE_URL_PREFIX`] and [`Self::product_page`]), and `None`
    /// where the catalog publishes no page for the entry, since the member is
    /// optional and an empty URL leads nowhere.
    pub fn product_url(&self) -> Option<String> {
        (!self.product_page.is_empty())
            .then(|| format!("{AWS_PRODUCT_PAGE_URL_PREFIX}{}", self.product_page))
    }

    /// `Blueprint$licenseUrl` — "The end-user license agreement URL for the
    /// image or blueprint": the agreement AWS publishes for THIS image, in
    /// whichever form it publishes it ([`BlueprintLicense`]) — the agreement
    /// document on AWS's licence host, or the image's own Marketplace listing,
    /// whole or at its usage section — and `None` where the image is offered
    /// under no agreement of its own.
    pub fn license_url(&self) -> Option<String> {
        match self.license {
            BlueprintLicense::NotPublished => None,
            BlueprintLicense::Agreement(agreement) => Some(format!(
                "{BLUEPRINT_LICENSE_AGREEMENT_URL_PREFIX}{agreement}"
            )),
            // The same document form, served on the licence host AWS publishes
            // this image's agreement at.
            BlueprintLicense::ServiceAgreement(agreement) => Some(format!(
                "{SERVICE_LICENSE_AGREEMENT_URL_PREFIX}{agreement}"
            )),
            // The terms are a section of THIS entry's listing, so the link is
            // built from the entry's own page: an entry the catalog publishes no
            // page for has no listing to carry them.
            BlueprintLicense::ListingUsageTerms => Some(format!(
                "{}{MARKETPLACE_USAGE_TERMS_FRAGMENT}",
                self.product_url()?
            )),
            // The terms are the listing page itself, so the link is that page.
            BlueprintLicense::Listing => self.product_url(),
        }
    }

    /// `Blueprint$minPower` — "The minimum bundle power required to run this
    /// blueprint".
    ///
    /// The power of the smallest instance plan the image runs on: the floor the
    /// catalog publishes for the image where it publishes one
    /// ([`Self::published_min_power`]), otherwise the floor of its platform and
    /// kind — a Windows image does not run on the smallest plan
    /// ([`WINDOWS_BLUEPRINT_MIN_POWER`]), an application stack does not run on
    /// the plans the bare operating system runs on
    /// ([`APPLICATION_STACK_BLUEPRINT_MIN_POWER`]), and a Linux/Unix
    /// operating-system image this catalog publishes runs on every plan, which
    /// `0` states ([`BLUEPRINT_MIN_POWER_ANY_SIZE`]).
    pub fn min_power(&self) -> i32 {
        if let Some(min_power) = self.published_min_power {
            return min_power;
        }
        if self.platform() == PLATFORM_WINDOWS {
            WINDOWS_BLUEPRINT_MIN_POWER
        } else if self.blueprint_type == BLUEPRINT_TYPE_APP {
            APPLICATION_STACK_BLUEPRINT_MIN_POWER
        } else {
            BLUEPRINT_MIN_POWER_ANY_SIZE
        }
    }

    /// This entry as the modelled `Blueprint`.
    ///
    /// `name` is the catalog's own name for the image ([`Self::name`]), and
    /// `version` the entry's own ([`Self::version`]): the release of the software
    /// THIS image installs, which two entries of one listing share only where
    /// their software does.
    pub fn view(&self) -> Blueprint {
        Blueprint {
            blueprint_id: Some(self.blueprint_id.to_string()),
            name: Some(self.name()),
            group: Some(self.group.to_string()),
            r#type: Some(self.blueprint_type.to_string()),
            description: Some(self.description()),
            is_active: Some(self.is_active),
            min_power: Some(self.min_power()),
            version: Some(self.version.to_string()),
            version_code: Some(BLUEPRINT_VERSION_CODE.to_string()),
            // `productUrl` and `licenseUrl` are optional, and an entry the
            // catalog publishes no listing or agreement for reports the ABSENT
            // member rather than an empty string.
            product_url: self.product_url(),
            license_url: self.license_url(),
            platform: Some(self.platform().to_string()),
            // Only a Lightsail for Research blueprint carries a category, and it
            // is the category of the catalog the entry came from, so
            // [`blueprints_from`] stamps it rather than the entry.
            app_category: None,
        }
    }
}

/// The catalog a `GetBlueprints` request naming `app_category` reports from: the
/// Lightsail for Research blueprints when it names a category, the instance
/// blueprints when it names none.
///
/// From `GetBlueprints$appCategory`: "You must use this parameter to view
/// Lightsail for Research blueprints" — so the standard catalog answers a request
/// that names no category, and only a request that names one sees the Research
/// blueprints.
///
/// The VALUE is not re-checked here: `appCategory` targets the modelled
/// `AppCategory` enum, whose value set the centralized constraint walk enforces
/// before any handler runs (a category the model does not name is already a 400
/// `ValidationException`), so every category that reaches this function is one the
/// model admits.
pub fn blueprint_catalog(app_category: Option<&str>) -> &'static [BlueprintSpec] {
    match app_category {
        Some(_) => LFR_BLUEPRINTS,
        None => BLUEPRINTS,
    }
}

/// The blueprints a `GetBlueprints` call reports out of `specs`: every active
/// entry, plus the inactive (retired) ones when `include_inactive` is set, each
/// stamped with `app_category` — the category of the catalog it came from.
///
/// The order is `specs`' own, so two reads answer identically. Taking the catalog
/// as an argument is what lets the slice rule be exercised against a catalog
/// whose shape the published one does not have yet.
pub fn blueprints_from(
    specs: &[BlueprintSpec],
    include_inactive: bool,
    app_category: Option<&str>,
) -> Vec<Blueprint> {
    specs
        .iter()
        .filter(|spec| include_inactive || spec.is_active)
        .map(|spec| Blueprint {
            app_category: app_category.map(str::to_string),
            ..spec.view()
        })
        .collect()
}

/// The blueprints a `GetBlueprints` call reports: [`blueprints_from`] over the
/// catalog [`blueprint_catalog`] selects.
pub fn blueprints(include_inactive: bool, app_category: Option<&str>) -> Vec<Blueprint> {
    blueprints_from(
        blueprint_catalog(app_category),
        include_inactive,
        app_category,
    )
}

/// One page of `reported`: at most `page_size` blueprints from the entry
/// `page_token` names onward, and the id of the first entry of the page after it
/// — present only while entries remain.
///
/// A page token NAMES a blueprint rather than carrying an index, so a catalog that
/// gained or lost an entry between two pages cannot make the walk skip or repeat
/// another one. `None` is the answer when the token names no blueprint of
/// `reported`: there is no page to report, which the caller turns into a refusal.
/// An absent token asks for the first page.
///
/// The walk itself is [`catalog_page`], shared with this service's other paged
/// catalogs; only the member a token names is this catalog's own.
pub fn blueprint_page(
    reported: &[Blueprint],
    page_size: usize,
    page_token: Option<&str>,
) -> Option<(Vec<Blueprint>, Option<String>)> {
    catalog_page(reported, page_size, page_token, |blueprint| {
        blueprint.blueprint_id.as_deref().map(std::borrow::Cow::Borrowed)
    })
}

/// The blueprint ids `reported` holds, for a refusal that has to tell the caller
/// what a page token may name.
pub fn reported_blueprint_ids(reported: &[Blueprint]) -> String {
    reported
        .iter()
        .filter_map(|blueprint| blueprint.blueprint_id.clone())
        .collect::<Vec<_>>()
        .join(", ")
}
