# Editor Setup

PHPantom communicates over stdin/stdout using the standard [Language Server Protocol](https://microsoft.github.io/language-server-protocol/). Any editor with LSP support can use it. No special initialization options are required.

## Automatic Installation

These editors download and manage the PHPantom binary for you. To use a newer version than what your editor provides, [install it manually](installation.md) and put `phpantom_lsp` on your `PATH`.

### Zed

PHPantom is supported directly by Zed's official PHP extension, no separate PHPantom extension needed. Install (or update) the PHP extension from Zed's Extensions panel, then add PHPantom to your Zed `settings.json`:

```json
{
  "languages": {
    "PHP": {
      "language_servers": ["phpantom", "!intelephense", "!phpactor", "!phptools", "..."],
      "formatter": "language_server"
    }
  }
}
```

The `formatter` line makes Zed format PHP through PHPantom, which uses [your project's own formatter or the built-in one](configuration.md#code-formatting). Without it, Zed formats PHP with Prettier, which has its own style and settings. Leave it out if Prettier is what your project uses.

#### File filters

Zed forwards `lsp.phpantom.initialization_options` to the server as-is, so you can tell PHPantom which paths to skip and which extra extensions to treat as PHP from the same `settings.json`:

```json
{
  "lsp": {
    "phpantom": {
      "initialization_options": {
        "indexing": {
          "exclude": ["generated", "storage/framework"],
          "extensions": ["module", "theme"]
        }
      }
    }
  }
}
```

These are the [editor-supplied file filters](configuration.md#editor-supplied-file-filters): `exclude` uses gitignore syntax relative to the workspace root, and they merge with (rather than replace) anything the project's `.phpantom.toml` already sets.

Zed's own `file_scan_exclusions` and `file_types` are not picked up automatically. Its extension API serves extensions only the `language`, `lsp`, and `context_servers` settings categories, so the PHP extension cannot read those two settings to forward them ([zed-industries/zed#66129](https://github.com/zed-industries/zed/discussions/66129) proposes changing that). Until Zed exposes them, list the paths and extensions you care about in the block above, or in `.phpantom.toml` if you would rather your whole team got them.

### VS Code / Cursor

Install the [PHPantom extension](https://marketplace.visualstudio.com/items?itemName=phpantom.phpantom) from the VS Code Marketplace. It automatically downloads the language server binary and starts it when you open a PHP file.

#### File filters

No setup needed. The extension reads your `files.exclude` and `files.associations` settings for each workspace folder and forwards them as [editor-supplied file filters](configuration.md#editor-supplied-file-filters), so a folder you hide is not indexed and an extension you have mapped to `php` is. Changing either setting re-sends them, and the index is reconciled with the new filters without a restart.

Two kinds of entry are skipped, because neither has an equivalent the server can act on. A `files.exclude` entry with a `"when"` clause hides a file only while a sibling exists, which is a per-file question a glob cannot answer, and hiding real source from the index on a guess is worse than indexing it. A `files.associations` pattern that does not reduce to a bare extension (`Jenkinsfile`, or `*.blade.php`, whose files are already indexed as `.php`) has nothing to contribute to a list of extensions. Put either case in `.phpantom.toml` instead.

### Orca

[Orca](https://github.com/stablyai/orca) is a desktop app for running several coding agents at once. The community [orca-phpantom](https://github.com/noppu-labs/orca-phpantom) plugin opens PHP files, Blade templates and Drupal's module and theme files in Orca's editor, with PHPantom behind it. Install it with:

```bash
orca plugin install noppu-labs/orca-phpantom
```

Orca lists what the plugin may do and prints an `--approve` flag. Run the command again with that flag to finish the install.

The plugin uses the `phpantom_lsp` on your `PATH` if it is version 1.1.0 or newer. Otherwise it downloads a release and checks its SHA-256 before running it. To use a binary from somewhere else, set the plugin's `phpantomPath` setting. See the plugin's README for its other settings, and report problems with the plugin on its own repository.

### Rhun

[Rhun](https://rhun.app) is a small, fast code editor. The community [rhun-php-lsp](https://github.com/mroeling/rhun-php-lsp) extension runs PHPantom for PHP files and Blade templates. To install it, click the extensions button in Rhun's title bar, choose **Install from GitHub**, and enter `mroeling/rhun-php-lsp`.

The extension bundles its own `phpantom_lsp` and runs that copy, so it uses the PHPantom version it was released with. PHPantom reads its [global config](configuration.md#global-config) from `.config/phpantom_lsp/.phpantom.toml` in the extension's state folder (Rhun's **Settings > Extensions** page shows where that is) instead of from your own `~/.config`. See the extension's README for the features Rhun cannot show yet, and report problems with the extension on its own repository.

## Manual Installation

These editors require you to [install PHPantom](installation.md) first.

None of them tells the server whether you trust the folder you opened, so PHPantom asks the first time it would run one of the project's own tools (PHPStan, PHP_CodeSniffer, a formatter and so on). See [Project tools and workspace trust](configuration.md#project-tools-and-workspace-trust), including how to answer from the command line in an editor that cannot show the question.

### Neovim

PHPantom is included in [nvim-lspconfig](https://github.com/neovim/nvim-lspconfig) (just needs to be enabled). If you do not use nvim-lspconfig, then you will need to manually configure it:

```lua
vim.lsp.config('phpantom_lsp', {
  cmd = { 'phpantom_lsp' },
  filetypes = { 'php' },
  root_markers = { '.phpantom.toml', '.git', 'composer.json' },
})
```

Finally, enable it with:

```lua
vim.lsp.enable('phpantom_lsp')
```

### PHPStorm

1. Install [LSP4IJ](https://plugins.jetbrains.com/plugin/23257-lsp4ij) from **Editor > Plugins**, then restart PHPStorm.

2. Navigate to **Languages & Frameworks > Language Servers** and click **+** to add a new server:

    - **Name:** `PHPantom`
    - **Command:** path to your `phpantom_lsp` binary
    - **Mapping:** set `PHP` on both the **Language** tab and the **File Type** tab. Setting both ensures PHPStorm activates the server reliably.

![PHPStorm new language server dialog](https://github.com/user-attachments/assets/2da88e68-d012-476e-82e7-977dbfcd9653){ width="600" }

![PHPStorm language server mapping dialog](https://github.com/user-attachments/assets/62358f9e-973c-487d-ac17-098d7dab007e){ width="600" }

### Sublime Text

1. Open the Command Palette (`Ctrl+Shift+P` / `Cmd+Shift+P`), type `Package Control: Install Package`, and install **LSP**.

2. Open the Command Palette again, type `Preferences: LSP Server Configurations`, and add:

```json
{
  "phpantom": {
    "enabled": true,
    "command": ["phpantom_lsp"],
    "selector": "embedding.php",
    "priority_selector": "source.php"
  }
}
```

Make sure `phpantom_lsp` is on your `PATH`, or replace it with the full path to the binary.

### Helix

Add PHPantom to your `languages.toml` (typically `~/.config/helix/languages.toml`):

```toml
[language-server.phpantom]
command = "phpantom_lsp"

[[language]]
name = "php"
language-servers = ["phpantom"]
```

### Emacs (eglot)

!!! note
    This configuration is untested. If you get it working (or run into issues), please [open an issue](https://github.com/PHPantom-dev/phpantom_lsp/issues).

Eglot is built into Emacs 29+. Add to your `init.el`:

```elisp
(with-eval-after-load 'eglot
  (add-to-list 'eglot-server-programs
               '(php-mode . ("phpantom_lsp"))))
```

Then open a PHP file and run `M-x eglot`.

### Emacs (lsp-mode)

Add to your `init.el`:

```elisp
(with-eval-after-load 'lsp-mode
  (lsp-register-client
   (make-lsp-client
    :new-connection (lsp-stdio-connection '("phpantom_lsp"))
    :activation-fn (lsp-activate-on "php")
    :completion-in-comments? t
    :server-id 'phpantom)))
```

Then open a PHP file and run `M-x lsp`.

By default, lsp-mode skips completion requests inside comments. The `:completion-in-comments? t` setting enables PHPDoc completion. If you already registered PHPantom, restart Emacs after updating the registration.

Try `M-x completion-at-point` after `@par` in a PHPDoc block. If Emacs reports “No match”, it may be matching `par` against `@param`. Add this to your `init.el` to try substring matching when the default lsp-mode completion style finds nothing in PHP buffers:

```elisp
(add-hook 'php-mode-hook
  (lambda ()
    (setq-local completion-category-overrides
                (cons '(lsp-capf (styles lsp-passthrough substring))
                      completion-category-overrides))))
```

### Kate

!!! note
    This configuration is untested. If you get it working (or run into issues), please [open an issue](https://github.com/PHPantom-dev/phpantom_lsp/issues).

Open **Settings > Configure Kate > LSP Client > User Server Settings** and add:

```json
{
  "servers": {
    "php": {
      "command": ["/path/to/phpantom_lsp"],
      "url": "https://github.com/PHPantom-dev/phpantom_lsp"
    }
  }
}
```

### Pragtical

1. Open the Command Palette (`Ctrl+Shift+P` / `Cmd+Shift+P`), type `Plugin Manager: Show`, and install **Language Server Protocol (LSP)**.

2. Open the Command Palette again, type `Core: Open User Module`, and add:

```lua
local lsp = require "plugins.lsp"

lsp.add_server {
  name = "phpantom",
  language = "PHP",
  file_patterns = { "%.php$" },
  command = { "/path/to/phpantom_lsp" },
  transport = "stdio",
  requests_per_second = 16,
  incremental_changes = false,
  verbose = false
}
```

For AI coding agent setup, see [Agent Setup](agent-setup.md).
