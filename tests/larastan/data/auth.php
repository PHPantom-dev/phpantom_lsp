<?php

namespace Auth;

use App\User;
use Illuminate\Auth\SessionGuard;
use Illuminate\Auth\TokenGuard;
use Illuminate\Contracts\Auth\StatefulGuard;
use Illuminate\Support\Facades\Auth;

use function PHPStan\Testing\assertType;

function test(User $user, string $guard): void
{
    assertType('App\Admin|App\User|null', Auth::user()); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType('bool', Auth::check());
    assertType('int|string|null', Auth::id());
    assertType('null', Auth::guard()->logout());
    assertType(SessionGuard::class, Auth::guard('web')); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType(SessionGuard::class, Auth::guard('admin')); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType(TokenGuard::class, Auth::guard('api')); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType(StatefulGuard::class, Auth::guard('passport')); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType(StatefulGuard::class, Auth::guard('undefined')); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType(StatefulGuard::class, Auth::guard($guard)); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType('App\User|null', Auth::guard('web')->user());
    assertType('App\Admin|null', Auth::guard('admin')->user()); // SKIP: guards and the authenticated user are not read from `config/auth.php`
    assertType('null', Auth::guard()->login($user));
}
