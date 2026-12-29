mod rating;
use std::collections::BTreeMap;

use crate::ports::BillingRepository;
use anyhow::{anyhow, Result};
use rust_decimal::Decimal;
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, Weekday};

pub use control_plane_contracts::billing::{
    PricingRule, CREDIT_UNIT_USD, GLOBAL_ZERO_MODEL_ID, GLOBAL_ZERO_PROVIDER_CODE,
};

pub fn pricing_rules_cache_key(provider_code: &str, upstream_model_id: &str) -> String {
    let digest = Sha256::digest(format!("{provider_code}\0{upstream_model_id}"));
    format!("model-pricing:rules:{:x}", base16ct::HexDisplay(&digest))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TokenRate {
    pub unit_size: i64,
    pub unit_price: Decimal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppliedTokenRates {
    pub input: TokenRate,
    pub output: TokenRate,
    pub cache_hit: TokenRate,
    pub cache_write: TokenRate,
    pub cache_write_by_ttl_seconds: BTreeMap<String, TokenRate>,
}

fn base_token_rates(rule: &PricingRule) -> AppliedTokenRates {
    AppliedTokenRates {
        input: TokenRate {
            unit_size: rule.input_token_unit_size,
            unit_price: rule.input_token_unit_price,
        },
        output: TokenRate {
            unit_size: rule.output_token_unit_size,
            unit_price: rule.output_token_unit_price,
        },
        cache_hit: TokenRate {
            unit_size: rule.cache_hit_token_unit_size,
            unit_price: rule.cache_hit_token_unit_price,
        },
        cache_write: TokenRate {
            unit_size: rule.cache_write_token_unit_size,
            unit_price: rule.cache_write_token_unit_price,
        },
        cache_write_by_ttl_seconds: BTreeMap::new(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub cache_write_tokens: i64,
    pub cache_write_by_ttl_seconds: Option<BTreeMap<String, i64>>,
    pub input_tokens: i64,
    pub input_cache_hit_tokens: i64,
    pub input_cache_miss_tokens: Option<i64>,
    pub output_tokens: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RatedTokenCost {
    pub cache_write_tokens: i64,
    pub cache_write_cost: Decimal,
    pub ordinary_input_tokens: i64,
    pub cache_hit_tokens: i64,
    pub output_tokens: i64,
    pub input_cost: Decimal,
    pub output_cost: Decimal,
    pub cache_hit_cost: Decimal,
    pub total_cost: Decimal,
    pub applied_rates: AppliedTokenRates,
    pub matched_rule_indices: Vec<usize>,
}

pub fn rate_token_usage(rule: &PricingRule, usage: &TokenUsage) -> Result<RatedTokenCost> {
    rate_token_usage_at(rule, usage, OffsetDateTime::now_utc())
}

pub fn rate_token_usage_at(
    rule: &PricingRule,
    usage: &TokenUsage,
    at: OffsetDateTime,
) -> Result<RatedTokenCost> {
    rating::rate(rule, usage, at)
}

pub fn weekday_bit(weekday: Weekday) -> i16 {
    match weekday {
        Weekday::Monday => 1,
        Weekday::Tuesday => 2,
        Weekday::Wednesday => 4,
        Weekday::Thursday => 8,
        Weekday::Friday => 16,
        Weekday::Saturday => 32,
        Weekday::Sunday => 64,
    }
}

pub fn rule_matches_local_window(rule: &PricingRule, at: OffsetDateTime) -> Result<bool> {
    use time_tz::{timezones, OffsetDateTimeExt};
    if !rule.enabled || at < rule.effective_from || rule.effective_to.is_some_and(|end| at >= end) {
        return Ok(false);
    }
    let timezone = timezones::get_by_name(&rule.timezone)
        .ok_or_else(|| anyhow!("pricing_timezone_invalid"))?;
    let local = at.to_timezone(timezone);
    if rule.weekday_mask & weekday_bit(local.weekday()) == 0 {
        return Ok(false);
    }
    Ok(match (rule.local_time_start, rule.local_time_end) {
        (None, None) => true,
        (Some(start), Some(end)) if start < end => local.time() >= start && local.time() < end,
        (Some(start), Some(end)) if start > end => local.time() >= start || local.time() < end,
        _ => false,
    })
}

pub async fn resolve_pricing_rule<R: BillingRepository + ?Sized>(
    repository: &R,
    provider_code: &str,
    upstream_model_id: &str,
    at: OffsetDateTime,
) -> Result<Option<PricingRule>> {
    choose_pricing_rule_for(
        provider_code,
        upstream_model_id,
        repository
            .match_pricing_rules(provider_code, upstream_model_id, at)
            .await?,
        at,
    )
}

pub fn choose_pricing_rule_for(
    provider_code: &str,
    upstream_model_id: &str,
    candidates: Vec<PricingRule>,
    at: OffsetDateTime,
) -> Result<Option<PricingRule>> {
    let mut exact = Vec::new();
    let mut fallback = Vec::new();
    for rule in candidates {
        if rule.provider_code == provider_code && rule.upstream_model_id == upstream_model_id {
            exact.push(rule);
        } else if rule.provider_code == GLOBAL_ZERO_PROVIDER_CODE
            && rule.upstream_model_id == GLOBAL_ZERO_MODEL_ID
        {
            fallback.push(rule);
        }
    }
    match choose_pricing_rule(exact, at)? {
        Some(rule) => Ok(Some(rule)),
        None => choose_pricing_rule(fallback, at),
    }
}

pub fn choose_pricing_rule(
    candidates: Vec<PricingRule>,
    at: OffsetDateTime,
) -> Result<Option<PricingRule>> {
    let mut matches = candidates
        .into_iter()
        .filter_map(|rule| match rule_matches_local_window(&rule, at) {
            Ok(true) => Some(Ok(rule)),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<Result<Vec<_>>>()?;
    matches.sort_by(|left, right| {
        right
            .priority
            .cmp(&left.priority)
            .then_with(|| right.effective_from.cmp(&left.effective_from))
            .then_with(|| left.id.cmp(&right.id))
    });
    if matches.len() > 1 && matches[0].priority == matches[1].priority {
        return Err(anyhow!("pricing_rule_conflict"));
    }
    Ok(matches.into_iter().next())
}
