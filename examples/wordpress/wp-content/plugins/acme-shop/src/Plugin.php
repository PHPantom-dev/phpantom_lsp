<?php

declare(strict_types=1);

namespace Acme\Shop;

use Acme\Shop\Admin\SettingsPage;

final class Plugin
{
    public function register(): void
    {
        $this->defineConstants();

        // Try: go to the definition of 'init'. Core is installed with
        // Composer, so it jumps to the do_action() in core's wp-settings.php.
        // Complete inside the quotes for every hook core fires.
        add_action('init', [ProductPostType::class, 'register']);
        add_action('admin_menu', [new SettingsPage(), 'addMenuPage']);
        add_shortcode('acme_product', [new ProductShortcode(new ProductRepository()), 'render']);
    }

    private function defineConstants(): void
    {
        $this->define('ACME_SHOP_TEMPLATES', plugin_dir_path(__DIR__) . 'templates/');
    }

    /**
     * Define a constant unless something defined it first, the way
     * WooCommerce defines its own.
     */
    private function define(string $name, mixed $value): void
    {
        if (!defined($name)) {
            define($name, $value);
        }
    }
}
