// SPDX-License-Identifier: CC0-1.0

//! The layer versions AWS ITSELF publishes, and the public parameter names they are
//! advertised under.
//!
//! # What this is
//!
//! A function's `Layers` entry is "the ARN of a layer version", and not every layer version
//! a function mounts was published by the account that mounts it: AWS publishes layers of
//! its own into every Region and advertises each one's ARN as an AWS-published public
//! Systems Manager parameter, so a client resolves the ARN by NAME instead of pinning a
//! Region- and version-bound string. Two such layers are published here, each under the
//! hierarchy and in the name form its own publisher advertises it in:
//!
//! * the AWS Parameters and Secrets Lambda Extension (AWS Secrets Manager User Guide, "Use
//!   AWS Secrets Manager secrets in AWS Lambda functions": the extension is added to a
//!   function as a layer whose ARN is read from
//!   `/aws/service/aws-parameters-and-secrets-lambda-extension/<architecture>/latest`);
//! * the AWS Cloud Extensions runtime, the layer that runs the Cloud Extensions Runtime
//!   inside a function's execution environment, advertised under
//!   `/aws/service/aws-cloudextensions/lambda-layer-<architecture>`.
//!
//! Each is published as one build per instruction set architecture, into every Region, so
//! the ARN a parameter resolves to is a version of THIS endpoint's Region.
//!
//! # Where it is held
//!
//! Here, and in one place: the catalog is a published FACT of this endpoint, not a resource
//! anybody created, so it is projected on each read rather than stored
//! ([`published_layer_record`]) — nothing writes it, and two reads of the same name report
//! the same version, the same ARN and the same instant.
//!
//! It is also not among the layers of the account this endpoint serves. Nothing in this
//! account published it, so it is absent from that account's own layer inventory
//! (`ListLayers`, `ListLayerVersions`, and `GetLayerVersion`'s bare `LayerName`, which
//! enumerate and address what the account published); it is reached the way AWS advertises
//! it, by the ARN of the version — the by-ARN read (`GetLayerVersionByArn`) and a function's
//! `Layers`, whose entries the member's own documentation requires to be layer version ARNs.
//!
//! # What a parameter resolves to
//!
//! [`published_layer_parameters`] is the ONE projection Parameter Store reads this catalog
//! through, so the ARN a public parameter resolves to is the very ARN this crate's own reads
//! answer for and a function's `Layers` accepts: the parameter cannot advertise a version
//! Lambda does not serve.

use super::*;

/// The hierarchy of AWS's public parameter namespace the extension's layer ARN is published
/// under, as the guide section in this module's header spells it.
pub const PARAMETERS_AND_SECRETS_EXTENSION_PATH: &str =
    "/aws/service/aws-parameters-and-secrets-lambda-extension";

/// The bare layer name the extension's 64-bit x86 build is published under.
pub const PARAMETERS_AND_SECRETS_EXTENSION_LAYER: &str =
    "AWS-Parameters-and-Secrets-Lambda-Extension";

/// The bare layer name the extension's 64-bit Arm build is published under — a build of its
/// own, because a layer archive carries native code for one instruction set architecture.
pub const PARAMETERS_AND_SECRETS_EXTENSION_ARM_LAYER: &str =
    "AWS-Parameters-and-Secrets-Lambda-Extension-Arm64";

/// The hierarchy of AWS's public parameter namespace the Cloud Extensions runtime layer's ARN
/// is published under.
pub const CLOUD_EXTENSIONS_RUNTIME_PATH: &str = "/aws/service/aws-cloudextensions";

/// The bare layer name the Cloud Extensions runtime's 64-bit x86 build is published under.
pub const CLOUD_EXTENSIONS_RUNTIME_LAYER: &str = "AWS-CloudExtensions-Runtime";

/// The bare layer name the Cloud Extensions runtime's 64-bit Arm build is published under — a
/// build of its own, for the same reason the extension above has one.
pub const CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER: &str = "AWS-CloudExtensions-Runtime-Arm64";

/// The 64-bit Arm architecture, as the model's `Architecture` enum spells it
/// (`crate::ops::types::ARCHITECTURE_VALUES`).
pub const ARM64_ARCHITECTURE: &str = "arm64";

/// The short form of the 64-bit x86 architecture's name — the other spelling of
/// [`DEFAULT_ARCHITECTURE`], which is the enum's own.
pub const X86_ARCHITECTURE_SHORT_FORM: &str = "x86";

/// What a published layer's parameter form stands the ARCHITECTURE level in for
/// ([`PublishedLayer::parameter_form`]).
const ARCHITECTURE_PLACEHOLDER: &str = "{architecture}";

/// The form a publisher that addresses one architecture's NEWEST version below its hierarchy
/// uses: an architecture level, then the level naming the newest version published for it.
const LATEST_OF_ARCHITECTURE_FORM: &str = "{architecture}/latest";

/// The form a publisher that addresses one architecture's build in a single LEAF of its
/// hierarchy uses: the leaf names what is published and the architecture it is built for.
const LAMBDA_LAYER_OF_ARCHITECTURE_FORM: &str = "lambda-layer-{architecture}";

/// The version of a published layer this endpoint publishes.
///
/// AWS republishes a layer of its own whenever it ships a new build, and each Region is at a
/// version of its own; this endpoint publishes ONE build of each, which is that layer's first
/// and only version ([`FIRST_LAYER_VERSION`]) — the version the newest-version level of its
/// hierarchy therefore names.
pub const PUBLISHED_LAYER_VERSION: i64 = FIRST_LAYER_VERSION;

/// When a published layer version was published, which is what a read reports as its
/// `CreatedDate`.
///
/// Reference data rather than a resource of this endpoint: nothing here holds the instant AWS
/// published a build, so the instant reported is the epoch rather than one that would move
/// between two reads of the same version.
pub const PUBLISHED_AT: SystemTime = SystemTime::UNIX_EPOCH;

/// One layer version AWS itself publishes into every Region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedLayer {
    /// The bare layer name AWS publishes it under, which its ARNs carry.
    pub name: &'static str,
    /// The hierarchy of the public parameter namespace it is advertised in.
    pub parameter_path: &'static str,
    /// The architecture levels of that hierarchy which address THIS build.
    ///
    /// A published layer is built for one instruction set architecture and the hierarchy's
    /// architecture level names which, so a build is addressed by the names of its
    /// architecture: the name the `Architecture` enum spells (`ARCHITECTURE_VALUES`) and, for
    /// the 64-bit x86 one of the extension, its short form as well.
    pub parameter_architectures: &'static [&'static str],
    /// The levels BELOW [`Self::parameter_path`] that address one architecture's build, with
    /// [`ARCHITECTURE_PLACEHOLDER`] standing for the level that names the architecture.
    ///
    /// WHICH form a layer is advertised in is published data rather than anything derivable,
    /// so it is held beside the hierarchy it is published in: a publisher addresses the newest
    /// version of an architecture below its own hierarchy its own way.
    pub parameter_form: &'static str,
    /// The instruction set architectures the version declares itself compatible with, from
    /// the same enum.
    pub compatible_architectures: &'static [&'static str],
}

impl PublishedLayer {
    /// The ARN of this layer's published version in `region`.
    #[must_use]
    pub fn version_arn(&self, region: &str) -> String {
        format!(
            "{}:{PUBLISHED_LAYER_VERSION}",
            layer_arn(region, self.name)
        )
    }

    /// Every public parameter name this layer is advertised under: its hierarchy, followed by
    /// the form that publisher addresses one architecture's build in.
    fn parameter_names(&self) -> Vec<String> {
        self.parameter_architectures
            .iter()
            .map(|architecture| {
                format!(
                    "{}/{}",
                    self.parameter_path,
                    self.parameter_form
                        .replace(ARCHITECTURE_PLACEHOLDER, architecture)
                )
            })
            .collect()
    }
}

/// Every layer version AWS itself publishes at this endpoint.
pub const PUBLISHED_LAYERS: &[PublishedLayer] = &[
    PublishedLayer {
        name: PARAMETERS_AND_SECRETS_EXTENSION_LAYER,
        parameter_path: PARAMETERS_AND_SECRETS_EXTENSION_PATH,
        // The 64-bit x86 architecture, under the name the enum spells and its short form.
        parameter_architectures: &[X86_ARCHITECTURE_SHORT_FORM, DEFAULT_ARCHITECTURE],
        parameter_form: LATEST_OF_ARCHITECTURE_FORM,
        compatible_architectures: &[DEFAULT_ARCHITECTURE],
    },
    PublishedLayer {
        name: PARAMETERS_AND_SECRETS_EXTENSION_ARM_LAYER,
        parameter_path: PARAMETERS_AND_SECRETS_EXTENSION_PATH,
        parameter_architectures: &[ARM64_ARCHITECTURE],
        parameter_form: LATEST_OF_ARCHITECTURE_FORM,
        compatible_architectures: &[ARM64_ARCHITECTURE],
    },
    PublishedLayer {
        name: CLOUD_EXTENSIONS_RUNTIME_LAYER,
        parameter_path: CLOUD_EXTENSIONS_RUNTIME_PATH,
        parameter_architectures: &[DEFAULT_ARCHITECTURE],
        parameter_form: LAMBDA_LAYER_OF_ARCHITECTURE_FORM,
        compatible_architectures: &[DEFAULT_ARCHITECTURE],
    },
    PublishedLayer {
        name: CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER,
        parameter_path: CLOUD_EXTENSIONS_RUNTIME_PATH,
        parameter_architectures: &[ARM64_ARCHITECTURE],
        parameter_form: LAMBDA_LAYER_OF_ARCHITECTURE_FORM,
        compatible_architectures: &[ARM64_ARCHITECTURE],
    },
];

/// The layer AWS publishes under the bare name `name`, or `None` for a name it publishes
/// nothing under.
#[must_use]
pub fn published_layer(name: &str) -> Option<&'static PublishedLayer> {
    PUBLISHED_LAYERS.iter().find(|layer| layer.name == name)
}

/// Whether `layer_version_arn` names a published version of the AWS Parameters and Secrets
/// Lambda Extension — the layer whose presence in a function's `Layers` is what RUNS that
/// extension inside the function's execution environment, and so what makes the environment
/// serve the extension's own endpoint
/// ([`crate::state::execution::parameters_secrets_extension`]).
///
/// Read off the layer the ARN NAMES rather than compared against one spelling of it: the
/// extension is published as one build per instruction set architecture
/// ([`PUBLISHED_LAYERS`]) and into every Region, so each build's ARN in each Region names the
/// same extension.
#[must_use]
pub fn names_the_parameters_and_secrets_extension(layer_version_arn: &str) -> bool {
    match parse_layer_version_arn(layer_version_arn) {
        Some(LayerVersionReference::Published { name, .. }) => published_layer(&name)
            .is_some_and(|layer| layer.parameter_path == PARAMETERS_AND_SECRETS_EXTENSION_PATH),
        Some(LayerVersionReference::AwsManaged) | None => false,
    }
}

/// The record of the layer Lambda publishes under `name` in `region`, as the reads report a
/// stored layer — so a published version is reported through [`LayerRecord`]'s own
/// renderings rather than through a second one that could disagree with them.
///
/// One version ([`PUBLISHED_LAYER_VERSION`]) of no archive this endpoint holds bytes for: it
/// therefore reports the sizes and the digest of a version whose bytes are not held, exactly
/// as a version published from an S3 object this emulator does not resolve does. It carries
/// no description, no license and no compatible runtime: an extension layer runs beside any
/// runtime, and a runtime list would say it runs beside only the runtimes listed.
#[must_use]
pub fn published_layer_record(region: &str, name: &str) -> Option<LayerRecord> {
    let published = published_layer(name)?;
    let version = LayerVersionRecord {
        version: PUBLISHED_LAYER_VERSION,
        description: None,
        license_info: None,
        compatible_runtimes: Vec::new(),
        compatible_architectures: published
            .compatible_architectures
            .iter()
            .map(|architecture| (*architecture).to_string())
            .collect(),
        archive: LayerArchiveRecord::default(),
        code_size: 0,
        code_sha256: None,
        signing_profile_version_arn: None,
        created: iso8601(PUBLISHED_AT),
        // AWS publishes this version and no account can grant anything on it here, so it
        // holds no resource-based policy of this account's making.
        policy: None,
    };
    Some(LayerRecord {
        arn: layer_arn(region, published.name),
        region: region.to_string(),
        name: published.name.to_string(),
        latest_version: PUBLISHED_LAYER_VERSION,
        versions: [(PUBLISHED_LAYER_VERSION, version)].into_iter().collect(),
        // AWS publishes this version, so no account's `CreateLayer` created a layer resource
        // for it: it is a name with a version and no layer of this account's making.
        resource: None,
    })
}

/// Whether `layer_version_arn` names a published version of the AWS Cloud Extensions runtime
/// — the layer whose presence in a function's `Layers` is what RUNS that runtime inside the
/// function's execution environment, and so what makes the environment serve the local HTTP
/// interface the runtime publishes for the extensions it loads
/// ([`crate::state::execution::cloud_extensions_runtime`] for an extension this emulator
/// serves with a service of its own, and
/// [`crate::state::execution::cloud_extensions_interface`] for one whose approved calls the
/// runtime performs itself).
///
/// Read off the layer the ARN NAMES, for the reason
/// [`names_the_parameters_and_secrets_extension`] reads its own that way: the runtime is
/// published as one build per instruction set architecture and into every Region, so each
/// build's ARN in each Region names the same runtime.
#[must_use]
pub fn names_the_cloud_extensions_runtime(layer_version_arn: &str) -> bool {
    match parse_layer_version_arn(layer_version_arn) {
        Some(LayerVersionReference::Published { name, .. }) => published_layer(&name)
            .is_some_and(|layer| layer.parameter_path == CLOUD_EXTENSIONS_RUNTIME_PATH),
        Some(LayerVersionReference::AwsManaged) | None => false,
    }
}

/// The report a by-ARN read answers for the published version `version` of `name` in
/// `region`, or `None` when Lambda publishes no such version.
#[must_use]
pub fn published_layer_detail(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    version: i64,
) -> Option<GetLayerVersionOutput> {
    let record = published_layer_record(region, name)?;
    let held = record.versions.get(&version)?;
    Some(record.version_detail(ctx, held))
}

/// The published version `version` of `name` in `region` as a MOUNTED layer of a function's
/// execution environment, or `None` when Lambda publishes no such version.
///
/// The ARN is the published version's own, and both sizes are the ones that version reports:
/// nothing of the request is echoed back as a resolved layer, exactly as a version resolved
/// out of the store is reported from the stored record.
#[must_use]
pub fn published_function_layer(region: &str, name: &str, version: i64) -> Option<FunctionLayer> {
    let record = published_layer_record(region, name)?;
    let held = record.versions.get(&version)?;
    Some(FunctionLayer {
        arn: record.version_arn(held.version),
        code_size: held.code_size,
        uncompressed_code_size: held.unzipped_code_size(),
        // No archive of it is held here, so there are no bytes to mount and no signature of
        // them to have been verified.
        zip_bytes: None,
        signing_profile_version_arn: None,
    })
}

/// Every public Systems Manager parameter the layers AWS publishes are advertised under in
/// `region`, with the layer version ARN each resolves to.
///
/// The ONE projection Parameter Store reads this catalog through (see this module's header).
#[must_use]
pub fn published_layer_parameters(region: &str) -> Vec<(String, String)> {
    PUBLISHED_LAYERS
        .iter()
        .flat_map(|layer| {
            let arn = layer.version_arn(region);
            layer
                .parameter_names()
                .into_iter()
                .map(move |name| (name, arn.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every public parameter this catalog publishes resolves to the ARN of a version
    /// this catalog serves, in the Region the parameter was read in.
    #[test]
    fn every_published_parameter_names_a_served_version() {
        for region in ["us-east-1", "eu-west-1", "ap-southeast-2"] {
            let advertised = published_layer_parameters(region);
            assert!(
                !advertised.is_empty(),
                "case {region:?}: expected the catalog to advertise a parameter, got none"
            );
            for (name, value) in advertised {
                let case = format!("{name} in {region}");
                let served = PUBLISHED_LAYERS
                    .iter()
                    .find(|layer| layer.version_arn(region) == value)
                    .unwrap_or_else(|| {
                        panic!("case {case}: expected a published version's ARN, got {value:?}")
                    });
                assert!(
                    name.starts_with(&format!("{}/", served.parameter_path)),
                    "case {case}: expected the name under the hierarchy {:?} that layer is \
                     published in, got {name:?}",
                    served.parameter_path
                );
                assert!(
                    published_function_layer(region, served.name, PUBLISHED_LAYER_VERSION)
                        .is_some_and(|mounted| mounted.arn == value),
                    "case {case}: expected the advertised version to resolve as a mounted \
                     layer of {value:?}, got {:?}",
                    published_function_layer(region, served.name, PUBLISHED_LAYER_VERSION),
                );
            }
        }
    }

    /// RULE: a published layer is built for one instruction set architecture, and every
    /// architecture level it is addressed by is a name of that architecture.
    #[test]
    fn each_published_layer_declares_one_architecture() {
        for layer in PUBLISHED_LAYERS {
            let case = layer.name;
            assert_eq!(
                layer.compatible_architectures.len(),
                1,
                "case {case:?}: expected one declared architecture, got {:?}",
                layer.compatible_architectures
            );
            let declared = layer.compatible_architectures[0];
            assert!(
                crate::ops::types::ARCHITECTURE_VALUES.contains(&declared),
                "case {case:?}: expected a modelled architecture, got {declared:?}"
            );
            assert!(
                layer
                    .parameter_architectures
                    .iter()
                    .all(|segment| declared.contains(segment)),
                "case {case:?}: expected every architecture level to name {declared:?}, got {:?}",
                layer.parameter_architectures
            );
        }
    }

    /// RULE: a public parameter name is the hierarchy its layer is published in followed by
    /// that publisher's own name form, with the architecture level filled in — so each
    /// publisher of this catalog advertises its builds in the form IT publishes rather than in
    /// one form imposed on all of them, and each architecture's build is addressed separately.
    #[test]
    fn each_publisher_advertises_in_its_own_name_form() {
        // (the layer, the names it is advertised under in one Region)
        let rows: Vec<(&PublishedLayer, Vec<String>)> = PUBLISHED_LAYERS
            .iter()
            .map(|layer| (layer, layer.parameter_names()))
            .collect();
        for (layer, names) in &rows {
            let case = layer.name;
            assert_eq!(
                names.len(),
                layer.parameter_architectures.len(),
                "case {case:?}: expected one name per architecture level, got {names:?}"
            );
            for (architecture, name) in layer.parameter_architectures.iter().zip(names) {
                let expected = format!(
                    "{}/{}",
                    layer.parameter_path,
                    layer
                        .parameter_form
                        .replace(ARCHITECTURE_PLACEHOLDER, architecture)
                );
                assert_eq!(
                    *name, expected,
                    "case {case:?}: expected {architecture:?} to be addressed as {expected:?}, \
                     got {name:?}"
                );
                assert!(
                    !name.contains(ARCHITECTURE_PLACEHOLDER),
                    "case {case:?}: expected the architecture level to be filled in, got \
                     {name:?}"
                );
            }
        }
        // No two published builds share a name, whichever form each is advertised in: a name
        // resolves to ONE layer version.
        let advertised: Vec<&String> = rows.iter().flat_map(|(_, names)| names).collect();
        for (index, name) in advertised.iter().enumerate() {
            assert!(
                !advertised[index + 1..].contains(name),
                "case {name:?}: expected each published name to address one build, got it twice"
            );
        }
    }
}
