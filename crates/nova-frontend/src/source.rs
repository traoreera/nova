use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub start_position: Position,
    pub end_position: Position,
}

#[derive(Clone, Debug)]
pub struct SourceFile {
    path: PathBuf,
    text: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    pub fn new(path: impl Into<PathBuf>, text: impl Into<String>) -> Self {
        let text = text.into();
        let mut line_starts = vec![0];
        let bytes = text.as_bytes();
        let mut offset = 0;

        while offset < bytes.len() {
            match bytes[offset] {
                b'\r' if bytes.get(offset + 1) == Some(&b'\n') => {
                    offset += 2;
                    line_starts.push(offset);
                }
                b'\n' => {
                    offset += 1;
                    line_starts.push(offset);
                }
                _ => offset += 1,
            }
        }

        Self {
            path: path.into(),
            text,
            line_starts,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn position(&self, offset: usize) -> Option<Position> {
        if offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return None;
        }

        let line_index = self
            .line_starts
            .partition_point(|&line_start| line_start <= offset)
            - 1;
        let line_start = self.line_starts[line_index];
        let column = self.text[line_start..offset].chars().count() + 1;

        Some(Position {
            line: line_index + 1,
            column,
        })
    }

    pub fn span(&self, start: usize, end: usize) -> Option<Span> {
        if start > end {
            return None;
        }

        Some(Span {
            start,
            end,
            start_position: self.position(start)?,
            end_position: self.position(end)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Position, SourceFile};

    #[test]
    fn maps_byte_offsets_to_line_and_unicode_column() {
        let source = SourceFile::new("example.nova", "a\né\tb");

        assert_eq!(source.position(0), Some(Position { line: 1, column: 1 }));
        assert_eq!(source.position(2), Some(Position { line: 2, column: 1 }));
        assert_eq!(source.position(4), Some(Position { line: 2, column: 2 }));
        assert_eq!(source.position(5), Some(Position { line: 2, column: 3 }));
        assert_eq!(source.position(6), Some(Position { line: 2, column: 4 }));
    }

    #[test]
    fn treats_lf_and_crlf_as_single_line_breaks() {
        let lf = SourceFile::new("lf.nova", "first\nsecond");
        let crlf = SourceFile::new("crlf.nova", "first\r\nsecond");

        assert_eq!(lf.position(6), Some(Position { line: 2, column: 1 }));
        assert_eq!(crlf.position(7), Some(Position { line: 2, column: 1 }));
        assert_eq!(
            lf.position(lf.text().len()),
            crlf.position(crlf.text().len())
        );
    }

    #[test]
    fn spans_use_byte_offsets_and_reject_invalid_ranges() {
        let source = SourceFile::new("example.nova", "éx");
        let span = source.span(0, 2).unwrap();

        assert_eq!(span.start, 0);
        assert_eq!(span.end, 2);
        assert_eq!(span.start_position, Position { line: 1, column: 1 });
        assert_eq!(span.end_position, Position { line: 1, column: 2 });
        assert!(source.span(1, 2).is_none());
        assert!(source.span(2, 1).is_none());
        assert!(source.span(0, 4).is_none());
    }
}
