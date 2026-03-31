use pyo3::prelude::*;
use unicode_width::UnicodeWidthStr; // Note: WidthStr is faster for whole strings

#[pyfunction]
fn cell_len(text: &str) -> usize {
    // Rust's &str is just a pointer to the Python string's memory.
    // .width() is a highly optimized SIMD-friendly loop in Rust.
    UnicodeWidthStr::width(text)
}

#[pymodule]
fn rich_core(_py: Python, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(cell_len, m)?)?;
    Ok(())
}

// Design Choice: `&str` vs `String`
// In the function signature `fn cell_len(text: &str)`, the `&str` is a borrow.
// PyO3 is smart enough to map the Python string directly to a Rust string slice.
// This means Zero Copy. We aren't duplicating the string in memory; we are just letting Rust look
// at Python's memory.

// and switched it out in `rich.cells/py`

