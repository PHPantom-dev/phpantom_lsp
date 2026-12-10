<?php declare(strict_types = 1);

namespace SideEffectsGlobalState;

use ReflectionClass;
use function PHPStan\Testing\assertType;

class Foo
{

	public function writesGlobal(): void
	{
		if (!class_exists('SideEffectsGlobalState\Missing')) {
			spl_autoload_register(static function (string $class): void {
			});
		}
		if (ini_get('precision') === '14') {
			ini_set('precision', '10');
			assertType('numeric-string', ini_get('precision')); // SKIP: a call that changes global state does not forget the results it changes
		}
		if (date_default_timezone_get() === 'UTC') {
			date_default_timezone_set('Europe/Prague');
			assertType('string', date_default_timezone_get()); // SKIP: a call that changes global state does not forget the results it changes
		}
	}

	public function effectOtherThanWritesGlobal(): void
	{
		if (!class_exists('SideEffectsGlobalState\Missing')) {
			printf('a');
			assertType('false', class_exists('SideEffectsGlobalState\Missing'));
		}
		if (ini_get('precision') === '14') {
			printf('a');
			assertType('\'14\'', ini_get('precision'));
		}
		if (date_default_timezone_get() === 'UTC') {
			printf('a');
			assertType('\'UTC\'', date_default_timezone_get());
		}
	}

	/** @param ReflectionClass<self> $class */
	public function staticAndMethod(ReflectionClass $class): void
	{
		if (isset($_GET['x'])) {
			\Locale::setDefault('cs');
			assertType('mixed', $_GET['x']); // SKIP: a call that changes global state does not forget the results it changes
		}
		if (isset($_GET['y'])) {
			$class->setStaticPropertyValue('foo', 1);
			assertType('mixed', $_GET['y']); // SKIP: a call that changes global state does not forget the results it changes
		}
		if (isset($_GET['z'])) {
			\Locale::getDefault();
			$class->getName();
			assertType('mixed~null', $_GET['z']);
		}
	}

	public function getterOfGlobalState(string $pattern): void
	{
		// read again until a call writes the state
		if (session_id()) {
			assertType('non-falsy-string', session_id()); // SKIP: PHPantom gives `string|false`
		}
		if (session_id() === 'a') {
			session_id('b');
			assertType('string|false', session_id());
		}

		// written by every preg_*() call
		if (preg_last_error() === PREG_NO_ERROR) {
			preg_match($pattern, '');
			assertType('int', preg_last_error());
		}
	}

	/** a call that writes a named part of global state forgets only the calls that read it */
	public function namedGlobalState(string $file, string $s): void
	{
		if (is_file($file) && json_last_error() === JSON_ERROR_NONE && preg_last_error() === PREG_NO_ERROR && openssl_error_string() === false) {
			clearstatcache();
			assertType('bool', is_file($file));
			assertType('0', json_last_error());
			assertType('0', preg_last_error());
			assertType('false', openssl_error_string());
		}
		if (is_file($file) && json_last_error() === JSON_ERROR_NONE && preg_last_error() === PREG_NO_ERROR && openssl_error_string() === false) {
			preg_match('/a/', $s);
			assertType('true', is_file($file));
			assertType('0', json_last_error());
			assertType('int', preg_last_error());
			assertType('false', openssl_error_string());
		}
		if (is_file($file) && json_last_error() === JSON_ERROR_NONE && preg_last_error() === PREG_NO_ERROR && openssl_error_string() === false) {
			json_decode($s);
			assertType('true', is_file($file));
			assertType('0|1|2|3|4|5|6|7|8|9|10', json_last_error()); // SKIP: PHPantom gives `int`
			assertType('0', preg_last_error());
			assertType('false', openssl_error_string());
		}
		if (is_file($file) && json_last_error() === JSON_ERROR_NONE && preg_last_error() === PREG_NO_ERROR && openssl_error_string() === false) {
			openssl_cipher_iv_length($s);
			assertType('true', is_file($file));
			assertType('0', json_last_error());
			assertType('0', preg_last_error());
			assertType('string|false', openssl_error_string());
		}
		if (is_file($file) && json_last_error() === JSON_ERROR_NONE && preg_last_error() === PREG_NO_ERROR && openssl_error_string() === false) {
			ini_set('precision', '10');
			assertType('0|1|2|3|4|5|6|7|8|9|10', json_last_error()); // SKIP: a call that changes global state does not forget the results it changes
			assertType('int', preg_last_error()); // SKIP: a call that changes global state does not forget the results it changes
			assertType('string|false', openssl_error_string()); // SKIP: a call that changes global state does not forget the results it changes
		}
	}

	public function readersOfLocaleHeadersAndErrors(string $s, \DateTimeInterface $date): void
	{
		if (json_last_error() === JSON_ERROR_NONE) {
			json_validate($s);
			assertType('0|1|2|3|4|5|6|7|8|9|10', json_last_error()); // SKIP: PHPantom gives `int`
		}
		if (headers_list() === []) {
			header('X-Foo: bar');
			assertType('list<non-empty-string>', headers_list()); // SKIP: a call that changes global state does not forget the results it changes
		}
		if (strcoll($s, 'a') === 0) {
			setlocale(LC_COLLATE, 'cs_CZ');
			assertType('int<-1, 1>', strcoll($s, 'a')); // SKIP: a call that changes global state does not forget the results it changes
		}
		if (strcoll($s, 'a') === 0) {
			printf('a');
			assertType('0', strcoll($s, 'a'));
		}
		if (date_format($date, 'Y') === '2020') {
			assertType("'2020'", date_format($date, 'Y'));
		}
	}

	/** @param ReflectionClass<self> $class */
	public function methodsReadingGlobalState(ReflectionClass $class, ?ReflectionClass $maybeClass): void
	{
		if (\Locale::getDefault() === 'cs') {
			printf('a');
			assertType("'cs'", \Locale::getDefault());
		}
		if (\Locale::getDefault() === 'cs') {
			ini_set('intl.default_locale', 'en');
			assertType('non-empty-string', \Locale::getDefault()); // SKIP: a call that changes global state does not forget the results it changes
		}
		if ($class->getStaticPropertyValue('foo') === 1) {
			printf('a');
			assertType('1', $class->getStaticPropertyValue('foo'));
		}
		if ($class->getStaticPropertyValue('foo') === 1) {
			ini_set('precision', '10');
			assertType('mixed', $class->getStaticPropertyValue('foo')); // SKIP: a call that changes global state does not forget the results it changes
		}
		if ($maybeClass?->getStaticPropertyValue('foo') === 1) {
			ini_set('precision', '10');
			assertType('mixed', $maybeClass?->getStaticPropertyValue('foo')); // SKIP: a call that changes global state does not forget the results it changes
		}
	}

	public function mbstringState(string $s): void
	{
		if (mb_strlen($s) === 3) {
			clearstatcache();
			assertType('3', mb_strlen($s));
		}
		if (mb_strlen($s) === 3) {
			mb_internal_encoding('ISO-8859-1');
			assertType('int<1, max>', mb_strlen($s)); // SKIP: a call that changes global state does not forget the results it changes
		}
		if (mb_ereg_search_getpos() === 0) {
			clearstatcache();
			assertType('0', mb_ereg_search_getpos());
		}
		if (mb_ereg_search_getpos() === 0) {
			mb_ereg_search();
			assertType('int', mb_ereg_search_getpos()); // SKIP: a call that changes global state does not forget the results it changes
		}
	}

}
