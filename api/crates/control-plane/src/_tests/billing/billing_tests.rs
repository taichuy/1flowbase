use crate::billing::{rate_token_usage, PricingRule, TokenUsage};
use rust_decimal::Decimal;
use std::str::FromStr;
use time::{
    macros::{datetime, time},
    Weekday,
};

fn rule() -> PricingRule {
    PricingRule {
        id: uuid::Uuid::now_v7(),
        provider_code: "openai".to_string(),
        upstream_model_id: "gpt-test".to_string(),
        input_token_unit_size: 1_000_000,
        input_token_unit_price: Decimal::from_str("1.25").unwrap(),
        output_token_unit_size: 1_000_000,
        output_token_unit_price: Decimal::from_str("5.00").unwrap(),
        cache_hit_token_unit_size: 1_000_000,
        cache_hit_token_unit_price: Decimal::from_str("0.25").unwrap(),
        currency_code: "USD".to_string(),
        effective_from: datetime!(2026-01-01 00:00 UTC),
        effective_to: None,
        timezone: "UTC".to_string(),
        weekday_mask: 0b111_1111,
        local_time_start: None,
        local_time_end: None,
        priority: 0,
        enabled: true,
        rules: serde_json::json!([]),
        cache_write_token_unit_size: 1000000,
        cache_write_token_unit_price: Decimal::ZERO,
        source_kind: "manual".to_string(),
        source_catalog_id: None,
        source_version: None,
        source_checksum: None,
        extensions: serde_json::json!({}),
        created_by: None,
        created_at: datetime!(2026-01-01 00:00 UTC),
        updated_at: datetime!(2026-01-01 00:00 UTC),
    }
}

#[test]
fn token_rating_uses_mutually_exclusive_input_and_cache_quantities() {
    let cost = rate_token_usage(
        &rule(),
        &TokenUsage {
            cache_write_tokens: 0,
            cache_write_by_ttl_seconds: None,
            input_tokens: 300_000,
            input_cache_hit_tokens: 200_000,
            input_cache_miss_tokens: None,
            output_tokens: 50_000,
        },
    )
    .unwrap();

    assert_eq!(cost.ordinary_input_tokens, 100_000);
    assert_eq!(cost.cache_hit_tokens, 200_000);
    assert_eq!(cost.input_cost, Decimal::from_str("0.125").unwrap());
    assert_eq!(cost.output_cost, Decimal::from_str("0.25").unwrap());
    assert_eq!(cost.cache_hit_cost, Decimal::from_str("0.05").unwrap());
    assert_eq!(cost.total_cost, Decimal::from_str("0.425").unwrap());
}

#[test]
fn inconsistent_normalized_cache_miss_quantity_is_rejected() {
    let error = rate_token_usage(
        &rule(),
        &TokenUsage {
            cache_write_tokens: 0,
            cache_write_by_ttl_seconds: None,
            input_tokens: 999_999,
            input_cache_hit_tokens: 200_000,
            input_cache_miss_tokens: Some(10),
            output_tokens: 0,
        },
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "provider_usage_invalid");
}

#[test]
fn pricing_rule_rejects_invalid_core_rates_and_currency() {
    let mut invalid = rule();
    invalid.currency_code = "CNY".to_string();
    assert_eq!(
        invalid.validate().unwrap_err().to_string(),
        "billing_currency_not_supported"
    );
    invalid.currency_code = "USD".to_string();
    invalid.input_token_unit_size = 0;
    assert_eq!(
        invalid.validate().unwrap_err().to_string(),
        "pricing_unit_size_invalid"
    );
}

#[test]
fn weekday_mask_uses_monday_as_low_bit() {
    assert_eq!(crate::billing::weekday_bit(Weekday::Monday), 1);
    assert_eq!(crate::billing::weekday_bit(Weekday::Sunday), 64);
}

#[test]
fn daily_window_can_end_at_midnight_without_a_pricing_gap() {
    let mut wrapping = rule();
    wrapping.local_time_start = Some(time!(10:00));
    wrapping.local_time_end = Some(time!(00:00));
    assert!(crate::billing::rule_matches_local_window(
        &wrapping,
        datetime!(2026-08-18 23:59:59.999_999_999 UTC)
    )
    .unwrap());
    assert!(!crate::billing::rule_matches_local_window(
        &wrapping,
        datetime!(2026-08-18 09:59:59 UTC)
    )
    .unwrap());

    wrapping.weekday_mask = 0b000_1111;
    assert_eq!(
        wrapping.validate().unwrap_err().to_string(),
        "pricing_local_time_range_invalid"
    );
}

#[test]
fn pricing_cache_key_is_unambiguous_and_stable() {
    assert_eq!(
        crate::billing::pricing_rules_cache_key("open:ai", "gpt"),
        crate::billing::pricing_rules_cache_key("open:ai", "gpt")
    );
    assert_ne!(
        crate::billing::pricing_rules_cache_key("open:ai", "gpt"),
        crate::billing::pricing_rules_cache_key("open", "ai:gpt")
    );
}

#[test]
fn exact_pricing_rule_wins_over_global_zero_fallback() {
    let at = datetime!(2026-08-17 00:00 UTC);
    let mut exact = rule();
    exact.priority = 0;
    let mut fallback = rule();
    fallback.provider_code = "zero".to_string();
    fallback.upstream_model_id = "any".to_string();
    fallback.priority = 999;
    fallback.input_token_unit_price = Decimal::ZERO;
    fallback.output_token_unit_price = Decimal::ZERO;
    fallback.cache_hit_token_unit_price = Decimal::ZERO;

    let selected = crate::billing::choose_pricing_rule_for(
        "openai",
        "gpt-test",
        vec![fallback.clone(), exact.clone()],
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(selected.id, exact.id);

    let selected = crate::billing::choose_pricing_rule_for(
        "anthropic",
        "claude-test",
        vec![fallback.clone()],
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(selected.id, fallback.id);
}

// AC2: independent denominators, disjoint input and last matching sparse override.
#[test]
fn four_meter_sparse_rules_and_threshold_boundaries() {
    let mut pricing = rule();
    pricing.input_token_unit_size = 10;
    pricing.input_token_unit_price = Decimal::ONE;
    pricing.output_token_unit_size = 20;
    pricing.output_token_unit_price = Decimal::from(2);
    pricing.cache_hit_token_unit_size = 30;
    pricing.cache_hit_token_unit_price = Decimal::from(3);
    pricing.cache_write_token_unit_size = 40;
    pricing.cache_write_token_unit_price = Decimal::from(4);
    let usage = TokenUsage {
        input_tokens: 80,
        input_cache_hit_tokens: 30,
        cache_write_tokens: 40,
        output_tokens: 20,
        ..Default::default()
    };
    assert_eq!(
        rate_token_usage(&pricing, &usage).unwrap().total_cost,
        Decimal::TEN
    );
    pricing.rules = serde_json::json!([
        {"when":{"input_tokens":{"operator":"gte","value":80}},"overrides":{"input_token_unit_price":"5"}},
        {"when":{"input_tokens":{"operator":"gt","value":80}},"overrides":{"input_token_unit_price":"7","output_token_unit_price":"9"}},
        {"when":{"input_tokens":{"operator":"gte","value":80}},"overrides":{"cache_hit_token_unit_price":"6"}}
    ]);
    let at_boundary = rate_token_usage(&pricing, &usage).unwrap();
    assert_eq!(at_boundary.total_cost, Decimal::from(17));
    assert_eq!(at_boundary.matched_rule_indices, vec![0, 2]);
    let above = rate_token_usage(
        &pricing,
        &TokenUsage {
            input_tokens: 81,
            ..usage
        },
    )
    .unwrap();
    assert_eq!(above.applied_rates.input.unit_price, Decimal::from(7));
    assert_eq!(above.applied_rates.output.unit_price, Decimal::from(9));
    assert_eq!(above.applied_rates.cache_write.unit_size, 40);
    assert_eq!(above.matched_rule_indices, vec![0, 1, 2]);
}

// AC2: TTL evidence is mandatory, unmatched TTL keeps the fixed default.
#[test]
fn ttl_buckets_sparse_order_and_invalid_usage() {
    let mut pricing = rule();
    pricing.cache_write_token_unit_size = 100;
    pricing.cache_write_token_unit_price = Decimal::ONE;
    pricing.rules = serde_json::json!([
        {"when":{"cache_write_ttl_seconds":300},"overrides":{"cache_write_token_unit_price":"2","cache_write_token_unit_size":50}},
        {"when":{"input_tokens":{"operator":"gte","value":0}},"overrides":{"cache_write_token_unit_price":"3"}}
    ]);
    let usage = TokenUsage {
        input_tokens: 200,
        cache_write_tokens: 200,
        cache_write_by_ttl_seconds: Some([("300".into(), 100), ("999".into(), 100)].into()),
        ..Default::default()
    };
    let rated = rate_token_usage(&pricing, &usage).unwrap();
    assert_eq!(rated.cache_write_cost, Decimal::from(9));
    assert_eq!(rated.ordinary_input_tokens, 0);
    assert_eq!(
        rate_token_usage(
            &pricing,
            &TokenUsage {
                cache_write_by_ttl_seconds: None,
                ..usage.clone()
            }
        )
        .unwrap_err()
        .to_string(),
        "cache_write_ttl_required"
    );
    for bad in [
        TokenUsage {
            input_tokens: 199,
            ..usage.clone()
        },
        TokenUsage {
            input_cache_miss_tokens: Some(1),
            ..usage.clone()
        },
        TokenUsage {
            cache_write_tokens: 199,
            ..usage.clone()
        },
        TokenUsage {
            cache_write_by_ttl_seconds: Some([("0300".into(), 200)].into()),
            ..usage.clone()
        },
        TokenUsage {
            cache_write_by_ttl_seconds: Some([("300".into(), -1), ("999".into(), 201)].into()),
            ..usage.clone()
        },
    ] {
        assert!(rate_token_usage(&pricing, &bad).is_err());
    }
    pricing.rules = serde_json::json!([]);
    pricing.cache_write_token_unit_size = pricing.input_token_unit_size;
    pricing.cache_write_token_unit_price = pricing.input_token_unit_price;
    // Migrated legacy input-priced writes retain their original total, without double charging.
    assert_eq!(
        rate_token_usage(&pricing, &usage).unwrap().total_cost,
        Decimal::from(200) * pricing.input_token_unit_price
            / Decimal::from(pricing.input_token_unit_size)
    );
    pricing.input_token_unit_price = Decimal::MAX;
    assert!(rate_token_usage(
        &pricing,
        &TokenUsage {
            input_tokens: i64::MAX,
            ..Default::default()
        }
    )
    .is_err());
}

#[test]
fn explicit_rating_time_applies_date_and_utc_window() {
    let mut pricing = rule();
    pricing.rules = serde_json::json!([{ "when": {
        "effective_from":"2026-09-10T00:00:00Z", "effective_to":"2026-09-12T00:00:00Z",
        "timezone":"UTC", "weekday_mask":8, "local_time_start":"23:00:00", "local_time_end":"01:00:00"
    }, "overrides":{"output_token_unit_price":"10"}}]);
    let usage = TokenUsage {
        output_tokens: 1_000_000,
        ..Default::default()
    };
    for (at, price) in [
        (datetime!(2026-09-10 23:00 UTC), 10),
        (datetime!(2026-09-10 00:30 UTC), 10),
        (datetime!(2026-09-10 01:00 UTC), 5),
        (datetime!(2026-09-11 00:30 UTC), 5),
        (datetime!(2026-09-12 00:00 UTC), 5),
    ] {
        assert_eq!(
            crate::billing::rate_token_usage_at(&pricing, &usage, at)
                .unwrap()
                .total_cost,
            Decimal::from(price)
        );
    }
}
