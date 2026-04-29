//! Level 2: The Sorter — `fn sort(Vec<i32>) -> Vec<i32>`.
//!
//! Spec: returns the input sorted ascending. Reality: panics on empty,
//! drops the last element when len > 5, and returns reverse-sorted when the
//! input has any negative element. Bounds let the player tune both the vec
//! length and the element range.

use crate::level_runner::{
    BugFinding, BugMeta, EditField, EditState, GeneratorSample, LevelRunner, PropertyMeta,
    RunResult, SAMPLE_SIZE,
};
use hegel::TestCase;
use hegel::generators as gs;
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;

type FunctionUnderTest = fn(Vec<i32>) -> Vec<i32>;

fn buggy_sort(input: Vec<i32>) -> Vec<i32> {
    if input.is_empty() {
        panic!("empty input");
    }
    if input.len() > 5 {
        let mut sorted = input[..input.len() - 1].to_vec();
        sorted.sort();
        return sorted;
    }
    if input.iter().any(|&x| x < 0) {
        let mut sorted = input.clone();
        sorted.sort();
        sorted.reverse();
        return sorted;
    }
    let mut sorted = input.clone();
    sorted.sort();
    sorted
}

struct InternalBug {
    meta: BugMeta,
    trigger: fn(&[i32]) -> bool,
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
            name: "drops last element when len > 5",
        },
        trigger: |v| v.len() > 5,
    },
    InternalBug {
        meta: BugMeta {
            id: 3,
            name: "reverse-sorts when input has negatives",
        },
        trigger: |v| v.iter().any(|x| *x < 0),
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
    elem_min: i32,
    elem_max: i32,
}

impl Bounds {
    const DEFAULT: Self = Self {
        len_min: 0,
        len_max: 5,
        elem_min: 0,
        elem_max: 100,
    };
}

thread_local! {
    static CURRENT_INPUT: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static BOUNDS: RefCell<Bounds> = const { RefCell::new(Bounds::DEFAULT) };
    static FAILURES: RefCell<Vec<(Vec<i32>, String)>> = const { RefCell::new(Vec::new()) };
    static INCONCLUSIVE: RefCell<usize> = const { RefCell::new(0) };
    static TOTAL: RefCell<usize> = const { RefCell::new(0) };
    static ALL_INPUTS: RefCell<Vec<Vec<i32>>> = const { RefCell::new(Vec::new()) };
}

fn draw_input(tc: &TestCase) -> Vec<i32> {
    let bounds = BOUNDS.with(|b| *b.borrow());
    let v: Vec<i32> = tc.draw(
        gs::vecs(
            gs::integers::<i32>()
                .min_value(bounds.elem_min)
                .max_value(bounds.elem_max),
        )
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
        description: "f(v) never panics",
        check: doesnt_panic,
    },
    InternalProperty {
        name: "length_preserved",
        description: "f(v).len() == v.len()",
        check: length_preserved,
    },
    InternalProperty {
        name: "output_sorted",
        description: "f(v) is sorted ascending",
        check: output_sorted,
    },
    InternalProperty {
        name: "is_permutation",
        description: "f(v) has the same elements as v",
        check: is_permutation,
    },
    InternalProperty {
        name: "idempotence",
        description: "f(f(v)) == f(v)",
        check: idempotence,
    },
    InternalProperty {
        name: "all_in_input",
        description: "every element of f(v) appears in v",
        check: all_in_input,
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

fn length_preserved(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let original_len = v.len();
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    if out.len() == original_len {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!(
                "f(v).len() = {} but v.len() = {}",
                out.len(),
                original_len
            ),
        }
    }
}

fn output_sorted(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    if out.windows(2).all(|w| w[0] <= w[1]) {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("f({v:?}) = {out:?} is not sorted ascending"),
        }
    }
}

fn is_permutation(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let mut a = v.clone();
    let mut b = out.clone();
    a.sort();
    b.sort();
    if a == b {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("f({v:?}) = {out:?} is not a permutation of input"),
        }
    }
}

fn idempotence(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(once) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let Ok(twice) = std::panic::catch_unwind(|| f(once.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    if once == twice {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("f(v) = {once:?}, but f(f(v)) = {twice:?}"),
        }
    }
}

fn all_in_input(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let v = draw_input(tc);
    let Ok(out) = std::panic::catch_unwind(|| f(v.clone())) else {
        return CheckOutcome::Inconclusive;
    };
    let stray: Vec<i32> = out.iter().copied().filter(|x| !v.contains(x)).collect();
    if stray.is_empty() {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("f({v:?}) contains {stray:?} which is not in input"),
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

fn format_input(v: &[i32]) -> String {
    let inner = v
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

pub struct Sorter {
    bounds: HashMap<&'static str, Bounds>,
}

impl Sorter {
    pub fn new() -> Self {
        let bounds = PROPERTIES.iter().map(|p| (p.name, Bounds::DEFAULT)).collect();
        Self { bounds }
    }
}

impl LevelRunner for Sorter {
    fn name(&self) -> &'static str {
        "Level 2: The Sorter"
    }

    fn objective(&self) -> &'static str {
        "Find every input where the function violates the spec."
    }

    fn spec(&self) -> &'static str {
        "fn sort(v: Vec<i32>) -> Vec<i32>\n\nReturns v sorted ascending."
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
            "len: [{}, {}]\nelem: [{}, {}]",
            b.len_min, b.len_max, b.elem_min, b.elem_max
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
                    label: "elem_min",
                    buf: b.elem_min.to_string(),
                },
                EditField {
                    label: "elem_max",
                    buf: b.elem_max.to_string(),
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
        let elem_min: i32 = state.fields[2]
            .buf
            .parse()
            .map_err(|_| "elem_min: not an integer".to_string())?;
        let elem_max: i32 = state.fields[3]
            .buf
            .parse()
            .map_err(|_| "elem_max: not an integer".to_string())?;
        if len_min > len_max {
            return Err("len_min must be ≤ len_max".to_string());
        }
        if elem_min > elem_max {
            return Err("elem_min must be ≤ elem_max".to_string());
        }
        let bounds = Bounds {
            len_min,
            len_max,
            elem_min,
            elem_max,
        };
        self.bounds.insert(PROPERTIES[idx].name, bounds);
        Ok(format!(
            "bounds set to len:[{len_min}, {len_max}] elem:[{elem_min}, {elem_max}]"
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

        let f = buggy_sort;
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
                    example_inputs: format_input(&input),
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

fn build_sample(all_inputs: &[Vec<i32>], bounds: Bounds) -> Option<GeneratorSample> {
    if all_inputs.is_empty() {
        return None;
    }
    let take = all_inputs.len().min(SAMPLE_SIZE);
    let iterations: Vec<String> = (0..take)
        .map(|i| {
            let idx = i * all_inputs.len() / take;
            format_input(&all_inputs[idx])
        })
        .collect();
    Some(GeneratorSample {
        iterations,
        summary: format!(
            "len: [{}, {}], elem: [{}, {}]",
            bounds.len_min, bounds.len_max, bounds.elem_min, bounds.elem_max
        ),
    })
}
