use pyo3::prelude::*;
use unicode_width::UnicodeWidthStr; // Note: WidthStr is faster for whole strings

#[pyclass(get_all, set_all)]
pub struct Segment {
    pub text: String,
    pub style: Option<Py<PyAny>>,
}

#[pymethods]
impl Segment {
    #[new]
    #[pyo3(signature = (text, style=None))]
    fn new(text: String, style: Option<Py<PyAny>>) -> Self {
        Segment { text, style }
    }

    // This makes debugging in python feel native
    fn __repr__(&self) -> String {
        format!("Segment({:?}, {:?})", self.text, self.style)
    }

    // Rich often checks truthiness of segments
    fn __bool__(&self) -> bool {
        !self.text.is_empty()
    }
}

#[pyfunction]
fn cell_len(text: &str) -> usize {
    // Rust's &str is just a pointer to the Python string's memory.
    // .width() is a highly optimized SIMD-friendly loop in Rust.
    UnicodeWidthStr::width(text)
}

/// In standard Rich, `console.print("[bold red]Hello[/] World"`, Python uses a massive regex
/// object (`RE_MARKUP`) to scan the string, find the tags, handle escaped brackets (`[[`),
/// and yield the pieces. We can speed up substantially using a state machine in Rust.
#[pyfunction]
fn parse_markup(text: &str) -> Vec<(usize, Option<String>, Option<String>, Option<String>)> {
    let mut results = Vec::new();

    // Tack BOTH character index ( for python) and byte index (for rust string slicing)
    let mut position_char = 0;
    let mut position_byte = 0;

    // Pre calculate mapping of (char_idx, byte_idx, char)
    let chars: Vec<(usize, usize, char)> = text
        .char_indices()
        .enumerate()
        .map(|(char_idx, (byte_idx, c))| (char_idx, byte_idx, c))
        .collect();

    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i].2 == '[' {
            // count consecutive backslashes preceding the '['
            let mut escapes = 0;
            let mut b_idx = i;
            while b_idx > 0 {
                let prev = b_idx - 1;
                if chars[prev].0 >= position_char && chars[prev].2 == '\\' {
                    escapes += 1;
                    b_idx = prev;
                } else {
                    break;
                }
            }

            // check if it's a valid Rich tag ( must start with a-z, #, /, or @ )
            let mut valid_start = false;
            if i + 1 < len {
                let next_c = chars[i + 1].2;
                if next_c.is_ascii_lowercase() || next_c == '#' || next_c == '/' || next_c == '@' {
                    valid_start = true;
                }
            }

            if valid_start {
                // find the closing ']'
                let mut j = i + 1;
                let mut found_close = false;
                let mut valid_content = true;

                while j < len {
                    if chars[j].2 == '[' {
                        valid_content = false; // cannot have '[' inside of a tag
                        break;
                    }
                    if chars[j].2 == ']' {
                        found_close = true;
                        break;
                    }
                    j += 1;
                }

                if found_close && valid_content {
                    // match boundaries
                    let match_start_char = chars[b_idx].0;
                    let match_start_byte = chars[b_idx].1;

                    let match_end_char = chars[j].0 + 1;
                    let match_end_byte = chars[j].1 + chars[j].2.len_utf8();

                    // yield preceding plain text
                    if match_start_char > position_char {
                        let plain_text = &text[position_byte..match_start_byte];
                        results.push((match_start_char, Some(plain_text.to_string()), None, None));
                    }

                    // process escapes like python's divmod(len(escapes), 2)
                    let backslashes = escapes / 2;
                    let escaped = escapes % 2 != 0;
                    let mut current_start_char = match_start_char;

                    if backslashes > 0 {
                        results.push((
                            current_start_char,
                            Some("\\".repeat(backslashes)),
                            None,
                            None,
                        ));
                        current_start_char += backslashes * 2;
                    }

                    if escaped {
                        // the tag is escaped. output from '[' to ']' as literal text
                        let tag_literal_byte_start = chars[i].1;
                        let tag_literal = &text[tag_literal_byte_start..match_end_byte];
                        results.push((
                            current_start_char,
                            Some(tag_literal.to_string()),
                            None,
                            None,
                        ));

                        position_char = match_end_char;
                        position_byte = match_end_byte;
                        i = j + 1;
                        continue;
                    } else {
                        // it's  real tag. extract name and parameters
                        let tag_byte_start = chars[i + 1].1;
                        let tag_byte_end = chars[j].1;
                        let tag_text = &text[tag_byte_start..tag_byte_end];

                        let (name, params) = match tag_text.find('=') {
                            Some(idx) => (
                                tag_text[..idx].to_string(),
                                Some(tag_text[idx + 1..].to_string()),
                            ),
                            None => (tag_text.to_string(), None),
                        };

                        results.push((current_start_char, None, Some(name), params));

                        position_char = match_end_char;
                        position_byte = match_end_byte;
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }

    // yield any remaining text
    if position_byte < text.len() {
        results.push((
            position_char,
            Some(text[position_byte..].to_string()),
            None,
            None,
        ));
    }

    results
}

#[pymodule]
fn _rich_core(_py: Python, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Segment>()?;
    m.add_function(wrap_pyfunction!(cell_len, m)?)?;
    m.add_function(wrap_pyfunction!(parse_markup, m)?)?;
    Ok(())
}

// Design Choice: `&str` vs `String`
// In the function signature `fn cell_len(text: &str)`, the `&str` is a borrow.
// PyO3 is smart enough to map the Python string directly to a Rust string slice.
// This means Zero Copy. We aren't duplicating the string in memory; we are just letting Rust look
// at Python's memory.

// and switched it out in `rich.cells/py`
