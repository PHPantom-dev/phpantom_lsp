//! Methods an interface lacks, looked up on the classes `di.xml` prefers
//! for it.
//!
//! An interface promises only what every implementation has, so
//! `RequestInterface` lacks `getPostValue()`, which the console's request
//! does not have.  What Magento injects for the interface is its
//! preference, though, and code that calls such a method on the interface
//! means the preferred class's.  So a method the interface lacks is looked
//! up on the classes its preferences name, the global one first: it types
//! the call, completes, and leads to its declaration.  It is still not a
//! method the interface promises, so `subtype-members` reports it.
//!
//! Only an interface: a class's own members are what its value has,
//! whatever subclass the container would give.
//!
//! Nor a preference for a deprecated class: Magento keeps it so that the
//! code still asking the container for the interface gets what it used to,
//! while the values it hands out itself are of the class that replaced it
//! (a GraphQL resolver's context is not the `Resolver\Context` the
//! framework's `ContextInterface` is preferred to).

use std::sync::Arc;

use crate::Backend;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::types::{ClassInfo, ClassLikeKind};
use crate::virtual_members::{ResolvedClassCache, resolve_class_fully_maybe_cached};

impl Backend {
    /// The classes the `di.xml` preferences for the interface `class` name,
    /// the global one first, then each area's own, a virtual type standing
    /// for its class, leaving out a deprecated one.  Empty for a class that
    /// is no interface, and outside a Magento project.
    fn magento_preferred_classes(
        &self,
        class: &ClassInfo,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<Arc<ClassInfo>> {
        if class.kind != ClassLikeKind::Interface || !self.is_magento_project() {
            return Vec::new();
        }
        let fqn = class.fqn();
        let config = self.magento_di();
        let mut preferred: Vec<Arc<ClassInfo>> = Vec::new();
        for declared in config.effective_preferences(&fqn) {
            let target = &declared.entry.target;
            let name = config
                .virtual_type_class(target, declared.area)
                .unwrap_or_else(|| target.clone());
            if let Some(found) = class_loader(Fqn::new(&name))
                && found.deprecation_message.is_none()
                && found.fqn() != fqn
                && !preferred.iter().any(|known| known.fqn() == found.fqn())
            {
                preferred.push(found);
            }
        }
        preferred
    }

    /// The first class `di.xml` prefers for the interface `class` that has
    /// the instance method `name`, declared or inherited, when the
    /// interface lacks it.
    pub(crate) fn magento_preferred_method_owner(
        &self,
        class: &ClassInfo,
        name: &str,
        class_loader: &ResolvedClassLoader<'_>,
        cache: Option<&ResolvedClassCache>,
    ) -> Option<Arc<ClassInfo>> {
        if class.kind != ClassLikeKind::Interface || !self.is_magento_project() {
            return None;
        }
        let merged = resolve_class_fully_maybe_cached(class, class_loader, cache);
        if merged.get_method_ci(name).is_some() {
            return None;
        }
        self.magento_preferred_classes(class, class_loader)
            .into_iter()
            .find(|preferred| {
                resolve_class_fully_maybe_cached(preferred, class_loader, cache)
                    .get_method_ci(name)
                    .is_some_and(|method| !method.is_static)
            })
    }

    /// `candidates`, followed by the class `di.xml` prefers for each
    /// interface among them that lacks the instance method `name`.
    pub(crate) fn with_magento_preferred_method_owners(
        &self,
        mut candidates: Vec<Arc<ClassInfo>>,
        name: &str,
        class_loader: &ResolvedClassLoader<'_>,
        cache: Option<&ResolvedClassCache>,
    ) -> Vec<Arc<ClassInfo>> {
        if !self.is_magento_project() {
            return candidates;
        }
        let preferred: Vec<Arc<ClassInfo>> = candidates
            .iter()
            .filter_map(|class| {
                self.magento_preferred_method_owner(class, name, class_loader, cache)
            })
            .collect();
        for class in preferred {
            if !candidates.iter().any(|known| known.fqn() == class.fqn()) {
                candidates.push(class);
            }
        }
        candidates
    }

    /// `candidates`, followed by the classes `di.xml` prefers for each
    /// interface among them, whose methods an access on the interface may
    /// call.
    pub(crate) fn with_magento_preferred_classes(
        &self,
        mut candidates: Vec<Arc<ClassInfo>>,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<Arc<ClassInfo>> {
        if !self.is_magento_project() {
            return candidates;
        }
        let preferred: Vec<Arc<ClassInfo>> = candidates
            .iter()
            .flat_map(|class| self.magento_preferred_classes(class, class_loader))
            .collect();
        for class in preferred {
            if !candidates.iter().any(|known| known.fqn() == class.fqn()) {
                candidates.push(class);
            }
        }
        candidates
    }
}
