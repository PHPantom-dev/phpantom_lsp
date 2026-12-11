<?php

namespace DynamicWithMethods;

use Illuminate\Contracts\View\View as ViewContract;
use Illuminate\Http\RedirectResponse;
use Illuminate\Mail\Mailable;
use Illuminate\View\View;

use function PHPStan\Testing\assertType;

class WelcomeMail extends Mailable
{
}

function test(Mailable $mailable, WelcomeMail $welcomeMail, View $view, ViewContract $viewContract): void
{
    assertType(RedirectResponse::class, redirect()->back()->withSuccess(true)); // SKIP: dynamic `withX()` calls on views and mailables are not typed
    assertType(RedirectResponse::class, redirect()->back()->withCookie('foo'));

    assertType(View::class, $view->withFoo('bar'));
    assertType(View::class, view('foo')->withFoo('bar')->withBar('baz'));
    assertType(ViewContract::class, $viewContract->withFoo('bar')); // SKIP: dynamic `withX()` calls on views and mailables are not typed

    assertType(Mailable::class, $mailable->withFoo('bar'));
    assertType(WelcomeMail::class, $welcomeMail->withFoo('bar')); // SKIP: dynamic `withX()` calls on views and mailables are not typed

    // Macros take precedence over the dynamic with* methods.
    assertType('Illuminate\Mail\Mailable', $mailable->mailableMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('DynamicWithMethods\WelcomeMail', $welcomeMail->mailableMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('Illuminate\View\View', $view->viewMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('Illuminate\Http\RedirectResponse', redirect()->back()->redirectResponseMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver

}
