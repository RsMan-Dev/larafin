//! The filters and orders of a search, as every engine receives them, and the rules that turn a
//! model query's conditions and orders into them.

use std::marker::PhantomData;

use serde_json::Value as Json;

use super::Searchable;
use super::index::{Index, json};
use crate::Result;
use crate::db::{
    ColumnTest, Condition, ConditionInternals as _, Direction, Logic, Operator as DbOperator, Order,
    OrderInternals as _, Test,
};

/// A search's filter on one field of its index, which an engine translates into its own syntax. A
/// search keeps the documents that pass every one of its filters.
///
/// The field is a column name, such as `published`, or the model's key column. The value is JSON
/// as the index stores it: times are Unix seconds, and UUIDs and ULIDs are text. For
/// [`Operator::In`] and [`Operator::NotIn`], it's an array of values. An engine receives each
/// value as the application passed it, including `null` for `eq(None)` and `ne(None)`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Filter {
    /// The field's column name.
    pub field: String,
    /// How the field compares with the value.
    pub operator: Operator,
    /// The value, or the array of values for `In` and `NotIn`.
    pub value: Json,
}

/// The operator of a [`Filter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Operator {
    /// `=`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// The field equals one of the values.
    In,
    /// The field equals none of the values.
    NotIn,
}

/// A search's order by a field marked `#[search(sortable)]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sort {
    /// The field's column name.
    pub field: String,
    /// Whether the largest values come first.
    pub descending: bool,
}

/// A search's conditions combined with `&`, `|`, and `!`, for an engine that runs expressions.
/// `All` holds when each expression does, and `Any` when one does. A `!` is pushed down to the
/// comparisons, so there's no negation.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Expression {
    /// A comparison of a field with a value.
    Filter(Filter),
    /// Each expression holds.
    All(Vec<Expression>),
    /// One expression holds.
    Any(Vec<Expression>),
}

impl Operator {
    /// The operator for a `!` pushed to a comparison. A null field fails `Eq`..`Ge` and `In`, so
    /// only `Ne` and `NotIn` need the engine to exclude nulls.
    const fn negated(self) -> Self {
        match self {
            Self::Eq => Self::Ne,
            Self::Ne => Self::Eq,
            Self::Lt => Self::Ge,
            Self::Ge => Self::Lt,
            Self::Le => Self::Gt,
            Self::Gt => Self::Le,
            Self::In => Self::NotIn,
            Self::NotIn => Self::In,
        }
    }
}

/// The error of a condition that no engine can run as a filter, such as `like`.
pub(crate) fn unsupported(model: &str) -> crate::Error {
    crate::error::fail(format!(
        "a search of `{model}` filters on one field per `filter`, with `eq`, `ne`, `lt`, `le`, `gt`, `ge`, \
         `is_in`, or `is_not_in` and a value; call `filter` once for each condition, put a condition that \
         only SQL can run, such as `like`, a relationship's `has`, or `db::raw!`, in `indexed`, or, on \
         Meilisearch, Typesense, or Turbopuffer, pass the engine's own filter to `options`"
    ))
}

/// Whether `condition` is a comparison or an `&` of them, which an engine runs as a flat list.
fn flat(condition: &Condition) -> bool {
    match condition.logic() {
        None => true,
        Some(Logic::All(items)) => items.iter().all(flat),
        Some(_) => false,
    }
}

/// The filters and orders that every engine can run: comparisons of marked fields with values,
/// and orders by fields marked `sort`.
pub(crate) struct Rules<'a, M> {
    index: &'a Index,
    model: PhantomData<M>,
}

impl<'a, M: Searchable> Rules<'a, M> {
    pub(crate) const fn new(index: &'a Index) -> Self {
        Self {
            index,
            model: PhantomData,
        }
    }

    /// The filters of `conditions`: a flat list when none combines with `|` or `!`, otherwise an
    /// expression of all of them, which leaves the list empty.
    pub(crate) fn translate(&self, conditions: &[Condition]) -> Result<(Vec<Filter>, Option<Expression>)> {
        if conditions.iter().all(flat) {
            let mut filters = Vec::new();
            for condition in conditions {
                self.flatten(condition, &mut filters)?;
            }
            return Ok((filters, None));
        }
        let all = conditions
            .iter()
            .map(|condition| self.expression(condition, false))
            .collect::<Result<_>>()?;

        Ok((Vec::new(), Some(Expression::All(all))))
    }

    fn flatten(&self, condition: &Condition, filters: &mut Vec<Filter>) -> Result<()> {
        match condition.logic() {
            Some(Logic::All(items)) => items.iter().try_for_each(|item| self.flatten(item, filters)),
            _ => {
                filters.push(self.filter(condition, false)?);
                Ok(())
            }
        }
    }

    /// The expression of `condition`, negated when `negated`, with each `!` pushed to its comparisons.
    fn expression(&self, condition: &Condition, negated: bool) -> Result<Expression> {
        let (items, all) = match condition.logic() {
            None => return Ok(Expression::Filter(self.filter(condition, negated)?)),
            Some(Logic::Not(inner)) => return self.expression(inner, !negated),
            Some(Logic::All(items)) => (items, true),
            Some(Logic::Any(items)) => (items, false),
        };
        if items.is_empty() {
            return Err(crate::error::fail(format!(
                "a search of `{}` combines no conditions with `&` or `|`; give each one at least one condition",
                M::META.name
            )));
        }
        let items: Vec<Expression> = items
            .iter()
            .map(|item| self.expression(item, negated))
            .collect::<Result<_>>()?;
        // De Morgan: a negated `&` holds when one of its conditions doesn't.
        Ok(if all != negated {
            Expression::All(items)
        } else {
            Expression::Any(items)
        })
    }

    /// Check `condition`, a typed column's comparison, and translate it, negated when `negated`.
    fn filter(&self, condition: &Condition, negated: bool) -> Result<Filter> {
        let Some(ColumnTest {
            qualifiers,
            column,
            test,
        }) = condition.column_test()
        else {
            return Err(unsupported(M::META.name));
        };
        let name = self.own(qualifiers, column)?;
        let field = self.index.field(name);
        if name != self.index.key && !field.is_some_and(|field| field.filter) {
            return Err(self.unmarked(name, "filter on", "filterable"));
        }
        let (operator, value) = match test {
            Test::Compare(operator, value) => {
                let operator = Operator::from(operator);
                (if negated { operator.negated() } else { operator }, json(value))
            }
            Test::Null { negated: is_not } => (if negated != is_not { Operator::Ne } else { Operator::Eq }, Json::Null),
            Test::In {
                values,
                negated: not_in,
            } => (
                if negated != not_in { Operator::NotIn } else { Operator::In },
                Json::Array(values.into_iter().map(json).collect()),
            ),
        };
        if field.is_some_and(|field| field.array) && !matches!(operator, Operator::Eq | Operator::Ne | Operator::In | Operator::NotIn) {
            return Err(crate::error::fail(format!(
                "a search of `{}` can't compare the array `{name}` with `lt`, `le`, `gt`, or `ge`, because an array \
                 matches when one of its values does; filter `{name}` with `eq`, `ne`, `is_in`, or `is_not_in`",
                M::META.name
            )));
        }

        Ok(Filter {
            field: name.to_owned(),
            operator,
            value,
        })
    }

    /// Check `order` and translate it.
    pub(crate) fn order(&self, order: &Order) -> Result<Sort> {
        let (column, direction) = order.column();
        let Some((qualifiers, column)) = column else {
            return Err(crate::error::fail(format!(
                "a search of `{}` can't order by an expression; order by a field marked `#[search(sortable)]`",
                M::META.name
            )));
        };
        // The database engine, Meilisearch, and blank-terms Turbopuffer searches order by the...
        // key without a mark; Typesense refuses it...
        let name = self.own(qualifiers, column)?;
        if name != self.index.key && !self.index.field(name).is_some_and(|field| field.sort) {
            return Err(self.unmarked(name, "order by", "sortable"));
        }

        Ok(Sort {
            field: name.to_owned(),
            descending: direction == Direction::Desc,
        })
    }

    /// The error of a search that does `what` with the field `name`, which lacks the `mark`. A
    /// model with a search document takes the marks on the document's fields.
    fn unmarked(&self, name: &str, what: &str, mark: &str) -> crate::Error {
        let model = M::META.name;
        let fix = if let Some(document) = M::__DOCUMENT {
            format!(
                "add `{mark}` to the `#[search(..)]` of `{document}`'s `{name}` field, adding the field when it's \
                 missing"
            )
        } else {
            format!("add `{mark}` to the `#[search(..)]` of `{model}`'s `{name}` field")
        };

        crate::error::fail(format!(
            "a search of `{model}` can't {what} `{name}`, which isn't marked `#[search({mark})]`; {fix}"
        ))
    }

    /// The name of a column of the model's own table.
    fn own<'n>(&self, qualifiers: &[String], name: &'n str) -> Result<&'n str> {
        match qualifiers {
            [] => Ok(name),
            [table] if table == M::META.table => Ok(name),
            _ => Err(crate::error::fail(format!(
                "a search of `{}` can only use the columns of `{}`, not `{}.{name}`",
                M::META.name,
                M::META.table,
                qualifiers.join(".")
            ))),
        }
    }
}

impl From<DbOperator> for Operator {
    fn from(operator: DbOperator) -> Self {
        match operator {
            DbOperator::Eq => Self::Eq,
            DbOperator::Ne => Self::Ne,
            DbOperator::Lt => Self::Lt,
            DbOperator::Le => Self::Le,
            DbOperator::Gt => Self::Gt,
            DbOperator::Ge => Self::Ge,
        }
    }
}
