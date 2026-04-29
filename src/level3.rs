//! Level 3: The KV Store — `fn final_state(Vec<(i32, i32)>) -> Vec<(i32, i32)>`.
//!
//! Spec: insert each (key, value) pair (later assignments overwrite earlier
//! ones), then return all final entries sorted by key ascending. Reality:
//! 4 bugs across emptiness, duplicate-key handling, large-key-set handling,
//! and a sort flip on negative values.

use crate::level_runner::{
    BugFinding, BugMeta, EditField, EditState, GeneratorSample, LevelRunner, PropertyMeta,
    RunResult, SAMPLE_SIZE,
};
use hegel::TestCase;
use hegel::generators as gs;
use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

type Pair = (i32, i32);
type FunctionUnderTest = fn(Vec<Pair>) -> Vec<Pair>;

fn buggy_kv(pairs: Vec<Pair>) -> Vec<Pair> {
    if pairs.is_empty() {
        panic!("empty input");
    }

    let mut counts: HashMap<i32, usize> = HashMap::new();
    for (k, _) in &pairs {
        *counts.entry(*k).or_insert(0) += 1;
    }
    let bug_first_value = counts.values().any(|c| *c >= 3);

    let mut store: HashMap<i32, i32> = HashMap::new();
    if bug_first_value {
        for (k, v) in &pairs {
            store.entry(*k).or_insert(*v);
        }
    } else {
        for (k, v) in &pairs {
            store.insert(*k, *v);
        }
    }

    let mut result: Vec<Pair> = store.into_iter().collect();

    if pairs.iter().any(|(_, v)| *v < 0) {
        result.sort_by(|a, b| b.0.cmp(&a.0));
    } else {
        result.sort_by(|a, b| a.0.cmp(&b.0));
    }

    if result.len() >= 8 {
        result.pop();
    }

    result
}

struct InternalBug {
    meta: BugMeta,
    trigger: fn(&[Pair]) -> bool,
}

const BUGS: &[InternalBug] = &[
    InternalBug {
        meta: BugMeta {
            id: 1,
            name: "panic on empty input",
        },
        trigger: |v| v.is_empty(),
    },
    InternalBug {
        meta: BugMeta {
            id: 2,
            name: "first value wins when a key is assigned 3+ times",
        },
        trigger: |v| {
            let mut counts: HashMap<i32, usize> = HashMap::new();
            for (k, _) in v {
                *counts.entry(*k).or_insert(0) += 1;
            }
            counts.values().any(|c| *c >= 3)
        },
    },
    InternalBug {
        meta: BugMeta {
            id: 3,
            name: "drops one entry when 8+ distinct keys",
        },
        trigger: |v| {
            let unique: HashSet<i32> = v.iter().map(|(k, _)| *k).collect();
            unique.len() >= 8
        },
    },
    InternalBug {
        meta: BugMeta {
            id: 4,
            name: "sorts descending when any value is negative",
        },
        trigger: |v| v.iter().any(|(_, val)| *val < 0),
    },
];

enum CheckOutcome {
    Held,
    Violated { reason: String },
    Inconclusive,
}

#[derive(Clone, Copy)]
struct Bounds {
    len_min: usize,
    len_max: usize,
    key_min: i32,
    key_max: i32,
    val_min: i32,
    val_max: i32,
}

impl Bounds {
    const DEFAULT: Self = Self {
        len_min: 0,
        len_max: 5,
        key_min: 0,
        key_max: 5,
        val_min: 0,
        val_max: 100,
    };
}

thread_local! {
    static CURRENT_INPUT: RefCell<Vec<Pair>> = const { RefCell::new(Vec::new()) };
    static BOUNDS: RefCell<Bounds> = const { RefCell::new(Bounds::DEFAULT) };
    static FAILURES: RefCell<Vec<(Vec<Pair>, String)>> = const { RefCell::new(Vec::new()) };
    static INCONCLUSIVE: RefCell<usize> = const { RefCell::new(0) };
    static TOTAL: RefCell<usize> = const { RefCell::new(0) };
    static ALL_INPUTS: RefCell<Vec<Vec<Pair>>> = const { RefCell::new(Vec::new()) };
}

fn draw_input(tc: &TestCase) -> Vec<Pair> {
    let bounds = BOUNDS.with(|b| *b.borrow());
    let v: Vec<Pair> = tc.draw(
        gs::vecs(gs::tuples2(
            gs::integers::<i32>()
                .min_value(bounds.key_min)
                .max_value(bounds.key_max),
            gs::integers::<i32>()
                .min_value(bounds.val_min)
                .max_value(bounds.val_max),
        ))
        .min_size(bounds.len_min)
        .max_size(bounds.len_max),
    );
    CURRENT_INPUT.with(|c| *c.borrow_mut() = v.clone());
    v
}

struct InternalProperty {
    name: &'static str,
    description: &'static str,
    check: fn(FunctionUnderTest, &TestCase) -> CheckOutcome,
}

const PROPERTIES: &[InternalProperty] = &[
    InternalProperty {
        name: "doesnt_panic",
        description: "f(pairs) never panics",
        check: doesnt_panic,
    },
    InternalProperty {
        name: "output_sorted",
        description: "output is sorted by key ascending",
        check: output_sorted,
    },
    InternalProperty {
        name: "last_value_wins",
        description: "for each key, output's value is the last assigned",
        check: last_value_wins,
    },
    InternalProperty {
        name: "output_size_eq_distinct_keys",
        description: "output.len() == distinct keys in input",
        check: output_size_eq_distinct_keys,
    },
    InternalProperty {
        name: "no_duplicate_keys",
        description: "no key appears twice in output",
        check: no_duplicate_keys,
    },
    InternalProperty {
        name: "output_subset_of_input",
        description: "every (k, v) in output appears in input",
        check: output_subset_of_input,
    },
];

fn doesnt_panic(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let cloned = v.clone();
    match std::panic::catch_unwind(|| f(cloned)) {
        Ok(_) => CheckOutcome::Held,
        Err(payload) => CheckOutcome::Violated {
            reason: format!("panicked: {}", panic_msg(payload)),
        },
    }
}

fn output_sorted(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    if out.windows(2).all(|w| w[0].0 <= w[1].0) {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("output {} is not sorted by key ascending", format_pairs(&out)),
        }
    }
}

fn last_value_wins(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let mut expected: HashMap<i32, i32> = HashMap::new();
    for (k, val) in &v {
        expected.insert(*k, *val);
    }
    let actual: HashMap<i32, i32> = out.iter().copied().collect();
    for (k, exp) in &expected {
        match actual.get(k) {
            None => {
                return CheckOutcome::Violated {
                    reason: format!("key {k} missing from output"),
                };
            }
            Some(a) if a != exp => {
                return CheckOutcome::Violated {
                    reason: format!("for key {k}: expected {exp} (last assigned), got {a}"),
                };
            }
            _ => {}
        }
    }
    CheckOutcome::Held
}

fn output_size_eq_distinct_keys(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let distinct: HashSet<i32> = v.iter().map(|(k, _)| *k).collect();
    if out.len() == distinct.len() {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!(
                "output.len() = {}, but input has {} distinct key(s)",
                out.len(),
                distinct.len()
            ),
        }
    }
}

fn no_duplicate_keys(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let unique: HashSet<i32> = out.iter().map(|(k, _)| *k).collect();
    if unique.len() == out.len() {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("output {} has duplicate keys", format_pairs(&out)),
        }
    }
}

fn output_subset_of_input(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let stray: Vec<Pair> = out.iter().copied().filter(|p| !v.contains(p)).collect();
    if stray.is_empty() {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!(
                "output contains {} not in input",
                format_pairs(&stray)
            ),
        }
    }
}

fn panic_msg(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic>".to_string()
    }
}

fn format_pairs(v: &[Pair]) -> String {
    let inner = v
        .iter()
        .map(|(k, val)| format!("({k}, {val})"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

pub struct KvStore {
    bounds: HashMap<&'static str, Bounds>,
}

impl KvStore {
    pub fn new() -> Self {
        let bounds = PROPERTIES.iter().map(|p| (p.name, Bounds::DEFAULT)).collect();
        Self { bounds }
    }
}

impl LevelRunner for KvStore {
    fn name(&self) -> &'static str {
        "Level 3: The KV Store"
    }

    fn objective(&self) -> &'static str {
        "Find every input where the function violates the spec."
    }

    fn spec(&self) -> &'static str {
        "fn final_state(pairs: Vec<(i32, i32)>) -> Vec<(i32, i32)>\n\nInsert each (key, value) pair (later assignments overwrite earlier ones).\nReturn all final entries sorted by key ascending."
    }

    fn min_properties(&self) -> usize {
        3
    }

    fn properties(&self) -> Vec<PropertyMeta> {
        PROPERTIES
            .iter()
            .map(|p| PropertyMeta {
                name: p.name,
                description: p.description,
            })
            .collect()
    }

    fn bugs(&self) -> Vec<BugMeta> {
        BUGS.iter().map(|b| b.meta).collect()
    }

    fn bounds_summary(&self, idx: usize) -> String {
        let b = self.bounds[PROPERTIES[idx].name];
        format!(
            "len: [{}, {}]\nkey: [{}, {}]\nval: [{}, {}]",
            b.len_min, b.len_max, b.key_min, b.key_max, b.val_min, b.val_max
        )
    }

    fn enter_edit(&self, idx: usize) -> EditState {
        let b = self.bounds[PROPERTIES[idx].name];
        EditState {
            fields: vec![
                EditField {
                    label: "len_min",
                    buf: b.len_min.to_string(),
                },
                EditField {
                    label: "len_max",
                    buf: b.len_max.to_string(),
                },
                EditField {
                    label: "key_min",
                    buf: b.key_min.to_string(),
                },
                EditField {
                    label: "key_max",
                    buf: b.key_max.to_string(),
                },
                EditField {
                    label: "val_min",
                    buf: b.val_min.to_string(),
                },
                EditField {
                    label: "val_max",
                    buf: b.val_max.to_string(),
                },
            ],
            focus: 0,
        }
    }

    fn commit_edit(&mut self, idx: usize, state: &EditState) -> Result<String, String> {
        let len_min: usize = state.fields[0]
            .buf
            .parse()
            .map_err(|_| "len_min: must be a non-negative integer".to_string())?;
        let len_max: usize = state.fields[1]
            .buf
            .parse()
            .map_err(|_| "len_max: must be a non-negative integer".to_string())?;
        let key_min: i32 = state.fields[2]
            .buf
            .parse()
            .map_err(|_| "key_min: not an integer".to_string())?;
        let key_max: i32 = state.fields[3]
            .buf
            .parse()
            .map_err(|_| "key_max: not an integer".to_string())?;
        let val_min: i32 = state.fields[4]
            .buf
            .parse()
            .map_err(|_| "val_min: not an integer".to_string())?;
        let val_max: i32 = state.fields[5]
            .buf
            .parse()
            .map_err(|_| "val_max: not an integer".to_string())?;
        if len_min > len_max {
            return Err("len_min must be ≤ len_max".to_string());
        }
        if key_min > key_max {
            return Err("key_min must be ≤ key_max".to_string());
        }
        if val_min > val_max {
            return Err("val_min must be ≤ val_max".to_string());
        }
        let bounds = Bounds {
            len_min,
            len_max,
            key_min,
            key_max,
            val_min,
            val_max,
        };
        self.bounds.insert(PROPERTIES[idx].name, bounds);
        Ok(format!(
            "bounds set to len:[{len_min}, {len_max}] key:[{key_min}, {key_max}] val:[{val_min}, {val_max}]"
        ))
    }

    fn run_property(&self, idx: usize) -> RunResult {
        let property = &PROPERTIES[idx];
        let bounds = self.bounds[property.name];

        FAILURES.with(|f| f.borrow_mut().clear());
        INCONCLUSIVE.with(|i| *i.borrow_mut() = 0);
        TOTAL.with(|t| *t.borrow_mut() = 0);
        ALL_INPUTS.with(|a| a.borrow_mut().clear());
        BOUNDS.with(|b| *b.borrow_mut() = bounds);

        let f = buggy_kv;
        let check = property.check;

        hegel::Hegel::new(move |tc: hegel::TestCase| {
            TOTAL.with(|t| *t.borrow_mut() += 1);
            CURRENT_INPUT.with(|c| c.borrow_mut().clear());

            let outcome = check(f, &tc);
            let input = CURRENT_INPUT.with(|c| c.borrow().clone());
            ALL_INPUTS.with(|a| a.borrow_mut().push(input.clone()));

            match outcome {
                CheckOutcome::Held => {}
                CheckOutcome::Violated { reason } => {
                    FAILURES.with(|fs| fs.borrow_mut().push((input, reason)));
                }
                CheckOutcome::Inconclusive => {
                    INCONCLUSIVE.with(|i| *i.borrow_mut() += 1);
                }
            }
        })
        .settings(
            hegel::Settings::new()
                .test_cases(500)
                .verbosity(hegel::Verbosity::Quiet)
                .database(None),
        )
        .run();

        let failures = FAILURES.with(|f| std::mem::take(&mut *f.borrow_mut()));
        let inconclusive = INCONCLUSIVE.with(|i| *i.borrow());
        let total = TOTAL.with(|t| *t.borrow());
        let all_inputs = ALL_INPUTS.with(|a| std::mem::take(&mut *a.borrow_mut()));

        let mut findings: HashMap<u32, BugFinding> = HashMap::new();
        let mut spurious = 0usize;

        for (input, reason) in failures {
            let mut matched_ids: Vec<u32> = Vec::new();
            for bug in BUGS {
                if (bug.trigger)(&input) && !matched_ids.contains(&bug.meta.id) {
                    matched_ids.push(bug.meta.id);
                }
            }
            if matched_ids.is_empty() {
                spurious += 1;
                continue;
            }
            for bug_id in matched_ids {
                let bug = BUGS
                    .iter()
                    .find(|b| b.meta.id == bug_id)
                    .expect("bug_id from BUGS");
                findings.entry(bug_id).or_insert_with(|| BugFinding {
                    bug_id,
                    bug_name: bug.meta.name,
                    example_inputs: format_pairs(&input),
                    example_reason: reason.clone(),
                });
            }
        }

        let mut findings: Vec<BugFinding> = findings.into_values().collect();
        findings.sort_by_key(|f| f.bug_id);

        let sample = build_sample(&all_inputs, bounds);

        RunResult {
            property_name: property.name,
            findings,
            spurious_count: spurious,
            inconclusive_count: inconclusive,
            total_cases: total,
            sample,
        }
    }
}

fn build_sample(all_inputs: &[Vec<Pair>], bounds: Bounds) -> Option<GeneratorSample> {
    if all_inputs.is_empty() {
        return None;
    }
    let take = all_inputs.len().min(SAMPLE_SIZE);
    let iterations: Vec<String> = (0..take)
        .map(|i| {
            let idx = i * all_inputs.len() / take;
            format_pairs(&all_inputs[idx])
        })
        .collect();
    Some(GeneratorSample {
        iterations,
        summary: format!(
            "len:[{}, {}] key:[{}, {}] val:[{}, {}]",
            bounds.len_min,
            bounds.len_max,
            bounds.key_min,
            bounds.key_max,
            bounds.val_min,
            bounds.val_max
        ),
    })
}
