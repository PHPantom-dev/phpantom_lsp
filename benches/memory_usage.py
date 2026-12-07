#!/usr/bin/env python3
"""Measure PHPantom LSP resident memory (RSS) on eight workloads.

Scenarios
---------
1. **hello_world** – open a single-file PHP project containing one SPL call.
2. **laravel_model** – open the default ``User`` model inside a full
   laravel/laravel checkout (with Composer dependencies installed).
3. **symfony_controller** – open a controller inside a full symfony/demo
   checkout (with Composer dependencies installed).
4. **yii_action** – open an action inside a full yiisoft/demo-blog
   checkout (with Composer dependencies installed).
5. **wordpress_plugin** – open a class inside a plugin project that
   installs ``php-stubs/wordpress-stubs`` and WordPress core through
   Composer.
6. **drupal_module** – open a controller in a custom module of a Drupal
   site whose core Composer installs into the web root.
7. **tempest_view** – complete members and components in the Tempest
   playground, with its locked dependencies and a catalogue of 400 views.
8. **magento_module** – open a controller in a module under ``app/code``
   of a Magento store whose framework and Catalog modules Composer
   installs into ``vendor/``.

The script communicates with the LSP binary over JSON-RPC / stdio,
waits for indexing to finish, sends a ``textDocument/didOpen``, lets the
server settle, then samples ``VmRSS`` from ``/proc/<pid>/status`` (or
``ps`` on macOS).

Output is printed as ``customSmallerIsBetter`` JSON so
``github-action-benchmark`` can ingest it with proper units::

    [
      {"name": "memory_hello_world",  "unit": "MiB", "value": 24.5},
      {"name": "memory_laravel_model", "unit": "MiB", "value": 31.7},
      {"name": "memory_symfony_controller", "unit": "MiB", "value": 45.2},
      {"name": "memory_yii_action", "unit": "MiB", "value": 40.1},
      {"name": "memory_wordpress_plugin", "unit": "MiB", "value": 60.3},
      {"name": "memory_drupal_module", "unit": "MiB", "value": 80.0},
      {"name": "memory_tempest_view", "unit": "MiB", "value": 35.0},
      {"name": "memory_magento_module", "unit": "MiB", "value": 135.0}
    ]

Usage (CI)::

    python3 benches/memory_usage.py --binary target/release/phpantom_lsp

Usage (local, after ``cargo build --release``)::

    python3 benches/memory_usage.py
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

# ── Constants ────────────────────────────────────────────────────────────────

# Pinned laravel/laravel tag so the benchmark is reproducible.
# The composer.lock generated from this tag lives in
# benches/fixtures/laravel/composer.lock and is copied into the
# extracted source before ``composer install`` so dependency versions
# never drift.
LARAVEL_TAG = "v12.12.2"
LARAVEL_TARBALL = (
    "https://github.com/laravel/laravel/archive/refs/tags/"
    f"{LARAVEL_TAG}.tar.gz"
)

# Path to the pinned composer.lock (relative to this script).
LARAVEL_LOCK_FIXTURE = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "fixtures", "laravel", "composer.lock"
)

# Pinned symfony/demo tag. The demo commits its own composer.lock, so the
# tag alone pins every dependency version.
SYMFONY_TAG = "v3.1.0"
SYMFONY_TARBALL = (
    "https://github.com/symfony/demo/archive/refs/tags/"
    f"{SYMFONY_TAG}.tar.gz"
)

# Pinned yiisoft/demo-blog commit. The demo has no tags, but it commits its
# own composer.lock, so the commit alone pins every dependency version.
YII_COMMIT = "0924761392b8f79a5896ba4e96f09e4d43b38feb"
YII_TARBALL = (
    "https://github.com/yiisoft/demo-blog/archive/"
    f"{YII_COMMIT}.tar.gz"
)

# The WordPress plugin project's composer.json and its pinned composer.lock.
# WordPress has no project skeleton to download, so the whole project is a
# fixture: the stubs and core at the versions examples/wordpress uses.
WORDPRESS_FIXTURE_DIR = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "fixtures", "wordpress"
)

# The Drupal site's composer.json and its pinned composer.lock. Drupal's
# recommended-project template commits no lock, so the site is a fixture:
# core at the version examples/drupal uses, installed under ``web/``.
DRUPAL_FIXTURE_DIR = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "fixtures", "drupal"
)

# The Magento store's composer.json and its pinned composer.lock. A store's
# root project deploys files from magento2-base, so the store is a fixture:
# the framework and the Catalog and Checkout modules, with what they need, at
# the version examples/magento uses, from Mage-OS's mirror of Magento's
# packages, which needs no Marketplace keys.
MAGENTO_FIXTURE_DIR = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "fixtures", "magento"
)

HELLO_WORLD_PHP = """\
<?php

$items = [1, 2, 3, 4, 5];
$doubled = array_map(fn(int $n): int => $n * 2, $items);
$filtered = array_filter($doubled, fn(int $n): bool => $n > 4);
echo implode(', ', $filtered) . "\\n";
"""

LARAVEL_CONTROLLER_PHP = r"""<?php

namespace App\Http\Controllers;

use App\Models\User;
use Illuminate\Contracts\View\View;

class TestController extends Controller
{
    public function helloWorld(User $user): View
    {
        return view('welcome', ['name' => $user->name]);
    }
}
"""

SYMFONY_CONTROLLER_PHP = r"""<?php

namespace App\Controller;

use App\Entity\Post;
use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;
use Symfony\Component\HttpFoundation\Response;

final class TestController extends AbstractController
{
    public function helloWorld(Post $post): Response
    {
        return $this->render('blog/post_show.html.twig', ['title' => $post->getTitle()]);
    }
}
"""

YII_ACTION_PHP = r"""<?php

declare(strict_types=1);

namespace App\Presentation\Site\Blog\Test;

use App\Domain\Post\PostId;
use App\Domain\Post\PostRepositoryInterface;
use App\Presentation\Site\Shared\ResponseFactory\ResponseFactory;
use Psr\Http\Message\ResponseInterface;
use Yiisoft\Router\HydratorAttribute\RouteArgument;

final readonly class Action
{
    public function __construct(
        private PostRepositoryInterface $postRepository,
        private ResponseFactory $responseFactory,
    ) {}

    public function __invoke(#[RouteArgument('id')] PostId $postId): ResponseInterface
    {
        $post = $this->postRepository->getOrUserException($postId);

        return $this->responseFactory->render(__DIR__ . '/template.php', ['title' => $post->title]);
    }
}
"""

WORDPRESS_PLUGIN_PHP = r"""<?php

namespace Acme\Bench;

final class Plugin
{
    public function register(): void
    {
        add_action('init', [$this, 'boot']);
    }

    public function boot(): void
    {
        global $wpdb;
        $post = get_post(1);
        echo esc_html($post->post_title . $wpdb->prefix);
    }
}
"""

DRUPAL_MODULE_FILES = {
    "acme.info.yml": "name: Acme\ntype: module\ncore_version_requirement: ^11\n",
    "acme.routing.yml": (
        "acme.report:\n"
        "  path: '/acme/report/{node}'\n"
        "  defaults:\n"
        "    _controller: '\\Drupal\\acme\\Controller\\ReportController::view'\n"
        "  requirements:\n"
        "    _permission: 'access content'\n"
    ),
}

DRUPAL_CONTROLLER_PHP = r"""<?php

namespace Drupal\acme\Controller;

use Drupal\Core\Controller\ControllerBase;
use Drupal\Core\Url;

final class ReportController extends ControllerBase
{
    public function view(): array
    {
        $node = $this->entityTypeManager()->getStorage('node')->load(1);
        $url = Url::fromRoute('acme.report', ['node' => 1]);
        return ['#markup' => $node->getTitle() . $url->toString()];
    }
}
"""

MAGENTO_MODULE_FILES = {
    "registration.php": (
        "<?php\n"
        "use Magento\\Framework\\Component\\ComponentRegistrar;\n\n"
        "ComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n"
    ),
    "etc/module.xml": (
        '<?xml version="1.0"?>\n'
        '<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" '
        'xsi:noNamespaceSchemaLocation="urn:magento:framework:Module/etc/module.xsd">\n'
        '    <module name="Acme_Shop">\n'
        '        <sequence><module name="Magento_Catalog"/></sequence>\n'
        "    </module>\n"
        "</config>\n"
    ),
}

MAGENTO_CONTROLLER_PHP = r"""<?php

namespace Acme\Shop\Controller\Product;

use Magento\Catalog\Api\ProductRepositoryInterface;
use Magento\Framework\App\Action\HttpGetActionInterface;
use Magento\Framework\Controller\Result\JsonFactory;

class View implements HttpGetActionInterface
{
    public function __construct(
        private ProductRepositoryInterface $products,
        private JsonFactory $jsonFactory,
    ) {}

    public function execute()
    {
        $product = $this->products->getById(1);
        return $this->jsonFactory->create()->setData(['sku' => $product->getSku()]);
    }
}
"""

# Timeout for the LSP to finish indexing (seconds).
INDEX_TIMEOUT = 120

# How long no progress token may be active before indexing counts as
# finished (seconds).  Covers the gap between one indexing phase ending
# and the next beginning.
PROGRESS_QUIET_TIME = 2

# How long to wait after didOpen for the server to settle (seconds).
SETTLE_TIME = 2

# Number of RSS samples to take and average.
RSS_SAMPLES = 5
RSS_SAMPLE_INTERVAL = 0.5  # seconds between samples

# ── JSON-RPC helpers ─────────────────────────────────────────────────────────


def _encode_message(obj: dict[str, Any]) -> bytes:
    """Encode a JSON-RPC message with Content-Length header."""
    body = json.dumps(obj).encode("utf-8")
    header = f"Content-Length: {len(body)}\r\n\r\n".encode("ascii")
    return header + body


def _read_headers(stream) -> dict[str, str]:
    """Read HTTP-style headers from *stream* until the blank line."""
    headers: dict[str, str] = {}
    while True:
        line = b""
        while not line.endswith(b"\r\n"):
            ch = stream.read(1)
            if not ch:
                raise EOFError("LSP process closed stdout")
            line += ch
        line_str = line.decode("ascii").strip()
        if not line_str:
            break
        key, _, value = line_str.partition(":")
        headers[key.strip().lower()] = value.strip()
    return headers


def _read_message(stream) -> dict[str, Any]:
    """Read one JSON-RPC message from the LSP stdout."""
    headers = _read_headers(stream)
    length = int(headers["content-length"])
    body = b""
    while len(body) < length:
        chunk = stream.read(length - len(body))
        if not chunk:
            raise EOFError("LSP process closed stdout")
        body += chunk
    return json.loads(body)


# ── LspClient ────────────────────────────────────────────────────────────────


class LspClient:
    """Minimal LSP client that talks to a subprocess over stdio.

    A background thread continuously reads messages from the server's
    stdout and dispatches them:

    * **Server-to-client requests** (``window/workDoneProgress/create``,
      ``client/registerCapability``) are answered immediately with an
      empty success response.
    * **Responses** (messages with an ``id`` matching a pending request)
      are routed to a per-request ``queue.Queue`` so the caller's
      ``wait_for_response`` can block on it.
    * **Notifications** (``$/progress``, ``window/logMessage``, etc.)
      are placed on a shared notification queue that ``wait_for_indexing``
      drains.

    This avoids the pitfalls of mixing ``select()`` with Python's
    buffered I/O on pipes.
    """

    # Server methods that are requests (have an ``id``) and expect a
    # response from the client.
    _SERVER_REQUESTS = frozenset({
        "window/workDoneProgress/create",
        "client/registerCapability",
        "workspace/configuration",
    })

    def __init__(self, binary: str, workspace_root: str):
        self._id = 0
        self._root = workspace_root
        self._write_lock = threading.Lock()
        self._pending: dict[int, queue.Queue] = {}
        self._pending_lock = threading.Lock()
        self._notifications: queue.Queue[dict[str, Any]] = queue.Queue()
        self._reader_error: Exception | None = None
        self._stopped = False

        self._proc = subprocess.Popen(
            [binary],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            cwd=workspace_root,
        )

        self._reader_thread = threading.Thread(
            target=self._reader_loop, daemon=True
        )
        self._reader_thread.start()

    # ── Background reader ────────────────────────────────────────────

    def _reader_loop(self) -> None:
        """Continuously read messages and dispatch them."""
        try:
            while not self._stopped:
                try:
                    msg = _read_message(self._proc.stdout)
                except EOFError:
                    break

                # Is this a response to one of our requests?
                if "id" in msg and "method" not in msg:
                    rid = msg["id"]
                    with self._pending_lock:
                        q = self._pending.get(rid)
                    if q is not None:
                        q.put(msg)
                    continue

                # Is this a server-to-client request that needs a reply?
                method = msg.get("method", "")
                if method in self._SERVER_REQUESTS and "id" in msg:
                    self._send_raw({
                        "jsonrpc": "2.0",
                        "id": msg["id"],
                        "result": None,
                    })
                    # Also forward as a notification so callers can
                    # observe it (e.g. progress token creation).
                    self._notifications.put(msg)
                    continue

                # Everything else is a notification.
                self._notifications.put(msg)
        except Exception as exc:
            self._reader_error = exc

    # ── Transport ────────────────────────────────────────────────────

    def _send_raw(self, obj: dict[str, Any]) -> None:
        with self._write_lock:
            self._proc.stdin.write(_encode_message(obj))
            self._proc.stdin.flush()

    @property
    def pid(self) -> int:
        return self._proc.pid

    def _next_id(self) -> int:
        self._id += 1
        return self._id

    def send_request(self, method: str, params: dict[str, Any]) -> int:
        """Send a JSON-RPC request. Returns the request id."""
        rid = self._next_id()
        q: queue.Queue[dict[str, Any]] = queue.Queue()
        with self._pending_lock:
            self._pending[rid] = q
        self._send_raw({
            "jsonrpc": "2.0",
            "id": rid,
            "method": method,
            "params": params,
        })
        return rid

    def send_notification(self, method: str, params: dict[str, Any]) -> None:
        """Send a JSON-RPC notification (no id, no response expected)."""
        self._send_raw({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        })

    def wait_for_response(
        self, request_id: int, timeout: float = 30
    ) -> dict[str, Any]:
        """Block until the response for *request_id* arrives."""
        with self._pending_lock:
            q = self._pending.get(request_id)
        if q is None:
            raise ValueError(f"Unknown request id {request_id}")
        try:
            msg = q.get(timeout=timeout)
        except queue.Empty:
            raise TimeoutError(
                f"No response for request {request_id} within {timeout}s"
            ) from None
        finally:
            with self._pending_lock:
                self._pending.pop(request_id, None)
        return msg

    # ── High-level protocol ──────────────────────────────────────────

    def initialize(self) -> None:
        """Send initialize + initialized."""
        root_uri = Path(self._root).as_uri()
        rid = self.send_request("initialize", {
            "processId": os.getpid(),
            "rootUri": root_uri,
            "capabilities": {
                "window": {"workDoneProgress": True},
            },
            "initializationOptions": {},
        })
        self.wait_for_response(rid, timeout=30)
        self.send_notification("initialized", {})

    def did_open(self, uri: str, text: str) -> None:
        """Send textDocument/didOpen."""
        self.send_notification("textDocument/didOpen", {
            "textDocument": {
                "uri": uri,
                "languageId": "php",
                "version": 1,
                "text": text,
            }
        })

    def hover(self, uri: str, line: int, character: int, timeout: float = 30) -> dict[str, Any]:
        """Send textDocument/hover and wait for the response.

        This forces the server to resolve types at the given position,
        triggering lazy loading of stubs, inheritance chains, etc.
        """
        rid = self.send_request("textDocument/hover", {
            "textDocument": {"uri": uri},
            "position": {"line": line, "character": character},
        })
        return self.wait_for_response(rid, timeout=timeout)

    def wait_for_indexing(self, timeout: float = INDEX_TIMEOUT) -> None:
        """Block until PHPantom finishes indexing.

        PHPantom reports each indexing phase under its own progress token,
        and the full background index begins only as the first phase
        ends.  So an empty set of active tokens is not the end: it has to
        stay empty for ``PROGRESS_QUIET_TIME`` before the server counts
        as settled.  Sampling earlier catches the full index part-way,
        which on a large workspace swings the result by hundreds of MiB
        depending on how far the runner got.  A workspace that never
        reports progress is done after the same quiet period.
        """
        deadline = time.monotonic() + timeout
        active_tokens: set[str] = set()
        idle_since = time.monotonic()

        while time.monotonic() < deadline:
            if not active_tokens:
                idle_for = time.monotonic() - idle_since
                if idle_for >= PROGRESS_QUIET_TIME:
                    return
                wait = PROGRESS_QUIET_TIME - idle_for
            else:
                wait = 2.0
            wait = min(wait, deadline - time.monotonic())
            if wait <= 0:
                break
            try:
                msg = self._notifications.get(timeout=wait)
            except queue.Empty:
                continue

            if msg.get("method", "") != "$/progress":
                continue
            token = str(msg["params"].get("token", ""))
            kind = msg["params"].get("value", {}).get("kind", "")
            if kind == "begin":
                active_tokens.add(token)
            elif kind == "end":
                active_tokens.discard(token)
                if not active_tokens:
                    idle_since = time.monotonic()

        raise TimeoutError(f"Indexing did not finish within {timeout}s")

    def wait_for_diagnostics(self, uri: str, timeout: float = INDEX_TIMEOUT) -> None:
        """Wait for the native fast and slow passes for the opened document.

        A hover response does not finish background diagnostics. Sampling
        before the slow pass ends can include a large temporary stub parse.
        This client uses push diagnostics, which publishes both passes.
        """
        deadline = time.monotonic() + timeout
        remaining_passes = 2
        while remaining_passes:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            try:
                msg = self._notifications.get(timeout=remaining)
            except queue.Empty:
                break
            if (
                msg.get("method") == "textDocument/publishDiagnostics"
                and msg.get("params", {}).get("uri") == uri
            ):
                remaining_passes -= 1
        if remaining_passes:
            raise TimeoutError(f"Diagnostics did not finish for {uri} within {timeout}s")

    def drain_notifications(self, seconds: float) -> None:
        """Read and discard notifications for *seconds*."""
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            try:
                self._notifications.get(timeout=min(remaining, 0.5))
            except queue.Empty:
                pass

    def shutdown(self) -> None:
        """Send shutdown + exit."""
        self._stopped = True
        rid = self.send_request("shutdown", {})
        try:
            self.wait_for_response(rid, timeout=10)
        except (TimeoutError, EOFError):
            pass
        try:
            self.send_notification("exit", {})
        except (BrokenPipeError, OSError):
            pass
        try:
            self._proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self._proc.kill()
            self._proc.wait()

    def __del__(self):
        try:
            if hasattr(self, "_proc") and self._proc.poll() is None:
                self._proc.kill()
                self._proc.wait()
        except Exception:
            pass


# ── Memory sampling ──────────────────────────────────────────────────────────


def get_rss_kib(pid: int) -> int | None:
    """Read resident memory in KiB, or None when the process has exited."""
    try:
        if sys.platform == "darwin":
            result = subprocess.run(
                ["ps", "-o", "rss=", "-p", str(pid)],
                capture_output=True, text=True, check=False,
            )
            return int(result.stdout.strip()) if result.returncode == 0 else None
        status = Path(f"/proc/{pid}/status").read_text()
        for line in status.splitlines():
            if line.startswith("VmRSS:"):
                # Format: "VmRSS:    12345 kB"
                parts = line.split()
                return int(parts[1])
    except (FileNotFoundError, ProcessLookupError, IndexError, ValueError):
        return None
    return None


def sample_rss(
    pid: int,
    samples: int = RSS_SAMPLES,
    interval: float = RSS_SAMPLE_INTERVAL,
) -> int:
    """Take multiple RSS samples and return the median (KiB)."""
    values: list[int] = []
    for _ in range(samples):
        rss = get_rss_kib(pid)
        if rss is not None:
            values.append(rss)
        time.sleep(interval)
    if not values:
        raise RuntimeError(f"Could not read RSS for PID {pid}")
    values.sort()
    return values[len(values) // 2]


# ── Scenario runners ─────────────────────────────────────────────────────────


def run_tempest_view(binary: str, work_dir: str) -> int:
    """Measure a template's PHP scope and component discovery catalogue."""
    fixture = Path(__file__).resolve().parent.parent / "examples" / "tempest"
    project = Path(work_dir) / "tempest_project"
    shutil.copytree(
        fixture, project, dirs_exist_ok=True,
        ignore=shutil.ignore_patterns("vendor", ".phpantom", ".tempest"),
    )
    subprocess.run(
        ["composer", "install", "--no-interaction", "--no-progress",
         "--prefer-dist", "--no-scripts", "--no-plugins", "--quiet"],
        check=True, cwd=project, timeout=300,
    )
    source = (project / "app" / "books.view.php").read_text()
    component = (project / "app" / "components" / "x-card.view.php").read_text()
    for n in range(200):
        (project / "app" / f"page{n}.view.php").write_text(source)
        (project / "app" / "components" / f"x-panel-{n}.view.php").write_text(component)

    client = LspClient(binary, str(project))
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)
        uri = (project / "app" / "books.view.php").as_uri()
        client.did_open(uri, source)
        for needle, expected in [("$book->", "summary"), ("<x-", "x-card")]:
            before = source[:source.rindex(needle) + len(needle)]
            rid = client.send_request("textDocument/completion", {
                "textDocument": {"uri": uri},
                "position": {
                    "line": before.count("\n"),
                    "character": len(before.rsplit("\n", 1)[-1].encode("utf-16-le")) // 2,
                },
            })
            result = client.wait_for_response(rid).get("result")
            items = result.get("items", []) if isinstance(result, dict) else result or []
            if not any(item["label"].split("(")[0] == expected for item in items):
                raise RuntimeError(f"Tempest completion did not offer {expected}: {result}")
        client.wait_for_diagnostics(uri)
        client.drain_notifications(SETTLE_TIME)
        return sample_rss(client.pid)
    finally:
        client.shutdown()


def run_hello_world(binary: str, work_dir: str) -> int:
    """Measure RSS for a trivial single-file PHP project.

    Returns RSS in KiB.
    """
    project_dir = os.path.join(work_dir, "hello_project")
    os.makedirs(project_dir, exist_ok=True)

    php_file = os.path.join(project_dir, "hello.php")
    with open(php_file, "w") as f:
        f.write(HELLO_WORLD_PHP)

    client = LspClient(binary, project_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=30)

        file_uri = Path(php_file).as_uri()
        client.did_open(file_uri, HELLO_WORLD_PHP)

        # Hover over ``array_map`` (line 3, col 11) to force the server
        # to load stubs and resolve types before we measure memory.
        client.hover(file_uri, line=3, character=11)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


def download_project(tarball_url: str, work_dir: str, prefix: str) -> str:
    """Download a GitHub tarball and extract it into *work_dir*.

    GitHub tarballs contain a single top-level directory named
    ``<repo>-<tag-without-v>/``, which must start with *prefix*.

    Returns the path to the extracted directory.
    """
    import tarfile
    import urllib.request

    tarball_path = os.path.join(work_dir, f"{prefix}tarball.tar.gz")

    print(f"  Downloading {tarball_url}...", file=sys.stderr)
    urllib.request.urlretrieve(tarball_url, tarball_path)

    print("  Extracting...", file=sys.stderr)
    with tarfile.open(tarball_path, "r:gz") as tar:
        tar.extractall(path=work_dir, filter="data")
    os.remove(tarball_path)

    extracted = [
        d for d in os.listdir(work_dir)
        if os.path.isdir(os.path.join(work_dir, d)) and d.startswith(prefix)
    ]
    if len(extracted) != 1:
        raise RuntimeError(
            f"Expected exactly one {prefix}* directory, found: {extracted}"
        )
    return os.path.join(work_dir, extracted[0])


def setup_laravel(work_dir: str) -> str:
    """Download laravel/laravel at the pinned tag and install Composer deps.

    Uses a GitHub tarball (no git required). A pinned ``composer.lock``
    (checked into the repo under ``benches/fixtures/laravel/``) is
    copied into the extracted source *before* ``composer install`` so
    the exact same dependency tree is resolved every time.

    Returns the path to the Laravel project root.
    """
    laravel_dir = download_project(LARAVEL_TARBALL, work_dir, "laravel-")

    # Copy our pinned composer.lock so ``composer install`` resolves
    # the exact same versions every run.
    lock_src = LARAVEL_LOCK_FIXTURE
    if not os.path.isfile(lock_src):
        raise FileNotFoundError(
            f"Pinned composer.lock not found at {lock_src}. "
            "Did you forget to check in benches/fixtures/laravel/composer.lock?"
        )
    shutil.copy2(lock_src, os.path.join(laravel_dir, "composer.lock"))

    # Install Composer dependencies from the lock file.
    print("  Running composer install...", file=sys.stderr)
    subprocess.run(
        [
            "composer", "install",
            "--no-interaction",
            "--no-progress",
            "--prefer-dist",
            "--quiet",
        ],
        check=True,
        cwd=laravel_dir,
        timeout=300,
    )

    return laravel_dir


def run_laravel_model(binary: str, work_dir: str) -> int:
    """Measure RSS after indexing laravel/laravel and hovering a model property.

    Opens a controller that uses ``$user->name``, then hovers on
    ``name``.  This forces the server to resolve the full Eloquent
    model hierarchy to discover the virtual property, which is a
    realistic workload that exercises lazy class loading.

    Returns RSS in KiB.
    """
    laravel_dir = setup_laravel(work_dir)

    # Create a controller that references the User model.
    ctrl_dir = os.path.join(laravel_dir, "app", "Http", "Controllers")
    os.makedirs(ctrl_dir, exist_ok=True)
    ctrl_path = os.path.join(ctrl_dir, "TestController.php")
    with open(ctrl_path, "w") as f:
        f.write(LARAVEL_CONTROLLER_PHP)

    client = LspClient(binary, laravel_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)

        file_uri = Path(ctrl_path).as_uri()
        client.did_open(file_uri, LARAVEL_CONTROLLER_PHP)

        # Hover on ``$user->name`` (line 11, col 50) to force the
        # server to walk the full Eloquent parent chain and resolve
        # the virtual ``name`` property before we measure memory.
        client.hover(file_uri, line=11, character=50)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


def setup_symfony(work_dir: str) -> str:
    """Download symfony/demo at the pinned tag and install Composer deps.

    Composer scripts and plugins are skipped: Flex's recipes are already
    applied in the checkout, and the scripts boot the application (cache
    warm-up, asset installation), which the language server never does.

    Returns the path to the Symfony project root.
    """
    symfony_dir = download_project(SYMFONY_TARBALL, work_dir, "demo-")

    print("  Running composer install...", file=sys.stderr)
    subprocess.run(
        [
            "composer", "install",
            "--no-interaction",
            "--no-progress",
            "--prefer-dist",
            "--no-scripts",
            "--no-plugins",
            "--quiet",
        ],
        check=True,
        cwd=symfony_dir,
        timeout=300,
    )

    return symfony_dir


def run_symfony_controller(binary: str, work_dir: str) -> int:
    """Measure RSS after indexing symfony/demo and hovering an entity getter.

    Opens a controller that renders a template with ``$post->getTitle()``,
    then hovers on ``getTitle``.  Indexing reads the demo's routing,
    services, translation catalogues, and Twig templates as well as its
    PHP, and the hover resolves the Doctrine entity and the controller's
    ``AbstractController`` parent from the vendor directory.

    Returns RSS in KiB.
    """
    symfony_dir = setup_symfony(work_dir)

    ctrl_path = os.path.join(symfony_dir, "src", "Controller", "TestController.php")
    with open(ctrl_path, "w") as f:
        f.write(SYMFONY_CONTROLLER_PHP)

    client = LspClient(binary, symfony_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)

        file_uri = Path(ctrl_path).as_uri()
        client.did_open(file_uri, SYMFONY_CONTROLLER_PHP)

        # Hover on ``$post->getTitle()`` (line 12, col 77).
        client.hover(file_uri, line=12, character=77)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


def setup_yii(work_dir: str) -> str:
    """Download yiisoft/demo-blog at the pinned commit and install Composer deps.

    Composer scripts and plugins are skipped, as for Symfony:
    ``yiisoft/config``'s plugin only assembles the runtime merge plan.
    Platform requirements are ignored too, because the demo requires a
    newer PHP and extensions the benchmark runner may not have, and the
    language server never executes the code it reads.

    Returns the path to the Yii project root.
    """
    yii_dir = download_project(YII_TARBALL, work_dir, "demo-blog-")

    print("  Running composer install...", file=sys.stderr)
    subprocess.run(
        [
            "composer", "install",
            "--no-interaction",
            "--no-progress",
            "--prefer-dist",
            "--no-scripts",
            "--no-plugins",
            "--ignore-platform-reqs",
            "--quiet",
        ],
        check=True,
        cwd=yii_dir,
        timeout=300,
    )

    return yii_dir


def run_yii_action(binary: str, work_dir: str) -> int:
    """Measure RSS after indexing yiisoft/demo-blog and hovering a property.

    Opens an action that loads a post through the repository interface
    and renders a template with ``$post->title``, then hovers on
    ``title``.  The hover resolves the domain entity through the
    interface, and the action's response factory wraps the view renderer
    from the vendor directory.

    Returns RSS in KiB.
    """
    yii_dir = setup_yii(work_dir)

    action_dir = os.path.join(yii_dir, "src", "Presentation", "Site", "Blog", "Test")
    os.makedirs(action_dir, exist_ok=True)
    action_path = os.path.join(action_dir, "Action.php")
    with open(action_path, "w") as f:
        f.write(YII_ACTION_PHP)

    client = LspClient(binary, yii_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)

        file_uri = Path(action_path).as_uri()
        client.did_open(file_uri, YII_ACTION_PHP)

        # Hover on ``$post->title`` (line 23, col 92).
        client.hover(file_uri, line=23, character=92)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


def setup_wordpress(work_dir: str) -> str:
    """Create a plugin project from the fixture and install Composer deps.

    Composer plugins are skipped so ``composer/installers`` never moves
    core out of ``vendor/``, matching how plugin authors pull core in for
    their tooling.

    Returns the path to the plugin project root.
    """
    plugin_dir = os.path.join(work_dir, "wordpress_plugin")
    os.makedirs(os.path.join(plugin_dir, "src"), exist_ok=True)
    for name in ("composer.json", "composer.lock"):
        src = os.path.join(WORDPRESS_FIXTURE_DIR, name)
        if not os.path.isfile(src):
            raise FileNotFoundError(f"WordPress fixture not found at {src}.")
        shutil.copy2(src, os.path.join(plugin_dir, name))

    print("  Running composer install...", file=sys.stderr)
    subprocess.run(
        [
            "composer", "install",
            "--no-interaction",
            "--no-progress",
            "--prefer-dist",
            "--no-scripts",
            "--no-plugins",
            "--ignore-platform-reqs",
            "--quiet",
        ],
        check=True,
        cwd=plugin_dir,
        timeout=300,
    )

    return plugin_dir


def run_wordpress_plugin(binary: str, work_dir: str) -> int:
    """Measure RSS after indexing a WordPress plugin project and hovering a property.

    Opens a class that registers a hook and reads ``get_post()`` and
    ``$wpdb``, then hovers on ``post_title``.  Indexing reads the
    single-file ``wordpress-stubs`` declaration list and scans core's
    source for the hooks it fires, which is what sets WordPress apart
    from the Composer-autoloaded frameworks above.

    Returns RSS in KiB.
    """
    plugin_dir = setup_wordpress(work_dir)

    plugin_path = os.path.join(plugin_dir, "src", "Plugin.php")
    with open(plugin_path, "w") as f:
        f.write(WORDPRESS_PLUGIN_PHP)

    client = LspClient(binary, plugin_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)

        file_uri = Path(plugin_path).as_uri()
        client.did_open(file_uri, WORDPRESS_PLUGIN_PHP)

        # Hover on ``$post->post_title`` (line 15, col 31).
        client.hover(file_uri, line=15, character=31)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


def setup_drupal(work_dir: str) -> str:
    """Create a Drupal site from the fixture and install Composer deps.

    Plugins run, so ``composer/installers`` puts core in ``web/core`` the
    way a real site has it.  Scripts are skipped, so the scaffold files
    (``index.php``, ``sites/default``) that only the web server reads are
    never written.

    Returns the path to the site root.
    """
    site_dir = os.path.join(work_dir, "drupal_site")
    os.makedirs(site_dir, exist_ok=True)
    for name in ("composer.json", "composer.lock"):
        src = os.path.join(DRUPAL_FIXTURE_DIR, name)
        if not os.path.isfile(src):
            raise FileNotFoundError(f"Drupal fixture not found at {src}.")
        shutil.copy2(src, os.path.join(site_dir, name))

    print("  Running composer install...", file=sys.stderr)
    subprocess.run(
        [
            "composer", "install",
            "--no-interaction",
            "--no-progress",
            "--prefer-dist",
            "--no-scripts",
            "--ignore-platform-reqs",
            "--quiet",
        ],
        check=True,
        cwd=site_dir,
        timeout=300,
    )

    return site_dir


def run_drupal_module(binary: str, work_dir: str) -> int:
    """Measure RSS after indexing a Drupal site and hovering an entity getter.

    Opens a custom module's controller that loads a node through the
    entity type manager, then hovers on ``getTitle``.  Indexing reads
    core's PHP, its ``*.services.yml`` and ``*.routing.yml`` files, its
    entity type declarations, and the hooks its ``*.api.php`` files
    document, all from a ``web/core`` that sits outside ``vendor/``.

    Returns RSS in KiB.
    """
    site_dir = setup_drupal(work_dir)

    module_dir = os.path.join(site_dir, "web", "modules", "custom", "acme")
    os.makedirs(os.path.join(module_dir, "src", "Controller"), exist_ok=True)
    for name, content in DRUPAL_MODULE_FILES.items():
        with open(os.path.join(module_dir, name), "w") as f:
            f.write(content)
    ctrl_path = os.path.join(module_dir, "src", "Controller", "ReportController.php")
    with open(ctrl_path, "w") as f:
        f.write(DRUPAL_CONTROLLER_PHP)

    client = LspClient(binary, site_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)

        file_uri = Path(ctrl_path).as_uri()
        client.did_open(file_uri, DRUPAL_CONTROLLER_PHP)

        # Hover on ``$node->getTitle()`` (line 13, col 38).
        client.hover(file_uri, line=13, character=38)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


def setup_magento(work_dir: str) -> str:
    """Create a Magento store from the fixture and install Composer deps.

    Plugins and scripts are skipped: they deploy magento2-base's files
    (``bin/magento``, ``pub/``), which a store's code never reads.

    Returns the path to the store root.
    """
    store_dir = os.path.join(work_dir, "magento_store")
    os.makedirs(store_dir, exist_ok=True)
    for name in ("composer.json", "composer.lock"):
        src = os.path.join(MAGENTO_FIXTURE_DIR, name)
        if not os.path.isfile(src):
            raise FileNotFoundError(f"Magento fixture not found at {src}.")
        shutil.copy2(src, os.path.join(store_dir, name))

    print("  Running composer install...", file=sys.stderr)
    subprocess.run(
        [
            "composer", "install",
            "--no-interaction",
            "--no-progress",
            "--prefer-dist",
            "--no-plugins",
            "--no-scripts",
            "--ignore-platform-reqs",
            "--quiet",
        ],
        check=True,
        cwd=store_dir,
        timeout=600,
    )

    return store_dir


def run_magento_module(binary: str, work_dir: str) -> int:
    """Measure RSS after indexing a Magento store and hovering a product getter.

    Opens a controller in a module under ``app/code`` that loads a product
    through the Catalog's service contract, then hovers on ``getSku``.
    Indexing reads the framework and about seventy modules from
    ``vendor/``, their module XML included.

    Returns RSS in KiB.
    """
    store_dir = setup_magento(work_dir)

    module_dir = os.path.join(store_dir, "app", "code", "Acme", "Shop")
    for name, content in MAGENTO_MODULE_FILES.items():
        path = os.path.join(module_dir, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(content)
    ctrl_dir = os.path.join(module_dir, "Controller", "Product")
    os.makedirs(ctrl_dir, exist_ok=True)
    ctrl_path = os.path.join(ctrl_dir, "View.php")
    with open(ctrl_path, "w") as f:
        f.write(MAGENTO_CONTROLLER_PHP)

    client = LspClient(binary, store_dir)
    try:
        client.initialize()
        client.wait_for_indexing(timeout=INDEX_TIMEOUT)

        file_uri = Path(ctrl_path).as_uri()
        client.did_open(file_uri, MAGENTO_CONTROLLER_PHP)

        # Hover on ``$product->getSku()`` (line 18, col 75).
        client.hover(file_uri, line=18, character=75)
        client.wait_for_diagnostics(file_uri)
        client.drain_notifications(SETTLE_TIME)

        rss = sample_rss(client.pid)
        return rss
    finally:
        client.shutdown()


# ── Main ─────────────────────────────────────────────────────────────────────


def find_binary() -> str | None:
    """Try to find the phpantom_lsp binary."""
    # Check common locations.
    candidates = [
        "target/release/phpantom_lsp",
    ]
    for c in candidates:
        if os.path.isfile(c) and os.access(c, os.X_OK):
            return c

    # Check PATH.
    which = shutil.which("phpantom_lsp")
    if which:
        return which

    return None


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Measure PHPantom LSP memory usage (RSS).",
    )
    parser.add_argument(
        "--binary",
        default=None,
        help="Path to the phpantom_lsp binary. Auto-detected if omitted.",
    )
    parser.add_argument(
        "--scenario",
        choices=["hello_world", "laravel_model", "symfony_controller", "yii_action", "wordpress_plugin", "drupal_module", "tempest_view", "magento_module", "all"],
        default="all",
        help="Which scenario to run (default: all).",
    )
    parser.add_argument(
        "--work-dir",
        default=None,
        help=(
            "Working directory for temporary files. "
            "A temp dir is used if omitted."
        ),
    )

    args = parser.parse_args()

    binary = args.binary or find_binary()
    if not binary:
        print(
            "Error: could not find phpantom_lsp binary. Use --binary.",
            file=sys.stderr,
        )
        sys.exit(1)

    binary = os.path.abspath(binary)
    print(f"Using binary: {binary}", file=sys.stderr)

    # Verify the binary works.
    try:
        result = subprocess.run(
            [binary, "--version"],
            capture_output=True,
            text=True,
            timeout=10,
        )
        version = result.stdout.strip() or result.stderr.strip()
        print(f"Version: {version}", file=sys.stderr)
    except Exception as e:
        print(f"Warning: could not get version: {e}", file=sys.stderr)

    use_temp = args.work_dir is None
    work_dir = os.path.abspath(
        args.work_dir or tempfile.mkdtemp(prefix="phpantom_mem_")
    )
    os.makedirs(work_dir, exist_ok=True)

    results: dict[str, int] = {}

    try:
        if args.scenario in ("hello_world", "all"):
            print("Running hello_world scenario...", file=sys.stderr)
            rss = run_hello_world(binary, work_dir)
            results["memory_hello_world"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("laravel_model", "all"):
            print("Running laravel_model scenario...", file=sys.stderr)
            rss = run_laravel_model(binary, work_dir)
            results["memory_laravel_model"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("symfony_controller", "all"):
            print("Running symfony_controller scenario...", file=sys.stderr)
            rss = run_symfony_controller(binary, work_dir)
            results["memory_symfony_controller"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("yii_action", "all"):
            print("Running yii_action scenario...", file=sys.stderr)
            rss = run_yii_action(binary, work_dir)
            results["memory_yii_action"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("wordpress_plugin", "all"):
            print("Running wordpress_plugin scenario...", file=sys.stderr)
            rss = run_wordpress_plugin(binary, work_dir)
            results["memory_wordpress_plugin"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("drupal_module", "all"):
            print("Running drupal_module scenario...", file=sys.stderr)
            rss = run_drupal_module(binary, work_dir)
            results["memory_drupal_module"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("tempest_view", "all"):
            print("Running tempest_view scenario...", file=sys.stderr)
            rss = run_tempest_view(binary, work_dir)
            results["memory_tempest_view"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

        if args.scenario in ("magento_module", "all"):
            print("Running magento_module scenario...", file=sys.stderr)
            rss = run_magento_module(binary, work_dir)
            results["memory_magento_module"] = rss
            print(
                f"  RSS: {rss} KiB ({rss / 1024:.1f} MiB)", file=sys.stderr
            )

    finally:
        if use_temp:
            shutil.rmtree(work_dir, ignore_errors=True)

    # Output results as customSmallerIsBetter JSON.
    entries = [
        {"name": name, "unit": "MiB", "value": round(kib / 1024, 1)}
        for name, kib in sorted(results.items())
    ]
    json.dump(entries, sys.stdout, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
