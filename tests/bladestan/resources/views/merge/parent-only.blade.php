@php
/**
 * @bladestan-signature
 * @var string $title
 */
@endphp

@extends('merge.layouts.user')

@section('content')
<h1>{{ $title }}</h1>
<p>{{ $user->email }}</p>
@endsection
