<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/dom-xpath-query-headers/builtins.php. See README.md.

declare(strict_types=1);

namespace DomXpathQueryHeaders;

use DOMNode;
use DOMXPath;


function sumNodes(DOMXPath $xpath, string $query): float
{
    $nodes = $xpath->query($query);
    assertType('DOMNodeList<DOMNameSpaceNode|DOMNode>|false', $nodes);
    if ($nodes === false) {
        return 0.0;
    }
    $total = 0.0;
    foreach ($nodes as $node) {
        assertType('DOMNameSpaceNode|DOMNode', $node);
        if (! $node instanceof DOMNode) {
            continue;
        }
        $total += (float) $node->nodeValue;
    }

    return $total;
}

function headers(): int
{
    $headers = getallheaders();
    assertType('array', $headers);
    assertType('array', apache_request_headers());

    return count($headers);
}
