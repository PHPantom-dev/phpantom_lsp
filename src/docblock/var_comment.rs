//! An inline `@var` written in a comment PHP does not read as a docblock.
//!
//! PHP calls a comment a doc comment only when `/**` is followed by
//! whitespace, so `/* @var Foo $foo */` and `/**@var Foo $foo */` are plain
//! comments to it, and to the tools that read docblocks the way it does.
//! NetBeans wrote its variable annotations that way, PhpStorm still reads
//! them, and Magento writes hundreds.  Such a comment's `@var` is read
//! wherever an inline docblock's is, but only when the comment is that one
//! tag, so an ordinary comment that mentions `@var` in its prose is not
//! mistaken for one.

/// What the docblock a [`VarComment`] stands for opens with.
const OPENING: &str = "/** ";

/// A comment PHP does not read as a docblock that is an inline `@var`
/// annotation all the same: `/* @var Foo $foo */`.
pub(crate) struct VarComment {
    /// The docblock the comment stands for: its tag behind a docblock's
    /// opening.
    pub(crate) docblock: String,
    /// Where the tag starts in the comment.
    tag_start: usize,
}

impl VarComment {
    /// Read `comment`, a comment's text with its delimiters, as an inline
    /// `@var` annotation.  `None` for a docblock, which is read as written,
    /// and for any comment that is not one `@var` tag from its opening on.
    pub(crate) fn read(comment: &str) -> Option<Self> {
        let body = comment.strip_prefix("/*")?;
        if body
            .strip_prefix('*')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_whitespace()))
        {
            return None;
        }
        let tag = body.trim_start_matches(|c: char| c == '*' || c.is_ascii_whitespace());
        // Only the plain spelling: the vendor ones belong to tools that do
        // not read these comments.
        if !tag
            .strip_prefix("@var")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_whitespace()))
        {
            return None;
        }
        let docblock = format!("{OPENING}{tag}");
        let info = super::parse_docblock_for_tags(&docblock)?;
        (info.tags.len() == 1).then(|| Self {
            tag_start: comment.len() - tag.len(),
            docblock,
        })
    }

    /// The offset the docblock would start at for its tag to sit where the
    /// comment's does, the comment starting at `comment_start`.  A docblock
    /// parsed from there reports each name at its place in the file.
    pub(crate) fn docblock_start(&self, comment_start: u32) -> Option<u32> {
        (comment_start + self.tag_start as u32).checked_sub(OPENING.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docblock(comment: &str) -> Option<String> {
        VarComment::read(comment).map(|read| read.docblock)
    }

    #[test]
    fn a_comment_that_is_one_var_tag_stands_for_a_docblock() {
        assert_eq!(
            docblock("/* @var \\Foo\\Item $item */").as_deref(),
            Some("/** @var \\Foo\\Item $item */")
        );
        // The variable first, as NetBeans wrote it.
        assert_eq!(
            docblock("/* @var $item Item */").as_deref(),
            Some("/** @var $item Item */")
        );
        assert_eq!(
            docblock("/*@var $store Store */").as_deref(),
            Some("/** @var $store Store */")
        );
        assert_eq!(
            docblock("/*\n * @var $block Template\n */").as_deref(),
            Some("/** @var $block Template\n */")
        );
        assert_eq!(
            docblock("/* @var Page $page*/").as_deref(),
            Some("/** @var Page $page*/")
        );
        // A `/**` without whitespace after it is no docblock to PHP.
        assert_eq!(
            docblock("/**@var $select Select */").as_deref(),
            Some("/** @var $select Select */")
        );
    }

    #[test]
    fn anything_else_is_left_alone() {
        // A docblock is read as written.
        assert!(docblock("/** @var Foo $foo */").is_none());
        assert!(docblock("/**\n * @var Foo $foo\n */").is_none());
        // Prose that mentions the tag.
        assert!(docblock("/* the @var below is wrong */").is_none());
        assert!(docblock("/*\n * Array of events\n *\n * @var array\n */").is_none());
        // More than the one tag.
        assert!(docblock("/* @var Foo $foo\n * @var Bar $bar */").is_none());
        // Another tag, or the tag's vendor spellings.
        assert!(docblock("/* @return Foo */").is_none());
        assert!(docblock("/* @variable Foo $foo */").is_none());
        assert!(docblock("/* @phpstan-var Foo $foo */").is_none());
        // Line comments.
        assert!(docblock("// @var Foo $foo").is_none());
        assert!(docblock("# @var Foo $foo").is_none());
        assert!(docblock("/**/").is_none());
    }

    #[test]
    fn the_docblock_starts_where_its_tag_lines_up_with_the_comments() {
        for comment in [
            "/* @var Foo $foo */",
            "/*@var Foo $foo */",
            "/*\n * @var Foo $foo\n */",
            "/**@var Foo $foo */",
        ] {
            let read = VarComment::read(comment).expect(comment);
            let comment_start = 100;
            let start = read.docblock_start(comment_start).expect(comment) as usize;
            let tag_in_docblock = read.docblock.find("@var").unwrap();
            let tag_in_comment = comment.find("@var").unwrap();
            assert_eq!(
                start + tag_in_docblock,
                comment_start as usize + tag_in_comment,
                "{comment}"
            );
        }
    }
}
