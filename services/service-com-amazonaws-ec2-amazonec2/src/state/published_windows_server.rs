// SPDX-License-Identifier: CC0-1.0

//! The Windows Server images Amazon publishes, and the public Systems Manager parameter name
//! each one's id is published under.
//!
//! ONE ROW PER PUBLISHED FAMILY. Amazon publishes a parameter under
//! [`WINDOWS_ALIAS_NAMESPACE`] for every Windows AMI family it publishes an image of — the
//! Windows Server release, the LOCALIZATION it is built for, the installation option, the
//! preinstalled SQL Server edition where it ships one, the hardened STIG build, and the
//! builds published with a boot configuration of their own (NitroTPM, legacy BIOS) or with
//! the newer launch agent — and a client that cannot hardcode a per-Region AMI id discovers
//! an image by enumerating that hierarchy (`Image$PublicSsmParameterName`: "the name of the
//! public Systems Manager parameter that resolves to this AMI, under the `aws/service/`
//! namespace"). The alias namespace is therefore the POPULATION of this table, the way
//! [`super::published_amazon_linux`] is of the Amazon Linux one: a family with no row here is
//! a name a client enumerating the hierarchy never sees, and a row with no image behind it is
//! an alias that resolves to nothing.
//!
//! WHICH releases, localizations and editions Amazon publishes is service-published data that
//! no model describes: it is recorded behaviour, so the grids below carry what AWS publishes
//! rather than anything derived. The name form is Amazon's own (Amazon EC2 User Guide, "Find a
//! Windows AMI", and the `/aws/service/ami-windows-latest/` names it lists):
//!
//! ```text
//! [<prefix>-]Windows_Server-<release>-<localization>-<edition>-<build date>
//! ```
//!
//! and an alias is that name with the build date dropped out of it. Every one of them is a
//! Windows image, so each carries the one platform word an image reports for that
//! ([`super::IMAGE_PLATFORM_WINDOWS`]), the Windows billing pair and the root device a Windows
//! build boots from.
//!
//! The container-host builds of the same namespace — the ECS-optimized and EKS-optimized
//! Windows families, which publish a metadata document rather than a bare alias — are the
//! table beside this one ([`super::published_windows_container_images`]).

use std::collections::BTreeMap;

use super::images_and_zone_facts::published_amazon_image;
use super::{
    ImageSpec, BOOT_MODE_LEGACY_BIOS, BOOT_MODE_UEFI, BOOT_MODE_UEFI_PREFERRED,
    IMAGE_PLATFORM_WINDOWS, IMAGE_TPM_SUPPORT_V2, PLATFORM_DETAILS_WINDOWS,
    USAGE_OPERATION_WINDOWS, WINDOWS_ROOT_DEVICE_NAME, WINDOWS_ROOT_VOLUME_SIZE,
};

/// The level of the public `aws/service/` namespace Amazon publishes its Windows AMI aliases
/// at.
pub const WINDOWS_ALIAS_NAMESPACE: &str = "/aws/service/ami-windows-latest";

/// The build date every Windows Server row of the catalog was published on, carried by its
/// name — `Windows_Server-…-<build date>` — as well as by its `CreationDate`, so the two
/// cannot disagree.
pub(super) const WINDOWS_BUILD_DATE: &str = "2024.11.13";

/// That same day, as the date part of the `CreationDate` each row reports.
pub(super) const WINDOWS_BUILD_DAY: &str = "2024-11-13";

/// The localization every release of the catalog publishes its whole edition set in: Amazon
/// publishes a parameter per localization, and the English builds are the ones every edition
/// is published in.
const WINDOWS_LOCALE: &str = "English";

/// That one localization, as the list a grid of English-only families publishes in.
const ENGLISH_ONLY: &[&str] = &[WINDOWS_LOCALE];

/// The installation option of a build that carries the Desktop Experience, as its name and
/// its description spell it.
const WINDOWS_OPTION_FULL: &str = "Full";

/// The installation option of a build with no desktop — Windows Server Core.
const WINDOWS_OPTION_CORE: &str = "Core";

/// The name prefix of the NitroTPM-preconfigured build of a family: Amazon publishes one per
/// Windows AMI family under this prefix, "configured for NitroTPM support", which is the AMI
/// a client launches to use the virtual trusted platform module ("NitroTPM", Amazon EC2 User
/// Guide).
const WINDOWS_TPM_PREFIX: &str = "TPM-";

/// The name prefix of the build published to boot the LEGACY BIOS rather than UEFI, which is
/// what a workload that cannot boot UEFI launches.
const WINDOWS_BIOS_PREFIX: &str = "BIOS-";

/// The name prefix of the build that ships EC2Launch v2 in place of the launch agent the
/// release shipped with — published for the releases whose base build still carries the older
/// agent.
const WINDOWS_EC2LAUNCH_V2_PREFIX: &str = "EC2LaunchV2-";

/// The localizations Amazon publishes a base image of for the releases it publishes its whole
/// localization set for.
const WINDOWS_LANGUAGES: &[&str] = &[
    "Chinese_Simplified",
    "Chinese_Traditional",
    "Czech",
    "Dutch",
    "French",
    "German",
    "Hungarian",
    "Italian",
    "Japanese",
    "Korean",
    "Polish",
    "Portuguese_Brazil",
    "Portuguese_Portugal",
    "Russian",
    "Spanish",
    "Swedish",
    "Turkish",
];

/// The localizations the newest release publishes a base image of, which is a subset of the
/// set the older releases publish.
const WINDOWS_LANGUAGES_2025: &[&str] = &[
    "Chinese_Simplified",
    "Chinese_Traditional",
    "French",
    "German",
    "Japanese",
    "Korean",
];

/// The localizations a release publishes a SQL Server build of beside English.
const WINDOWS_SQL_LANGUAGES: &[&str] = &["Japanese"];

/// The localizations the newest release publishes a SQL Server build of beside English.
const WINDOWS_SQL_LANGUAGES_2025: &[&str] = &["Japanese", "Korean"];

/// One EDITION of a Windows Server family: what the published name carries after the
/// localization, and what that names about the build.
#[derive(Debug, Clone, Copy)]
struct WindowsEdition {
    /// The part of a published name that follows the localization — `Full-Base`,
    /// `Core-Base`, `Full-SQL_2019_Enterprise`, `STIG-Full`.
    name: &'static str,
    /// The installation option the build is made with, which its description names.
    option: &'static str,
    /// The SQL Server release and edition the build ships preinstalled, as its description
    /// names them, or `None` for a build that ships none.
    sql: Option<(&'static str, &'static str)>,
    /// Whether the build is the STIG-hardened one ("Amazon EC2 Windows Server AMIs for STIG
    /// compliance", Amazon EC2 User Guide), whose name carries `STIG` where another carries
    /// the extra it ships.
    stig: bool,
}

/// The base build of a family in one installation option: the operating system and nothing
/// preinstalled beside it.
const fn base(name: &'static str, option: &'static str) -> WindowsEdition {
    WindowsEdition {
        name,
        option,
        sql: None,
        stig: false,
    }
}

/// The STIG-hardened build of a family in one installation option.
const fn stig(name: &'static str, option: &'static str) -> WindowsEdition {
    WindowsEdition {
        name,
        option,
        sql: None,
        stig: true,
    }
}

/// A build that ships `edition` of SQL Server `release` preinstalled, which Amazon publishes
/// in the Desktop Experience option only.
const fn sql(
    name: &'static str,
    release: &'static str,
    edition: &'static str,
) -> WindowsEdition {
    WindowsEdition {
        name,
        option: WINDOWS_OPTION_FULL,
        sql: Some((release, edition)),
        stig: false,
    }
}

/// The base build with the Desktop Experience.
const FULL_BASE: WindowsEdition = base("Full-Base", WINDOWS_OPTION_FULL);

/// The base build with no desktop.
const CORE_BASE: WindowsEdition = base("Core-Base", WINDOWS_OPTION_CORE);

/// The STIG-hardened build with the Desktop Experience.
const STIG_FULL: WindowsEdition = stig("STIG-Full", WINDOWS_OPTION_FULL);

/// The STIG-hardened build with no desktop.
const STIG_CORE: WindowsEdition = stig("STIG-Core", WINDOWS_OPTION_CORE);

/// The SQL Server 2017 builds, one per edition Amazon publishes an image of.
const SQL_2017_ENTERPRISE: WindowsEdition =
    sql("Full-SQL_2017_Enterprise", "2017", "Enterprise");
/// See [`SQL_2017_ENTERPRISE`].
const SQL_2017_EXPRESS: WindowsEdition = sql("Full-SQL_2017_Express", "2017", "Express");
/// See [`SQL_2017_ENTERPRISE`].
const SQL_2017_STANDARD: WindowsEdition = sql("Full-SQL_2017_Standard", "2017", "Standard");
/// See [`SQL_2017_ENTERPRISE`].
const SQL_2017_WEB: WindowsEdition = sql("Full-SQL_2017_Web", "2017", "Web");

/// The SQL Server 2019 builds.
const SQL_2019_ENTERPRISE: WindowsEdition =
    sql("Full-SQL_2019_Enterprise", "2019", "Enterprise");
/// See [`SQL_2019_ENTERPRISE`].
const SQL_2019_EXPRESS: WindowsEdition = sql("Full-SQL_2019_Express", "2019", "Express");
/// See [`SQL_2019_ENTERPRISE`].
const SQL_2019_STANDARD: WindowsEdition = sql("Full-SQL_2019_Standard", "2019", "Standard");
/// See [`SQL_2019_ENTERPRISE`].
const SQL_2019_WEB: WindowsEdition = sql("Full-SQL_2019_Web", "2019", "Web");

/// The SQL Server 2022 builds.
const SQL_2022_ENTERPRISE: WindowsEdition =
    sql("Full-SQL_2022_Enterprise", "2022", "Enterprise");
/// See [`SQL_2022_ENTERPRISE`].
const SQL_2022_EXPRESS: WindowsEdition = sql("Full-SQL_2022_Express", "2022", "Express");
/// See [`SQL_2022_ENTERPRISE`].
const SQL_2022_STANDARD: WindowsEdition = sql("Full-SQL_2022_Standard", "2022", "Standard");
/// See [`SQL_2022_ENTERPRISE`].
const SQL_2022_WEB: WindowsEdition = sql("Full-SQL_2022_Web", "2022", "Web");

/// The SQL Server 2025 builds: the newest release, published in the three editions the
/// catalog holds an image of.
const SQL_2025_ENTERPRISE: WindowsEdition =
    sql("Full-SQL_2025_Enterprise", "2025", "Enterprise");
/// See [`SQL_2025_ENTERPRISE`].
const SQL_2025_EXPRESS: WindowsEdition = sql("Full-SQL_2025_Express", "2025", "Express");
/// See [`SQL_2025_ENTERPRISE`].
const SQL_2025_STANDARD: WindowsEdition = sql("Full-SQL_2025_Standard", "2025", "Standard");

/// The editions the newest release publishes in English: the base and hardened builds, and
/// the SQL Server releases it ships.
const ENGLISH_2025_EDITIONS: &[WindowsEdition] = &[
    FULL_BASE,
    CORE_BASE,
    STIG_FULL,
    STIG_CORE,
    SQL_2022_ENTERPRISE,
    SQL_2022_EXPRESS,
    SQL_2022_STANDARD,
    SQL_2022_WEB,
    SQL_2025_ENTERPRISE,
    SQL_2025_EXPRESS,
    SQL_2025_STANDARD,
];

/// The editions the 2022 and 2019 releases publish in English.
const ENGLISH_SQL_2017_TO_2022_EDITIONS: &[WindowsEdition] = &[
    FULL_BASE,
    CORE_BASE,
    STIG_FULL,
    STIG_CORE,
    SQL_2017_ENTERPRISE,
    SQL_2017_EXPRESS,
    SQL_2017_STANDARD,
    SQL_2017_WEB,
    SQL_2019_ENTERPRISE,
    SQL_2019_EXPRESS,
    SQL_2019_STANDARD,
    SQL_2019_WEB,
    SQL_2022_ENTERPRISE,
    SQL_2022_EXPRESS,
    SQL_2022_STANDARD,
    SQL_2022_WEB,
];

/// The editions the oldest release publishes in English: the SQL Server releases it supports
/// stop at 2019.
const ENGLISH_2016_EDITIONS: &[WindowsEdition] = &[
    FULL_BASE,
    CORE_BASE,
    STIG_FULL,
    STIG_CORE,
    SQL_2017_ENTERPRISE,
    SQL_2017_EXPRESS,
    SQL_2017_STANDARD,
    SQL_2017_WEB,
    SQL_2019_ENTERPRISE,
    SQL_2019_EXPRESS,
    SQL_2019_STANDARD,
    SQL_2019_WEB,
];

/// The SQL Server editions a localized build is published in: the Express edition is
/// published in English only.
const LOCALIZED_SQL_2017_TO_2022_EDITIONS: &[WindowsEdition] = &[
    SQL_2017_ENTERPRISE,
    SQL_2017_STANDARD,
    SQL_2017_WEB,
    SQL_2019_ENTERPRISE,
    SQL_2019_STANDARD,
    SQL_2019_WEB,
    SQL_2022_ENTERPRISE,
    SQL_2022_STANDARD,
    SQL_2022_WEB,
];

/// The same for the oldest release.
const LOCALIZED_SQL_2017_TO_2019_EDITIONS: &[WindowsEdition] = &[
    SQL_2017_ENTERPRISE,
    SQL_2017_STANDARD,
    SQL_2017_WEB,
    SQL_2019_ENTERPRISE,
    SQL_2019_STANDARD,
    SQL_2019_WEB,
];

/// The same for the newest release, which publishes its own SQL Server release only.
const LOCALIZED_SQL_2025_EDITIONS: &[WindowsEdition] =
    &[SQL_2025_ENTERPRISE, SQL_2025_STANDARD];

/// The base build in both installation options, which is what a prefixed grid publishes.
const BOTH_BASE_EDITIONS: &[WindowsEdition] = &[FULL_BASE, CORE_BASE];

/// One GRID of published Windows families: every (localization, edition) pair of one release
/// published under one name prefix.
#[derive(Debug, Clone, Copy)]
struct PublishedGrid {
    /// What a published name of this grid carries before `Windows_Server-`: the empty string
    /// for the family itself, and the prefix of a build published with a boot configuration
    /// or a launch agent of its own.
    prefix: &'static str,
    /// The Windows Server release its builds are of.
    release: &'static str,
    /// The localizations it publishes each of its editions in.
    languages: &'static [&'static str],
    /// The editions it publishes in each of those localizations.
    editions: &'static [WindowsEdition],
}

/// Every Windows family grid the catalog publishes.
///
/// Read as one population: the English grid of a release publishes its whole edition set, the
/// localized grid publishes the base build in each language that release is localized into,
/// the localized SQL grid publishes the SQL Server builds those languages are published in,
/// and a prefixed grid publishes the builds Amazon publishes with that boot configuration or
/// launch agent. A release publishes a grid only where Amazon publishes one of it: the
/// NitroTPM builds are published for the releases that support the module, the legacy-BIOS
/// builds for the newest release, whose base build boots UEFI, and the EC2Launch v2 builds
/// for the releases whose base build still ships the older launch agent.
const WINDOWS_GRIDS: &[PublishedGrid] = &[
    PublishedGrid {
        prefix: "",
        release: "2025",
        languages: ENGLISH_ONLY,
        editions: ENGLISH_2025_EDITIONS,
    },
    PublishedGrid {
        prefix: "",
        release: "2025",
        languages: WINDOWS_LANGUAGES_2025,
        editions: &[FULL_BASE],
    },
    PublishedGrid {
        prefix: "",
        release: "2025",
        languages: WINDOWS_SQL_LANGUAGES_2025,
        editions: LOCALIZED_SQL_2025_EDITIONS,
    },
    PublishedGrid {
        prefix: WINDOWS_TPM_PREFIX,
        release: "2025",
        languages: ENGLISH_ONLY,
        editions: &[
            FULL_BASE,
            CORE_BASE,
            STIG_FULL,
            STIG_CORE,
            SQL_2025_ENTERPRISE,
            SQL_2025_STANDARD,
        ],
    },
    PublishedGrid {
        prefix: WINDOWS_BIOS_PREFIX,
        release: "2025",
        languages: ENGLISH_ONLY,
        editions: BOTH_BASE_EDITIONS,
    },
    PublishedGrid {
        prefix: "",
        release: "2022",
        languages: ENGLISH_ONLY,
        editions: ENGLISH_SQL_2017_TO_2022_EDITIONS,
    },
    PublishedGrid {
        prefix: "",
        release: "2022",
        languages: WINDOWS_LANGUAGES,
        editions: &[FULL_BASE],
    },
    PublishedGrid {
        prefix: "",
        release: "2022",
        languages: WINDOWS_SQL_LANGUAGES,
        editions: LOCALIZED_SQL_2017_TO_2022_EDITIONS,
    },
    PublishedGrid {
        prefix: WINDOWS_TPM_PREFIX,
        release: "2022",
        languages: ENGLISH_ONLY,
        editions: &[
            FULL_BASE,
            CORE_BASE,
            STIG_FULL,
            STIG_CORE,
            SQL_2022_ENTERPRISE,
            SQL_2022_STANDARD,
        ],
    },
    PublishedGrid {
        prefix: "",
        release: "2019",
        languages: ENGLISH_ONLY,
        editions: ENGLISH_SQL_2017_TO_2022_EDITIONS,
    },
    PublishedGrid {
        prefix: "",
        release: "2019",
        languages: WINDOWS_LANGUAGES,
        editions: &[FULL_BASE],
    },
    PublishedGrid {
        prefix: "",
        release: "2019",
        languages: WINDOWS_SQL_LANGUAGES,
        editions: LOCALIZED_SQL_2017_TO_2022_EDITIONS,
    },
    PublishedGrid {
        prefix: WINDOWS_TPM_PREFIX,
        release: "2019",
        languages: ENGLISH_ONLY,
        editions: &[FULL_BASE, CORE_BASE, SQL_2019_ENTERPRISE, SQL_2019_STANDARD],
    },
    PublishedGrid {
        prefix: WINDOWS_EC2LAUNCH_V2_PREFIX,
        release: "2019",
        languages: ENGLISH_ONLY,
        editions: BOTH_BASE_EDITIONS,
    },
    PublishedGrid {
        prefix: "",
        release: "2016",
        languages: ENGLISH_ONLY,
        editions: ENGLISH_2016_EDITIONS,
    },
    PublishedGrid {
        prefix: "",
        release: "2016",
        languages: WINDOWS_LANGUAGES,
        editions: &[FULL_BASE],
    },
    PublishedGrid {
        prefix: "",
        release: "2016",
        languages: WINDOWS_SQL_LANGUAGES,
        editions: LOCALIZED_SQL_2017_TO_2019_EDITIONS,
    },
    PublishedGrid {
        prefix: WINDOWS_TPM_PREFIX,
        release: "2016",
        languages: ENGLISH_ONLY,
        editions: BOTH_BASE_EDITIONS,
    },
    PublishedGrid {
        prefix: WINDOWS_EC2LAUNCH_V2_PREFIX,
        release: "2016",
        languages: ENGLISH_ONLY,
        editions: BOTH_BASE_EDITIONS,
    },
];

/// The time of day the base English builds of each release were published at, as the
/// `CreationDate` of every build of that family carries it: `(release, edition name, time of
/// day)`.
///
/// A family's builds are published in ONE publication, minutes apart from the families beside
/// them, so the instant is a fact of the (release, localization, edition) family rather than
/// of the prefix a build of it carries — the NitroTPM, legacy-BIOS and EC2Launch v2 builds of
/// a family are published with the family itself. These are the instants the recorded catalog
/// reports for the base English families, which are the LAST families of the day's
/// publication: a client that resolves a release by its name pattern and takes the newest
/// `CreationDate` of the matches is asking for that release's base build, so every other
/// family of the grid is published before them, in the window that opens at
/// [`WINDOWS_PUBLICATION_WINDOW_SECONDS`].
const WINDOWS_BASE_BUILD_TIMES: &[(&str, &str, &str)] = &[
    ("2025", "Full-Base", "07:34:55"),
    ("2025", "Core-Base", "07:29:41"),
    ("2022", "Full-Base", "07:36:19"),
    ("2022", "Core-Base", "07:31:02"),
    ("2019", "Full-Base", "07:27:14"),
    ("2019", "Core-Base", "07:22:50"),
    ("2016", "Full-Base", "07:19:33"),
    ("2016", "Core-Base", "07:15:08"),
];

/// The second of the build day the publication of the families the recorded catalog pins no
/// instant for opens at — 04:00:00, far enough before every instant
/// [`WINDOWS_BASE_BUILD_TIMES`] holds that the whole grid is published before the base
/// families and no family of it can come to carry a base family's instant.
const WINDOWS_PUBLICATION_WINDOW_SECONDS: u32 = 4 * 60 * 60;

/// How many seconds apart those families are published, which is what makes each of them
/// carry an instant of its own.
const WINDOWS_PUBLICATION_STEP_SECONDS: u32 = 17;

/// The published name of one build:
/// `[<prefix>]Windows_Server-<release>-<localization>-<edition>-<build date>`.
pub(super) fn windows_image_name(family: &str) -> String {
    format!("{family}-{WINDOWS_BUILD_DATE}")
}

/// The family a build belongs to, which is its published name with the build date dropped out
/// of it — and the leaf its public parameter is published under.
fn windows_family(
    prefix: &str,
    release: &str,
    language: &str,
    edition: &WindowsEdition,
) -> String {
    format!(
        "{prefix}Windows_Server-{release}-{language}-{}",
        edition.name
    )
}

/// The public parameter name a family's current build is published under:
/// `/aws/service/ami-windows-latest/<family>`.
pub fn windows_parameter_name(family: &str) -> String {
    format!("{WINDOWS_ALIAS_NAMESPACE}/{family}")
}

/// The public parameter the current base build of `release` in `option` is published under,
/// in the NitroTPM form or the plain one — the two forms every reader of this catalog resolves
/// a Windows base image through.
pub fn windows_ami_parameter_name(release: &str, option: &str, tpm: bool) -> String {
    let prefix = if tpm { WINDOWS_TPM_PREFIX } else { "" };
    let edition = if option == WINDOWS_OPTION_CORE {
        CORE_BASE
    } else {
        FULL_BASE
    };
    windows_parameter_name(&windows_family(prefix, release, WINDOWS_LOCALE, &edition))
}

/// What a build's description names beyond its release, option and localization: the SQL
/// Server edition it ships, the STIG hardening, and what its prefix publishes it with.
fn published_extras(prefix: &str, edition: &WindowsEdition) -> String {
    let mut extras = String::new();
    if let Some((release, sql_edition)) = edition.sql {
        extras.push_str(&format!(" with SQL Server {release} {sql_edition}"));
    }
    if edition.stig {
        extras.push_str(" STIG-compliant");
    }
    match prefix {
        WINDOWS_TPM_PREFIX => extras.push_str(" with NitroTPM"),
        WINDOWS_BIOS_PREFIX => extras.push_str(" with Legacy BIOS boot"),
        WINDOWS_EC2LAUNCH_V2_PREFIX => extras.push_str(" with EC2Launch v2"),
        _ => {}
    }
    extras
}

/// Every Windows Server build of the published catalog, one per family the grids
/// ([`WINDOWS_GRIDS`]) publish.
///
/// Each is a public, Amazon-owned image like every other row of
/// [`super::published_image_specs`], and carries what a LAUNCH of it has to satisfy rather
/// than only the name: the Windows billing pair ("the platform details associated with the
/// billing code of the AMI"), the root device a Windows build boots from and its size, and —
/// for a NitroTPM build — the `TpmSupport` value `TpmSupportValues` publishes together with
/// the `uefi` boot mode NitroTPM is offered to a UEFI-booting AMI only with. The legacy-BIOS
/// build of a family boots `legacy-bios`, which is what its name publishes it for.
pub fn published_windows_server_specs() -> Vec<ImageSpec> {
    // The instant each (release, localization, edition) family was published at, assigned as
    // the grids are walked so that every build of one family — the plain one and the prefixed
    // builds published with it — carries that family's own instant.
    let mut published_at: BTreeMap<(&str, &str, &str), String> = BTreeMap::new();
    let mut specs = Vec::new();
    for grid in WINDOWS_GRIDS {
        for language in grid.languages {
            for edition in grid.editions {
                let family = windows_family(grid.prefix, grid.release, language, edition);
                // The position the family takes in the publication window, where its instant
                // is not one the recorded catalog pins.
                let position = published_at.len();
                let time_of_day = published_at
                    .entry((grid.release, language, edition.name))
                    .or_insert_with(|| {
                        family_time_of_day(grid.release, language, edition.name, position)
                    })
                    .clone();
                let tpm = grid.prefix == WINDOWS_TPM_PREFIX;
                specs.push(ImageSpec {
                    description: format!(
                        "Microsoft Windows Server {} {} Locale {language}{} AMI provided by \
                         Amazon",
                        grid.release,
                        edition.option,
                        published_extras(grid.prefix, edition),
                    ),
                    platform: Some(IMAGE_PLATFORM_WINDOWS.to_string()),
                    platform_details: PLATFORM_DETAILS_WINDOWS.to_string(),
                    usage_operation: USAGE_OPERATION_WINDOWS.to_string(),
                    boot_mode: Some(
                        match grid.prefix {
                            WINDOWS_TPM_PREFIX => BOOT_MODE_UEFI,
                            WINDOWS_BIOS_PREFIX => BOOT_MODE_LEGACY_BIOS,
                            _ => BOOT_MODE_UEFI_PREFERRED,
                        }
                        .to_string(),
                    ),
                    tpm_support: tpm.then(|| IMAGE_TPM_SUPPORT_V2.to_string()),
                    root_device_name: WINDOWS_ROOT_DEVICE_NAME.to_string(),
                    root_volume_size: WINDOWS_ROOT_VOLUME_SIZE,
                    public_ssm_parameter_name: Some(windows_parameter_name(&family)),
                    ..published_amazon_image(
                        &windows_image_name(&family),
                        "x86_64",
                        &format!("{WINDOWS_BUILD_DAY}T{time_of_day}.000Z"),
                    )
                });
            }
        }
    }
    specs
}

/// The time of day the family of `release`, `language` and `edition` was published at: the
/// instant the recorded catalog pins for a base English family, and otherwise the
/// `position`-th instant of the publication window the rest of the grid was published in.
fn family_time_of_day(
    release: &str,
    language: &str,
    edition: &str,
    position: usize,
) -> String {
    if language == WINDOWS_LOCALE {
        if let Some((_, _, time_of_day)) =
            WINDOWS_BASE_BUILD_TIMES.iter().find(|(held_release, held_edition, _)| {
                *held_release == release && *held_edition == edition
            })
        {
            return (*time_of_day).to_string();
        }
    }
    published_time_of_day(
        WINDOWS_PUBLICATION_WINDOW_SECONDS,
        position,
        WINDOWS_PUBLICATION_STEP_SECONDS,
    )
}

/// The time of day of the build published `position` steps of `step_seconds` into the
/// publication window that opens `window_seconds` into the build day, as the `HH:MM:SS` a
/// `CreationDate` carries.
///
/// The one rendering of a published Windows build's time of day, so the families of this
/// table and the container-host families published beside them
/// ([`super::published_windows_container_images`]) cannot spell one two ways.
pub(super) fn published_time_of_day(
    window_seconds: u32,
    position: usize,
    step_seconds: u32,
) -> String {
    let second = window_seconds.saturating_add(
        step_seconds.saturating_mul(u32::try_from(position).unwrap_or_default()),
    );
    format!(
        "{:02}:{:02}:{:02}",
        second / 3_600,
        (second / 60) % 60,
        second % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No family is published twice, and every published name opens with the family its
    /// parameter is published under — the two invariants a client enumerating the namespace
    /// reads it by.
    #[test]
    fn every_published_family_is_published_once_under_its_own_name() {
        let specs = published_windows_server_specs();
        let mut families: Vec<String> = Vec::new();
        for spec in &specs {
            let parameter = spec
                .public_ssm_parameter_name
                .clone()
                .unwrap_or_else(|| panic!("case {:?}: every build names its parameter", spec.name));
            let family = parameter
                .strip_prefix(&format!("{WINDOWS_ALIAS_NAMESPACE}/"))
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected a parameter under {WINDOWS_ALIAS_NAMESPACE}, got \
                         {parameter:?}",
                        spec.name
                    )
                })
                .to_string();
            assert_eq!(
                spec.name,
                windows_image_name(&family),
                "case {family:?}: expected the build of the family to be named for it, got {:?}",
                spec.name
            );
            families.push(family);
        }
        let held = families.len();
        families.sort();
        families.dedup();
        assert_eq!(
            families.len(),
            held,
            "expected every published family to be distinct, got {} of {held}",
            families.len()
        );
    }

    /// Every build of ONE family carries that family's publication instant, whichever prefix
    /// it is published under — the NitroTPM build of a family beside the family itself.
    #[test]
    fn a_familys_builds_are_published_at_one_instant() {
        let specs = published_windows_server_specs();
        let creation_date = |name: &str| {
            specs
                .iter()
                .find(|spec| spec.name == name)
                .unwrap_or_else(|| panic!("case {name:?}: the catalog must publish that build"))
                .creation_date
                .clone()
        };
        for (release, edition) in [("2022", "Full-Base"), ("2025", "Core-Base")] {
            let plain = format!("Windows_Server-{release}-English-{edition}-{WINDOWS_BUILD_DATE}");
            let case = plain.clone();
            let with_tpm = format!("{WINDOWS_TPM_PREFIX}{plain}");
            assert_eq!(
                creation_date(&plain),
                creation_date(&with_tpm),
                "case {case:?}: a family's builds are published at one instant"
            );
        }
    }
}
