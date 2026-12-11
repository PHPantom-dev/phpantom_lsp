@props(['a' => foo(1), 'nested' => ['x' => 1], 'label' => 'hi'])
<div>{{ $slot }}</div>
{{ $a }}
{{ json_encode($nested) }}
{{ $label }}
