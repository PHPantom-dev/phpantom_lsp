<?php declare(strict_types = 1);

namespace SideEffectsFilesystemWrites;

use function PHPStan\Testing\assertType;

class Foo
{

	public function relativePathAfterChdir(): void
	{
		if (!is_file('relative/file.txt')) {
			return;
		}

		assertType('true', is_file('relative/file.txt'));
		chdir('/');
	}

	/**
	 * Whether a cached script is still cached depends on its file.
	 */
	public function cachedScriptAfterWrite(string $file): void
	{
		if (!opcache_is_script_cached($file)) {
			return;
		}

		assertType('true', opcache_is_script_cached($file));
		file_put_contents($file, '<?php');
	}

	/**
	 * A code generator writes a file and declares the class that
	 * autoloading finds in it.
	 */
	public function generatedClassAfterWrite(string $path): void
	{
		if (!class_exists('SideEffectsFilesystemWrites\\Generated')) {
			file_put_contents($path, '<?php namespace SideEffectsFilesystemWrites; class Generated {}');
		}
		if (!function_exists('SideEffectsFilesystemWrites\\generated')) {
			touch($path);
		}
	}

	/**
	 * They change the files and directories the stat readers report on,
	 * and the negative results of existence checks, which autoloading
	 * may turn into positive ones, but no other global state.
	 */
	public function filesystemWritesForgetOnlyFilesystemReads(string $case, string $file, string $source): void
	{
		if (!isset($_POST['id']) || !is_string($_POST['id'])) {
			return;
		}
		if (ini_get('x') === false) {
			return;
		}
		if (function_exists('my_polyfill')) {
			return;
		}
		if (!is_file($file) || !file_exists($file) || filesize($file) !== 3) {
			return;
		}

		assertType('string', $_POST['id']);
		assertType('string', ini_get('x'));
		assertType('false', function_exists('my_polyfill'));
		assertType('true', is_file($file));
		assertType('true', file_exists($file));
		assertType('3', filesize($file));

		if ($case === 'chdir') {
			chdir('/');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'chgrp') {
			chgrp($file, 'staff');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'chmod') {
			chmod($file, 0644);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'chown') {
			chown($file, 'root');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'chroot') {
			chroot('/');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'copy') {
			copy($source, $file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'file_put_contents') {
			file_put_contents($file, 'abc');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'lchgrp') {
			lchgrp($file, 'staff');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'lchown') {
			lchown($file, 'root');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'link') {
			link($source, $file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'mkdir') {
			mkdir($file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'move_uploaded_file') {
			move_uploaded_file($source, $file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'posix_mkfifo') {
			posix_mkfifo($file, 0644);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'posix_mknod') {
			posix_mknod($file, 0);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'rename') {
			rename($source, $file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'rmdir') {
			rmdir($file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'symlink') {
			symlink($source, $file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'tempnam') {
			tempnam($file, 'x');

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'touch') {
			touch($file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('int<0, max>|false', filesize($file)); // SKIP: a call that changes global state does not forget the results it changes
			return;
		}

		if ($case === 'unlink') {
			unlink($file);

			assertType('string', $_POST['id']);
			assertType('string', ini_get('x'));
			assertType('bool', is_file($file));
			assertType('bool', file_exists($file));
			return;
		}
	}

}
