@php
/**
 * @bladestan-signature
 * @var array<string, int> $items
 * @var \Illuminate\Support\Collection<int, \App\Models\User> $users
 * @var \Countable&\Iterator $iter
 * @var \Closure(\App\Models\User $user): string $callback
 * @var string $title The page title
 */
@endphp
{{ json_encode($items) }}
{{ $users }}
{{ json_encode($iter) }}
{{ $callback }}
{{ $title }}
