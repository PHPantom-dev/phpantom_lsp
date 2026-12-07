//! Web API routes: the service methods each module's `etc/webapi.xml`
//! serves over REST and SOAP.
//!
//! ```xml
//! <route url="/V1/acme/carts/:cartId" method="GET">
//!     <service class="Acme\Shop\Api\CartRepositoryInterface" method="getById"/>
//! </route>
//! ```
//!
//! The `webapi.xml` of every module the component map lists is read on
//! first use, those in `vendor/` included, so that a service method shows
//! the routes that serve it, and kept until one of them or a module
//! changes.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tower_lsp_server::gen_lsp_types::Location;

use super::di::di_name;
use crate::Backend;
use crate::xml::{XmlEvent, read};

/// Whether `uri` names a module's `etc/webapi.xml`.
pub(crate) fn is_webapi_uri(uri: &str) -> bool {
    uri.ends_with("/etc/webapi.xml")
}

/// One `<route>` with the service method it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Route {
    pub(crate) url: String,
    pub(crate) http_method: String,
    /// The service's class, without a leading `\`.
    pub(crate) class: String,
    pub(crate) method: String,
    /// Where the route's URL is written.
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// Read the routes `content`, a `webapi.xml`, declares, as
/// `Webapi\Model\Config\Converter` reads them: each `<route>` with a URL
/// and an HTTP method, and the `<service>` inside it with a class and a
/// method.
pub(crate) fn read_routes(content: &str) -> Vec<Route> {
    let mut routes = Vec::new();
    // The open route's URL, where it is written, and its HTTP method.
    let mut open: Option<(String, usize, usize, String)> = None;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) if element.name() == "route" => {
                open = None;
                if element.is_empty {
                    continue;
                }
                let (Some(url), Some(method)) =
                    (element.attribute(&["url"]), element.attribute(&["method"]))
                else {
                    continue;
                };
                let url_text = url.value.trim();
                let method = method.value.trim();
                if url_text.is_empty() || method.is_empty() {
                    continue;
                }
                open = Some((url_text.to_string(), url.start, url.end, method.to_string()));
            }
            XmlEvent::Start(element) if element.name() == "service" => {
                let Some((url, start, end, http_method)) = &open else {
                    continue;
                };
                let (Some(class), Some(method)) = (
                    element.attribute(&["class"]),
                    element.attribute(&["method"]),
                ) else {
                    continue;
                };
                let class = di_name(&class.value);
                let method = method.value.trim();
                if class.is_empty() || method.is_empty() {
                    continue;
                }
                routes.push(Route {
                    url: url.clone(),
                    http_method: http_method.clone(),
                    class: class.to_string(),
                    method: method.to_string(),
                    start: *start,
                    end: *end,
                });
            }
            XmlEvent::End("route") => open = None,
            _ => {}
        }
    }
    routes
}

/// A route that serves some service method, and where it is declared.
pub(crate) struct ServedRoute {
    pub(crate) url: String,
    pub(crate) http_method: String,
    pub(crate) method: String,
    pub(crate) location: Location,
}

/// The routes every module's `webapi.xml` declares.
#[derive(Default)]
pub(crate) struct WebapiRoutes {
    routes: Vec<ServedRoute>,
    /// The index of each route of each service class.
    by_class: HashMap<String, Vec<usize>>,
}

/// What the modules' `webapi.xml` files declare, kept between requests.
#[derive(Default)]
pub(crate) struct WebapiState {
    routes: RwLock<Option<Arc<WebapiRoutes>>>,
    /// Held while the routes are read, so that they are read once.
    building: Mutex<()>,
    /// The methods the project's own routes reach.
    pub(super) reach: RwLock<Option<Arc<super::webapi_docblocks::WebapiReach>>>,
    /// Held while the reached methods are read.
    pub(super) building_reach: Mutex<()>,
}

impl WebapiState {
    /// Forget everything, for a change to a `webapi.xml` or to the modules.
    pub(crate) fn clear(&self) {
        *self.routes.write() = None;
        self.forget_reach();
    }

    /// Forget which methods the routes reach, for a change to a PHP file.
    pub(crate) fn forget_reach(&self) {
        if self.reach.read().is_some() {
            *self.reach.write() = None;
        }
    }
}

impl Backend {
    /// What the `webapi.xml` files of the workspace's Magento projects
    /// declare.  Empty outside a Magento project.
    fn magento_webapi_routes(&self) -> Arc<WebapiRoutes> {
        if !self.is_magento_project() {
            return Arc::default();
        }
        let state = &self.magento.webapi;
        if let Some(routes) = state.routes.read().as_ref() {
            return Arc::clone(routes);
        }
        let _building = state.building.lock();
        if let Some(routes) = state.routes.read().as_ref() {
            return Arc::clone(routes);
        }
        let routes = Arc::new(self.read_webapi_routes());
        *state.routes.write() = Some(Arc::clone(&routes));
        routes
    }

    fn read_webapi_routes(&self) -> WebapiRoutes {
        let components = self.magento_components();
        let mut webapi = WebapiRoutes::default();
        for module in components.modules() {
            let path = module.dir.join("etc").join("webapi.xml");
            let Some(uri) = crate::util::path_to_url(&path) else {
                continue;
            };
            let Some(content) = self.content_at_path(&path) else {
                continue;
            };
            for route in read_routes(&content) {
                let at = webapi.routes.len();
                webapi.by_class.entry(route.class).or_default().push(at);
                webapi.routes.push(ServedRoute {
                    location: Location {
                        uri: uri.clone(),
                        range: crate::text_position::byte_range_to_lsp_range(
                            &content,
                            route.start,
                            route.end,
                        ),
                    },
                    url: route.url,
                    http_method: route.http_method,
                    method: route.method,
                });
            }
        }
        webapi
    }

    /// Forget what a changed `webapi.xml` or `module.xml` declared, so
    /// that the routes are read again on next use.
    pub(crate) fn note_magento_webapi_change(&self, uri: &str) {
        if is_webapi_uri(uri) || uri.ends_with("/module.xml") {
            self.magento.webapi.clear();
        } else {
            self.note_magento_webapi_php_change(uri);
        }
    }

    /// Call `found` with each route that serves a method of the class
    /// `fqn`, in the order the modules declare them.
    pub(crate) fn for_each_magento_webapi_route_of(
        &self,
        fqn: &str,
        mut found: impl FnMut(&ServedRoute),
    ) {
        let webapi = self.magento_webapi_routes();
        for &at in webapi.by_class.get(di_name(fqn)).into_iter().flatten() {
            found(&webapi.routes[at]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_read_with_their_service() {
        let xml = r#"<routes>
    <route url="/V1/acme/carts/:cartId" method="GET">
        <service class="\Acme\Shop\Api\CartRepositoryInterface" method="getById"/>
        <resources><resource ref="Acme_Shop::carts"/></resources>
    </route>
    <route url="/V1/acme/carts" method="POST">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="save"/>
    </route>
    <route url="/V1/acme/broken" method="GET"/>
    <route url="" method="GET">
        <service class="Acme\Shop\Api\CartRepositoryInterface" method="delete"/>
    </route>
</routes>"#;
        let routes = read_routes(xml);
        let read: Vec<(&str, &str, &str, &str)> = routes
            .iter()
            .map(|route| {
                (
                    route.http_method.as_str(),
                    route.url.as_str(),
                    route.class.as_str(),
                    route.method.as_str(),
                )
            })
            .collect();
        assert_eq!(
            read,
            vec![
                (
                    "GET",
                    "/V1/acme/carts/:cartId",
                    "Acme\\Shop\\Api\\CartRepositoryInterface",
                    "getById"
                ),
                (
                    "POST",
                    "/V1/acme/carts",
                    "Acme\\Shop\\Api\\CartRepositoryInterface",
                    "save"
                ),
            ]
        );
        let start = xml.find("/V1/acme/carts/:cartId").unwrap();
        assert_eq!(
            (routes[0].start, routes[0].end),
            (start, start + "/V1/acme/carts/:cartId".len())
        );
    }
}
