use crate::names::OwnedResolvedNames;
use crate::symbol_map::{ReceiverClass, SymbolMap};
use crate::symfony::RouteImport;

fn map_of(php: &str) -> SymbolMap {
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: true,
            service_container: true,
            drupal: false,
            twig: true,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    )
}

#[test]
fn only_the_configurator_env_helper_reads_dotenv_in_symfony() {
    let php = r"<?php
namespace Other;
use function Symfony\Component\DependencyInjection\Loader\Configurator\env as configured;
function env(string $s) {}
env('UNRELATED');
configured('UPLOAD_DIR');
";
    assert_eq!(
        keys_of(&map_of(php), crate::symbol_map::StringKeyKind::Env),
        vec![("UPLOAD_DIR".into(), false)]
    );
}

fn receivers(map: &SymbolMap) -> Vec<(&str, ReceiverClass, bool)> {
    map.typed_receiver_sites
        .iter()
        .map(|site| (site.key.as_str(), site.receiver, site.is_write))
        .collect()
}

#[test]
fn configurator_calls_are_recorded_only_where_configurators_are_named() {
    let session = "<?php\nfunction f($session, $container) {\n    $session->set('app.cart', 1);\n    $container->get('app.mailer');\n}\n";
    assert_eq!(
        receivers(&map_of(session)),
        vec![("app.mailer", ReceiverClass::ContainerLookup, false)]
    );

    let configurator = "<?php\nnamespace Symfony\\Component\\DependencyInjection\\Loader\\Configurator;\nreturn static function (ContainerConfigurator $c): void {\n    $c->services()->set('app.mailer')->decorate('app.base');\n    $c->services()->alias('app.alias', 'app.mailer');\n};\n";
    assert_eq!(
        receivers(&map_of(configurator)),
        vec![
            ("app.mailer", ReceiverClass::ConfiguratorSet, true),
            ("app.base", ReceiverClass::ServiceConfigurator, false),
            ("app.alias", ReceiverClass::ConfiguratorAlias, true),
            ("app.mailer", ReceiverClass::ConfiguratorAlias, false),
        ]
    );
}

/// Each `(method, argument)` Drupal code reads a name from through
/// `receiver_method`, with the Drupal class and kind the
/// receiver it gets must offer, so that a same-named arm placed before
/// Drupal's takes nothing away from it.
const DRUPAL_RECEIVER_METHODS: &[(&str, usize, &str, crate::symbol_map::StringKeyKind)] = &[
    ("getStorage", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("getDefinition", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("hasDefinition", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    (
        "getAccessControlHandler",
        0,
        ENTITY_TYPE_MANAGER,
        ENTITY_TYPE,
    ),
    ("getViewBuilder", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("getListBuilder", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("getFormObject", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("getRouteProviders", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("hasHandler", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("getHandler", 0, ENTITY_TYPE_MANAGER, ENTITY_TYPE),
    ("generate", 0, URL_GENERATOR, ROUTE),
    ("generateFromRoute", 0, URL_GENERATOR, ROUTE),
    ("setRedirect", 0, FORM_STATE, ROUTE),
    ("redirect", 0, CONTROLLER_BASE, ROUTE),
    ("redirect", 0, FORM_BASE, ROUTE),
    ("redirect", 0, ENTITY_CONTROLLER, ROUTE),
    ("checkNamedRoute", 0, ACCESS_MANAGER, ROUTE),
    ("getRouteByName", 0, ROUTE_PROVIDER, ROUTE),
];

const ENTITY_TYPE_MANAGER: &str = "Drupal\\Core\\Entity\\EntityTypeManagerInterface";
const ENTITY_TYPE: crate::symbol_map::StringKeyKind =
    crate::symbol_map::StringKeyKind::DrupalEntityType;
const URL_GENERATOR: &str = "Drupal\\Core\\Routing\\UrlGeneratorInterface";
const FORM_STATE: &str = "Drupal\\Core\\Form\\FormStateInterface";
const CONTROLLER_BASE: &str = "Drupal\\Core\\Controller\\ControllerBase";
const FORM_BASE: &str = "Drupal\\Core\\Form\\FormBase";
const ENTITY_CONTROLLER: &str = "Drupal\\Core\\Entity\\Controller\\EntityController";
const ACCESS_MANAGER: &str = "Drupal\\Core\\Access\\AccessManagerInterface";
const ROUTE_PROVIDER: &str = "Drupal\\Core\\Routing\\RouteProviderInterface";
const ROUTE: crate::symbol_map::StringKeyKind = crate::symbol_map::StringKeyKind::DrupalRoute;

#[test]
fn every_drupal_receiver_method_reaches_its_drupal_class() {
    for &(method, index, class, kind) in DRUPAL_RECEIVER_METHODS {
        let (receiver, _) = crate::symbol_map::extraction::receiver_method(method, index)
            .unwrap_or_else(|| panic!("{method}#{index} names no receiver"));
        assert!(
            receiver.targets().contains(&(class, kind)),
            "{method}#{index}: {receiver:?} has no {class} target of {kind:?}"
        );
    }
}

#[test]
fn a_container_builders_definition_lookups_name_a_service() {
    let php = "<?php\nfunction f($container) {\n    $container->getDefinition('app.a');\n    $container->hasDefinition('app.b');\n}\n";
    let map = map_of(php);
    assert_eq!(
        receivers(&map),
        vec![
            ("app.a", ReceiverClass::DefinitionLookup, false),
            ("app.b", ReceiverClass::DefinitionLookup, false),
        ]
    );
    // A receiver confirmed as a container builder names a service ID.
    let (_, kind) = ReceiverClass::DefinitionLookup
        .targets()
        .iter()
        .find(|(class, _)| *class == "Symfony\\Component\\DependencyInjection\\ContainerBuilder")
        .expect("the container builder is a target");
    let span = map.typed_receiver_sites[0].to_span(*kind);
    assert!(matches!(
        &span.kind,
        crate::symbol_map::SymbolKind::StringKey {
            kind: crate::symbol_map::StringKeyKind::ServiceId,
            key,
            is_write: false,
            ..
        } if key == "app.a"
    ));
}

#[test]
fn builder_calls_parents_and_placeholders_are_recorded() {
    let builder = "<?php\nfunction f($container) {\n    $container->register('app.a', A::class);\n    $container->setAlias('app.b', 'app.a');\n    $container->findDefinition('app.a');\n}\n";
    assert_eq!(
        receivers(&map_of(builder)),
        vec![
            ("app.a", ReceiverClass::ContainerBuilder, true),
            ("app.b", ReceiverClass::ContainerBuilder, true),
            ("app.a", ReceiverClass::ContainerBuilder, false),
            ("app.a", ReceiverClass::ContainerBuilder, false),
        ]
    );

    let configurator = "<?php\nnamespace Symfony\\Component\\DependencyInjection\\Loader\\Configurator;\nreturn static function (ContainerConfigurator $c): void {\n    $c->services()->set('app.c')->parent('app.base')->args(['%app.x%/%app.y%', 'k' => ['50%'], '%%app.z%%']);\n    $c->parameters()->set('app.p', '%app.q%');\n};\n";
    assert_eq!(
        receivers(&map_of(configurator)),
        vec![
            ("app.c", ReceiverClass::ConfiguratorSet, true),
            ("app.base", ReceiverClass::ServiceConfigurator, false),
            ("app.x", ReceiverClass::ConfiguratorArgument, false),
            ("app.y", ReceiverClass::ConfiguratorArgument, false),
            ("app.p", ReceiverClass::ConfiguratorSet, true),
            ("app.q", ReceiverClass::ConfiguratorArgument, false),
        ]
    );
}

#[test]
fn configurator_calls_record_what_they_declare() {
    use crate::symfony::ContainerValue;
    let php = "<?php\nnamespace Symfony\\Component\\DependencyInjection\\Loader\\Configurator;\nuse App\\Mailer;\nreturn static function (ContainerConfigurator $c): void {\n    $c->services()->set('app.mailer', Mailer::class);\n    $c->services()->set('app.smtp')->args([])->class('App\\\\Smtp');\n    $c->services()->alias('app.alias', 'app.mailer');\n    $c->parameters()->set('app.port', 25);\n    $c->parameters()->set('app.name', 'PHPantom');\n};\n";
    let map = map_of(php);
    let values: Vec<(&str, String)> = map
        .symfony
        .container_values
        .iter()
        .map(|site| {
            let key = map
                .typed_receiver_sites
                .iter()
                .find(|receiver| receiver.start == site.start)
                .map_or("", |receiver| receiver.key.as_str());
            let value = match &site.value {
                ContainerValue::Class(class) => format!("class {class}"),
                ContainerValue::Alias(id) => format!("alias {id}"),
                ContainerValue::Parent(id) => format!("parent {id}"),
                ContainerValue::Type(ty) | ContainerValue::Specialised(ty) => ty.to_string(),
            };
            (key, value)
        })
        .collect();
    assert_eq!(
        values,
        vec![
            ("app.mailer", "class App\\Mailer".to_string()),
            ("app.smtp", "class App\\Smtp".to_string()),
            ("app.alias", "alias app.mailer".to_string()),
            ("app.port", "int".to_string()),
            ("app.name", "string".to_string()),
        ]
    );
}

#[test]
fn a_translation_is_recorded_in_the_domain_its_call_names() {
    let php = "<?php\nfunction f($translator, string $d) {\n    $translator->trans('a');\n    $translator->trans('b', [], 'admin');\n    $translator->trans(domain: null, id: 'c');\n    $translator->trans('d', [], $d);\n}\n";
    let sites: Vec<(String, ReceiverClass)> = map_of(php)
        .typed_receiver_sites
        .iter()
        .map(|site| (site.key.replace('\u{1f}', "/"), site.receiver))
        .collect();
    assert_eq!(
        sites,
        vec![
            ("messages/a".to_string(), ReceiverClass::Translator),
            ("admin/b".to_string(), ReceiverClass::Translator),
            ("admin".to_string(), ReceiverClass::TranslatorDomain),
            ("messages/c".to_string(), ReceiverClass::Translator),
        ]
    );
}

#[cfg(feature = "twig")]
#[test]
fn renders_are_recorded_only_for_template_names() {
    let php = "<?php\nuse Symfony\\Bridge\\Twig\\Attribute\\Template;\nclass C {\n    #[Template(template: 'attr.html.twig')]\n    function f($twig, $email) {\n        $twig->render('page.html.twig');\n        $twig->render('not-a-template');\n        $email->textTemplate('mail.txt.twig');\n    }\n}\n";
    let map = map_of(php);
    assert_eq!(
        receivers(&map),
        vec![
            ("page.html.twig", ReceiverClass::TemplateRenderer, false),
            ("mail.txt.twig", ReceiverClass::TemplatedEmail, false),
        ]
    );
    let attribute: Vec<&str> = map
        .spans
        .iter()
        .filter_map(|span| match &span.kind {
            crate::symbol_map::SymbolKind::StringKey {
                kind: crate::symbol_map::StringKeyKind::TwigTemplate,
                key,
                ..
            } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(attribute, vec!["attr.html.twig"]);
}

/// The route names `map` declares and the text each spans, leaving out
/// the ones Symfony names after the controller (see
/// [`all_declared_routes`]).
fn declared_routes(map: &SymbolMap, php: &str) -> Vec<(String, String)> {
    all_declared_routes(map, php)
        .into_iter()
        .filter(|(name, _)| !name.contains('\\'))
        .collect()
}

fn all_declared_routes(map: &SymbolMap, php: &str) -> Vec<(String, String)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            crate::symbol_map::SymbolKind::StringKey {
                kind: crate::symbol_map::StringKeyKind::SymfonyRoute,
                key,
                is_write: true,
                ..
            } => Some((
                key.clone(),
                php[span.start as usize..span.end as usize].to_string(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn route_attributes_declare_prefixed_derived_and_aliased_names() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Attribute\\Route;\n#[Route('/blog', name: 'blog_')]\nclass BlogController {\n    #[Route('/', name: 'index', alias: ['blog_home', 'home'])]\n    public function index() {}\n    #[Route('/a')]\n    #[Route('/b')]\n    public function showAction() {}\n}\n";
    assert_eq!(
        declared_routes(&map_of(php), php),
        vec![
            ("blog_index".to_string(), "index".to_string()),
            ("blog_home".to_string(), "blog_home".to_string()),
            ("home".to_string(), "home".to_string()),
            ("blog_app_blog_show".to_string(), "/a".to_string()),
            ("blog_app_blog_show_1".to_string(), "/b".to_string()),
        ]
    );
}

#[test]
fn an_invokable_controller_is_routed_by_its_class_attribute() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Annotation\\Route;\n#[Route('/about', name: 'about')]\nclass AboutController {\n    public function __invoke() {}\n}\n#[Route('/admin', name: 'admin_')]\nclass AdminController {\n    public function __invoke() {}\n    #[Route('/x', name: 'x')]\n    public function x() {}\n}\n";
    assert_eq!(
        declared_routes(&map_of(php), php),
        vec![
            ("about".to_string(), "about".to_string()),
            ("admin_x".to_string(), "x".to_string()),
        ]
    );
}

#[test]
fn route_annotations_declare_prefixed_and_derived_names() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Annotation\\Route;\n/**\n * @Route(\"/blog\", name=\"blog_\")\n */\nclass BlogController {\n    /**\n     * @Route(\n     *     \"/{slug}\",\n     *     requirements={\"slug\": \"[a-z,)]+\"},\n     *     name=\"post\"\n     * )\n     */\n    public function post() {}\n    /** @Route(path=\"/list\") @Router(name=\"not_a_route\") */\n    public function listAction() {}\n}\n";
    assert_eq!(
        declared_routes(&map_of(php), php),
        vec![
            ("blog_post".to_string(), "post".to_string()),
            ("blog_app_blog_list".to_string(), "/list".to_string()),
        ]
    );
    // Without the annotation's class, `@Route` is something else.
    let php = php.replace("Annotation\\Route", "Other\\Route");
    assert!(declared_routes(&map_of(&php), &php).is_empty());
}

#[test]
fn a_route_name_that_is_not_a_literal_leaves_its_prefix_open() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Attribute\\Route;\n#[Route('/admin', name: 'admin_')]\nclass AdminController {\n    public const B = 'b';\n    #[Route('/a', name: Other::NAME)]\n    public function a() {}\n    #[Route('/b', name: self::B)]\n    public function b() {}\n    #[Route('/c', name: AdminController::C)]\n    public function c() {}\n    const C = 'c';\n}\n";
    let map = map_of(php);
    // A constant of the class itself is read; another class's is not.
    assert_eq!(
        declared_routes(&map, php),
        vec![
            ("admin_b".to_string(), "self::B".to_string()),
            ("admin_c".to_string(), "AdminController::C".to_string()),
        ]
    );
    assert_eq!(
        map.symfony.route_imports,
        vec![RouteImport {
            resource: None,
            loader: None,
            name_prefix: "admin_".to_string(),
        }]
    );
}

#[test]
fn an_action_with_one_route_is_named_after_its_controller_too() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Attribute\\Route;\nclass BlogController {\n    #[Route('/', name: 'index')]\n    public function index() {}\n    #[Route('/a')]\n    #[Route('/b')]\n    public function show() {}\n    #[Route(path: ['en' => '/about', 'nl' => '/over'], name: 'about')]\n    public function about() {}\n}\n#[Route('/about', name: 'about_us')]\nclass AboutController {\n    public function __invoke() {}\n}\nabstract class BaseController {\n    #[Route('/x', name: 'x')]\n    public function x() {}\n}\n";
    // An action with two routes, or one localized into two, has no
    // controller name, and an abstract class is never loaded.
    assert_eq!(
        all_declared_routes(&map_of(php), php),
        vec![
            (
                "App\\Controller\\BlogController::index".to_string(),
                "/".to_string()
            ),
            ("index".to_string(), "index".to_string()),
            ("app_blog_show".to_string(), "/a".to_string()),
            ("app_blog_show_1".to_string(), "/b".to_string()),
            ("about.en".to_string(), "about".to_string()),
            ("about.nl".to_string(), "about".to_string()),
            ("about".to_string(), "about".to_string()),
            (
                "App\\Controller\\AboutController".to_string(),
                "/about".to_string()
            ),
            (
                "App\\Controller\\AboutController::__invoke".to_string(),
                "/about".to_string()
            ),
            ("about_us".to_string(), "about_us".to_string()),
            ("x".to_string(), "x".to_string()),
        ]
    );
}

#[test]
fn a_localized_route_is_declared_per_locale() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Attribute\\Route;\n#[Route(['en' => '/en', 'de' => '/de'], name: 'shop_')]\nclass ShopController {\n    #[Route('/cart', name: 'cart', alias: 'basket')]\n    public function cart() {}\n}\n#[Route(path: ['en' => '/contact', 'nl' => '/contact-nl'], name: 'contact')]\nclass ContactController {\n    public function __invoke() {}\n}\n";
    // The class's localized prefix localizes every route in it, and an
    // alias is only declared per locale.
    assert_eq!(
        declared_routes(&map_of(php), php),
        vec![
            ("shop_cart.en".to_string(), "cart".to_string()),
            ("shop_cart.de".to_string(), "cart".to_string()),
            ("shop_cart".to_string(), "cart".to_string()),
            ("basket.en".to_string(), "basket".to_string()),
            ("basket.de".to_string(), "basket".to_string()),
            ("contact.en".to_string(), "contact".to_string()),
            ("contact.nl".to_string(), "contact".to_string()),
            ("contact".to_string(), "contact".to_string()),
        ]
    );
}

#[test]
fn a_localized_route_annotation_is_declared_per_locale() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Annotation\\Route;\nclass ContactController {\n    /**\n     * @Route({\"en\": \"/contact\", \"nl\": \"/contact-nl\"}, name=\"contact\")\n     */\n    public function contact() {}\n    /**\n     * @Route(path={\n     *     en=\"/about\",\n     *     \"de\" = \"/{a}\"\n     * }, requirements={\"a\": \"x\"}, name=\"about\")\n     */\n    public function about() {}\n    /** @Route({\"/a\", \"/b\"}, name=\"list\") */\n    public function list() {}\n}\n";
    // A path written as a list is not localized.
    assert_eq!(
        declared_routes(&map_of(php), php),
        vec![
            ("contact.en".to_string(), "contact".to_string()),
            ("contact.nl".to_string(), "contact".to_string()),
            ("contact".to_string(), "contact".to_string()),
            ("about.en".to_string(), "about".to_string()),
            ("about.de".to_string(), "about".to_string()),
            ("about".to_string(), "about".to_string()),
            ("list".to_string(), "list".to_string()),
        ]
    );
}

/// The key and the guards of each lookup site of `map`.
#[cfg(feature = "twig")]
fn site_guards(map: &SymbolMap) -> Vec<(&str, u8)> {
    map.typed_receiver_sites
        .iter()
        .filter(|site| !site.is_write)
        .map(|site| (site.key.as_str(), site.guards))
        .collect()
}

#[cfg(feature = "twig")]
#[test]
fn a_catch_of_the_not_found_exception_guards_the_lookups_in_its_try() {
    use crate::symbol_map::LookupGuards;
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Exception\\RouteNotFoundException;\nuse Twig\\Error\\LoaderError;\nfinal class Links {\n    public function links($urls, $twig, $container): void {\n        try {\n            $urls->generate('legacy');\n            $twig->render('legacy.html.twig');\n        } catch (RouteNotFoundException) {}\n        try {\n            $twig->render('maybe.html.twig');\n        } catch (\\RuntimeException|LoaderError $e) {}\n        try {\n            $container->getParameter('app.maybe');\n        } catch (\\Exception) {}\n        $urls->generate('outside');\n    }\n}\n";
    assert_eq!(
        site_guards(&map_of(php)),
        vec![
            ("legacy", LookupGuards::ROUTE),
            ("legacy.html.twig", LookupGuards::ROUTE),
            ("maybe.html.twig", LookupGuards::TEMPLATE),
            (
                "app.maybe",
                LookupGuards::ROUTE | LookupGuards::TEMPLATE | LookupGuards::PARAMETER
            ),
            ("outside", 0),
        ]
    );
}

#[cfg(feature = "twig")]
#[test]
fn lookups_on_a_router_or_twig_the_file_builds_are_its_own() {
    use crate::symbol_map::LookupGuards;
    let php = "<?php\nnamespace App\\Tests;\nuse Symfony\\Component\\Routing\\Generator\\UrlGenerator;\nuse Symfony\\Component\\Routing\\RouteCollection;\nuse Twig\\Environment;\nuse Twig\\Loader\\ArrayLoader;\nfinal class GeneratorTest {\n    public function test(Environment $app): void {\n        $generator->generate('before_it_is_built');\n        $generator = new UrlGenerator(new RouteCollection(), $context);\n        $generator->generate('local_only');\n        (new UrlGenerator($routes, $context))->generate('inline');\n        $this->twig->render('a.html.twig');\n        $app->render('app.html.twig');\n        $this->render('page.html.twig');\n    }\n    protected function setUp(): void {\n        $this->twig = new Environment(new ArrayLoader(['a.html.twig' => '']));\n    }\n}\n";
    // What a variable is assigned anywhere in the file is what it holds,
    // and an environment handed in, or a controller's own `render()`,
    // is the application's.
    assert_eq!(
        site_guards(&map_of(php)),
        vec![
            ("before_it_is_built", LookupGuards::ROUTE),
            ("local_only", LookupGuards::ROUTE),
            ("inline", LookupGuards::ROUTE),
            ("a.html.twig", LookupGuards::TEMPLATE),
            ("app.html.twig", 0),
            ("page.html.twig", 0),
        ]
    );
}

#[test]
fn a_kernel_says_how_routes_and_parameters_are_loaded() {
    let php = "<?php\nnamespace App;\nuse Symfony\\Component\\HttpKernel\\Kernel as BaseKernel;\nclass Kernel extends BaseKernel {\n    public function loadRoutes($loader): object {}\n    protected function getKernelParameters(): array {\n        $parameters = parent::getKernelParameters() + ['app.from_kernel' => ['nested' => true]];\n        $parameters['app.set'] = 1;\n        $parameters['app.' . $this->name] = 2;\n        return $parameters;\n    }\n}\n";
    let map = map_of(php);
    assert_eq!(
        keys_of(&map, crate::symbol_map::StringKeyKind::ContainerParameter),
        vec![
            ("app.from_kernel".to_string(), true),
            ("app.set".to_string(), true),
            ("app.*".to_string(), true),
        ]
    );
    // Every route the kernel loads is one that cannot be read.
    assert_eq!(
        map.symfony.route_imports,
        vec![RouteImport {
            resource: None,
            loader: None,
            name_prefix: String::new(),
        }]
    );
    // A class that is no kernel says nothing.
    let php = php.replace("extends BaseKernel", "");
    let map = map_of(&php);
    assert!(map.symfony.route_imports.is_empty());
    assert!(keys_of(&map, crate::symbol_map::StringKeyKind::ContainerParameter).is_empty());
}

#[test]
fn set_parameter_declares_what_it_can_read() {
    let php = "<?php\nnamespace App;\nfinal class Pass {\n    public function process($container, array $config): void {\n        $container->setParameter('app.untyped', true);\n        foreach ($config as $key => $value) {\n            $container->setParameter('app.' . $key, $value);\n        }\n    }\n}\n";
    let map = map_of(php);
    // A literal `app.` name is declared outright; one built at runtime
    // is left for the receiver's type to confirm, as a pattern.
    assert_eq!(
        keys_of(&map, crate::symbol_map::StringKeyKind::ContainerParameter),
        vec![("app.untyped".to_string(), true)]
    );
    assert_eq!(
        receivers(&map),
        vec![("app.*", ReceiverClass::ParameterHolder, true)]
    );
}

#[test]
fn a_twig_loader_of_the_project_is_noted() {
    let loader = "<?php\nnamespace App\\Twig;\nfinal class DatabaseLoader implements \\Twig\\Loader\\LoaderInterface {}\n";
    assert!(map_of(loader).declares_twig_loader);
    let subclass = "<?php\nnamespace App\\Twig;\nuse Twig\\Loader\\FilesystemLoader;\nfinal class ThemeLoader extends FilesystemLoader {}\n";
    assert!(map_of(subclass).declares_twig_loader);
    let other = "<?php\nnamespace App\\Twig;\nfinal class Loader implements LoaderInterface {}\n";
    assert!(!map_of(other).declares_twig_loader);
}

#[test]
fn an_invokable_controller_named_by_its_own_constant() {
    let php = "<?php\nnamespace App\\Controller;\nuse Symfony\\Component\\Routing\\Attribute\\Route;\n#[Route(\n    path: '/healthcheck',\n    name: self::ROUTE,\n)]\nfinal class HealthCheckController\n{\n    public const string ROUTE = 'health-check';\n\n    public function __invoke(): void {}\n}\n";
    let map = map_of(php);
    assert_eq!(
        declared_routes(&map, php),
        vec![("health-check".to_string(), "self::ROUTE".to_string())]
    );
    assert!(map.symfony.route_imports.is_empty());
}

#[test]
fn configurator_collections_and_imports_are_recorded() {
    let php = "<?php\nuse Symfony\\Component\\Routing\\Loader\\Configurator\\RoutingConfigurator;\nreturn static function (RoutingConfigurator $routes, $container): void {\n    $routes->add('home', '/');\n    $routes->collection('blog_')->collection('post_')->add('show', '/x')->add('edit', '/y');\n    $archive = $routes->collection('archive_');\n    $archive->add('list', '/archive');\n    $archive = $routes;\n    $archive->add('top', '/top');\n    $routes->collection($name)->add('lost', '/lost');\n    $routes->import('../src/Admin/', 'attribute')->prefix('/admin')->namePrefix('admin_');\n    $routes->import(__DIR__.'/legacy.yaml');\n    $routes->import(__DIR__.'/routes/'.'old.yaml');\n    $routes->import(dirname(__DIR__).'/src/');\n    $routes->import(dirname(__DIR__, 2).'/src/');\n    $routes->import('@AcmeBundle/'.'routes.yaml');\n    $container->import('../config/packages/*.yaml');\n};\n";
    let map = map_of(php);
    let added: Vec<&str> = receivers(&map)
        .into_iter()
        .filter(|(_, receiver, is_write)| {
            *receiver == ReceiverClass::RoutingConfigurator && *is_write
        })
        .map(|(key, _, _)| key)
        .collect();
    assert_eq!(
        added,
        vec![
            "home",
            "blog_post_show",
            "blog_post_edit",
            "archive_list",
            "top"
        ]
    );
    let import = |resource: Option<&str>, loader: Option<&str>, name_prefix: &str| RouteImport {
        resource: resource.map(str::to_string),
        loader: loader.map(str::to_string),
        name_prefix: name_prefix.to_string(),
    };
    // The collection named by a variable leaves every name open, and
    // the container's `import()` loads no routes.
    assert_eq!(
        map.symfony.route_imports,
        vec![
            import(None, None, ""),
            import(Some("../src/Admin/"), Some("attribute"), "admin_"),
            import(Some("./legacy.yaml"), None, ""),
            import(Some("./routes/old.yaml"), None, ""),
            import(Some("../src/"), None, ""),
            import(
                Some(&format!("..{}../src/", std::path::MAIN_SEPARATOR)),
                None,
                ""
            ),
            import(Some("@AcmeBundle/routes.yaml"), None, ""),
        ]
    );
}

#[test]
fn derived_route_names_follow_the_framework() {
    assert_eq!(
        super::routes::default_route_name("App\\Controller\\DemoController", "index", 0),
        "app_demo_index"
    );
    assert_eq!(
        super::routes::default_route_name(
            "Acme\\BlogBundle\\Controller\\PostController",
            "listAction",
            0
        ),
        "acme_blog_post_list"
    );
    assert_eq!(
        super::routes::default_route_name("App\\Controller\\DemoController", "listAction", 2),
        "app_demo_list_2"
    );
}

/// The string keys of `kind` a map holds, with whether each declares.
fn keys_of(map: &SymbolMap, kind: crate::symbol_map::StringKeyKind) -> Vec<(String, bool)> {
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            crate::symbol_map::SymbolKind::StringKey {
                kind: span_kind,
                key,
                is_write,
                ..
            } if *span_kind == kind => Some((key.clone(), *is_write)),
            _ => None,
        })
        .collect()
}

/// The methods a map's member accesses name, with their subject.
fn methods(map: &SymbolMap, php: &str) -> Vec<(String, String)> {
    let source = map.source(php).expect("the map is built from `php`");
    map.spans
        .iter()
        .filter_map(|span| match &span.kind {
            crate::symbol_map::SymbolKind::MemberAccess {
                subject_text,
                member_name,
                ..
            } => Some((
                subject_text.as_str(source).to_string(),
                member_name.to_string(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn listeners_declare_their_events_and_name_their_methods() {
    let php = "<?php\nnamespace App\\Listener;\nuse Symfony\\Component\\EventDispatcher\\Attribute\\AsEventListener;\nuse Symfony\\Component\\EventDispatcher\\EventSubscriberInterface;\n#[AsEventListener(event: 'app.order.placed', method: 'onPlaced')]\n#[AsEventListener('app.order.shipped')]\nclass OrderListener implements EventSubscriberInterface {\n    #[AsEventListener(event: 'app.order.paid')]\n    public function onPaid(): void {}\n    public static function getSubscribedEvents(): array {\n        return [\n            'app.order.cancelled' => 'onCancelled',\n            'app.order.refunded' => ['onRefunded', 10],\n            'app.order.returned' => [['onReturned', 10], ['onRestocked']],\n            Other::NAME => 'onOther',\n        ];\n    }\n}\n";
    let map = map_of(php);
    let events: Vec<String> = keys_of(&map, crate::symbol_map::StringKeyKind::SymfonyEvent)
        .into_iter()
        .map(|(key, is_write)| {
            assert!(is_write, "a subscription declares its event");
            key
        })
        .collect();
    assert_eq!(
        events,
        vec![
            "app.order.placed",
            "app.order.shipped",
            "app.order.paid",
            "app.order.cancelled",
            "app.order.refunded",
            "app.order.returned",
        ]
    );
    let subject = "\\App\\Listener\\OrderListener".to_string();
    let named: Vec<String> = methods(&map, php)
        .into_iter()
        .filter(|(on, _)| *on == subject)
        .map(|(_, method)| method)
        .collect();
    assert_eq!(
        named,
        vec![
            "onPlaced",
            "onCancelled",
            "onRefunded",
            "onReturned",
            "onRestocked",
            "onOther",
        ]
    );
    assert_eq!(constant_keys(&map), vec![("App\\Listener\\Other", "NAME")]);
}

/// The class and constant of each subscription keyed by a constant.
fn constant_keys(map: &SymbolMap) -> Vec<(&str, &str)> {
    map.symfony
        .event_constant_keys
        .iter()
        .map(|key| (key.class.as_str(), key.constant.as_str()))
        .collect()
}

#[test]
fn a_subscription_keyed_by_a_constant_records_its_class_and_constant() {
    let php = r#"<?php
namespace Acme\EventSubscriber;
use Acme\Event\OrderEvents;
use Acme\Event\PlaceOrder;
class OrderSubscriber extends BaseSubscriber {
    const CLOSED = 'acme.order.closed';
    public static function getSubscribedEvents(): array {
        $events[OrderEvents::PLACED][] = ['onPlaced'];
        $events[\Acme\Event\OrderEvents::PAID] = 'onPaid';
        $events[self::CLOSED][] = 'onClosed';
        $events[static::CLOSED][] = 'onClosedLate';
        $events[PlaceOrder::class][] = 'onPlaceOrder';
        $events[parent::OPENED][] = 'onOpened';
        return $events;
    }
}
"#;
    let map = map_of(php);
    assert_eq!(
        constant_keys(&map),
        vec![
            ("Acme\\Event\\OrderEvents", "PLACED"),
            ("Acme\\Event\\OrderEvents", "PAID"),
            ("Acme\\EventSubscriber\\OrderSubscriber", "CLOSED"),
            ("Acme\\EventSubscriber\\OrderSubscriber", "CLOSED"),
        ]
    );
    let key = &map.symfony.event_constant_keys[0];
    assert_eq!(
        &php[key.start as usize..key.end as usize],
        "OrderEvents::PLACED"
    );
}

#[test]
fn a_subscriber_map_built_by_assignment_is_read() {
    let php = r#"<?php
namespace Acme\EventSubscriber;
class OrderSubscriber {
    public static function getSubscribedEvents(): array {
        $events = parent::getSubscribedEvents();
        $events['acme.order.placed'][] = ['onPlaced', 10];
        $events['acme.order.paid'][] = 'onPaid';
        if (\class_exists('Other')) {
            $events['acme.order.shipped'] = [['onShipped', 5], ['onShippedLate']];
        }
        foreach (['a', 'b'] as $name) {
            $events[Other::NAME] = 'onOther';
        }
        $unrelated['acme.order.lost'] = 'onLost';
        $later = function () use ($events) {
            $events['acme.order.closure'] = 'onClosure';
        };
        return $events;
    }
}
class RefundSubscriber {
    public static function getSubscribedEvents(): array {
        $map = ['acme.order.refunded' => 'onRefunded'];
        $map['acme.order.returned'] = ['onReturned', 1];
        return $map;
    }
}
"#;
    let map = map_of(php);
    let events: Vec<String> = keys_of(&map, crate::symbol_map::StringKeyKind::SymfonyEvent)
        .into_iter()
        .map(|(key, is_write)| {
            assert!(is_write, "a subscription declares its event");
            key
        })
        .collect();
    assert_eq!(
        events,
        vec![
            "acme.order.placed",
            "acme.order.paid",
            "acme.order.shipped",
            "acme.order.refunded",
            "acme.order.returned",
        ]
    );
    let named = |class: &str| -> Vec<String> {
        let subject = format!("\\Acme\\EventSubscriber\\{class}");
        methods(&map, php)
            .into_iter()
            .filter(|(on, _)| *on == subject)
            .map(|(_, method)| method)
            .collect()
    };
    assert_eq!(
        named("OrderSubscriber"),
        vec![
            "onPlaced",
            "onPaid",
            "onShipped",
            "onShippedLate",
            "onOther",
        ]
    );
    assert_eq!(named("RefundSubscriber"), vec!["onRefunded", "onReturned"]);
}

#[test]
fn message_handlers_are_recorded_with_their_messages_and_buses() {
    let php = "<?php\nnamespace App\\Handler;\nuse App\\Message\\{PlaceOrder, CancelOrder, RefundOrder};\nuse Symfony\\Component\\Messenger\\Attribute\\AsMessageHandler;\nuse Symfony\\Component\\Messenger\\Stamp\\BusNameStamp;\n#[AsMessageHandler(bus: 'command.bus')]\nfinal class PlaceOrderHandler {\n    public function __invoke(PlaceOrder $message): void {\n        new BusNameStamp('query.bus');\n    }\n}\n#[AsMessageHandler(handles: RefundOrder::class, method: 'refund')]\nfinal class RefundHandler {\n    public function refund(object $message): void {}\n}\nfinal class OrderHandlers {\n    #[AsMessageHandler]\n    public function cancel(CancelOrder|PlaceOrder $message): void {}\n    public function notAHandler(PlaceOrder $message): void {}\n}\n";
    let map = map_of(php);
    let sites: Vec<(&str, &str, &str)> = map
        .symfony
        .messenger_handlers
        .iter()
        .map(|site| {
            (
                site.handler.as_str(),
                site.method.as_str(),
                site.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        sites,
        vec![
            (
                "App\\Handler\\PlaceOrderHandler",
                "__invoke",
                "App\\Message\\PlaceOrder"
            ),
            (
                "App\\Handler\\RefundHandler",
                "refund",
                "App\\Message\\RefundOrder"
            ),
            (
                "App\\Handler\\OrderHandlers",
                "cancel",
                "App\\Message\\CancelOrder"
            ),
            (
                "App\\Handler\\OrderHandlers",
                "cancel",
                "App\\Message\\PlaceOrder"
            ),
        ]
    );
    assert_eq!(
        keys_of(&map, crate::symbol_map::StringKeyKind::MessengerBus),
        vec![
            ("command.bus".to_string(), false),
            ("query.bus".to_string(), false),
        ]
    );
    assert!(methods(&map, php).contains(&(
        "\\App\\Handler\\RefundHandler".to_string(),
        "refund".to_string()
    )));
}

#[test]
fn dispatcher_calls_are_recorded_for_the_type_engine() {
    let php = "<?php\nfunction f($events) {\n    $events->dispatch($event, 'app.order.placed');\n    $events->addListener('app.order.paid', $listener);\n    $events->hasListeners('app.order.shipped');\n}\n";
    assert_eq!(
        receivers(&map_of(php)),
        vec![
            ("app.order.placed", ReceiverClass::EventDispatcher, false),
            ("app.order.paid", ReceiverClass::EventListeners, true),
            ("app.order.shipped", ReceiverClass::EventListeners, false),
        ]
    );
}

#[test]
fn nothing_is_recorded_outside_a_symfony_project() {
    let php = "<?php\nfunction f($container) { $container->get('app.mailer'); }\n";
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: false,
            drupal: false,
            twig: false,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    assert!(map.typed_receiver_sites.is_empty());
}

#[test]
fn a_drupal_project_records_container_reads_but_no_declarations() {
    let php = "<?php\nfunction f($container, $violation) {\n    $container->get('acme.greeter');\n    $container->getParameter('acme.limit');\n    $violation->setParameter('@value', $value);\n}\n";
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: true,
            drupal: false,
            twig: true,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    assert_eq!(
        receivers(&map),
        vec![
            ("acme.greeter", ReceiverClass::ContainerLookup, false),
            ("acme.limit", ReceiverClass::ParameterHolder, false),
        ]
    );
}

#[cfg(feature = "twig")]
#[test]
fn only_renders_are_recorded_in_a_twig_project() {
    let php = "<?php\nfunction f($container, $twig) {\n    $container->get('app.mailer');\n    $twig->render('index.html');\n}\n";
    let arena = mago_allocator::LocalArena::new();
    let file_id = mago_database::file::FileId::new(b"test.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, php.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let map = crate::symbol_map::extraction::extract_symbol_map_for_index(
        program,
        php,
        &names,
        crate::symbol_map::extraction::Frameworks {
            laravel: false,
            symfony: false,
            service_container: false,
            drupal: false,
            twig: true,
            doctrine: false,
            yii_params: false,
            tempest: false,
            magento: false,
        },
        None,
    );
    assert_eq!(
        receivers(&map),
        vec![("index.html", ReceiverClass::TemplateRenderer, false)]
    );
}
