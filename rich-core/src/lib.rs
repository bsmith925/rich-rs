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
fn parse_markup(text: &str) -> Vec<(String, Option<String>)> {
    let mut result = Vec::new();
    let mut current_text = String::new();

    // Use a peekable iterator to look ahead for escaped bracket slike `[[`
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '[' {
            // Check for escaped bracket `[[`
            if let Some(&'[') = chars.peek() {
                current_text.push('[');
                chars.next(); // Consume the second bracket
            } else {
                // Found a real tag. Push the accumulated text first.
                if !current_text.is_empty() {
                    result.push((current_text.clone(), None));
                    current_text.clear();
                }

                // Extract the tag itself
                let mut tag = String::new();
                let mut closed = false;
                while let Some(tc) = chars.next() {
                    if tc == ']' {
                        closed = true;
                        break;
                    }
                    tag.push(tc);
                }

                if closed {
                    result.push((String::new(), Some(tag)));
                } else {
                    // Unclosed tag (malformed), dump it back as literal text
                    current_text.push('[');
                    current_text.push_str(&tag);
                }
            }
        } else {
            current_text.push(c);
        }
    }

    // Push any remaining text
    if !current_text.is_empty() {
        result.push((current_text, None));
    }

    result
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
