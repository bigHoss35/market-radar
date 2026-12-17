use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;

use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, Timestamp, encode_fields, sha256_hex,
};
use market_radar_simulation::{
    ConfiguredPaperSimulation, PaperQuote, PaperSimulationReport, PaperStrategy, SimulatedSide,
    StrategyView, run_paper_simulation,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticStatePolicy {
    pub fingerprint: String,
    pub version: String,
    pub lookback_points: usize,
    pub bull_return_basis_points: i64,
    pub bear_return_basis_points: i64,
    pub downward_slide_steps: usize,
    pub high_volatility_basis_points: u64,
    pub volume_surge_multiple_basis_points: u64,
    pub thin_liquidity_spread_basis_points: u64,
    pub allowed_transitions: BTreeSet<(String, String)>,
}

impl SemanticStatePolicy {
    pub fn load(repo_root: &Path) -> Result<Self, DomainError> {
        let text = fs::read_to_string(repo_root.join("config/v2-market-states.conf"))?;
        let values = parse_exact_config(
            &text,
            &[
                "semantic_state_version",
                "lookback_points",
                "bull_return_basis_points",
                "bear_return_basis_points",
                "downward_slide_steps",
                "high_volatility_basis_points",
                "volume_surge_multiple_basis_points",
                "thin_liquidity_spread_basis_points",
                "allowed_transitions",
            ],
            "semantic-state",
        )?;
        let allowed_transitions =
            parse_allowed_transitions(required(&values, "allowed_transitions")?)?;
        let policy = Self {
            fingerprint: format!("sha256:{}", sha256_hex(text.as_bytes())),
            version: required(&values, "semantic_state_version")?.to_owned(),
            lookback_points: number(&values, "lookback_points")?,
            bull_return_basis_points: number(&values, "bull_return_basis_points")?,
            bear_return_basis_points: number(&values, "bear_return_basis_points")?,
            downward_slide_steps: number(&values, "downward_slide_steps")?,
            high_volatility_basis_points: number(&values, "high_volatility_basis_points")?,
            volume_surge_multiple_basis_points: number(
                &values,
                "volume_surge_multiple_basis_points",
            )?,
            thin_liquidity_spread_basis_points: number(
                &values,
                "thin_liquidity_spread_basis_points",
            )?,
            allowed_transitions,
        };
        if !(2..=100).contains(&policy.lookback_points)
            || policy.bull_return_basis_points <= 0
            || policy.bear_return_basis_points >= 0
            || !(2..=20).contains(&policy.downward_slide_steps)
            || policy.high_volatility_basis_points == 0
            || policy.high_volatility_basis_points > 2_000
            || policy.volume_surge_multiple_basis_points < 10_000
            || policy.volume_surge_multiple_basis_points > 100_000
            || policy.thin_liquidity_spread_basis_points == 0
            || policy.thin_liquidity_spread_basis_points > 2_000
            || policy.allowed_transitions.is_empty()
        {
            return Err(DomainError(
                "semantic-state thresholds exceed reviewed bounds".to_owned(),
            ));
        }
        Ok(policy)
    }
}

#[derive(Debug, Clone)]
pub struct IntradayPoint {
    pub price_event: CanonicalEvent,
    pub price_micros: u64,
    pub bid_micros: Option<u64>,
    pub ask_micros: Option<u64>,
    pub volume: Option<u64>,
    pub market_status: String,
    pub session_state: String,
    pub semantic_state: String,
    pub conditions: Vec<String>,
    pub reason: String,
    pub trend_basis_points: i64,
    pub volatility_basis_points: u64,
    pub spread_basis_points: Option<u64>,
    pub evidence_event_ids: Vec<String>,
    pub previous_semantic_state: Option<String>,
    pub candidate_semantic_state: String,
    pub transition_status: String,
}

#[derive(Default)]
struct ObservationBucket {
    price: Option<(CanonicalEvent, u64)>,
    bid_micros: Option<u64>,
    ask_micros: Option<u64>,
    volume: Option<u64>,
    status: Option<String>,
}

pub fn project_intraday_points(
    events: &[CanonicalEvent],
    entity: &str,
    policy: &SemanticStatePolicy,
) -> Vec<IntradayPoint> {
    let mut buckets = BTreeMap::<String, ObservationBucket>::new();
    for event in events.iter().filter(|event| event.subject_id == entity) {
        let Some(at) = event.occurred_at_utc.as_ref() else {
            continue;
        };
        let bucket = buckets.entry(at.as_str().to_owned()).or_default();
        match event.measure.as_str() {
            "last_price_usd" => {
                if let Some(value) = parse_money_micros(&event.value) {
                    bucket.price = Some((event.clone(), value));
                }
            }
            "bid_price_usd" => bucket.bid_micros = parse_money_micros(&event.value),
            "ask_price_usd" => bucket.ask_micros = parse_money_micros(&event.value),
            "volume_shares" => bucket.volume = event.value.parse().ok(),
            "market_status" => bucket.status = Some(event.value.clone()),
            _ => {}
        }
    }
    let raw = buckets
        .into_values()
        .filter_map(|bucket| {
            let (price_event, price_micros) = bucket.price?;
            Some((
                price_event,
                price_micros,
                bucket.bid_micros,
                bucket.ask_micros,
                bucket.volume,
                bucket.status.unwrap_or_else(|| "unknown".to_owned()),
            ))
        })
        .collect::<Vec<_>>();
    let mut result = Vec::with_capacity(raw.len());
    for index in 0..raw.len() {
        let (event, price, bid, ask, volume, status) = &raw[index];
        let start = index.saturating_sub(policy.lookback_points);
        let window = &raw[start..=index];
        let first_price = window[0].1;
        let trend_basis_points = signed_basis_points(*price, first_price);
        let returns = window
            .windows(2)
            .map(|pair| signed_basis_points(pair[1].1, pair[0].1).unsigned_abs())
            .collect::<Vec<_>>();
        let volatility_basis_points = if returns.is_empty() {
            0
        } else {
            returns.iter().sum::<u64>() / returns.len() as u64
        };
        let consecutive_declines = window
            .windows(2)
            .rev()
            .take_while(|pair| pair[1].1 < pair[0].1)
            .count();
        let spread_basis_points = bid.zip(*ask).and_then(|(bid, ask)| {
            (*price > 0).then_some(
                u64::try_from(u128::from(ask.saturating_sub(bid)) * 10_000 / u128::from(*price))
                    .ok()?,
            )
        });
        let prior_volumes = window
            .iter()
            .take(window.len().saturating_sub(1))
            .filter_map(|item| item.4)
            .collect::<Vec<_>>();
        let average_volume = if prior_volumes.is_empty() {
            0
        } else {
            prior_volumes.iter().sum::<u64>() / prior_volumes.len() as u64
        };
        let volume_surge = volume.is_some_and(|current| {
            average_volume > 0
                && u128::from(current) * 10_000
                    >= u128::from(average_volume)
                        * u128::from(policy.volume_surge_multiple_basis_points)
        });
        let thin_liquidity = spread_basis_points
            .is_some_and(|spread| spread >= policy.thin_liquidity_spread_basis_points);
        let mut conditions = Vec::new();
        if volatility_basis_points >= policy.high_volatility_basis_points {
            conditions.push("high-volatility".to_owned());
        }
        if volume_surge {
            conditions.push("abnormal-volume".to_owned());
        }
        if thin_liquidity {
            conditions.push("thin-liquidity".to_owned());
        }
        let candidate_state = if status == "halted" {
            "Trading halted"
        } else if consecutive_declines >= policy.downward_slide_steps {
            "Downward slide"
        } else if trend_basis_points >= policy.bull_return_basis_points {
            "Rising trend"
        } else if trend_basis_points <= policy.bear_return_basis_points {
            "Falling trend"
        } else if volatility_basis_points >= policy.high_volatility_basis_points {
            "Volatile range"
        } else {
            "Range-bound"
        };
        let candidate_reason = format!(
            "{} from {}-point return {} bps, mean absolute move {} bps, {} consecutive declines, and source status {}",
            candidate_state,
            window.len(),
            trend_basis_points,
            volatility_basis_points,
            consecutive_declines,
            status
        );
        let previous_semantic_state = result
            .last()
            .map(|point: &IntradayPoint| point.semantic_state.clone());
        let (semantic_state, transition_status, reason) = previous_semantic_state
            .as_ref()
            .map_or_else(
                || {
                    (
                        candidate_state.to_owned(),
                        "initial".to_owned(),
                        candidate_reason.clone(),
                    )
                },
                |previous| {
                    if previous == candidate_state {
                        (
                            candidate_state.to_owned(),
                            "self".to_owned(),
                            candidate_reason.clone(),
                        )
                    } else if policy.allowed_transitions.contains(&(
                        state_token(previous).to_owned(),
                        state_token(candidate_state).to_owned(),
                    )) {
                        (
                            candidate_state.to_owned(),
                            "valid".to_owned(),
                            candidate_reason.clone(),
                        )
                    } else {
                        conditions.push("transition-rejected".to_owned());
                        (
                            previous.clone(),
                            "rejected".to_owned(),
                            format!(
                                "Retained {previous}; the configured transition graph rejects candidate {candidate_state}. Candidate evidence: {candidate_reason}"
                            ),
                        )
                    }
                },
            );
        result.push(IntradayPoint {
            price_event: event.clone(),
            price_micros: *price,
            bid_micros: *bid,
            ask_micros: *ask,
            volume: *volume,
            market_status: status.clone(),
            session_state: session_state(event.occurred_at_utc.as_ref()),
            semantic_state,
            conditions,
            reason,
            trend_basis_points,
            volatility_basis_points,
            spread_basis_points,
            evidence_event_ids: window.iter().map(|item| item.0.event_id.clone()).collect(),
            previous_semantic_state,
            candidate_semantic_state: candidate_state.to_owned(),
            transition_status,
        });
    }
    result
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyLabConfig {
    pub fingerprint: String,
    pub version: String,
    pub lookback_points: usize,
    pub momentum_entry_basis_points: i64,
    pub mean_reversion_entry_basis_points: u64,
    pub take_profit_basis_points: u64,
    pub volatility_veto_basis_points: u64,
    pub quantity: u64,
}

impl StrategyLabConfig {
    pub fn load(repo_root: &Path) -> Result<Self, DomainError> {
        let text = fs::read_to_string(repo_root.join("config/v2-strategy-lab.conf"))?;
        let values = parse_exact_config(
            &text,
            &[
                "strategy_lab_version",
                "lookback_points",
                "momentum_entry_basis_points",
                "mean_reversion_entry_basis_points",
                "take_profit_basis_points",
                "volatility_veto_basis_points",
                "quantity",
            ],
            "strategy-lab",
        )?;
        let config = Self {
            fingerprint: format!("sha256:{}", sha256_hex(text.as_bytes())),
            version: required(&values, "strategy_lab_version")?.to_owned(),
            lookback_points: number(&values, "lookback_points")?,
            momentum_entry_basis_points: number(&values, "momentum_entry_basis_points")?,
            mean_reversion_entry_basis_points: number(
                &values,
                "mean_reversion_entry_basis_points",
            )?,
            take_profit_basis_points: number(&values, "take_profit_basis_points")?,
            volatility_veto_basis_points: number(&values, "volatility_veto_basis_points")?,
            quantity: number(&values, "quantity")?,
        };
        if !(2..=100).contains(&config.lookback_points)
            || config.momentum_entry_basis_points <= 0
            || config.mean_reversion_entry_basis_points == 0
            || config.take_profit_basis_points == 0
            || config.volatility_veto_basis_points == 0
            || config.quantity == 0
            || config.quantity > 10_000
        {
            return Err(DomainError(
                "strategy-lab thresholds exceed reviewed bounds".to_owned(),
            ));
        }
        Ok(config)
    }
}

#[derive(Debug)]
struct CoordinatedTeachingStrategy {
    config: StrategyLabConfig,
    history: BTreeMap<String, VecDeque<u64>>,
    entry_prices: BTreeMap<String, u64>,
    last_positions: BTreeMap<String, u64>,
}

impl PaperStrategy for CoordinatedTeachingStrategy {
    fn strategy_id(&self) -> &str {
        "coordinated-teaching-strategies"
    }

    fn strategy_fingerprint(&self) -> &str {
        &self.config.fingerprint
    }

    fn propose(&mut self, view: &StrategyView<'_>) -> Option<(SimulatedSide, u64, String)> {
        let listing = view.quote.listing_id.clone();
        let mid = view.quote.bid_micros.saturating_add(view.quote.ask_micros) / 2;
        let prior_position = self.last_positions.get(&listing).copied().unwrap_or(0);
        if prior_position == 0 && view.position_quantity > 0 {
            self.entry_prices.insert(listing.clone(), mid);
        }
        self.last_positions
            .insert(listing.clone(), view.position_quantity);
        let history = self.history.entry(listing.clone()).or_default();
        history.push_back(mid);
        while history.len() > self.config.lookback_points + 1 {
            history.pop_front();
        }
        if history.len() < self.config.lookback_points + 1 {
            return None;
        }
        let first = *history.front()?;
        let momentum = signed_basis_points(mid, first);
        let average = history.iter().copied().sum::<u64>() / history.len() as u64;
        let below_average = signed_basis_points(mid, average);
        let ordered_history = history.iter().copied().collect::<Vec<_>>();
        let volatility = ordered_history
            .windows(2)
            .map(|pair| signed_basis_points(pair[1], pair[0]).unsigned_abs())
            .max()
            .unwrap_or(0);
        if volatility >= self.config.volatility_veto_basis_points {
            return None;
        }
        if view.position_quantity == 0 {
            if momentum >= self.config.momentum_entry_basis_points {
                return Some((
                    SimulatedSide::Buy,
                    self.config.quantity,
                    format!(
                        "momentum proposed BUY at {momentum} bps; volatility-avoidance permitted it at {volatility} bps"
                    ),
                ));
            }
            if below_average
                <= -i64::try_from(self.config.mean_reversion_entry_basis_points).ok()?
            {
                return Some((
                    SimulatedSide::Buy,
                    self.config.quantity,
                    format!(
                        "mean-reversion proposed BUY at {below_average} bps versus its rolling mean; volatility-avoidance permitted it"
                    ),
                ));
            }
            return None;
        }
        let entry = self.entry_prices.get(&listing).copied().unwrap_or(mid);
        let since_entry = signed_basis_points(mid, entry);
        if since_entry >= i64::try_from(self.config.take_profit_basis_points).ok()? {
            return Some((
                SimulatedSide::Sell,
                view.position_quantity.min(self.config.quantity),
                format!("take-profit proposed SELL at {since_entry} bps from simulated entry"),
            ));
        }
        if momentum <= -self.config.momentum_entry_basis_points {
            return Some((
                SimulatedSide::Sell,
                view.position_quantity.min(self.config.quantity),
                format!("momentum reversal proposed SELL at {momentum} bps"),
            ));
        }
        None
    }
}

pub fn run_strategy_lab(
    events: &[CanonicalEvent],
    instruments: &BTreeMap<String, String>,
    repo_root: &Path,
    input_fingerprints: &Fingerprints,
) -> Result<PaperSimulationReport, DomainError> {
    let config = StrategyLabConfig::load(repo_root)?;
    let paper = ConfiguredPaperSimulation::parse(&fs::read_to_string(
        repo_root.join("config/v2-paper-simulation.conf"),
    )?)?;
    let mut buckets = BTreeMap::<(Timestamp, String), ObservationBucket>::new();
    for event in events {
        let Some(listing) = instruments.get(&event.subject_id) else {
            continue;
        };
        let bucket = buckets
            .entry((event.first_seen_at_utc.clone(), listing.clone()))
            .or_default();
        match event.measure.as_str() {
            "last_price_usd" => {
                if let Some(value) = parse_money_micros(&event.value) {
                    bucket.price = Some((event.clone(), value));
                }
            }
            "bid_price_usd" => bucket.bid_micros = parse_money_micros(&event.value),
            "ask_price_usd" => bucket.ask_micros = parse_money_micros(&event.value),
            _ => {}
        }
    }
    let mut latest = BTreeMap::<(String, String), ObservationBucket>::new();
    for ((_, listing), bucket) in buckets {
        if let Some((event, price)) = bucket.price {
            let source_time = event
                .occurred_at_utc
                .as_ref()
                .map_or_else(|| event.first_seen_at_utc.as_str(), Timestamp::as_str)
                .to_owned();
            let destination = latest.entry((source_time, listing)).or_default();
            destination.price = Some((event, price));
        }
    }
    for event in events {
        let Some(listing) = instruments.get(&event.subject_id) else {
            continue;
        };
        let source_time = event
            .occurred_at_utc
            .as_ref()
            .map_or_else(|| event.first_seen_at_utc.as_str(), Timestamp::as_str)
            .to_owned();
        let bucket = latest.entry((source_time, listing.clone())).or_default();
        match event.measure.as_str() {
            "bid_price_usd" => bucket.bid_micros = parse_money_micros(&event.value),
            "ask_price_usd" => bucket.ask_micros = parse_money_micros(&event.value),
            _ => {}
        }
    }
    let mut quotes = latest
        .into_iter()
        .filter_map(|((_, listing), bucket)| {
            let (event, price) = bucket.price?;
            Some(PaperQuote {
                listing_id: listing,
                known_at_utc: event.first_seen_at_utc,
                bid_micros: bucket.bid_micros.unwrap_or(price.saturating_sub(1)),
                ask_micros: bucket.ask_micros.unwrap_or(price.saturating_add(1)),
                source_event_id: event.event_id,
            })
        })
        .collect::<Vec<_>>();
    quotes.sort_by(|left, right| {
        (&left.known_at_utc, &left.listing_id).cmp(&(&right.known_at_utc, &right.listing_id))
    });
    let mut strategy = CoordinatedTeachingStrategy {
        config,
        history: BTreeMap::new(),
        entry_prices: BTreeMap::new(),
        last_positions: BTreeMap::new(),
    };
    run_paper_simulation(&quotes, &mut strategy, &paper.policy, input_fingerprints)
}

fn parse_exact_config(
    text: &str,
    expected: &[&str],
    label: &str,
) -> Result<BTreeMap<String, String>, DomainError> {
    let mut values = BTreeMap::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| DomainError(format!("{label} config line {} lacks '='", index + 1)))?;
        if !expected.contains(&key) {
            return Err(DomainError(format!("unknown {label} config key: {key}")));
        }
        if values.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(DomainError(format!("duplicate {label} config key: {key}")));
        }
    }
    if values.len() != expected.len() {
        return Err(DomainError(format!(
            "{label} config does not contain every required key"
        )));
    }
    Ok(values)
}

fn required<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, DomainError> {
    values
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| DomainError(format!("missing config value: {key}")))
}

fn number<T>(values: &BTreeMap<String, String>, key: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    required(values, key)?
        .parse::<T>()
        .map_err(|error| DomainError(format!("invalid config number {key}: {error}")))
}

fn parse_allowed_transitions(value: &str) -> Result<BTreeSet<(String, String)>, DomainError> {
    const STATES: [&str; 6] = [
        "range-bound",
        "rising-trend",
        "falling-trend",
        "downward-slide",
        "volatile-range",
        "trading-halted",
    ];
    let mut transitions = BTreeSet::new();
    for raw_transition in value.split(',') {
        let (from, to) = raw_transition.split_once('>').ok_or_else(|| {
            DomainError(format!(
                "semantic-state transition lacks '>': {raw_transition}"
            ))
        })?;
        if !STATES.contains(&from) || !STATES.contains(&to) {
            return Err(DomainError(format!(
                "semantic-state transition names an unknown state: {raw_transition}"
            )));
        }
        if from == to {
            return Err(DomainError(format!(
                "semantic-state self-transition must remain implicit: {raw_transition}"
            )));
        }
        if !transitions.insert((from.to_owned(), to.to_owned())) {
            return Err(DomainError(format!(
                "duplicate semantic-state transition: {raw_transition}"
            )));
        }
    }
    Ok(transitions)
}

fn state_token(value: &str) -> &str {
    match value {
        "Range-bound" => "range-bound",
        "Rising trend" => "rising-trend",
        "Falling trend" => "falling-trend",
        "Downward slide" => "downward-slide",
        "Volatile range" => "volatile-range",
        "Trading halted" => "trading-halted",
        _ => "unknown",
    }
}

fn parse_money_micros(value: &str) -> Option<u64> {
    let (units, fraction) = value.split_once('.').unwrap_or((value, ""));
    if fraction.len() > 6 || !units.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 6 {
        padded.push('0');
    }
    units
        .parse::<u64>()
        .ok()?
        .checked_mul(1_000_000)?
        .checked_add(padded.parse::<u64>().ok()?)
}

fn signed_basis_points(value: u64, reference: u64) -> i64 {
    if reference == 0 {
        return 0;
    }
    let result = (i128::from(value) - i128::from(reference)) * 10_000 / i128::from(reference);
    i64::try_from(result).unwrap_or(if result.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    })
}

fn session_state(timestamp: Option<&Timestamp>) -> String {
    let Some(value) = timestamp else {
        return "Unknown session".to_owned();
    };
    let time = &value.as_str()[11..19];
    if time < "14:30:00" {
        "Pre-market"
    } else if time < "15:30:00" {
        "Opening hour"
    } else if time < "17:00:00" {
        "Mid-morning"
    } else if time < "19:00:00" {
        "Midday"
    } else if time < "20:30:00" {
        "Afternoon"
    } else if time <= "21:00:00" {
        "Closing period"
    } else {
        "After-hours"
    }
    .to_owned()
}

pub fn fingerprints_with_market_tape(
    base: &Fingerprints,
    events: &[CanonicalEvent],
) -> Fingerprints {
    let mut result = base.clone();
    let event_ids = events
        .iter()
        .map(|event| event.event_id.as_str())
        .collect::<Vec<_>>();
    result.insert_sha256("event_tape", sha256_hex(&encode_fields(&event_ids)));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_parser_is_exact_and_bounded() {
        assert_eq!(parse_money_micros("12.34"), Some(12_340_000));
        assert_eq!(parse_money_micros("0.000001"), Some(1));
        assert_eq!(parse_money_micros("12.1234567"), None);
        assert_eq!(parse_money_micros("-1.00"), None);
    }

    #[test]
    fn basis_points_preserve_direction() {
        assert_eq!(signed_basis_points(101, 100), 100);
        assert_eq!(signed_basis_points(99, 100), -100);
    }

    #[test]
    fn semantic_transition_graph_is_strict_and_directed() {
        let graph =
            parse_allowed_transitions("range-bound>rising-trend,rising-trend>trading-halted")
                .unwrap();
        assert!(graph.contains(&("range-bound".to_owned(), "rising-trend".to_owned())));
        assert!(!graph.contains(&("rising-trend".to_owned(), "range-bound".to_owned())));
        assert!(parse_allowed_transitions("range-bound>unknown").is_err());
        assert!(parse_allowed_transitions("range-bound>range-bound").is_err());
        assert!(
            parse_allowed_transitions("range-bound>rising-trend,range-bound>rising-trend").is_err()
        );
    }
}
