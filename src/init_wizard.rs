//! Interactive prompts for `phpantom_lsp init`.
//!
//! Asks about the handful of settings most projects want to override at
//! setup time, and renders only the answers that differ from PHPantom's
//! defaults into a `.phpantom.toml` body. Settings that need a list or a
//! table (`indexing.exclude`, `[[diagnostics.ignore]]`, per-tool command
//! overrides) are left to manual editing, since a linear prompt sequence
//! cannot represent them well; the schema-aware header still points the
//! user at the docs for those.

use std::io::{self, BufRead, Write};

use crate::config::CONFIG_HEADER;
use crate::types::PhpVersion;

/// Prompt the user over stdin/stderr and return the full
/// `.phpantom.toml` content to write.
pub fn run() -> String {
    Prompter {
        input: io::stdin().lock(),
        output: io::stderr(),
    }
    .build_config()
}

/// Where answers are read from and questions are written to.
struct Prompter<R, W> {
    input: R,
    output: W,
}

impl<R: BufRead, W: Write> Prompter<R, W> {
    /// Ask every question and render the answers.
    fn build_config(&mut self) -> String {
        let mut sections = Vec::new();

        let version = self.prompt_version();
        if !version.is_empty() {
            sections.push(format!("[php]\nversion = \"{version}\"\n"));
        }

        let strategy = self.prompt_choice(
            "Indexing strategy: full (background-parse every file), composer (use Composer's classmap), self (scan every file, ignore Composer), none (on-demand only)",
            &["full", "composer", "self", "none"],
            "full",
        );
        if strategy != "full" {
            sections.push(format!("[indexing]\nstrategy = \"{strategy}\"\n"));
        }

        let diagnostics = if self.prompt_bool(
            "Show diagnostics (errors and warnings) in the editor?",
            true,
        ) {
            self.prompt_diagnostic_toggles()
        } else {
            vec!["enabled = false"]
        };
        if !diagnostics.is_empty() {
            sections.push(format!("[diagnostics]\n{}\n", diagnostics.join("\n")));
        }

        let tokens_mode = self.prompt_choice(
            "Semantic token mode: contextual (defer ordinary syntax highlighting to the editor), full (emit every token), off",
            &["contextual", "full", "off"],
            "contextual",
        );
        if tokens_mode != "contextual" {
            sections.push(format!("[semantic-tokens]\nmode = \"{tokens_mode}\"\n"));
        }

        let mut content = CONFIG_HEADER.to_string();
        for section in sections {
            content.push('\n');
            content.push_str(&section);
        }
        content
    }

    /// Ask about the individual `[diagnostics]` toggles, returning the
    /// lines for the ones that differ from the defaults.
    fn prompt_diagnostic_toggles(&mut self) -> Vec<&'static str> {
        let mut diagnostics = Vec::new();
        if self.prompt_bool(
            "Compute diagnostics for the whole workspace in the background, not just open files?",
            false,
        ) {
            diagnostics.push("workspace = true");
            if !self.prompt_bool(
                "Also run configured external tools (PHPStan, PHPCS, PHPMD, Mago) over the whole project?",
                true,
            ) {
                diagnostics.push("workspace-external = false");
            }
        }
        if self.prompt_bool(
            "Report calls that pass more arguments than the function accepts?",
            false,
        ) {
            diagnostics.push("extra-arguments = true");
        }
        if self.prompt_bool(
            "Report member access on a subject whose type can't be resolved (mixed or unknown)?",
            false,
        ) {
            diagnostics.push("unresolved-member-access = true");
        }
        if self.prompt_bool(
            "Report unknown properties on classes with __get that also declare virtual properties?",
            false,
        ) {
            diagnostics.push("magic-properties = true");
        }
        if self.prompt_bool(
            "Report a member that only some classes of a union declare?",
            false,
        ) {
            diagnostics.push("partial-union-members = true");
        }
        if self.prompt_bool(
            "Report a member that only a subclass or an implementation of the class declares?",
            false,
        ) {
            diagnostics.push("subtype-members = true");
        }
        if self.prompt_bool(
            "Report exceptions a function throws without catching them or listing them in @throws?",
            false,
        ) {
            diagnostics.push("unhandled-exceptions = true");
        }
        if self.prompt_bool("Report parameters a function never reads?", false) {
            diagnostics.push("unused-parameters = true");
        }
        if self.prompt_bool(
            "Report a type mismatch when the only problem is a possible null or false?",
            false,
        ) {
            diagnostics.push("possibly-empty-mismatches = true");
        }
        if !self.prompt_bool(
            "Report a type mismatch when some members of a union fit?",
            true,
        ) {
            diagnostics.push("partial-union-mismatches = false");
        }
        if !self.prompt_bool(
            "Check type mismatches against docblock types, not just native ones?",
            true,
        ) {
            diagnostics.push("docblock-type-mismatches = false");
        }
        diagnostics
    }

    /// Ask for the PHP version until the answer is blank or a version such as
    /// `8.3` or `8.3.1`.
    fn prompt_version(&mut self) -> String {
        loop {
            let answer = self
                .prompt_text("PHP version to target (blank = auto-detect from composer.json): ");
            let is_version = !answer.contains(char::is_whitespace)
                && PhpVersion::from_since_tag(&answer).is_some();
            if answer.is_empty() || is_version {
                return answer;
            }
            let _ = writeln!(
                self.output,
                "Please enter a version such as 8.3, or leave it blank."
            );
        }
    }

    /// Ask a question and return the trimmed answer, which is blank at the end
    /// of the input.
    fn prompt_text(&mut self, question: &str) -> String {
        let _ = write!(self.output, "{question}");
        let _ = self.output.flush();
        let mut input = String::new();
        if self.input.read_line(&mut input).is_err() {
            return String::new();
        }
        input.trim().to_string()
    }

    fn prompt_bool(&mut self, question: &str, default: bool) -> bool {
        let hint = if default { "[Y/n]" } else { "[y/N]" };
        loop {
            let answer = self
                .prompt_text(&format!("{question} {hint} "))
                .to_lowercase();
            return match answer.as_str() {
                "" => default,
                "y" | "yes" => true,
                "n" | "no" => false,
                _ => {
                    let _ = writeln!(self.output, "Please answer y or n.");
                    continue;
                }
            };
        }
    }

    fn prompt_choice<'a>(
        &mut self,
        question: &str,
        options: &[&'a str],
        default: &'a str,
    ) -> &'a str {
        loop {
            let answer = self.prompt_text(&format!("{question} [{default}]: "));
            if answer.is_empty() {
                return default;
            }
            if let Some(opt) = options.iter().find(|o| **o == answer) {
                return opt;
            }
            let _ = writeln!(self.output, "Please enter one of: {}", options.join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CONFIG_FILE_NAME, Config, IndexingStrategy, SemanticTokensMode};

    /// The config the wizard writes for `answers`, as text and as it loads,
    /// and what it printed while asking.
    fn answer(answers: &str) -> (String, Config, String) {
        let mut output = Vec::new();
        let content = Prompter {
            input: answers.as_bytes(),
            output: &mut output,
        }
        .build_config();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(CONFIG_FILE_NAME), &content).unwrap();
        let config =
            crate::config::load_config_from(dir.path(), None).expect("the written config loads");
        (content, config, String::from_utf8(output).unwrap())
    }

    #[test]
    fn blank_answers_and_end_of_input_keep_every_default() {
        for answers in ["\n".repeat(40), String::new()] {
            let (content, config, _) = answer(&answers);
            assert_eq!(content, CONFIG_HEADER);
            assert_eq!(config.php.version, None);
        }
    }

    #[test]
    fn overrides_load_back() {
        // The fourth and fifth answers belong to the workspace questions.
        let answers = ["8.3.1", "composer", "y", "yes", "n", "Y"].join("\n")
            + &"\n".repeat(7)
            + "\nn\nn\noff\n";
        let (content, config, output) = answer(&answers);
        assert_eq!(config.php.version.as_deref(), Some("8.3.1"));
        assert_eq!(config.indexing.strategy(), IndexingStrategy::Composer);
        assert!(config.diagnostics.workspace_enabled());
        assert!(!config.diagnostics.workspace_external_enabled());
        assert!(content.contains("extra-arguments = true"), "{content}");
        assert!(content.contains("partial-union-mismatches = false"));
        assert!(content.contains("docblock-type-mismatches = false"));
        assert!(!content.contains("magic-properties"));
        assert_eq!(config.semantic_tokens.mode(), SemanticTokensMode::Off);
        assert!(!output.contains("Please"), "{output}");
    }

    #[test]
    fn declining_diagnostics_skips_their_questions() {
        let (content, _, output) = answer("\n\nn\nfull\n");
        assert!(content.contains("[diagnostics]\nenabled = false\n"));
        assert!(content.contains("[semantic-tokens]\nmode = \"full\"\n"));
        assert!(!output.contains("whole workspace"));
    }

    #[test]
    fn invalid_answers_are_asked_again() {
        let (content, config, output) =
            answer("\"8.3\"\nlatest\n8\n8.3 beta\n8.4\nfast\nnone\nmaybe\nno\n");
        assert_eq!(config.php.version.as_deref(), Some("8.4"));
        assert_eq!(config.indexing.strategy(), IndexingStrategy::None);
        assert!(content.contains("enabled = false"));
        assert_eq!(output.matches("such as 8.3").count(), 4);
        assert_eq!(output.matches("Please enter one of").count(), 1);
        assert_eq!(output.matches("Please answer y or n").count(), 1);
    }

    /// Input that ends on an invalid answer must not be asked for forever.
    #[test]
    fn end_of_input_after_an_invalid_answer_falls_back_to_the_default() {
        let (content, _, _) = answer("\"8.3\"");
        assert_eq!(content, CONFIG_HEADER);
    }
}
