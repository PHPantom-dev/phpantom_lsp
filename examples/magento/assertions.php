<?php
/**
 * Magento Demo Assertions
 *
 * Run: php examples/magento/assertions.php
 *
 * These assertions read the demo's declarations with Magento's own
 * converters, generate the classes Magento generates for it with Magento's
 * own code generators, and check with reflection that every name the demo
 * declares, and every claim its comments make, holds. PHPantom reads the
 * same files statically, so a name that only it believes in is a bug in the
 * demo. Requires no database and does not boot the application.
 */

require_once __DIR__ . '/vendor/autoload.php';

use Acme\Shop\Api\CartRepositoryInterface;
use Acme\Shop\Api\Data\CartInterface;
use Acme\Shop\Block\Cart as CartBlock;
use Acme\Shop\Controller\Adminhtml\Cart\Index as AdminCartIndex;
use Acme\Shop\Controller\Cart\Checkout as CheckoutAction;
use Acme\Shop\Controller\Cart\Index as CartIndex;
use Acme\Shop\Cron\PurgeCarts;
use Acme\Shop\Model\Cache\CartType;
use Acme\Shop\Model\Cart;
use Acme\Shop\Model\CartRepository;
use Acme\Shop\Model\Checkout;
use Acme\Shop\Model\Config;
use Acme\Shop\Model\ResourceModel\Cart as CartResource;
use Acme\Shop\Model\ResourceModel\Cart\Collection as CartCollection;
use Acme\Shop\Observer\Notify;
use Acme\Shop\Plugin\CartLimit;
use Acme\Shop\ViewModel\CartSummary;
use Magento\Backend\App\Action as BackendAction;
use Magento\Customer\Model\Session;
use Magento\Framework\Acl\AclResource\Config\Converter\Dom as AclConverter;
use Magento\Framework\Api\Code\Generator\ExtensionAttributesGenerator;
use Magento\Framework\Api\Code\Generator\ExtensionAttributesInterfaceGenerator;
use Magento\Framework\Api\ExtensionAttribute\Config as ExtensionAttributesConfig;
use Magento\Framework\Api\ExtensionAttribute\Config\Converter as ExtensionAttributesConverter;
use Magento\Framework\Api\ExtensionAttributesInterface;
use Magento\Framework\Cache\Config\Converter as CacheConverter;
use Magento\Framework\Cache\FrontendInterface;
use Magento\Framework\App\Action\HttpGetActionInterface;
use Magento\Framework\App\Action\HttpPostActionInterface;
use Magento\Framework\App\ObjectManager as AppObjectManager;
use Magento\Framework\App\Route\Config\Converter as RoutesConverter;
use Magento\Framework\Code\Generator\Io;
use Magento\Framework\Component\ComponentRegistrar;
use Magento\Framework\Controller\Result\Json;
use Magento\Framework\Controller\ResultFactory;
use Magento\Framework\Data\Argument\InterpreterInterface;
use Magento\Framework\DB\Select;
use Magento\Framework\Escaper;
use Magento\Framework\Event\Config\Converter as EventsConverter;
use Magento\Cron\Model\Config\Converter\Xml as CrontabConverter;
use Magento\Framework\Event\ObserverInterface;
use Magento\Framework\Filesystem\Driver\File;
use Magento\Framework\Interception\Definition\Runtime as InterceptionRuntimeDefinition;
use Magento\Framework\Locale\LocaleFormatter;
use Magento\Framework\Logger\Monolog;
use Magento\Framework\Model\AbstractExtensibleModel;
use Magento\Framework\Model\ResourceModel\Db\AbstractDb;
use Magento\Framework\Model\ResourceModel\Db\Collection\AbstractCollection;
use Magento\Framework\Module\Declaration\Converter\Dom as ModuleConverter;
use Magento\Framework\ObjectManager\Code\Generator\Factory as FactoryGenerator;
use Magento\Framework\ObjectManager\Code\Generator\Proxy as ProxyGenerator;
use Magento\Framework\ObjectManager\Config\Config as ObjectManagerConfig;
use Magento\Framework\ObjectManager\Config\Mapper\Dom as DiMapper;
use Magento\Framework\ObjectManager\Definition\Runtime as RuntimeDefinition;
use Magento\Framework\ObjectManager\Factory\Dynamic\Developer as DeveloperFactory;
use Magento\Framework\ObjectManager\Relations\Runtime as RuntimeRelations;
use Magento\Framework\Reflection\TypeProcessor;
use Magento\Framework\View\Element\AbstractBlock;
use Magento\Framework\View\Element\Block\ArgumentInterface;
use Magento\Framework\View\Element\Template;
use Magento\Framework\View\Helper\SecureHtmlRenderer;
use Magento\Framework\View\Result\Page;
use Magento\Framework\View\TemplateEngine\Php as PhpTemplateEngine;
use Magento\Quote\Model\Quote;
use Magento\Webapi\Model\Config\Converter as WebapiConverter;
use Psr\Log\LoggerInterface;
use Psr\Log\NullLogger;

$passed = 0;
$failed = 0;

function check(string $label, bool $condition): void
{
    global $passed, $failed;
    if ($condition) {
        $passed++;
    } else {
        $failed++;
        echo "FAIL: $label\n";
    }
}

function dom(string $file): DOMDocument
{
    $document = new DOMDocument();
    if (!$document->load($file)) {
        throw new RuntimeException("Cannot read $file");
    }
    return $document;
}

/**
 * The first node `$query` selects in `$file`, or null.
 */
function xpathNode(string $file, string $query): ?DOMElement
{
    $node = (new DOMXPath(dom($file)))->query($query)->item(0);
    return $node instanceof DOMElement ? $node : null;
}

/**
 * The ACL resource `$id` in the tree Magento's ACL converter builds, or null.
 *
 * @param array<int|string, mixed> $resources
 * @return array<string, mixed>|null
 */
function aclResource(array $resources, string $id): ?array
{
    foreach ($resources as $resource) {
        if (!is_array($resource)) {
            continue;
        }
        if (($resource['id'] ?? null) === $id) {
            return $resource;
        }
        $found = aclResource($resource['children'] ?? [], $id);
        if ($found !== null) {
            return $found;
        }
    }
    return null;
}

/**
 * Generate `$generator`'s class, load it, and return its file.
 */
function generateClass(\Magento\Framework\Code\Generator\EntityAbstract $generator, string $label): string
{
    $file = $generator->generate();
    if (!is_string($file)) {
        throw new RuntimeException("Magento could not generate $label: " . implode('; ', $generator->getErrors()));
    }
    require_once $file;
    return $file;
}

/**
 * The type a `@return` tag in `$method`'s docblock names.
 */
function docReturn(ReflectionMethod $method): ?string
{
    return preg_match('/@return\s+(\S+)/', (string) $method->getDocComment(), $match) ? $match[1] : null;
}

$module = __DIR__ . '/app/code/Acme/Shop';
$theme = __DIR__ . '/app/design/frontend/Acme/luma_child';
$registrar = new ComponentRegistrar();

// ─── Module and theme ───────────────────────────────────────────────────────

// app/etc/NonComposerComponentRegistration.php, which Composer autoloads,
// includes every registration.php under app/code and app/design.
check('registration.php registers Acme_Shop from app/code/Acme/Shop', $registrar->getPath(ComponentRegistrar::MODULE, 'Acme_Shop') === $module);
check('registration.php registers the frontend/Acme/luma_child theme', $registrar->getPath(ComponentRegistrar::THEME, 'frontend/Acme/luma_child') === $theme);
check("Magento_Catalog is registered from vendor/", str_starts_with((string) $registrar->getPath(ComponentRegistrar::MODULE, 'Magento_Catalog'), __DIR__ . '/vendor/magento/'));

$modules = (new ModuleConverter())->convert(dom("$module/etc/module.xml"));
check('etc/module.xml declares Acme_Shop', isset($modules['Acme_Shop']));
check('etc/module.xml names its module as registration.php registers it, the name the module list keys it by', array_keys($modules) === ['Acme_Shop'] && $registrar->getPath(ComponentRegistrar::MODULE, array_key_first($modules)) === $module);
foreach ($modules['Acme_Shop']['sequence'] ?? [] as $dependency) {
    check("Acme_Shop loads after $dependency, a module the project has", $registrar->getPath(ComponentRegistrar::MODULE, $dependency) !== null);
}
check('etc/module.xml names three modules in its sequence', count($modules['Acme_Shop']['sequence'] ?? []) === 3);
check("The module manager's isEnabled() takes a module name", (new ReflectionMethod(\Magento\Framework\Module\Manager::class, 'isEnabled'))->getParameters()[0]->getName() === 'moduleName');
check("Config asks whether Magento_Catalog is enabled", str_contains((string) file_get_contents("$module/Model/Config.php"), "isEnabled('Magento_Catalog')"));

check("theme.xml's parent is Magento/luma", xpathNode("$theme/theme.xml", '/theme/parent')?->textContent === 'Magento/luma');
check('Magento/luma is a registered theme', $registrar->getPath(ComponentRegistrar::THEME, 'frontend/Magento/luma') !== null);

// ─── Model, resource model, collection ──────────────────────────────────────

check('Cart is an extensible model behind CartInterface', is_subclass_of(Cart::class, AbstractExtensibleModel::class) && is_subclass_of(Cart::class, CartInterface::class));

$resource = (new ReflectionClass(CartResource::class))->newInstanceWithoutConstructor();
(new ReflectionMethod(CartResource::class, '_construct'))->invoke($resource);
$mainTable = (new ReflectionProperty(AbstractDb::class, '_mainTable'))->getValue($resource);
$idField = (new ReflectionProperty(AbstractDb::class, '_idFieldName'))->getValue($resource);
check("The resource model's main table is acme_cart", $mainTable === 'acme_cart');
check("The resource model's ID field is cart_id", $idField === 'cart_id');
check('etc/db_schema.xml declares acme_cart', xpathNode("$module/etc/db_schema.xml", "/schema/table[@name='acme_cart']") !== null);
foreach (['cart_id', 'customer_id', 'status'] as $column) {
    check("etc/db_schema.xml declares acme_cart.$column", xpathNode("$module/etc/db_schema.xml", "/schema/table[@name='acme_cart']/column[@name='$column']") !== null);
}
check("A resource model's getTable() takes the table's name", (new ReflectionMethod(AbstractDb::class, 'getTable'))->getParameters()[0]->getName() === 'tableName');
$foreignKey = xpathNode("$module/etc/db_schema.xml", "/schema/table[@name='acme_cart']/constraint[@referenceTable]");
check('The foreign key references customer_entity.entity_id', $foreignKey?->getAttribute('referenceTable') === 'customer_entity' && $foreignKey->getAttribute('referenceColumn') === 'entity_id');
check("Magento_Customer's etc/db_schema.xml declares customer_entity.entity_id", xpathNode(__DIR__ . '/vendor/magento/module-customer/etc/db_schema.xml', "/schema/table[@name='customer_entity']/column[@name='entity_id']") !== null);
check("Magento_Quote's etc/db_schema.xml declares quote", xpathNode(__DIR__ . '/vendor/magento/module-quote/etc/db_schema.xml', "/schema/table[@name='quote']") !== null);
check('The resource model reads the quote table', str_contains((string) file_get_contents("$module/Model/ResourceModel/Cart.php"), "getTable('quote')"));
$select = (new ReflectionClass(Select::class))->newInstanceWithoutConstructor();
(new ReflectionProperty(Zend_Db_Select::class, '_parts'))->setValue($select, (new ReflectionClass(Zend_Db_Select::class))->getStaticPropertyValue('_partsInit'));
check("Zend_Db_Select's fluent methods return the Select they are called on", $select->from('acme_cart', ['cart_id'])->group('customer_id')->order('cart_id') === $select);
check('CartInterface names its columns', CartInterface::CART_ID === 'cart_id' && CartInterface::CUSTOMER_ID === 'customer_id' && CartInterface::STATUS === 'status');

$collection = (new ReflectionClass(CartCollection::class))->newInstanceWithoutConstructor();
(new ReflectionMethod(CartCollection::class, '_construct'))->invoke($collection);
check('The collection is a resource model collection', is_subclass_of(CartCollection::class, AbstractCollection::class));
check('The collection holds Cart models', (new ReflectionProperty(AbstractCollection::class, '_model'))->getValue($collection) === Cart::class);
check('The collection loads through the Cart resource model', (new ReflectionProperty(AbstractCollection::class, '_resourceModel'))->getValue($collection) === CartResource::class);

// ─── Dependency injection ───────────────────────────────────────────────────

// The production interpreter builds the argument values; reading the
// declaration only needs them as written.
$rawArguments = new class () implements InterpreterInterface {
    /** @param array<string, mixed> $data */
    public function evaluate(array $data)
    {
        return $data;
    }
};
$di = (new DiMapper($rawArguments))->convert(dom("$module/etc/di.xml"));
check('etc/di.xml prefers CartRepository for CartRepositoryInterface', ($di['preferences'][CartRepositoryInterface::class] ?? null) === CartRepository::class);
check('etc/di.xml prefers Cart for CartInterface', ($di['preferences'][CartInterface::class] ?? null) === Cart::class);
check('The preferred classes implement their interfaces', is_subclass_of(CartRepository::class, CartRepositoryInterface::class) && is_subclass_of(Cart::class, CartInterface::class));

$logger = 'Acme\Shop\Model\Logger';
check("$logger is a virtual type of Monolog", ($di[$logger]['type'] ?? null) === Monolog::class);
check("$logger is no class", !class_exists($logger));
check("$logger's name argument is a constructor parameter of Monolog", isset($di[$logger]['arguments']['name']) && in_array('name', array_map(static fn (ReflectionParameter $p): string => $p->getName(), (new ReflectionMethod(Monolog::class, '__construct'))->getParameters()), true));
check('Monolog is a LoggerInterface', is_subclass_of(Monolog::class, LoggerInterface::class));
check("$logger's name argument is Config::LOG_CHANNEL", ($di[$logger]['arguments']['name']['xsi:type'] ?? null) === 'const' && ($di[$logger]['arguments']['name']['value'] ?? null) === 'Acme\Shop\Model\Config::LOG_CHANNEL');
check("Magento's const interpreter reads Config::LOG_CHANNEL", (new \Magento\Framework\Data\Argument\Interpreter\Constant())->evaluate($di[$logger]['arguments']['name']) === Config::LOG_CHANNEL);
foreach ([CartRepository::class, Notify::class] as $class) {
    check("etc/di.xml gives $class's logger argument the $logger virtual type", ($di[$class]['arguments']['logger']['xsi:type'] ?? null) === 'object' && ($di[$class]['arguments']['logger']['value'] ?? null) === $logger);
    $parameter = array_values(array_filter((new ReflectionMethod($class, '__construct'))->getParameters(), static fn (ReflectionParameter $p): bool => $p->getName() === 'logger'))[0] ?? null;
    check("$class's constructor takes \$logger as a LoggerInterface", $parameter?->getType()?->__toString() === LoggerInterface::class);
}

// What "Give $eventManager through di.xml" writes in Checkout.php.
check("etc/di.xml gives Checkout no eventManager argument yet", !isset($di[Checkout::class]['arguments']['eventManager']));
$eventManagerParameter = array_values(array_filter((new ReflectionMethod(Checkout::class, '__construct'))->getParameters(), static fn (ReflectionParameter $p): bool => $p->getName() === 'eventManager'))[0] ?? null;
check("Checkout's constructor takes \$eventManager as a ManagerInterface", $eventManagerParameter?->getType()?->__toString() === \Magento\Framework\Event\ManagerInterface::class);
$given = new DOMDocument();
$given->loadXML('<config><type name="Acme\Shop\Model\Checkout"><arguments><argument name="eventManager" xsi:type="object" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">Magento\Framework\Event\ManagerInterface</argument></arguments></type></config>');
$given = (new DiMapper($rawArguments))->convert($given);
check('Magento reads the argument the action writes as an object argument of ManagerInterface', ($given[Checkout::class]['arguments']['eventManager']['xsi:type'] ?? null) === 'object' && ($given[Checkout::class]['arguments']['eventManager']['value'] ?? null) === \Magento\Framework\Event\ManagerInterface::class);

check('etc/di.xml registers the acme_cart_limit plugin on Quote', ($di[Quote::class]['plugins']['acme_cart_limit']['instance'] ?? null) === CartLimit::class);

// ─── Object manager and result factory ──────────────────────────────────────

// An object manager with core's runtime definitions and one preference is
// enough to build what the demo asks it for.
$objectManagerConfig = new ObjectManagerConfig(new RuntimeRelations(), new RuntimeDefinition());
$objectManagerConfig->extend(['preferences' => [LoggerInterface::class => NullLogger::class]]);
$objectManagerFactory = new DeveloperFactory($objectManagerConfig);
$objectManager = new AppObjectManager($objectManagerFactory, $objectManagerConfig);
$objectManagerFactory->setObjectManager($objectManager);
AppObjectManager::setInstance($objectManager);
check('The object manager gets the LoggerInterface it is asked for', AppObjectManager::getInstance()->get(LoggerInterface::class) instanceof LoggerInterface);
check('The object manager creates the class it is asked for', $objectManager->create(Escaper::class) instanceof Escaper);
$checkoutLogger = array_values(array_filter((new ReflectionMethod(Checkout::class, '__construct'))->getParameters(), static fn (ReflectionParameter $p): bool => $p->getName() === 'logger'))[0] ?? null;
check("Checkout's constructor takes an optional ?LoggerInterface \$logger", $checkoutLogger?->isOptional() === true && (string) $checkoutLogger->getType() === '?' . LoggerInterface::class);
// The virtual type as etc/di.xml declares it, its argument interpreted.
$objectManagerConfig->extend([$logger => ['type' => Monolog::class, 'arguments' => ['name' => 'acme']]]);
check("The object manager builds a Monolog for the $logger virtual type", get_class($objectManager->get($logger)) === Monolog::class);
check('Checkout asks the object manager for the virtual type', str_contains((string) file_get_contents("$module/Model/Checkout.php"), '->get(Logger::class)') && \Acme\Shop\Model\Logger::class === $logger);

$resultTypes = (new ReflectionProperty(ResultFactory::class, 'typeMap'))->getDefaultValue();
check('ResultFactory builds a Page for TYPE_PAGE', ($resultTypes[ResultFactory::TYPE_PAGE] ?? null) === Page::class);
check('ResultFactory builds a Json for TYPE_JSON', ($resultTypes[ResultFactory::TYPE_JSON] ?? null) === Json::class);
$adminPage = trim((string) xpathNode(__DIR__ . '/vendor/magento/module-backend/etc/adminhtml/di.xml', "//type[@name='Magento\\Framework\\Controller\\ResultFactory']//item[@name='page']/item[@name='class']")?->textContent);
check("The admin area's ResultFactory builds a subclass of Page for TYPE_PAGE", $adminPage !== '' && is_subclass_of($adminPage, Page::class));
check('The admin controller asks the result factory for TYPE_PAGE', str_contains((string) file_get_contents("$module/Controller/Adminhtml/Cart/Index.php"), 'resultFactory->create(ResultFactory::TYPE_PAGE)'));
check("Only the admin area's Page has setActiveMenu()", method_exists($adminPage, 'setActiveMenu') && !method_exists(Page::class, 'setActiveMenu'));
check('The admin controller is a backend action, which runs in the admin area', is_subclass_of(AdminCartIndex::class, BackendAction::class));
check('The admin controller sets the active menu', str_contains((string) file_get_contents("$module/Controller/Adminhtml/Cart/Index.php"), '$page->setActiveMenu('));

// ─── Generated classes ──────────────────────────────────────────────────────

$generated = sys_get_temp_dir() . '/phpantom-magento-demo-' . getmypid();
$io = new Io(new File(), $generated);
register_shutdown_function(static function () use ($generated): void {
    if (is_dir($generated)) {
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($generated, FilesystemIterator::SKIP_DOTS), RecursiveIteratorIterator::CHILD_FIRST) as $entry) {
            $entry->isDir() ? rmdir($entry->getPathname()) : unlink($entry->getPathname());
        }
        rmdir($generated);
    }
});

check('Nothing declares CartFactory', !class_exists('Acme\Shop\Model\CartFactory'));
generateClass(new FactoryGenerator(Cart::class, 'Acme\Shop\Model\CartFactory', $io), 'CartFactory');
$create = new ReflectionMethod('Acme\Shop\Model\CartFactory', 'create');
check("The generated CartFactory::create() takes an array of data", $create->getParameters()[0]->getName() === 'data' && $create->getParameters()[0]->isDefaultValueAvailable());
check('The generated CartFactory::create() returns a Cart', ltrim((string) docReturn($create), '\\') === Cart::class);
check("CartRepository's constructor takes a CartFactory", (string) (new ReflectionMethod(CartRepository::class, '__construct'))->getParameters()[0]->getType() === 'Acme\Shop\Model\CartFactory');

$collectionFactory = 'Acme\Shop\Model\ResourceModel\Cart\CollectionFactory';
check('Nothing declares the collection factory', !class_exists($collectionFactory));
generateClass(new FactoryGenerator(CartCollection::class, $collectionFactory, $io), 'CollectionFactory');
check("The generated collection factory's create() returns the collection", ltrim((string) docReturn(new ReflectionMethod($collectionFactory, 'create')), '\\') === CartCollection::class);
check("PurgeCarts's constructor takes the collection factory", (string) (new ReflectionMethod(PurgeCarts::class, '__construct'))->getParameters()[1]->getType() === $collectionFactory);

check('Nothing declares Session\Proxy', !class_exists('Magento\Customer\Model\Session\Proxy', false));
generateClass(new ProxyGenerator(Session::class, 'Magento\Customer\Model\Session\Proxy', $io), 'Session\Proxy');
check('The generated Session\Proxy is a Session', is_subclass_of('Magento\Customer\Model\Session\Proxy', Session::class));
check('The generated Session\Proxy forwards isLoggedIn() and getCustomerId()', (new ReflectionMethod('Magento\Customer\Model\Session\Proxy', 'isLoggedIn'))->getDeclaringClass()->getName() === 'Magento\Customer\Model\Session\Proxy' && method_exists('Magento\Customer\Model\Session\Proxy', 'getCustomerId'));
check("Checkout's constructor takes a Session\\Proxy", (string) (new ReflectionMethod(Checkout::class, '__construct'))->getParameters()[2]->getType() === 'Magento\Customer\Model\Session\Proxy');

$extensionAttributes = (new ExtensionAttributesConverter())->convert(dom("$module/etc/extension_attributes.xml"));
$cartAttributes = $extensionAttributes[CartInterface::class] ?? [];
check('etc/extension_attributes.xml adds gift_note and customer to CartInterface', array_keys($cartAttributes) === ['gift_note', 'customer']);
$extensionConfig = (new ReflectionClass(ExtensionAttributesConfig::class))->newInstanceWithoutConstructor();
(new ReflectionProperty(\Magento\Framework\Config\Data::class, '_data'))->setValue($extensionConfig, $extensionAttributes);
foreach ([ExtensionAttributesInterfaceGenerator::class, ExtensionAttributesGenerator::class] as $generatorClass) {
    $resultClass = $generatorClass === ExtensionAttributesGenerator::class ? 'Acme\Shop\Api\Data\CartExtension' : 'Acme\Shop\Api\Data\CartExtensionInterface';
    $generator = new $generatorClass($extensionConfig, 'Acme\Shop\Api\Data\Cart', $resultClass, $io);
    (new ReflectionProperty(ExtensionAttributesGenerator::class, 'typeProcessor'))->setValue($generator, new TypeProcessor());
    generateClass($generator, $resultClass);
}
check('The generated CartExtensionInterface is an ExtensionAttributesInterface', is_subclass_of('Acme\Shop\Api\Data\CartExtensionInterface', ExtensionAttributesInterface::class));
check('The generated CartExtension implements CartExtensionInterface', is_subclass_of('Acme\Shop\Api\Data\CartExtension', 'Acme\Shop\Api\Data\CartExtensionInterface'));
check('getGiftNote() returns string|null', docReturn(new ReflectionMethod('Acme\Shop\Api\Data\CartExtensionInterface', 'getGiftNote')) === 'string|null');
check('getCustomer() returns a CustomerInterface or null', ltrim((string) docReturn(new ReflectionMethod('Acme\Shop\Api\Data\CartExtensionInterface', 'getCustomer')), '\\') === 'Magento\Customer\Api\Data\CustomerInterface|null');
check('setGiftNote() returns $this', docReturn(new ReflectionMethod('Acme\Shop\Api\Data\CartExtensionInterface', 'setGiftNote')) === '$this');
check('setCustomer() takes a CustomerInterface', (string) (new ReflectionMethod('Acme\Shop\Api\Data\CartExtensionInterface', 'setCustomer'))->getParameters()[0]->getType() === 'Magento\Customer\Api\Data\CustomerInterface');
check("CartInterface::getExtensionAttributes() returns what Magento generates", (string) (new ReflectionMethod(CartInterface::class, 'getExtensionAttributes'))->getReturnType() === '?Acme\Shop\Api\Data\CartExtensionInterface');

// ─── Plugin ─────────────────────────────────────────────────────────────────

$intercepted = (new ReflectionMethod(Quote::class, 'addProduct'))->getParameters();
$before = (new ReflectionMethod(CartLimit::class, 'beforeAddProduct'))->getParameters();
check('beforeAddProduct() takes the Quote first', (string) $before[0]->getType() === Quote::class);
check("beforeAddProduct() then takes addProduct()'s leading parameters", array_map(static fn (ReflectionParameter $p): string => $p->getName(), array_slice($before, 1)) === array_map(static fn (ReflectionParameter $p): string => $p->getName(), array_slice($intercepted, 0, count($before) - 1)));
check("Magento's interception reads beforeAddProduct() as a before plugin of addProduct()", (new InterceptionRuntimeDefinition())->getMethodList(CartLimit::class) === ['addProduct' => InterceptionRuntimeDefinition::LISTENER_BEFORE]);
check('addProduct() is public, not final, not static', (new ReflectionMethod(Quote::class, 'addProduct'))->isPublic() && !(new ReflectionMethod(Quote::class, 'addProduct'))->isFinal() && !(new ReflectionMethod(Quote::class, 'addProduct'))->isStatic());

// ─── Data object magic accessors ────────────────────────────────────────────

check("The customer session's __call is SessionManager's", (new ReflectionMethod(Session::class, '__call'))->getDeclaringClass()->getName() === \Magento\Framework\Session\SessionManager::class);
check("Cart's __call is DataObject's", (new ReflectionMethod(Cart::class, '__call'))->getDeclaringClass()->getName() === \Magento\Framework\DataObject::class);
$data = new \Magento\Framework\DataObject();
check('A magic setter returns the data object, and a magic has*() a bool', $data->setAcmeLastCartId(7) === $data && $data->hasAcmeLastCartId() === true && $data->getAcmeLastCartId() === 7 && $data->unsAcmeLastCartId() === $data && $data->hasAcmeLastCartId() === false);
// Called by a variable name, since PHPantom reports both calls as the
// unknown methods they are.
$rejected = 'applyAcmeLastCartId';
try {
    $data->$rejected();
    check('A magic name outside get, set, uns, and has throws', false);
} catch (\Magento\Framework\Exception\LocalizedException) {
    check('A magic name outside get, set, uns, and has throws', true);
}
$rejected = 'GetAcmeLastCartId';
try {
    $data->$rejected();
    check('The prefix is compared as written', false);
} catch (\Magento\Framework\Exception\LocalizedException) {
    check('The prefix is compared as written', true);
}
$sessionCall = new ReflectionMethod(\Magento\Framework\Session\SessionManager::class, '__call');
$sessionSource = implode('', array_slice((array) file((string) $sessionCall->getFileName()), $sessionCall->getStartLine() - 1, $sessionCall->getEndLine() - $sessionCall->getStartLine() + 1));
check("SessionManager::__call() answers get, set, uns, and has, and returns the session where its storage returns itself", str_contains($sessionSource, "['get', 'set', 'uns', 'has']") && str_contains($sessionSource, '$return === $this->storage ? $this : $return'));
check('regenerateId() returns the session', str_contains((string) (new ReflectionMethod(Session::class, 'regenerateId'))->getDocComment(), '@return $this'));

// ─── Events ─────────────────────────────────────────────────────────────────

$events = (new EventsConverter())->convert(dom("$module/etc/events.xml"));
check('etc/events.xml attaches acme_notify to acme_cart_checked_out', ($events['acme_cart_checked_out']['acme_notify']['instance'] ?? null) === Notify::class);
check('Notify is an observer', is_subclass_of(Notify::class, ObserverInterface::class));
check('etc/events.xml turns off an observer by its name', ($events['customer_logout']['wishlist']['disabled'] ?? false) === true && !isset($events['customer_logout']['wishlist']['instance']));
check("Magento_Wishlist declares the observer etc/events.xml turns off, in the storefront", isset((new EventsConverter())->convert(dom(__DIR__ . '/vendor/magento/module-wishlist/etc/frontend/events.xml'))['customer_logout']['wishlist']['instance']));
check("Magento_Checkout declares the observer set_checkout_quote_id on sales_quote_save_after globally", ((new EventsConverter())->convert(dom(__DIR__ . '/vendor/magento/module-checkout/etc/events.xml'))['sales_quote_save_after']['set_checkout_quote_id']['instance'] ?? null) === \Magento\Checkout\Observer\SalesQuoteSaveAfterObserver::class);
check("Core's Magento_Checkout observes events in vendor/, which completion offers", (new EventsConverter())->convert(dom(__DIR__ . '/vendor/magento/module-checkout/etc/frontend/events.xml')) !== []);
check('Checkout dispatches acme_cart_checked_out with a cart key',str_contains((string) file_get_contents("$module/Model/Checkout.php"), "dispatch('acme_cart_checked_out', ['cart' => \$cart])"));

// ─── Cron jobs and web API ──────────────────────────────────────────────────

$crontab = (new CrontabConverter())->convert(dom("$module/etc/crontab.xml"));
$purge = $crontab['default']['acme_purge_carts'] ?? [];
check('etc/crontab.xml runs PurgeCarts::execute() as acme_purge_carts', ($purge['instance'] ?? null) === PurgeCarts::class && ($purge['method'] ?? null) === 'execute' && (new ReflectionMethod(PurgeCarts::class, 'execute'))->isPublic());
check('addOpenFilter() returns the collection', docReturn(new ReflectionMethod(CartCollection::class, 'addOpenFilter')) === '$this');
check("The collection's iterator says nothing of its items", docReturn(new ReflectionMethod(CartCollection::class, 'getIterator')) === '\ArrayIterator');
$purgeSource = (string) file_get_contents("$module/Cron/PurgeCarts.php");
check('PurgeCarts types the carts it walks in a plain comment, not a docblock', str_contains($purgeSource, '/* @var $cart \Acme\Shop\Model\Cart */') && !str_contains($purgeSource, '/** @var'));
check("PurgeCarts deletes a cart through the repository, which takes the Cart the collection holds", is_subclass_of(Cart::class, CartInterface::class) && (string) (new ReflectionMethod(CartRepositoryInterface::class, 'delete'))->getParameters()[0]->getType() === CartInterface::class);

$webapi = (new WebapiConverter())->convert(dom("$module/etc/webapi.xml"));
$getCart = $webapi['routes']['/V1/acme/carts/:cartId']['GET'] ?? [];
check('etc/webapi.xml serves GET /V1/acme/carts/:cartId with CartRepositoryInterface::getById()', ($getCart['service']['class'] ?? null) === CartRepositoryInterface::class && ($getCart['service']['method'] ?? null) === 'getById' && (new ReflectionMethod(CartRepositoryInterface::class, 'getById'))->isPublic());
check('etc/webapi.xml guards the route with Acme_Shop::carts, which etc/acl.xml declares', isset($getCart['resources']['Acme_Shop::carts']));

// What "Add web API route for CartRepositoryInterface::save()" writes.
check('etc/webapi.xml has no route for save() yet', array_filter($webapi['routes'] ?? [], static fn (array $methods): bool => array_filter($methods, static fn (array $route): bool => ($route['service']['method'] ?? null) === 'save') !== []) === []);
check('save() has no @return yet', preg_match('/^\s*\*\s*@return\b/m', (string) (new ReflectionMethod(CartRepositoryInterface::class, 'save'))->getDocComment()) === 0);
$writtenRoute = new DOMDocument();
$writtenRoute->loadXML('<routes><route url="/V1/acme-shop/cart" method="POST"><service class="Acme\Shop\Api\CartRepositoryInterface" method="save"/><resources><resource ref="Acme_Shop::carts"/></resources></route></routes>');
$writtenRoute = (new WebapiConverter())->convert($writtenRoute)['routes']['/V1/acme-shop/cart']['POST'] ?? [];
check('Magento reads the route the action writes as POST /V1/acme-shop/cart for save(), guarded by Acme_Shop::carts', ($writtenRoute['service']['method'] ?? null) === 'save' && isset($writtenRoute['resources']['Acme_Shop::carts']));
check('Acme_Shop::carts is the first resource of the module etc/acl.xml declares', preg_match('/id="(Acme_Shop::[^"]*)"/', (string) file_get_contents("$module/etc/acl.xml"), $firstResource) === 1 && $firstResource[1] === 'Acme_Shop::carts');

// What "Create service interface for Config" writes.
check('The module has no Api/ConfigInterface.php yet', !file_exists("$module/Api/ConfigInterface.php"));
$configMethods = array_values(array_map(static fn (ReflectionMethod $method): string => $method->getName(), array_filter((new ReflectionClass(Config::class))->getMethods(ReflectionMethod::IS_PUBLIC), static fn (ReflectionMethod $method): bool => !$method->isStatic() && !str_starts_with($method->getName(), '__'))));
check('Config has the public methods the interface declares', $configMethods === ['isEnabled', 'getLimit', 'getHeading', 'hasCatalog']);

// Magento reads a service method's output, and every method of the data
// interface it returns, from the docblocks.
$typeProcessor = new \Magento\Framework\Reflection\TypeProcessor();
$described = static function (string $class, string $method) use ($typeProcessor): bool {
    try {
        $typeProcessor->getGetterReturnType(new \Laminas\Code\Reflection\MethodReflection($class, $method));
        return true;
    } catch (\InvalidArgumentException) {
        return false;
    }
};
check('Magento reads the return type of getById() from its docblock', $described(CartRepositoryInterface::class, 'getById'));
$cartMethods = array_map(static fn (ReflectionMethod $method): string => $method->getName(), (new ReflectionClass(CartInterface::class))->getMethods());
check('Magento reads the return type of every method of CartInterface from its docblock', array_filter($cartMethods, static fn (string $method): bool => !$described(CartInterface::class, $method)) === []);
$withoutReturn = 'Acme\Shop\Demo\WithoutReturn';
eval('namespace Acme\Shop\Demo; interface WithoutReturn { /** @param int $cartId */ public function getById(int $cartId): \Acme\Shop\Api\Data\CartInterface; }');
check('Without @return, Magento cannot describe getById()', !$described($withoutReturn, 'getById'));

// ─── Routes and controllers ─────────────────────────────────────────────────

$frontendRoutes = (new RoutesConverter())->convert(dom("$module/etc/frontend/routes.xml"));
check('etc/frontend/routes.xml maps the front name acme to Acme_Shop', ($frontendRoutes['standard']['routes']['acme']['frontName'] ?? null) === 'acme' && in_array('Acme_Shop', $frontendRoutes['standard']['routes']['acme']['modules'] ?? [], true));
check('acme/cart/index is Acme\Shop\Controller\Cart\Index, a GET action', is_subclass_of(CartIndex::class, HttpGetActionInterface::class));
check('acme/cart/checkout is Acme\Shop\Controller\Cart\Checkout, a POST action', is_subclass_of(CheckoutAction::class, HttpPostActionInterface::class));
$appDi = (new DiMapper($rawArguments))->convert(dom(__DIR__ . '/app/etc/di.xml'));
check('app/etc/di.xml prefers Request\Http for RequestInterface', ($appDi['preferences'][\Magento\Framework\App\RequestInterface::class] ?? null) === \Magento\Framework\App\Request\Http::class);
check('Request\Http has getPostValue(), which RequestInterface lacks', method_exists(\Magento\Framework\App\Request\Http::class, 'getPostValue') && !method_exists(\Magento\Framework\App\RequestInterface::class, 'getPostValue'));
check('The checkout action reads the cart ID with getPostValue()', str_contains((string) file_get_contents("$module/Controller/Cart/Checkout.php"), "\$this->request->getPostValue('id')"));

$adminRoutes = (new RoutesConverter())->convert(dom("$module/etc/adminhtml/routes.xml"));
check('etc/adminhtml/routes.xml maps the front name acme_shop to Acme_Shop', ($adminRoutes['admin']['routes']['acme_shop']['frontName'] ?? null) === 'acme_shop' && in_array('Acme_Shop', $adminRoutes['admin']['routes']['acme_shop']['modules'] ?? [], true));
check('acme_shop/cart/index is Acme\Shop\Controller\Adminhtml\Cart\Index, a backend action', is_subclass_of(AdminCartIndex::class, BackendAction::class));
check('Block\Cart links to acme/cart/checkout', str_contains((string) file_get_contents("$module/Block/Cart.php"), "getUrl('acme/cart/checkout')"));
$menu = (new \Magento\Backend\Model\Menu\Config\Converter())->convert(dom("$module/etc/adminhtml/menu.xml"));
$cartsItem = array_values(array_filter($menu, fn (array $item): bool => ($item['id'] ?? null) === 'Acme_Shop::carts'))[0] ?? [];
check('etc/adminhtml/menu.xml links the Carts item to acme_shop/cart/index, the admin action', ($cartsItem['action'] ?? null) === 'acme_shop/cart/index' && ($cartsItem['resource'] ?? null) === 'Acme_Shop::carts');
$salesMenu = (new \Magento\Backend\Model\Menu\Config\Converter())->convert(dom(__DIR__ . '/vendor/magento/module-sales/etc/adminhtml/menu.xml'));
$salesItem = array_values(array_filter($salesMenu, fn (array $item): bool => ($item['id'] ?? null) === 'Magento_Sales::sales' && ($item['type'] ?? 'add') === 'add'))[0] ?? [];
check("The Carts item's parent Magento_Sales::sales is added by Magento_Sales's menu.xml, titled Sales", ($cartsItem['parent'] ?? null) === 'Magento_Sales::sales' && ($salesItem['title'] ?? null) === 'Sales');
check('The acme_cart_index layout gives acme.cart the URL of acme/cart/checkout', xpathNode("$module/view/frontend/layout/acme_cart_index.xml", "//block[@name='acme.cart']/arguments/argument[@name='checkout_url']")?->getAttribute('path') === 'acme/cart/checkout');
$checkoutRoutes = (new RoutesConverter())->convert(dom(__DIR__ . '/vendor/magento/module-checkout/etc/frontend/routes.xml'));
check("Magento_Checkout's route checkout leads checkout/onepage/success to Magento\Checkout\Controller\Onepage\Success", in_array('Magento_Checkout', $checkoutRoutes['standard']['routes']['checkout']['modules'] ?? [], true) && is_subclass_of(\Magento\Checkout\Controller\Onepage\Success::class, \Magento\Framework\App\ActionInterface::class));

// ─── ACL and configuration ──────────────────────────────────────────────────

$acl = (new AclConverter())->convert(dom("$module/etc/acl.xml"));
$aclResources = $acl['config']['acl']['resources'] ?? [];
check('etc/acl.xml declares Acme_Shop::carts, titled Carts', (aclResource($aclResources, 'Acme_Shop::carts')['title'] ?? null) === 'Carts');
check('etc/acl.xml declares Acme_Shop::carts_delete', aclResource($aclResources, 'Acme_Shop::carts_delete') !== null);
check('etc/acl.xml declares Acme_Shop::config', aclResource($aclResources, 'Acme_Shop::config') !== null);
check("The admin action's ADMIN_RESOURCE is Acme_Shop::carts", AdminCartIndex::ADMIN_RESOURCE === 'Acme_Shop::carts');
check("A backend action's _authorization is an AuthorizationInterface whose isAllowed() takes the resource", str_contains((string) (new ReflectionProperty(BackendAction::class, '_authorization'))->getDocComment(), 'AuthorizationInterface') && (new ReflectionMethod(\Magento\Framework\AuthorizationInterface::class, 'isAllowed'))->getParameters()[0]->getName() === 'resource');
check('The admin action asks whether Acme_Shop::carts_delete is allowed', str_contains((string) file_get_contents("$module/Controller/Adminhtml/Cart/Index.php"), "isAllowed('Acme_Shop::carts_delete')"));
check('etc/adminhtml/system.xml guards its section with Acme_Shop::config', xpathNode("$module/etc/adminhtml/system.xml", "//section[@id='acme_shop']/resource")?->textContent === 'Acme_Shop::config');

foreach (['enabled' => Config::XML_PATH_ENABLED, 'limit' => Config::XML_PATH_LIMIT] as $field => $path) {
    check("$path is a field in etc/adminhtml/system.xml", xpathNode("$module/etc/adminhtml/system.xml", "//section[@id='acme_shop']/group[@id='checkout']/field[@id='$field']") !== null && $path === "acme_shop/checkout/$field");
    check("$path has a default in etc/config.xml", xpathNode("$module/etc/config.xml", "/config/default/$path") !== null);
}
check('Config reads acme_shop/checkout/limit', str_contains((string) file_get_contents("$module/Model/Config.php"), "getValue('acme_shop/checkout/limit'"));
check('acme_shop/checkout/limit is labelled Items per Cart, under Acme Shop and Checkout', xpathNode("$module/etc/adminhtml/system.xml", "//section[@id='acme_shop']/label")?->textContent === 'Acme Shop' && xpathNode("$module/etc/adminhtml/system.xml", "//section[@id='acme_shop']/group[@id='checkout']/label")?->textContent === 'Checkout' && xpathNode("$module/etc/adminhtml/system.xml", "//section[@id='acme_shop']/group[@id='checkout']/field[@id='limit']/label")?->textContent === 'Items per Cart');
check('acme_shop/checkout/limit defaults to 10', xpathNode("$module/etc/config.xml", '/config/default/acme_shop/checkout/limit')?->textContent === '10');
check("Magento_Directory's etc/config.xml declares general/locale/code", xpathNode(__DIR__ . '/vendor/magento/module-directory/etc/config.xml', '/config/default/general/locale/code') !== null);

$cacheType = (new CacheConverter())->convert(dom("$module/etc/cache.xml"))['types']['acme_cart'] ?? [];
check('etc/cache.xml declares the acme_cart cache type as Model\Cache\CartType, labelled Acme Carts', ($cacheType['instance'] ?? null) === CartType::class && ($cacheType['label'] ?? null) === 'Acme Carts');
check('CartType is a cache frontend whose identifier is acme_cart', is_subclass_of(CartType::class, FrontendInterface::class) && CartType::TYPE_IDENTIFIER === 'acme_cart');

// ─── Layout, block, view model, templates ───────────────────────────────────

$layout = "$module/view/frontend/layout/acme_cart_index.xml";
$block = xpathNode($layout, "//block[@name='acme.cart']");
check('The acme_cart_index layout declares the acme.cart block as Block\Cart', $block?->getAttribute('class') === CartBlock::class);
check('Block\Cart is a template block', is_subclass_of(CartBlock::class, Template::class));
check('The acme.cart block renders Acme_Shop::cart.phtml', $block?->getAttribute('template') === 'Acme_Shop::cart.phtml');
check('The acme.cart block is given CartSummary as view_model', trim((string) xpathNode($layout, "//block[@name='acme.cart']/arguments/argument[@name='view_model']")?->textContent) === CartSummary::class);
check('CartSummary is a view model', is_subclass_of(CartSummary::class, ArgumentInterface::class));
check("getViewModel() reads a block's view_model argument", (new \Magento\Framework\DataObject(['view_model' => 'model']))->getViewModel() === 'model');
check("The module's cart.phtml reads the view model without a @var tag for it", str_contains((string) file_get_contents("$module/view/frontend/templates/cart.phtml"), '$viewModel = $block->getViewModel();') && !str_contains((string) file_get_contents("$module/view/frontend/templates/cart.phtml"), '$viewModel */'));
check("Acme_Shop::cart.phtml is the module's view/frontend/templates/cart.phtml", is_file($registrar->getPath(ComponentRegistrar::MODULE, 'Acme_Shop') . '/view/frontend/templates/cart.phtml'));
check('Acme/luma_child overrides Acme_Shop::cart.phtml', is_file($registrar->getPath(ComponentRegistrar::THEME, 'frontend/Acme/luma_child') . '/Acme_Shop/templates/cart.phtml'));
$titleThemes = array_map(fn (string $name) => $registrar->getPath(ComponentRegistrar::THEME, $name) . '/Magento_Theme/templates/html/title.phtml', ['frontend/Acme/luma_child', 'frontend/Magento/luma', 'frontend/Magento/blank']);
check("Magento_Theme::html/title.phtml is core's, and luma_child, luma, and blank have no version of it to override", is_file($registrar->getPath(ComponentRegistrar::MODULE, 'Magento_Theme') . '/view/frontend/templates/html/title.phtml') && array_filter($titleThemes, 'is_file') === []);
$layoutCollectors = __DIR__ . '/vendor/magento/magento2-base/app/etc/di.xml';
check('Magento reads a theme\'s layout overrides from layout/override/base and layout/override/theme', array_map(fn (string $name) => trim((string) xpathNode($layoutCollectors, "//virtualType[@name='$name']//argument[@name='subDir']")?->textContent), ['layoutFileSourceOverrideBase', 'layoutFileSourceOverrideTheme']) === ['layout/override/base', 'layout/override/theme']);
$childShop = $registrar->getPath(ComponentRegistrar::THEME, 'frontend/Acme/luma_child') . '/Acme_Shop/layout';
check('luma_child neither extends nor overrides the module\'s acme_cart_index.xml', is_file("$module/view/frontend/layout/acme_cart_index.xml") && !is_file("$childShop/acme_cart_index.xml") && !is_file("$childShop/override/base/acme_cart_index.xml"));
check("A template Block\\Cart names without its module is Acme_Shop's", AbstractBlock::extractModuleName(CartBlock::class) === 'Acme_Shop');
check("Block\\Cart's \$_template is cart.phtml", (new ReflectionProperty(CartBlock::class, '_template'))->getDefaultValue() === 'cart.phtml');
check('Block\Cart links to acme/cart/checkout', str_contains((string) file_get_contents("$module/Block/Cart.php"), "getUrl('acme/cart/checkout')"));

// Layout handles, block names, and aliases.
$theme = __DIR__ . '/vendor/magento/module-theme/view/frontend/layout/default.xml';
check("Magento_Theme's default.xml declares page.main.title as its Title block", xpathNode($theme, "//block[@name='page.main.title']")?->getAttribute('class') === \Magento\Theme\Block\Html\Title::class);
check("Magento_Theme's default.xml declares the content container", xpathNode($theme, "//container[@name='content']") !== null);
check('Title has setPageTitle()', method_exists(\Magento\Theme\Block\Html\Title::class, 'setPageTitle'));
check('The cart action reads page.main.title with getBlock()', str_contains((string) file_get_contents("$module/Controller/Cart/Index.php"), "getBlock('page.main.title')"));
$notes = "$module/view/frontend/layout/acme_cart_notes.xml";
check('The acme_cart_index layout loads the acme_cart_notes handle, a layout file of the module', xpathNode("$module/view/frontend/layout/acme_cart_index.xml", "/page/update[@handle='acme_cart_notes']") !== null && is_file($notes));
$note = xpathNode($notes, "//referenceBlock[@name='acme.cart']/block[@name='acme.cart.note']");
check('The acme_cart_notes layout gives acme.cart a Text child with the alias note', $note?->getAttribute('class') === \Magento\Framework\View\Element\Text::class && $note->getAttribute('as') === 'note');
check('Text has getText()', method_exists(\Magento\Framework\View\Element\Text::class, 'getText'));
check('Block\Cart and the template read the child by its alias', str_contains((string) file_get_contents("$module/Block/Cart.php"), "getChildBlock('note')") && str_contains((string) file_get_contents("$module/view/frontend/templates/cart.phtml"), "getChildHtml('note')"));
$action = xpathNode($notes, "//referenceBlock[@name='acme.cart']/action[@method='setHeading']");
check('The acme_cart_notes layout calls setHeading() on acme.cart, a public method of Block\Cart', $action !== null && (new ReflectionMethod(CartBlock::class, 'setHeading'))->isPublic());
$helper = $action?->getElementsByTagName('argument')->item(0);
check("setHeading() is passed what the helper Config::getHeading() returns", $helper?->getAttribute('xsi:type') === 'helper' && $helper->getAttribute('helper') === Config::class . '::getHeading');
check("Magento's helper interpreter finds Config::getHeading() with method_exists() and can call it", method_exists(Config::class, 'getHeading') && (new ReflectionMethod(Config::class, 'getHeading'))->isPublic() && str_contains((string) file_get_contents((string) (new ReflectionClass(\Magento\Framework\View\Layout\Argument\Interpreter\HelperMethod::class))->getFileName()), 'method_exists($helperClass, $methodName)'));
$structure = new \Magento\Framework\Data\Structure();
$structure->createElement('parent', []);
$structure->createElement('child', []);
$structure->createElement('aliased', []);
$structure->setAsChild('child', 'parent');
$structure->setAsChild('aliased', 'parent', 'short');
check("A child without an alias is its parent's child by its name", $structure->getChildId('parent', 'child') === 'child' && $structure->getChildId('parent', 'short') === 'aliased');

// UI components: the admin layout places acme_cart_listing, whose file is
// in the module's view/adminhtml/ui_component.
$urnResolver = new \Magento\Framework\Config\Dom\UrnResolver();
$adminLayout = "$module/view/adminhtml/layout/acme_shop_cart_index.xml";
$listing = "$module/view/adminhtml/ui_component/acme_cart_listing.xml";
check('The admin cart action is /admin/acme_shop/cart/index, whose handle is acme_shop_cart_index', xpathNode("$module/etc/adminhtml/routes.xml", "//router[@id='admin']/route[@id='acme_shop']") !== null);
check('The acme_shop_cart_index layout places the acme_cart_listing UI component', xpathNode($adminLayout, "//referenceContainer[@name='content']/uiComponent[@name='acme_cart_listing']") !== null);
check('The acme_cart_listing UI component has its file in view/adminhtml/ui_component', is_file($listing));
libxml_set_external_entity_loader([$urnResolver, 'registerEntityLoader']);
check("acme_cart_listing.xml is valid against Magento_Ui's ui_configuration.xsd", @dom($listing)->schemaValidate($urnResolver->getRealPath('urn:magento:module:Magento_Ui:etc/ui_configuration.xsd')));
check('acme_shop_cart_index.xml is valid against the page configuration schema', @dom($adminLayout)->schemaValidate($urnResolver->getRealPath('urn:magento:framework:View/Layout/etc/page_configuration.xsd')));
libxml_set_external_entity_loader(null);
check("Magento_Customer's customer_listing is a UI component of the admin area", is_file(__DIR__ . '/vendor/magento/module-customer/view/adminhtml/ui_component/customer_listing.xml'));

// Static files: the acme_cart_index layout's <head> names the module's
// files, which Magento looks for in each theme's Acme_Shop/web and then in the
// module's view/<area>/web (the static file rule of RulePool).
$frontendLayout = "$module/view/frontend/layout/acme_cart_index.xml";
check("The acme_cart_index layout's head adds Acme_Shop::css/cart.css and Acme_Shop::js/cart.js", xpathNode($frontendLayout, "/page/head/css")?->getAttribute('src') === 'Acme_Shop::css/cart.css' && xpathNode($frontendLayout, "/page/head/script")?->getAttribute('src') === 'Acme_Shop::js/cart.js');
check("Magento's asset repository reads Acme_Shop::js/cart.js as the module's js/cart.js", \Magento\Framework\View\Asset\Repository::extractModule('Acme_Shop::js/cart.js') === ['Acme_Shop', 'js/cart.js']);
$staticRule = (string) file_get_contents((string) (new ReflectionClass(\Magento\Framework\View\Design\Fallback\RulePool::class))->getFileName());
check('Magento looks for a static file in the theme\'s <module_name>/web before the module\'s view/<area>/web and view/base/web', str_contains($staticRule, '"<theme_dir>/<module_name>/web"') && str_contains($staticRule, '"<module_dir>/view/<area>/web/i18n/<locale>"') && str_contains($staticRule, '"<module_dir>/view/base/web/i18n/<locale>"'));
check("The module's js/cart.js is in view/frontend/web, and luma_child has its own version", is_file("$module/view/frontend/web/js/cart.js") && is_file($registrar->getPath(ComponentRegistrar::THEME, 'frontend/Acme/luma_child') . '/Acme_Shop/web/js/cart.js'));
check("The module's css/cart.css is compiled from view/frontend/web/css/cart.less", !is_file("$module/view/frontend/web/css/cart.css") && is_file("$module/view/frontend/web/css/cart.less"));
check("Magento compiles a .css file from the .less file of its name", trim((string) xpathNode(__DIR__ . '/vendor/magento/magento2-base/app/etc/di.xml', "//virtualType[@name='AlternativeSourceProcessors']//item[@name='less']/item[@name='class']")?->textContent) === \Magento\Framework\Css\PreProcessor\Adapter\Less\Processor::class);
libxml_set_external_entity_loader([$urnResolver, 'registerEntityLoader']);
check('acme_cart_index.xml is valid against the page configuration schema', @dom($frontendLayout)->schemaValidate($urnResolver->getRealPath('urn:magento:framework:View/Layout/etc/page_configuration.xsd')));
libxml_set_external_entity_loader(null);

// Email templates: etc/email_templates.xml names a file of the module's
// view/<area>/email, or of a theme of that area's Acme_Shop/email.
$emailTemplates = (new \Magento\Email\Model\Template\Config\Converter())->convert(dom("$module/etc/email_templates.xml"));
$reminder = $emailTemplates['acme_shop_cart_reminder'] ?? [];
check('etc/email_templates.xml declares acme_shop_cart_reminder as cart_reminder.html of Acme_Shop in the frontend area', ($reminder['file'] ?? null) === 'cart_reminder.html' && ($reminder['module'] ?? null) === 'Acme_Shop' && ($reminder['area'] ?? null) === 'frontend');
check('Magento looks for an email template in the theme\'s <module_name>/email and then the module\'s view/<area>/email', str_contains($staticRule, '"<theme_dir>/<module_name>/email"') && str_contains($staticRule, '"<module_dir>/view/<area>/email"'));
check("cart_reminder.html is in the module's view/frontend/email", is_file("$module/view/frontend/email/cart_reminder.html"));
libxml_set_external_entity_loader([$urnResolver, 'registerEntityLoader']);
check("email_templates.xml is valid against Magento_Email's email_templates.xsd", @dom("$module/etc/email_templates.xml")->schemaValidate($urnResolver->getRealPath('urn:magento:module:Magento_Email:etc/email_templates.xsd')));
libxml_set_external_entity_loader(null);

// Data fixtures: a @magentoDataFixture tag names a method of the test, or a
// file below dev/tests/integration/testsuite, or below a module's folder
// after its name and ::.
// The test framework is not in the store's autoloader, which the test runner
// extends, so its resolver is loaded from its file and named as a string.
$testFramework = __DIR__ . '/dev/tests/integration';
require_once "$testFramework/framework/Magento/TestFramework/Fixture/LegacyDataFixturePathResolver.php";
define('INTEGRATION_TESTS_DIR', $testFramework);
$fixtureResolver = 'Magento\TestFramework\Fixture\LegacyDataFixturePathResolver';
$fixturePaths = new $fixtureResolver($registrar);
$fixtureTest = "$module/Test/Integration/CartRepositoryTest.php";
require_once $fixtureTest;
preg_match_all('/@magentoDataFixture (\S+)/', (string) file_get_contents($fixtureTest), $fixtures);
check('CartRepositoryTest names three data fixtures', $fixtures[1] === ['Magento/Catalog/_files/product_simple.php', 'Acme_Shop::Test/Integration/_files/cart.php', 'closeCarts']);
foreach (array_slice($fixtures[1], 0, 2) as $fixture) {
    check("The fixture $fixture is a file", !is_callable([\Acme\Shop\Test\Integration\CartRepositoryTest::class, $fixture]) && !class_exists($fixture) && is_file($fixturePaths->resolve($fixture)));
}
check('Magento/Catalog/_files/product_simple.php is below the test suite', $fixturePaths->resolve('Magento/Catalog/_files/product_simple.php') === "$testFramework/testsuite/Magento/Catalog/_files/product_simple.php");
check("Acme_Shop::Test/Integration/_files/cart.php is below the module's folder", $fixturePaths->resolve('Acme_Shop::Test/Integration/_files/cart.php') === "$module/Test/Integration/_files/cart.php");
check('The fixture closeCarts is a method of the test, which Magento calls', is_callable([\Acme\Shop\Test\Integration\CartRepositoryTest::class, 'closeCarts']));

// The variables the PHP template engine hands every template: `render()`
// includes it with its `$block` parameter in scope, `$this` the engine, and
// extracts the `blockVariables` app/etc/di.xml gives the engine.
$render = new ReflectionMethod(PhpTemplateEngine::class, 'render');
$renderSource = implode('', array_slice((array) file((string) $render->getFileName()), $render->getStartLine() - 1, $render->getEndLine() - $render->getStartLine() + 1));
check('The template engine includes a template with $block in scope', $render->getParameters()[0]->getName() === 'block' && str_contains($renderSource, 'include $fileName'));
check('The template engine forwards unknown calls on $this to the block', method_exists(PhpTemplateEngine::class, '__call'));
$blockVariables = __DIR__ . '/vendor/magento/magento2-base/app/etc/di.xml';
$engineType = "//type[@name='" . PhpTemplateEngine::class . "']/arguments/argument[@name='blockVariables']";
foreach ([
    'escaper' => Escaper::class,
    'secureRenderer' => SecureHtmlRenderer::class . '\Proxy',
    'localeFormatter' => LocaleFormatter::class,
] as $variable => $class) {
    check("Every template is handed \$$variable as $class", trim((string) xpathNode($blockVariables, "$engineType/item[@name='$variable']")?->textContent) === $class);
}
foreach ([
    'The module' => "$module/view/frontend/templates/cart.phtml",
    'The theme' => $registrar->getPath(ComponentRegistrar::THEME, 'frontend/Acme/luma_child') . '/Acme_Shop/templates/cart.phtml',
] as $owner => $template) {
    $source = (string) file_get_contents($template);
    check("$owner's cart.phtml reads \$escaper without a @var tag for it", str_contains($source, '$escaper->') && !str_contains($source, '$escaper */') && !str_contains($source, 'Escaper $escaper'));
    check("$owner's cart.phtml reads Block\\Cart's methods on \$block without a @var tag for it", str_contains($source, '$block->getCheckoutUrl()') && !str_contains($source, '$block */') && !str_contains($source, 'Cart $block'));
}

// ─── Summary ────────────────────────────────────────────────────────────────

echo "\n";
if ($failed === 0) {
    echo "\033[32m✓ All $passed assertions passed.\033[0m\n";
} else {
    echo "\033[31m✗ $failed failed, $passed passed.\033[0m\n";
    exit(1);
}
