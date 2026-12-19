<?php

declare(strict_types=1);

// Rendered by Acme\Shop\ProductCard::render(), which hands it $product and
// $show_price.

defined('ABSPATH') || exit;

?>
<div class="acme-card">
    <h2><?php echo esc_html($product->title); ?></h2>
    <?php if ($show_price) { ?>
        <span class="acme-price"><?php echo esc_html(number_format_i18n($product->price, 2)); ?></span>
    <?php } ?>
</div>
