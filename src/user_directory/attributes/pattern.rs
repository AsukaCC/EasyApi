use regex::Regex;
use regex_syntax::ast::{
    self, AssertionKind, Ast, ClassPerl, ClassPerlKind, ClassSetItem, Span, Visitor,
};
use std::convert::Infallible;

// Go's Perl shorthands and word boundaries are ASCII, even in an otherwise
// Unicode pattern. Rewrite parsed nodes only: e.g. `\\d` is literal text.
pub(super) fn compile(pattern: &str) -> Option<Regex> {
    let tree = ast::parse::Parser::new().parse(pattern).ok()?;
    let visitor = AsciiClasses {
        source: pattern,
        output: String::new(),
        offset: 0,
    };
    let Ok(translated) = ast::visit(&tree, visitor);
    Regex::new(&translated).ok()
}

struct AsciiClasses<'a> {
    source: &'a str,
    output: String,
    offset: usize,
}

impl AsciiClasses<'_> {
    fn replace(&mut self, span: &Span, replacement: &str) {
        self.output
            .push_str(&self.source[self.offset..span.start.offset]);
        self.output.push_str(replacement);
        self.offset = span.end.offset;
    }

    fn perl(&mut self, p: &ClassPerl) {
        let class = match (&p.kind, p.negated) {
            (ClassPerlKind::Digit, false) => "[0-9]",
            (ClassPerlKind::Digit, true) => "[^0-9]",
            (ClassPerlKind::Word, false) => "[0-9A-Za-z_]",
            (ClassPerlKind::Word, true) => "[^0-9A-Za-z_]",
            (ClassPerlKind::Space, false) => r"[\t\n\f\r ]",
            (ClassPerlKind::Space, true) => r"[^\t\n\f\r ]",
        };
        self.replace(&p.span, class);
    }
}

impl Visitor for AsciiClasses<'_> {
    type Output = String;
    type Err = Infallible;

    fn visit_pre(&mut self, node: &Ast) -> Result<(), Infallible> {
        match node {
            Ast::ClassPerl(p) => self.perl(p),
            Ast::Assertion(a) => match a.kind {
                AssertionKind::WordBoundary => self.replace(&a.span, r"(?-u:\b)"),
                AssertionKind::NotWordBoundary => self.replace(&a.span, r"(?-u:\B)"),
                _ => (),
            },
            _ => (),
        }
        Ok(())
    }

    fn visit_class_set_item_pre(&mut self, item: &ClassSetItem) -> Result<(), Infallible> {
        if let ClassSetItem::Perl(p) = item {
            self.perl(p);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<String, Infallible> {
        self.output.push_str(&self.source[self.offset..]);
        Ok(self.output)
    }
}

#[cfg(test)]
mod tests {
    use super::compile;

    #[test]
    fn ascii_inside_unicode_regex() {
        for (pattern, yes, no) in [
            (r"^\p{Han}[\d\s]+$", "中2\t", "中９"),
            (r"^\s$", "\x0c", "\x0b"),
            (r"^\D\S\W$", "９中é", "９ _"),
            (r"^\\d\b.$", r"\dé", r"\da"),
            (r"^é\B.$", "é中", "éa"),
        ] {
            let re = compile(pattern).unwrap();
            assert!(re.is_match(yes), "{pattern}");
            assert!(!re.is_match(no), "{pattern}");
        }
        assert!(compile("[").is_none());
    }
}
