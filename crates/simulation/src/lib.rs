//! Deterministic knowledge-time simulation over the canonical event tape.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, Timestamp, encode_fields, json_escape, sha256_hex,
};
use market_radar_replay::{StateMachine, replay_parallel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulationScenario {
    pub name: String,
    pub seed: u64,
    pub knowledge_cutoff_utc: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulationResult {
    pub scenario_id: String,
    pub scenario_name: String,
    pub seed: u64,
    pub knowledge_cutoff_utc: Timestamp,
    pub released_event_count: usize,
    pub closing_state_fingerprint: String,
    pub result_fingerprint: String,
}

impl SimulationResult {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"scenario_id\":\"{}\",\"scenario_name\":\"{}\",\"seed\":{},",
                "\"clock\":\"knowledge-time\",\"knowledge_cutoff_utc\":\"{}\",",
                "\"released_event_count\":{},\"closing_state_fingerprint\":\"{}\",",
                "\"result_fingerprint\":\"{}\",\"orders_created\":0}}"
            ),
            self.scenario_id,
            json_escape(&self.scenario_name),
            self.seed,
            self.knowledge_cutoff_utc,
            self.released_event_count,
            self.closing_state_fingerprint,
            self.result_fingerprint
        )
    }
}

pub fn simulate_parallel(
    events: &[CanonicalEvent],
    machine: &StateMachine,
    fingerprints: &Fingerprints,
    scenarios: Vec<SimulationScenario>,
    max_workers: usize,
) -> Result<Vec<SimulationResult>, DomainError> {
    if max_workers == 0 || max_workers > 32 {
        return Err(DomainError(
            "simulation worker count exceeds reviewed bounds".to_owned(),
        ));
    }
    let scenarios = Arc::new(scenarios);
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(scenarios.len()));
    let workers = max_workers.min(scenarios.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(scenario) = scenarios.get(index) else {
                        break;
                    };
                    let result = simulate(events, machine, fingerprints, scenario);
                    results
                        .lock()
                        .expect("simulation result mutex poisoned")
                        .push(result);
                }
            });
        }
    });
    let mut results = results
        .into_inner()
        .map_err(|_| DomainError("simulation result mutex was poisoned".to_owned()))?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    results.sort_by(|left, right| left.scenario_id.cmp(&right.scenario_id));
    Ok(results)
}

fn simulate(
    events: &[CanonicalEvent],
    machine: &StateMachine,
    fingerprints: &Fingerprints,
    scenario: &SimulationScenario,
) -> Result<SimulationResult, DomainError> {
    let scenario_id = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            &scenario.name,
            &scenario.seed.to_string(),
            scenario.knowledge_cutoff_utc.as_str(),
            &machine.fingerprint,
        ]))
    );
    let replay = replay_parallel(
        events,
        machine,
        fingerprints,
        &scenario.knowledge_cutoff_utc,
        1,
    )?;
    let released_event_count = events
        .iter()
        .filter(|event| event.first_seen_at_utc <= scenario.knowledge_cutoff_utc)
        .count();
    let result_fingerprint = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            &scenario_id,
            &released_event_count.to_string(),
            &replay.closing_fingerprint,
        ]))
    );
    Ok(SimulationResult {
        scenario_id,
        scenario_name: scenario.name.clone(),
        seed: scenario.seed,
        knowledge_cutoff_utc: scenario.knowledge_cutoff_utc.clone(),
        released_event_count,
        closing_state_fingerprint: replay.closing_fingerprint,
        result_fingerprint,
    })
}

/// One million micros represent one unit of account currency. Integer money
/// keeps simulation results deterministic across platforms.
pub const MONEY_MICROS_PER_UNIT: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimulatedSide {
    Buy,
    Sell,
}

impl SimulatedSide {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperQuote {
    pub listing_id: String,
    pub known_at_utc: Timestamp,
    pub bid_micros: u64,
    pub ask_micros: u64,
    pub source_event_id: String,
}

impl PaperQuote {
    fn validate(&self) -> Result<(), DomainError> {
        if self.listing_id.is_empty() || self.source_event_id.is_empty() {
            return Err(DomainError(
                "paper quote requires listing and source event identifiers".to_owned(),
            ));
        }
        if self.bid_micros == 0 || self.ask_micros == 0 || self.ask_micros < self.bid_micros {
            return Err(DomainError(
                "paper quote requires positive, non-crossed bid and ask prices".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedPaperAction {
    pub action_id: String,
    pub listing_id: String,
    pub known_at_utc: Timestamp,
    pub side: SimulatedSide,
    pub quantity: u64,
    pub strategy_id: String,
    pub rationale: String,
    pub source_event_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperRiskDecision {
    pub action_id: String,
    pub accepted: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulatedFill {
    pub fill_id: String,
    pub action_id: String,
    pub listing_id: String,
    pub known_at_utc: Timestamp,
    pub side: SimulatedSide,
    pub quantity: u64,
    pub price_micros: u64,
    pub notional_micros: u64,
    pub transaction_cost_micros: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyView<'a> {
    pub quote: &'a PaperQuote,
    pub cash_micros: u64,
    pub position_quantity: u64,
}

/// Strategies can only propose local simulation actions. This interface has no
/// broker, credential, socket, or external-order capability.
pub trait PaperStrategy {
    fn strategy_id(&self) -> &str;
    fn strategy_fingerprint(&self) -> &str;
    fn propose(&mut self, view: &StrategyView<'_>) -> Option<(SimulatedSide, u64, String)>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceThresholdStrategy {
    strategy_id: String,
    strategy_fingerprint: String,
    listing_id: String,
    buy_at_or_below_micros: u64,
    sell_at_or_above_micros: u64,
    quantity: u64,
}

impl PaperStrategy for PriceThresholdStrategy {
    fn strategy_id(&self) -> &str {
        &self.strategy_id
    }

    fn strategy_fingerprint(&self) -> &str {
        &self.strategy_fingerprint
    }

    fn propose(&mut self, view: &StrategyView<'_>) -> Option<(SimulatedSide, u64, String)> {
        if view.quote.listing_id != self.listing_id {
            return None;
        }
        if view.position_quantity == 0 && view.quote.ask_micros <= self.buy_at_or_below_micros {
            return Some((
                SimulatedSide::Buy,
                self.quantity,
                "configured ask threshold reached".to_owned(),
            ));
        }
        if view.position_quantity > 0 && view.quote.bid_micros >= self.sell_at_or_above_micros {
            return Some((
                SimulatedSide::Sell,
                view.position_quantity.min(self.quantity),
                "configured bid threshold reached".to_owned(),
            ));
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperSimulationPolicy {
    pub policy_fingerprint: String,
    pub account_currency: String,
    pub starting_cash_micros: u64,
    pub max_order_notional_micros: u64,
    pub max_position_quantity: u64,
    pub transaction_cost_bps: u32,
    pub max_actions: usize,
    pub liquidate_at_end: bool,
}

impl PaperSimulationPolicy {
    fn validate(&self) -> Result<(), DomainError> {
        if !is_sha256(&self.policy_fingerprint) {
            return Err(DomainError(
                "paper policy requires a lowercase SHA-256 fingerprint".to_owned(),
            ));
        }
        if self.account_currency.len() != 3
            || !self
                .account_currency
                .bytes()
                .all(|byte| byte.is_ascii_uppercase())
        {
            return Err(DomainError(
                "paper account currency must be a three-letter uppercase code".to_owned(),
            ));
        }
        if self.starting_cash_micros == 0
            || self.max_order_notional_micros == 0
            || self.max_position_quantity == 0
            || self.max_actions == 0
        {
            return Err(DomainError(
                "paper simulation caps and starting cash must be positive".to_owned(),
            ));
        }
        if self.transaction_cost_bps > 1_000 || self.max_actions > 100_000 {
            return Err(DomainError(
                "paper simulation cost or action cap exceeds reviewed bounds".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredPaperSimulation {
    pub config_fingerprint: String,
    pub strategy: PriceThresholdStrategy,
    pub policy: PaperSimulationPolicy,
}

impl ConfiguredPaperSimulation {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut values = BTreeMap::<String, String>::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "paper simulation config line {} lacks '='",
                    index + 1
                ))
            })?;
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate paper simulation config key: {key}"
                )));
            }
        }

        let allowed = [
            "config_version",
            "strategy_version",
            "strategy_kind",
            "listing_id",
            "account_currency",
            "starting_cash_micros",
            "buy_at_or_below_micros",
            "sell_at_or_above_micros",
            "quantity",
            "max_order_notional_micros",
            "max_position_quantity",
            "transaction_cost_bps",
            "max_actions",
            "liquidate_at_end",
            "allow_margin",
            "allow_shorting",
            "allow_options",
            "broker_routing",
        ];
        if let Some(unknown) = values.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(DomainError(format!(
                "unknown paper simulation config key: {unknown}"
            )));
        }
        for safety_key in [
            "allow_margin",
            "allow_shorting",
            "allow_options",
            "broker_routing",
        ] {
            if required(&values, safety_key)? != "false" {
                return Err(DomainError(format!(
                    "paper simulation safety setting {safety_key} must remain false"
                )));
            }
        }
        if required(&values, "strategy_kind")? != "price-threshold" {
            return Err(DomainError(
                "only the reviewed price-threshold teaching strategy is supported".to_owned(),
            ));
        }
        let liquidate_at_end = parse_bool(required(&values, "liquidate_at_end")?)?;
        let config_fingerprint = format!("sha256:{}", sha256_hex(text.as_bytes()));
        let strategy_fields = encode_fields(&[
            required(&values, "strategy_version")?,
            required(&values, "strategy_kind")?,
            required(&values, "listing_id")?,
            required(&values, "buy_at_or_below_micros")?,
            required(&values, "sell_at_or_above_micros")?,
            required(&values, "quantity")?,
        ]);
        let policy_fields = encode_fields(&[
            required(&values, "config_version")?,
            required(&values, "account_currency")?,
            required(&values, "starting_cash_micros")?,
            required(&values, "max_order_notional_micros")?,
            required(&values, "max_position_quantity")?,
            required(&values, "transaction_cost_bps")?,
            required(&values, "max_actions")?,
            required(&values, "liquidate_at_end")?,
            "allow_margin=false",
            "allow_shorting=false",
            "allow_options=false",
            "broker_routing=false",
        ]);
        let strategy = PriceThresholdStrategy {
            strategy_id: format!("price-threshold:{}", required(&values, "strategy_version")?),
            strategy_fingerprint: format!("sha256:{}", sha256_hex(&strategy_fields)),
            listing_id: required(&values, "listing_id")?.to_owned(),
            buy_at_or_below_micros: parse_config_number(&values, "buy_at_or_below_micros")?,
            sell_at_or_above_micros: parse_config_number(&values, "sell_at_or_above_micros")?,
            quantity: parse_config_number(&values, "quantity")?,
        };
        if strategy.listing_id.is_empty()
            || strategy.buy_at_or_below_micros == 0
            || strategy.sell_at_or_above_micros == 0
            || strategy.quantity == 0
        {
            return Err(DomainError(
                "paper strategy listing, thresholds, and quantity must be positive".to_owned(),
            ));
        }
        let policy = PaperSimulationPolicy {
            policy_fingerprint: format!("sha256:{}", sha256_hex(&policy_fields)),
            account_currency: required(&values, "account_currency")?.to_owned(),
            starting_cash_micros: parse_config_number(&values, "starting_cash_micros")?,
            max_order_notional_micros: parse_config_number(&values, "max_order_notional_micros")?,
            max_position_quantity: parse_config_number(&values, "max_position_quantity")?,
            transaction_cost_bps: parse_config_number(&values, "transaction_cost_bps")?,
            max_actions: parse_config_number(&values, "max_actions")?,
            liquidate_at_end,
        };
        policy.validate()?;
        Ok(Self {
            config_fingerprint,
            strategy,
            policy,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperSimulationReport {
    pub report_fingerprint: String,
    pub strategy_fingerprint: String,
    pub policy_fingerprint: String,
    pub input_fingerprints: Fingerprints,
    pub account_currency: String,
    pub starting_cash_micros: u64,
    pub ending_cash_micros: u64,
    pub ending_net_liquidation_micros: u64,
    pub net_profit_loss_micros: i64,
    pub return_basis_points: i64,
    pub maximum_drawdown_basis_points: u64,
    pub benchmark_profit_loss_micros: i64,
    pub actions: Vec<ProposedPaperAction>,
    pub risk_decisions: Vec<PaperRiskDecision>,
    pub fills: Vec<SimulatedFill>,
    pub ending_positions: BTreeMap<String, u64>,
}

impl PaperSimulationReport {
    #[must_use]
    pub fn accepted_action_count(&self) -> usize {
        self.risk_decisions
            .iter()
            .filter(|decision| decision.accepted)
            .count()
    }

    #[must_use]
    pub fn rejected_action_count(&self) -> usize {
        self.risk_decisions
            .iter()
            .filter(|decision| !decision.accepted)
            .count()
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"mode\":\"local-paper-simulation\",\"broker_routing\":false,",
                "\"account_currency\":\"{}\",\"starting_cash_micros\":{},",
                "\"ending_cash_micros\":{},\"ending_net_liquidation_micros\":{},",
                "\"net_profit_loss_micros\":{},\"return_basis_points\":{},",
                "\"maximum_drawdown_basis_points\":{},",
                "\"benchmark_profit_loss_micros\":{},\"accepted_actions\":{},",
                "\"rejected_actions\":{},\"fill_count\":{},",
                "\"strategy_fingerprint\":\"{}\",\"policy_fingerprint\":\"{}\",",
                "\"report_fingerprint\":\"{}\"}}"
            ),
            self.account_currency,
            self.starting_cash_micros,
            self.ending_cash_micros,
            self.ending_net_liquidation_micros,
            self.net_profit_loss_micros,
            self.return_basis_points,
            self.maximum_drawdown_basis_points,
            self.benchmark_profit_loss_micros,
            self.accepted_action_count(),
            self.rejected_action_count(),
            self.fills.len(),
            self.strategy_fingerprint,
            self.policy_fingerprint,
            self.report_fingerprint
        )
    }
}

pub fn run_configured_paper_simulation(
    quotes: &[PaperQuote],
    configuration: &ConfiguredPaperSimulation,
    input_fingerprints: &Fingerprints,
) -> Result<PaperSimulationReport, DomainError> {
    let mut strategy = configuration.strategy.clone();
    run_paper_simulation(
        quotes,
        &mut strategy,
        &configuration.policy,
        input_fingerprints,
    )
}

pub fn run_paper_simulation<S: PaperStrategy>(
    quotes: &[PaperQuote],
    strategy: &mut S,
    policy: &PaperSimulationPolicy,
    input_fingerprints: &Fingerprints,
) -> Result<PaperSimulationReport, DomainError> {
    policy.validate()?;
    if !is_sha256(strategy.strategy_fingerprint()) {
        return Err(DomainError(
            "paper strategy requires a lowercase SHA-256 fingerprint".to_owned(),
        ));
    }
    if !input_fingerprints.contains_required(&[
        "schema",
        "ontology",
        "shapes",
        "configuration",
        "code",
        "event_tape",
    ]) {
        return Err(DomainError(
            "paper simulation requires schema, ontology, shapes, configuration, code, and event-tape fingerprints"
                .to_owned(),
        ));
    }
    if quotes.is_empty() {
        return Err(DomainError(
            "paper simulation requires at least one quote".to_owned(),
        ));
    }
    for (index, quote) in quotes.iter().enumerate() {
        quote.validate()?;
        if index > 0 && quote.known_at_utc < quotes[index - 1].known_at_utc {
            return Err(DomainError(
                "paper quotes must be ordered by knowledge time".to_owned(),
            ));
        }
    }

    let mut cash_micros = policy.starting_cash_micros;
    let mut positions = BTreeMap::<String, u64>::new();
    let mut latest_bids = BTreeMap::<String, u64>::new();
    let mut actions = Vec::<ProposedPaperAction>::new();
    let mut decisions = Vec::<PaperRiskDecision>::new();
    let mut fills = Vec::<SimulatedFill>::new();
    let mut peak_value = policy.starting_cash_micros;
    let mut maximum_drawdown_basis_points = 0_u64;

    for quote in quotes {
        latest_bids.insert(quote.listing_id.clone(), quote.bid_micros);
        let position_quantity = positions.get(&quote.listing_id).copied().unwrap_or(0);
        let view = StrategyView {
            quote,
            cash_micros,
            position_quantity,
        };
        if let Some((side, quantity, rationale)) = strategy.propose(&view) {
            let action = create_action(
                strategy.strategy_id(),
                quote,
                side,
                quantity,
                rationale,
                actions.len(),
            );
            let (decision, maybe_fill) = evaluate_and_fill(
                &action,
                quote,
                policy,
                cash_micros,
                &positions,
                actions.len(),
            )?;
            if let Some(fill) = maybe_fill {
                apply_fill(&fill, &mut cash_micros, &mut positions)?;
                fills.push(fill);
            }
            actions.push(action);
            decisions.push(decision);
        }
        update_drawdown(
            cash_micros,
            &positions,
            &latest_bids,
            &mut peak_value,
            &mut maximum_drawdown_basis_points,
        )?;
    }

    if policy.liquidate_at_end {
        let ending_time = quotes
            .last()
            .map(|quote| quote.known_at_utc.clone())
            .ok_or_else(|| DomainError("paper simulation lost its final quote".to_owned()))?;
        let open_positions = positions.clone();
        for (listing_id, quantity) in open_positions {
            if quantity == 0 {
                continue;
            }
            let bid_micros = latest_bids.get(&listing_id).copied().ok_or_else(|| {
                DomainError(format!(
                    "cannot liquidate {listing_id} without a known bid price"
                ))
            })?;
            let quote = PaperQuote {
                listing_id: listing_id.clone(),
                known_at_utc: ending_time.clone(),
                bid_micros,
                ask_micros: bid_micros,
                source_event_id: "end-of-day-liquidation".to_owned(),
            };
            let action = create_action(
                "end-of-day-liquidation-policy",
                &quote,
                SimulatedSide::Sell,
                quantity,
                "configured end-of-day liquidation".to_owned(),
                actions.len(),
            );
            let (decision, maybe_fill) = evaluate_and_fill(
                &action,
                &quote,
                policy,
                cash_micros,
                &positions,
                actions.len(),
            )?;
            if let Some(fill) = maybe_fill {
                apply_fill(&fill, &mut cash_micros, &mut positions)?;
                fills.push(fill);
            }
            actions.push(action);
            decisions.push(decision);
        }
    }

    let ending_net_liquidation_micros = marked_value(cash_micros, &positions, &latest_bids)?;
    let net_profit_loss_micros =
        signed_difference(ending_net_liquidation_micros, policy.starting_cash_micros)?;
    let return_basis_points = i64::try_from(
        i128::from(net_profit_loss_micros) * 10_000 / i128::from(policy.starting_cash_micros),
    )
    .map_err(|error| DomainError(format!("paper return exceeds supported bounds: {error}")))?;
    let report_fingerprint = report_fingerprint(
        strategy.strategy_fingerprint(),
        policy,
        input_fingerprints,
        &actions,
        &decisions,
        &fills,
        ending_net_liquidation_micros,
    );
    Ok(PaperSimulationReport {
        report_fingerprint,
        strategy_fingerprint: strategy.strategy_fingerprint().to_owned(),
        policy_fingerprint: policy.policy_fingerprint.clone(),
        input_fingerprints: input_fingerprints.clone(),
        account_currency: policy.account_currency.clone(),
        starting_cash_micros: policy.starting_cash_micros,
        ending_cash_micros: cash_micros,
        ending_net_liquidation_micros,
        net_profit_loss_micros,
        return_basis_points,
        maximum_drawdown_basis_points,
        benchmark_profit_loss_micros: 0,
        actions,
        risk_decisions: decisions,
        fills,
        ending_positions: positions,
    })
}

fn create_action(
    strategy_id: &str,
    quote: &PaperQuote,
    side: SimulatedSide,
    quantity: u64,
    rationale: String,
    sequence: usize,
) -> ProposedPaperAction {
    let action_id = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            strategy_id,
            &quote.listing_id,
            quote.known_at_utc.as_str(),
            side.token(),
            &quantity.to_string(),
            &quote.source_event_id,
            &sequence.to_string(),
        ]))
    );
    ProposedPaperAction {
        action_id,
        listing_id: quote.listing_id.clone(),
        known_at_utc: quote.known_at_utc.clone(),
        side,
        quantity,
        strategy_id: strategy_id.to_owned(),
        rationale,
        source_event_id: quote.source_event_id.clone(),
    }
}

fn evaluate_and_fill(
    action: &ProposedPaperAction,
    quote: &PaperQuote,
    policy: &PaperSimulationPolicy,
    cash_micros: u64,
    positions: &BTreeMap<String, u64>,
    prior_action_count: usize,
) -> Result<(PaperRiskDecision, Option<SimulatedFill>), DomainError> {
    let reject = |reason: &str| {
        (
            PaperRiskDecision {
                action_id: action.action_id.clone(),
                accepted: false,
                reason: reason.to_owned(),
            },
            None,
        )
    };
    if action.quantity == 0 {
        return Ok(reject("zero quantity is not permitted"));
    }
    if prior_action_count >= policy.max_actions {
        return Ok(reject("configured simulation action cap reached"));
    }
    let price_micros = match action.side {
        SimulatedSide::Buy => quote.ask_micros,
        SimulatedSide::Sell => quote.bid_micros,
    };
    let notional_micros = price_micros
        .checked_mul(action.quantity)
        .ok_or_else(|| DomainError("simulated order notional overflow".to_owned()))?;
    if notional_micros > policy.max_order_notional_micros {
        return Ok(reject("configured order-notional cap exceeded"));
    }
    let transaction_cost_micros = transaction_cost(notional_micros, policy.transaction_cost_bps)?;
    let existing_position = positions.get(&action.listing_id).copied().unwrap_or(0);
    match action.side {
        SimulatedSide::Buy => {
            let resulting_position = existing_position
                .checked_add(action.quantity)
                .ok_or_else(|| DomainError("simulated position overflow".to_owned()))?;
            if resulting_position > policy.max_position_quantity {
                return Ok(reject("configured position-quantity cap exceeded"));
            }
            let required_cash = notional_micros
                .checked_add(transaction_cost_micros)
                .ok_or_else(|| DomainError("simulated purchase cost overflow".to_owned()))?;
            if required_cash > cash_micros {
                return Ok(reject("insufficient fictional cash; margin is disabled"));
            }
        }
        SimulatedSide::Sell => {
            if action.quantity > existing_position {
                return Ok(reject(
                    "sale exceeds the fictional long position; shorting is disabled",
                ));
            }
            if transaction_cost_micros > notional_micros {
                return Ok(reject("transaction cost exceeds simulated sale proceeds"));
            }
        }
    }
    let fill_id = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            &action.action_id,
            &price_micros.to_string(),
            &notional_micros.to_string(),
            &transaction_cost_micros.to_string(),
        ]))
    );
    Ok((
        PaperRiskDecision {
            action_id: action.action_id.clone(),
            accepted: true,
            reason: "accepted by cash-only, long-only simulation risk policy".to_owned(),
        },
        Some(SimulatedFill {
            fill_id,
            action_id: action.action_id.clone(),
            listing_id: action.listing_id.clone(),
            known_at_utc: action.known_at_utc.clone(),
            side: action.side,
            quantity: action.quantity,
            price_micros,
            notional_micros,
            transaction_cost_micros,
        }),
    ))
}

fn apply_fill(
    fill: &SimulatedFill,
    cash_micros: &mut u64,
    positions: &mut BTreeMap<String, u64>,
) -> Result<(), DomainError> {
    let position = positions.entry(fill.listing_id.clone()).or_default();
    match fill.side {
        SimulatedSide::Buy => {
            let debit = fill
                .notional_micros
                .checked_add(fill.transaction_cost_micros)
                .ok_or_else(|| DomainError("simulated debit overflow".to_owned()))?;
            *cash_micros = cash_micros
                .checked_sub(debit)
                .ok_or_else(|| DomainError("simulated cash would become negative".to_owned()))?;
            *position = position
                .checked_add(fill.quantity)
                .ok_or_else(|| DomainError("simulated position overflow".to_owned()))?;
        }
        SimulatedSide::Sell => {
            let credit = fill
                .notional_micros
                .checked_sub(fill.transaction_cost_micros)
                .ok_or_else(|| DomainError("simulated sale credit underflow".to_owned()))?;
            *cash_micros = cash_micros
                .checked_add(credit)
                .ok_or_else(|| DomainError("simulated cash overflow".to_owned()))?;
            *position = position
                .checked_sub(fill.quantity)
                .ok_or_else(|| DomainError("simulated position would become short".to_owned()))?;
        }
    }
    Ok(())
}

fn transaction_cost(notional_micros: u64, basis_points: u32) -> Result<u64, DomainError> {
    let numerator = u128::from(notional_micros)
        .checked_mul(u128::from(basis_points))
        .ok_or_else(|| DomainError("simulated transaction cost overflow".to_owned()))?;
    u64::try_from(numerator.div_ceil(10_000))
        .map_err(|error| DomainError(format!("simulated transaction cost is too large: {error}")))
}

fn marked_value(
    cash_micros: u64,
    positions: &BTreeMap<String, u64>,
    latest_bids: &BTreeMap<String, u64>,
) -> Result<u64, DomainError> {
    let mut value = cash_micros;
    for (listing_id, quantity) in positions {
        let price = latest_bids.get(listing_id).copied().ok_or_else(|| {
            DomainError(format!(
                "cannot mark fictional position {listing_id} without a bid"
            ))
        })?;
        let position_value = price
            .checked_mul(*quantity)
            .ok_or_else(|| DomainError("simulated position value overflow".to_owned()))?;
        value = value
            .checked_add(position_value)
            .ok_or_else(|| DomainError("simulated portfolio value overflow".to_owned()))?;
    }
    Ok(value)
}

fn update_drawdown(
    cash_micros: u64,
    positions: &BTreeMap<String, u64>,
    latest_bids: &BTreeMap<String, u64>,
    peak_value: &mut u64,
    maximum_drawdown_basis_points: &mut u64,
) -> Result<(), DomainError> {
    let value = marked_value(cash_micros, positions, latest_bids)?;
    *peak_value = (*peak_value).max(value);
    if *peak_value > 0 {
        let drawdown = u128::from(*peak_value - value) * 10_000 / u128::from(*peak_value);
        *maximum_drawdown_basis_points = (*maximum_drawdown_basis_points).max(
            u64::try_from(drawdown)
                .map_err(|error| DomainError(format!("drawdown is too large: {error}")))?,
        );
    }
    Ok(())
}

fn signed_difference(left: u64, right: u64) -> Result<i64, DomainError> {
    let difference = i128::from(left) - i128::from(right);
    i64::try_from(difference).map_err(|error| {
        DomainError(format!(
            "paper profit/loss exceeds supported bounds: {error}"
        ))
    })
}

fn report_fingerprint(
    strategy_fingerprint: &str,
    policy: &PaperSimulationPolicy,
    input_fingerprints: &Fingerprints,
    actions: &[ProposedPaperAction],
    decisions: &[PaperRiskDecision],
    fills: &[SimulatedFill],
    ending_value: u64,
) -> String {
    let action_ids = actions
        .iter()
        .map(|action| action.action_id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let decision_values = decisions
        .iter()
        .map(|decision| {
            format!(
                "{}:{}:{}",
                decision.action_id, decision.accepted, decision.reason
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let fill_ids = fills
        .iter()
        .map(|fill| fill.fill_id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let input_bytes = input_fingerprints.canonical_bytes();
    format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            strategy_fingerprint,
            &policy.policy_fingerprint,
            &hex_bytes(&input_bytes),
            &action_ids,
            &decision_values,
            &fill_ids,
            &ending_value.to_string(),
        ]))
    )
}

fn required<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, DomainError> {
    values
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| DomainError(format!("missing paper simulation config value: {key}")))
}

fn parse_config_number<T>(values: &BTreeMap<String, String>, key: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    required(values, key)?.parse::<T>().map_err(|error| {
        DomainError(format!(
            "invalid paper simulation numeric value {key}: {error}"
        ))
    })
}

fn parse_bool(value: &str) -> Result<bool, DomainError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(DomainError(format!(
            "paper simulation boolean must be true or false: {value}"
        ))),
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 71
        && value.starts_with("sha256:")
        && value[7..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    result
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use market_radar_domain::{EventDraft, ObservationKind};

    use super::*;

    #[test]
    fn empty_tape_simulation_is_deterministic_and_creates_no_orders() {
        let machine = StateMachine {
            fingerprint: format!("sha256:{}", sha256_hex(b"machine")),
            mappings: BTreeMap::new(),
        };
        let scenario = SimulationScenario {
            name: "fictional-baseline".to_owned(),
            seed: 42,
            knowledge_cutoff_utc: Timestamp::parse("2026-12-16T16:00:00Z").unwrap(),
        };
        let first = simulate_parallel(
            &[],
            &machine,
            &Fingerprints::default(),
            vec![scenario.clone()],
            2,
        )
        .unwrap();
        let second =
            simulate_parallel(&[], &machine, &Fingerprints::default(), vec![scenario], 2).unwrap();
        assert_eq!(first, second);
        assert!(first[0].to_json().contains("\"orders_created\":0"));
    }

    #[test]
    fn parallel_scenario_load_matches_sequential_results() {
        let machine = StateMachine::parse(concat!(
            "state_machine_version=1.0.0\n",
            "TradeObservation=market-observed\n",
            "FilingObservation=filing-evidence-available\n",
            "BroadcastObservation=attention-observed\n"
        ))
        .unwrap();
        let fingerprints = fingerprints();
        let mut events = Vec::with_capacity(750);
        for entity in 0..250 {
            for (offset, kind) in [
                ObservationKind::Trade,
                ObservationKind::Filing,
                ObservationKind::Broadcast,
            ]
            .into_iter()
            .enumerate()
            {
                events.push(event(entity, offset, kind, &fingerprints));
            }
        }
        let scenarios = (0..24)
            .map(|index| SimulationScenario {
                name: format!("load-scenario-{index:02}"),
                seed: index,
                knowledge_cutoff_utc: Timestamp::parse("2026-12-16T16:00:00Z").unwrap(),
            })
            .collect::<Vec<_>>();
        let started = Instant::now();
        let sequential =
            simulate_parallel(&events, &machine, &fingerprints, scenarios.clone(), 1).unwrap();
        let parallel = simulate_parallel(&events, &machine, &fingerprints, scenarios, 8).unwrap();
        assert_eq!(sequential, parallel);
        assert_eq!(parallel.len(), 24);
        assert!(parallel.iter().all(|result| {
            result.released_event_count == 750 && result.to_json().contains("\"orders_created\":0")
        }));
        assert!(started.elapsed().as_secs() < 30);
    }

    #[test]
    fn configured_fake_cash_strategy_round_trips_and_is_deterministic() {
        let configuration = ConfiguredPaperSimulation::parse(include_str!(
            "../../../config/v2-paper-simulation.conf"
        ))
        .unwrap();
        let quotes = vec![
            paper_quote("2026-12-16T14:30:01Z", 12_330_000, 12_350_000, "quote-1"),
            paper_quote("2026-12-16T15:00:00Z", 12_600_000, 12_620_000, "quote-2"),
        ];
        let inputs = paper_fingerprints();
        let first = run_configured_paper_simulation(&quotes, &configuration, &inputs).unwrap();
        let second = run_configured_paper_simulation(&quotes, &configuration, &inputs).unwrap();

        assert_eq!(first, second);
        assert_eq!(first.accepted_action_count(), 2);
        assert_eq!(first.rejected_action_count(), 0);
        assert_eq!(first.fills.len(), 2);
        assert_eq!(first.ending_positions["listing:FICTIONAL-XYZF"], 0);
        assert!(first.net_profit_loss_micros > 0);
        assert_eq!(first.benchmark_profit_loss_micros, 0);
        assert!(first.to_json().contains("\"broker_routing\":false"));
        assert!(!first.to_json().contains("credential"));
    }

    #[test]
    fn risk_policy_rejects_an_automatic_short_sale() {
        #[derive(Debug)]
        struct SellWithoutPosition;

        impl PaperStrategy for SellWithoutPosition {
            fn strategy_id(&self) -> &str {
                "negative-test-sell"
            }

            fn strategy_fingerprint(&self) -> &str {
                "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }

            fn propose(
                &mut self,
                _view: &StrategyView<'_>,
            ) -> Option<(SimulatedSide, u64, String)> {
                Some((
                    SimulatedSide::Sell,
                    1,
                    "deliberate short-sale test".to_owned(),
                ))
            }
        }

        let mut strategy = SellWithoutPosition;
        let policy = policy(false);
        let report = run_paper_simulation(
            &[paper_quote(
                "2026-12-16T14:30:01Z",
                10_000_000,
                10_010_000,
                "quote-short-test",
            )],
            &mut strategy,
            &policy,
            &paper_fingerprints(),
        )
        .unwrap();
        assert_eq!(report.accepted_action_count(), 0);
        assert_eq!(report.rejected_action_count(), 1);
        assert!(report.fills.is_empty());
        assert!(
            report.risk_decisions[0]
                .reason
                .contains("shorting is disabled")
        );
        assert_eq!(report.ending_cash_micros, policy.starting_cash_micros);
    }

    #[test]
    fn configuration_cannot_enable_margin_shorting_options_or_broker_routing() {
        let safe = include_str!("../../../config/v2-paper-simulation.conf");
        for (safe_value, unsafe_value) in [
            ("allow_margin=false", "allow_margin=true"),
            ("allow_shorting=false", "allow_shorting=true"),
            ("allow_options=false", "allow_options=true"),
            ("broker_routing=false", "broker_routing=true"),
        ] {
            let unsafe_config = safe.replace(safe_value, unsafe_value);
            let error = ConfiguredPaperSimulation::parse(&unsafe_config).unwrap_err();
            assert!(error.0.contains("must remain false"));
        }
    }

    #[test]
    fn future_quote_cannot_be_released_before_an_earlier_knowledge_time() {
        let mut strategy = ConfiguredPaperSimulation::parse(include_str!(
            "../../../config/v2-paper-simulation.conf"
        ))
        .unwrap()
        .strategy;
        let error = run_paper_simulation(
            &[
                paper_quote("2026-12-16T15:00:00Z", 12_330_000, 12_350_000, "later"),
                paper_quote("2026-12-16T14:30:00Z", 12_330_000, 12_350_000, "earlier"),
            ],
            &mut strategy,
            &policy(true),
            &paper_fingerprints(),
        )
        .unwrap_err();
        assert!(error.0.contains("ordered by knowledge time"));
    }

    fn fingerprints() -> Fingerprints {
        let mut value = Fingerprints::default();
        for name in ["schema", "ontology", "shapes", "configuration", "code"] {
            value.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        value
    }

    fn paper_fingerprints() -> Fingerprints {
        let mut value = fingerprints();
        value.insert_sha256("event_tape", sha256_hex(b"event-tape"));
        value
    }

    fn policy(liquidate_at_end: bool) -> PaperSimulationPolicy {
        PaperSimulationPolicy {
            policy_fingerprint:
                "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
            account_currency: "USD".to_owned(),
            starting_cash_micros: 100_000 * MONEY_MICROS_PER_UNIT,
            max_order_notional_micros: 5_000 * MONEY_MICROS_PER_UNIT,
            max_position_quantity: 500,
            transaction_cost_bps: 1,
            max_actions: 100,
            liquidate_at_end,
        }
    }

    fn paper_quote(at: &str, bid: u64, ask: u64, event_id: &str) -> PaperQuote {
        PaperQuote {
            listing_id: "listing:FICTIONAL-XYZF".to_owned(),
            known_at_utc: Timestamp::parse(at).unwrap(),
            bid_micros: bid,
            ask_micros: ask,
            source_event_id: event_id.to_owned(),
        }
    }

    fn event(
        entity: usize,
        offset: usize,
        kind: ObservationKind,
        fingerprints: &Fingerprints,
    ) -> CanonicalEvent {
        CanonicalEvent::from_draft(
            EventDraft {
                kind,
                subject_id: format!("issuer:SIM-{entity:04}"),
                occurred_at_utc: None,
                published_at_utc: None,
                source_sequence: u64::try_from(offset).unwrap(),
                source_url: format!("https://simulation.example.invalid/{entity}/{offset}"),
                measure: format!("simulation_field_{offset}"),
                value: entity.to_string(),
            },
            format!(
                "sha256:{}",
                sha256_hex(format!("raw-{entity}-{offset}").as_bytes())
            ),
            format!(
                "sha256:{}",
                sha256_hex(format!("receipt-{entity}-{offset}").as_bytes())
            ),
            Timestamp::parse(&format!("2026-12-16T14:30:0{}Z", offset + 1)).unwrap(),
            fingerprints.clone(),
        )
    }
}
