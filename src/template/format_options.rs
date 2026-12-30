//! The options a template is laid out with, whichever language it is
//! written in.

use tower_lsp_server::gen_lsp_types::FormattingOptions;

/// The columns a level of indentation or a tab takes when nothing says.
const DEFAULT_WIDTH: usize = 4;

/// How a template formatter lays a template out, from the editor's
/// formatting options or the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateFormatOptions {
    /// One level of indentation.
    pub indent: String,
    /// The columns a tab in the template takes up.
    pub tab_width: usize,
    /// Strip spaces and tabs from the end of every reindented line.
    pub trim_trailing_whitespace: bool,
    /// End the template with a line break when it does not already.
    pub insert_final_newline: bool,
    /// Reduce a run of blank lines at the end of the template to one
    /// line break.
    pub trim_final_newlines: bool,
}

impl Default for TemplateFormatOptions {
    fn default() -> Self {
        Self::with_indent(" ".repeat(DEFAULT_WIDTH))
    }
}

impl TemplateFormatOptions {
    /// The options of a `format` run: `indent` for one level, and nothing
    /// done to the ends of lines or of the template.
    pub fn with_indent(indent: String) -> Self {
        let tab_width = match indent.as_str() {
            "" | "\t" => DEFAULT_WIDTH,
            spaces => spaces.len(),
        };
        Self {
            indent,
            tab_width,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            trim_final_newlines: false,
        }
    }

    /// The options an editor's formatting request states.  A client that
    /// sends no tab size gets four spaces.
    pub fn from_lsp(options: &FormattingOptions) -> Self {
        Self {
            trim_trailing_whitespace: options.trim_trailing_whitespace.unwrap_or(false),
            insert_final_newline: options.insert_final_newline.unwrap_or(false),
            trim_final_newlines: options.trim_final_newlines.unwrap_or(false),
            ..Self::default()
        }
        .indented_by(options.tab_size as usize, !options.insert_spaces)
    }

    /// These options with a tab, or `tab_width` spaces, for one level.
    pub fn indented_by(self, tab_width: usize, use_tabs: bool) -> Self {
        let tab_width = match tab_width {
            0 => DEFAULT_WIDTH,
            width => width,
        };
        let indent = if use_tabs {
            "\t".to_string()
        } else {
            " ".repeat(tab_width)
        };
        Self {
            indent,
            tab_width,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editors_request_decides_the_indentation() {
        let spaces = TemplateFormatOptions::from_lsp(&FormattingOptions {
            tab_size: 2,
            insert_spaces: true,
            ..FormattingOptions::default()
        });
        assert_eq!((spaces.indent.as_str(), spaces.tab_width), ("  ", 2));

        let tabs = TemplateFormatOptions::from_lsp(&FormattingOptions {
            tab_size: 8,
            insert_spaces: false,
            ..FormattingOptions::default()
        });
        assert_eq!((tabs.indent.as_str(), tabs.tab_width), ("\t", 8));

        let unset = TemplateFormatOptions::from_lsp(&FormattingOptions {
            tab_size: 0,
            insert_spaces: true,
            trim_trailing_whitespace: Some(true),
            ..FormattingOptions::default()
        });
        assert_eq!((unset.indent.as_str(), unset.tab_width), ("    ", 4));
        assert!(unset.trim_trailing_whitespace);
    }

    #[test]
    fn a_command_lines_indentation_gives_the_width_of_a_tab() {
        let width = |indent: &str| TemplateFormatOptions::with_indent(indent.to_string()).tab_width;
        assert_eq!(width("  "), 2);
        assert_eq!(width("\t"), 4);
        assert_eq!(width(""), 4);
    }
}
