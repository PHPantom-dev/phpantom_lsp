<?php

declare(strict_types=1);

namespace Acme\Shop;

final class ProductCard
{
    /**
     * Render templates/product-card.php through WooCommerce's template
     * loader, which a theme overrides with its own acme-shop/product-card.php.
     */
    public function render(Product $product, bool $showPrice = true): string
    {
        // Try: in templates/product-card.php (or the theme's
        // acme-shop/product-card.php), hover $product or complete after
        // $product->. The loader hands the template each key of this array
        // as a variable, typed by what is passed here. Go to the definition
        // of $show_price there to land on its key below.
        //
        // Try: go to the definition of ACME_SHOP_TEMPLATES, or hover it.
        // Plugin defines it through its own define() method, the way
        // WooCommerce defines its constants.
        return wc_get_template_html(
            'product-card.php',
            ['product' => $product, 'show_price' => $showPrice],
            'acme-shop/',
            ACME_SHOP_TEMPLATES,
        );
    }
}
