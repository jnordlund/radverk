//! Offline SQL Server ShowPlanXML. Never submit the statement text.
use super::{Operator, Statement};
use roxmltree::{Document, Node, ParsingOptions};
use std::{io::Read, path::Path};

const INVALID: &str = "Expected a supported SQL Server ShowPlanXML file.";
const LARGE: &str = "Plan exceeds 4 MiB, 128 statements or 10,000 operators.";
type Result<T> = std::result::Result<T, &'static str>;

pub struct Imported {
    pub statement: Statement,
    pub parameters: Vec<(String, String, String)>,
    pub elapsed: Option<f64>,
    pub cpu: Option<f64>,
}

pub fn read(path: &Path) -> Result<Vec<Imported>> {
    const LIMIT: u64 = 4 << 20;
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("sqlplan"))
        || !path.is_file()
    {
        return Err("Choose a regular .sqlplan file.");
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read plan.")?;
    if bytes.len() as u64 > LIMIT {
        return Err(LARGE);
    }
    let xml = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        if !bytes.len().is_multiple_of(2) {
            return Err(INVALID);
        }
        let decode = if bytes[0] == 255 {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        String::from_utf16(
            &bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(decode)
                .collect::<Vec<_>>(),
        )
        .map_err(|_| INVALID)?
    } else {
        String::from_utf8(bytes).map_err(|_| INVALID)?
    };
    parse(&xml)
}

fn number(node: Node, key: &str) -> Option<f64> {
    node.attribute(key)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.)
}
// Only read predicates on this physical operator. Descending through a child
// RelOp would also attribute the child's changes to every ancestor.
fn predicates(op: Node) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for clause in op.children().flat_map(|node| node.children()) {
        let kind = clause.tag_name().name();
        if !matches!(
            kind,
            "Predicate" | "ProbeResidual" | "Residual" | "PassThru"
        ) {
            continue;
        }
        for scalar in clause
            .children()
            .filter(|n| n.has_tag_name("ScalarOperator"))
        {
            if let Some(value) = scalar.attribute("ScalarString") {
                // Keep literal whitespace and escape control characters and delimiters.
                let _ = writeln!(text, "{kind} {value:?}");
            }
        }
    }
    text
}

pub(crate) fn parse(xml: &str) -> Result<Vec<Imported>> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: 150_000,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID)?;
    if !doc.root_element().has_tag_name("ShowPlanXML") {
        return Err(INVALID);
    }
    let mut result = vec![];
    let mut count = 0;
    for plan in doc.descendants().filter(|n| n.has_tag_name("QueryPlan")) {
        if plan
            .ancestors()
            .skip(1)
            .any(|a| a.has_tag_name("QueryPlan"))
        {
            return Err(INVALID);
        }
        let mut operators: Vec<Operator> = vec![];
        let mut indices = std::collections::HashMap::new();
        for n in plan.descendants().filter(|n| n.has_tag_name("RelOp")) {
            count += 1;
            if count > 10_000 || result.len() >= 128 {
                return Err(LARGE);
            }
            let parent = n
                .ancestors()
                .skip(1)
                .find_map(|p| indices.get(&p.id()).copied());
            let depth = if let Some(i) = parent {
                let p: &mut Operator = &mut operators[i];
                p.branch = true;
                p.depth + 1
            } else {
                0
            };
            let object = n
                .children()
                .flat_map(|x| x.children())
                .find(|x| x.has_tag_name("Object"))
                .map(|x| {
                    ["Database", "Schema", "Table", "Index"]
                        .into_iter()
                        .filter_map(|k| x.attribute(k))
                        .collect::<Vec<_>>()
                        .join(".")
                })
                .unwrap_or_default();
            let total = |key: &str| {
                let mut threads = n
                    .children()
                    .filter(|x| x.has_tag_name("RunTimeInformation"))
                    .flat_map(|x| x.children())
                    .filter(|x| x.has_tag_name("RunTimeCountersPerThread"))
                    .peekable();
                threads.peek()?;
                threads
                    .try_fold(0., |sum, t| Some(sum + number(t, key)?))
                    .filter(|v| v.is_finite())
            };
            let estimate = number(n, "EstimateRows")
                .map(|v| {
                    v * (1.
                        + number(n, "EstimateRebinds").unwrap_or_default()
                        + number(n, "EstimateRewinds").unwrap_or_default())
                })
                .filter(|v| v.is_finite());
            let row = operators.len();
            indices.insert(n.id(), row);
            operators.push(Operator {
                row,
                parent,
                depth,
                branch: false,
                name: n.attribute("PhysicalOp").ok_or(INVALID)?.into(),
                logical: n.attribute("LogicalOp").unwrap_or_default().into(),
                object,
                argument: predicates(n),
                executes: total("ActualExecutions"),
                estimate,
                actual: total("ActualRows"),
                cost: number(n, "EstimateCPU")
                    .zip(number(n, "EstimateIO"))
                    .map(|(a, b)| a + b)
                    .filter(|v| v.is_finite()),
                subtree: number(n, "EstimatedTotalSubtreeCost"),
                expensive: false,
                skew: false,
            });
        }
        if operators.is_empty() {
            continue;
        }
        let stats = plan.children().find(|x| x.has_tag_name("QueryTimeStats"));
        let parameters = plan
            .children()
            .filter(|x| x.has_tag_name("ParameterList"))
            .flat_map(|x| x.children())
            .filter(|x| x.is_element())
            .map(|x| {
                let [name, compiled, runtime] =
                    ["Column", "ParameterCompiledValue", "ParameterRuntimeValue"]
                        .map(|k| x.attribute(k).unwrap_or_default().to_owned());
                (name, compiled, runtime)
            })
            .collect();
        let sql = plan
            .parent()
            .and_then(|p| p.attribute("StatementText"))
            .unwrap_or_default()
            .to_owned();
        result.push(Imported {
            statement: Statement {
                result: result.len(),
                partial: false,
                sql,
                operators,
            },
            parameters,
            elapsed: stats.and_then(|n| number(n, "ElapsedTime")),
            cpu: stats.and_then(|n| number(n, "CpuTime")),
        });
    }
    if result.is_empty() {
        Err(INVALID)
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_plan_keeps_parentage_and_totals_threads() {
        let s = r#"<ShowPlanXML xmlns="urn:sql"><StmtSimple StatementText="SELECT 1"><QueryPlan><QueryTimeStats CpuTime="17"/><RelOp PhysicalOp="Sort"><Sort><RelOp PhysicalOp="Index Seek" EstimateRows="2" EstimateRebinds="2"><RunTimeInformation><RunTimeCountersPerThread ActualRows="3"/><RunTimeCountersPerThread ActualRows="4"/></RunTimeInformation><IndexScan><Object Index="[ix]"/></IndexScan></RelOp></Sort></RelOp><ParameterList><ColumnReference Column="@a" ParameterCompiledValue="9"/></ParameterList></QueryPlan></StmtSimple></ShowPlanXML>"#;
        let v = parse(s).unwrap();
        let ops = &v[0].statement.operators;
        assert_eq!(v[0].cpu, Some(17.));
        assert_eq!(v[0].parameters[0].1, "9");
        assert!(ops[0].object.is_empty());
        assert_eq!(ops[1].object, "[ix]");
        assert_eq!(
            (ops[1].parent, ops[1].estimate, ops[1].actual),
            (Some(0), Some(6.), Some(7.))
        );
        assert!(parse(&format!("<!DOCTYPE ShowPlanXML [<!ENTITY x 'test'>]>{s}")).is_err());
        assert!(parse("<ShowPlanXML/>").is_err());
    }

    #[test]
    fn predicate_changes_belong_only_to_their_operator() {
        let read = |value: &str| {
            let xml = format!(
                r#"<ShowPlanXML xmlns="urn:sql"><QueryPlan>
            <RelOp PhysicalOp="Filter"><Filter>
                <Predicate><ScalarOperator ScalarString="parent"/></Predicate>
                <RelOp PhysicalOp="Table Scan"><TableScan>
                    <Predicate><ScalarOperator ScalarString="[x]=(&apos;{value}&apos;)"/></Predicate>
                    <Residual><ScalarOperator ScalarString="other"/></Residual>
                </TableScan></RelOp>
            </Filter></RelOp>
        </QueryPlan></ShowPlanXML>"#
            );
            parse(&xml).unwrap().remove(0).statement
        };
        let a = read("a b");
        assert!(crate::db::plan::diff::compare(&a, &read("a b")).is_empty());
        let b = read("a  b");
        let changes = crate::db::plan::diff::compare(&a, &b);
        assert_eq!(changes.len(), 1);
        assert_eq!(
            (changes[0].left, changes[0].right, changes[0].reason),
            (Some(1), Some(1), "Arguments")
        );
        assert!(b.operators[1].argument.contains("other"));
    }
}
