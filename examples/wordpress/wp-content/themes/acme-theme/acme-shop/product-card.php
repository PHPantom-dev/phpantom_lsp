<?php

declare(strict_types=1);

// The theme's override of the acme-shop plugin's templates/product-card.php,
// handed the same variables by Acme\Shop\ProductCard::render().

defined('ABSPATH') || exit;

?>
<div class="acme-card acme-theme-card">
    <h2><?php echo esc_html($product->title); ?></h2>
    <p class="sku"><?php echo esc_html($product->sku); ?></p>
    <?php if ($show_price) { ?>
        <span class="acme-price"><?php echo esc_html(number_format_i18n($product->price, 2)); ?></span>
    <?php } ?>
</div>
