{{-- @aware pulls `color` from the <x-menu> this item renders inside, in
     welcome.blade.php, falling back to the default here.
     Try: complete inside the quotes of a new @aware entry: the props of
     every component that wraps this one in the project are offered. --}}
@aware(['color' => 'gray'])

<li class="menu-item menu-item-{{ $color }}">{{ $slot }}</li>
