<?php

/*
 * This file is part of Twig.
 *
 * (c) Fabien Potencier
 * (c) Armin Ronacher
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Twig;

use Twig\Error\SyntaxError;
use Twig\ExpressionParser\ExpressionParsers;

/**
 * @author Fabien Potencier <fabien@symfony.com>
 */
class Lexer
{
    private $isInitialized = false;

    private $tokens;
    private $code;
    private $cursor;
    private $lineno;
    private $end;
    private $state;
    private $states;
    private $brackets;
    private $env;
    private $source;
    private $options;
    private $regexes;
    private $position;
    private $positions;
    private $currentVarBlockLine;
    /** @var list<string> */
    private array $documentation = [];
    private array $openingBrackets = ['{', '(', '['];
    private array $closingBrackets = ['}', ')', ']'];

    public const STATE_DATA = 0;
    public const STATE_BLOCK = 1;
    public const STATE_VAR = 2;
    public const STATE_STRING = 3;
    public const STATE_INTERPOLATION = 4;

    public const REGEX_NAME = '/[a-zA-Z_\x7f-\xff][a-zA-Z0-9_\x7f-\xff]*/A';
    public const REGEX_STRING = '/"([^#"\\\\]*(?:\\\\.[^#"\\\\]*)*)"|\'([^\'\\\\]*(?:\\\\.[^\'\\\\]*)*)\'/As';

    public const REGEX_NUMBER = '/(?(DEFINE)
        (?<LNUM>[0-9]+(_[0-9]+)*)               # Integers (with underscores)   123_456
        (?<FRAC>\.(?&LNUM))                     # Fractional part               .456
        (?<EXPONENT>[eE][+-]?(?&LNUM))          # Exponent part                 E+10
        (?<DNUM>(?&LNUM)(?:(?&FRAC))?)          # Decimal number                123_456.456
    )(?:(?&DNUM)(?:(?&EXPONENT))?)              #                               123_456.456E+10
    /Ax';

    public const REGEX_DQ_STRING_DELIM = '/"/A';
    public const REGEX_DQ_STRING_PART = '/[^#"\\\\]*(?:(?:\\\\.|#(?!\{))[^#"\\\\]*)*/As';
    public const REGEX_INLINE_COMMENT = '/#[^\n]*/A';
    public const PUNCTUATION = '()[]{}?:.,|';

    private const REGEX_RAW_INLINE_COMMENT = '/#[^\r\n]*/A';

    private const SPECIAL_CHARS = [
        'f' => "\f",
        'n' => "\n",
        'r' => "\r",
        't' => "\t",
        'v' => "\v",
    ];

    public function __construct(Environment $env, array $options = [])
    {}

    private function initialize(): void
    {}

    public function tokenize(Source $source): TokenStream
    {}

    private function lexData(): void
    {}

    private function lexBlock(): void
    {}

    private function lexVar(): void
    {}

    private function lexExpression(): void
    {}

    private function stripcslashes(string $str, string $quoteType): string
    {}

    private function lexRawData(): void
    {}

    private function lexComment(bool $isDocumentation = false): void
    {}

    private function lexString(): void
    {}

    private function lexInterpolation(): void
    {}

    private function pushToken($type, $value = '', ?int $offset = null, ?int $lineno = null): void
    {}

    private function addDocumentation(string $documentation): void
    {}

    private function moveCursor($text): void
    {}

    private function normalizeNewlines(string $text): string
    {}

    private function pushClosingToken(int $type, string $match): void
    {}

    private function getOperatorRegex(): string
    {}

    private function pushState($state): void
    {}

    private function popState(): void
    {}

    private function checkBrackets(string $code): void
    {}
}
