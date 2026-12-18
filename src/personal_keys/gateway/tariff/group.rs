//! Group and channel text prices frozen before contacting the provider.
mod interval;
mod openai;
use super::{Error, Result, ServiceTier, Tariff, TextTokens};
pub(crate) use crate::groups::ModelPricing as Rule;
use crate::{
    model_channels::{Catalog, LongContext, Prices},
    wallet::Amount,
};
use bigdecimal::{BigDecimal as Decimal, RoundingMode};
use interval::TokenSchedule;
use num_traits::{ToPrimitive, Zero};
use openai::OpenAi;
use serde::{Deserialize, Serialize};
use serde_json::Number;

pub(crate) use crate::groups::matched_price as matched;

fn unsupported() -> Error {
    Error::new(
        503,
        "billing_service_error",
        "Group price unavailable for this model",
    )
}

pub(in crate::personal_keys::gateway) fn decimal(n: &Number) -> Result<Decimal> {
    let d: Decimal = n.as_str().parse().map_err(|_| unsupported())?;
    // Bound scale alignment before adding costs. Imported decimals can use exponents.
    if d < Decimal::zero() || d.fractional_digit_count().unsigned_abs() > 4096 {
        return Err(unsupported());
    }
    Ok(d)
}

#[derive(Clone, Serialize, Deserialize)]
struct Rates {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_output: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Zero::is_zero")]
    image_input: Decimal,
    #[serde(default, skip_serializing_if = "Zero::is_zero")]
    image_read: Decimal,
    input: Decimal,
    output: Decimal,
    read: Decimal,
    short_write: Decimal,
    long_write: Decimal,
    unknown_write: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    hour_write: Option<Decimal>,
}

impl Rates {
    fn scaled(&self, k: &Decimal) -> Self {
        Self {
            image_output: self.image_output.as_ref().map(|p| p * k),
            image_input: &self.image_input * k,
            image_read: &self.image_read * k,
            input: &self.input * k,
            output: &self.output * k,
            read: &self.read * k,
            short_write: &self.short_write * k,
            long_write: &self.long_write * k,
            unknown_write: &self.unknown_write * k,
            hour_write: self.hour_write.as_ref().map(|rate| rate * k),
        }
    }
    fn parts(&self, t: TextTokens, context: Option<&LongContext>) -> [Decimal; 5] {
        let w = t.writes;
        let write = if u64::from(w.short) + u64::from(w.long) == u64::from(w.total) && w.total > 0 {
            &self.short_write * Decimal::from(w.short) + &self.long_write * Decimal::from(w.long)
        } else if let Some(hour) = &self.hour_write {
            let (short, long) = w.anthropic_buckets();
            &self.unknown_write * Decimal::from(short) + hour * Decimal::from(long)
        } else {
            &self.unknown_write * Decimal::from(w.total)
        };
        let image_count = t.uncached_images();
        let image_hits = u64::from(t.images.cached).min(t.cached);
        let input_factor = context.map_or_else(|| Decimal::from(1), |c| c.input.clone());
        let input = &self.input * &input_factor;
        let read = &self.read * &input_factor;
        let image_input = if self.image_input.is_zero() {
            &input
        } else {
            &self.image_input
        };
        let image_read = if self.image_read.is_zero() {
            &read
        } else {
            &self.image_read
        };
        [
            &input * Decimal::from(t.input - image_count),
            self.output_cost(t, context),
            &read * Decimal::from(t.cached - image_hits) + image_read * Decimal::from(image_hits),
            write * input_factor,
            image_input * Decimal::from(image_count),
        ]
    }
    fn output_cost(&self, t: TextTokens, context: Option<&LongContext>) -> Decimal {
        let price = &self.output * context.map_or_else(|| Decimal::from(1), |c| c.output.clone());
        let generated = t.images.generated;
        &price * Decimal::from(t.output.saturating_sub(generated.into()))
            + self.image_output.as_ref().unwrap_or(&price) * Decimal::from(generated)
    }
    fn reserve(&self, i: u64, o: u64, context: Option<&LongContext>, images: bool) -> Decimal {
        let max = [
            &self.input,
            &self.read,
            &self.short_write,
            &self.long_write,
            &self.unknown_write,
            self.hour_write.as_ref().unwrap_or(&self.unknown_write),
        ]
        .into_iter()
        .max()
        .unwrap();
        let zero = Decimal::zero();
        let image = if images {
            (&self.image_input).max(&self.image_read)
        } else {
            &zero
        };
        let text_rate =
            &self.output * context.map_or_else(|| Decimal::from(1), |c| c.output.clone());
        let output = if images {
            self.image_output
                .as_ref()
                .unwrap_or(&text_rate)
                .max(&text_rate)
                * Decimal::from(o)
        } else {
            text_rate * Decimal::from(o)
        };
        if let Some(ctx) = context {
            (max * &ctx.input).max(image.clone()) * Decimal::from(i) + output
        } else {
            max.max(image) * Decimal::from(i) + output
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Quote {
    PerRequest {
        per_request: Box<super::request::RequestQuote>,
    },
    Token(Box<TokenSchedule>),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct TokenQuote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort_multiplier: Option<Decimal>,
    long_context: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<LongContext>,
    standard: Rates,
    effective: Rates,
}

#[derive(Clone, Copy)]
pub(in crate::personal_keys::gateway) struct TextModel<'a> {
    pub declared: bool,
    pub image_rates: bool,
    pub anthropic_ttl: bool,
    pub tariff: Tariff,
    pub name: &'a str,
    pub catalog: &'a Catalog,
    pub long_context: bool,
}

enum TokenBasis {
    Responses(OpenAi),
    Messages(Option<Box<Prices>>, bool),
}

pub(in crate::personal_keys::gateway) fn fable_51(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["fable-5-1", "fable-5.1", "fable5.1", "fable51"]
        .iter()
        .any(|marker| {
            name.split_once(marker).is_some_and(|(_, suffix)| {
                !suffix.as_bytes().first().is_some_and(u8::is_ascii_digit)
            })
        })
}

fn default_token_effort(name: &str, level: Option<&str>) -> Option<Decimal> {
    (level == Some("max") && fable_51(name)).then(|| Decimal::from(3))
}

impl TextModel<'_> {
    fn basis(self, catalog_time: Option<i64>) -> Result<TokenBasis> {
        let name = self.name.trim().to_lowercase();
        // The baseline accepts DeepSeek's Flash family fallback. An unconfigured
        // provider declaration must pass the separate exact-price check in Claim.
        let supported_price = name.starts_with("deepseek-")
            || fable_51(&name)
            || self.declared && self.catalog.identifies_token_price(&name);
        if self.tariff == Tariff::Messages {
            if crate::accounts::dispatch::retired(&name) {
                return Err(unsupported());
            }
            // Named provider tariffs beyond the admitted Haiku family can carry
            // provider discounts or model policies not present in a flat token card.
            if super::super::messages::catalog_price_id(&name).is_none()
                && !Catalog::pinned().has_no_base(&name)
                && !supported_price
            {
                return Err(unsupported());
            }
            let prices = self.catalog.lookup_at(&name, catalog_time);
            if prices.is_none() && !self.catalog.has_no_base(&name) {
                return Err(unsupported());
            }
            return Ok(TokenBasis::Messages(prices.map(Box::new), self.image_rates));
        }
        if matches!(
            self.tariff,
            Tariff::Images
                | Tariff::GeminiNative
                | Tariff::ProviderText
                | Tariff::Embeddings
                | Tariff::GrokSearch { .. }
        ) {
            return Ok(TokenBasis::Responses(OpenAi {
                prices: self.catalog.lookup_at(&name, catalog_time).map(Box::new),
                dedicated_images: matches!(self.tariff, Tariff::Images | Tariff::GeminiNative),
                image_rates: self.tariff != Tariff::ProviderText || self.image_rates,
                anthropic_ttl: self.tariff == Tariff::ProviderText && self.anthropic_ttl,
                premium: false,
                scale_explicit_write: false,
                ultrafast: 2,
            }));
        }
        let Tariff::Responses { card, .. } = self.tariff else {
            return Err(unsupported());
        };
        let id = Tariff::responses_price_id(&name);
        let listed = id.is_some_and(|id| self.tariff.priced(id));
        let custom =
            Catalog::pinned().has_no_base(&name) && !crate::accounts::dispatch::retired(&name);
        // A System One receipt keeps its native protocol version even when the
        // customer price is taken from a different model in the catalog.
        if !listed && !custom && !supported_price && !card.models.contains(&"jev-latest") {
            return Err(unsupported());
        }
        let prices = self.catalog.lookup_at(&name, catalog_time);
        if listed && prices.is_none() {
            return Err(unsupported());
        }
        Ok(TokenBasis::Responses(OpenAi {
            prices: prices.map(Box::new),
            dedicated_images: false,
            image_rates: self.image_rates,
            anthropic_ttl: self.anthropic_ttl,
            premium: listed && card.write_premium,
            scale_explicit_write: listed
                && matches!(
                    id,
                    Some("gpt-6-sol" | "gpt-6-luna" | "gpt-6.1-terra" | "gpt-6.1-sol")
                ),
            ultrafast: if listed { card.ultrafast_multiplier } else { 2 },
        }))
    }

    pub(in crate::personal_keys::gateway) fn catalog_quote(
        self,
        tier: Option<ServiceTier>,
        pricing_at: i64,
        effort: Option<&str>,
    ) -> Result<Quote> {
        let basis = self.basis(Some(pricing_at))?;
        if self.tariff == Tariff::GeminiNative
            && matches!(&basis, TokenBasis::Responses(OpenAi { prices: None, .. }))
        {
            return Quote::unmetered_tokens();
        }
        if !matches!(
            self.tariff,
            Tariff::GeminiNative | Tariff::GrokSearch { .. }
        ) && matches!(
            &basis,
            TokenBasis::Messages(None, _) | TokenBasis::Responses(OpenAi { prices: None, .. })
        ) {
            return Err(unsupported());
        }
        let mut q = basis.rates(
            &Default::default(),
            tier,
            false,
            false,
            self.long_context,
            None,
        )?;
        // DeepSeek catalog policy returns before model-name effort defaults in the upstream resolver.
        if !self
            .name
            .trim()
            .to_ascii_lowercase()
            .starts_with("deepseek-")
        {
            q.apply_effort(default_token_effort(self.name, effort));
        }
        Ok(Quote::Token(Box::new(TokenSchedule::Flat(q))))
    }
}

impl TokenBasis {
    fn rates(
        &self,
        units: &crate::groups::UnitPrices,
        tier: Option<ServiceTier>,
        band: bool,
        split: bool,
        long_context: bool,
        image_rule: Option<&Rule>,
    ) -> Result<TokenQuote> {
        match self {
            Self::Messages(prices, image_rates) => {
                let prices = prices.as_deref().filter(|_| !band);
                let mut quote = TokenQuote::haiku(units, prices, long_context)?;
                if *image_rates {
                    let image_price = openai::image_output_price(image_rule, prices)?;
                    quote.standard.image_output = image_price.clone();
                    quote.effective.image_output = image_price;
                }
                Ok(quote)
            }
            Self::Responses(base) => base.quote(units, tier, band, split, long_context, image_rule),
        }
    }
}

impl Rule {
    fn configured_effort(&self, effort: Option<&str>) -> Result<Option<Decimal>> {
        effort
            .and_then(|level| self.reasoning_effort_multipliers.as_ref()?.get(level))
            .map(decimal)
            .transpose()
    }

    pub(super) fn token_effort(&self, name: &str, effort: Option<&str>) -> Result<Option<Decimal>> {
        if self.reasoning_effort_multipliers.is_some() {
            self.configured_effort(effort)
        } else {
            Ok(default_token_effort(name, effort))
        }
    }

    pub(in crate::personal_keys::gateway) fn group_price(
        &self,
        model: TextModel<'_>,
        tier: Option<ServiceTier>,
        effort: Option<&str>,
    ) -> Result<Quote> {
        if self.has_time_pricing() {
            return Err(unsupported());
        }
        self.text_quote(model, tier, effort)
    }
    pub(in crate::personal_keys::gateway) fn channel_price(
        &self,
        model: TextModel<'_>,
        tier: Option<ServiceTier>,
        effort: Option<&str>,
        pricing_at: i64,
        intervals_enabled: bool,
    ) -> Result<Quote> {
        if self.has_token_intervals() {
            return TokenSchedule::intervals(
                self,
                model,
                tier,
                effort,
                pricing_at,
                intervals_enabled,
            )
            .map(|q| Quote::Token(Box::new(q)));
        }
        let mut quote = self.text_quote(model, tier, effort)?;
        if let (Quote::Token(q), Some(n)) = (&mut quote, self.time_multiplier(pricing_at))
            && let TokenSchedule::Flat(flat) = q.as_mut()
        {
            flat.scale(&decimal(n)?);
        }
        Ok(quote)
    }
    fn text_quote(
        &self,
        model: TextModel<'_>,
        tier: Option<ServiceTier>,
        effort: Option<&str>,
    ) -> Result<Quote> {
        if !self.valid_efforts() {
            return Err(unsupported());
        }
        match self.billing_mode.as_str() {
            "per_request" | "image" | "video"
                if matches!(model.tariff, Tariff::Messages | Tariff::GeminiNative)
                    || self.billing_mode == "per_request" =>
            {
                return Ok(Quote::PerRequest {
                    per_request: Box::new(super::request::RequestQuote::resolve(
                        self,
                        self.configured_effort(effort)?,
                    )?),
                });
            }
            "" | "token" => (),
            _ => return Err(unsupported()),
        }
        let mut quote = model.basis(None)?.rates(
            &self.units,
            tier,
            false,
            self.units.cache_write_1h_price.is_some(),
            model.long_context,
            Some(self),
        )?;
        quote.apply_effort(self.token_effort(model.name, effort)?);
        Ok(Quote::Token(Box::new(TokenSchedule::Flat(quote))))
    }
}

pub(in crate::personal_keys::gateway) fn amount(d: Decimal) -> Result<Amount> {
    let scaled = d
        .with_scale_round(8, RoundingMode::HalfUp)
        .into_bigint_and_scale()
        .0;
    scaled
        .to_i128()
        .and_then(Amount::from_units)
        .ok_or_else(unsupported)
}

impl Quote {
    /// Vertex's US/EU premium applies to catalog token prices.
    pub(in crate::personal_keys::gateway) fn regional_catalog(mut self, regional: bool) -> Self {
        if regional
            && let Self::Token(schedule) = &mut self
            && let TokenSchedule::Flat(price) = schedule.as_mut()
        {
            price.scale(&Decimal::new(11.into(), 1));
        }
        self
    }

    pub(in crate::personal_keys::gateway) fn gemini_images(
        total: Decimal,
        mode: Option<&str>,
    ) -> Self {
        Self::PerRequest {
            per_request: Box::new(super::request::RequestQuote::image_total(total, mode)),
        }
    }

    // Locally emulated search has no model token usage. Per-request rules are resolved separately.
    pub(in crate::personal_keys::gateway) fn unmetered_tokens() -> Result<Self> {
        let rates = TokenQuote::haiku(&Default::default(), None, false)?;
        Ok(Self::Token(Box::new(TokenSchedule::Flat(rates))))
    }

    pub(in crate::personal_keys::gateway) fn alpha_search(
        config: Option<&str>,
        previous: Option<&Self>,
    ) -> Result<Self> {
        if let Some(previous) = previous {
            return match previous {
                Self::PerRequest { per_request } => Ok(Self::PerRequest {
                    per_request: per_request.clone(),
                }),
                _ => Err(unsupported()),
            };
        }
        #[derive(Deserialize)]
        struct Search {
            web_search_price_per_call: Option<Number>,
        }
        let group: Search = serde_json::from_str(config.unwrap_or("{}"))?;
        let units = group
            .web_search_price_per_call
            .as_ref()
            .map(|n| crate::groups::point_units(n.as_str(), 8).map_err(|_| unsupported()))
            .transpose()?
            .filter(|v| *v >= 0)
            .unwrap_or(1_000_000);
        Ok(Self::PerRequest {
            per_request: Box::new(super::request::RequestQuote::flat(Decimal::new(
                units.into(),
                8,
            ))),
        })
    }

    // Image providers sometimes report generated tokens above the output total.
    // Only the residual text bucket is clamped; all generated tokens are priced.
    pub(crate) fn output_parts(&self, t: TextTokens) -> Option<[Number; 2]> {
        let (parts, _) = self.image_parts(t, t.images.generated).ok()?;
        Some([
            parts[1].normalized().to_string().parse().ok()?,
            parts[5].normalized().to_string().parse().ok()?,
        ])
    }

    pub(in crate::personal_keys::gateway) fn image_parts(
        &self,
        t: TextTokens,
        generated: u32,
    ) -> Result<([Decimal; 6], bool)> {
        let Self::Token(schedule) = self else {
            return Err(unsupported());
        };
        let q = schedule.at(t);
        let context = q.long(t.full_input());
        let rates = &q.effective;
        let text = TextTokens {
            images: super::ImageTokens {
                generated: 0,
                ..t.images
            },
            output: t.output.saturating_sub(generated.into()),
            ..t
        };
        let [input, output, read, write, image_input] = rates.parts(text, context);
        let image_price = rates.image_output.clone().unwrap_or_else(|| {
            &rates.output * context.map_or_else(|| Decimal::from(1), |c| c.output.clone())
        });
        let parts = [
            input,
            output,
            read,
            write,
            image_input,
            image_price * Decimal::from(generated),
        ];
        let increased = context.is_some()
            && parts.iter().sum::<Decimal>()
                > rates.parts(text, None).into_iter().sum::<Decimal>()
                    + rates.image_output.as_ref().unwrap_or(&rates.output)
                        * Decimal::from(generated);
        Ok((parts, increased))
    }

    pub(in crate::personal_keys::gateway) fn base_decimal(&self, t: TextTokens) -> Decimal {
        match self {
            Self::Token(q) => q.at(t).base(t),
            Self::PerRequest { per_request } => per_request.base(t),
        }
    }
    pub(in crate::personal_keys::gateway) fn base_e10(
        &self,
        t: TextTokens,
        search: &Decimal,
    ) -> Result<i128> {
        super::account_stats::units_e10(&(self.base_decimal(t) + search)).ok_or_else(unsupported)
    }

    pub(in crate::personal_keys::gateway) fn cost_with_search(
        &self,
        t: TextTokens,
        rate: i64,
        free: bool,
        search: &Decimal,
    ) -> Result<(Amount, Amount)> {
        if search.is_zero() {
            return self.cost(t, rate, free);
        }
        let base = self.base_decimal(t) + search;
        let charged = match self {
            Self::Token(q) if free => q.at(t).standard_base(t) + search,
            _ => base.clone(),
        };
        Ok((
            amount(base)?,
            amount(charged * Decimal::new(rate.into(), 8))?,
        ))
    }

    pub(in crate::personal_keys::gateway) fn permits_response_quote(
        &self,
        candidate: &Quote,
        tokens: TextTokens,
    ) -> bool {
        let baseline = self.base_decimal(tokens);
        let cost = candidate.base_decimal(tokens);
        (baseline.is_zero() || !cost.is_zero()) && cost <= baseline + Decimal::new(1.into(), 12)
    }

    pub(crate) fn mode(&self) -> &'static str {
        match self {
            Self::Token(_) => "token",
            Self::PerRequest { per_request } => per_request.mode(),
        }
    }
    pub(crate) fn long_applied(&self, t: TextTokens, rate: i64) -> bool {
        matches!(self,Self::Token(q) if q.at(t).long_applied(t,rate))
    }
    pub(crate) fn parts(&self, t: TextTokens) -> Option<[Number; 5]> {
        match self {
            Self::Token(q) => q.at(t).parts(t),
            Self::PerRequest { .. } => Some(std::array::from_fn(|_| 0.into())),
        }
    }
    pub(in crate::personal_keys::gateway) fn cost(
        &self,
        t: TextTokens,
        rate: i64,
        free: bool,
    ) -> Result<(Amount, Amount)> {
        match self {
            Self::Token(q) => q.at(t).cost(t, rate, free),
            Self::PerRequest { per_request } => per_request.cost(t, rate),
        }
    }
    pub(in crate::personal_keys::gateway) fn reserve(
        &self,
        i: u64,
        o: u64,
        rate: i64,
        free: bool,
    ) -> Result<Amount> {
        self.estimate(i, o, rate, free, true)
    }
    pub(in crate::personal_keys::gateway) fn estimate(
        &self,
        i: u64,
        o: u64,
        rate: i64,
        free: bool,
        images: bool,
    ) -> Result<Amount> {
        match self {
            Self::Token(q) => q.reserve(i, o, rate, free, images),
            Self::PerRequest { per_request } => per_request.reserve(rate),
        }
    }
}

impl TokenQuote {
    fn haiku(
        units: &crate::groups::UnitPrices,
        prices: Option<&Prices>,
        long_context: bool,
    ) -> Result<Self> {
        let unit = |configured: Option<&Number>, inherited: Option<&Number>| {
            configured
                .or(inherited)
                .map(decimal)
                .transpose()
                .map(Option::unwrap_or_default)
        };
        let short = unit(
            units.cache_write_price.as_ref(),
            prices.map(|p| &p.short_write),
        )?;
        let long = unit(
            units
                .cache_write_1h_price
                .as_ref()
                .or(units.cache_write_price.as_ref()),
            prices.map(|p| p.hour_write.as_ref().unwrap_or(&p.short_write)),
        )?;
        let rates = Rates {
            image_output: None,
            image_input: Decimal::zero(),
            image_read: Decimal::zero(),
            input: unit(units.input_price.as_ref(), prices.map(|p| &p.input))?,
            output: unit(units.output_price.as_ref(), prices.map(|p| &p.output))?,
            read: unit(units.cache_read_price.as_ref(), prices.map(|p| &p.read))?,
            short_write: short.clone(),
            long_write: long,
            unknown_write: short,
            hour_write: None,
        };
        Ok(Self {
            standard: rates.clone(),
            effective: rates,
            long_context: false,
            context: prices
                .filter(|_| long_context)
                .and_then(|p| p.context.clone()),
            effort_multiplier: None,
        })
    }

    fn apply_effort(&mut self, multiplier: Option<Decimal>) {
        if let Some(k) = &multiplier {
            self.scale(k);
        }
        self.effort_multiplier = multiplier;
    }
    fn scale(&mut self, factor: &Decimal) {
        self.standard = self.standard.scaled(factor);
        self.effective = self.effective.scaled(factor);
    }
    fn base(&self, t: TextTokens) -> Decimal {
        self.effective
            .parts(t, self.long(t.full_input()))
            .into_iter()
            .sum()
    }
    fn standard_base(&self, t: TextTokens) -> Decimal {
        self.standard
            .parts(t, self.long(t.full_input()))
            .into_iter()
            .sum()
    }
    fn long(&self, input: u64) -> Option<&LongContext> {
        static LEGACY: std::sync::LazyLock<LongContext> =
            std::sync::LazyLock::new(|| LongContext {
                threshold: 272_000,
                inclusive: false,
                input: 2.into(),
                output: Decimal::new(15.into(), 1),
            });
        self.context
            .as_ref()
            .or_else(|| self.long_context.then_some(&*LEGACY))
            .filter(|c| c.applies(input))
    }
    pub(crate) fn long_applied(&self, t: TextTokens, rate: i64) -> bool {
        rate > 0
            && self.long(t.full_input()).is_some()
            && self.base(t) > self.effective.parts(t, None).into_iter().sum::<Decimal>()
    }
    pub(crate) fn parts(&self, t: TextTokens) -> Option<[Number; 5]> {
        let [i, o, r, w, image] = self.effective.parts(t, self.long(t.full_input()));
        let number = |d: Decimal| d.normalized().to_string().parse().ok();
        Some([
            number(i)?,
            number(o)?,
            number(r)?,
            number(w)?,
            number(image)?,
        ])
    }
    pub(in crate::personal_keys::gateway) fn cost(
        &self,
        t: TextTokens,
        rate: i64,
        free: bool,
    ) -> Result<(Amount, Amount)> {
        let total = self.base(t);
        let charged = if free {
            self.standard_base(t)
        } else {
            total.clone()
        };
        Ok((
            amount(total)?,
            amount(charged * Decimal::new(rate.into(), 8))?,
        ))
    }
    pub(in crate::personal_keys::gateway) fn reserve(
        &self,
        i: u64,
        o: u64,
        rate: i64,
        free: bool,
        images: bool,
    ) -> Result<Amount> {
        let maximum = |rates: &Rates| {
            let context = self.long(i);
            let high = rates.reserve(i, o, context, images);
            if let Some(c) = context.filter(|c| c.input < 1 || c.output < 1) {
                high.max(rates.reserve(c.threshold - u64::from(c.inclusive), o, None, images))
            } else {
                high
            }
        };
        let total = maximum(&self.effective);
        amount(total.clone())?;
        let charged = if free { maximum(&self.standard) } else { total };
        amount(charged * Decimal::new(rate.into(), 8))
    }
}

#[cfg(test)]
#[path = "group_tests.rs"]
mod tests;
