//! Level 1: The Doubler — `fn process(x: i32) -> i32`.
//!
//! Spec: returns 2 * x for every input. Reality: 3 panic-paths plus an
//! off-by-one when x is in [1024, 65536]. Properties draw single i32s (or
//! pairs, for `linearity` / `monotonicity`) within user-tuned bounds.

use crate::level_runner::{
    BugFinding, BugMeta, EditField, EditState, GeneratorSample, LevelRunner, PropertyMeta,
    RunResult, SAMPLE_SIZE,
};
use hegel::TestCase;
use hegel::generators as gs;
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;

type FunctionUnderTest = fn(i32) -> i32;

fn process(x: i32) -> i32 {
    if x == 0 {
        panic!("divide by zero");
    }
    if x < -100 {
        panic!("underflow");
    }
    if x > 1_000_000 {
        panic!("overflow");
    }
    if (1024..=65536).contains(&x) {
        return x * 2 - 1;
    }
    x * 2
}

struct InternalBug {
    meta: BugMeta,
    trigger: fn(i32) -> bool,
}

const BUGS: &[InternalBug] = &[
    InternalBug {
        meta: BugMeta {
            id: 1,
            name: "panic on zero",
        },
        trigger: |x| x == 0,
    },
    InternalBug {
        meta: BugMeta {
            id: 2,
            name: "panic on x < -100",
        },
        trigger: |x| x < -100,
    },
    InternalBug {
        meta: BugMeta {
            id: 3,
            name: "panic on x > 1_000_000",
        },
        trigger: |x| x > 1_000_000,
    },
    InternalBug {
        meta: BugMeta {
            id: 4,
            name: "wrong answer on x in [1024, 65536]",
        },
        trigger: |x| (1024..=65536).contains(&x),
    },
];

enum CheckOutcome {
    Held,
    Violated { reason: String },
    Inconclusive,
}

thread_local! {
    static CURRENT_INPUTS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static BOUNDS: RefCell<(i32, i32)> = const { RefCell::new((-100, 100)) };
    static FAILURES: RefCell<Vec<(Vec<i32>, String)>> = const { RefCell::new(Vec::new()) };
    static INCONCLUSIVE: RefCell<usize> = const { RefCell::new(0) };
    static TOTAL: RefCell<usize> = const { RefCell::new(0) };
    static ALL_INPUTS: RefCell<Vec<Vec<i32>>> = const { RefCell::new(Vec::new()) };
}

fn draw_i32(tc: &TestCase) -> i32 {
    let (min, max) = BOUNDS.with(|b| *b.borrow());
    let x: i32 = tc.draw(gs::integers::<i32>().min_value(min).max_value(max));
    CURRENT_INPUTS.with(|c| c.borrow_mut().push(x));
    x
}

struct InternalProperty {
    name: &'static str,
    description: &'static str,
    check: fn(FunctionUnderTest, &TestCase) -> CheckOutcome,
}

const PROPERTIES: &[InternalProperty] = &[
    InternalProperty {
        name: "doesnt_panic",
        description: "f(x) never panics",
        check: doesnt_panic,
    },
    InternalProperty {
        name: "is_even",
        description: "f(x) is always even",
        check: is_even,
    },
    InternalProperty {
        name: "linearity",
        description: "f(x + y) == f(x) + f(y)",
        check: linearity,
    },
    InternalProperty {
        name: "odd_function",
        description: "f(-x) == -f(x)",
        check: odd_function,
    },
    InternalProperty {
        name: "monotonicity",
        description: "x <= y => f(x) <= f(y)",
        check: monotonicity,
    },
    InternalProperty {
        name: "sign_preservation",
        description: "sign(f(x)) == sign(x) (x != 0)",
        check: sign_preservation,
    },
    InternalProperty {
        name: "bounded_growth",
        description: "|f(x)| <= 3 * |x| + 1",
        check: bounded_growth,
    },
];

fn doesnt_panic(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let x: i32 = draw_i32(tc);
    match std::panic::catch_unwind(|| f(x)) {
        Ok(_) => CheckOutcome::Held,
        Err(payload) => CheckOutcome::Violated {
            reason: format!("panicked: {}", panic_msg(payload)),
        },
    }
}

fn is_even(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let x: i32 = draw_i32(tc);
    match std::panic::catch_unwind(|| f(x)) {
        Ok(y) if y.rem_euclid(2) == 0 => CheckOutcome::Held,
        Ok(y) => CheckOutcome::Violated {
            reason: format!("f({x}) = {y}, which is odd"),
        },
        Err(_) => CheckOutcome::Inconclusive,
    }
}

fn linearity(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let x: i32 = draw_i32(tc);
    let y: i32 = draw_i32(tc);
    let Ok(fx) = std::panic::catch_unwind(|| f(x)) else {
        return CheckOutcome::Inconclusive;
    };
    let Ok(fy) = std::panic::catch_unwind(|| f(y)) else {
        return CheckOutcome::Inconclusive;
    };
    let sum = x.wrapping_add(y);
    let Ok(fxy) = std::panic::catch_unwind(|| f(sum)) else {
        return CheckOutcome::Inconclusive;
    };
    let expected = fx.wrapping_add(fy);
    if fxy == expected {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!(
                "f({x}+{y}) = f({sum}) = {fxy}, but f({x}) + f({y}) = {fx} + {fy} = {expected}"
            ),
        }
    }
}

fn odd_function(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let x: i32 = draw_i32(tc);
    let neg_x = x.wrapping_neg();
    CURRENT_INPUTS.with(|c| c.borrow_mut().push(neg_x));
    let Ok(fx) = std::panic::catch_unwind(|| f(x)) else {
        return CheckOutcome::Inconclusive;
    };
    let Ok(fnx) = std::panic::catch_unwind(|| f(neg_x)) else {
        return CheckOutcome::Inconclusive;
    };
    let expected = fx.wrapping_neg();
    if fnx == expected {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("f({x}) = {fx}, f({neg_x}) = {fnx}, but -f({x}) = {expected}"),
        }
    }
}

fn monotonicity(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let a: i32 = draw_i32(tc);
    let b: i32 = draw_i32(tc);
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let Ok(flo) = std::panic::catch_unwind(|| f(lo)) else {
        return CheckOutcome::Inconclusive;
    };
    let Ok(fhi) = std::panic::catch_unwind(|| f(hi)) else {
        return CheckOutcome::Inconclusive;
    };
    if flo <= fhi {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("f({lo}) = {flo}, f({hi}) = {fhi}, but {lo} <= {hi}"),
        }
    }
}

fn sign_preservation(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let x: i32 = draw_i32(tc);
    if x == 0 {
        return CheckOutcome::Inconclusive;
    }
    let Ok(y) = std::panic::catch_unwind(|| f(x)) else {
        return CheckOutcome::Inconclusive;
    };
    if y == 0 {
        return CheckOutcome::Violated {
            reason: format!("f({x}) = 0 but x != 0"),
        };
    }
    if (x > 0) == (y > 0) {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("sign(f({x})) = sign({y}) != sign({x})"),
        }
    }
}

fn bounded_growth(f: FunctionUnderTest, tc: &TestCase) -> CheckOutcome {
    let x: i32 = draw_i32(tc);
    let Ok(y) = std::panic::catch_unwind(|| f(x)) else {
        return CheckOutcome::Inconclusive;
    };
    let bound = (x as i64).abs().saturating_mul(3).saturating_add(1);
    let actual = (y as i64).abs();
    if actual <= bound {
        CheckOutcome::Held
    } else {
        CheckOutcome::Violated {
            reason: format!("|f({x})| = {actual} > 3*|{x}| + 1 = {bound}"),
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

fn format_iteration(inputs: &[i32]) -> String {
    match inputs {
        [single] => single.to_string(),
        many => format!(
            "({})",
            many.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

pub struct Doubler {
    bounds: HashMap<&'static str, (i32, i32)>,
}

impl Doubler {
    pub fn new() -> Self {
        let bounds = PROPERTIES.iter().map(|p| (p.name, (-100, 100))).collect();
        Self { bounds }
    }
}

impl LevelRunner for Doubler {
    fn name(&self) -> &'static str {
        "Level 1: The Doubler"
    }

    fn objective(&self) -> &'static str {
        "Find every input where the function violates the spec."
    }

    fn spec(&self) -> &'static str {
        "fn process(x: i32) -> i32\n\nReturns 2 * x for every i32 input."
    }

    fn min_properties(&self) -> usize {
        2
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
        let (min, max) = self.bounds[PROPERTIES[idx].name];
        format!("[{min}, {max}]")
    }

    fn enter_edit(&self, idx: usize) -> EditState {
        let (min, max) = self.bounds[PROPERTIES[idx].name];
        EditState {
            fields: vec![
                EditField {
                    label: "min",
                    buf: min.to_string(),
                },
                EditField {
                    label: "max",
                    buf: max.to_string(),
                },
            ],
            focus: 0,
        }
    }

    fn commit_edit(&mut self, idx: usize, state: &EditState) -> Result<String, String> {
        let min: i32 = state.fields[0]
            .buf
            .parse()
            .map_err(|_| "min: not an integer".to_string())?;
        let max: i32 = state.fields[1]
            .buf
            .parse()
            .map_err(|_| "max: not an integer".to_string())?;
        if min > max {
            return Err("min must be ≤ max".to_string());
        }
        self.bounds.insert(PROPERTIES[idx].name, (min, max));
        Ok(format!("bounds set to [{min}, {max}]"))
    }

    fn run_property(&self, idx: usize) -> RunResult {
        let property = &PROPERTIES[idx];
        let bounds = self.bounds[property.name];

        FAILURES.with(|f| f.borrow_mut().clear());
        INCONCLUSIVE.with(|i| *i.borrow_mut() = 0);
        TOTAL.with(|t| *t.borrow_mut() = 0);
        ALL_INPUTS.with(|a| a.borrow_mut().clear());
        BOUNDS.with(|b| *b.borrow_mut() = bounds);

        let f = process;
        let check = property.check;

        hegel::Hegel::new(move |tc: hegel::TestCase| {
            TOTAL.with(|t| *t.borrow_mut() += 1);
            CURRENT_INPUTS.with(|c| c.borrow_mut().clear());

            let outcome = check(f, &tc);
            let inputs = CURRENT_INPUTS.with(|c| c.borrow().clone());
            ALL_INPUTS.with(|a| a.borrow_mut().push(inputs.clone()));

            match outcome {
                CheckOutcome::Held => {}
                CheckOutcome::Violated { reason } => {
                    FAILURES.with(|fs| fs.borrow_mut().push((inputs, reason)));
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

        for (inputs, reason) in failures {
            let mut matched_ids: Vec<u32> = Vec::new();
            for input in &inputs {
                for bug in BUGS {
                    if (bug.trigger)(*input) && !matched_ids.contains(&bug.meta.id) {
                        matched_ids.push(bug.meta.id);
                    }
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
                    example_inputs: format_iteration(&inputs),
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

fn build_sample(all_inputs: &[Vec<i32>], bounds: (i32, i32)) -> Option<GeneratorSample> {
    let non_empty: Vec<&Vec<i32>> = all_inputs.iter().filter(|v| !v.is_empty()).collect();
    if non_empty.is_empty() {
        return None;
    }

    let take = non_empty.len().min(SAMPLE_SIZE);
    let iterations: Vec<String> = (0..take)
        .map(|i| {
            let idx = i * non_empty.len() / take;
            format_iteration(non_empty[idx])
        })
        .collect();

    Some(GeneratorSample {
        iterations,
        summary: format!("[{}, {}]", bounds.0, bounds.1),
    })
}
