<?php declare(strict_types = 1);

namespace WidenedShapesKeepValues;

use function PHPStan\Testing\assertType;

/**
 * @param 'a'|'b'|'c'|'d'|'e'|'f'|'g'|'h'|'i'|'j'|'k'|'l'|'m'|'n'|'o'|'p'|'q' $letter
 */
function takesLetter(string $letter): void
{
}

function oneAppendPerBranch(bool $a, bool $b, bool $c, bool $d, bool $e, bool $f, bool $g, bool $h, bool $i, bool $j, bool $k, bool $l, bool $m, bool $n, bool $o, bool $p, bool $q): void
{
	$letters = [];
	if ($a) {
		$letters[] = 'a';
	}
	if ($b) {
		$letters[] = 'b';
	}
	if ($c) {
		$letters[] = 'c';
	}
	if ($d) {
		$letters[] = 'd';
	}
	if ($e) {
		$letters[] = 'e';
	}
	if ($f) {
		$letters[] = 'f';
	}
	if ($g) {
		$letters[] = 'g';
	}
	if ($h) {
		$letters[] = 'h';
	}
	if ($i) {
		$letters[] = 'i';
	}
	if ($j) {
		$letters[] = 'j';
	}
	if ($k) {
		$letters[] = 'k';
	}
	if ($l) {
		$letters[] = 'l';
	}
	if ($m) {
		$letters[] = 'm';
	}
	if ($n) {
		$letters[] = 'n';
	}
	if ($o) {
		$letters[] = 'o';
	}
	if ($p) {
		$letters[] = 'p';
	}
	if ($q) {
		$letters[] = 'q';
	}

	assertType("'a'|'b'|'c'|'d'|'e'|'f'|'g'|'h'|'i'|'j'|'k'|'l'|'m'|'n'|'o'|'p'|'q'|null", $letters[0] ?? null);

	foreach ($letters as $letter) {
		assertType("'a'|'b'|'c'|'d'|'e'|'f'|'g'|'h'|'i'|'j'|'k'|'l'|'m'|'n'|'o'|'p'|'q'", $letter);
		takesLetter($letter);
	}
}

function severalAppendsPerBranch(bool $a, bool $b, bool $c, bool $d, bool $e, bool $f): void
{
	$letters = [];
	if ($a) {
		$letters[] = 'a';
	}
	if ($b) {
		$letters[] = 'b';
		$letters[] = 'c';
	}
	if ($c) {
		$letters[] = 'd';
		$letters[] = 'e';
		$letters[] = 'f';
		$letters[] = 'g';
		$letters[] = 'h';
		$letters[] = 'i';
		$letters[] = 'j';
		$letters[] = 'k';
		$letters[] = 'l';
		$letters[] = 'm';
		$letters[] = 'n';
	}
	if ($d) {
		$letters[] = 'o';
	}
	if ($e) {
		$letters[] = 'p';
	}
	if ($f) {
		$letters[] = 'q';
	}


	foreach ($letters as $letter) {
		assertType("'a'|'b'|'c'|'d'|'e'|'f'|'g'|'h'|'i'|'j'|'k'|'l'|'m'|'n'|'o'|'p'|'q'", $letter);
		takesLetter($letter);
	}
}

function shapesWithDifferentKeys(int $i): void
{
	if ($i === 0) {
		$map = ['a' => 1];
	} elseif ($i === 1) {
		$map = ['b' => 2];
	} elseif ($i === 2) {
		$map = ['c' => 3];
	} elseif ($i === 3) {
		$map = ['d' => 4];
	} elseif ($i === 4) {
		$map = ['e' => 5];
	} elseif ($i === 5) {
		$map = ['f' => 6];
	} elseif ($i === 6) {
		$map = ['g' => 7];
	} elseif ($i === 7) {
		$map = ['h' => 8];
	} elseif ($i === 8) {
		$map = ['i' => 9];
	} elseif ($i === 9) {
		$map = ['j' => 10];
	} elseif ($i === 10) {
		$map = ['k' => 11];
	} elseif ($i === 11) {
		$map = ['l' => 12];
	} elseif ($i === 12) {
		$map = ['m' => 13];
	} elseif ($i === 13) {
		$map = ['n' => 14];
	} elseif ($i === 14) {
		$map = ['o' => 15];
	} elseif ($i === 15) {
		$map = ['p' => 16];
	} elseif ($i === 16) {
		$map = ['q' => 17];
	} else {
		return;
	}

}
