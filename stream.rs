/// PyMarketStream — real-time market data via Polymarket WebSocket.
///
/// Because Python's GIL and Rust's async don't compose directly,
/// this uses a background tokio thread + an mpsc channel so Python
/// can call `.next_event()` in a blocking poll loop (or via
/// Python `threading.Thread`) without blocking Rust's event loop.
///
/// Usage from Python:
/// ```python
/// stream = PyMarketStream(token_ids=["123...", "456..."])
/// stream.start()
/// while True:
///     event = stream.next_event(timeout_ms=500)
///     if event:
///         print(event)  # {"type": "price_change", "token_id": "...", "price": 0.52}
/// ```
 
use pyo3::prelude::*;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
 
/// A single market event delivered from the WebSocket feed.
#[pyclass(get_all)]
#[derive(Clone, Debug)]
pub struct PyMarketEvent {
    pub event_type: String,
    pub token_id: String,
    pub price: Option<f64>,
    pub size: Option<f64>,
    pub side: Option<String>,
    pub timestamp_ms: u64,
}
 
#[pymethods]
impl PyMarketEvent {
    fn __repr__(&self) -> String {
        format!(
            "PyMarketEvent(type={:?}, token={:?}, price={:?})",
            self.event_type, self.token_id, self.price
        )
    }
}
 
#[pyclass]
pub struct PyMarketStream {
    token_ids: Vec<String>,
    /// Receives events from the background tokio thread.
    rx: Arc<Mutex<Option<mpsc::Receiver<PyMarketEvent>>>>,
    /// Shutdown signal.
    shutdown_tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
}
 
#[pymethods]
impl PyMarketStream {
    #[new]
    fn new(token_ids: Vec<String>) -> Self {
        Self {
            token_ids,
            rx: Arc::new(Mutex::new(None)),
            shutdown_tx: Arc::new(Mutex::new(None)),
        }
    }
 
    /// Connect to the Polymarket WebSocket and start receiving events.
    /// Must be called before `next_event`.
    fn start(&self) -> PyResult<()> {
        let token_ids = self.token_ids.clone();
        let (event_tx, event_rx) = mpsc::channel::<PyMarketEvent>(1024);
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
 
        // Store receiver so Python can poll it
        *self.rx.lock().unwrap() = Some(event_rx);
        *self.shutdown_tx.lock().unwrap() = Some(shutdown_tx);
 
        // Spin up a dedicated tokio runtime in a background thread
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
            rt.block_on(async move {
                stream_loop(token_ids, event_tx, shutdown_rx).await;
            });
        });
 
        Ok(())
    }
 
    /// Stop the WebSocket connection and background thread.
    fn stop(&self) {
        if let Some(tx) = self.shutdown_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }
 
    /// Poll for the next event. Returns None if no event within timeout_ms.
    #[pyo3(signature = (timeout_ms = 100))]
    fn next_event(&self, timeout_ms: u64) -> Option<PyMarketEvent> {
        let mut guard = self.rx.lock().unwrap();
        let rx = guard.as_mut()?;
        match rx.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::error::TryRecvError::Empty) => {
                // Brief sleep then retry once — avoids busy-spinning from Python
                std::thread::sleep(std::time::Duration::from_millis(timeout_ms));
                rx.try_recv().ok()
            }
            Err(_) => None, // channel closed
        }
    }
}
 
/// Background async loop: connects to Polymarket WSS and forwards events.
async fn stream_loop(
    token_ids: Vec<String>,
    tx: mpsc::Sender<PyMarketEvent>,
    mut shutdown: tokio::sync::oneshot::Receiver<()>,
) {
    // The polymarket_client_sdk_v2 WebSocket API is accessed through the
    // unified client's subscribe() method. Until the Rust SDK exposes a
    // stable streaming surface we use tokio-tungstenite directly against
    // the Polymarket CLOB WebSocket endpoint.
    //
    // Connection URL: wss://ws-subscriptions-clob.polymarket.com/ws/market
    //
    // Subscription message format (send after connect):
    // {"assets_ids": ["<token_id>", ...], "type": "market"}
 
    use tokio_tungstenite::connect_async;
    use tokio_tungstenite::tungstenite::Message;
    use futures_util::{SinkExt, StreamExt};
 
    let url = "wss://ws-subscriptions-clob.polymarket.com/ws/market";
 
    loop {
        tracing::info!("connecting to Polymarket WSS at {}", url);
 
        let connect_result = tokio::select! {
            r = connect_async(url) => r,
            _ = &mut shutdown => { tracing::info!("stream shutdown requested"); return; }
        };
 
        let (mut ws_stream, _) = match connect_result {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("WSS connect failed: {}, retrying in 5s", e);
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                continue;
            }
        };
 
        // Subscribe to all requested token IDs
        let sub_msg = serde_json::json!({
            "assets_ids": token_ids,
            "type": "market"
        })
        .to_string();
 
        if ws_stream.send(Message::Text(sub_msg.into())).await.is_err() {
            continue;
        }
 
        // Read events until error or shutdown
        loop {
            tokio::select! {
                msg = ws_stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            if let Some(events) = parse_ws_message(&text) {
                                for e in events {
                                    if tx.send(e).await.is_err() {
                                        return; // receiver dropped
                                    }
                                }
                            }
                        }
                        Some(Ok(Message::Ping(data))) => {
                            let _ = ws_stream.send(Message::Pong(data)).await;
                        }
                        Some(Err(e)) => {
                            tracing::warn!("WSS error: {}, reconnecting", e);
                            break;
                        }
                        None => {
                            tracing::warn!("WSS closed, reconnecting");
                            break;
                        }
                        _ => {}
                    }
                }
                _ = &mut shutdown => {
                    tracing::info!("stream shutdown");
                    return;
                }
            }
        }
 
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}
 
/// Parse a raw Polymarket WSS text frame into one or more PyMarketEvents.
fn parse_ws_message(raw: &str) -> Option<Vec<PyMarketEvent>> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let arr = v.as_array()?;
 
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
 
    let events: Vec<PyMarketEvent> = arr
        .iter()
        .filter_map(|item| {
            let event_type = item["event_type"].as_str()?.to_string();
            let token_id = item["asset_id"].as_str()?.to_string();
            let price = item["price"].as_str().and_then(|p| p.parse::<f64>().ok());
            let size = item["size"].as_str().and_then(|s| s.parse::<f64>().ok());
            let side = item["side"].as_str().map(|s| s.to_string());
 
            Some(PyMarketEvent { event_type, token_id, price, size, side, timestamp_ms: ts })
        })
        .collect();
 
    if events.is_empty() { None } else { Some(events) }
}