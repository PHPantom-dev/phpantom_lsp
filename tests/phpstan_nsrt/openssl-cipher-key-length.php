<?php // lint >= 8.2

namespace OpensslCipherKeyLength;

use function PHPStan\Testing\assertType;

class OpensslCipher
{

	/**
	 * @param 'aes-256-cbc'|'aes128'|'aes-128-cbc' $validAlgorithms
	 * @param 'aes-256-cbc'|'invalid' $validAndInvalidAlgorithms
	 */
	public function doFoo(string $s, $validAlgorithms, $validAndInvalidAlgorithms)
	{
		assertType('int', openssl_cipher_key_length('aes-256-cbc')); // SKIP: PHPantom gives `int|false`
		assertType('int', openssl_cipher_key_length('AES-256-CBC')); // SKIP: PHPantom gives `int|false`
		assertType('false', openssl_cipher_key_length('unsupported')); // SKIP: PHPantom gives `int|false`
		assertType('int|false', openssl_cipher_key_length($s));
		assertType('int', openssl_cipher_key_length($validAlgorithms)); // SKIP: PHPantom gives `int|false`
		assertType('int|false', openssl_cipher_key_length($validAndInvalidAlgorithms));
	}

}
