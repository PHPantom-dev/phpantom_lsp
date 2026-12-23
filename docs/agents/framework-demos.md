# Framework Demos (`examples/<framework>/`)

Put framework-specific features in the matching project here, not in
`examples/php/` (see [php-demos.md](php-demos.md) for that one). Read the
common steps, then the section for your framework.

## Common steps

1. `vendor/` is git-ignored in all seven projects, and so are Drupal core
   under `web/` and everything Magento deploys into its root. Run
   `composer install` in the project before verifying on a fresh clone.
2. Put the demo in the matching file, with a "Try:" comment at the site and
   a line in the project's `README.md`. A "Try:" comment only claims what
   PHPantom does today. (Laravel and Tempest differ, see below.)
3. Add a check to the project's `assertions.php` for each new name the demo
   declares and each new claim it makes.
4. Run the section's lint command, then
   `php examples/<framework>/assertions.php`.
5. Run `phpantom_lsp analyze --project-root examples/<framework> --no-colour`.
   It must report `[OK] No errors`, except for Laravel and Magento.

## Laravel

A standalone project with models, config, routes, views, and translations.
If a feature affects Laravel-specific resolution (Eloquent, config, views,
routes, translations), also update `examples/laravel/app/Demo.php`.

- Lint: `php -l examples/laravel/app/Demo.php`
- `assertions.php` is the equivalent of
  `examples/php/scaffolding/assertions.php`: it boots Eloquent with an
  in-memory SQLite database and uses reflection to verify runtime
  assumptions (scope resolution, method visibility, accessor existence).
  Add a matching assertion when demo code depends on a specific runtime
  behaviour.
- `analyze` reports a fixed set of deliberate errors, listed in
  [CONTRIBUTING.md](../CONTRIBUTING.md#before-submitting-a-pr). Any other
  count or site is a regression.

## Symfony

A standalone project with controllers, YAML/XML/PHP configuration, Twig
templates, and translation catalogues. Covers services, routes,
translations, templates, forms, validation, bundle configuration, events,
Messenger, and Doctrine mappings.

- Lint: `find examples/symfony/src examples/symfony/config -name '*.php' -print0 | xargs -0 -n1 php -l`
- `assertions.php` loads the demo's configuration with Symfony's own loaders
  (routing, container, translator, Twig, form factory, validator).

## Yii 3

An application generated from `yiisoft/app`. Covers routes, views, DI
definitions, and aliases.

- Lint: `find examples/yii/src examples/yii/config examples/yii/resources -name '*.php' -print0 | xargs -0 -n1 php -l`
- `assertions.php` builds the configuration with `yiisoft/config` and the DI
  container the way the web runner does.

## WordPress

A plugin and a theme under `wp-content/`, with core's declarations from
`php-stubs/wordpress-stubs`.

- Lint: `find examples/wordpress/wp-content -name '*.php' -print0 | xargs -0 -n1 php -l`
- `assertions.php` installs WordPress from `vendor/` into a throwaway SQLite
  database and loads the plugin and theme.

## Drupal

A `drupal/recommended-project` site whose custom module `acme` and theme
`acme_theme` are the only committed code under `web/`. Covers services,
entity types, routes, hooks, and theme hooks.

- Lint: `find examples/drupal/web/modules/custom examples/drupal/web/themes/custom -type f \( -name '*.php' -o -name '*.module' -o -name '*.theme' \) -print0 | xargs -0 -n1 php -l`
- `assertions.php` reads the module's declarations with Drupal's own loaders
  and reflection, without booting a kernel.

## Tempest

A controller, `.view.php` templates, and a view component under `app/`.
Covers component tags, view paths, and template PHP. The locked packages
need PHP 8.5. Each demo gets a line in `README.md`; no "Try:" comment is
needed.

- Lint: `find examples/tempest/app examples/tempest/resources examples/tempest/ui -name '*.php' -print0 | xargs -0 -n1 php -l`
- `assertions.php` renders the views and components with Tempest's own
  renderer and checks the behaviour the README describes.

## Magento

A `magento/project-community-edition` store whose `Acme_Shop` module (under
`app/code`) and `Acme/luma_child` theme (under `app/design`) are the only
committed code. Covers generated classes, `di.xml`, layouts, templates, and
the names module XML declares.

- Lint: `find examples/magento/app/code examples/magento/app/design/frontend/Acme -type f \( -name '*.php' -o -name '*.phtml' \) -print0 | xargs -0 -n1 php -l`
- `assertions.php` reads the module's XML with Magento's own converters and
  generates the classes Magento generates for it, without a database.
- Analyze only the committed code, since the whole folder would also check
  `setup/`, which Magento deploys:
  `phpantom_lsp analyze --project-root examples/magento --no-colour examples/magento/app examples/magento/assertions.php`
- It reports the diagnostics the README lists under "Not yet supported".
  When an item removes some, take them out of that list.
