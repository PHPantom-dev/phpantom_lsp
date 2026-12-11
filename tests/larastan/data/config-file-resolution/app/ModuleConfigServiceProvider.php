<?php

namespace ConfigFileResolution;

use Illuminate\Support\ServiceProvider;

/**
 * Loads the configuration of the modules, which Larastan reads from the
 * directories its `configDirectories` option lists.
 */
class ModuleConfigServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__ . '/../modules/a/config/rcmoda.php', 'rcmoda');
        $this->mergeConfigFrom(__DIR__ . '/../modules/b/config/rcmodb.php', 'rcmodb');
        $this->mergeConfigFrom(__DIR__ . '/../literal[1]/config/rcliteral.php', 'rcliteral');
    }
}
