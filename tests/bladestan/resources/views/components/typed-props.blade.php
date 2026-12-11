@props(['type' => 'info', 'title', 'count' => 0, 'items' => [], 'open' => false])
<div>{{ $slot }}</div>
{{ $componentName }}
{{ $type }}
{{ $title }}
{{ $count }}
{{ json_encode($items) }}
{{ $open }}
{{ $attributes }}
