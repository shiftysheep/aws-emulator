// SPDX-License-Identifier: CC0-1.0

//! What this account's CONCURRENCY and its storage are spent on: the figures
//! `GetAccountSettings` reports and the ones a reservation is weighed against, each
//! computed from the functions and the allocations this store holds.
//!
//! Split out of `super`'s file so that file stays inside the project's length limit; the
//! records they are computed from are declared there.

use super::*;

impl ComAmazonawsLambdaAwsgirapiserviceState {
    /// `AccountUsage`: "The number of functions and amount of storage in use", computed
    /// from the functions this store holds.
    ///
    /// `FunctionCount` is "The number of Lambda functions", so it counts functions rather
    /// than their versions. `TotalCodeSize` is "The amount of storage space, in bytes,
    /// that's being used by deployment packages and layer archives": each published
    /// version keeps its own package, and AWS counts every one of them against the code
    /// storage quota, so the sum covers `$LATEST` and each published version. Every
    /// published layer version's archive is the other term that sentence names.
    #[must_use]
    pub fn account_usage(&self) -> AccountUsage {
        let package_code_size = self
            .functions
            .values()
            .flat_map(|function| {
                std::iter::once(function.config.code_size).chain(
                    function
                        .versions
                        .values()
                        .map(|published| published.config.code_size),
                )
            })
            .fold(0i64, i64::saturating_add);
        let archive_code_size = self
            .layers
            .values()
            .flat_map(|layer| layer.versions.values().map(|version| version.code_size))
            .fold(0i64, i64::saturating_add);
        let total_code_size = package_code_size.saturating_add(archive_code_size);
        AccountUsage {
            total_code_size,
            function_count: i64::try_from(self.functions.len()).unwrap_or(i64::MAX),
        }
    }

    /// The concurrency the stored functions reserve, leaving out the one function
    /// `exclude` names when it names one.
    ///
    /// `PutFunctionConcurrency` REPLACES the reservation of the function it addresses, so
    /// a caller checking what a new reservation would leave the account asks for the sum
    /// without that function's current one.
    #[must_use]
    pub fn reserved_concurrency_except(&self, exclude: Option<&str>) -> i32 {
        self.functions
            .iter()
            .filter(|(name, _)| exclude.is_none_or(|excluded| name.as_str() != excluded))
            .filter_map(|(_, function)| function.reserved_concurrent_executions)
            .fold(0i32, i32::saturating_add)
    }

    /// The provisioned concurrency the stored functions have allocated out of the
    /// account's UNRESERVED capacity, leaving out what `exclude` names when it names
    /// something: a function name beside one of its qualifiers leaves out that one
    /// configuration, and a function name beside `None` leaves out every configuration of
    /// that function.
    ///
    /// A function that reserves concurrency allocates its provisioned concurrency out of
    /// that reservation — `PutFunctionConcurrency` "reserves capacity for that
    /// concurrency level", and the reservation is the whole of what the account commits
    /// to that function — so only the functions reserving nothing commit anything here
    /// beyond what [`Self::reserved_concurrency_except`] already counts. That is also why
    /// a caller weighing a NEW reservation for a function leaves out the whole of that
    /// function's provisioned concurrency: the reservation it is weighing is what that
    /// capacity would come out of from then on.
    #[must_use]
    pub fn unreserved_provisioned_concurrency_except(
        &self,
        exclude: Option<(&str, Option<&str>)>,
    ) -> i32 {
        self.functions
            .iter()
            .filter(|(_, function)| function.reserved_concurrent_executions.is_none())
            .filter_map(|(name, function)| {
                let excluded = exclude.filter(|(excluded_name, _)| *excluded_name == name.as_str());
                match excluded {
                    // Every configuration of this function is left out.
                    Some((_, None)) => None,
                    Some((_, Some(qualifier))) => {
                        Some(function.provisioned_concurrency_except(Some(qualifier)))
                    }
                    None => Some(function.provisioned_concurrency_except(None)),
                }
            })
            .fold(0i32, i32::saturating_add)
    }

    /// The concurrency this account has ALLOCATED to individual functions: what every
    /// function reserves, plus the provisioned concurrency allocated on the functions that
    /// reserve none.
    ///
    /// This is the one quantity the account's unreserved capacity is measured against, so
    /// [`Self::account_limit`] reports the limit less this, and an operation that commits
    /// more capacity weighs its documented floor against the same sum with its own
    /// allocation left out.
    #[must_use]
    pub fn allocated_concurrency(&self) -> i32 {
        self.reserved_concurrency_except(None)
            .saturating_add(self.unreserved_provisioned_concurrency_except(None))
    }

    /// Whether any function this account holds is configured with a runtime Lambda no
    /// longer supports.
    ///
    /// A function runs the runtime its configuration names, and a published version keeps
    /// the runtime it froze and still runs when it is invoked, so a deprecated runtime
    /// anywhere among them — the unpublished configuration or any published version — is
    /// one this account still has a function on. A function whose package type is an
    /// image names no runtime at all, so it holds none to be deprecated.
    #[must_use]
    pub fn has_function_with_deprecated_runtime(&self) -> bool {
        self.functions.values().any(|function| {
            std::iter::once(&function.config)
                .chain(function.versions.values().map(|version| &version.config))
                .filter_map(|config| config.runtime.as_deref())
                .any(is_deprecated_runtime)
        })
    }

    /// `AccountLimit`: the account's quotas, with the one limit that is not a constant
    /// computed from the store.
    ///
    /// `UnreservedConcurrentExecutions` is modelled as "The maximum number of
    /// simultaneous function executions, minus the capacity that's reserved for
    /// individual functions with PutFunctionConcurrency", so it is the account's
    /// concurrency limit less every allocation the account has committed to an individual
    /// function — each reservation, and the provisioned concurrency of the functions that
    /// reserve nothing, which is capacity kept initialised for one alias or version and so
    /// is no longer available to a function without a per-function limit (see
    /// [`Self::allocated_concurrency`]). The member is `@range(min: 0)`, so the
    /// subtraction is floored at zero.
    #[must_use]
    pub fn account_limit(&self) -> AccountLimit {
        let allocated = self.allocated_concurrency();
        AccountLimit {
            total_code_size: TOTAL_CODE_SIZE_LIMIT,
            code_size_unzipped: CODE_SIZE_UNZIPPED_LIMIT,
            code_size_zipped: CODE_SIZE_ZIPPED_LIMIT,
            concurrent_executions: CONCURRENT_EXECUTIONS_LIMIT,
            unreserved_concurrent_executions: Some(
                CONCURRENT_EXECUTIONS_LIMIT.saturating_sub(allocated).max(0),
            ),
        }
    }
}
