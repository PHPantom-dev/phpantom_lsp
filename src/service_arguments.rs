//! The named arguments a container configuration binds by name (`$mailer:`
//! under a Symfony service, `<argument name="mailer">` in a Magento
//! `di.xml`), and the callables whose parameters they are.

use std::sync::Arc;

use crate::Backend;
use crate::atom::{Atom, atom};
use crate::type_engine::call_resolution::NamedArgumentDeclaration;

/// A configured callable or a namespace of services loaded from a directory.
#[derive(Clone, Debug)]
#[cfg_attr(
    not(feature = "symfony"),
    expect(dead_code, reason = "only Symfony support configures one")
)]
pub(crate) enum Target {
    Method {
        owner: Atom,
        method: Atom,
    },
    Resource {
        namespace: Atom,
        directory: Atom,
        excludes: Vec<Atom>,
    },
    /// The constructor of a class or Magento virtual type a `di.xml`
    /// names, which is the class at the end of the virtual type's chain.
    #[cfg_attr(
        not(feature = "magento"),
        allow(dead_code, reason = "only Magento support records one")
    )]
    MagentoType {
        name: Atom,
    },
}

/// All keys in one binding map share its list of candidate callables.
///
/// A thin pointer: it is held by a [`SymbolKind`](crate::symbol_map::SymbolKind)
/// variant, and a slice's wide one would make every span of every file
/// larger.
pub(crate) type Targets = Arc<Vec<Target>>;

impl Backend {
    /// Resolve a configuration binding through each service callable in its scope.
    pub(crate) fn service_argument_declarations(
        &self,
        uri: &str,
        name: &Atom,
        targets: &[Target],
        native_type: Option<Atom>,
    ) -> Vec<NamedArgumentDeclaration> {
        let mut declarations = Vec::new();
        for target in targets {
            let mut visit = |class: &Atom, method: &str| {
                if let Some(mut decl) =
                    self.declared_parameter(uri, class, method, name, native_type)
                    && decl.name_token.is_some()
                    && !declarations.iter().any(|d| decl.is_same_declaration(d))
                {
                    decl.promotes_property =
                        method == "__construct" && self.constructor_promotes(&decl, name);
                    declarations.push(decl);
                }
            };
            match target {
                Target::Method { owner, method } => {
                    if let Some(id) = owner.strip_prefix('@') {
                        for class in self.symfony_service_classes(id) {
                            visit(&class, method);
                        }
                    } else {
                        visit(owner, method);
                    }
                }
                Target::Resource {
                    namespace,
                    directory,
                    excludes,
                } => {
                    for class in self.service_resource_classes(uri, namespace, directory, excludes)
                    {
                        visit(&class, "__construct");
                    }
                }
                Target::MagentoType { name } => match self.magento_virtual_type_class(name) {
                    Some(class) => visit(&atom(&class), "__construct"),
                    None => visit(name, "__construct"),
                },
            }
        }
        declarations
    }
}
