// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/subckt_params.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Subcircuits with parameters. A definition with parameters (`.subckt name a b params: r=1k`,
//! or with `.param` lines in its body) is a template: the reader makes one ordinary subcircuit for
//! each set of values that is asked for, with every value already worked out, so that the rest of
//! the simulator needs nothing new. The set of the default values keeps the name of the
//! definition; the others are called `name#1`, `name#2` and so on.

use std::collections::{BTreeMap, BTreeSet};

use crate::codes::{
    SimError, DUPLICATE_NAME, LIMIT_EXCEEDED, NETLIST_SYNTAX, SUBCKT_INVALID, UNSUPPORTED,
};
use crate::netlist::{Element, Ignored, Kind, Model, Subckt};
use crate::parse::{
    build_model, model_pairs, node, parse_element, split_tolerance, tokenize, value, Env, Placed,
};
use crate::settings::SimSettings;

/// A definition that waits for the values of its parameters.
pub(crate) struct Template {
    ports: Vec<String>,
    /// The parameters and their default values, as written, in order.
    defaults: Vec<(String, String)>,
    body: Vec<(usize, String)>,
    line: usize,
}

/// The `name = value` pairs an instance gives, as written.
pub(crate) type Given = Vec<(String, String)>;

/// An instance that gives values to parameters and waits to be pointed at its subcircuit.
pub(crate) struct Pending {
    /// The subcircuit that holds the instance; `None` for the top level.
    pub(crate) scope: Option<String>,
    /// The position of the instance among the elements of that scope.
    pub(crate) index: usize,
    pub(crate) given: Given,
    pub(crate) line: usize,
}

fn first_word(line: &str) -> String {
    line.split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The position where the parameters start: the word `params:` or the first word followed by `=`.
fn parameters_at(tokens: &[String], from: usize) -> usize {
    (from..tokens.len())
        .find(|&i| {
            tokens[i].eq_ignore_ascii_case("params:") || tokens.get(i + 1).is_some_and(|t| t == "=")
        })
        .unwrap_or(tokens.len())
}

fn pairs(rest: &[String], number: usize) -> Result<Given, SimError> {
    let rest = match rest.first() {
        Some(first) if first.eq_ignore_ascii_case("params:") => &rest[1..],
        _ => rest,
    };
    let shape = || {
        SimError::at(
            NETLIST_SYNTAX,
            number,
            "parameters are written name = value".to_string(),
        )
    };
    if !rest.len().is_multiple_of(3) {
        return Err(shape());
    }
    let mut out: Given = Vec::new();
    for triple in rest.chunks(3) {
        if triple[1] != "=" || !triple[0].starts_with(|c: char| c.is_alphabetic()) {
            return Err(shape());
        }
        let name = triple[0].to_lowercase();
        if out.iter().any(|(n, _)| *n == name) {
            return Err(SimError::at(
                DUPLICATE_NAME,
                number,
                format!("parameter {name} is given twice"),
            ));
        }
        out.push((name, triple[2].clone()));
    }
    Ok(out)
}

/// Splits an instance line (`X1 a b name r=2k`) into its plain part and the values it gives.
pub(crate) fn split_instance(
    mut tokens: Vec<String>,
    number: usize,
) -> Result<(Vec<String>, Given), SimError> {
    let at = parameters_at(&tokens, 1);
    let rest = tokens.split_off(at);
    let given = pairs(&rest, number)?;
    Ok((tokens, given))
}

fn header(tokens: &[String], number: usize, settings: &SimSettings) -> Result<Template, SimError> {
    let at = parameters_at(tokens, 2);
    if at < 3 {
        return Err(SimError::at(
            SUBCKT_INVALID,
            number,
            ".subckt needs a name and at least one port".to_string(),
        ));
    }
    let mut ports: Vec<String> = Vec::new();
    for token in &tokens[2..at] {
        let port = node(token, number)?;
        if settings.is_netlist_ground(&port) || ports.contains(&port) {
            return Err(SimError::at(
                SUBCKT_INVALID,
                number,
                format!("port {port} is ground or is listed twice"),
            ));
        }
        ports.push(port);
    }
    Ok(Template {
        ports,
        defaults: pairs(&tokens[at..], number)?,
        body: Vec::new(),
        line: number,
    })
}

/// The lines that are left and the templates by name.
pub(crate) type Taken = (Vec<(usize, String)>, BTreeMap<String, Template>);

/// Takes the definitions with parameters out of the logical lines.
pub(crate) fn take_templates(
    lines: Vec<(usize, String)>,
    settings: &SimSettings,
) -> Result<Taken, SimError> {
    let mut left = Vec::with_capacity(lines.len());
    let mut templates: BTreeMap<String, Template> = BTreeMap::new();
    let mut at = 0;
    while at < lines.len() {
        let head = first_word(&lines[at].1);
        if head == ".end" {
            left.extend_from_slice(&lines[at..]);
            break;
        }
        if head != ".subckt" {
            left.push(lines[at].clone());
            at += 1;
            continue;
        }
        let number = lines[at].0;
        let close = (at + 1..lines.len()).find(|&i| first_word(&lines[i].1) == ".ends");
        let end = close.unwrap_or(lines.len());
        let text = lines[at].1.to_ascii_lowercase();
        let has_parameters = text.contains('=')
            || text.contains("params:")
            || lines[at + 1..end]
                .iter()
                .any(|(_, l)| first_word(l) == ".param");
        if !has_parameters {
            left.push(lines[at].clone());
            at += 1;
            continue;
        }
        let tokens = tokenize(&lines[at].1, number)?;
        let mut template = header(&tokens, number, settings)?;
        let name = tokens[1].to_lowercase();
        let Some(close) = close else {
            return Err(SimError::at(
                SUBCKT_INVALID,
                number,
                format!("the subcircuit {name} is not closed with .ends"),
            ));
        };
        template.body = lines[at + 1..close].to_vec();
        if let Some((line, _)) = template
            .body
            .iter()
            .find(|(_, l)| first_word(l) == ".subckt")
        {
            return Err(SimError::at(
                SUBCKT_INVALID,
                *line,
                "a subcircuit cannot be defined inside another".to_string(),
            ));
        }
        let ends = tokenize(&lines[close].1, lines[close].0)?;
        if let Some(named) = ends.get(1) {
            if named.to_lowercase() != name {
                return Err(SimError::at(
                    SUBCKT_INVALID,
                    lines[close].0,
                    format!(".ends {named} closes {name}"),
                ));
            }
        }
        if templates.insert(name.clone(), template).is_some() {
            return Err(SimError::at(
                DUPLICATE_NAME,
                number,
                format!("subcircuit {name} is defined twice"),
            ));
        }
        at = close + 1;
    }
    Ok((left, templates))
}

/// Makes the subcircuits of the templates.
pub(crate) struct Expander<'a> {
    pub(crate) templates: &'a BTreeMap<String, Template>,
    /// The parameters of the netlist.
    pub(crate) params: &'a BTreeMap<String, f64>,
    pub(crate) settings: &'a SimSettings,
    pub(crate) subckts: &'a mut BTreeMap<String, Subckt>,
    pub(crate) sub_lines: &'a mut BTreeMap<String, Vec<Placed>>,
    pub(crate) ignored: &'a mut Vec<Ignored>,
    pub(crate) globals: &'a mut BTreeSet<String>,
    made: BTreeMap<(String, Vec<u64>), String>,
    variants: BTreeMap<String, usize>,
    elements: usize,
}

impl<'a> Expander<'a> {
    pub(crate) fn new(
        templates: &'a BTreeMap<String, Template>,
        params: &'a BTreeMap<String, f64>,
        settings: &'a SimSettings,
        subckts: &'a mut BTreeMap<String, Subckt>,
        sub_lines: &'a mut BTreeMap<String, Vec<Placed>>,
        ignored: &'a mut Vec<Ignored>,
        globals: &'a mut BTreeSet<String>,
    ) -> Expander<'a> {
        Expander {
            templates,
            params,
            settings,
            subckts,
            sub_lines,
            ignored,
            globals,
            made: BTreeMap::new(),
            variants: BTreeMap::new(),
            elements: 0,
        }
    }

    /// The values an instance gives, worked out with the parameters where it is written.
    pub(crate) fn values(
        &self,
        given: &Given,
        params: &BTreeMap<String, f64>,
        number: usize,
    ) -> Result<BTreeMap<String, f64>, SimError> {
        let env = Env {
            params,
            max_depth: self.settings.max_expr_depth,
        };
        given
            .iter()
            .map(|(name, token)| Ok((name.clone(), value(token, number, &env)?)))
            .collect()
    }

    /// The parameters inside a template with the values given (the defaults for the others), and
    /// the key of that set of values.
    fn bind(
        &self,
        template: &Template,
        given: &BTreeMap<String, f64>,
    ) -> Result<(BTreeMap<String, f64>, Vec<u64>), SimError> {
        let mut local = self.params.clone();
        let mut key: Vec<u64> = Vec::with_capacity(template.defaults.len());
        for (parameter, default) in &template.defaults {
            let v = match given.get(parameter) {
                Some(v) => *v,
                None => {
                    let env = Env {
                        params: &local,
                        max_depth: self.settings.max_expr_depth,
                    };
                    value(default, template.line, &env)?
                }
            };
            key.push(v.to_bits());
            local.insert(parameter.clone(), v);
        }
        Ok((local, key))
    }

    /// The name of the subcircuit made from a template with the values given; it is made when it
    /// is not there yet. `number` is the line that asks for it.
    pub(crate) fn specialise(
        &mut self,
        name: &str,
        given: &BTreeMap<String, f64>,
        number: usize,
        depth: usize,
    ) -> Result<String, SimError> {
        let templates = self.templates;
        let Some(template) = templates.get(name) else {
            return Err(SimError::at(
                SUBCKT_INVALID,
                number,
                format!("{name} is not a subcircuit with parameters"),
            ));
        };
        if depth >= self.settings.max_subckt_depth {
            return Err(SimError::at(
                SUBCKT_INVALID,
                number,
                format!(
                    "subcircuits are nested deeper than max_subckt_depth ({}); is {name} recursive?",
                    self.settings.max_subckt_depth
                ),
            ));
        }
        if let Some(unknown) = given
            .keys()
            .find(|k| !template.defaults.iter().any(|(d, _)| d == *k))
        {
            return Err(SimError::at(
                SUBCKT_INVALID,
                number,
                format!("{name} has no parameter {unknown}"),
            ));
        }
        let (mut local, key) = self.bind(template, given)?;
        let is_default = self.bind(template, &BTreeMap::new())?.1 == key;
        let key = (name.to_string(), key);
        if let Some(made) = self.made.get(&key) {
            return Ok(made.clone());
        }
        // the set of the default values always has the name of the definition: an instance that
        // gives no value refers to it
        let variant = if is_default {
            name.to_string()
        } else {
            let count = self.variants.entry(name.to_string()).or_insert(0);
            *count += 1;
            format!("{name}#{count}")
        };
        if self.made.len() >= self.settings.max_elements {
            return Err(SimError::at(
                LIMIT_EXCEEDED,
                number,
                format!(
                    "more than max_elements ({}) sets of parameters",
                    self.settings.max_elements
                ),
            ));
        }
        if self.subckts.contains_key(&variant) {
            return Err(SimError::at(
                DUPLICATE_NAME,
                template.line,
                format!("subcircuit {variant} is defined twice"),
            ));
        }
        self.made.insert(key, variant.clone());
        // taken before the body is read, so that two variants never get one name
        self.subckts.insert(
            variant.clone(),
            Subckt {
                ports: template.ports.clone(),
                models: BTreeMap::new(),
                elements: Vec::new(),
            },
        );
        let (elements, models) = self.body(template, std::mem::take(&mut local), depth)?;
        self.subckts.insert(
            variant.clone(),
            Subckt {
                ports: template.ports.clone(),
                models,
                elements: elements.iter().map(|(e, _)| e.clone()).collect(),
            },
        );
        self.sub_lines.insert(variant.clone(), elements);
        Ok(variant)
    }

    fn body(
        &mut self,
        template: &Template,
        mut local: BTreeMap<String, f64>,
        depth: usize,
    ) -> Result<(Vec<Placed>, BTreeMap<String, Model>), SimError> {
        let mut elements: Vec<Placed> = Vec::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        let mut models: BTreeMap<String, Model> = BTreeMap::new();
        for (number, line) in &template.body {
            let number = *number;
            let tokens = tokenize(line, number)?;
            let Some(first) = tokens.first().map(|t| t.to_ascii_lowercase()) else {
                continue;
            };
            let env = Env {
                params: &local,
                max_depth: self.settings.max_expr_depth,
            };
            match first.as_str() {
                ".param" => {
                    for (key, token) in pairs(&tokens[1..], number)? {
                        let env = Env {
                            params: &local,
                            max_depth: self.settings.max_expr_depth,
                        };
                        let v = value(&token, number, &env)?;
                        local.insert(key, v);
                    }
                }
                ".model" => {
                    if tokens.len() < 3 {
                        return Err(SimError::at(
                            NETLIST_SYNTAX,
                            number,
                            ".model needs a name and a type".to_string(),
                        ));
                    }
                    let key = tokens[1].to_lowercase();
                    let found = model_pairs(&tokens[3..], number, &env)?;
                    let model = build_model(
                        &tokens[2].to_ascii_lowercase(),
                        &found,
                        self.settings,
                        number,
                        self.ignored,
                    )?;
                    if models.insert(key.clone(), model).is_some() {
                        return Err(SimError::at(
                            DUPLICATE_NAME,
                            number,
                            format!("model {key} is defined twice"),
                        ));
                    }
                }
                ".global" => {
                    for token in &tokens[1..] {
                        self.globals.insert(node(token, number)?);
                    }
                }
                word if word.starts_with('.') => self.ignored.push(Ignored {
                    line: number,
                    text: word.to_string(),
                }),
                _ => {
                    let letter = first.chars().next();
                    let (tokens, given) = if letter == Some('x') {
                        split_instance(tokens, number)?
                    } else {
                        (tokens, Vec::new())
                    };
                    if matches!(letter, Some('r' | 'c' | 'l'))
                        && split_tolerance(tokens.clone(), number)?.1.is_some()
                    {
                        return Err(SimError::at(
                            UNSUPPORTED,
                            number,
                            "a tolerance inside a subcircuit is not supported".to_string(),
                        ));
                    }
                    let mut element: Element = parse_element(&tokens, number, &env)?;
                    if let Kind::Instance { subckt } = &mut element.kind {
                        if self.templates.contains_key(subckt) {
                            let values = self.values(&given, &local, number)?;
                            *subckt = self.specialise(subckt, &values, number, depth + 1)?;
                        } else if !given.is_empty() {
                            return Err(SimError::at(
                                SUBCKT_INVALID,
                                number,
                                format!("{}: {subckt} takes no parameters", element.name),
                            ));
                        }
                    }
                    if !names.insert(element.name.to_lowercase()) {
                        return Err(SimError::at(
                            DUPLICATE_NAME,
                            number,
                            format!("the element {} is defined twice", element.name),
                        ));
                    }
                    self.elements += 1;
                    if self.elements > self.settings.max_elements {
                        return Err(SimError::at(
                            LIMIT_EXCEEDED,
                            number,
                            format!(
                                "more than max_elements ({}) elements",
                                self.settings.max_elements
                            ),
                        ));
                    }
                    elements.push((element, number));
                }
            }
        }
        Ok((elements, models))
    }
}
