<?php declare(strict_types = 1);

namespace Bug3831Nsrt;

use function PHPStan\Testing\assertType;

class DynamicMethodCall
{
	public int $counter = 0;

	/** @var array<string> */
	public array $footer = [];

	public function test(): void
	{
		$this->counter = 0;
		assertType('0', $this->counter);

		$this->{'increment'}();
		assertType('int', $this->counter); // SKIP: a method call with a dynamic name does not forget narrowed properties
	}

	public function testDynamicVar(): void
	{
		$this->footer = [];
		assertType('array{}', $this->footer);

		$method = 'compileSection';
		$this->{$method}();
		assertType('array<string>', $this->footer); // SKIP: a method call with a dynamic name does not forget narrowed properties
	}

	private function increment(): int
	{
		$this->counter++;
		return 0;
	}

	private function compileSection(): void
	{
		$this->footer[] = 'section-name';
	}
}

class Template
{
	/** @var array<string> */
	public $footer = [];

	public function render(): string
	{
		$content = '';
		$this->footer = [];

		assertType('array{}', $this->footer);
		$this->{'compileSection'}();
		assertType('array<string>', $this->footer); // SKIP: a method call with a dynamic name does not forget narrowed properties

		if (count($this->footer) > 0) {
			$content = str_replace('some', 'thing', $content);
		}
		return $content;
	}

	private function compileSection(): void
	{
		$this->footer[] = 'section-name';
	}
}

class TemplateDynamicVar
{
	/** @var array<string> */
	public $footer = [];

	public function render(): string
	{
		$content = '';
		$this->footer = [];

		assertType('array{}', $this->footer);
		$method = 'compileSection';
		$this->{$method}();
		assertType('array<string>', $this->footer); // SKIP: a method call with a dynamic name does not forget narrowed properties

		if (count($this->footer) > 0) {
			$content = str_replace('some', 'thing', $content);
		}
		return $content;
	}

	private function compileSection(): void
	{
		$this->footer[] = 'section-name';
	}
}
