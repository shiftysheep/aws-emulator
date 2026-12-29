// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier of a `.../methods/{httpMethod}/integration[/responses/{statusCode}]`
//! address a refusal names when the address resolves to nothing.
//!
//! A refusal names THE RECORD THE CALL ITSELF HAD TO FIND — the deepest record of the address
//! the call does not create for itself — so a caller reads off the sentence which record is
//! missing for the call it tried:
//!
//! * the resource above every method is resolved first and reported as the resource;
//! * a call that needs the INTEGRATION to stand (its own read and patch, and every call on one
//!   of its integration responses) is refused with the integration ([`NO_SUCH_INTEGRATION`])
//!   whenever no integration stands at the address — whether the method's slot is empty or the
//!   verb names no method of the resource at all, since the integration is the record it could
//!   not produce either way;
//! * a call whose own target IS the method (the method record, one of its method responses, a
//!   simulated invocation) and a call that WRITES the method's integration slot
//!   (`PutIntegration` attaches one, `DeleteIntegration` clears it) need the METHOD and not the
//!   integration, so a verb that names no method of the resource is reported as the method
//!   ([`NO_SUCH_METHOD`]);
//! * and the `statusCode` half below the integration is reported as the status code once the
//!   integration stands.
//!
//! Shared by every call addressed at a method, at an integration or at one of its integration
//! responses, so each one resolves the chain the same way and states the same sentence for the
//! same unresolvable record.
//!
//! TWO RECORDINGS DISAGREE about the rows where the method is ABSENT, and this module follows
//! the behavioral one: see
//! `issues/things-that-do-not-work/20261226T000000Z-apigateway-getintegration-404-wording-on-an-imported-api-conflicts.md`
//! for both citations, the open question and what would settle it. Until a recording pins the
//! CONDITION the two differ on rather than the operation, this wording is not to be flipped:
//! the reverse choice re-files three behavioral checks and closes nothing.

use super::*;

impl ResourceEntry {
    /// The method stored under the verb the request spelled, however the caller's own call is
    /// refused when there is none.
    ///
    /// The ONE place this address's method half is resolved: a method's verb is an IDENTIFIER
    /// resolved exactly as the request spelled it ([`crate::ops::put_method::method_key`]), so
    /// a verb outside the catalog — or one of them in another letter case — names no method
    /// here, and the four public lookups below cannot drift on that.
    fn stored_method(&self, http_method: &str) -> Option<&MethodEntry> {
        self.methods
            .get(&crate::ops::put_method::method_key(http_method))
    }

    /// [`Self::stored_method`] for a call that writes what it finds.
    fn stored_method_mut(&mut self, http_method: &str) -> Option<&mut MethodEntry> {
        self.methods
            .get_mut(&crate::ops::put_method::method_key(http_method))
    }

    /// The method a `.../methods/{httpMethod}` address names on this resource, or the
    /// sentence that address is refused with.
    ///
    /// For a call that needs THE METHOD: its own target is the method record, one of that
    /// method's responses or a simulated invocation of it. A call that needs the method's
    /// INTEGRATION to stand resolves the same verb through
    /// [`Self::method_of_an_integration`], which reports the integration instead.
    pub fn method(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.stored_method(http_method)
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The same lookup as [`Self::method`], for a call that WRITES on the method it needs —
    /// one of its method responses, or its integration slot (`PutIntegration` attaches one,
    /// `DeleteIntegration` clears it).
    pub fn method_mut(&mut self, http_method: &str) -> Result<&mut MethodEntry, String> {
        self.stored_method_mut(http_method)
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The method a `.../methods/{httpMethod}/integration[/responses/{statusCode}]` address
    /// names, for a call that needs that method's INTEGRATION to already stand.
    ///
    /// The record such a call had to find is the integration, so a verb naming no method of
    /// the resource is reported as the INTEGRATION and not as the method: the slot being
    /// empty and the method being absent leave the caller the same record to create, and the
    /// method is named only by the calls that need the method itself ([`Self::method`]).
    /// The empty slot below a method that does stand says the same sentence
    /// ([`MethodEntry::integration`]), so one unreadable integration is reported one way.
    pub fn method_of_an_integration(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.stored_method(http_method)
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::method_of_an_integration`], for a call that WRITES through
    /// the integration it needs — one of that integration's responses, or a patch of the
    /// integration itself.
    pub fn method_of_an_integration_mut(
        &mut self,
        http_method: &str,
    ) -> Result<&mut MethodEntry, String> {
        self.stored_method_mut(http_method)
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}

impl MethodEntry {
    /// The integration this method carries, or the sentence an address below an empty slot
    /// is refused with.
    ///
    /// An integration carries no identifier of its own — it is the ONE record the method
    /// holds — so the slot being empty is what makes it absent, and a call that needs it
    /// reports exactly that, the same sentence it reports for a verb that names no method at
    /// all ([`ResourceEntry::method_of_an_integration`]).
    pub fn integration(&self) -> Result<&GetIntegrationOutput, String> {
        self.integration
            .as_ref()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::integration`], for a call that WRITES through the
    /// integration — one of its integration responses.
    pub fn integration_mut(&mut self) -> Result<&mut GetIntegrationOutput, String> {
        self.integration
            .as_mut()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}
