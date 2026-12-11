<?php

declare(strict_types=1);

namespace TwigStan\EndToEnd\GetAttribute;

use DateTimeImmutable;
use DateTimeZone;
use Twig\Environment;
use TwigStan\EndToEnd\GetAttribute\Fixtures\Account;
use TwigStan\EndToEnd\GetAttribute\Fixtures\MagicMethods;
use TwigStan\EndToEnd\GetAttribute\Fixtures\MagicProperties;
use TwigStan\EndToEnd\GetAttribute\Fixtures\NonFinalAccount;
use TwigStan\EndToEnd\GetAttribute\Fixtures\OrderStatus;
use TwigStan\EndToEnd\GetAttribute\Fixtures\State;
use TwigStan\EndToEnd\GetAttribute\Fixtures\User;
use TwigStan\EndToEnd\GetAttribute\Fixtures\UserId;

/**
 * Renders the `*.render.twig` templates with the context upstream's
 * `RenderTest::getContextForTemplates()` gives them, which TwigStan reads
 * through a collector of its tests.
 */
final class RenderTemplates
{
    public function render(Environment $twig): void
    {
        $twig->render('EndToEnd/GetAttribute/array.render.twig', [
            'userIds' => self::getUserIds(),
        ]);
        $twig->render('EndToEnd/GetAttribute/constant_array.render.twig', [
            'titles' => [
                'Hello, World!',
                'Bonjour, le monde!',
            ],
        ]);
        $twig->render('EndToEnd/GetAttribute/call_on_null.render.twig', [
            'user' => new User('Ruud', 'ruud@localhost', true, true, null),
        ]);
        $twig->render('EndToEnd/GetAttribute/constants.render.twig', [
            'state' => new State(),
        ]);
        $twig->render('EndToEnd/GetAttribute/enums.render.twig', [
            'status' => OrderStatus::Paid,
        ]);
        $twig->render('EndToEnd/GetAttribute/method_calls.render.twig', [
            'user' => new User('Ruud', 'ruud@localhost', true, true, null),
        ]);
        $twig->render('EndToEnd/GetAttribute/properties.render.twig', [
            'account' => new Account('123', 'TwigStan'),
        ]);
        $twig->render('EndToEnd/GetAttribute/non_final_properties.render.twig', [
            'account' => new NonFinalAccount('TwigStan'),
        ]);
        $twig->render('EndToEnd/GetAttribute/non_final_magic.render.twig', [
            'properties' => new MagicProperties(),
            'methods' => new MagicMethods(),
            'date' => new DateTimeImmutable('2026-11-11', new DateTimeZone('UTC')),
        ]);
    }

    /**
     * @return list<UserId>
     */
    private static function getUserIds(): array
    {
        return [
            new UserId('1'),
            new UserId('2'),
        ];
    }
}
