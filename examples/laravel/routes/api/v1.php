<?php
use Illuminate\Support\Facades\Route as Routes;

Routes::prefix('v1')->group(function () {
    Routes::get('/users', fn() => [])->name('api.v1.users.index');
});
