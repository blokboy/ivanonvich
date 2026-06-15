use pyo3::{exceptions::PyRuntimeError, PyErr};
 
/// Converts any anyhow::Error into a Python RuntimeError.
/// All public/secure client methods return PyResult<T> via this helper.
pub fn to_py_err(e: anyhow::Error) -> PyErr {
    PyRuntimeError::new_err(format!("{:#}", e))
}