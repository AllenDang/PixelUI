use super::TextError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

impl ByteRange {
    pub(super) fn checked(self, text: &str) -> Result<std::ops::Range<usize>, TextError> {
        if self.start <= self.end
            && text.is_char_boundary(self.start)
            && text.is_char_boundary(self.end)
        {
            Ok(self.start..self.end)
        } else {
            Err(TextError::InvalidByteRange { range: self })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Utf16Range {
    pub location: usize,
    pub length: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub caret: usize,
}

impl Selection {
    pub fn range(self) -> ByteRange {
        ByteRange {
            start: self.anchor.min(self.caret),
            end: self.anchor.max(self.caret),
        }
    }

    pub(super) fn collapsed(caret: usize) -> Self {
        Self {
            anchor: caret,
            caret,
        }
    }
}

/// Converts a native range without rounding through a surrogate pair.
pub fn utf16_to_bytes(text: &str, range: Utf16Range) -> Result<ByteRange, TextError> {
    let invalid = TextError::InvalidUtf16Range { range };
    let end_units = range.location.checked_add(range.length).ok_or(invalid)?;
    let mut units = 0;
    let mut start = None;
    for (index, character) in text.char_indices() {
        if units == range.location {
            start = Some(index);
        }
        if units == end_units {
            return start
                .map(|start| ByteRange { start, end: index })
                .ok_or(invalid);
        }
        units += character.len_utf16();
    }
    if units == range.location {
        start = Some(text.len());
    }
    if units == end_units
        && let Some(start) = start
    {
        Ok(ByteRange {
            start,
            end: text.len(),
        })
    } else {
        Err(invalid)
    }
}

pub fn bytes_to_utf16(text: &str, range: ByteRange) -> Result<Utf16Range, TextError> {
    let bytes = range.checked(text)?;
    Ok(Utf16Range {
        location: text[..bytes.start].encode_utf16().count(),
        length: text[bytes].encode_utf16().count(),
    })
}
