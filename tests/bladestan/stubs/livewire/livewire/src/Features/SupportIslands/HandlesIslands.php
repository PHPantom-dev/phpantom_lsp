<?php

namespace Livewire\Features\SupportIslands;

use Livewire\Mechanisms\ExtendBlade\ExtendBlade;
use Livewire\Features\SupportStreaming\SupportStreaming;
use Livewire\Features\SupportIslands\Compiler\IslandCompiler;
use Livewire\Drawer\Utils;

use function Livewire\trigger;

trait HandlesIslands
{
    protected $islands = [];
    protected $islandsHaveMounted = false;
    protected $islandIsTopLevelRender = false;
    protected $renderedIslandFragments = [];
    protected $implicitIslandMorphs = [];

    public function islandIsMounting()
    {}

    public function markIslandsAsMounted()
    {}

    public function getIslands()
    {}

    public function setIslands($islands)
    {}

    public function getRenderedIslandFragments()
    {}

    public function hasRenderedIslandFragments()
    {}

    public function renderIslandDirective($name = null, $token = null, $lazy = false, $defer = false, $always = false, $skip = false, $with = [])
    {}

    public function renderSkippedIsland($name, $token)
    {}

    public function triggerImplicitIslandRender($name, $mode = 'morph', $mount = false)
    {}

    public function renderImplicitIslandMorphs()
    {}

    public function renderIsland($name, $content = null, $mode = 'morph', $with = [], $mount = false)
    {}

    public function streamIsland($name, $content = null, $mode = 'morph', $with = [])
    {}

    public function renderIslandView($name, $token, $data = [])
    {}

    protected function regenerateIslandCacheFiles()
    {}

    protected function wrapWithFragmentMarkers($output, $metadata)
    {}

    protected function encodeFragmentMetadata($metadata)
    {}

    protected function storeIsland($name, $token)
    {}

    protected function injectLazyDirective($content, $islandName, $directive)
    {}

    protected function mountIfNeedsMounting($mount)
    {}
}
