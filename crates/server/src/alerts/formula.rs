//! Formula rules in the alert pass: one shared context and a candidate for each
//! match.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use saffron_core::formula::{Context, Formula, Scope, Value};
use saffron_db::{
    alerts::Rule,
    formulas::{self, Formula as StoredFormula},
    portfolios::Portfolio,
};

use super::{
    RuleKind,
    evaluate::{Candidate, fired},
};
use crate::{
    error::ApiResult,
    formulas::{Contexts, contexts},
    state::AppState,
};

/// The values formula rules read, built once for the whole pass.
pub(super) struct FormulaPass {
    contexts: Contexts,
    formulas: BTreeMap<i64, StoredFormula>,
}

impl FormulaPass {
    /// Reads the formula rows and the context every formula rule shares.
    pub(super) async fn build(state: &AppState, portfolio: &Portfolio) -> ApiResult<Self> {
        let formulas: BTreeMap<i64, StoredFormula> = formulas::list(&state.pool, portfolio.id)
            .await?
            .into_iter()
            .map(|formula| (formula.id, formula))
            .collect();
        let holding = formulas
            .values()
            .any(|formula| Scope::parse(&formula.scope) == Some(Scope::Holding));
        let contexts = contexts(state, portfolio, holding).await?;
        Ok(Self { contexts, formulas })
    }

    /// The candidates a formula rule raises now.
    pub(super) fn candidates(&self, rule: &Rule) -> Vec<Candidate> {
        let Some(formula_id) = rule.formula_id else {
            tracing::warn!(rule = rule.id, "a formula rule names no formula");
            return Vec::new();
        };
        let Some(stored) = self.formulas.get(&formula_id) else {
            tracing::warn!(
                rule = rule.id,
                formula = formula_id,
                "a formula rule names a missing formula"
            );
            return Vec::new();
        };
        let Some(scope) = Scope::parse(&stored.scope) else {
            tracing::warn!(
                rule = rule.id,
                formula = formula_id,
                scope = %stored.scope,
                "a stored formula has an unknown scope"
            );
            return Vec::new();
        };
        let expression = match Formula::parse(scope, &stored.expression) {
            Ok(expression) => expression,
            Err(error) => {
                tracing::warn!(
                    rule = rule.id,
                    formula = formula_id,
                    %error,
                    "a stored formula is invalid"
                );
                return Vec::new();
            }
        };
        match scope {
            Scope::Portfolio => {
                Self::matched(rule, formula_id, &expression, &self.contexts.portfolio)
                    .then(|| {
                        fired(
                            rule,
                            RuleKind::Formula,
                            None,
                            Some(stored.name.clone()),
                            Decimal::ONE,
                        )
                    })
                    .into_iter()
                    .collect()
            }
            Scope::Holding => {
                // Every account row is evaluated: an instrument may match in one
                // account and not another. An alert row cannot tell accounts
                // apart, so a match fires once per instrument.
                let matched: BTreeSet<i64> = self
                    .contexts
                    .holdings
                    .iter()
                    .filter(|holding| Self::matched(rule, formula_id, &expression, &holding.values))
                    .map(|holding| holding.instrument_id)
                    .collect();
                matched
                    .into_iter()
                    .map(|instrument_id| {
                        fired(
                            rule,
                            RuleKind::Formula,
                            Some(instrument_id),
                            Some(stored.name.clone()),
                            Decimal::ONE,
                        )
                    })
                    .collect()
            }
        }
    }

    /// Whether the formula is true for `context`; missing data, an error, or a
    /// non-boolean result skips the rule with a log.
    fn matched(rule: &Rule, formula_id: i64, expression: &Formula, context: &dyn Context) -> bool {
        match expression.evaluate(context) {
            Ok(Value::Boolean(hit)) => hit,
            Ok(_) => {
                tracing::warn!(
                    rule = rule.id,
                    formula = formula_id,
                    "a formula alert did not evaluate to true or false"
                );
                false
            }
            Err(error) => {
                tracing::warn!(
                    rule = rule.id,
                    formula = formula_id,
                    %error,
                    "a formula alert could not be evaluated"
                );
                false
            }
        }
    }
}
