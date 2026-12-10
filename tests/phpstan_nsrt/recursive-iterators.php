<?php declare(strict_types = 1);

namespace RecursiveIteratorsStub;

use ParentIterator;
use RecursiveArrayIterator;
use RecursiveCachingIterator;
use RecursiveRegexIterator;
use SplFileInfo;
use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param ParentIterator<string, SplFileInfo, \RecursiveDirectoryIterator> $parent
	 * @param RecursiveCachingIterator<string, SplFileInfo, \RecursiveDirectoryIterator> $caching
	 * @param RecursiveRegexIterator<string, SplFileInfo, \RecursiveDirectoryIterator> $regex
	 */
	public function doFoo($parent, $caching, $regex): void
	{
		foreach ($parent as $key => $value) {
			assertType('string', $key);
			assertType('SplFileInfo', $value);
		}
		foreach ($caching as $key => $value) {
			assertType('string', $key);
			assertType('SplFileInfo', $value);
		}
		foreach ($regex as $key => $value) {
			assertType('string', $key);
			assertType('SplFileInfo', $value);
		}

		assertType('ParentIterator<string, SplFileInfo, RecursiveDirectoryIterator>', $parent->getChildren()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
		assertType('RecursiveCachingIterator<string, SplFileInfo, RecursiveDirectoryIterator>', $caching->getChildren()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
		assertType('RecursiveRegexIterator<string, SplFileInfo, RecursiveDirectoryIterator>', $regex->getChildren()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types

		assertType('Iterator<string, SplFileInfo>', $parent->getInnerIterator());
	}

	/**
	 * @param RecursiveArrayIterator<int, string> $it
	 */
	public function doBar($it): void
	{
		$caching = new RecursiveCachingIterator($it);
		assertType('RecursiveCachingIterator<int, string, RecursiveArrayIterator<int, string>>', $caching); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
		assertType('string', $caching->current()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
		assertType('int', $caching->key()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types

		$parent = new ParentIterator($it);
		assertType('ParentIterator<int, string, RecursiveArrayIterator<int, string>>', $parent); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types

		$regex = new RecursiveRegexIterator($it, '~foo~');
		assertType('RecursiveRegexIterator<int, string, RecursiveArrayIterator<int, string>>', $regex); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
		assertType('string', $regex->current()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
		assertType('int', $regex->key()); // SKIP: SPL's recursive iterator wrappers do not carry their inner iterator's key and value types
	}

}
