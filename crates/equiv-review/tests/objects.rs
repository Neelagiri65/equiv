//! Type-admissibility constraint tests for JSON-structural objects
//! (spec-type-admissibility.md §5). Written before the implementation. The
//! property: a dict is a MAP (key order is not observable). A refactor that
//! changes key insertion order is equivalent; anything not JSON-structural
//! (sets, custom objects, keys other than str, bytes or int) is refused, never judged.

use equiv_review::{ArgType, ReviewSpec, ReviewVerdict, review};
use std::io::Write;

fn wp(name: &str, body: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("equiv_otest_{}_{name}.py", std::process::id()));
    let mut f = std::fs::File::create(&p).unwrap();
    f.write_all(body.as_bytes()).unwrap();
    p
}
fn spec(func: &str, args: Vec<ArgType>) -> ReviewSpec {
    ReviewSpec {
        func: func.into(),
        args,
        n: 200,
        seed: 1,
        budget: equiv_review::DEFAULT_BUDGET,
        errors_agree: false,
        domains: vec![],
        same_host: false,
        hinted: false,
    }
}

// A dict is a map: key insertion order is not behaviour. Same content in a
// different order is Equivalent. The receipt is reproducible.
#[test]
fn dict_return_key_order_does_not_matter() {
    let cand = wp("ko_c", "def f(n):\n    return {'a': n, 'b': n + 1}\n");
    let refr = wp("ko_r", "def f(n):\n    return {'b': n + 1, 'a': n}\n");
    let s = spec("f", vec![ArgType::Int]);
    let r1 = review(&cand, &refr, &s).expect("no safety stop");
    let r2 = review(&cand, &refr, &s).expect("no safety stop");
    assert!(
        matches!(r1.verdict, ReviewVerdict::Equivalent { .. }),
        "got {:?}",
        r1.verdict
    );
    assert_eq!(r1.sha256(), r2.sha256());
}

// Genuinely different map content is caught.
#[test]
fn dict_content_divergence_caught() {
    let cand = wp("dc_c", "def f(n):\n    return {'a': n}\n");
    let refr = wp("dc_r", "def f(n):\n    return {'a': n + 1}\n");
    let r = review(&cand, &refr, &spec("f", vec![ArgType::Int])).expect("no safety stop");
    assert!(
        matches!(r.verdict, ReviewVerdict::Counterexample { .. }),
        "got {:?}",
        r.verdict
    );
}

// Canonicalisation recurses: nested dict values are order-independent too.
#[test]
fn nested_dict_value_order_independent() {
    let cand = wp("nd_c", "def f(n):\n    return {'x': {'a': n, 'b': 1}}\n");
    let refr = wp("nd_r", "def f(n):\n    return {'x': {'b': 1, 'a': n}}\n");
    assert!(matches!(
        review(&cand, &refr, &spec("f", vec![ArgType::Int]))
            .expect("no safety stop")
            .verdict,
        ReviewVerdict::Equivalent { .. }
    ));
}

// A set is not JSON-structural (no stable cross-host form): refuse, never judge.
#[test]
fn set_return_is_refused() {
    let p = wp("set", "def f(n):\n    return {n, n + 1}\n");
    assert!(matches!(
        review(&p, &p, &spec("f", vec![ArgType::Int]))
            .expect("no safety stop")
            .verdict,
        ReviewVerdict::Refused { .. }
    ));
}

// Keys other than exact str, bytes or int (float, tuple, bool, ...) are not
// compared: refuse. (Before DECISIONS #39 every non-str key was refused.)
#[test]
fn other_key_types_refused() {
    for (name, body) in [
        ("nskf", "def f(n):\n    return {float(n): 'x'}\n"),
        ("nskt", "def f(n):\n    return {(n,): 'x'}\n"),
        ("nskb", "def f(n):\n    return {n > 0: 'x'}\n"),
    ] {
        let p = wp(name, body);
        let v = review(&p, &p, &spec("f", vec![ArgType::Int]))
            .expect("no safety stop")
            .verdict;
        assert!(matches!(v, ReviewVerdict::Refused { .. }), "{name}: {v:?}");
    }
}

// int and bytes keys (DECISIONS #39): a map, key order not observable; a
// changed key or value is caught; an int key never equals the same str key.
#[test]
fn int_and_bytes_keys_compared_as_a_map() {
    let a = wp(
        "ik_a",
        "def f(n):\n    return {n: 'x', n + 1: b'y', 'k': 1}\n",
    );
    let b = wp(
        "ik_b",
        "def f(n):\n    return {'k': 1, n + 1: b'y', n: 'x'}\n",
    );
    let v = review(&a, &b, &spec("f", vec![ArgType::Int]))
        .expect("no safety stop")
        .verdict;
    assert!(matches!(v, ReviewVerdict::Equivalent { .. }), "{v:?}");
    let c = wp(
        "ik_c",
        "def f(n):\n    return {str(n): 'x', n + 1: b'y', 'k': 1}\n",
    );
    let v = review(&c, &b, &spec("f", vec![ArgType::Int]))
        .expect("no safety stop")
        .verdict;
    assert!(matches!(v, ReviewVerdict::Counterexample { .. }), "{v:?}");
}

// bytes results (DECISIONS #39): compared exactly; bytes never equals str or
// bytearray; a bytes subclass is compared under its class name.
#[test]
fn bytes_results_compared_exactly() {
    let a = wp("by_a", "def f(n):\n    return str(n).encode()\n");
    let b = wp("by_b", "def f(n):\n    return b'%d' % n\n");
    let v = review(&a, &b, &spec("f", vec![ArgType::Int]))
        .expect("no safety stop")
        .verdict;
    assert!(matches!(v, ReviewVerdict::Equivalent { .. }), "{v:?}");
    for (name, body) in [
        ("by_s", "def f(n):\n    return str(n)\n"),
        (
            "by_ba",
            "def f(n):\n    return bytearray(str(n).encode())\n",
        ),
        (
            "by_sub",
            "class B(bytes): pass\ndef f(n):\n    return B(str(n).encode())\n",
        ),
        (
            "by_off",
            "def f(n):\n    return str(n + (n == 7)).encode()\n",
        ),
    ] {
        let c = wp(name, body);
        let v = review(&c, &b, &spec("f", vec![ArgType::Int]))
            .expect("no safety stop")
            .verdict;
        assert!(
            matches!(v, ReviewVerdict::Counterexample { .. }),
            "{name}: {v:?}"
        );
    }
}

// The dict ARG type: a function that takes a dict is reviewed normally.
#[test]
fn dict_arg_function_reviewed() {
    let cand = wp("da_c", "def total(d):\n    return sum(d.values())\n");
    let refr = wp(
        "da_r",
        "def total(d):\n    return sum(v for v in d.values())\n",
    );
    let r = review(&cand, &refr, &spec("total", vec![ArgType::Dict])).expect("no safety stop");
    assert!(
        matches!(r.verdict, ReviewVerdict::Equivalent { .. }),
        "got {:?}",
        r.verdict
    );
}

// Cross-host regression guard: a fixed structural-dict counterexample review
// must always produce this exact receipt-id (the CI matrix runs it on all
// three targets, proving the canonical form is byte-identical cross-host).
#[test]
fn golden_dict_receipt_id_is_stable() {
    let cand = wp("gd_c", "def f(n):\n    return {'a': n}\n");
    let refr = wp("gd_r", "def f(n):\n    return {'a': n + 1}\n");
    // python field pinned to the CI minor before hashing; see floats.rs.
    let mut r = review(&cand, &refr, &spec("f", vec![ArgType::Int])).expect("no safety stop");
    r.python = "3.12".into();
    let id: String = r.sha256().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        id, "9ce881b0509d60c5a09de5753beaad3e3ad57996c39e3bc02b6bca04b0ce18df",
        "receipt-id drifted"
    );
}
