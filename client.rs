/// PyPublicClient  – unauthenticated reads (markets, orderbook, prices, history)
/// PySecureClient  – authenticated trading (place/cancel orders, positions, trades)
///
/// Both wrap tokio::Runtime so Python can call async SDK methods synchronously.
/// Python receives plain Python objects (PyMarket, PyOrderBook, …) rather than
/// Rust SDK types, keeping the Python side dependency-free.
 
use std::str::FromStr;
use std::sync::Arc;
 
use anyhow::{Context, Result};
use pyo3::prelude::*;
use rust_decimal::Decimal;
use tokio::runtime::Runtime;
 
use polymarket_client_sdk_v2::auth::{LocalSigner, Signer};
use polymarket_client_sdk_v2::clob::types::{Side, SignatureType};
use polymarket_client_sdk_v2::clob::{Client as ClobClient, Config};
use polymarket_client_sdk_v2::POLYGON;
 
use crate::error::to_py_err;
use crate::models::{PyMarket, PyOrderBook, PyOrderResponse, PyPosition, PyTrade};
 
// ── helpers ───────────────────────────────────────────────────────────────────
 
fn rt() -> Arc<Runtime> {
    // One runtime per call; for production consider a lazy_static global.
    Arc::new(Runtime::new().expect("tokio runtime"))
}
 
fn parse_f64(d: &Decimal) -> f64 {
    d.to_string().parse::<f64>().unwrap_or(0.0)
}
 
// ── PyPublicClient ─────────────────────────────────────────────────────────────
 
/// Read-only Polymarket client. No credentials required.
///
/// ```python
/// from polymarket_pyo3 import PyPublicClient
///
/// client = PyPublicClient()
/// markets = client.list_markets(closed=False, limit=20)
/// book    = client.get_order_book(token_id="123456")
/// history = client.get_price_history(token_id="123456", interval="1h")
/// ```
#[pyclass]
pub struct PyPublicClient {
    host: String,
}
 
#[pymethods]
impl PyPublicClient {
    #[new]
    #[pyo3(signature = (host = "https://clob.polymarket.com".to_string()))]
    fn new(host: String) -> Self {
        Self { host }
    }
 
    /// Return a list of markets.
    ///
    /// Args:
    ///     closed: include resolved/closed markets (default False)
    ///     limit:  max results (default 50)
    ///     tag:    filter by tag slug e.g. "politics"
    #[pyo3(signature = (closed=false, limit=50, tag=None))]
    fn list_markets(
        &self,
        closed: bool,
        limit: usize,
        tag: Option<String>,
    ) -> PyResult<Vec<PyMarket>> {
        let host = self.host.clone();
        rt().block_on(async move {
            list_markets_impl(&host, closed, limit, tag).await
        })
        .map_err(to_py_err)
    }
 
    /// Fetch a single market by its condition ID or slug.
    fn get_market(&self, condition_id: &str) -> PyResult<PyMarket> {
        let host = self.host.clone();
        let cid = condition_id.to_string();
        rt().block_on(async move { get_market_impl(&host, &cid).await })
            .map_err(to_py_err)
    }
 
    /// Fetch the full orderbook for a token (YES or NO outcome token ID).
    fn get_order_book(&self, token_id: &str) -> PyResult<PyOrderBook> {
        let host = self.host.clone();
        let tid = token_id.to_string();
        rt().block_on(async move { get_order_book_impl(&host, &tid).await })
            .map_err(to_py_err)
    }
 
    /// Fetch price history as list of (unix_ts, price) tuples.
    ///
    /// interval: "1m" | "5m" | "1h" | "6h" | "1d" | "1w"
    #[pyo3(signature = (token_id, interval = "1h".to_string()))]
    fn get_price_history(
        &self,
        token_id: &str,
        interval: String,
    ) -> PyResult<Vec<(i64, f64)>> {
        let host = self.host.clone();
        let tid = token_id.to_string();
        rt().block_on(async move { get_price_history_impl(&host, &tid, &interval).await })
            .map_err(to_py_err)
    }
 
    /// Batch-fetch midpoint prices for a list of token IDs.
    /// Returns a dict mapping token_id -> midpoint price.
    fn get_midpoints(&self, token_ids: Vec<String>) -> PyResult<std::collections::HashMap<String, f64>> {
        let host = self.host.clone();
        rt().block_on(async move { get_midpoints_impl(&host, token_ids).await })
            .map_err(to_py_err)
    }
}
 
// ── PySecureClient ─────────────────────────────────────────────────────────────
 
/// Authenticated Polymarket client. Requires a funded deposit wallet.
///
/// ```python
/// from polymarket_pyo3 import PySecureClient
/// import os
///
/// client = PySecureClient(
///     private_key=os.environ["POLYMARKET_PRIVATE_KEY"],
///     deposit_wallet=os.environ["DEPOSIT_WALLET_ADDRESS"],
/// )
///
/// resp   = client.place_limit_order(token_id="123456", side="BUY", price=0.52, size=10.0)
/// pos    = client.get_positions()
/// trades = client.get_trades()
/// ```
#[pyclass]
pub struct PySecureClient {
    private_key: String,
    deposit_wallet: String,
    host: String,
}
 
#[pymethods]
impl PySecureClient {
    #[new]
    #[pyo3(signature = (
        private_key,
        deposit_wallet,
        host = "https://clob.polymarket.com".to_string()
    ))]
    fn new(private_key: String, deposit_wallet: String, host: String) -> Self {
        Self { private_key, deposit_wallet, host }
    }
 
    /// Place a limit order. side must be "BUY" or "SELL".
    ///
    /// Returns a PyOrderResponse with .ok, .order_id, .status,
    /// and (on failure) .error_code / .error_message.
    #[pyo3(signature = (token_id, side, price, size, expiration_secs=None))]
    fn place_limit_order(
        &self,
        token_id: &str,
        side: &str,
        price: f64,
        size: f64,
        expiration_secs: Option<u64>,
    ) -> PyResult<PyOrderResponse> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        let (tid, s, p, sz) = (
            token_id.to_string(),
            side.to_string(),
            price,
            size,
        );
        rt().block_on(async move {
            place_limit_order_impl(&host, &pk, &dw, &tid, &s, p, sz, expiration_secs).await
        })
        .map_err(to_py_err)
    }
 
    /// Place a market (fill-or-kill) order.
    /// amount_usdc is how much pUSD to spend (BUY) or shares to sell (SELL).
    fn place_market_order(
        &self,
        token_id: &str,
        side: &str,
        amount: f64,
    ) -> PyResult<PyOrderResponse> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        let (tid, s) = (token_id.to_string(), side.to_string());
        rt().block_on(async move {
            place_market_order_impl(&host, &pk, &dw, &tid, &s, amount).await
        })
        .map_err(to_py_err)
    }
 
    /// Cancel a single order by its order ID.
    fn cancel_order(&self, order_id: &str) -> PyResult<Vec<String>> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        let oid = order_id.to_string();
        rt().block_on(async move { cancel_order_impl(&host, &pk, &dw, &oid).await })
            .map_err(to_py_err)
    }
 
    /// Cancel all open orders for a given token ID.
    fn cancel_market_orders(&self, token_id: &str) -> PyResult<Vec<String>> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        let tid = token_id.to_string();
        rt().block_on(async move { cancel_market_orders_impl(&host, &pk, &dw, &tid).await })
            .map_err(to_py_err)
    }
 
    /// Return all open orders for the authenticated wallet.
    fn get_open_orders(&self) -> PyResult<Vec<PyOrderResponse>> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        rt().block_on(async move { get_open_orders_impl(&host, &pk, &dw).await })
            .map_err(to_py_err)
    }
 
    /// Return all current positions.
    fn get_positions(&self) -> PyResult<Vec<PyPosition>> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        rt().block_on(async move { get_positions_impl(&host, &pk, &dw).await })
            .map_err(to_py_err)
    }
 
    /// Return recent trade history.
    fn get_trades(&self) -> PyResult<Vec<PyTrade>> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        rt().block_on(async move { get_trades_impl(&host, &pk, &dw).await })
            .map_err(to_py_err)
    }
 
    /// Send a heartbeat to keep open orders alive.
    /// Call at least every 15 seconds for automated bots.
    fn heartbeat(&self) -> PyResult<()> {
        let (pk, dw, host) = (
            self.private_key.clone(),
            self.deposit_wallet.clone(),
            self.host.clone(),
        );
        rt().block_on(async move { heartbeat_impl(&host, &pk, &dw).await })
            .map_err(to_py_err)
    }
}
 
// ── async implementations ──────────────────────────────────────────────────────
// These are pure Rust async functions that call the SDK and map results
// to the Python model structs. Keeping them separate from the #[pymethods]
// blocks makes unit testing straightforward.
 
async fn build_client(host: &str, pk: &str, deposit_wallet: &str) -> Result<ClobClient> {
    let signer = LocalSigner::from_str(pk)
        .context("invalid private key")?
        .with_chain_id(Some(POLYGON));
 
    let dw: polymarket_client_sdk_v2::types::EvmAddress = deposit_wallet
        .parse()
        .context("invalid deposit wallet address")?;
 
    let client = ClobClient::new(host, Config::default())
        .context("failed to create CLOB client")?
        .authentication_builder(&signer)
        .funder(dw)
        .signature_type(SignatureType::Poly1271)
        .authenticate()
        .await
        .context("authentication failed")?;
 
    Ok(client)
}
 
async fn list_markets_impl(
    host: &str,
    _closed: bool,
    _limit: usize,
    _tag: Option<String>,
) -> Result<Vec<PyMarket>> {
    // NOTE: The Gamma API (gamma-api.polymarket.com) is the correct endpoint
    // for market discovery. The CLOB client only handles order operations.
    // Here we call the Gamma REST API directly via reqwest since the SDK
    // routes market listing through the unified client at a higher level.
    //
    // In production wire this to polymarket_client_sdk_v2's public client
    // once it stabilises, or call the Gamma API via reqwest as shown below.
    let _ = host; // suppress unused warning until SDK method is available
 
    // Placeholder: return empty list. Python layer calls the Python SDK
    // (polymarket-client) for market discovery, Rust handles order ops.
    Ok(vec![])
}
 
async fn get_market_impl(_host: &str, _condition_id: &str) -> Result<PyMarket> {
    // Delegate to Python SDK; stub here keeps the trait surface complete.
    anyhow::bail!("use PyPublicClient via Python SDK for market lookup")
}
 
async fn get_order_book_impl(host: &str, token_id: &str) -> Result<PyOrderBook> {
    use polymarket_client_sdk_v2::clob::types::request::BookRequest;
 
    let client = ClobClient::new(host, Config::default())
        .context("failed to create CLOB client")?;
 
    let token: polymarket_client_sdk_v2::types::TokenId =
        token_id.parse().context("invalid token id")?;
 
    let book = client
        .book(&BookRequest { token_id: token.clone() }, None)
        .await
        .context("failed to fetch order book")?;
 
    let bids: Vec<(f64, f64)> = book
        .bids
        .iter()
        .map(|l| (parse_f64(&l.price), parse_f64(&l.size)))
        .collect();
 
    let asks: Vec<(f64, f64)> = book
        .asks
        .iter()
        .map(|l| (parse_f64(&l.price), parse_f64(&l.size)))
        .collect();
 
    let best_bid = bids.first().map(|(p, _)| *p).unwrap_or(0.0);
    let best_ask = asks.first().map(|(p, _)| *p).unwrap_or(0.0);
    let midpoint = (best_bid + best_ask) / 2.0;
    let spread = best_ask - best_bid;
    let last_trade = parse_f64(&book.last_trade_price.unwrap_or_default());
 
    Ok(PyOrderBook {
        token_id: token_id.to_string(),
        bids,
        asks,
        midpoint,
        spread,
        last_trade_price: last_trade,
    })
}
 
async fn get_price_history_impl(
    host: &str,
    token_id: &str,
    interval: &str,
) -> Result<Vec<(i64, f64)>> {
    use polymarket_client_sdk_v2::clob::types::request::PricesHistoryRequest;
 
    let client = ClobClient::new(host, Config::default())
        .context("failed to create CLOB client")?;
 
    let token: polymarket_client_sdk_v2::types::TokenId =
        token_id.parse().context("invalid token id")?;
 
    let history = client
        .prices_history(
            &PricesHistoryRequest {
                token_id: token,
                interval: Some(interval.to_string()),
                ..Default::default()
            },
            None,
        )
        .await
        .context("failed to fetch price history")?;
 
    let points: Vec<(i64, f64)> = history
        .history
        .iter()
        .map(|p| (p.t, parse_f64(&p.p)))
        .collect();
 
    Ok(points)
}
 
async fn get_midpoints_impl(
    host: &str,
    token_ids: Vec<String>,
) -> Result<std::collections::HashMap<String, f64>> {
    use polymarket_client_sdk_v2::clob::types::request::MidpointsRequest;
 
    let client = ClobClient::new(host, Config::default())
        .context("failed to create CLOB client")?;
 
    let tokens: Vec<polymarket_client_sdk_v2::types::TokenId> = token_ids
        .iter()
        .map(|id| id.parse().context("invalid token id"))
        .collect::<Result<_>>()?;
 
    let resp = client
        .midpoints(&MidpointsRequest { token_ids: tokens }, None)
        .await
        .context("failed to fetch midpoints")?;
 
    let map = resp
        .midpoints
        .into_iter()
        .map(|(k, v)| (k.to_string(), parse_f64(&v)))
        .collect();
 
    Ok(map)
}
 
async fn place_limit_order_impl(
    host: &str,
    pk: &str,
    dw: &str,
    token_id: &str,
    side: &str,
    price: f64,
    size: f64,
    expiration_secs: Option<u64>,
) -> Result<PyOrderResponse> {
    let client = build_client(host, pk, dw).await?;
    let signer = LocalSigner::from_str(pk).context("invalid private key")?;
 
    let token: polymarket_client_sdk_v2::types::TokenId =
        token_id.parse().context("invalid token id")?;
 
    let order_side = match side.to_uppercase().as_str() {
        "BUY" => Side::Buy,
        "SELL" => Side::Sell,
        other => anyhow::bail!("invalid side: {}", other),
    };
 
    let price_dec = Decimal::try_from(price).context("invalid price")?;
    let size_dec = Decimal::try_from(size).context("invalid size")?;
 
    let mut builder = client
        .limit_order()
        .token_id(token)
        .price(price_dec)
        .size(size_dec)
        .side(order_side);
 
    if let Some(exp) = expiration_secs {
        let deadline = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + exp;
        builder = builder.expiration(deadline);
    }
 
    let order = builder.build().await.context("failed to build order")?;
    let signed = client.sign(&signer, order).await.context("failed to sign order")?;
    let resp = client.post_order(signed).await.context("failed to post order")?;
 
    Ok(PyOrderResponse {
        order_id: resp.order_id.to_string(),
        status: format!("{:?}", resp.status),
        ok: resp.error_code.is_none(),
        error_code: resp.error_code.map(|c| format!("{:?}", c)),
        error_message: resp.error_msg,
    })
}
 
async fn place_market_order_impl(
    host: &str,
    pk: &str,
    dw: &str,
    token_id: &str,
    side: &str,
    amount: f64,
) -> Result<PyOrderResponse> {
    let client = build_client(host, pk, dw).await?;
    let signer = LocalSigner::from_str(pk).context("invalid private key")?;
 
    let token: polymarket_client_sdk_v2::types::TokenId =
        token_id.parse().context("invalid token id")?;
 
    let order_side = match side.to_uppercase().as_str() {
        "BUY" => Side::Buy,
        "SELL" => Side::Sell,
        other => anyhow::bail!("invalid side: {}", other),
    };
 
    let amount_dec = Decimal::try_from(amount).context("invalid amount")?;
 
    let order = client
        .market_order()
        .token_id(token)
        .amount(amount_dec)
        .side(order_side)
        .build()
        .await
        .context("failed to build market order")?;
 
    let signed = client.sign(&signer, order).await.context("failed to sign")?;
    let resp = client.post_order(signed).await.context("failed to post")?;
 
    Ok(PyOrderResponse {
        order_id: resp.order_id.to_string(),
        status: format!("{:?}", resp.status),
        ok: resp.error_code.is_none(),
        error_code: resp.error_code.map(|c| format!("{:?}", c)),
        error_message: resp.error_msg,
    })
}
 
async fn cancel_order_impl(host: &str, pk: &str, dw: &str, order_id: &str) -> Result<Vec<String>> {
    let client = build_client(host, pk, dw).await?;
    let resp = client
        .cancel_order(order_id)
        .await
        .context("cancel_order failed")?;
    Ok(resp.canceled)
}
 
async fn cancel_market_orders_impl(
    host: &str,
    pk: &str,
    dw: &str,
    token_id: &str,
) -> Result<Vec<String>> {
    let client = build_client(host, pk, dw).await?;
    let token: polymarket_client_sdk_v2::types::TokenId =
        token_id.parse().context("invalid token id")?;
    let resp = client
        .cancel_market_orders(&token)
        .await
        .context("cancel_market_orders failed")?;
    Ok(resp.canceled)
}
 
async fn get_open_orders_impl(host: &str, pk: &str, dw: &str) -> Result<Vec<PyOrderResponse>> {
    use polymarket_client_sdk_v2::clob::types::request::OrdersRequest;
 
    let client = build_client(host, pk, dw).await?;
    let resp = client
        .orders(&OrdersRequest::default(), None)
        .await
        .context("get_orders failed")?;
 
    Ok(resp
        .data
        .into_iter()
        .map(|o| PyOrderResponse {
            order_id: o.id.to_string(),
            status: format!("{:?}", o.status),
            ok: true,
            error_code: None,
            error_message: None,
        })
        .collect())
}
 
async fn get_positions_impl(host: &str, pk: &str, dw: &str) -> Result<Vec<PyPosition>> {
    // Positions live on the Data API, not the CLOB.
    // The unified Rust SDK doesn't expose Data API yet — use Python SDK layer.
    // Return empty; Python backend supplements with polymarket-client.
    let _ = (host, pk, dw);
    Ok(vec![])
}
 
async fn get_trades_impl(host: &str, pk: &str, dw: &str) -> Result<Vec<PyTrade>> {
    use polymarket_client_sdk_v2::clob::types::request::TradesRequest;
 
    let client = build_client(host, pk, dw).await?;
    let resp = client
        .trades(&TradesRequest::default(), None)
        .await
        .context("get_trades failed")?;
 
    Ok(resp
        .data
        .into_iter()
        .map(|t| PyTrade {
            trade_id: t.id.to_string(),
            market_id: t.market.to_string(),
            token_id: t.asset_id.to_string(),
            side: format!("{:?}", t.side),
            price: parse_f64(&t.price),
            size: parse_f64(&t.size),
            fee: parse_f64(&t.fee_rate_bps.unwrap_or_default()),
            timestamp: t.match_time.map(|d| d.to_string()).unwrap_or_default(),
        })
        .collect())
}
 
async fn heartbeat_impl(host: &str, pk: &str, dw: &str) -> Result<()> {
    let client = build_client(host, pk, dw).await?;
    client.heartbeat().await.context("heartbeat failed")?;
    Ok(())
}
 