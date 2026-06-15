/// Python-facing data models.
///
/// These are plain Python classes (no methods) that Python code can
/// inspect as normal attributes. The Rust client methods serialise
/// SDK responses into these structs before returning them to Python,
/// keeping Python code free of any Rust SDK types.
 
use pyo3::prelude::*;
 
// ── Market ────────────────────────────────────────────────────────────────────
 
#[pyclass(get_all)]
#[derive(Clone, Debug)]
pub struct PyMarket {
    pub market_id: String,
    pub condition_id: String,
    pub question: String,
    pub description: String,
    pub category: String,
    /// Comma-separated "YES,NO" or multi-outcome labels
    pub outcome_labels: Vec<String>,
    /// Parallel vec of token IDs matching outcome_labels
    pub token_ids: Vec<String>,
    /// Current midpoint prices (0.0–1.0) per outcome
    pub prices: Vec<f64>,
    pub volume_24h: f64,
    pub liquidity: f64,
    pub end_date: Option<String>,
    pub closed: bool,
}
 
#[pymethods]
impl PyMarket {
    fn __repr__(&self) -> String {
        format!(
            "PyMarket(id={:?}, question={:?}, prices={:?})",
            self.market_id, self.question, self.prices
        )
    }
}
 
// ── Order book ────────────────────────────────────────────────────────────────
 
#[pyclass(get_all)]
#[derive(Clone, Debug)]
pub struct PyOrderBook {
    pub token_id: String,
    /// [[price, size], ...] best bids descending
    pub bids: Vec<(f64, f64)>,
    /// [[price, size], ...] best asks ascending
    pub asks: Vec<(f64, f64)>,
    pub midpoint: f64,
    pub spread: f64,
    pub last_trade_price: f64,
}
 
#[pymethods]
impl PyOrderBook {
    fn __repr__(&self) -> String {
        format!(
            "PyOrderBook(token={:?}, mid={:.4}, spread={:.4})",
            self.token_id, self.midpoint, self.spread
        )
    }
}
 
// ── Order response ─────────────────────────────────────────────────────────────
 
#[pyclass(get_all)]
#[derive(Clone, Debug)]
pub struct PyOrderResponse {
    pub order_id: String,
    pub status: String,
    pub ok: bool,
    /// Set when ok == false
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}
 
#[pymethods]
impl PyOrderResponse {
    fn __repr__(&self) -> String {
        format!(
            "PyOrderResponse(id={:?}, status={:?}, ok={})",
            self.order_id, self.status, self.ok
        )
    }
}
 
// ── Position ──────────────────────────────────────────────────────────────────
 
#[pyclass(get_all)]
#[derive(Clone, Debug)]
pub struct PyPosition {
    pub market_id: String,
    pub token_id: String,
    pub outcome_label: String,
    pub shares: f64,
    pub avg_price: f64,
    pub current_price: f64,
    /// unrealised_pnl = shares * (current_price - avg_price)
    pub unrealised_pnl: f64,
}
 
#[pymethods]
impl PyPosition {
    fn __repr__(&self) -> String {
        format!(
            "PyPosition(market={:?}, outcome={:?}, shares={:.2}, pnl={:.4})",
            self.market_id, self.outcome_label, self.shares, self.unrealised_pnl
        )
    }
}
 
// ── Trade ─────────────────────────────────────────────────────────────────────
 
#[pyclass(get_all)]
#[derive(Clone, Debug)]
pub struct PyTrade {
    pub trade_id: String,
    pub market_id: String,
    pub token_id: String,
    pub side: String,   // "BUY" | "SELL"
    pub price: f64,
    pub size: f64,
    pub fee: f64,
    pub timestamp: String,
}
 
#[pymethods]
impl PyTrade {
    fn __repr__(&self) -> String {
        format!(
            "PyTrade(id={:?}, side={}, price={:.4}, size={:.2})",
            self.trade_id, self.side, self.price, self.size
        )
    }
}