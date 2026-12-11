<?php

/*
 * This file is part of the Symfony package.
 *
 * (c) Fabien Potencier <fabien@symfony.com>
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Symfony\UX\TwigComponent\Attribute;

/**
 * An attribute to register a TwigComponent.
 *
 * @see https://symfony.com/bundles/ux-twig-component
 *
 * @author Kevin Bond <kevinbond@gmail.com>
 */
#[\Attribute(\Attribute::TARGET_CLASS)]
class AsTwigComponent
{
    public function __construct(
        /**
         * The component name (ie: Button).
         *
         * With the default configuration, the template path is resolved using
         * the component's class name.
         *
         *      App\Twig\Components\Alert   ->  <twig:Alert />
         *      App\Twig\Components\Foo\Bar ->  <twig:Foo:Bar />
         *
         * @see https://symfony.com/bundles/ux-twig-component#naming-your-component
         */
        private ?string $name = null,

        /**
         * The template path of the component (ie: components/Button.html.twig)
         * or a reference to a component method to resolve the template dynamically
         * (ie: FromMethod('customFunction')).
         *
         * With the default configuration, the template path is resolved using
         * the component's name.
         *
         *      Button  ->  templates/components/Button.html.twig
         *      Foo:Bar ->  templates/components/Foo/Bar.html.twig
         *
         * @see https://symfony.com/bundles/ux-twig-component#component-template-path
         */
        private string|FromMethod|null $template = null,

        /**
         * Whether to expose every public property as a Twig variable.
         *
         * @see https://symfony.com/bundles/ux-twig-component#passing-data-props-into-your-component
         */
        private bool $exposePublicProps = true,

        /**
         * The name of the special "attributes" variable in the template.
         */
        private string $attributesVar = 'attributes',
    ) {}

    /**
     * @internal
     */
    public function serviceConfig(): array
    {}

    /**
     * @param object|class-string $component
     * @param class-string        $attributeClass
     *
     * @return \ReflectionMethod[]
     *
     * @internal
     */
    protected static function attributeMethodsByPriorityFor(object|string $component, string $attributeClass): array
    {}

    /**
     * @return \Traversable<\ReflectionMethod>
     *
     * @internal
     */
    protected static function attributeMethodsFor(string $attribute, object|string $component): \Traversable
    {}
}
