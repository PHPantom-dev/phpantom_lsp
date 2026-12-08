<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/nullsafe-offset-chains/mailbox.php. See README.md.

declare(strict_types=1);

namespace NullsafeOffsetChains;


final class Address
{
    public string $email = 'a@example.com';

    public function email(): string
    {
        return 'a@example.com';
    }
}

final class Envelope
{
    /** @return Address[] */
    public function recipients(): array
    {
        return [new Address];
    }

    /** @var list<Address> */
    public array $to = [];

    /** @return list<Address|null> */
    public function maybe(): array
    {
        return [null];
    }
}

final class Message
{
    public function envelope(): Envelope
    {
        return new Envelope;
    }
}

final class Mailbox
{
    public function first(?Message $message): ?string
    {
        return $message?->envelope()->recipients()[0]->email();
    }

    public function dumps(?Message $message): void
    {
        assertType('NullsafeOffsetChains\\Address|null', $message?->envelope()->recipients()[0]);
        assertType('string|null', $message?->envelope()->recipients()[0]->email());
        assertType('string|null', $message?->envelope()->to[0]->email);
        assertType('string|null', $message?->envelope()->recipients()[0]->email);
        echo $message?->envelope()->maybe()[0]->email();
    }
}
