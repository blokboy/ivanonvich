/// polymarket_pyo3 — Rust ↔ Python bridge
///
/// Exposes three PyO3 classes to Python:
///   - PyPublicClient  → read-only market data, no auth required
///   - PySecureClient  → authenticated trading operations
///   - PyMarketStream  → real-time WebSocket price/orderbook feed
///
/// Python calls these via normal `import polymarket_pyo3` after
/// `maturin develop` (dev) or `maturin build --release` (prod).
 
mod client;
mod models;
mod stream;
mod error;
 
use pyo3::prelude::*;
 
#[pymodule]
fn polymarket_pyo3(m: &Bound<'_, PyModule>) -> PyResult<()> {
    // Initialize tracing once when the module loads
    let _ = tracing_subscriber::fmt::try_init();
 
    m.add_class::<client::PyPublicClient>()?;
    m.add_class::<client::PySecureClient>()?;
    m.add_class::<stream::PyMarketStream>()?;
 
    // Convenience re-exports of model types
    m.add_class::<models::PyMarket>()?;
    m.add_class::<models::PyOrderBook>()?;
    m.add_class::<models::PyOrderResponse>()?;
    m.add_class::<models::PyPosition>()?;
    m.add_class::<models::PyTrade>()?;
 
    Ok(())
}