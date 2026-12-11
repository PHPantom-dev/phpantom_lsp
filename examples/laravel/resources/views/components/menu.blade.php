{{-- An anonymous component whose children read its props with @aware:
     see components/menu/item.blade.php. --}}
@props(['color' => 'gray'])

<ul {{ $attributes->merge(['class' => 'menu menu-' . $color]) }}>
    {{ $slot }}
</ul>
