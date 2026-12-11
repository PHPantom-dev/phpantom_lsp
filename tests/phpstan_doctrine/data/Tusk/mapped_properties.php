<?php
// Ported from Tusk PHP (MIT) internal/models/doctrine_test.go and
// doctrine_relations_test.go: `TestDoctrineReadsAttributesFromDeclarations`,
// `TestDoctrineAttributesStayWithTheirProperty` and the attribute half of
// `TestDoctrineStringClassNames`. Tusk says `DateTimeInterface` for a
// mutable date column and `mixed` is its answer for an unknown type; the
// types here are what Doctrine hydrates. See ../../README.md.

namespace TuskDoctrine\Mapped;

use Doctrine\DBAL\Types\Types;
use Doctrine\ORM\Mapping\Column;
use Doctrine\ORM\Mapping\Entity;
use Doctrine\ORM\Mapping\Id;
use Doctrine\ORM\Mapping\ManyToOne;
use Doctrine\ORM\Mapping\OneToMany;
use Other\Column as NotDoctrine;
use function PHPStan\Testing\assertType;

#[Entity]
class Team {}

#[Entity(UserRepository::class)]
class User
{
    #[Id]
    #[Column(type: 'integer')]
    private $id;
    #[Column(type: Types::DATETIME_IMMUTABLE)]
    private $createdAt;
    #[Column(type: Types::DATETIME_MUTABLE)]
    private $updatedAt;
    #[Column(type: Types::UNKNOWN_KIND)]
    private $unknown;
    #[Column('label', 'integer')]
    private $rank;
    #[NotDoctrine(type: 'string')]
    private $other;
    #[ManyToOne(
        targetEntity: Team::class,
    )]
    private $team;
    #[ManyToOne(targetEntity: 'Team')]
    private $bareTeam;
    #[OneToMany(targetEntity: Team::class, mappedBy: 'owner')]
    private $teams;

    public function __construct(
        #[Column(type: 'boolean')]
        private $active = false,
    ) {}

    public function read(): void
    {
        assertType('int', $this->id); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('DateTimeImmutable', $this->createdAt); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('DateTime', $this->updatedAt); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('mixed', $this->unknown);
        assertType('int', $this->rank); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('mixed', $this->other);
        assertType('TuskDoctrine\Mapped\Team|null', $this->team); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('TuskDoctrine\Mapped\Team|null', $this->bareTeam); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('Doctrine\Common\Collections\Collection<int, TuskDoctrine\Mapped\Team>', $this->teams); // SKIP: T82: an untyped entity property is not typed from its mapping
        assertType('bool', $this->active); // SKIP: T82: an untyped entity property is not typed from its mapping
    }
}

class UserRepository {}
