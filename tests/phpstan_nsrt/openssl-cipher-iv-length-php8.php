<?php // lint >= 8.0

namespace OpensslCipherIvLengthPhp8;

use function PHPStan\Testing\assertType;

class OpensslCipher
{

	/**
	 * @param 'aes-256-cbc'|'aes128'|'aes-128-cbc' $validAlgorithms
	 * @param 'aes-256-cbc'|'invalid' $validAndInvalidAlgorithms
	 */
	public function doFoo(string $s, $validAlgorithms, $validAndInvalidAlgorithms)
	{
		assertType('int', openssl_cipher_iv_length('aes-256-cbc')); // SKIP: PHPantom gives `int|false`
		assertType('int', openssl_cipher_iv_length('AES-256-CBC')); // SKIP: PHPantom gives `int|false`
		assertType('false', openssl_cipher_iv_length('unsupported')); // SKIP: PHPantom gives `int|false`
		assertType('int|false', openssl_cipher_iv_length($s));
		assertType('int', openssl_cipher_iv_length($validAlgorithms)); // SKIP: PHPantom gives `int|false`
		assertType('int|false', openssl_cipher_iv_length($validAndInvalidAlgorithms));
	}

}
