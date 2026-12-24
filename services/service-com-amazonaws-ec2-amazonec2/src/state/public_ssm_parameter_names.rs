// SPDX-License-Identifier: CC0-1.0

//! THE PUBLIC SYSTEMS MANAGER PARAMETER NAME AN IMAGE REPORTS, and the parameter name it is
//! read back by.
//!
//! "The name of the public Systems Manager parameter that resolves to this AMI, UNDER THE
//! `aws/service/` NAMESPACE" (`Image$PublicSsmParameterName`): what the member carries is the
//! name as it lies in that namespace — `aws/service/<hierarchy>/<leaf>` — while the parameter
//! ITSELF is a name of Parameter Store's hierarchy, which every name below the root carries a
//! leading separator in ("the name of the parameter", `GetParameterRequest$Name`). So the two
//! spellings of one name are the two readings here, and the image record this store keeps and
//! the catalog of parameter names it projects for Parameter Store cannot spell it two ways.
//!
//! AWS publishes some AMIs under MORE than one public name — a family's kernel-pinned name
//! and the version-independent name of the same family, which resolve to the same AMI while
//! that kernel is the family's default, and the Ubuntu releases Canonical publishes under a
//! release's codename as well as its number ([`published_parameter_pairs`], the two tables read
//! as one) — and the
//! member carries ONE name, so the one it carries is the version-independent name of the
//! pair: the name that goes on resolving to the family's current build whichever kernel that
//! build is on, which is what makes the member a name a client can store and keep reading.
//! Every name of the pair still resolves to the image
//! ([`super::ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`]), and the
//! `public-ssm-parameter-name` filter of a describe selects on every one of them — "the name
//! of a public Systems Manager parameter ASSOCIATED WITH the AMI"
//! (`DescribeImagesRequest$Filters`) — so neither name of a pair is a way of asking for the
//! image that the other answers and it does not.

/// The separator a Parameter Store name below the root begins with, and which the namespace
/// the image member reports its name under therefore does not carry.
const NAME_SEPARATOR: char = '/';

/// The name `Image$PublicSsmParameterName` reports for an image AWS publishes the public
/// parameter `parameter_name` for: the name as it lies in the public namespace, under the
/// version-independent name of its family where AWS publishes the image under more than
/// one.
///
/// The ONE place an image record's member is written from a parameter name
/// ([`super::ComAmazonawsEc2Amazonec2State::insert_image`]), so every writer of the catalog —
/// the published families, the metadata hierarchies and the images published beside them —
/// reports the member one way.
pub fn reported_public_ssm_parameter_name(parameter_name: &str) -> String {
    under_namespace(version_independent_parameter_name(parameter_name))
}

/// `parameter_name` as it lies in the public namespace: the name without the leading
/// separator a Parameter Store name below the root carries.
fn under_namespace(parameter_name: &str) -> String {
    parameter_name
        .strip_prefix(NAME_SEPARATOR)
        .unwrap_or(parameter_name)
        .to_string()
}

/// Every published PAIR of public parameter names the catalog carries: `(the name an image's
/// member reports, the other name the same AMI is published under)`.
///
/// Three tables, read as one, because the reason a pair exists is the same either way — AWS
/// publishes one AMI under more than one public name: Amazon's own families under a
/// kernel-pinned name beside the version-independent one ([`super::PUBLIC_SSM_PARAMETER_ALIASES`]),
/// Canonical's Ubuntu releases under the release's codename beside its number
/// ([`super::UBUNTU_PUBLIC_SSM_PARAMETER_ALIASES`]), and Debian's releases the same way
/// ([`super::DEBIAN_PUBLIC_SSM_PARAMETER_ALIASES`]). Every reader of the pairs — which name the
/// member reports, which names a describe's filter selects on, and which names Parameter Store
/// resolves — walks this one iterator, so no catalog can publish a pair one of them does not
/// know about.
pub(super) fn published_parameter_pairs(
) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    super::PUBLIC_SSM_PARAMETER_ALIASES
        .iter()
        .chain(super::UBUNTU_PUBLIC_SSM_PARAMETER_ALIASES)
        .chain(super::DEBIAN_PUBLIC_SSM_PARAMETER_ALIASES)
}

/// Of the public parameters that resolve to ONE AMI, the name that pins no version: the
/// version-independent name Amazon publishes the family's current build under, or
/// `parameter_name` itself for an image published under a single name.
fn version_independent_parameter_name(parameter_name: &str) -> &str {
    published_parameter_pairs()
        .find(|(_, published_as)| *published_as == parameter_name)
        .map_or(parameter_name, |(version_independent, _)| {
            *version_independent
        })
}

/// The Parameter Store name of the public parameter an image reports as `reported`: the name
/// under the public namespace with the leading separator every name below the root carries.
///
/// The one way back from the member to a parameter name, so what Parameter Store publishes
/// ([`super::ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`]) is the name a
/// `GetParameter` or a `resolve:ssm:` reference names and not the namespace-relative form.
pub fn public_ssm_parameter_name_of(reported: &str) -> String {
    if reported.starts_with(NAME_SEPARATOR) {
        reported.to_string()
    } else {
        format!("{NAME_SEPARATOR}{reported}")
    }
}

/// Every public parameter name ASSOCIATED with an image whose member reports `reported`, as
/// the member and the filter of a describe spell them: the name it reports, and the other
/// name of the published pair it belongs to.
///
/// What the `public-ssm-parameter-name` filter selects on: "the name of a public Systems
/// Manager parameter associated with the AMI" (`DescribeImagesRequest$Filters`) is any name
/// that resolves to it, so a family's kernel-pinned name selects the build its
/// version-independent name reports.
pub fn associated_public_ssm_parameter_names(reported: &str) -> Vec<String> {
    let parameter_name = public_ssm_parameter_name_of(reported);
    let mut names = vec![under_namespace(reported)];
    for (version_independent, published_as) in published_parameter_pairs() {
        let other = if *version_independent == parameter_name {
            published_as
        } else if *published_as == parameter_name {
            version_independent
        } else {
            continue;
        };
        let other = under_namespace(other);
        if !names.contains(&other) {
            names.push(other);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The member reports the name under the `aws/service/` namespace — no leading separator
    /// — for a name of every published hierarchy this catalog carries, and the way back is
    /// the parameter's own name.
    #[test]
    fn a_reported_name_is_the_parameter_name_under_the_public_namespace() {
        // Rows: one name per published hierarchy of the catalog, spanning the forms a
        // published name takes — an alias namespace leaf, a Windows family, a deep metadata
        // hierarchy and a name published under no leading separator at all.
        for parameter_name in [
            "/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2",
            "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base",
            "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id",
            "/aws/service/pcs/24.11/al2023/x86_64/latest/ami-id",
            "aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2",
        ] {
            let reported = reported_public_ssm_parameter_name(parameter_name);
            assert!(
                reported.starts_with("aws/service/"),
                "case {parameter_name:?}: expected a name under the aws/service/ namespace, \
                 got {reported:?}"
            );
            assert!(
                !reported.starts_with('/'),
                "case {parameter_name:?}: expected no leading separator, got {reported:?}"
            );
            assert_eq!(
                public_ssm_parameter_name_of(&reported),
                public_ssm_parameter_name_of(parameter_name),
                "case {parameter_name:?}: the way back must be the parameter's own name, got \
                 {reported:?}"
            );
        }
    }

    /// An image Amazon publishes under more than one name reports the version-independent one
    /// of the pair, and both names of the pair stay associated with it.
    ///
    /// The rows are the published pairs themselves, so every one of them is exercised rather
    /// than the family an issue happened to cite.
    #[test]
    fn an_image_published_under_two_names_reports_the_version_independent_one() {
        assert!(
            !super::super::PUBLIC_SSM_PARAMETER_ALIASES.is_empty(),
            "the published catalog must name at least one pair to span"
        );
        for (version_independent, published_as) in super::super::PUBLIC_SSM_PARAMETER_ALIASES {
            let case = format!("{published_as} published beside {version_independent}");
            let reported = reported_public_ssm_parameter_name(published_as);
            assert_eq!(
                reported,
                under_namespace(version_independent),
                "case {case:?}: expected the version-independent name of the pair, got \
                 {reported:?}"
            );
            let associated = associated_public_ssm_parameter_names(&reported);
            for name in [version_independent, published_as] {
                assert!(
                    associated.contains(&under_namespace(name)),
                    "case {case:?}: expected {name:?} among the associated names, got \
                     {associated:?}"
                );
            }
        }
    }

    /// An image published under a SINGLE name reports that name and is associated with it
    /// alone.
    #[test]
    fn an_image_published_under_one_name_is_associated_with_that_name_alone() {
        let parameter_name = "/aws/service/ami-windows-latest/Windows_Server-2019-English-Core-Base";
        let reported = reported_public_ssm_parameter_name(parameter_name);
        assert_eq!(
            associated_public_ssm_parameter_names(&reported),
            vec![under_namespace(parameter_name)],
            "case {parameter_name:?}: expected the one name it is published under, got \
             {reported:?}"
        );
    }
}
